use crate::{
    appinfo,
    db::Database,
    model::{GameRecord, Notice, ScanResult},
    vdf,
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

const NON_GAME_IDS: &[&str] = &["228980", "1070560", "1391110", "1628350", "1493710"];

#[derive(Debug, Clone)]
pub struct InstalledGame {
    pub record: GameRecord,
    pub steam_root: PathBuf,
    pub steam_install_path: PathBuf,
    pub manifest_library_path: PathBuf,
    pub app_info: Option<Value>,
}

fn canonical_dir(path: &Path) -> Option<PathBuf> {
    let canonical = fs::canonicalize(path).ok()?;
    canonical.is_dir().then_some(canonical)
}
fn is_within(parent: &Path, child: &Path) -> bool {
    child.strip_prefix(parent).is_ok()
}
fn manifest_app_id(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?.to_ascii_lowercase();
    let app_id = stem.strip_prefix("appmanifest_")?;
    app_id
        .bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| app_id.to_owned())
}
fn default_roots() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let mut paths = Vec::new();
    for key in ["STEAM_COMPAT_CLIENT_INSTALL_PATH", "STEAM_DIR"] {
        if let Some(value) = std::env::var_os(key) {
            paths.push(PathBuf::from(value));
        }
    }
    paths.extend([
        home.join(".steam/steam"),
        home.join(".steam/root"),
        home.join(".local/share/Steam"),
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
    ]);
    paths
}
fn library_paths(root: &Path, notices: &mut Vec<Notice>) -> Vec<PathBuf> {
    let mut paths = vec![root.to_path_buf()];
    let file = root.join("steamapps/libraryfolders.vdf");
    if let Ok(source) = fs::read_to_string(&file) {
        match vdf::parse(&source) {
            Ok(doc) => {
                if let Some(folders) = vdf::get(&doc, "libraryfolders").and_then(Value::as_object) {
                    for (key, entry) in folders {
                        if key.parse::<u32>().is_err() {
                            continue;
                        }
                        let path = entry
                            .as_str()
                            .or_else(|| vdf::get(entry, "path").and_then(Value::as_str));
                        if let Some(path) = path {
                            paths.push(PathBuf::from(path));
                        }
                    }
                }
            }
            Err(_) => notices.push(Notice {
                path: file.display().to_string(),
                message_code: "message.steam.library_folders_invalid".into(),
            }),
        }
    }
    let mut unique = HashSet::new();
    paths
        .into_iter()
        .filter_map(|path| {
            let canonical = canonical_dir(&path)?;
            if !canonical.join("steamapps").is_dir() || !unique.insert(canonical.clone()) {
                return None;
            }
            Some(canonical)
        })
        .collect()
}

