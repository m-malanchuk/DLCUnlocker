use crate::{
    Backend, compat,
    db::{LocalGame, SteamOverride},
    library::{self, InstalledGame},
    model::{
        BulkEnableResult, DlcEntry, GameDetails, GameDirectory, LocalGameInput, MutationResult,
        OpenResult, SelectedFolder, SelectedRoot, SteamGameInput, SteamSearchResult,
    },
    store,
};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use tokio::sync::oneshot;

async fn select_folder(app: &AppHandle, title: &str, default: Option<&str>) -> Option<PathBuf> {
    let (sender, receiver) = oneshot::channel();
    let mut dialog = app.dialog().file().set_title(title);
    if let Some(path) = default {
        dialog = dialog.set_directory(path);
    }
    dialog.pick_folder(move |selected| {
        let path = selected.and_then(|file| file.into_path().ok());
        let _ = sender.send(path);
    });
    receiver.await.ok().flatten()
}

#[tauri::command]
pub fn scan_library(state: State<'_, Backend>) -> Result<crate::model::ScanResult, String> {
    let (result, games) = {
        let db = state
            .database
            .lock()
            .map_err(|_| "error.database.unavailable")?;
        library::scan(&db).map_err(|_| "error.library.scan_failed")?
    };
    *state
        .installed_games
        .lock()
        .map_err(|_| "error.game_list.unavailable")? = games;
    Ok(result)
}

#[tauri::command]
pub fn list_game_directories(state: State<'_, Backend>) -> Result<Vec<GameDirectory>, String> {
    state
        .database
        .lock()
        .map_err(|_| "error.database.unavailable")?
        .list_game_directories()
        .map_err(|_| "error.game_directories.load_failed".into())
}

#[tauri::command]
pub fn create_game_directory(
    name: String,
    state: State<'_, Backend>,
) -> Result<GameDirectory, String> {
    state
        .database
        .lock()
        .map_err(|_| "error.database.unavailable")?
        .create_game_directory(&name)
}

#[tauri::command]
pub fn set_game_directory(
    selection_key: String,
    directory_id: Option<String>,
    state: State<'_, Backend>,
) -> Result<Vec<GameDirectory>, String> {
    let game_exists = state
        .installed_games
        .lock()
        .map_err(|_| "error.game_list.unavailable")?
        .contains_key(&selection_key);
    if !game_exists {
        return Err("error.game_list.game_not_found".into());
    }

    state
        .database
        .lock()
        .map_err(|_| "error.database.unavailable")?
        .set_game_directory(&selection_key, directory_id.as_deref())
}

#[tauri::command]
pub async fn choose_steam_root(
    app: AppHandle,
    title: String,
    state: State<'_, Backend>,
) -> Result<SelectedRoot, String> {
    let previous = state
        .database
        .lock()
        .map_err(|_| "error.database.unavailable")?
        .setting("selectedSteamRoot");
    let Some(path) = select_folder(&app, &title, previous.as_deref()).await else {
        return Ok(SelectedRoot {
            canceled: true,
            steam_root: None,
        });
    };
    let root = library::resolve_steam_root(&path)?;
    state
        .database
        .lock()
        .map_err(|_| "error.database.unavailable")?
        .set_setting("selectedSteamRoot", &root.display().to_string())
        .map_err(|_| "error.settings.save_steam_root_failed")?;
    Ok(SelectedRoot {
        canceled: false,
        steam_root: Some(root.display().to_string()),
    })
}

#[tauri::command]
pub async fn choose_game_folder(
    app: AppHandle,
    default_path: Option<String>,
    title: String,
) -> Result<SelectedFolder, String> {
    let Some(path) = select_folder(&app, &title, default_path.as_deref()).await else {
        return Ok(SelectedFolder {
            canceled: true,
            install_path: None,
        });
    };
    Ok(SelectedFolder {
        canceled: false,
        install_path: Some(path.display().to_string()),
    })
}

#[tauri::command]
pub fn search_steam_games(
    term: String,
    locale: String,
    state: State<'_, Backend>,
) -> Result<Vec<SteamSearchResult>, String> {
    store::search_games(&state.steam_client, &term, &locale)
        .map_err(|_| "error.steam.search_failed".into())
}

