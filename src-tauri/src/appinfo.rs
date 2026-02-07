use serde_json::{Map, Number, Value};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, Read},
    path::Path,
};

const APPINFO_MAGIC_PREFIX: u32 = 0x0756_4400;
const MAX_FILE_SIZE: u64 = 512 * 1024 * 1024;
const MAX_STRING_COUNT: usize = 2_000_000;
const MAX_RECORD_COUNT: usize = 2_000_000;
const MAX_OBJECT_ENTRIES: usize = 200_000;
const MAX_VDF_DEPTH: usize = 64;

#[derive(Debug, Clone)]
pub struct AppInfoRecord {
    pub app_type: Option<u32>,
    pub info: Option<Value>,
}

pub fn app_type(info: Option<&Value>) -> Option<u32> {
    let info = info?;
    let common = get_case_insensitive(info, "common")?;
    normalize_type(get_case_insensitive(common, "type")?)
}

fn get_case_insensitive<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value
        .as_object()?
        .iter()
        .find(|(candidate, _)| candidate.eq_ignore_ascii_case(key))
        .map(|(_, value)| value)
}

fn normalize_type(value: &Value) -> Option<u32> {
    if let Some(number) = value.as_u64() {
        return u32::try_from(number).ok();
    }
    let text = value.as_str()?.trim();
    if let Ok(number) = text.parse::<u32>() {
        return Some(number);
    }

    let name: String = text
        .chars()
        .filter(char::is_ascii_alphabetic)
        .flat_map(char::to_lowercase)
        .collect();
    Some(match name.as_str() {
        "game" => 1,
        "application" => 2,
        "tool" => 4,
        "demo" => 8,
        "media" => 16,
        "dlc" => 32,
        "guide" => 64,
        "driver" => 128,
        "config" => 256,
        "hardware" => 512,
        "franchise" => 1024,
        "video" => 2048,
        "plugin" => 4096,
        "music" => 8192,
        "series" => 32768,
        "comic" => 65536,
        "beta" => 131072,
        "depotonly" => 262144,
        _ => return None,
    })
}

fn checked_end(offset: usize, size: usize, limit: usize) -> Result<usize, String> {
    let end = offset
        .checked_add(size)
        .ok_or_else(|| "appinfo.vdf offset overflow".to_owned())?;
    if end > limit {
        return Err("Truncated appinfo.vdf data".to_owned());
    }
    Ok(end)
}

fn read_u32(buffer: &[u8], offset: usize, limit: usize) -> Result<u32, String> {
    let end = checked_end(offset, 4, limit.min(buffer.len()))?;
    Ok(u32::from_le_bytes(buffer[offset..end].try_into().unwrap()))
}

fn read_u64(buffer: &[u8], offset: usize, limit: usize) -> Result<u64, String> {
    let end = checked_end(offset, 8, limit.min(buffer.len()))?;
    Ok(u64::from_le_bytes(buffer[offset..end].try_into().unwrap()))
}

fn read_cstring(buffer: &[u8], offset: usize, limit: usize) -> Result<(String, usize), String> {
    let end_limit = limit.min(buffer.len());
    if offset > end_limit {
        return Err("Invalid appinfo.vdf string offset".to_owned());
    }
    let relative_end = buffer[offset..end_limit]
        .iter()
        .position(|byte| *byte == 0)
        .ok_or_else(|| "Unterminated string in appinfo.vdf".to_owned())?;
    let end = offset + relative_end;
    Ok((
        String::from_utf8_lossy(&buffer[offset..end]).into_owned(),
        end + 1,
    ))
}

fn read_string_table(
    buffer: &[u8],
    offset: usize,
    count: usize,
    limit: usize,
    has_count_prefix: bool,
) -> Result<Vec<String>, String> {
    if count > MAX_STRING_COUNT {
        return Err("Too many keys in appinfo.vdf string table".to_owned());
    }
    let mut cursor = offset;
    if has_count_prefix {
        let stored_count = read_u32(buffer, cursor, limit)? as usize;
        if stored_count != count {
            return Err("appinfo.vdf string table count does not match".to_owned());
        }
        cursor = checked_end(cursor, 4, limit.min(buffer.len()))?;
    }

    let mut table = Vec::with_capacity(count);
    for _ in 0..count {
        let (key, next) = read_cstring(buffer, cursor, limit)?;
        table.push(key);
        cursor = next;
    }
    Ok(table)
}

