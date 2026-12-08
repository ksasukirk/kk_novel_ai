//! 后端文案的即时翻译：Rust 文案目录、提示词元数据等只保留中文源，
//! 目标语（en / ja）首次使用时调用分析模型翻译并缓存。
//! 代码路径: kk_novel_ai/src-tauri/src/i18n_translate.rs
//!
//! 缓存：`{app_data}/i18n/{catalog}.{locale}.json` + `.hash`（源内容版本）。
//! 与 `prompt_translate` 的区别：这里翻译的是「短字符串 JSON 目录」，按条目分块。

use crate::error::{AppError, AppResult};
use crate::llm::{ChatMessage, ChatOptions, LmStudioClient};
use crate::paths;
use crate::settings;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const CATALOG_MESSAGES: &str = "messages";
pub const CATALOG_PROMPT_META: &str = "prompt_meta";
pub const TRANSLATE_PROMPT: &str = "json_translate.md";

const FAIL_BACKOFF: Duration = Duration::from_secs(300);
const CHUNK_CHARS: usize = 3000;
const CHUNK_ENTRIES: usize = 50;

struct Entry {
    version: u64,
    value: Arc<Value>,
}

static MEM: OnceLock<Mutex<HashMap<String, Entry>>> = OnceLock::new();
static FAILED: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();

fn mem() -> &'static Mutex<HashMap<String, Entry>> {
    MEM.get_or_init(|| Mutex::new(HashMap::new()))
}

fn failed() -> &'static Mutex<HashMap<String, Instant>> {
    FAILED.get_or_init(|| Mutex::new(HashMap::new()))
}

fn key(catalog: &str, locale: &str) -> String {
    format!("{catalog}/{locale}")
}

/// 编译期内容哈希（FNV-1a），用于判断缓存是否过期。
pub const fn version_of(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut i = 0;
    while i < bytes.len() {
        hash ^= bytes[i] as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        i += 1;
    }
    hash
}

fn runtime_version(json: &Value) -> u64 {
    match serde_json::to_string(json) {
        Ok(text) => version_of(text.as_bytes()),
        Err(_) => 0,
    }
}

fn cache_paths(catalog: &str, locale: &str) -> AppResult<(PathBuf, PathBuf)> {
    let dir = paths::app_data_dir()?.join("i18n");
    std::fs::create_dir_all(&dir)?;
    let stem = format!("{catalog}.{locale}");
    Ok((
        dir.join(format!("{stem}.json")),
        dir.join(format!("{stem}.hash")),
    ))
}

