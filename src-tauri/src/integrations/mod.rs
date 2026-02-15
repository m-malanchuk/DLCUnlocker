pub mod config;

use crate::{
    Backend,
    commands::details_for_state,
    compat,
    db::GameIntegration,
    library::InstalledGame,
    model::{BulkEnableResult, DlcEntry, MutationResult},
};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    io::Write,
    path::{Component, Path, PathBuf},
    sync::MutexGuard,
};
use walkdir::WalkDir;

fn stable_error(error: String, fallback: &'static str) -> String {
    if error.starts_with("error.") {
        error
    } else {
        fallback.to_owned()
    }
}

fn is_regular(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_file())
}

fn regular_text(path: &Path) -> Result<(String, u32), String> {
    let meta =
        fs::symlink_metadata(path).map_err(|_| "error.integration.config_metadata_read_failed")?;
    if !meta.file_type().is_file() {
        return Err("error.integration.config_not_regular_file".into());
    }
    let text = fs::read_to_string(path).map_err(|_| "error.integration.config_read_failed")?;
    #[cfg(unix)]
    let mode = {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o777
    };
    #[cfg(not(unix))]
    let mode = 0o644;
    Ok((text, mode))
}

fn write_atomic(path: &Path, contents: &str, mode: u32) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or("error.integration.config_path_invalid")?;
    let name = path
        .file_name()
        .ok_or("error.integration.config_path_invalid")?
        .to_string_lossy();
    let existing = match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_file() => Some(meta),
        Ok(_) => return Err("error.integration.config_not_regular_file".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return Err("error.integration.config_metadata_read_failed".into()),
    };
    let file_mode = existing
        .as_ref()
        .map(|meta| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                meta.permissions().mode() & 0o777
            }
            #[cfg(not(unix))]
            {
                mode
            }
        })
        .unwrap_or(mode);
    let temporary = parent.join(format!(".{name}.{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(file_mode);
        }
        let mut file = options
            .open(&temporary)
            .map_err(|_| "error.integration.config_write_failed")?;
        file.write_all(contents.as_bytes())
            .map_err(|_| "error.integration.config_write_failed")?;
        file.sync_all()
            .map_err(|_| "error.integration.config_write_failed")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&temporary, fs::Permissions::from_mode(file_mode))
                .map_err(|_| "error.integration.config_write_failed")?;
        }
        fs::rename(&temporary, path).map_err(|_| "error.integration.config_write_failed")?;
        Ok(())
    })();
    if temporary.exists() {
        let _ = fs::remove_file(temporary);
    }
    result
}

fn copy_new(source: &Path, destination: &Path) -> Result<(), String> {
    let metadata =
        fs::symlink_metadata(source).map_err(|_| "error.integration.asset_read_failed")?;
    if !metadata.file_type().is_file() {
        return Err("error.integration.asset_not_regular".into());
    }
    let mut input = fs::File::open(source).map_err(|_| "error.integration.asset_read_failed")?;
    let mut output_options = OpenOptions::new();
    output_options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        output_options.mode(metadata.permissions().mode() & 0o777);
    }
    let mut output = output_options
        .open(destination)
        .map_err(|_| "error.integration.asset_copy_failed")?;
    if std::io::copy(&mut input, &mut output).is_err() {
        drop(output);
        let _ = fs::remove_file(destination);
        return Err("error.integration.asset_copy_failed".into());
    }
    if output.sync_all().is_err() {
        drop(output);
        let _ = fs::remove_file(destination);
        return Err("error.integration.asset_copy_failed".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if fs::set_permissions(
            destination,
            fs::Permissions::from_mode(metadata.permissions().mode() & 0o777),
        )
        .is_err()
        {
            let _ = fs::remove_file(destination);
            return Err("error.integration.asset_copy_failed".into());
        }
    }
    Ok(())
}

fn canonical_game_root(game: &InstalledGame) -> Result<PathBuf, String> {
    let root = fs::canonicalize(&game.record.install_path)
        .map_err(|_| "error.game.folder_unavailable".to_owned())?;
    if !root.is_dir() {
        return Err("error.game.path_not_directory".into());
    }
    if root.as_path() != Path::new(&game.record.install_path) {
        return Err("error.game.path_changed".into());
    }
    Ok(root)
}

