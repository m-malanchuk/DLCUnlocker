use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

const CONFIG_PATH: &[&str] = &["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"];
const STEAM_ID64_BASE: u64 = 76_561_197_960_265_728;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TokenKind {
    Value,
    Open,
    Close,
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokenKind,
    value: String,
    start: usize,
    end: usize,
}

fn tokenize(source: &str) -> Result<Vec<Token>, String> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index].is_ascii_whitespace() {
            index += 1;
            continue;
        }
        if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'/') {
            index += 2;
            while index < bytes.len() && bytes[index] != b'\n' {
                index += 1;
            }
            continue;
        }
        match bytes[index] {
            b'{' => {
                tokens.push(Token {
                    kind: TokenKind::Open,
                    value: "{".into(),
                    start: index,
                    end: index + 1,
                });
                index += 1;
            }
            b'}' => {
                tokens.push(Token {
                    kind: TokenKind::Close,
                    value: "}".into(),
                    start: index,
                    end: index + 1,
                });
                index += 1;
            }
            b'"' => {
                let start = index;
                index += 1;
                let mut value = String::new();
                let mut segment = index;
                let mut closed = false;
                while index < bytes.len() {
                    match bytes[index] {
                        b'"' => {
                            value.push_str(&String::from_utf8_lossy(&bytes[segment..index]));
                            index += 1;
                            closed = true;
                            break;
                        }
                        b'\\' => {
                            value.push_str(&String::from_utf8_lossy(&bytes[segment..index]));
                            index += 1;
                            if index == bytes.len() {
                                break;
                            }
                            value.push(match bytes[index] {
                                b'n' => '\n',
                                b't' => '\t',
                                byte => byte as char,
                            });
                            index += 1;
                            segment = index;
                        }
                        _ => index += 1,
                    }
                }
                if !closed {
                    return Err("Steam localconfig.vdf contains an unterminated string.".into());
                }
                tokens.push(Token {
                    kind: TokenKind::Value,
                    value,
                    start,
                    end: index,
                });
            }
            _ => {
                let start = index;
                while index < bytes.len()
                    && !bytes[index].is_ascii_whitespace()
                    && !matches!(bytes[index], b'{' | b'}')
                {
                    if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'/') {
                        break;
                    }
                    index += 1;
                }
                if start == index {
                    return Err(format!(
                        "Steam localconfig.vdf contains an invalid token at byte {index}."
                    ));
                }
                tokens.push(Token {
                    kind: TokenKind::Value,
                    value: String::from_utf8_lossy(&bytes[start..index]).into_owned(),
                    start,
                    end: index,
                });
            }
        }
    }
    Ok(tokens)
}

fn brace_pairs(tokens: &[Token]) -> Result<Vec<Option<usize>>, String> {
    let mut pairs = vec![None; tokens.len()];
    let mut stack = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        match token.kind {
            TokenKind::Open => stack.push(index),
            TokenKind::Close => {
                let opening = stack
                    .pop()
                    .ok_or("Steam localconfig.vdf has an unexpected closing brace.")?;
                pairs[opening] = Some(index);
                pairs[index] = Some(opening);
            }
            TokenKind::Value => {}
        }
    }
    if !stack.is_empty() {
        return Err("Steam localconfig.vdf has an unclosed object.".into());
    }
    Ok(pairs)
}

#[derive(Clone, Copy)]
struct Scope {
    opening: Option<usize>,
    closing: Option<usize>,
}

fn entries(
    tokens: &[Token],
    pairs: &[Option<usize>],
    scope: Scope,
) -> Result<Vec<(usize, usize, bool)>, String> {
    let mut result = Vec::new();
    let mut index = scope.opening.map_or(0, |opening| opening + 1);
    let end = scope.closing.unwrap_or(tokens.len());
    while index < end {
        let key = tokens.get(index).ok_or("Invalid Steam VDF entry.")?;
        let value = tokens
            .get(index + 1)
            .ok_or("Steam localconfig.vdf has a key without a value.")?;
        if key.kind != TokenKind::Value {
            return Err("Steam localconfig.vdf has an invalid key-value entry.".into());
        }
        match value.kind {
            TokenKind::Open => {
                let closing =
                    pairs[index + 1].ok_or("Steam localconfig.vdf has an unclosed object.")?;
                result.push((index, index + 1, true));
                index = closing + 1;
            }
            TokenKind::Value => {
                result.push((index, index + 1, false));
                index += 2;
            }
            TokenKind::Close => return Err("Steam localconfig.vdf has an invalid value.".into()),
        }
    }
    Ok(result)
}