fn validate_game(
    name: &str,
    install_path: &str,
    mode: &str,
    integration: &str,
    app_id: Option<&str>,
) -> Result<PathBuf, String> {
    if name.trim().is_empty() || name.trim().chars().count() > 160 {
        return Err("error.game.name_invalid".into());
    }
    if !matches!(mode, "native" | "proton") {
        return Err("error.game.runtime_invalid".into());
    }
    if !matches!(integration, "creamlinux" | "smoke")
        || (mode == "proton" && integration != "smoke")
    {
        return Err("error.game.integration_invalid".into());
    }
    if app_id.is_some_and(|id| !id.is_empty() && !id.bytes().all(|c| c.is_ascii_digit())) {
        return Err("error.steam.app_id_invalid".into());
    }
    let canonical =
        fs::canonicalize(install_path.trim()).map_err(|_| "error.game.folder_not_found")?;
    if !canonical.is_dir() {
        return Err("error.game.path_not_directory".into());
    }
    Ok(canonical)
}

#[tauri::command]
pub fn save_local_game(
    record: LocalGameInput,
    state: State<'_, Backend>,
) -> Result<LocalGame, String> {
    let id = record
        .id
        .filter(|s| s.len() == 36 && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let path = validate_game(
        &record.name,
        &record.install_path,
        &record.runtime_mode,
        &record.integration,
        record.app_id.as_deref(),
    )?;
    let game = LocalGame {
        id,
        name: record.name.trim().into(),
        install_path: path.display().to_string(),
        app_id: record.app_id.filter(|v| !v.is_empty()),
        runtime_mode: record.runtime_mode,
        integration: record.integration,
    };
    state
        .database
        .lock()
        .map_err(|_| "error.database.unavailable")?
        .save_local_game(&game)
        .map_err(|_| "error.game.save_local_failed")?;
    Ok(game)
}

#[tauri::command]
pub fn save_steam_game(
    selection_key: String,
    record: SteamGameInput,
    state: State<'_, Backend>,
) -> Result<bool, String> {
    let game = {
        let games = state
            .installed_games
            .lock()
            .map_err(|_| "error.game_list.unavailable")?;
        games
            .get(&selection_key)
            .cloned()
            .ok_or("error.game_list.game_not_found")?
    };
    if game.record.source != "steam" {
        return Err("error.game.steam_card_not_found".into());
    }
    let app_id = game.record.app_id.as_deref();
    let path = validate_game(
        &record.name,
        &record.install_path,
        &record.runtime_mode,
        &record.integration,
        app_id,
    )?;
    let value = SteamOverride {
        name: record.name.trim().into(),
        install_path: path.display().to_string(),
        runtime_mode: Some(record.runtime_mode),
        integration: Some(record.integration),
    };
    state
        .database
        .lock()
        .map_err(|_| "error.database.unavailable")?
        .save_steam_override(&selection_key, &value)
        .map_err(|_| "error.game.save_steam_failed")?;
    Ok(true)
}

fn find_game(state: &Backend, app_id: &str, library_path: &str) -> Result<InstalledGame, String> {
    if !app_id.bytes().all(|c| c.is_ascii_digit()) {
        return Err("error.game.selection_invalid".into());
    }
    let key = format!("{library_path}\0{app_id}");
    state
        .installed_games
        .lock()
        .map_err(|_| "error.game_list.unavailable")?
        .get(&key)
        .cloned()
        .ok_or_else(|| "error.game_list.game_not_found".into())
}

pub(crate) fn find_game_for_integration(
    state: &Backend,
    app_id: &str,
    library_path: &str,
) -> Result<InstalledGame, String> {
    find_game(state, app_id, library_path)
}

fn value_has_dlc_id(value: &Value, dlc_id: &str) -> bool {
    match value {
        Value::Object(object) => object.iter().any(|(key, child)| {
            if key.eq_ignore_ascii_case("dlcappid") {
                child.as_str().is_some_and(|id| id == dlc_id)
                    || child.as_u64().is_some_and(|id| id.to_string() == dlc_id)
            } else {
                value_has_dlc_id(child, dlc_id)
            }
        }),
        Value::Array(values) => values.iter().any(|item| value_has_dlc_id(item, dlc_id)),
        _ => false,
    }
}

fn get_case_insensitive<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value
        .as_object()?
        .iter()
        .find(|(candidate, _)| candidate.eq_ignore_ascii_case(key))
        .map(|(_, value)| value)
}

fn collect_text_values(value: &Value, output: &mut Vec<String>) {
    match value {
        Value::Array(values) => {
            for value in values {
                collect_text_values(value, output)
            }
        }
        Value::String(value) => output.extend(
            value
                .to_lowercase()
                .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';'))
                .filter(|part| !part.is_empty())
                .map(str::to_owned),
        ),
        Value::Number(value) => output.push(value.to_string().to_lowercase()),
        _ => (),
    }
}