fn safe_relative(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let candidate = Path::new(relative);
    if candidate.is_absolute()
        || candidate
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err("error.integration.path_outside_game".into());
    }
    let joined = root.join(candidate);
    let resolved =
        fs::canonicalize(&joined).map_err(|_| "error.integration.file_missing".to_owned())?;
    if !resolved.starts_with(root) {
        return Err("error.integration.path_outside_game".into());
    }
    let meta =
        fs::symlink_metadata(&joined).map_err(|_| "error.integration.file_metadata_read_failed")?;
    if !meta.file_type().is_file() {
        return Err("error.integration.file_not_regular".into());
    }
    Ok(joined)
}

fn smoke_names(mode: &str) -> &'static [&'static str] {
    if mode == "native" {
        &["libsteam_api.so"]
    } else {
        &["steam_api.dll", "steam_api64.dll"]
    }
}

fn backup_for(target: &Path) -> Result<PathBuf, String> {
    let file = target
        .file_name()
        .ok_or("error.integration.backup_path_invalid")?
        .to_string_lossy();
    let (stem, extension) = file
        .rsplit_once('.')
        .ok_or("error.integration.backup_path_invalid")?;
    Ok(target.with_file_name(format!("{stem}_o.{extension}")))
}

fn smoke_config_backup_for(target: &Path) -> PathBuf {
    let mut name = target.as_os_str().to_os_string();
    name.push(".before-dlc-unlocker");
    PathBuf::from(name)
}

fn legacy_smoke_config_backup_for(target: &Path) -> PathBuf {
    let mut name = target.as_os_str().to_os_string();
    name.push(".before-content-inspector");
    PathBuf::from(name)
}

fn existing_smoke_config_backup_for(target: &Path) -> PathBuf {
    let current = smoke_config_backup_for(target);
    let legacy = legacy_smoke_config_backup_for(target);
    if current.exists() || !legacy.exists() {
        current
    } else {
        legacy
    }
}

#[derive(Clone)]
struct SmokeTarget {
    path: PathBuf,
    relative: String,
    config: PathBuf,
    active: bool,
}

fn find_smoke_target(
    state: &Backend,
    game: &InstalledGame,
    mode: &str,
) -> Result<Option<SmokeTarget>, String> {
    let root = canonical_game_root(game)?;
    let saved = if let Some(app_id) = game.record.app_id.as_deref() {
        state
            .database
            .lock()
            .map_err(|_| "error.database.unavailable")?
            .integration(app_id, &game.record.library_path)
    } else {
        None
    };
    if let Some(saved) = saved {
        if saved.mode == mode && saved.integration == "smoke" {
            if let Some(relative) = saved.target_relative_path {
                let path = safe_relative(&root, &relative)?;
                let config = path.parent().unwrap_or(&root).join("smoke.config.zon");
                let backup = backup_for(&path)?;
                let active = is_regular(&backup) && is_regular(&config);
                return Ok(Some(SmokeTarget {
                    path,
                    relative,
                    config,
                    active,
                }));
            }
        }
    }
    let accepted: HashSet<&str> = smoke_names(mode).iter().copied().collect();
    let mut candidates = Vec::new();
    for entry in WalkDir::new(&root).follow_links(false) {
        let entry = entry.map_err(|_| "error.integration.game_scan_failed")?;
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        if !accepted
            .iter()
            .any(|candidate| name.eq_ignore_ascii_case(candidate))
        {
            continue;
        }
        let path = entry.path().to_path_buf();
        let relative = path
            .strip_prefix(&root)
            .map_err(|_| "error.integration.path_outside_game".to_owned())?
            .to_string_lossy()
            .to_string();
        let config = path.parent().unwrap_or(&root).join("smoke.config.zon");
        let backup = backup_for(&path)?;
        candidates.push(SmokeTarget {
            path,
            relative,
            config: config.clone(),
            active: is_regular(&backup) && is_regular(&config),
        });
    }
    let installed: Vec<_> = candidates
        .iter()
        .filter(|item| item.active)
        .cloned()
        .collect();
    if installed.len() == 1 {
        return Ok(installed.into_iter().next());
    }
    if installed.len() > 1 {
        return Err("error.smoke.multiple_active_proxies".into());
    }
    if candidates.len() > 1 {
        return Err("error.smoke.multiple_steamworks_files".into());
    }
    Ok(candidates.into_iter().next())
}