fn find_entry(
    tokens: &[Token],
    pairs: &[Option<usize>],
    scope: Scope,
    key: &str,
) -> Result<Option<(usize, usize, bool)>, String> {
    let found: Vec<_> = entries(tokens, pairs, scope)?
        .into_iter()
        .filter(|(key_index, _, _)| tokens[*key_index].value.eq_ignore_ascii_case(key))
        .collect();
    if found.len() > 1 {
        return Err(format!(
            "Steam localconfig.vdf has duplicate {key} entries."
        ));
    }
    Ok(found.first().copied())
}

fn locate_scope(
    tokens: &[Token],
    pairs: &[Option<usize>],
    path: &[String],
) -> Result<(Scope, usize), String> {
    let mut scope = Scope {
        opening: None,
        closing: None,
    };
    for (index, key) in path.iter().enumerate() {
        let Some((_, value_index, is_object)) = find_entry(tokens, pairs, scope, key)? else {
            return Ok((scope, index));
        };
        if !is_object {
            return Err(format!(
                "Steam localconfig.vdf has a non-object {key} entry."
            ));
        }
        scope = Scope {
            opening: Some(value_index),
            closing: pairs[value_index],
        };
    }
    Ok((scope, path.len()))
}

fn indentation(source: &str, tokens: &[Token], scope: Scope) -> (String, String) {
    let Some(opening) = scope.opening else {
        return (String::new(), "\t".into());
    };
    let token = &tokens[opening];
    let line_start = source[..token.start]
        .rfind('\n')
        .map_or(0, |index| index + 1);
    let base: String = source[line_start..token.start]
        .chars()
        .take_while(|character| matches!(character, ' ' | '\t'))
        .collect();
    let close = &tokens[scope.closing.unwrap()];
    let body = &source[token.end..close.start];
    for line in body.split('\n') {
        if line.trim().is_empty() {
            continue;
        }
        let indent: String = line
            .chars()
            .take_while(|character| matches!(character, ' ' | '\t'))
            .collect();
        if indent.starts_with(&base) && indent.len() > base.len() {
            let unit = indent[base.len()..].to_owned();
            return (base, unit);
        }
    }
    (base, "\t".into())
}

fn insert_into_scope(source: &str, tokens: &[Token], scope: Scope, text: &str) -> String {
    let Some(closing) = scope.closing.map(|index| &tokens[index]) else {
        let separator = if source.is_empty() || source.ends_with('\n') {
            ""
        } else if source.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        return format!("{source}{separator}{text}");
    };
    let eol = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let line_start = source[..closing.start]
        .rfind('\n')
        .map_or(0, |index| index + 1);
    if source[line_start..closing.start].trim().is_empty() {
        format!("{}{text}{}", &source[..line_start], &source[line_start..])
    } else {
        let (base, _) = indentation(source, tokens, scope);
        format!(
            "{}{}{text}{base}{}",
            &source[..closing.start],
            eol,
            &source[closing.start..]
        )
    }
}

fn quote(value: &str) -> Result<String, String> {
    if value.contains('\r') || value.contains('\0') {
        return Err("Steam launch options contain unsupported control characters.".into());
    }
    Ok(format!(
        "\"{}\"",
        value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\t', "\\t")
    ))
}