fn depot_applies_to_mode(depot: &Value, mode: &str) -> bool {
    if mode == "unknown" {
        return true;
    }
    let config = get_case_insensitive(depot, "config");
    let os_list = config
        .and_then(|value| get_case_insensitive(value, "oslist"))
        .or_else(|| get_case_insensitive(depot, "oslist"));
    let Some(os_list) = os_list else { return true };
    let mut values = Vec::new();
    collect_text_values(os_list, &mut values);
    if values.is_empty() {
        return true;
    }
    let expected = if mode == "proton" { "windows" } else { "linux" };
    values.iter().any(|value| value == expected)
}

fn read_installed_depot_ids(library: &Path, app_id: &str) -> (bool, HashSet<String>) {
    let mut depots = HashSet::new();
    if library.as_os_str().is_empty() {
        return (false, depots);
    }
    let path = library
        .join("steamapps")
        .join(format!("appmanifest_{app_id}.acf"));
    let state = fs::read_to_string(path)
        .ok()
        .and_then(|source| crate::vdf::parse(&source).ok())
        .and_then(|document| crate::vdf::get(&document, "AppState").cloned());
    let Some(state) = state else {
        return (false, depots);
    };
    if crate::vdf::get_str(&state, "appid") != Some(app_id) {
        return (false, depots);
    }
    if let Some(installed) = crate::vdf::get(&state, "InstalledDepots").and_then(Value::as_object) {
        for id in installed
            .keys()
            .filter(|id| id.bytes().all(|byte| byte.is_ascii_digit()))
        {
            depots.insert(id.clone());
        }
    }
    (!depots.is_empty(), depots)
}

fn read_steam_installed(
    game: &InstalledGame,
    ids: &[String],
    mode: &str,
) -> (HashMap<String, bool>, bool) {
    let mut installed_depots: HashSet<String> = game.record.depot_ids.iter().cloned().collect();
    let mut installed_dlc_apps = HashSet::new();
    for id in ids {
        let (installed, depots) = read_installed_depot_ids(&game.manifest_library_path, id);
        if installed {
            installed_dlc_apps.insert(id.clone());
        }
        installed_depots.extend(depots);
    }
    let mut requested = ids.to_vec();
    let game_id = game.record.app_id.clone().unwrap_or_default();
    if !game_id.is_empty() && !requested.contains(&game_id) {
        requested.push(game_id.clone());
    }
    let (appinfo, appinfo_error) = match crate::appinfo::read_records(&game.steam_root, &requested)
    {
        Ok(records) => (records, false),
        Err(_) => (HashMap::new(), true),
    };
    let game_info = appinfo
        .get(&game_id)
        .and_then(|record| record.info.as_ref())
        .or(game.app_info.as_ref());
    let appinfo_unavailable = appinfo_error || game_info.is_none();
    let game_depots = game_info
        .and_then(|info| get_case_insensitive(info, "depots"))
        .and_then(Value::as_object);
    let result = ids
        .iter()
        .map(|id| {
            let separate = installed_dlc_apps.contains(id);
            let mut mapped = false;
            if let Some(depots) = game_depots {
                mapped |= depots.iter().any(|(depot_id, depot)| {
                    depot_id.bytes().all(|byte| byte.is_ascii_digit())
                        && installed_depots.contains(depot_id)
                        && value_has_dlc_id(depot, id)
                        && depot_applies_to_mode(depot, mode)
                });
            }
            if let Some(dlc_depots) = appinfo
                .get(id)
                .and_then(|record| record.info.as_ref())
                .and_then(|info| get_case_insensitive(info, "depots"))
                .and_then(Value::as_object)
            {
                mapped |= dlc_depots.iter().any(|(depot_id, depot)| {
                    depot_id.bytes().all(|byte| byte.is_ascii_digit())
                        && installed_depots.contains(depot_id)
                        && depot_applies_to_mode(depot, mode)
                });
            }
            (id.clone(), separate || mapped)
        })
        .collect();
    (result, appinfo_unavailable)
}

fn integration_states(
    state: &Backend,
    game: &InstalledGame,
    mode: &str,
    integration: &str,
    ids: &[String],
    steam_installed_ids: &HashSet<String>,
) -> HashMap<String, bool> {
    crate::integrations::get_states(state, game, mode, integration, ids, steam_installed_ids)
}

