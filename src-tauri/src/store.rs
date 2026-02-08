use crate::{
    db::{Database, now_ms},
    model::SteamSearchResult,
};
use reqwest::blocking::Client;
use serde_json::{Value, json};
use std::{collections::HashMap, time::Duration};

const TTL_MS: i64 = 24 * 60 * 60 * 1000;

fn steam_language(locale: &str) -> &'static str {
    match locale {
        "zh-CN" => "schinese",
        "ru" => "russian",
        "uk" => "ukrainian",
        "es" => "spanish",
        "pt-BR" => "brazilian",
        "de" => "german",
        "fr" => "french",
        "ja" => "japanese",
        "pl" => "polish",
        "ko" => "koreana",
        "it" => "italian",
        _ => "english",
    }
}

pub fn client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(9))
        .user_agent("DLC-Unlocker/1.0.0")
        .build()
        .map_err(|e| e.to_string())
}

fn detail_record(client: &Client, id: &str, language: &str) -> Result<Option<Value>, String> {
    let response = client
        .get("https://store.steampowered.com/api/appdetails/")
        .query(&[("appids", id), ("cc", "us"), ("l", language)])
        .header("Accept", "application/json")
        .send()
        .map_err(|_| "error.steam.store_request_failed")?;
    if !response.status().is_success() {
        return Err("error.steam.store_http_error".into());
    }
    let payload: Value = response
        .json()
        .map_err(|_| "error.steam.store_response_invalid")?;
    let Some(data) = payload
        .get(id)
        .filter(|entry| entry.get("success").and_then(Value::as_bool) == Some(true))
        .and_then(|entry| entry.get("data"))
    else {
        return Ok(None);
    };
    let record = json!({
      "appId":id,
      "language":language,
      "type":data.get("type").and_then(Value::as_str).unwrap_or(""),
      "name":data.get("name").and_then(Value::as_str).unwrap_or(""),
      "platforms":{"linux":data.pointer("/platforms/linux").and_then(Value::as_bool).unwrap_or(false),"windows":data.pointer("/platforms/windows").and_then(Value::as_bool).unwrap_or(false)},
      "dlcIds":data.get("dlc").and_then(Value::as_array).map(|a|a.iter().filter_map(|v|v.as_u64().map(|n|n.to_string()).or_else(||v.as_str().map(str::to_owned))).filter(|s|s.bytes().all(|c|c.is_ascii_digit())).collect::<Vec<_>>()).unwrap_or_default()
    });
    Ok(Some(record))
}

fn details_request(
    client: &Client,
    ids: &[String],
    language: &str,
) -> Result<HashMap<String, Value>, String> {
    let clean: Vec<_> = ids
        .iter()
        .filter(|id| id.bytes().all(|c| c.is_ascii_digit()))
        .cloned()
        .collect();
    if clean.is_empty() {
        return Ok(HashMap::new());
    }
    let mut result = HashMap::new();
    let mut first_error = None;
    for batch in clean.chunks(6) {
        let responses = std::thread::scope(|scope| {
            batch
                .iter()
                .map(|id| {
                    let id = id.clone();
                    let client = client.clone();
                    let language = language.to_owned();
                    scope.spawn(move || {
                        let response = detail_record(&client, &id, &language);
                        (id, response)
                    })
                })
                .map(|request| request.join())
                .collect::<Vec<_>>()
        });

        for response in responses {
            let Ok((id, response)) = response else {
                first_error.get_or_insert_with(|| "error.steam.store_request_failed".to_owned());
                continue;
            };
            match response {
                Ok(Some(record)) => {
                    result.insert(id, record);
                }
                Ok(None) => {}
                Err(error) => {
                    first_error.get_or_insert(error);
                }
            }
        }
    }
    if result.is_empty()
        && let Some(error) = first_error
    {
        return Err(error);
    }
    Ok(result)
}

