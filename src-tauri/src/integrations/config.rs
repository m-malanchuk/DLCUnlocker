use std::collections::{HashMap, HashSet};
use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DlcConfigEntry {
    pub app_id: String,
    pub name: String,
    pub enabled: bool,
}

fn is_horizontal_space(byte: u8) -> bool {
    byte == b' ' || byte == b'\t'
}

fn trimmed_line(line: &str) -> &str {
    line.trim_end_matches(|character| character == '\r' || character == '\n')
        .trim_matches(|character| character == ' ' || character == '\t')
}

fn cream_dlc_range(source: &str) -> Result<(usize, usize), String> {
    let mut offset = 0;
    let mut start = None;

    for line in source.split_inclusive('\n') {
        if trimmed_line(line).eq_ignore_ascii_case("[dlc]") {
            start = Some(offset + line.len());
            break;
        }
        offset += line.len();
    }

    let start = start.ok_or_else(|| "CreamLinux config has no [dlc] section.".to_owned())?;
    let mut end = source.len();
    let mut line_offset = start;

    for line in source[start..].split_inclusive('\n') {
        let heading = trimmed_line(line);
        if heading.starts_with('[') && heading.ends_with(']') && heading.len() > 2 {
            end = line_offset;
            break;
        }
        line_offset += line.len();
    }

    Ok((start, end))
}

pub fn read_cream_states(source: &str, app_ids: &[String]) -> HashMap<String, bool> {
    let Ok((start, end)) = cream_dlc_range(source) else {
        return HashMap::new();
    };

    let installed: HashSet<&str> = source[start..end]
        .lines()
        .filter_map(|line| {
            let (id, _) = line.split_once('=')?;
            let id = id.trim();
            (!id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())).then_some(id)
        })
        .collect();

    app_ids
        .iter()
        .map(|app_id| (app_id.clone(), installed.contains(app_id.as_str())))
        .collect()
}

pub fn write_cream_entries(source: &str, entries: &[DlcConfigEntry]) -> Result<String, String> {
    let (start, end) = cream_dlc_range(source)?;
    let eol = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut seen = HashSet::new();
    let lines: Vec<String> = entries
        .iter()
        .filter(|entry| entry.enabled)
        .map(|entry| {
            if entry.app_id.is_empty() || !entry.app_id.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err("Invalid DLC AppID.".to_owned());
            }
            if entry.name.trim().is_empty() {
                return Err("DLC name cannot be empty.".to_owned());
            }
            Ok(format!(
                "{} = {}",
                entry.app_id,
                entry.name.replace('\r', " ").replace('\n', " ")
            ))
        })
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .filter(|line| {
            let id = line
                .split_once('=')
                .map(|(id, _)| id.trim())
                .unwrap_or_default();
            seen.insert(id.to_owned())
        })
        .collect();

    let replacement = if lines.is_empty() {
        String::new()
    } else {
        format!("{}{eol}", lines.join(eol))
    };

    Ok(format!(
        "{}{}{}",
        &source[..start],
        replacement,
        &source[end..]
    ))
}

fn skip_string(bytes: &[u8], mut index: usize) -> usize {
    index += 1;
    let mut escaped = false;
    while index < bytes.len() {
        let byte = bytes[index];
        if escaped {
            escaped = false;
        } else if byte == b'\\' {
            escaped = true;
        } else if byte == b'"' {
            return index + 1;
        }
        index += 1;
    }
    bytes.len()
}

fn skip_line_comment(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() && bytes[index] != b'\n' {
        index += 1;
    }
    index
}

fn find_field(source: &str, field: &str) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'"' {
            index = skip_string(bytes, index);
            continue;
        }
        if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'/') {
            index = skip_line_comment(bytes, index + 2);
            continue;
        }
        if bytes[index] == b'.' && source[index..].starts_with(field) {
            let end = index + field.len();
            if bytes
                .get(end)
                .is_none_or(|byte| !byte.is_ascii_alphanumeric() && *byte != b'_')
            {
                return Some(index);
            }
        }
        index += 1;
    }
    None
}

fn skip_whitespace(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
        index += 1;
    }
    index
}