fn read_disk(catalog: &str, locale: &str, version: u64) -> Option<Value> {
    let (path, hash_path) = cache_paths(catalog, locale).ok()?;
    let stored = std::fs::read_to_string(hash_path).ok()?;
    let stored = u64::from_str_radix(stored.trim(), 16).ok()?;
    if stored != version {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_disk(catalog: &str, locale: &str, version: u64, value: &Value) -> AppResult<()> {
    let (path, hash_path) = cache_paths(catalog, locale)?;
    let text = serde_json::to_string_pretty(value)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text.as_bytes())?;
    match std::fs::rename(&tmp, &path) {
        Ok(()) => {}
        Err(_) => {
            let _ = std::fs::remove_file(&path);
            std::fs::rename(&tmp, &path)?;
        }
    }
    std::fs::write(hash_path, format!("{version:016x}").as_bytes())?;
    Ok(())
}

/// 读取已缓存的译文目录；版本不一致视为未命中。
pub fn cached(catalog: &str, locale: &str, version: u64) -> Option<Arc<Value>> {
    let loc = settings::AppSettings::normalize_locale_code(locale);
    if loc == "zh-CN" {
        return None;
    }
    let k = key(catalog, &loc);
    if let Ok(mut guard) = mem().lock() {
        if let Some(entry) = guard.get(&k) {
            if entry.version == version {
                return Some(entry.value.clone());
            }
            guard.remove(&k);
        }
    }
    let value = read_disk(catalog, &loc, version)?;
    let arc = Arc::new(value);
    if let Ok(mut guard) = mem().lock() {
        guard.insert(
            k,
            Entry {
                version,
                value: arc.clone(),
            },
        );
    }
    Some(arc)
}

fn recently_failed(k: &str) -> bool {
    if let Ok(guard) = failed().lock() {
        if let Some(at) = guard.get(k) {
            return at.elapsed() < FAIL_BACKOFF;
        }
    }
    false
}

fn mark_failed(k: &str) {
    if let Ok(mut guard) = failed().lock() {
        guard.insert(k.to_string(), Instant::now());
    }
}

async fn try_ensure(
    catalog: &str,
    locale: &str,
    version: u64,
    source: &Value,
) -> AppResult<Arc<Value>> {
    let loc = settings::AppSettings::normalize_locale_code(locale);
    if loc == "zh-CN" {
        return Err(AppError::msg("no translation needed for zh-CN"));
    }
    if let Some(hit) = cached(catalog, &loc, version) {
        return Ok(hit);
    }
    let k = key(catalog, &loc);
    if recently_failed(&k) {
        return Err(AppError::msg("recent translation failure; backoff"));
    }

    let s = settings::load_settings()?;
    let client = LmStudioClient::from_settings(&s);
    let mut flat: Vec<(Vec<String>, String)> = Vec::new();
    flatten(source, &mut Vec::new(), &mut flat);
    if flat.is_empty() {
        return Err(AppError::msg("empty source catalog"));
    }

    let mut merged = Value::Object(Map::new());
    let mut chunk: Vec<(Vec<String>, String)> = Vec::new();
    let mut chunk_chars = 0usize;
    for entry in flat {
        let size = entry.1.chars().count() + entry.0.join(".").len();
        if !chunk.is_empty() && (chunk.len() >= CHUNK_ENTRIES || chunk_chars + size > CHUNK_CHARS) {
            merge_chunk(&mut merged, &chunk, &loc, &s, &client).await?;
            chunk.clear();
            chunk_chars = 0;
        }
        chunk_chars += size;
        chunk.push(entry);
    }
    if !chunk.is_empty() {
        merge_chunk(&mut merged, &chunk, &loc, &s, &client).await?;
    }

    write_disk(catalog, &loc, version, &merged)?;
    let arc = Arc::new(merged);
    if let Ok(mut guard) = mem().lock() {
        guard.insert(
            k,
            Entry {
                version,
                value: arc.clone(),
            },
        );
    }
    Ok(arc)
}

async fn merge_chunk(
    merged: &mut Value,
    chunk: &[(Vec<String>, String)],
    locale: &str,
    s: &settings::AppSettings,
    client: &LmStudioClient,
) -> AppResult<()> {
    let translated = translate_chunk(chunk, locale, s, client).await?;
    let mut flat: Vec<(Vec<String>, String)> = Vec::new();
    flatten(&translated, &mut Vec::new(), &mut flat);
    for (path, text) in flat {
        set_path(merged, &path, text);
    }
    Ok(())
}

async fn translate_chunk(
    chunk: &[(Vec<String>, String)],
    locale: &str,
    s: &settings::AppSettings,
    client: &LmStudioClient,
) -> AppResult<Value> {
    let mut input = Value::Object(Map::new());
    for (path, text) in chunk {
        set_path(&mut input, path, text.clone());
    }
    let template = crate::prompt_i18n::zh_prompt(TRANSLATE_PROMPT);
    if template.trim().is_empty() {
        return Err(AppError::msg("missing json_translate.md"));
    }
    let model = s.resolve_analysis_model().to_string();
    let mut user = template
        .replace("{{locale}}", locale)
        .replace("{{lang_name}}", lang_name(locale))
        .replace("{{json}}", &serde_json::to_string(&input)?);
    let max_tokens =
        ((serde_json::to_string(&input)?.chars().count() as u32) * 2 + 512).clamp(1024, 8192);

    for attempt in 0..2 {
        let messages = vec![
            ChatMessage {
                role: "system".into(),
                content: "你是严谨的界面文案译者，只输出 JSON。".into(),
            },
            ChatMessage {
                role: "user".into(),
                content: user.clone(),
            },
        ];
        let options = ChatOptions {
            model: Some(model.clone()),
            temperature: Some(0.1),
            max_tokens: Some(max_tokens),
            stream: false,
            ..Default::default()
        };
        let reply = client.chat(s, &messages, &options).await?;
        let parsed = parse_json_object(&reply.text)?;
        if validate_chunk(chunk, &parsed).is_ok() {
            return Ok(parsed);
        }
        if attempt == 0 {
            user.push_str(
                "\n\n注意：上一次译文缺失/新增了键，或改动了 {name} 占位符。请严格保持键名、层级、条目数量与占位符不变后重译。",
            );
        } else {
            return Err(AppError::msg("json translation validation failed"));
        }
    }
    Err(AppError::msg("json translation failed"))
}

fn parse_json_object(raw: &str) -> AppResult<Value> {
    let mut t = raw.trim();
    if let Some(rest) = t.strip_prefix("```json") {
        t = rest;
    } else if let Some(rest) = t.strip_prefix("```") {
        t = rest;
    }
    let t = t.trim();
    let t = match t.rfind("```") {
        Some(i) => &t[..i],
        None => t,
    };
    let value: Value = serde_json::from_str(t.trim())?;
    if !value.is_object() {
        return Err(AppError::msg("translation is not a JSON object"));
    }
    Ok(value)
}

/// 逐条校验：键集合一致、值非空、`{name}` 占位符不变。
pub(crate) fn validate_chunk(src: &[(Vec<String>, String)], translated: &Value) -> AppResult<()> {
    let mut out: Vec<(Vec<String>, String)> = Vec::new();
    flatten(translated, &mut Vec::new(), &mut out);
    if out.len() != src.len() {
        return Err(AppError::msg(format!(
            "entry count changed: {} -> {}",
            src.len(),
            out.len()
        )));
    }
    let map: HashMap<String, String> = out
        .into_iter()
        .map(|(path, value)| (path.join("."), value))
        .collect();
    for (path, source) in src {
        let key = path.join(".");
        let Some(target) = map.get(&key) else {
            return Err(AppError::msg(format!("missing key: {key}")));
        };
        if target.trim().is_empty() {
            return Err(AppError::msg(format!("empty translation: {key}")));
        }
        if placeholders(source) != placeholders(target) {
            return Err(AppError::msg(format!("placeholders changed: {key}")));
        }
    }
    Ok(())
}

fn flatten(value: &Value, prefix: &mut Vec<String>, out: &mut Vec<(Vec<String>, String)>) {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                prefix.push(k.clone());
                flatten(v, prefix, out);
                prefix.pop();
            }
        }
        Value::Array(items) => {
            for (i, v) in items.iter().enumerate() {
                prefix.push(i.to_string());
                flatten(v, prefix, out);
                prefix.pop();
            }
        }
        Value::String(s) => out.push((prefix.clone(), s.clone())),
        other => out.push((prefix.clone(), other.to_string())),
    }
}