pub fn search_games(
    client: &Client,
    term: &str,
    locale: &str,
) -> Result<Vec<SteamSearchResult>, String> {
    let query = term.trim();
    if query.len() < 2 {
        return Ok(vec![]);
    }
    if query.len() > 100 {
        return Err("error.steam.search_query_too_long".into());
    }
    let response = client
        .get("https://store.steampowered.com/api/storesearch/")
        .query(&[("term", query), ("cc", "US"), ("l", steam_language(locale))])
        .send()
        .map_err(|_| "error.steam.search_request_failed")?;
    if !response.status().is_success() {
        return Err("error.steam.store_http_error".into());
    }
    let value: Value = response
        .json()
        .map_err(|_| "error.steam.search_response_invalid")?;
    let candidates: Vec<SteamSearchResult> = value
        .get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let id = item.get("id")?.as_u64()?.to_string();
            let name = item.get("name")?.as_str()?.trim();
            (item.get("type").and_then(Value::as_str) == Some("app") && !name.is_empty()).then(
                || SteamSearchResult {
                    app_id: id,
                    name: name.into(),
                },
            )
        })
        .take(12)
        .collect();
    let infos = details_request(
        client,
        &candidates
            .iter()
            .map(|x| x.app_id.clone())
            .collect::<Vec<_>>(),
        steam_language(locale),
    )?;
    Ok(candidates
        .into_iter()
        .filter(|item| {
            infos
                .get(&item.app_id)
                .and_then(|v| v.get("type"))
                .and_then(Value::as_str)
                == Some("game")
        })
        .collect())
}

pub struct CatalogResult {
    pub name: String,
    pub platforms: Value,
    pub dlc: Vec<(String, String, bool)>,
    pub stale: bool,
    pub unavailable: bool,
    pub error: Option<String>,
}

pub fn get_details(
    db: &Database,
    client: &Client,
    app_id: &str,
    fallback_name: &str,
    locale: &str,
) -> CatalogResult {
    let language = steam_language(locale);
    let cached = db
        .get_catalog(app_id)
        .filter(|(entry, _)| entry.get("language").and_then(Value::as_str) == Some(language));
    let fresh = cached
        .as_ref()
        .is_some_and(|(_, at)| now_ms() - *at < TTL_MS && *at > 0);
    let mut game = cached.as_ref().map(|(v, _)| v.clone());
    let mut error = None;
    if !fresh {
        match details_request(client, &[app_id.to_string()], language) {
            Ok(values) => {
                if let Some(value) = values.get(app_id) {
                    game = Some(value.clone());
                    let _ = db.save_catalog(app_id, value, now_ms());
                }
            }
            Err(_) => error = Some("error.steam.catalog_refresh_failed".into()),
        }
    }
    let Some(game) = game else {
        return CatalogResult {
            name: fallback_name.into(),
            platforms: json!({"linux":false,"windows":false}),
            dlc: vec![],
            stale: false,
            unavailable: true,
            error,
        };
    };
    let dlc_ids: Vec<String> = game
        .get("dlcIds")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    let mut names = HashMap::new();
    for id in &dlc_ids {
        if let Some((entry, at)) = db.get_catalog(id) {
            let name = entry.get("name").and_then(Value::as_str).unwrap_or("");
            if entry.get("language").and_then(Value::as_str) == Some(language)
                && !name.is_empty()
                && now_ms() - at < TTL_MS
            {
                names.insert(id.clone(), name.to_string());
            }
        }
    }
    let stale: Vec<_> = dlc_ids
        .iter()
        .filter(|id| !names.contains_key(*id))
        .cloned()
        .collect();
    if !stale.is_empty() {
        if let Ok(items) = details_request(client, &stale, language) {
            for (id, item) in items {
                let name = item
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if !name.is_empty() && !name.eq_ignore_ascii_case(&format!("DLC {id}")) {
                    let _ = db.save_catalog(&id, &item, now_ms());
                    names.insert(id, name);
                }
            }
        }
    }
    let dlc = dlc_ids
        .into_iter()
        .map(|id| {
            let name = names
                .get(&id)
                .cloned()
                .unwrap_or_else(|| "Name unavailable".to_owned());
            let available = names.contains_key(&id);
            (id, name, available)
        })
        .collect();
    let name = game
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(fallback_name)
        .to_string();
    CatalogResult {
        name,
        platforms: game.get("platforms").cloned().unwrap_or_else(|| json!({})),
        dlc,
        stale: error.is_some(),
        unavailable: false,
        error,
    }
}