fn value_after_assignment(
    source: &str,
    field_index: usize,
    field: &str,
) -> Result<(usize, usize), String> {
    let bytes = source.as_bytes();
    let mut index = skip_whitespace(bytes, field_index + field.len());
    if bytes.get(index) != Some(&b'=') {
        return Err(format!("Smoke config field {field} has no assignment."));
    }
    index = skip_whitespace(bytes, index + 1);
    if bytes.get(index) != Some(&b'.') {
        return Err(format!("Smoke config field {field} has an invalid value."));
    }
    let value_start = index + 1;
    let mut value_end = value_start;
    while value_end < bytes.len()
        && (bytes[value_end].is_ascii_alphanumeric() || bytes[value_end] == b'_')
    {
        value_end += 1;
    }
    if value_end == value_start {
        return Err(format!("Smoke config field {field} has an invalid value."));
    }
    Ok((value_start, value_end))
}

fn numeric_value_after_assignment(
    source: &str,
    field_index: usize,
    field: &str,
) -> Result<(usize, usize), String> {
    let bytes = source.as_bytes();
    let mut index = skip_whitespace(bytes, field_index + field.len());
    if bytes.get(index) != Some(&b'=') {
        return Err(format!("Smoke config field {field} has no assignment."));
    }
    index = skip_whitespace(bytes, index + 1);
    let value_start = index;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    if index == value_start {
        return Err(format!("Smoke config field {field} has an invalid value."));
    }
    Ok((value_start, index))
}

fn status_field(source: &str, field: &str) -> Option<(Range<usize>, String)> {
    let index = find_field(source, field)?;
    let (start, end) = value_after_assignment(source, index, field).ok()?;
    let value = &source[start..end];
    matches!(value, "unlocked" | "locked" | "original").then(|| (start..end, value.to_owned()))
}

fn matching_brace(source: &str, opening: usize) -> Result<usize, String> {
    let bytes = source.as_bytes();
    let mut depth = 0usize;
    let mut index = opening;
    while index < bytes.len() {
        match bytes[index] {
            b'"' => index = skip_string(bytes, index),
            b'/' if bytes.get(index + 1) == Some(&b'/') => {
                index = skip_line_comment(bytes, index + 2)
            }
            b'{' => {
                depth += 1;
                index += 1;
            }
            b'}' => {
                if depth == 0 {
                    return Err("Smoke config has an invalid brace structure.".to_owned());
                }
                depth -= 1;
                if depth == 0 {
                    return Ok(index);
                }
                index += 1;
            }
            _ => index += 1,
        }
    }
    Err("Smoke config has an unclosed DLC override block.".to_owned())
}

#[derive(Debug, Clone)]
struct OverrideRange {
    start: usize,
    opening: usize,
    closing: usize,
    end: usize,
    indent: String,
}

fn smoke_override_range(source: &str) -> Result<Option<OverrideRange>, String> {
    let Some(field_index) = find_field(source, ".override_dlc_status") else {
        return Ok(None);
    };
    let bytes = source.as_bytes();
    let mut index = skip_whitespace(bytes, field_index + ".override_dlc_status".len());
    if bytes.get(index) != Some(&b'=') {
        return Err("Smoke config has an invalid DLC override assignment.".to_owned());
    }
    index = skip_whitespace(bytes, index + 1);
    if bytes.get(index..index + 2) != Some(b".{") {
        return Err("Smoke config has an invalid DLC override block.".to_owned());
    }
    let opening = index + 1;
    let closing = matching_brace(source, opening)?;

    let line_start = source[..field_index]
        .rfind('\n')
        .map(|position| position + 1)
        .unwrap_or(0);
    let indent = source[line_start..field_index].to_owned();
    if !indent.bytes().all(is_horizontal_space) {
        return Err("Smoke config DLC override must start on its own line.".to_owned());
    }

    let mut end = closing + 1;
    while end < bytes.len() && is_horizontal_space(bytes[end]) {
        end += 1;
    }
    if bytes.get(end) == Some(&b',') {
        end += 1;
    }

    Ok(Some(OverrideRange {
        start: line_start,
        opening,
        closing,
        end,
        indent,
    }))
}

