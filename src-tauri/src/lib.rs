mod appinfo;
mod commands;
mod compat;
mod db;
pub mod integrations;
mod launch_options;
mod library;
mod model;
mod store;
mod vdf;

use db::Database;
use library::InstalledGame;
use std::{
    collections::HashMap,
    fs,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

const APP_DIRECTORY_NAME: &str = "dlc-unlocker";
const DATABASE_FILE_NAME: &str = "dlc-unlocker.sqlite";
const LEGACY_APP_DIRECTORY_NAME: &str = "steam-dlc-inspector";
const LEGACY_DATABASE_FILE_NAME: &str = "steam-content-inspector.sqlite";

#[cfg(target_os = "linux")]
fn migrate_local_data_directory() {
    let data_root = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .map(|home| home.join(".local/share"))
        });
    let Some(data_root) = data_root else {
        return;
    };

    let legacy = data_root.join(LEGACY_APP_DIRECTORY_NAME);
    let current = data_root.join(APP_DIRECTORY_NAME);
    if current.exists() || !legacy.is_dir() {
        return;
    }

    if let Err(error) = fs::rename(legacy, current) {
        eprintln!("Could not migrate previous local data for DLC Unlocker: {error}");
    }
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

fn migrate_sqlite_file(source: &Path, destination: &Path) -> io::Result<()> {
    if !fs::symlink_metadata(source).is_ok_and(|metadata| metadata.file_type().is_file())
        || destination.exists()
    {
        return Ok(());
    }

    let mut moved_sidecars: Vec<(PathBuf, PathBuf)> = Vec::new();
    for suffix in ["-wal", "-shm", "-journal"] {
        let old_sidecar = append_suffix(source, suffix);
        if !old_sidecar.exists() {
            continue;
        }

        let new_sidecar = append_suffix(destination, suffix);
        if new_sidecar.exists() {
            for (old, new) in moved_sidecars.into_iter().rev() {
                let _ = fs::rename(new, old);
            }
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Database migration sidecar already exists",
            ));
        }

        if let Err(error) = fs::rename(&old_sidecar, &new_sidecar) {
            for (old, new) in moved_sidecars.into_iter().rev() {
                let _ = fs::rename(new, old);
            }
            return Err(error);
        }
        moved_sidecars.push((old_sidecar, new_sidecar));
    }

    if let Err(error) = fs::rename(source, destination) {
        for (old, new) in moved_sidecars.into_iter().rev() {
            let _ = fs::rename(new, old);
        }
        return Err(error);
    }
    Ok(())
}

fn database_path(config_root: &Path) -> io::Result<PathBuf> {
    let config_dir = config_root.join(APP_DIRECTORY_NAME);
    let legacy_config_dir = config_root.join(LEGACY_APP_DIRECTORY_NAME);

    if !config_dir.exists() && legacy_config_dir.is_dir() {
        fs::rename(&legacy_config_dir, &config_dir)?;
    }
    fs::create_dir_all(&config_dir)?;

    let destination = config_dir.join(DATABASE_FILE_NAME);
    if destination.exists() {
        return Ok(destination);
    }

    let legacy_paths = [
        config_root.join(LEGACY_DATABASE_FILE_NAME),
        config_dir.join(LEGACY_DATABASE_FILE_NAME),
        legacy_config_dir.join(LEGACY_DATABASE_FILE_NAME),
    ];
    for legacy_path in legacy_paths {
        if legacy_path.exists() {
            migrate_sqlite_file(&legacy_path, &destination)?;
            break;
        }
    }

    Ok(destination)
}

#[derive(Clone)]
pub struct Backend {
    pub database: Arc<Mutex<Database>>,
    pub installed_games: Arc<Mutex<HashMap<String, InstalledGame>>>,
    pub steam_client: reqwest::blocking::Client,
    pub release_root: PathBuf,
    pub mutation_lock: Arc<Mutex<()>>,
}

impl Backend {
    fn new(database: Database, release_root: PathBuf) -> Result<Self, String> {
        Ok(Self {
            database: Arc::new(Mutex::new(database)),
            installed_games: Arc::new(Mutex::new(HashMap::new())),
            steam_client: store::client()?,
            release_root,
            mutation_lock: Arc::new(Mutex::new(())),
        })
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    use tauri::Manager;
    #[cfg(target_os = "linux")]
    migrate_local_data_directory();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            if let Some(window) = app.get_webview_window("main") {
                let icon =
                    tauri::image::Image::new(include_bytes!("../icons/128x128.rgba"), 128, 128);
                window.set_icon(icon)?;
            }

            let database_path = database_path(&app.path().config_dir()?)?;
            let database = Database::open(database_path).map_err(std::io::Error::other)?;
            let dev_release_root =
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dependencies");
            let resource_dir = app.path().resource_dir().ok().and_then(|path| {
                if path.join("SmokeAPI").is_dir() || path.join("creamlinux").is_dir() {
                    Some(path)
                } else if path.join("dependencies/SmokeAPI").is_dir()
                    || path.join("dependencies/creamlinux").is_dir()
                {
                    Some(path.join("dependencies"))
                } else {
                    None
                }
            });
            let release_root = resource_dir.unwrap_or(dev_release_root);
            app.manage(Backend::new(database, release_root).map_err(std::io::Error::other)?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::scan_library,
            commands::list_game_directories,
            commands::create_game_directory,
            commands::set_game_directory,
            commands::choose_steam_root,
            commands::choose_game_folder,
            commands::search_steam_games,
            commands::save_local_game,
            commands::save_steam_game,
            commands::get_game_details,
            commands::enable_dlc,
            commands::set_dlc_enabled,
            commands::open_dlc_management,
            commands::open_steam_store_page,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Tauri application");
}