fn nested_text(
    keys: &[String],
    leaf: &str,
    value: &str,
    base: &str,
    unit: &str,
    eol: &str,
) -> Result<String, String> {
    let mut lines = Vec::new();
    for (index, key) in keys.iter().enumerate() {
        lines.push(format!(
            "{base}{}{} {{",
            quote_indent(index + 1, unit),
            quote(key)?
        ));
    }
    lines.push(format!(
        "{base}{}{} {}",
        quote_indent(keys.len() + 1, unit),
        quote(leaf)?,
        quote(value)?
    ));
    for index in (0..keys.len()).rev() {
        lines.push(format!("{base}{}{}", quote_indent(index + 1, unit), "}"));
    }
    Ok(format!("{}{eol}", lines.join(eol)))
}

fn quote_indent(level: usize, unit: &str) -> String {
    unit.repeat(level)
}

fn set_options(source: &str, app_id: &str, value: &str) -> Result<(String, bool), String> {
    if !app_id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("Invalid Steam AppID.".into());
    }
    crate::vdf::parse(source)?;
    let tokens = tokenize(source)?;
    let pairs = brace_pairs(&tokens)?;
    let path: Vec<String> = CONFIG_PATH
        .iter()
        .map(|part| (*part).to_owned())
        .chain(std::iter::once(app_id.to_owned()))
        .collect();
    let (scope, missing) = locate_scope(&tokens, &pairs, &path)?;
    let eol = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    if missing == path.len() {
        if let Some((_, value_index, is_object)) =
            find_entry(&tokens, &pairs, scope, "LaunchOptions")?
        {
            if is_object {
                return Err("Steam LaunchOptions entry is not a string.".into());
            }
            let token = &tokens[value_index];
            let replacement = quote(value)?;
            if token.value == value {
                return Ok((source.to_owned(), false));
            }
            let updated = format!(
                "{}{}{}",
                &source[..token.start],
                replacement,
                &source[token.end..]
            );
            return Ok((updated, true));
        }
        let (base, unit) = indentation(source, &tokens, scope);
        let insertion = format!(
            "{base}{}\"LaunchOptions\" {}{eol}",
            quote_indent(1, &unit),
            quote(value)?
        );
        return Ok((insert_into_scope(source, &tokens, scope, &insertion), true));
    }
    let (base, unit) = indentation(source, &tokens, scope);
    let keys = path[missing..].to_vec();
    let insertion = nested_text(&keys, "LaunchOptions", value, &base, &unit, eol)?;
    Ok((insert_into_scope(source, &tokens, scope, &insertion), true))
}

fn add_command(existing: &str) -> Result<String, String> {
    if existing
        .split_whitespace()
        .collect::<Vec<_>>()
        .windows(3)
        .any(|parts| parts == ["sh", "./cream.sh", "%command%"])
    {
        return Ok(existing.into());
    }
    let count = existing.matches("%command%").count();
    if count > 1 {
        return Err("Steam launch options have multiple %command% placeholders and cannot be changed safely.".into());
    }
    if count == 0 {
        return if existing.trim().is_empty() {
            Ok("sh ./cream.sh %command%".into())
        } else {
            Err("Steam launch options have a custom command that cannot be combined safely.".into())
        };
    }
    Ok(existing.replacen("%command%", "sh ./cream.sh %command%", 1))
}

fn launch_options(source: &str, app_id: &str) -> Result<String, String> {
    let tokens = tokenize(source)?;
    let pairs = brace_pairs(&tokens)?;
    let path: Vec<String> = CONFIG_PATH
        .iter()
        .map(|part| (*part).to_owned())
        .chain(std::iter::once(app_id.to_owned()))
        .collect();
    let (scope, missing) = locate_scope(&tokens, &pairs, &path)?;
    if missing != path.len() {
        return Ok(String::new());
    }
    let Some((_, value_index, is_object)) = find_entry(&tokens, &pairs, scope, "LaunchOptions")?
    else {
        return Ok(String::new());
    };
    if is_object {
        return Err("Steam LaunchOptions entry is ambiguous or invalid.".into());
    }
    Ok(tokens[value_index].value.clone())
}

fn account_id(steam_id: &str) -> Option<String> {
    if steam_id.len() != 17 || !steam_id.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value = steam_id.parse::<u64>().ok()?.checked_sub(STEAM_ID64_BASE)?;
    u32::try_from(value).ok().map(|number| number.to_string())
}