fn smoke_root_range(source: &str) -> Result<(usize, usize), String> {
    let bytes = source.as_bytes();
    let mut index = 0;
    let opening = loop {
        if index >= bytes.len() {
            return Err("Smoke config has no root object.".to_owned());
        }
        if bytes[index] == b'"' {
            index = skip_string(bytes, index);
        } else if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'/') {
            index = skip_line_comment(bytes, index + 2);
        } else if bytes[index] == b'.' && bytes.get(index + 1) == Some(&b'{') {
            break index + 1;
        } else if bytes[index].is_ascii_whitespace() {
            index += 1;
        } else {
            return Err("Smoke config has no root object.".to_owned());
        }
    };
    Ok((opening, matching_brace(source, opening)?))
}

fn parse_smoke_entries(source: &str) -> Result<HashMap<String, String>, String> {
    let Some(range) = smoke_override_range(source)? else {
        return Ok(HashMap::new());
    };
    let body = &source[range.opening + 1..range.closing];
    let bytes = body.as_bytes();
    let mut index = 0;
    let mut overrides = HashMap::new();

    while index < bytes.len() {
        if bytes[index] == b'"' {
            index = skip_string(bytes, index);
            continue;
        }
        if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'/') {
            index = skip_line_comment(bytes, index + 2);
            continue;
        }
        if bytes[index] == b'.' && bytes.get(index + 1) == Some(&b'{') {
            let entry_opening = index + 1;
            let entry_closing = matching_brace(body, entry_opening)?;
            let entry = &body[entry_opening + 1..entry_closing];
            let Some(id_index) = find_field(entry, ".id") else {
                index = entry_closing + 1;
                continue;
            };
            let Ok((id_start, id_end)) = numeric_value_after_assignment(entry, id_index, ".id")
            else {
                index = entry_closing + 1;
                continue;
            };
            let id = &entry[id_start..id_end];
            if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
                index = entry_closing + 1;
                continue;
            }
            if let Some((_, status)) = status_field(entry, ".status") {
                overrides.insert(id.to_owned(), status);
            }
            index = entry_closing + 1;
            continue;
        }
        index += 1;
    }

    Ok(overrides)
}

pub fn read_smoke_statuses(source: &str, app_ids: &[String]) -> HashMap<String, String> {
    if smoke_root_range(source).is_err() {
        return HashMap::new();
    }
    let default_status = status_field(source, ".default_app_status")
        .map(|(_, status)| status)
        .unwrap_or_else(|| "unlocked".to_owned());
    let Ok(overrides) = parse_smoke_entries(source) else {
        return HashMap::new();
    };

    app_ids
        .iter()
        .map(|app_id| {
            let status = overrides.get(app_id).unwrap_or(&default_status);
            (app_id.clone(), status.clone())
        })
        .collect()
}

pub fn read_smoke_states(source: &str, app_ids: &[String]) -> HashMap<String, bool> {
    read_smoke_statuses(source, app_ids)
        .into_iter()
        .map(|(app_id, status)| (app_id, status == "unlocked"))
        .collect()
}

pub fn read_smoke_effective_states(
    source: &str,
    app_ids: &[String],
    steam_installed_ids: &HashSet<String>,
) -> HashMap<String, bool> {
    read_smoke_statuses(source, app_ids)
        .into_iter()
        .map(|(app_id, status)| {
            let enabled = match status.as_str() {
                "unlocked" => true,
                "locked" => false,
                "original" => steam_installed_ids.contains(&app_id),
                _ => false,
            };
            (app_id, enabled)
        })
        .collect()
}