#[tauri::command]
pub(crate) fn details_for_state(
    state: &Backend,
    app_id: &str,
    library_path: &str,
    locale: &str,
) -> Result<GameDetails, String> {
    let game = find_game(state, app_id, library_path)?;
    let catalog = {
        let db = state
            .database
            .lock()
            .map_err(|_| "error.database.unavailable")?;
        store::get_details(&db, &state.steam_client, app_id, &game.record.name, locale)
    };
    let (mode, mode_reason, runtime_label) = compat::resolve_mode(
        &game.steam_root,
        app_id,
        catalog.platforms.pointer("/linux").and_then(Value::as_bool) == Some(true),
        game.record.mode_override.as_deref(),
    );
    let integration = game.record.integration_choice.clone().unwrap_or_else(|| {
        if mode == "proton" {
            "smoke".into()
        } else {
            "creamlinux".into()
        }
    });
    let ids: Vec<String> = catalog.dlc.iter().map(|(id, _, _)| id.clone()).collect();
    let (installed, app_info_unavailable) = read_steam_installed(&game, &ids, &mode);
    let steam_installed_ids = installed
        .iter()
        .filter_map(|(id, is_installed)| is_installed.then(|| id.clone()))
        .collect::<HashSet<_>>();
    let active = integration_states(
        state,
        &game,
        &mode,
        &integration,
        &ids,
        &steam_installed_ids,
    );
    let mut dlc = Vec::new();
    let mut cache = Vec::new();
    for (id, name, name_available) in catalog.dlc {
        let steam = installed.get(&id).copied().unwrap_or(false);
        let enabled = active.get(&id).copied().unwrap_or(false);
        cache.push((id.clone(), steam, enabled));
        let status = if steam {
            "steam-installed"
        } else if enabled {
            "integration-active"
        } else {
            "inactive"
        };
        dlc.push(DlcEntry {
            app_id: id,
            name,
            name_available,
            steam_installed: steam,
            integration_enabled: enabled,
            enabled,
            status: status.into(),
        });
    }
    state
        .database
        .lock()
        .map_err(|_| "error.database.unavailable")?
        .save_dlc_states(&game.record.selection_key, &integration, &cache)
        .map_err(|_| "error.dlc.state_cache_save_failed")?;
    let compatibility = compat::integration_compatibility(&mode, app_id, &integration);
    Ok(GameDetails {
        app_id: app_id.to_string(),
        name: catalog.name,
        source: game.record.source.clone(),
        steam_linked: true,
        local_game_id: game.record.local_game_id.clone(),
        mode,
        mode_reason,
        runtime_label,
        integration,
        integration_compatibility: compatibility,
        install_path: game.record.install_path.clone(),
        library_path: game.record.library_path.clone(),
        build_id: game.record.build_id.clone(),
        dlc,
        dlc_refresh_error: catalog.error,
        catalog_is_stale: catalog.stale,
        catalog_unavailable: catalog.unavailable,
        app_info_unavailable,
    })
}

#[tauri::command]
pub async fn get_game_details(
    app_id: String,
    library_path: String,
    locale: String,
    state: State<'_, Backend>,
) -> Result<GameDetails, String> {
    let backend = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        details_for_state(&backend, &app_id, &library_path, &locale)
    })
    .await
    .map_err(|_| "game.loadingError".to_owned())?
}

#[tauri::command]
pub async fn open_steam_store_page(app: AppHandle, app_id: String) -> Result<OpenResult, String> {
    if !app_id.bytes().all(|c| c.is_ascii_digit()) {
        return Err("error.steam.app_id_invalid".into());
    }
    app.opener()
        .open_url(
            format!("https://store.steampowered.com/app/{app_id}/"),
            None::<String>,
        )
        .map_err(|_| "error.steam.store_page_open_failed")?;
    Ok(OpenResult { opened: true })
}

#[tauri::command]
pub fn open_dlc_management(
    app_id: String,
    library_path: String,
    state: State<'_, Backend>,
    app: AppHandle,
) -> Result<OpenResult, String> {
    let game = find_game(&state, &app_id, &library_path)?;
    app.opener()
        .open_url(
            format!(
                "steam://openurl/https://store.steampowered.com/dlc/{}/",
                game.record.app_id.unwrap_or(app_id)
            ),
            None::<String>,
        )
        .map_err(|_| "error.steam.dlc_page_open_failed")?;
    Ok(OpenResult { opened: true })
}

#[tauri::command]
pub fn set_dlc_enabled(
    app_id: String,
    library_path: String,
    dlc_id: String,
    enabled: bool,
    state: State<'_, Backend>,
) -> Result<MutationResult, String> {
    crate::integrations::set_dlc_enabled(&state, &app_id, &library_path, &dlc_id, enabled)
}

#[tauri::command]
pub fn enable_dlc(
    app_id: String,
    library_path: String,
    state: State<'_, Backend>,
) -> Result<BulkEnableResult, String> {
    crate::integrations::enable_all(&state, &app_id, &library_path)
}