fn add_entry(object: &mut Map<String, Value>, key: String, value: Value) {
    match object.get_mut(&key) {
        None => {
            object.insert(key, value);
        }
        Some(existing) if existing.is_array() => existing.as_array_mut().unwrap().push(value),
        Some(existing) => {
            let first = std::mem::replace(existing, Value::Null);
            *existing = Value::Array(vec![first, value]);
        }
    }
}

struct BinaryParser<'a> {
    buffer: &'a [u8],
    cursor: usize,
    end: usize,
    key_table: Option<&'a [String]>,
    total_entries: usize,
}

impl BinaryParser<'_> {
    fn read_key(&mut self) -> Result<String, String> {
        if let Some(table) = self.key_table {
            let index = read_u32(self.buffer, self.cursor, self.end)? as usize;
            self.cursor = checked_end(self.cursor, 4, self.end)?;
            return table
                .get(index)
                .cloned()
                .ok_or_else(|| "Key is missing from the appinfo.vdf string table".to_owned());
        }
        let (key, next) = read_cstring(self.buffer, self.cursor, self.end)?;
        self.cursor = next;
        Ok(key)
    }

    fn read_object(&mut self, depth: usize) -> Result<Value, String> {
        if depth > MAX_VDF_DEPTH {
            return Err("appinfo.vdf nesting is too deep".to_owned());
        }
        let mut object = Map::new();
        let mut object_entries = 0usize;

        while self.cursor < self.end {
            let field_type = self.buffer[self.cursor];
            self.cursor += 1;
            if field_type == 8 {
                return Ok(Value::Object(object));
            }
            object_entries += 1;
            self.total_entries += 1;
            if object_entries > MAX_OBJECT_ENTRIES || self.total_entries > MAX_RECORD_COUNT {
                return Err("Too many fields in appinfo.vdf".to_owned());
            }

            let key = self.read_key()?;
            let value = match field_type {
                0 => self.read_object(depth + 1)?,
                1 => {
                    let (value, next) = read_cstring(self.buffer, self.cursor, self.end)?;
                    self.cursor = next;
                    Value::String(value)
                }
                2 => {
                    let end = checked_end(self.cursor, 4, self.end)?;
                    let value =
                        i32::from_le_bytes(self.buffer[self.cursor..end].try_into().unwrap());
                    self.cursor = end;
                    Value::Number(value.into())
                }
                3 => {
                    let end = checked_end(self.cursor, 4, self.end)?;
                    let value =
                        f32::from_le_bytes(self.buffer[self.cursor..end].try_into().unwrap());
                    self.cursor = end;
                    Number::from_f64(value as f64)
                        .map(Value::Number)
                        .unwrap_or(Value::Null)
                }
                4 | 6 => {
                    let value = read_u32(self.buffer, self.cursor, self.end)?;
                    self.cursor = checked_end(self.cursor, 4, self.end)?;
                    Value::Number(value.into())
                }
                5 => {
                    let mut terminator = self.cursor;
                    while checked_end(terminator, 2, self.end).is_ok()
                        && (self.buffer[terminator] != 0 || self.buffer[terminator + 1] != 0)
                    {
                        terminator += 2;
                    }
                    checked_end(terminator, 2, self.end)?;
                    let words: Vec<u16> = self.buffer[self.cursor..terminator]
                        .chunks_exact(2)
                        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                        .collect();
                    self.cursor = terminator + 2;
                    Value::String(String::from_utf16_lossy(&words))
                }
                7 | 10 => {
                    let end = checked_end(self.cursor, 8, self.end)?;
                    let raw: [u8; 8] = self.buffer[self.cursor..end].try_into().unwrap();
                    self.cursor = end;
                    let value = if field_type == 7 {
                        u64::from_le_bytes(raw).to_string()
                    } else {
                        i64::from_le_bytes(raw).to_string()
                    };
                    Value::String(value)
                }
                9 => {
                    let size = read_u32(self.buffer, self.cursor, self.end)? as usize;
                    self.cursor = checked_end(self.cursor, 4, self.end)?;
                    self.cursor = checked_end(self.cursor, size, self.end)?;
                    Value::Null
                }
                other => return Err(format!("Unknown appinfo.vdf field type: {other}")),
            };
            add_entry(&mut object, key, value);
        }
        Err("Unclosed object in appinfo.vdf".to_owned())
    }
}