pub fn write_smoke_config(
    source: &str,
    overrides: &HashMap<String, String>,
    unlock_by_default: bool,
) -> Result<String, String> {
    // Validate the full root before editing any substring. This prevents a balanced
    // nested override block from masking a truncated config file.
    smoke_root_range(source)?;

    for (app_id, status) in overrides {
        if app_id.is_empty()
            || !app_id.bytes().all(|byte| byte.is_ascii_digit())
            || !matches!(status.as_str(), "unlocked" | "locked" | "original")
        {
            return Err("Invalid Smoke DLC status.".to_owned());
        }
    }

    let mut output = source.to_owned();
    if unlock_by_default {
        let field_index = find_field(&output, ".default_app_status")
            .ok_or_else(|| "Smoke config has no default DLC status.".to_owned())?;
        let (range, _) = status_field(&output, ".default_app_status")
            .ok_or_else(|| "Smoke config has no valid default DLC status.".to_owned())?;
        // Confirm the field parser found the same assignment as the lexical scan.
        let (_, value_end) = value_after_assignment(&output, field_index, ".default_app_status")?;
        if range.end != value_end {
            return Err("Smoke config has an invalid default DLC status.".to_owned());
        }
        output.replace_range(range, "unlocked");
    }

    let range = smoke_override_range(&output)?;
    let mut sorted: Vec<(&String, &String)> = overrides.iter().collect();
    sorted.sort_by(|(left, _), (right, _)| {
        left.len().cmp(&right.len()).then_with(|| left.cmp(right))
    });
    let eol = if output.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };

    let (replace_range, indent) = if let Some(range) = range {
        (range.start..range.end, range.indent)
    } else {
        let (root_opening, root_closing) = smoke_root_range(&output)?;
        let root_line_start = output[..root_closing]
            .rfind('\n')
            .map(|position| position + 1)
            .unwrap_or(root_opening + 1);
        let root_indent = &output[root_line_start..root_closing];
        if !root_indent.bytes().all(is_horizontal_space) {
            return Err("Smoke config root closing brace must start on its own line.".to_owned());
        }
        let indent = format!("{root_indent}  ");
        (root_closing..root_closing, indent)
    };

    let inner_indent = format!("{indent}  ");
    let mut body = String::new();
    for (app_id, status) in sorted {
        body.push_str(eol);
        body.push_str(&inner_indent);
        body.push_str(&format!(".{{ .id = {app_id}, .status = .{status} }},"));
    }
    let replacement = format!("{indent}.override_dlc_status = .{{{body}{eol}{indent}}},");

    if replace_range.is_empty() {
        output.insert_str(replace_range.start, &format!("{replacement}{eol}"));
    } else {
        output.replace_range(replace_range, &replacement);
    }

    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cream_rewrites_only_dlc_section_and_reports_enabled_ids() {
        let source = "[config]\r\nx = y\r\n[dlc]\r\n7 = Old\r\n[other]\r\nz = w\r\n";
        let ids = vec!["7".to_owned(), "42".to_owned()];
        let states = read_cream_states(source, &ids);
        assert_eq!(states.get("7"), Some(&true));
        assert_eq!(states.get("42"), Some(&false));

        let output = write_cream_entries(
            source,
            &[
                DlcConfigEntry {
                    app_id: "42".into(),
                    name: "Expansion".into(),
                    enabled: true,
                },
                DlcConfigEntry {
                    app_id: "7".into(),
                    name: "Old".into(),
                    enabled: false,
                },
            ],
        )
        .unwrap();
        assert_eq!(
            output,
            "[config]\r\nx = y\r\n[dlc]\r\n42 = Expansion\r\n[other]\r\nz = w\r\n"
        );
    }

    #[test]
    fn smoke_default_unlock_and_per_dlc_original_are_preserved() {
        let source = ".{\n  .default_app_status = .locked,\n  .other = \"keep } brace\",\n  .override_dlc_status = .{},\n}\n";
        let overrides = HashMap::from([("5".to_owned(), "original".to_owned())]);
        let output = write_smoke_config(source, &overrides, true).unwrap();
        assert!(output.contains(".default_app_status = .unlocked"));
        assert!(output.contains(".{ .id = 5, .status = .original },"));
        assert!(output.contains(".other = \"keep } brace\""));

        let states = read_smoke_states(&output, &["5".into(), "6".into()]);
        assert_eq!(states.get("5"), Some(&false));
        assert_eq!(states.get("6"), Some(&true));
    }

    #[test]
    fn malformed_smoke_override_is_not_rewritten() {
        let source = ".{\n  .default_app_status = .unlocked,\n  .override_dlc_status = .{\n    .{ .id = 5, .status = .original },\n}\n";
        let overrides = HashMap::from([("8".to_owned(), "unlocked".to_owned())]);
        let error = write_smoke_config(source, &overrides, false).unwrap_err();
        assert!(error.contains("unclosed"));
        assert!(read_smoke_states(source, &["5".into()]).is_empty());
    }
}
