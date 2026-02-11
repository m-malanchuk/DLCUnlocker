use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::model::GameDirectory;

#[derive(Debug, Clone)]
pub struct GameIntegration {
    pub mode: String,
    pub integration: String,
    pub target_relative_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalGame {
    pub id: String,
    pub name: String,
    pub install_path: String,
    pub app_id: Option<String>,
    pub runtime_mode: String,
    pub integration: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamOverride {
    pub name: String,
    pub install_path: String,
    pub runtime_mode: Option<String>,
    pub integration: Option<String>,
}

pub struct Database {
    conn: Connection,
    filename: PathBuf,
}

impl Database {
    pub fn open(filename: impl AsRef<Path>) -> Result<Self, String> {
        let filename = filename.as_ref().to_path_buf();
        if let Some(parent) = filename.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create settings directory: {e}"))?;
        }
        let conn = Connection::open(&filename)
            .map_err(|e| format!("Failed to open SQLite database: {e}"))?;
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(|e| e.to_string())?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA busy_timeout=5000; PRAGMA foreign_keys=ON;",
        )
        .map_err(|e| e.to_string())?;
        let db = Self { conn, filename };
        db.schema()?;
        Ok(db)
    }

    fn schema(&self) -> Result<(), String> {
        self.conn.execute_batch(r#"
            CREATE TABLE IF NOT EXISTS app_settings (key TEXT PRIMARY KEY, value_json TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS steam_catalog_cache (app_id TEXT PRIMARY KEY, payload_json TEXT NOT NULL, fetched_at INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS game_integrations (
                app_id TEXT NOT NULL, library_path TEXT NOT NULL, mode TEXT NOT NULL, integration TEXT,
                target_relative_path TEXT, configured_at INTEGER NOT NULL, PRIMARY KEY(app_id, library_path));
            CREATE TABLE IF NOT EXISTS local_games (
                id TEXT PRIMARY KEY, name TEXT NOT NULL, install_path TEXT NOT NULL, steam_app_id TEXT,
                runtime_mode TEXT NOT NULL CHECK(runtime_mode IN ('native','proton')),
                integration TEXT NOT NULL CHECK(integration IN ('creamlinux','smoke')),
                created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS steam_game_overrides (
                game_key TEXT PRIMARY KEY, name TEXT NOT NULL, install_path TEXT NOT NULL,
                runtime_mode TEXT, integration TEXT, updated_at INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS game_dlc_state_cache (
                game_key TEXT NOT NULL, dlc_id TEXT NOT NULL, steam_installed INTEGER NOT NULL,
                integration_enabled INTEGER NOT NULL, integration TEXT NOT NULL, observed_at INTEGER NOT NULL,
                PRIMARY KEY(game_key, dlc_id));
            CREATE TABLE IF NOT EXISTS custom_game_directories (
                id TEXT PRIMARY KEY, name TEXT NOT NULL, name_key TEXT NOT NULL UNIQUE,
                created_at INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS game_directory_assignments (
                game_key TEXT PRIMARY KEY,
                directory_id TEXT NOT NULL REFERENCES custom_game_directories(id) ON DELETE CASCADE);
            CREATE TABLE IF NOT EXISTS app_metadata (key TEXT PRIMARY KEY, value TEXT NOT NULL);
        "#).map_err(|e| format!("Failed to create SQLite schema: {e}"))?;
        let columns = {
            let mut statement = self
                .conn
                .prepare("PRAGMA table_info(game_integrations)")
                .map_err(|e| e.to_string())?;
            let rows = statement
                .query_map([], |row| row.get::<_, String>(1))
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?
        };
        if !columns.iter().any(|c| c == "integration") {
            self.conn
                .execute(
                    "ALTER TABLE game_integrations ADD COLUMN integration TEXT",
                    [],
                )
                .map_err(|e| e.to_string())?;
            self.conn.execute("UPDATE game_integrations SET integration=CASE mode WHEN 'proton' THEN 'smoke' ELSE 'creamlinux' END WHERE integration IS NULL", []).map_err(|e| e.to_string())?;
        }
        self.conn
            .pragma_update(None, "user_version", 5)
            .map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.filename, fs::Permissions::from_mode(0o600))
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn setting(&self, key: &str) -> Option<String> {
        self.conn
            .query_row(
                "SELECT value_json FROM app_settings WHERE key=?",
                [key],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()
            .and_then(|v: String| serde_json::from_str::<String>(&v).ok())
    }
    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), String> {
        self.conn.execute("INSERT INTO app_settings(key,value_json) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json",
            params![key, serde_json::to_string(value).map_err(|e| e.to_string())?]).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_game_directories(&self) -> Result<Vec<GameDirectory>, String> {
        let mut statement = self
            .conn
            .prepare("SELECT id, name FROM custom_game_directories ORDER BY created_at, id")
            .map_err(|e| e.to_string())?;
        let mut directories = statement
            .query_map([], |row| {
                Ok(GameDirectory {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    game_keys: Vec::new(),
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        drop(statement);

        let directory_indexes = directories
            .iter()
            .enumerate()
            .map(|(index, directory)| (directory.id.clone(), index))
            .collect::<HashMap<_, _>>();
        let mut statement = self
            .conn
            .prepare(
                "SELECT directory_id, game_key FROM game_directory_assignments ORDER BY game_key",
            )
            .map_err(|e| e.to_string())?;
        let assignments = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|e| e.to_string())?;
        for assignment in assignments {
            let (directory_id, game_key) = assignment.map_err(|e| e.to_string())?;
            if let Some(index) = directory_indexes.get(&directory_id) {
                directories[*index].game_keys.push(game_key);
            }
        }
        Ok(directories)
    }

    pub fn create_game_directory(&self, name: &str) -> Result<GameDirectory, String> {
        let name = name.trim();
        let name_length = name.chars().count();
        if name_length == 0 {
            return Err("error.game_directories.name_required".into());
        }
        if name_length > 80 {
            return Err("error.game_directories.name_too_long".into());
        }
        if name.chars().any(char::is_control) {
            return Err("error.game_directories.name_invalid".into());
        }

        let name_key = name.to_lowercase();
        let already_exists: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM custom_game_directories WHERE name_key=?)",
                [&name_key],
                |row| row.get(0),
            )
            .map_err(|_| "error.game_directories.create_failed")?;
        if already_exists {
            return Err("error.game_directories.name_duplicate".into());
        }

        let id = uuid::Uuid::new_v4().to_string();
        self.conn
            .execute(
                "INSERT INTO custom_game_directories(id, name, name_key, created_at) VALUES(?, ?, ?, ?)",
                params![id, name, name_key, now_ms()],
            )
            .map_err(|_| "error.game_directories.create_failed")?;
        Ok(GameDirectory {
            id,
            name: name.to_owned(),
            game_keys: Vec::new(),
        })
    }

    pub fn set_game_directory(
        &self,
        game_key: &str,
        directory_id: Option<&str>,
    ) -> Result<Vec<GameDirectory>, String> {
        match directory_id {
            Some(directory_id) if directory_id.trim().is_empty() => {
                return Err("error.game_directories.target_invalid".into());
            }
            Some(directory_id) => {
                let exists: bool = self
                    .conn
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM custom_game_directories WHERE id=?)",
                        [directory_id],
                        |row| row.get(0),
                    )
                    .map_err(|_| "error.game_directories.assignment_failed")?;
                if !exists {
                    return Err("error.game_directories.target_missing".into());
                }
                self.conn
                    .execute(
                        "INSERT INTO game_directory_assignments(game_key, directory_id) VALUES(?, ?) ON CONFLICT(game_key) DO UPDATE SET directory_id=excluded.directory_id",
                        params![game_key, directory_id],
                    )
                    .map_err(|_| "error.game_directories.assignment_failed")?;
            }
            None => {
                self.conn
                    .execute(
                        "DELETE FROM game_directory_assignments WHERE game_key=?",
                        [game_key],
                    )
                    .map_err(|_| "error.game_directories.assignment_failed")?;
            }
        }
        self.list_game_directories()
    }

    pub fn get_catalog(&self, app_id: &str) -> Option<(serde_json::Value, i64)> {
        self.conn
            .query_row(
                "SELECT payload_json,fetched_at FROM steam_catalog_cache WHERE app_id=?",
                [app_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()
            .ok()
            .flatten()
            .and_then(|(json, at)| serde_json::from_str(&json).ok().map(|value| (value, at)))
    }
    pub fn save_catalog(
        &self,
        app_id: &str,
        payload: &serde_json::Value,
        fetched_at: i64,
    ) -> Result<(), String> {
        self.conn.execute("INSERT INTO steam_catalog_cache(app_id,payload_json,fetched_at) VALUES(?,?,?) ON CONFLICT(app_id) DO UPDATE SET payload_json=excluded.payload_json,fetched_at=excluded.fetched_at",
            params![app_id, payload.to_string(), fetched_at]).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn integration(&self, app_id: &str, library: &str) -> Option<GameIntegration> {
        self.conn.query_row("SELECT mode,integration,target_relative_path FROM game_integrations WHERE app_id=? AND library_path=?", params![app_id, library], |r| {
            let mode: String = r.get(0)?;
            let integration: Option<String> = r.get(1)?;
            Ok(GameIntegration { integration: integration.unwrap_or_else(|| if mode == "proton" { "smoke" } else { "creamlinux" }.into()), mode, target_relative_path: r.get(2)? })
        }).optional().ok().flatten()
    }
    pub fn save_integration(
        &self,
        app_id: &str,
        library: &str,
        mode: &str,
        integration: &str,
        target: Option<&str>,
    ) -> Result<(), String> {
        self.conn.execute("INSERT INTO game_integrations(app_id,library_path,mode,integration,target_relative_path,configured_at) VALUES(?,?,?,?,?,?) ON CONFLICT(app_id,library_path) DO UPDATE SET mode=excluded.mode,integration=excluded.integration,target_relative_path=excluded.target_relative_path,configured_at=excluded.configured_at",
            params![app_id, library, mode, integration, target, now_ms()]).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn local_games(&self) -> Result<Vec<LocalGame>, String> {
        let mut stmt = self.conn.prepare("SELECT id,name,install_path,steam_app_id,runtime_mode,integration FROM local_games ORDER BY name COLLATE NOCASE,created_at").map_err(|e| e.to_string())?;
        stmt.query_map([], |r| {
            Ok(LocalGame {
                id: r.get(0)?,
                name: r.get(1)?,
                install_path: r.get(2)?,
                app_id: r.get(3)?,
                runtime_mode: r.get(4)?,
                integration: r.get(5)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
    }
    pub fn save_local_game(&self, game: &LocalGame) -> Result<(), String> {
        let now = now_ms();
        self.conn.execute("INSERT INTO local_games(id,name,install_path,steam_app_id,runtime_mode,integration,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET name=excluded.name,install_path=excluded.install_path,steam_app_id=excluded.steam_app_id,runtime_mode=excluded.runtime_mode,integration=excluded.integration,updated_at=excluded.updated_at",
            params![game.id,game.name,game.install_path,game.app_id,game.runtime_mode,game.integration,now,now]).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn steam_override(&self, key: &str) -> Option<SteamOverride> {
        self.conn.query_row("SELECT name,install_path,runtime_mode,integration FROM steam_game_overrides WHERE game_key=?", [key], |r| Ok(SteamOverride {name:r.get(0)?,install_path:r.get(1)?,runtime_mode:r.get(2)?,integration:r.get(3)?})).optional().ok().flatten()
    }
    pub fn save_steam_override(&self, key: &str, value: &SteamOverride) -> Result<(), String> {
        self.conn.execute("INSERT INTO steam_game_overrides(game_key,name,install_path,runtime_mode,integration,updated_at) VALUES(?,?,?,?,?,?) ON CONFLICT(game_key) DO UPDATE SET name=excluded.name,install_path=excluded.install_path,runtime_mode=excluded.runtime_mode,integration=excluded.integration,updated_at=excluded.updated_at",
            params![key,value.name,value.install_path,value.runtime_mode,value.integration,now_ms()]).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn save_dlc_states(
        &self,
        game_key: &str,
        integration: &str,
        items: &[(String, bool, bool)],
    ) -> Result<(), String> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        let now = now_ms();
        for (id, steam, active) in items {
            tx.execute("INSERT INTO game_dlc_state_cache(game_key,dlc_id,steam_installed,integration_enabled,integration,observed_at) VALUES(?,?,?,?,?,?) ON CONFLICT(game_key,dlc_id) DO UPDATE SET steam_installed=excluded.steam_installed,integration_enabled=excluded.integration_enabled,integration=excluded.integration,observed_at=excluded.observed_at",
                params![game_key,id,*steam as i32,*active as i32,integration,now]).map_err(|e|e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn close(self) {
        drop(self);
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}