fn get<'a>(value: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    crate::vdf::get(value, key)
}

fn account_from_login_users(source: &str) -> Result<String, String> {
    let document = crate::vdf::parse(source)?;
    let users = get(&document, "users")
        .unwrap_or(&document)
        .as_object()
        .ok_or("Steam loginusers.vdf has no user list.")?;
    let candidates: Vec<_> = users
        .iter()
        .filter_map(|(id, info)| {
            let account = account_id(id)?;
            let most_recent = get(info, "MostRecent")
                .and_then(|value| value.as_str())
                .is_some_and(|value| value == "1");
            let timestamp = get(info, "Timestamp")
                .and_then(|value| value.as_str())
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(0);
            Some((account, most_recent, timestamp))
        })
        .collect();
    let recent: Vec<_> = candidates.iter().filter(|(_, recent, _)| *recent).collect();
    if recent.len() == 1 {
        return Ok(recent[0].0.clone());
    }
    if recent.len() > 1 {
        return Err("Steam has multiple MostRecent accounts; cannot choose safely.".into());
    }
    if candidates.len() == 1 {
        return Ok(candidates[0].0.clone());
    }
    let newest = candidates
        .iter()
        .map(|(_, _, timestamp)| *timestamp)
        .max()
        .unwrap_or(0);
    let newest_users: Vec<_> = candidates
        .iter()
        .filter(|(_, _, timestamp)| *timestamp == newest && newest > 0)
        .collect();
    if newest_users.len() == 1 {
        return Ok(newest_users[0].0.clone());
    }
    Err("Steam active account could not be identified for launch options.".into())
}

fn local_config_path(root: &Path) -> Result<PathBuf, String> {
    let user_data = root.join("userdata");
    let login_users = root.join("config/loginusers.vdf");
    match fs::read_to_string(&login_users) {
        Ok(source) => {
            let account = account_from_login_users(&source)?;
            let config = user_data.join(account).join("config/localconfig.vdf");
            let meta = fs::symlink_metadata(&config)
                .map_err(|_| "error.steam.active_user_localconfig_missing".to_owned())?;
            if !meta.file_type().is_file() {
                return Err("Steam localconfig.vdf is not a regular file.".into());
            }
            Ok(config)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let mut candidates = Vec::new();
            for entry in fs::read_dir(&user_data)
                .map_err(|_| "error.steam.userdata_directory_missing".to_owned())?
            {
                let entry = entry.map_err(|error| error.to_string())?;
                if !entry
                    .file_type()
                    .map_err(|error| error.to_string())?
                    .is_dir()
                    || !entry
                        .file_name()
                        .to_string_lossy()
                        .bytes()
                        .all(|byte| byte.is_ascii_digit())
                {
                    continue;
                }
                let config = entry.path().join("config/localconfig.vdf");
                if fs::symlink_metadata(&config).is_ok_and(|meta| meta.file_type().is_file()) {
                    candidates.push(config);
                }
            }
            match candidates.len() {
                1 => Ok(candidates.remove(0)),
                0 => Err(
                    "Steam localconfig.vdf was not found. Sign into Steam and try again.".into(),
                ),
                _ => Err(
                    "Multiple Steam accounts exist and the active account could not be identified."
                        .into(),
                ),
            }
        }
        Err(error) => Err(format!("Cannot read Steam loginusers.vdf: {error}")),
    }
}