fn parse_binary_vdf(
    buffer: &[u8],
    start: usize,
    end: usize,
    key_table: Option<&[String]>,
) -> Result<Value, String> {
    if start > end || end > buffer.len() {
        return Err("Invalid appinfo.vdf record bounds".to_owned());
    }
    BinaryParser {
        buffer,
        cursor: start,
        end,
        key_table,
        total_entries: 0,
    }
    .read_object(0)
}

fn normalize_app_info(document: Value) -> Value {
    document
        .as_object()
        .and_then(|object| {
            object
                .iter()
                .find(|(key, value)| key.eq_ignore_ascii_case("appinfo") && value.is_object())
                .map(|(_, value)| value.clone())
        })
        .unwrap_or(document)
}

fn parse_legacy_app_info(
    buffer: &[u8],
    requested_ids: &HashSet<String>,
) -> Result<HashMap<String, AppInfoRecord>, String> {
    if buffer.len() < 8 {
        return Err("appinfo.vdf is too short".to_owned());
    }
    let magic = read_u32(buffer, 0, buffer.len())?;
    if magic & 0xffff_ff00 != APPINFO_MAGIC_PREFIX {
        return Err("Unknown appinfo.vdf version".to_owned());
    }
    let version = (magic & 0xff) as u8;
    if !(39..=41).contains(&version) {
        return Err(format!("appinfo.vdf version {version} is unsupported"));
    }

    let string_table_offset = if version >= 41 {
        if buffer.len() < 16 {
            return Err("Truncated appinfo.vdf header".to_owned());
        }
        usize::try_from(read_u64(buffer, 8, buffer.len())?)
            .map_err(|_| "Invalid appinfo.vdf string table offset".to_owned())?
    } else {
        buffer.len()
    };
    if string_table_offset > buffer.len() || string_table_offset < 8 {
        return Err("Invalid appinfo.vdf string table offset".to_owned());
    }

    let key_table = if version >= 41 {
        let count = read_u32(buffer, string_table_offset, buffer.len())? as usize;
        read_string_table(buffer, string_table_offset, count, buffer.len(), true)?
    } else {
        Vec::new()
    };
    let key_table = if version >= 41 {
        Some(key_table.as_slice())
    } else {
        None
    };

    let header_size = if version >= 40 { 60usize } else { 40usize };
    let mut cursor = if version >= 41 { 16usize } else { 8usize };
    let mut records = HashMap::new();
    let mut record_count = 0usize;
    while cursor
        .checked_add(4)
        .is_some_and(|end| end <= string_table_offset)
    {
        let app_id = read_u32(buffer, cursor, string_table_offset)?;
        if app_id == 0 {
            break;
        }
        let header_end = checked_end(cursor, 8, string_table_offset)?;
        let record_size = read_u32(buffer, cursor + 4, string_table_offset)? as usize;
        let record_start = header_end;
        let record_end = checked_end(record_start, record_size, string_table_offset)?;
        if record_size < header_size {
            return Err("Invalid appinfo.vdf application record size".to_owned());
        }
        record_count += 1;
        if record_count > MAX_RECORD_COUNT {
            return Err("Too many application records in appinfo.vdf".to_owned());
        }

        let app_id_string = app_id.to_string();
        if requested_ids.contains(&app_id_string) {
            let data_start = checked_end(record_start, header_size, record_end)?;
            let parsed = parse_binary_vdf(buffer, data_start, record_end, key_table).ok();
            let info = parsed.map(normalize_app_info);
            records.insert(
                app_id_string,
                AppInfoRecord {
                    app_type: app_type(info.as_ref()),
                    info,
                },
            );
        }
        cursor = record_end;
    }
    Ok(records)
}

