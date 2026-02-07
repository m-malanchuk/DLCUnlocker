use serde_json::{Map, Value};

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Value,
    Open,
    Close,
}
#[derive(Debug, Clone)]
struct Token {
    kind: Kind,
    value: String,
    offset: usize,
}

fn tokenize(source: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = source.chars().collect();
    let mut index = 0;
    let mut tokens = Vec::new();
    while index < chars.len() {
        if chars[index].is_whitespace() {
            index += 1;
            continue;
        }
        if chars[index] == '/' && chars.get(index + 1) == Some(&'/') {
            index += 2;
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
            }
            continue;
        }
        match chars[index] {
            '{' => {
                tokens.push(Token {
                    kind: Kind::Open,
                    value: "{".into(),
                    offset: index,
                });
                index += 1;
            }
            '}' => {
                tokens.push(Token {
                    kind: Kind::Close,
                    value: "}".into(),
                    offset: index,
                });
                index += 1;
            }
            '"' => {
                let start = index;
                index += 1;
                let mut value = String::new();
                let mut closed = false;
                while index < chars.len() {
                    match chars[index] {
                        '"' => {
                            index += 1;
                            closed = true;
                            break;
                        }
                        '\\' => {
                            index += 1;
                            if index >= chars.len() {
                                break;
                            }
                            value.push(match chars[index] {
                                'n' => '\n',
                                't' => '\t',
                                c => c,
                            });
                            index += 1;
                        }
                        c => {
                            value.push(c);
                            index += 1;
                        }
                    }
                }
                if !closed {
                    return Err(format!("Unterminated VDF string at character {start}."));
                }
                tokens.push(Token {
                    kind: Kind::Value,
                    value,
                    offset: start,
                });
            }
            _ => {
                let start = index;
                while index < chars.len()
                    && !chars[index].is_whitespace()
                    && !matches!(chars[index], '{' | '}')
                {
                    if chars[index] == '/' && chars.get(index + 1) == Some(&'/') {
                        break;
                    }
                    index += 1;
                }
                if index == start {
                    return Err(format!("Unexpected VDF character at {index}."));
                }
                tokens.push(Token {
                    kind: Kind::Value,
                    value: chars[start..index].iter().collect(),
                    offset: start,
                });
            }
        }
    }
    Ok(tokens)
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

fn parse_object(
    tokens: &[Token],
    cursor: &mut usize,
    nested: bool,
    length: usize,
) -> Result<Value, String> {
    let mut object = Map::new();
    while *cursor < tokens.len() {
        let token = &tokens[*cursor];
        if token.kind == Kind::Close {
            if !nested {
                return Err(format!(
                    "Unexpected closing VDF brace at character {}.",
                    token.offset
                ));
            }
            *cursor += 1;
            return Ok(Value::Object(object));
        }
        if token.kind != Kind::Value {
            return Err(format!("Expected VDF key at character {}.", token.offset));
        }
        let key = token.value.clone();
        *cursor += 1;
        let value = tokens
            .get(*cursor)
            .ok_or_else(|| format!("Missing VDF value at character {length}."))?;
        match value.kind {
            Kind::Open => {
                *cursor += 1;
                add_entry(
                    &mut object,
                    key,
                    parse_object(tokens, cursor, true, length)?,
                );
            }
            Kind::Value => {
                add_entry(&mut object, key, Value::String(value.value.clone()));
                *cursor += 1;
            }
            Kind::Close => {
                return Err(format!("Expected VDF value at character {}.", value.offset));
            }
        }
    }
    if nested {
        return Err(format!("Missing closing VDF brace at character {length}."));
    }
    Ok(Value::Object(object))
}

pub fn parse(source: &str) -> Result<Value, String> {
    let tokens = tokenize(source)?;
    let mut cursor = 0;
    parse_object(&tokens, &mut cursor, false, source.chars().count())
}

pub fn get<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value
        .as_object()?
        .iter()
        .find(|(candidate, _)| candidate.eq_ignore_ascii_case(key))
        .map(|(_, item)| item)
}
pub fn get_str<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    get(value, key)?.as_str()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_nested_comments_escapes_and_case_insensitive_keys() {
        let value = parse("// comment\n\"AppState\" { \"Name\" \"A\\nB\" \"InstalledDepots\" { \"7\" { \"manifest\" \"9\" } } }").unwrap();
        let app = get(&value, "appstate").unwrap();
        assert_eq!(get_str(app, "name"), Some("A\nB"));
        let depots = get(app, "InstalledDepots").unwrap();
        assert_eq!(get_str(get(depots, "7").unwrap(), "manifest"), Some("9"));
    }
    #[test]
    fn rejects_unbalanced_objects() {
        assert!(parse("\"x\" { \"y\" \"z\"").is_err());
        assert!(parse("}").is_err());
    }
}