fn steam_running(proc_root: &Path) -> Result<bool, String> {
    for entry in fs::read_dir(proc_root)
        .map_err(|error| format!("Cannot check whether Steam is running: {error}"))?
    {
        let entry = entry.map_err(|error| error.to_string())?;
        if !entry
            .file_type()
            .map_err(|error| error.to_string())?
            .is_dir()
            || !entry
                .file_name()
                .to_string_lossy()
                .bytes()
                .all(|byte| byte.is_ascii_digit())
        {
            continue;
        }
        let process = entry.path();
        let comm = fs::read_to_string(process.join("comm")).unwrap_or_default();
        let executable = fs::read_link(process.join("exe")).unwrap_or_default();
        if comm.trim().eq_ignore_ascii_case("steam")
            || executable
                .file_name()
                .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("steam"))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn write_atomic(path: &Path, contents: &str, mode: u32) -> Result<(), String> {
    let name = path
        .file_name()
        .ok_or("Steam config path has no filename.")?
        .to_string_lossy();
    let temporary = path.with_file_name(format!(".{name}.{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(mode);
        }
        let mut file = options
            .open(&temporary)
            .map_err(|error| error.to_string())?;
        file.write_all(contents.as_bytes())
            .map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&temporary, fs::Permissions::from_mode(mode))
                .map_err(|error| error.to_string())?;
        }
        fs::rename(&temporary, path).map_err(|error| error.to_string())?;
        Ok(())
    })();
    if temporary.exists() {
        let _ = fs::remove_file(temporary);
    }
    result
}

pub struct LaunchOptionChange {
    path: PathBuf,
    original: String,
    updated: String,
    mode: u32,
    changed: bool,
}

impl LaunchOptionChange {
    pub fn rollback(&self) -> Result<bool, String> {
        if !self.changed {
            return Ok(false);
        }
        let current = fs::read_to_string(&self.path).map_err(|error| error.to_string())?;
        if current != self.updated {
            return Ok(false);
        }
        write_atomic(&self.path, &self.original, self.mode)?;
        Ok(true)
    }
}

pub fn ensure_cream_launch_option(
    steam_root: &Path,
    app_id: &str,
) -> Result<LaunchOptionChange, String> {
    if !app_id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("Invalid Steam AppID.".into());
    }
    let path = local_config_path(steam_root)?;
    let metadata = fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
    if !metadata.file_type().is_file() {
        return Err("Steam localconfig.vdf is not a regular file.".into());
    }
    let original = fs::read_to_string(&path).map_err(|error| error.to_string())?;
    let current = launch_options(&original, app_id)?;
    let next = add_command(&current)?;
    let (updated, changed) = set_options(&original, app_id, &next)?;
    if !changed {
        return Ok(LaunchOptionChange {
            path,
            original,
            updated,
            mode: 0o644,
            changed: false,
        });
    }
    if steam_running(Path::new("/proc"))? {
        return Err("error.steam.close_before_launch_option_update".into());
    }
    crate::vdf::parse(&updated)?;
    #[cfg(unix)]
    let mode = {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o777
    };
    #[cfg(not(unix))]
    let mode = 0o644;
    write_atomic(&path, &updated, mode)?;
    Ok(LaunchOptionChange {
        path,
        original,
        updated,
        mode,
        changed: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_existing_launch_command_and_is_idempotent() {
        assert_eq!(
            add_command("-dx11 %command% -windowed").unwrap(),
            "-dx11 sh ./cream.sh %command% -windowed"
        );
        assert_eq!(
            add_command("sh ./cream.sh %command%").unwrap(),
            "sh ./cream.sh %command%"
        );
        assert!(add_command("custom command").is_err());
    }

    #[test]
    fn updates_existing_value_without_reformatting_other_vdf() {
        let source = r#""UserLocalConfigStore" {
    "Software" { "Valve" { "Steam" { "apps" { "42" { "LaunchOptions" "--old %command%" } } } } }
}
"#;
        let (updated, changed) = set_options(source, "42", "--new %command%").unwrap();
        assert!(changed);
        assert_eq!(launch_options(&updated, "42").unwrap(), "--new %command%");
        assert!(updated.contains("\"Software\" { \"Valve\""));
    }

    #[test]
    fn creates_missing_launch_option_path_and_keeps_unicode() {
        let (updated, changed) =
            set_options("\"Other\" \"Keep\"\n", "123", "sh ./cream.sh %command%").unwrap();
        assert!(changed);
        assert_eq!(
            launch_options(&updated, "123").unwrap(),
            "sh ./cream.sh %command%"
        );
        let unicode = "\"Other\" \"Saved game – café ☕\"\n";
        let (updated, _) = set_options(unicode, "124", "sh ./cream.sh %command%").unwrap();
        assert!(updated.contains("Saved game – café ☕"));
    }
}