fn read_manifest(
    path: &Path,
    root: &Path,
    library: &Path,
    notices: &mut Vec<Notice>,
) -> Option<InstalledGame> {
    let source = fs::read_to_string(path).ok()?;
    let doc = match vdf::parse(&source) {
        Ok(value) => value,
        Err(_) => {
            notices.push(Notice {
                path: path.display().to_string(),
                message_code: "message.steam.manifest_invalid".into(),
            });
            return None;
        }
    };
    let state = match vdf::get(&doc, "AppState") {
        Some(v) => v,
        None => {
            notices.push(Notice {
                path: path.display().to_string(),
                message_code: "message.steam.manifest_missing_app_state".into(),
            });
            return None;
        }
    };
    let filename_app_id = manifest_app_id(path)?;
    let app_id = vdf::get_str(state, "appid")
        .map(str::to_owned)
        .unwrap_or_else(|| filename_app_id.clone());
    if app_id != filename_app_id {
        notices.push(Notice {
            path: path.display().to_string(),
            message_code: "message.steam.manifest_app_id_mismatch".into(),
        });
        return None;
    }
    if !app_id.bytes().all(|c| c.is_ascii_digit()) || NON_GAME_IDS.contains(&app_id.as_str()) {
        return None;
    }
    let name = vdf::get_str(state, "name")
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&app_id)
        .to_string();
    let install_dir = vdf::get_str(state, "installdir")?;
    let common = canonical_dir(&library.join("steamapps/common"))?;
    let expected = common.join(install_dir);
    let resolved = canonical_dir(&expected)?;
    if !is_within(&common, &resolved) {
        notices.push(Notice {
            path: path.display().to_string(),
            message_code: "message.steam.game_path_outside_library".into(),
        });
        return None;
    }
    let mut depots = BTreeMap::new();
    if let Some(entries) = vdf::get(state, "InstalledDepots").and_then(Value::as_object) {
        for (id, value) in entries {
            if !id.bytes().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let manifest = vdf::get_str(value, "manifest").unwrap_or("").to_string();
            depots.insert(id.clone(), manifest);
        }
    }
    let library_path = library.display().to_string();
    let key = format!("{library_path}\0{app_id}");
    Some(InstalledGame {
        record: GameRecord {
            app_id: Some(app_id),
            name,
            library_path,
            install_path: resolved.display().to_string(),
            build_id: vdf::get_str(state, "buildid").unwrap_or("").into(),
            depot_ids: depots.keys().cloned().collect(),
            depot_manifests: depots,
            runtime_mode: "unknown".into(),
            selection_key: key,
            source: "steam".into(),
            local_game_id: None,
            mode_override: None,
            integration_choice: None,
            steam_install_path: Some(resolved.display().to_string()),
            steam_managed_path: Some(true),
        },
        steam_root: root.to_path_buf(),
        steam_install_path: resolved,
        manifest_library_path: library.to_path_buf(),
        app_info: None,
    })
}

fn scan_root(
    root: &Path,
    all_libraries: &mut HashSet<String>,
    notices: &mut Vec<Notice>,
    unclassified: &mut usize,
) -> Vec<InstalledGame> {
    let mut manifests = Vec::new();
    let libraries = library_paths(root, notices);
    for library in libraries {
        all_libraries.insert(library.display().to_string());
        let steamapps = library.join("steamapps");
        let entries = match fs::read_dir(&steamapps) {
            Ok(entries) => entries,
            Err(_) => {
                notices.push(Notice {
                    path: steamapps.display().to_string(),
                    message_code: "message.steam.library_unreadable".into(),
                });
                continue;
            }
        };
        for entry in entries.flatten() {
            let filename = entry.file_name().to_string_lossy().to_string();
            if !filename.to_ascii_lowercase().starts_with("appmanifest_")
                || !filename.to_ascii_lowercase().ends_with(".acf")
            {
                continue;
            }
            let path = entry.path();
            if let Some(app_id) = manifest_app_id(&path) {
                if !NON_GAME_IDS.contains(&app_id.as_str()) {
                    manifests.push((path, library.clone(), app_id));
                }
            }
        }
    }
    let app_ids: Vec<String> = manifests
        .iter()
        .map(|(_, _, app_id)| app_id.clone())
        .collect();
    let records = match appinfo::read_records(root, &app_ids) {
        Ok(records) => records,
        Err(_) => {
            notices.push(Notice {
                path: root.join("appcache").join("appinfo").display().to_string(),
                message_code: "message.steam.app_info_unreadable".into(),
            });
            HashMap::new()
        }
    };
    let mut games = Vec::new();
    for (path, library, app_id) in manifests {
        let Some(info) = records.get(&app_id) else {
            *unclassified += 1;
            continue;
        };
        if !info.app_type.is_some_and(|kind| kind & 1 == 1) {
            continue;
        }
        if let Some(mut game) = read_manifest(&path, root, &library, notices) {
            game.app_info = info.info.clone();
            games.push(game);
        }
    }
    games
}