fn set_path(root: &mut Value, path: &[String], text: String) {
    fn rec(cur: &mut Value, path: &[String], text: &str) {
        if path.is_empty() {
            *cur = Value::String(text.to_string());
            return;
        }
        if !cur.is_object() {
            *cur = Value::Object(Map::new());
        }
        let map = cur.as_object_mut().expect("object");
        let child = map
            .entry(path[0].clone())
            .or_insert_with(|| Value::Object(Map::new()));
        rec(child, &path[1..], text);
    }
    rec(root, path, &text);
}

fn placeholders(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{' {
            let mut j = i + 1;
            let mut buf = String::new();
            while j < chars.len() && chars[j] != '}' {
                buf.push(chars[j]);
                j += 1;
            }
            let name = buf.trim();
            if j < chars.len()
                && !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                let token = format!("{{{name}}}");
                if !out.contains(&token) {
                    out.push(token);
                }
            }
            i = j;
        }
        i += 1;
    }
    out.sort();
    out
}

fn lang_name(locale: &str) -> &'static str {
    match locale {
        "en" => "English",
        "ja" => "日本語",
        _ => "简体中文",
    }
}

/// Rust 文案目录（errors / longform）按目标语准备好译文。
pub async fn ensure_messages(locale: &str) -> AppResult<()> {
    let loc = settings::AppSettings::normalize_locale_code(locale);
    if loc == "zh-CN" {
        return Ok(());
    }
    let source = crate::i18n::zh_catalog();
    let version = crate::i18n::MESSAGES_VERSION;
    match try_ensure(CATALOG_MESSAGES, &loc, version, source).await {
        Ok(_) => Ok(()),
        Err(err) => {
            mark_failed(&key(CATALOG_MESSAGES, &loc));
            Err(err)
        }
    }
}

/// 提示词分组 / 标题 / 说明按界面语言准备好译文。
pub async fn ensure_prompt_meta(locale: &str) -> AppResult<()> {
    let loc = settings::AppSettings::normalize_locale_code(locale);
    if loc == "zh-CN" {
        return Ok(());
    }
    let source = crate::prompt_store::meta_source();
    let version = runtime_version(&source);
    match try_ensure(CATALOG_PROMPT_META, &loc, version, &source).await {
        Ok(_) => Ok(()),
        Err(err) => {
            mark_failed(&key(CATALOG_PROMPT_META, &loc));
            Err(err)
        }
    }
}

pub fn messages(locale: &str) -> Option<Arc<Value>> {
    let loc = settings::AppSettings::normalize_locale_code(locale);
    cached(CATALOG_MESSAGES, &loc, crate::i18n::MESSAGES_VERSION)
}

pub fn prompt_meta(locale: &str) -> Option<Arc<Value>> {
    let loc = settings::AppSettings::normalize_locale_code(locale);
    let source = crate::prompt_store::meta_source();
    cached(CATALOG_PROMPT_META, &loc, runtime_version(&source))
}

