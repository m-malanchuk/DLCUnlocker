use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub path: String,
    pub message_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameRecord {
    pub app_id: Option<String>,
    pub name: String,
    pub library_path: String,
    pub install_path: String,
    pub build_id: String,
    #[serde(default)]
    pub depot_ids: Vec<String>,
    #[serde(default)]
    pub depot_manifests: BTreeMap<String, String>,
    #[serde(default = "unknown_runtime_mode")]
    pub runtime_mode: String,
    pub selection_key: String,
    pub source: String,
    pub local_game_id: Option<String>,
    pub mode_override: Option<String>,
    pub integration_choice: Option<String>,
    pub steam_install_path: Option<String>,
    pub steam_managed_path: Option<bool>,
}

fn unknown_runtime_mode() -> String {
    "unknown".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDirectory {
    pub id: String,
    pub name: String,
    pub game_keys: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub roots: Vec<String>,
    pub libraries: Vec<String>,
    pub games: Vec<GameRecord>,
    pub notices: Vec<Notice>,
    pub unclassified_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamSearchResult {
    pub app_id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalGameInput {
    pub id: Option<String>,
    pub name: String,
    pub install_path: String,
    pub app_id: Option<String>,
    pub runtime_mode: String,
    pub integration: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamGameInput {
    pub name: String,
    pub install_path: String,
    pub runtime_mode: String,
    pub integration: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DlcEntry {
    pub app_id: String,
    pub name: String,
    pub name_available: bool,
    pub steam_installed: bool,
    pub integration_enabled: bool,
    pub enabled: bool,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationCompatibility {
    pub integration: Option<String>,
    pub status: String,
    pub name: Option<String>,
    pub source: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDetails {
    pub app_id: String,
    pub name: String,
    pub source: String,
    pub steam_linked: bool,
    pub local_game_id: Option<String>,
    pub mode: String,
    pub mode_reason: String,
    pub runtime_label: String,
    pub integration: String,
    pub integration_compatibility: IntegrationCompatibility,
    pub install_path: String,
    pub library_path: String,
    pub build_id: String,
    pub dlc: Vec<DlcEntry>,
    pub dlc_refresh_error: Option<String>,
    pub catalog_is_stale: bool,
    pub catalog_unavailable: bool,
    pub app_info_unavailable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MutationResult {
    pub app_id: String,
    pub enabled: bool,
    pub restart_required: bool,
    pub setup: bool,
    pub skipped: bool,
    pub canceled: bool,
    pub message_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkEnableResult {
    pub results: Vec<MutationResult>,
    pub message_code: String,
    pub canceled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectedRoot {
    pub canceled: bool,
    pub steam_root: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectedFolder {
    pub canceled: bool,
    pub install_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenResult {
    pub opened: bool,
}