pub fn scan(db: &Database) -> Result<(ScanResult, HashMap<String, InstalledGame>), String> {
    let mut candidates = Vec::new();
    if let Some(root) = db.setting("selectedSteamRoot") {
        candidates.push(PathBuf::from(root));
    }
    candidates.extend(default_roots());
    let mut roots = Vec::new();
    for candidate in candidates {
        let Some(root) = canonical_dir(&candidate) else {
            continue;
        };
        if root.join("steamapps").is_dir() && !roots.contains(&root) {
            roots.push(root);
        }
    }
    let mut libraries = HashSet::new();
    let mut notices = Vec::new();
    let mut unclassified_count = 0usize;
    let mut games = Vec::new();
    for root in &roots {
        games.extend(scan_root(
            root,
            &mut libraries,
            &mut notices,
            &mut unclassified_count,
        ));
    }
    let mut map = HashMap::new();
    for game in &mut games {
        let key = game.record.selection_key.clone();
        if let Some(override_) = db.steam_override(&key) {
            game.record.name = override_.name;
            game.record.install_path = override_.install_path;
            game.record.mode_override = override_.runtime_mode;
            game.record.integration_choice = override_.integration;
        }
        game.record.runtime_mode = game
            .record
            .app_id
            .as_deref()
            .map(|app_id| {
                crate::compat::detect_local_runtime_mode(
                    &game.steam_root,
                    app_id,
                    game.record.mode_override.as_deref(),
                    game.app_info.as_ref(),
                    &game.record.depot_ids,
                )
            })
            .unwrap_or_else(|| "unknown".into());
        map.insert(key, game.clone());
    }
    let by_app: HashMap<String, InstalledGame> = games
        .iter()
        .filter_map(|g| g.record.app_id.clone().map(|id| (id, g.clone())))
        .collect();
    for local in db.local_games()? {
        let matching = local.app_id.as_ref().and_then(|id| by_app.get(id));
        let same = matching
            .is_some_and(|steam| steam.steam_install_path.to_string_lossy() == local.install_path);
        let library = format!("local:{}", local.id);
        let key = local
            .app_id
            .as_ref()
            .map(|id| format!("{library}\0{id}"))
            .unwrap_or_else(|| library.clone());
        let mut record = GameRecord {
            app_id: local.app_id.clone(),
            name: local.name.clone(),
            library_path: library,
            install_path: local.install_path.clone(),
            build_id: matching
                .filter(|_| same)
                .map(|g| g.record.build_id.clone())
                .unwrap_or_default(),
            depot_ids: matching
                .filter(|_| same)
                .map(|g| g.record.depot_ids.clone())
                .unwrap_or_default(),
            depot_manifests: matching
                .filter(|_| same)
                .map(|g| g.record.depot_manifests.clone())
                .unwrap_or_default(),
            runtime_mode: local.runtime_mode.clone(),
            selection_key: key.clone(),
            source: "local".into(),
            local_game_id: Some(local.id.clone()),
            mode_override: Some(local.runtime_mode),
            integration_choice: Some(local.integration),
            steam_install_path: matching
                .filter(|_| same)
                .map(|g| g.steam_install_path.display().to_string()),
            steam_managed_path: Some(same),
        };
        if record.name.trim().is_empty() {
            record.name = "New game".into();
        }
        let fallback_root = matching
            .map(|g| g.steam_root.clone())
            .or_else(|| roots.first().cloned())
            .unwrap_or_default();
        map.insert(
            key,
            InstalledGame {
                record,
                steam_root: fallback_root,
                steam_install_path: local.install_path.into(),
                manifest_library_path: matching
                    .map(|g| g.manifest_library_path.clone())
                    .unwrap_or_default(),
                app_info: matching.and_then(|g| g.app_info.clone()),
            },
        );
    }
    let mut records: Vec<_> = map.values().map(|g| g.record.clone()).collect();
    records.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    let result = ScanResult {
        roots: roots.iter().map(|p| p.display().to_string()).collect(),
        libraries: libraries.into_iter().collect(),
        games: records,
        notices,
        unclassified_count,
    };
    Ok((result, map))
}

pub fn resolve_steam_root(path: &Path) -> Result<PathBuf, String> {
    let root = canonical_dir(path).ok_or_else(|| "error.steam.root_not_found".to_string())?;
    if !root.join("steamapps").is_dir() {
        return Err("error.steam.root_missing_steamapps".into());
    }
    Ok(root)
}