fn read_smoke_config(path: &Path, template: &Path) -> Result<(String, u32), String> {
    match regular_text(path) {
        Ok(value) => Ok(value),
        Err(_) if !path.exists() => regular_text(template),
        Err(error) => Err(error),
    }
}

fn release_dir(state: &Backend, integration: &str) -> Result<PathBuf, String> {
    let name = if integration == "creamlinux" {
        "creamlinux"
    } else {
        "SmokeAPI"
    };
    let candidates = [
        state.release_root.join(name),
        state.release_root.join("dependencies").join(name),
    ];
    candidates
        .into_iter()
        .find(|path| path.is_dir())
        .ok_or_else(|| match integration {
            "creamlinux" => "error.cream.assets_missing".into(),
            _ => "error.smoke.assets_missing".into(),
        })
}

fn smoke_assets(state: &Backend, mode: &str, target: &Path) -> Result<(PathBuf, PathBuf), String> {
    let release = release_dir(state, "smoke")?;
    let target_name = target
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    let asset = if mode == "native" {
        let mut file = fs::File::open(target).map_err(|_| "error.smoke.steam_api_read_failed")?;
        use std::io::Read;
        let mut header = [0u8; 5];
        file.read_exact(&mut header)
            .map_err(|_| "error.smoke.steam_api_architecture_unknown".to_owned())?;
        if &header[..4] != b"\x7fELF" || !matches!(header[4], 1 | 2) {
            return Err("error.smoke.steam_api_format_unsupported".into());
        }
        if header[4] == 1 {
            "libsmoke32.so"
        } else {
            "libsmoke64.so"
        }
    } else if target_name == "steam_api64.dll" {
        "smoke64.dll"
    } else {
        "smoke32.dll"
    };
    let proxy = release.join(asset);
    let config = release.join("smoke.config.zon");
    if !is_regular(&proxy) || !is_regular(&config) {
        return Err("error.smoke.assets_incomplete".into());
    }
    Ok((proxy, config))
}

fn setup_smoke(
    state: &Backend,
    game: &InstalledGame,
    target: &SmokeTarget,
    mode: &str,
    overrides: &HashMap<String, String>,
    enabled: bool,
) -> Result<String, String> {
    let root = canonical_game_root(game)?;
    let (proxy, template) = smoke_assets(state, mode, &target.path)?;
    let (source, mode_bits) = read_smoke_config(&target.config, &template)?;
    let states = overrides.clone();
    let content = config::write_smoke_config(&source, &states, true)
        .map_err(|error| stable_error(error, "error.smoke.config_invalid"))?;
    let backup = backup_for(&target.path)?;
    let config_backup = smoke_config_backup_for(&target.config);
    if target.active {
        write_atomic(&target.config, &content, mode_bits)?;
        return Ok("message.smoke.config_updated".into());
    }
    if !enabled {
        return Ok(String::new());
    }
    if !target.path.starts_with(&root) {
        return Err("error.integration.path_outside_game".into());
    }
    if fs::symlink_metadata(&backup).is_ok() {
        return Err("error.smoke.proxy_backup_exists".into());
    }
    let had_config = fs::symlink_metadata(&target.config).is_ok();
    if had_config
        && (fs::symlink_metadata(&config_backup).is_ok()
            || fs::symlink_metadata(legacy_smoke_config_backup_for(&target.config)).is_ok())
    {
        return Err("error.smoke.config_backup_exists".into());
    }
    let staged = target.path.with_file_name(format!(
        ".{}.{}.tmp",
        target
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy(),
        uuid::Uuid::new_v4()
    ));
    copy_new(&proxy, &staged)?;
    if fs::rename(&target.path, &backup).is_err() {
        let _ = fs::remove_file(&staged);
        return Err("error.smoke.proxy_install_failed".into());
    }
    let mut replacement_installed = false;
    let result: Result<(), String> = (|| {
        fs::rename(&staged, &target.path).map_err(|_| "error.smoke.proxy_install_failed")?;
        replacement_installed = true;
        if had_config {
            copy_new(&target.config, &config_backup)?;
        }
        write_atomic(&target.config, &content, mode_bits)?;
        Ok(())
    })();
    if result.is_err() {
        if replacement_installed {
            let _ = fs::remove_file(&target.path);
        }
        let _ = fs::rename(&backup, &target.path);
        if !had_config {
            let _ = fs::remove_file(&target.config);
        } else if config_backup.exists() {
            let _ = fs::rename(&config_backup, &target.config);
        }
        let _ = fs::remove_file(staged);
        return Err("error.smoke.setup_failed".into());
    }
    Ok("message.smoke.setup_complete".into())
}