/// 启动 / 设置变更后预热：把界面临时文案与提示词元数据提前翻译好。
pub async fn prewarm() {
    let Ok(s) = settings::load_settings() else {
        return;
    };
    let ui = settings::AppSettings::normalize_locale_code(&s.ui_locale);
    let writing = settings::AppSettings::normalize_locale_code(&s.writing_locale);
    let mut locales = vec![ui.clone(), writing];
    locales.sort();
    locales.dedup();
    for loc in locales {
        if loc != "zh-CN" {
            let _ = ensure_messages(&loc).await;
        }
    }
    if ui != "zh-CN" {
        let _ = ensure_prompt_meta(&ui).await;
    }
}

/// 设置变更时调用：清掉内存缓存，避免旧语言残留。
pub fn reset_memory() {
    if let Ok(mut guard) = mem().lock() {
        guard.clear();
    }
    if let Ok(mut guard) = failed().lock() {
        guard.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, text: &str) -> (Vec<String>, String) {
        (
            path.split('.').map(|s| s.to_string()).collect::<Vec<_>>(),
            text.to_string(),
        )
    }

    #[test]
    fn version_is_stable_and_content_sensitive() {
        assert_eq!(version_of(b"abc"), version_of(b"abc"));
        assert_ne!(version_of(b"abc"), version_of(b"abd"));
    }

    #[test]
    fn flatten_and_set_roundtrip() {
        let value = serde_json::json!({"a": {"b": "x", "c": "y"}, "d": "z"});
        let mut flat = Vec::new();
        flatten(&value, &mut Vec::new(), &mut flat);
        assert_eq!(flat.len(), 3);
        let mut rebuilt = Value::Object(Map::new());
        for (path, text) in flat {
            set_path(&mut rebuilt, &path, text);
        }
        assert_eq!(rebuilt, value);
    }

    #[test]
    fn validate_accepts_translated_values() {
        let src = vec![
            entry("errors.save", "保存失败 {name}"),
            entry("longform.start", "开始"),
        ];
        let translated = serde_json::json!({
            "errors": {"save": "Save failed {name}"},
            "longform": {"start": "Start"}
        });
        assert!(validate_chunk(&src, &translated).is_ok());
    }

    #[test]
    fn validate_rejects_missing_key_or_placeholder() {
        let src = vec![entry("errors.save", "保存失败 {name}")];
        assert!(validate_chunk(&src, &serde_json::json!({"errors": {}})).is_err());
        assert!(validate_chunk(
            &src,
            &serde_json::json!({"errors": {"save": "Save failed"}})
        )
        .is_err());
        assert!(validate_chunk(
            &src,
            &serde_json::json!({"errors": {"save": "Save failed {name}"}})
        )
        .is_ok());
    }

    #[test]
    fn cached_skips_chinese() {
        assert!(cached(CATALOG_MESSAGES, "zh-CN", 1).is_none());
    }

    #[tokio::test]
    async fn translates_json_chunk_with_mock_server() {
        use std::io::{Read, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let translated = serde_json::json!({
            "errors": {"save": "Save failed {name}"},
            "longform": {"start": "Start"}
        });
        let payload = serde_json::json!({
            "choices": [{ "message": { "role": "assistant", "content": translated.to_string() } }],
            "usage": { "prompt_tokens": 8, "completion_tokens": 8, "total_tokens": 16 }
        });
        let body = payload.to_string();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .ok();
            let mut buf: Vec<u8> = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                match stream.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        buf.extend_from_slice(&chunk[..n]);
                        let text = String::from_utf8_lossy(&buf).to_string();
                        if let Some(pos) = text.find("\r\n\r\n") {
                            let head = &text[..pos];
                            let len = head
                                .lines()
                                .find_map(|line| {
                                    line.to_ascii_lowercase()
                                        .strip_prefix("content-length:")
                                        .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                                })
                                .unwrap_or(0);
                            if buf.len() >= pos + 4 + len {
                                break;
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        });

        let s = settings::AppSettings {
            base_url: format!("http://{addr}"),
            api_key: "test".into(),
            model: "m".into(),
            analysis_model: "m".into(),
            ..Default::default()
        };
        let client = LmStudioClient::from_settings(&s);
        let src = vec![
            entry("errors.save", "保存失败 {name}"),
            entry("longform.start", "开始"),
        ];
        let out = translate_chunk(&src, "en", &s, &client)
            .await
            .expect("translated");
        assert_eq!(out["errors"]["save"], "Save failed {name}");
        assert_eq!(out["longform"]["start"], "Start");
        server.join().expect("join");
    }
}
