use crate::model::IntegrationCompatibility;
use crate::vdf;
use serde_json::Value;
use std::{collections::HashSet, fs, path::Path};

fn find_mappings<'a>(value: &'a Value, found: &mut Vec<&'a Value>) {
    let Some(object) = value.as_object() else {
        return;
    };
    for (key, child) in object {
        if key.eq_ignore_ascii_case("CompatToolMapping") && child.is_object() {
            found.push(child);
        } else {
            find_mappings(child, found);
        }
    }
}

pub fn configured_tool(steam_root: &Path, app_id: &str) -> Result<Option<String>, String> {
    let path = steam_root.join("config/config.vdf");
    let source = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("error.steam.compatibility_settings_read_failed".into()),
    };
    let doc = vdf::parse(&source)?;
    let mut mappings = Vec::new();
    find_mappings(&doc, &mut mappings);
    for mapping in mappings {
        if let Some(entry) = vdf::get(mapping, app_id) {
            return Ok(Some(vdf::get_str(entry, "name").unwrap_or("").to_string()));
        }
    }
    Ok(None)
}

fn get_case_insensitive<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value
        .as_object()?
        .iter()
        .find(|(candidate, _)| candidate.eq_ignore_ascii_case(key))
        .map(|(_, value)| value)
}

fn collect_platforms(value: &Value, platforms: &mut HashSet<String>) {
    match value {
        Value::Array(values) => {
            for value in values {
                collect_platforms(value, platforms);
            }
        }
        Value::String(value) => {
            platforms.extend(
                value
                    .to_ascii_lowercase()
                    .split(|character: char| {
                        character.is_whitespace() || matches!(character, ',' | ';')
                    })
                    .filter(|platform| !platform.is_empty())
                    .map(str::to_owned),
            );
        }
        _ => {}
    }
}

fn mode_for_platforms(platforms: &HashSet<String>) -> Option<&'static str> {
    let has_linux = platforms
        .iter()
        .any(|platform| platform == "linux" || platform.starts_with("linux"));
    let has_windows = platforms
        .iter()
        .any(|platform| platform == "windows" || platform.starts_with("windows"));
    match (has_linux, has_windows) {
        (true, false) => Some("native"),
        (false, true) => Some("proton"),
        _ => None,
    }
}

fn platforms_for_depot(depot: &Value) -> HashSet<String> {
    let config = get_case_insensitive(depot, "config");
    let os_list = config
        .and_then(|value| get_case_insensitive(value, "oslist"))
        .or_else(|| get_case_insensitive(depot, "oslist"));
    let mut platforms = HashSet::new();
    if let Some(os_list) = os_list {
        collect_platforms(os_list, &mut platforms);
    }
    platforms
}

/// Detects a runtime using only local Steam configuration and appinfo evidence.
/// Returns `unknown` when Steam's automatic runtime choice cannot be established.
pub fn detect_local_runtime_mode(
    steam_root: &Path,
    app_id: &str,
    override_mode: Option<&str>,
    app_info: Option<&Value>,
    installed_depot_ids: &[String],
) -> String {
    if let Some(mode @ ("native" | "proton")) = override_mode {
        return mode.into();
    }

    match configured_tool(steam_root, app_id) {
        Ok(Some(tool)) if tool.to_ascii_lowercase().contains("proton") => {
            return "proton".into();
        }
        Ok(Some(tool)) if tool.to_ascii_lowercase().contains("steam linux runtime") => {
            return "native".into();
        }
        Ok(Some(_)) => return "unknown".into(),
        Err(_) => return "unknown".into(),
        Ok(None) => {}
    }

    let Some(app_info) = app_info else {
        return "unknown".into();
    };

    let common_platforms = get_case_insensitive(app_info, "common")
        .and_then(|common| get_case_insensitive(common, "oslist"))
        .map(|os_list| {
            let mut platforms = HashSet::new();
            collect_platforms(os_list, &mut platforms);
            platforms
        })
        .unwrap_or_default();
    if let Some(mode) = mode_for_platforms(&common_platforms) {
        return mode.into();
    }

    let depots = get_case_insensitive(app_info, "depots").and_then(Value::as_object);
    let Some(depots) = depots else {
        return "unknown".into();
    };
    let mut installed_platforms = HashSet::new();
    for depot_id in installed_depot_ids {
        if let Some(depot) = depots.get(depot_id) {
            installed_platforms.extend(platforms_for_depot(depot));
        }
    }
    mode_for_platforms(&installed_platforms)
        .unwrap_or("unknown")
        .into()
}