fn rollback_smoke_change(
    target: &SmokeTarget,
    was_active: bool,
    had_config: bool,
    previous_config: Option<(String, u32)>,
) -> Result<(), String> {
    if was_active {
        let (source, mode) = previous_config.ok_or("error.smoke.previous_config_missing")?;
        return write_atomic(&target.config, &source, mode);
    }

    let backup = backup_for(&target.path)?;
    if !is_regular(&backup) {
        return Err("error.smoke.proxy_backup_missing".into());
    }
    let config_backup = existing_smoke_config_backup_for(&target.config);
    if had_config {
        if !is_regular(&config_backup) {
            return Err("error.smoke.config_backup_missing".into());
        }
    }
    for path in [&target.path, &target.config] {
        match fs::symlink_metadata(path) {
            Ok(meta) if meta.file_type().is_file() => {}
            Ok(_) => {
                return Err("error.integration.rollback_target_not_regular".into());
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err("error.integration.rollback_failed".into()),
        }
    }
    fs::rename(&backup, &target.path).map_err(|_| "error.integration.rollback_failed")?;
    if had_config {
        fs::rename(&config_backup, &target.config)
            .map_err(|_| "error.integration.rollback_failed")?;
    } else if fs::symlink_metadata(&target.config).is_ok_and(|meta| meta.file_type().is_file()) {
        fs::remove_file(&target.config).map_err(|_| "error.integration.rollback_failed")?;
    }
    Ok(())
}

fn cream_existing_names(source: &str) -> HashMap<String, String> {
    let mut inside = false;
    let mut entries = HashMap::new();
    for line in source.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            inside = line.eq_ignore_ascii_case("[dlc]");
            continue;
        }
        if !inside || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some((id, name)) = line.split_once('=') {
            let id = id.trim();
            if !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()) {
                entries.insert(id.to_owned(), name.trim().to_owned());
            }
        }
    }
    entries
}

fn update_cream_config(
    path: &Path,
    template: &Path,
    dlcs: &[DlcEntry],
    changed_id: &str,
    enabled: bool,
) -> Result<(String, u32), String> {
    let (source, mode) = match regular_text(path) {
        Ok(existing) => existing,
        Err(_) if !path.exists() => regular_text(template)?,
        Err(error) => return Err(error),
    };
    let old_names = cream_existing_names(&source);
    let mut names = old_names;
    for dlc in dlcs {
        names.insert(dlc.app_id.clone(), dlc.name.clone());
    }
    let all_ids: Vec<String> = names.keys().cloned().collect();
    let states = config::read_cream_states(&source, &all_ids);
    let mut entries: Vec<_> = names
        .into_iter()
        .map(|(app_id, name)| config::DlcConfigEntry {
            enabled: if app_id == changed_id {
                enabled
            } else {
                states.get(&app_id).copied().unwrap_or(false)
            },
            app_id,
            name: if name.trim().is_empty() {
                "DLC".into()
            } else {
                name
            },
        })
        .collect();
    entries.sort_by(|left, right| left.app_id.cmp(&right.app_id));
    if enabled && !entries.iter().any(|entry| entry.app_id == changed_id) {
        let item = dlcs
            .iter()
            .find(|item| item.app_id == changed_id)
            .ok_or("error.dlc.not_found")?;
        entries.push(config::DlcConfigEntry {
            app_id: item.app_id.clone(),
            name: item.name.clone(),
            enabled: true,
        });
    }
    let output = config::write_cream_entries(&source, &entries)
        .map_err(|error| stable_error(error, "error.cream.config_invalid"))?;
    write_atomic(path, &output, mode)?;
    Ok((source, mode))
}