fn shard_index_for_app_id(app_id: u32) -> u8 {
    let mut hash = app_id;
    hash ^= hash >> 16;
    hash = hash.wrapping_mul(0x85eb_ca6b);
    hash ^= hash >> 13;
    hash = hash.wrapping_mul(0xc2b2_ae35);
    hash ^= hash >> 16;
    hash as u8
}

fn parse_shard(
    buffer: &[u8],
    requested_ids: &HashSet<String>,
) -> Result<HashMap<String, AppInfoRecord>, String> {
    if buffer.len() < 44 {
        return Err("appinfo shard is too short".to_owned());
    }
    if read_u32(buffer, 0, buffer.len())? != APPINFO_MAGIC_PREFIX + 42 {
        return Err("Unknown appinfo shard version".to_owned());
    }
    let app_count = read_u32(buffer, 16, buffer.len())? as usize;
    if app_count > MAX_RECORD_COUNT {
        return Err("Too many application records in appinfo shard".to_owned());
    }
    let index_size = read_u32(buffer, 20, buffer.len())? as usize;
    let string_count = read_u32(buffer, 24, buffer.len())? as usize;
    let string_table_size = read_u32(buffer, 28, buffer.len())? as usize;
    let data_size = read_u32(buffer, 32, buffer.len())? as usize;
    let index_end = checked_end(44, index_size, buffer.len())?;
    let string_table_end = checked_end(index_end, string_table_size, buffer.len())?;
    let data_end = checked_end(string_table_end, data_size, buffer.len())?;

    let key_table = read_string_table(buffer, index_end, string_count, string_table_end, false)?;
    let mut records = HashMap::new();
    let mut cursor = 44usize;
    for _ in 0..app_count {
        let header_end = checked_end(cursor, 16, index_end)?;
        let app_id = read_u32(buffer, cursor, index_end)?;
        let data_offset = read_u32(buffer, cursor + 4, index_end)? as usize;
        let record_data_size = read_u32(buffer, cursor + 8, index_end)? as usize;
        let summary_size = read_u32(buffer, cursor + 12, index_end)? as usize;
        let summary_start = header_end;
        let summary_end = checked_end(summary_start, summary_size, index_end)?;
        let app_id_string = app_id.to_string();

        if requested_ids.contains(&app_id_string) {
            let summary_type = if summary_size >= 41 {
                Some(read_u32(buffer, summary_start + 37, summary_end)?)
            } else {
                None
            };
            let info = string_table_end
                .checked_add(data_offset)
                .filter(|start| *start <= data_end)
                .and_then(|data_start| {
                    data_start
                        .checked_add(record_data_size)
                        .filter(|end| *end <= data_end)
                        .map(|record_end| (data_start, record_end))
                })
                .and_then(|(data_start, record_end)| {
                    if record_data_size < 20 {
                        return None;
                    }
                    let content_start = data_start.checked_add(20)?;
                    parse_binary_vdf(buffer, content_start, record_end, Some(&key_table))
                        .ok()
                        .map(normalize_app_info)
                });
            records.insert(
                app_id_string,
                AppInfoRecord {
                    app_type: summary_type.or_else(|| app_type(info.as_ref())),
                    info,
                },
            );
        }
        cursor = summary_end;
    }
    if cursor != index_end {
        return Err("appinfo shard index size does not match its records".to_owned());
    }
    Ok(records)
}

fn read_bounded(path: &Path) -> io::Result<Vec<u8>> {
    let file = File::open(path)?;
    let size = file.metadata()?.len();
    if size > MAX_FILE_SIZE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "appinfo file exceeds the 512 MiB read limit",
        ));
    }
    let mut bytes = Vec::with_capacity(size as usize);
    file.take(MAX_FILE_SIZE + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_SIZE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "appinfo file exceeds the 512 MiB read limit",
        ));
    }
    Ok(bytes)
}