pub fn resolve_mode(
    steam_root: &Path,
    app_id: &str,
    linux_supported: bool,
    override_mode: Option<&str>,
) -> (String, String, String) {
    if let Some(mode) = override_mode.filter(|m| *m == "native" || *m == "proton") {
        let label = if mode == "native" {
            "Native".to_string()
        } else {
            configured_tool(steam_root, app_id)
                .ok()
                .flatten()
                .filter(|tool| tool.to_ascii_lowercase().contains("proton"))
                .map(|tool| normalize_proton(&tool))
                .unwrap_or_else(|| "Proton".into())
        };
        return (
            mode.into(),
            format!("Runtime mode {label} selected manually."),
            label,
        );
    }
    match configured_tool(steam_root, app_id) {
        Ok(Some(tool)) if tool.to_ascii_lowercase().contains("proton") => {
            let label = normalize_proton(&tool);
            (
                "proton".into(),
                format!("Steam compatibility tool {tool} is selected."),
                label,
            )
        }
        Ok(Some(tool)) if tool.to_ascii_lowercase().contains("steam linux runtime") => (
            "native".into(),
            "Steam Linux Runtime is selected.".into(),
            "Native".into(),
        ),
        Ok(Some(tool)) if !tool.trim().is_empty() => (
            "unknown".into(),
            format!("A third-party compatibility tool is selected: {tool}."),
            "Unknown mode".into(),
        ),
        Ok(Some(_)) => (
            "unknown".into(),
            "Steam has a compatibility setting, but its runtime mode is unknown.".into(),
            "Unknown mode".into(),
        ),
        Err(error) => ("unknown".into(), error, "Unknown mode".into()),
        Ok(None) if linux_supported => (
            "native".into(),
            "Steam Store lists a Linux version for this game.".into(),
            "Native".into(),
        ),
        Ok(None) => (
            "unknown".into(),
            "Not enough Steam data to determine the runtime mode.".into(),
            "Unknown mode".into(),
        ),
    }
}
fn normalize_proton(tool: &str) -> String {
    let mut normalized = tool.trim().replace('_', " ").replace('-', " ");
    normalized = normalized
        .split_whitespace()
        .map(|part| {
            if part.eq_ignore_ascii_case("proton") {
                "Proton".to_string()
            } else if part.eq_ignore_ascii_case("experimental") {
                "Experimental".to_string()
            } else {
                part.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    if normalized.to_ascii_lowercase().starts_with("proton") {
        normalized
    } else {
        format!("Proton {normalized}")
    }
}

const CREAM_COMPAT: [(&str, &str, &str); 11] = [
    ("203770", "confirmed", "Crusader Kings II"),
    ("218620", "confirmed", "PAYDAY 2"),
    ("236850", "confirmed", "Europa Universalis IV"),
    ("281990", "confirmed", "Stellaris"),
    ("394360", "confirmed", "Hearts of Iron IV"),
    ("529340", "confirmed", "Victoria 3"),
    ("1158310", "confirmed", "Crusader Kings III"),
    ("227300", "unsupported", "Euro Truck Simulator 2"),
    ("270880", "unsupported", "American Truck Simulator"),
    ("457140", "unsupported", "Oxygen Not Included"),
    ("949230", "unsupported", "Cities: Skylines II"),
];
pub fn integration_compatibility(
    mode: &str,
    app_id: &str,
    integration: &str,
) -> IntegrationCompatibility {
    if integration == "smoke" {
        return IntegrationCompatibility {
            integration: Some(integration.into()),
            status: "unverified".into(),
            name: None,
            source: None,
        };
    }
    if mode == "proton" {
        return IntegrationCompatibility {
            integration: Some(integration.into()),
            status: "unsupported".into(),
            name: Some("CreamLinux under Proton".into()),
            source: Some("upstream".into()),
        };
    }
    if let Some((_, status, name)) = CREAM_COMPAT.iter().find(|(id, _, _)| *id == app_id) {
        return IntegrationCompatibility {
            integration: Some(integration.into()),
            status: (*status).into(),
            name: Some((*name).into()),
            source: Some(
                if app_id == "457140" {
                    "user-reported"
                } else {
                    "upstream"
                }
                .into(),
            ),
        };
    }
    IntegrationCompatibility {
        integration: Some(integration.into()),
        status: "unverified".into(),
        name: None,
        source: None,
    }
}
pub fn assert_compatible(mode: &str, app_id: &str, integration: &str) -> Result<(), String> {
    let result = integration_compatibility(mode, app_id, integration);
    if result.status == "unsupported" {
        return Err(format!(
            "{} is listed as incompatible with CreamLinux.",
            result.name.unwrap_or_default()
        ));
    }
    Ok(())
}