fn install_cream(
    state: &Backend,
    game: &InstalledGame,
    dlcs: &[DlcEntry],
    changed_id: &str,
) -> Result<String, String> {
    let release = release_dir(state, "creamlinux")?;
    let names = [
        "cream.sh",
        "cream_api.ini",
        "lib32Creamlinux.so",
        "lib64Creamlinux.so",
    ];
    for name in names {
        if !is_regular(&release.join(name)) {
            return Err("error.cream.asset_missing".into());
        }
    }
    let mut entries = vec![];
    for dlc in dlcs {
        if dlc.app_id == changed_id {
            entries.push(config::DlcConfigEntry {
                app_id: dlc.app_id.clone(),
                name: dlc.name.clone(),
                enabled: true,
            });
        }
    }
    if entries.is_empty() {
        return Err("error.dlc.not_found".into());
    }
    let template = fs::read_to_string(release.join("cream_api.ini"))
        .map_err(|_| "error.cream.config_template_unavailable")?;
    let configured = config::write_cream_entries(&template, &entries)
        .map_err(|error| stable_error(error, "error.cream.config_invalid"))?;
    let root = canonical_game_root(game)?;
    let mut created = Vec::new();
    let result = (|| {
        for name in names {
            let target = root.join(name);
            if name == "cream_api.ini" {
                let mut options = OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o644);
                }
                let mut file = options
                    .open(&target)
                    .map_err(|_| "error.cream.install_failed")?;
                created.push(target.clone());
                file.write_all(configured.as_bytes())
                    .map_err(|_| "error.cream.install_failed")?;
                file.sync_all().map_err(|_| "error.cream.install_failed")?;
            } else {
                copy_new(&release.join(name), &target)?;
            }
            if name != "cream_api.ini" {
                created.push(target);
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        for path in created {
            let _ = fs::remove_file(path);
        }
        return Err(stable_error(error, "error.cream.install_failed"));
    }
    Ok("message.cream.install_complete".into())
}

fn remove_cream_install(root: &Path) {
    for name in [
        "cream.sh",
        "cream_api.ini",
        "lib32Creamlinux.so",
        "lib64Creamlinux.so",
    ] {
        let path = root.join(name);
        if is_regular(&path) {
            let _ = fs::remove_file(path);
        }
    }
}

fn cream_eligible(game: &InstalledGame) -> bool {
    if game.record.source == "steam" {
        return game.record.install_path == game.steam_install_path.to_string_lossy();
    }
    game.record.steam_managed_path == Some(true)
}

fn store_game_integration(
    state: &Backend,
    game: &InstalledGame,
    mode: &str,
    integration: &str,
    target: Option<&str>,
) -> Result<(), String> {
    let app_id = game
        .record
        .app_id
        .as_deref()
        .ok_or("error.integration.steam_game_required")?;
    state
        .database
        .lock()
        .map_err(|_| "error.database.unavailable")?
        .save_integration(app_id, &game.record.library_path, mode, integration, target)
        .map_err(|error| stable_error(error, "error.database.integration_save_failed"))
}

fn active_integration(
    state: &Backend,
    game: &InstalledGame,
    mode: &str,
    integration: &str,
) -> Result<Option<GameIntegration>, String> {
    let app_id = game
        .record
        .app_id
        .as_deref()
        .ok_or("error.integration.steam_game_required")?;
    let db = state
        .database
        .lock()
        .map_err(|_| "error.database.unavailable")?;
    let saved = db.integration(app_id, &game.record.library_path);
    if saved
        .as_ref()
        .is_some_and(|item| item.mode != mode || item.integration != integration)
    {
        return Err("error.integration.conflict".into());
    }
    Ok(saved)
}

pub fn get_states(
    state: &Backend,
    game: &InstalledGame,
    mode: &str,
    integration: &str,
    ids: &[String],
    steam_installed_ids: &HashSet<String>,
) -> HashMap<String, bool> {
    let states: HashMap<String, bool> = ids.iter().map(|id| (id.clone(), false)).collect();
    if mode == "unknown"
        || (mode == "proton" && integration != "smoke")
        || !matches!(integration, "smoke" | "creamlinux")
    {
        return states;
    }
    let Ok(root) = canonical_game_root(game) else {
        return states;
    };
    if integration == "creamlinux" {
        let path = root.join("cream_api.ini");
        if let Ok((source, _)) = regular_text(&path) {
            return config::read_cream_states(&source, ids);
        }
        return states;
    }
    let Ok(Some(target)) = find_smoke_target(state, game, mode) else {
        return states;
    };
    if !target.active {
        return states;
    }
    if let Ok((source, _)) = regular_text(&target.config) {
        return config::read_smoke_effective_states(&source, ids, steam_installed_ids);
    }
    states
}

fn mutation_result(app_id: &str, enabled: bool) -> MutationResult {
    MutationResult {
        app_id: app_id.to_owned(),
        enabled,
        restart_required: false,
        setup: false,
        skipped: false,
        canceled: false,
        message_code: None,
    }
}

fn apply_one(
    state: &Backend,
    app_id: &str,
    library_path: &str,
    enabled: bool,
    details: &crate::model::GameDetails,
    dlc: &DlcEntry,
) -> Result<MutationResult, String> {
    let game = crate::commands::find_game_for_integration(state, app_id, library_path)
        .map_err(|error| stable_error(error, "error.game.unavailable"))?;
    let mode = details.mode.as_str();
    let integration = details.integration.as_str();
    if !matches!(mode, "native" | "proton") {
        return Err("error.game.mode_unknown".into());
    }
    if !matches!(integration, "creamlinux" | "smoke")
        || (mode == "proton" && integration != "smoke")
    {
        return Err("error.integration.unsupported_mode".into());
    }
    if enabled && dlc.steam_installed && integration == "creamlinux" {
        let mut result = mutation_result(&dlc.app_id, false);
        result.skipped = true;
        result.message_code = Some("message.dlc.official_steam_installation_skipped".into());
        return Ok(result);
    }
    if enabled {
        compat::assert_compatible(mode, app_id, integration)
            .map_err(|error| stable_error(error, "error.integration.incompatible_game"))?;
    }
    let saved = active_integration(state, &game, mode, integration)?;
    let mut result = mutation_result(&dlc.app_id, enabled);
    let root = canonical_game_root(&game)?;

    if integration == "creamlinux" {
        if mode != "native" {
            return Err("error.cream.native_only".into());
        }
        if enabled && !cream_eligible(&game) {
            return Err("error.cream.steam_game_required".into());
        }
        let config_path = root.join("cream_api.ini");
        let installed = is_regular(&root.join("cream.sh"))
            && is_regular(&config_path)
            && is_regular(&root.join("lib32Creamlinux.so"))
            && is_regular(&root.join("lib64Creamlinux.so"));
        if !installed && enabled {
            let mut library_files = Vec::new();
            for entry in WalkDir::new(&root).follow_links(false) {
                let entry = entry.map_err(|_| "error.game.file_scan_failed")?;
                if entry.file_type().is_file() && entry.file_name() == "libsteam_api.so" {
                    library_files.push(entry);
                }
            }
            if library_files.is_empty() {
                return Err("error.cream.steam_api_missing".into());
            }
            if library_files.len() > 1 {
                return Err("error.cream.multiple_steam_api_files".into());
            }
        }
        let launch_change = if enabled {
            Some(
                crate::launch_options::ensure_cream_launch_option(&game.steam_root, app_id)
                    .map_err(|error| {
                        stable_error(error, "error.cream.launch_options_update_failed")
                    })?,
            )
        } else {
            None
        };
        if !installed {
            if !enabled {
                return Ok(result);
            }
            let message = match install_cream(state, &game, &details.dlc, &dlc.app_id) {
                Ok(message) => message,
                Err(error) => {
                    if let Some(change) = &launch_change {
                        let _ = change.rollback();
                    }
                    return Err(error);
                }
            };
            if let Err(error) = store_game_integration(state, &game, mode, integration, None) {
                remove_cream_install(&root);
                if let Some(change) = &launch_change {
                    let _ = change.rollback();
                }
                return Err(error);
            }
            result.enabled = true;
            result.setup = true;
            result.restart_required = true;
            result.message_code = Some(message);
            return Ok(result);
        }
        let template = match release_dir(state, "creamlinux") {
            Ok(directory) => directory.join("cream_api.ini"),
            Err(error) => {
                if let Some(change) = &launch_change {
                    let _ = change.rollback();
                }
                return Err(error);
            }
        };
        let (previous_config, config_mode) = match update_cream_config(
            &config_path,
            &template,
            &details.dlc,
            &dlc.app_id,
            enabled,
        ) {
            Ok(previous) => previous,
            Err(error) => {
                if let Some(change) = &launch_change {
                    let _ = change.rollback();
                }
                return Err(error);
            }
        };
        if let Err(error) = store_game_integration(state, &game, mode, integration, None) {
            let _ = write_atomic(&config_path, &previous_config, config_mode);
            if let Some(change) = &launch_change {
                let _ = change.rollback();
            }
            return Err(error);
        }
        result.restart_required = true;
        return Ok(result);
    }

    let target =
        find_smoke_target(state, &game, mode)?.ok_or("error.smoke.steamworks_file_missing")?;
    if !target.active && !enabled {
        return Ok(result);
    }
    let had_config = match fs::symlink_metadata(&target.config) {
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => return Err("error.smoke.config_metadata_read_failed".into()),
    };
    let previous_config = if target.active {
        Some(
            regular_text(&target.config)
                .map_err(|error| stable_error(error, "error.smoke.config_read_failed"))?,
        )
    } else {
        None
    };
    let mut states = HashMap::new();
    if target.active {
        if let Ok((source, _)) = regular_text(&target.config) {
            for (id, status) in config::read_smoke_statuses(
                &source,
                &details
                    .dlc
                    .iter()
                    .map(|item| item.app_id.clone())
                    .collect::<Vec<_>>(),
            ) {
                states.insert(id, status);
            }
        }
    }
    states.insert(
        dlc.app_id.clone(),
        if enabled {
            "unlocked".into()
        } else {
            // `.original` delegates to Steam, so purchased DLC stays owned. `.locked`
            // forces Smoke to report it as unavailable in the game.
            "locked".into()
        },
    );
    let message_code = setup_smoke(state, &game, &target, mode, &states, enabled)?;
    let target_relative = target.relative.clone();
    if let Err(error) =
        store_game_integration(state, &game, mode, integration, Some(&target_relative))
    {
        if let Err(rollback_error) =
            rollback_smoke_change(&target, target.active, had_config, previous_config)
        {
            return Err(stable_error(
                rollback_error,
                "error.integration.rollback_failed",
            ));
        }
        return Err(stable_error(
            error,
            "error.database.integration_save_failed",
        ));
    }
    result.setup = !target.active;
    result.restart_required = true;
    if !message_code.is_empty() {
        result.message_code = Some(message_code);
    }
    if saved.is_none() && target.active {
        result.setup = false;
    }
    Ok(result)
}

pub fn set_dlc_enabled(
    state: &Backend,
    app_id: &str,
    library_path: &str,
    dlc_id: &str,
    enabled: bool,
) -> Result<MutationResult, String> {
    if !app_id.bytes().all(|byte| byte.is_ascii_digit())
        || !dlc_id.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err("error.dlc.app_id_invalid".into());
    }
    let _guard = state
        .mutation_lock
        .lock()
        .map_err(|_| "error.dlc.operation_busy".to_owned())?;
    let details = details_for_state(state, app_id, library_path, "en")
        .map_err(|error| stable_error(error, "error.game.details_unavailable"))?;
    let dlc = details
        .dlc
        .iter()
        .find(|entry| entry.app_id == dlc_id)
        .ok_or("error.dlc.not_found")?;
    let result = apply_one(state, app_id, library_path, enabled, &details, dlc)?;
    let _ = details_for_state(state, app_id, library_path, "en");
    Ok(result)
}

pub fn enable_all(
    state: &Backend,
    app_id: &str,
    library_path: &str,
) -> Result<BulkEnableResult, String> {
    let _guard: MutexGuard<'_, ()> = state
        .mutation_lock
        .lock()
        .map_err(|_| "error.dlc.operation_busy".to_owned())?;
    let details = details_for_state(state, app_id, library_path, "en")
        .map_err(|error| stable_error(error, "error.game.details_unavailable"))?;
    if details.dlc.is_empty() {
        return Err("error.dlc.none_available".into());
    }
    let mut results = Vec::with_capacity(details.dlc.len());
    for dlc in &details.dlc {
        results.push(apply_one(state, app_id, library_path, true, &details, dlc)?);
    }
    let skipped = results.iter().filter(|item| item.skipped).count();
    let message_code = if skipped > 0 {
        "message.dlc.bulk_enabled_with_official_skipped"
    } else {
        "message.dlc.bulk_enabled"
    };
    let _ = details_for_state(state, app_id, library_path, "en");
    Ok(BulkEnableResult {
        results,
        message_code: message_code.into(),
        canceled: false,
    })
}