pub fn read_records(
    steam_root: &Path,
    ids: &[String],
) -> Result<HashMap<String, AppInfoRecord>, String> {
    let requested_ids: HashSet<String> = ids
        .iter()
        .filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
        .filter(|id| id.parse::<u32>().is_ok())
        .cloned()
        .collect();
    if requested_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let app_cache = steam_root.join("appcache");
    let shard_directory = app_cache.join("appinfo");
    let mut records = HashMap::new();
    let mut deferred_error = None;

    match std::fs::metadata(&shard_directory) {
        Ok(metadata) if metadata.is_dir() => {
            let mut ids_by_shard: HashMap<u8, HashSet<String>> = HashMap::new();
            for id in &requested_ids {
                let Ok(app_id) = id.parse::<u32>() else {
                    continue;
                };
                ids_by_shard
                    .entry(shard_index_for_app_id(app_id))
                    .or_default()
                    .insert(id.clone());
            }
            for (shard, shard_ids) in ids_by_shard {
                let shard_path = shard_directory.join(format!("appinfo_{shard:02x}.vdf"));
                match read_bounded(&shard_path) {
                    Ok(bytes) => match parse_shard(&bytes, &shard_ids) {
                        Ok(found) => records.extend(found),
                        Err(error) if records.is_empty() => {
                            deferred_error.get_or_insert(error);
                        }
                        Err(_) => {}
                    },
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) if records.is_empty() => {
                        deferred_error.get_or_insert(error.to_string());
                    }
                    Err(_) => {}
                }
            }
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.to_string()),
    }

    let found_ids: HashSet<String> = records.keys().cloned().collect();
    let missing_ids: HashSet<String> = requested_ids.difference(&found_ids).cloned().collect();
    if !missing_ids.is_empty() {
        let legacy_path = app_cache.join("appinfo.vdf");
        match read_bounded(&legacy_path) {
            Ok(bytes) => match parse_legacy_app_info(&bytes, &missing_ids) {
                Ok(found) => records.extend(found),
                Err(error) if records.is_empty() => {
                    deferred_error.get_or_insert(error);
                }
                Err(_) => {}
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) if records.is_empty() => {
                deferred_error.get_or_insert(error.to_string());
            }
            Err(_) => {}
        }
    }

    if records.is_empty() {
        if let Some(error) = deferred_error {
            return Err(error);
        }
    }
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binary_string(text: &str) -> Vec<u8> {
        let mut bytes = vec![1];
        bytes.extend_from_slice(b"type\0");
        bytes.extend_from_slice(text.as_bytes());
        bytes.push(0);
        bytes.push(8);
        bytes
    }

    #[test]
    fn maps_steam_type_names_and_numeric_flags() {
        for (name, expected) in [("Game", 1), ("DLC", 32), ("Depot Only", 262144)] {
            let info = serde_json::json!({"Common": {"Type": name}});
            assert_eq!(app_type(Some(&info)), Some(expected));
        }
        let info = serde_json::json!({"common": {"type": " 32 "}});
        assert_eq!(app_type(Some(&info)), Some(32));
        let info = serde_json::json!({"common": {"type": "unknown"}});
        assert_eq!(app_type(Some(&info)), None);
        assert_eq!(app_type(None), None);
    }

    #[test]
    fn binary_parser_preserves_duplicate_keys_and_rejects_truncation() {
        let mut bytes = binary_string("game");
        let mut duplicate = binary_string("dlc");
        bytes.pop();
        duplicate.pop();
        bytes.extend(duplicate);
        bytes.push(8);
        let value = parse_binary_vdf(&bytes, 0, bytes.len(), None).unwrap();
        assert_eq!(value["type"], serde_json::json!(["game", "dlc"]));

        assert!(parse_binary_vdf(&[1, b'k'], 0, 2, None).is_err());
        assert!(parse_binary_vdf(&[0, b'k', 0], 0, 3, None).is_err());
    }

    #[test]
    fn rejects_truncated_legacy_header_and_shard_header() {
        assert!(parse_legacy_app_info(&[0; 7], &HashSet::new()).is_err());
        assert!(parse_shard(&[0; 43], &HashSet::new()).is_err());

        let mut legacy_v41 = vec![0; 16];
        legacy_v41[..4].copy_from_slice(&(APPINFO_MAGIC_PREFIX + 41).to_le_bytes());
        legacy_v41[8..16].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(parse_legacy_app_info(&legacy_v41, &HashSet::new()).is_err());
    }
}
