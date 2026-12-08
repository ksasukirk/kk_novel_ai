//! 提示词即时翻译：内置模板只保留中文，英文 / 日文按需翻译并缓存。
//! 代码路径: kk_novel_ai/src-tauri/src/prompt_translate.rs
//!
//! 缓存位置：`{app_data}/prompts/.i18n/{locale}/{name}`，旁边 `{name}.hash` 记录源文哈希。
//! 中文模板（含用户覆盖）改动后哈希失效，下次使用会重新翻译。
//! 翻译失败时调用方回退中文模板，不影响生成。

use crate::error::{AppError, AppResult};
use crate::llm::{ChatMessage, ChatOptions, LmStudioClient};
use crate::paths;
use crate::settings;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

/// 翻译用的模板本身永远保持中文，不参与翻译。
pub const TRANSLATE_PROMPT: &str = "prompt_translate.md";

struct Entry {
    hash: u64,
    text: &'static str,
}

static MEM: OnceLock<Mutex<HashMap<String, Entry>>> = OnceLock::new();
static FAILED: OnceLock<Mutex<HashMap<String, std::time::Instant>>> = OnceLock::new();

fn mem() -> &'static Mutex<HashMap<String, Entry>> {
    MEM.get_or_init(|| Mutex::new(HashMap::new()))
}

fn failed() -> &'static Mutex<HashMap<String, std::time::Instant>> {
    FAILED.get_or_init(|| Mutex::new(HashMap::new()))
}

const FAIL_BACKOFF: std::time::Duration = std::time::Duration::from_secs(300);

fn recently_failed(key: &str) -> bool {
    if let Ok(guard) = failed().lock() {
        if let Some(at) = guard.get(key) {
            return at.elapsed() < FAIL_BACKOFF;
        }
    }
    false
}

fn mark_failed(key: &str) {
    if let Ok(mut guard) = failed().lock() {
        guard.insert(key.to_string(), std::time::Instant::now());
    }
}

fn key(locale: &str, name: &str) -> String {
    format!("{locale}/{name}")
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn lang_name(locale: &str) -> &'static str {
    match locale {
        "en" => "English",
        "ja" => "日本語",
        _ => "简体中文",
    }
}

fn source_hash(name: &str) -> u64 {
    fnv1a(crate::prompt_i18n::zh_prompt(name).as_bytes())
}

fn cache_dir(locale: &str) -> AppResult<PathBuf> {
    let dir = paths::prompts_dir()?.join(".i18n").join(locale);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn cache_paths(name: &str, locale: &str) -> AppResult<(PathBuf, PathBuf)> {
    let dir = cache_dir(locale)?;
    Ok((dir.join(name), dir.join(format!("{name}.hash"))))
}

fn read_disk(name: &str, locale: &str, hash: u64) -> Option<String> {
    let (path, hash_path) = cache_paths(name, locale).ok()?;
    let stored = std::fs::read_to_string(hash_path).ok()?;
    let stored = u64::from_str_radix(stored.trim(), 16).ok()?;
    if stored != hash {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

fn write_disk(name: &str, locale: &str, hash: u64, text: &str) -> AppResult<()> {
    let (path, hash_path) = cache_paths(name, locale)?;
    let tmp = path.with_extension("md.tmp");
    std::fs::write(&tmp, text.as_bytes())?;
    match std::fs::rename(&tmp, &path) {
        Ok(()) => {}
        Err(_) => {
            let _ = std::fs::remove_file(&path);
            std::fs::rename(&tmp, &path)?;
        }
    }
    std::fs::write(hash_path, format!("{hash:016x}").as_bytes())?;
    Ok(())
}

/// 读取已缓存的翻译；缓存过期（中文模板变了）返回 None。
pub fn cached(name: &str, locale: &str) -> Option<&'static str> {
    let loc = crate::settings::AppSettings::normalize_locale_code(locale);
    if loc == "zh-CN" || name == TRANSLATE_PROMPT {
        return None;
    }
    let hash = source_hash(name);
    let key = key(&loc, name);
    if let Ok(mut guard) = mem().lock() {
        if let Some(entry) = guard.get(&key) {
            if entry.hash == hash {
                return Some(entry.text);
            }
            guard.remove(&key);
        }
    }
    let text = read_disk(name, &loc, hash)?;
    let leaked: &'static str = Box::leak(text.into_boxed_str());
    if let Ok(mut guard) = mem().lock() {
        guard.insert(key, Entry { hash, text: leaked });
    }
    Some(leaked)
}

/// 中文模板保存 / 重置后清掉内存翻译缓存（磁盘靠哈希自动失效）。
pub fn invalidate(name: &str) {
    if let Ok(mut guard) = mem().lock() {
        guard.retain(|k, _| !k.ends_with(&format!("/{name}")));
    }
    if let Ok(mut guard) = failed().lock() {
        guard.retain(|k, _| !k.ends_with(&format!("/{name}")));
    }
}

/// 确保这些模板在目标语下已有可用翻译；失败只记日志，调用方继续用中文。
pub async fn ensure_all(names: &[&str], locale: &str) {
    for name in names {
        ensure(name, locale).await;
    }
}

pub async fn ensure(name: &str, locale: &str) {
    let loc = settings::AppSettings::normalize_locale_code(locale);
    if let Err(err) = try_ensure(name, &loc).await {
        // 失败后 5 分钟内不再重试，避免每次生成都白等一次翻译调用。
        mark_failed(&key(&loc, name));
        eprintln!(
            "[prompt-translate] {}/{} 翻译失败，回退中文模板: {}",
            loc, name, err
        );
    }
}

async fn try_ensure(name: &str, locale: &str) -> AppResult<()> {
    let loc = settings::AppSettings::normalize_locale_code(locale);
    if loc == "zh-CN" || name == TRANSLATE_PROMPT {
        return Ok(());
    }
    let source = crate::prompt_i18n::zh_prompt(name);
    if source.trim().is_empty() {
        return Ok(());
    }
    if cached(name, &loc).is_some() {
        return Ok(());
    }
    let fail_key = key(&loc, name);
    if recently_failed(&fail_key) {
        return Err(AppError::msg("recent translation failure; backoff"));
    }

    let s = settings::load_settings()?;
    let client = LmStudioClient::from_settings(&s);
    let text = translate_text(source, &loc, &s, &client).await?;
    write_disk(name, &loc, source_hash(name), &text)?;
    let leaked: &'static str = Box::leak(text.into_boxed_str());
    if let Ok(mut guard) = mem().lock() {
        guard.insert(
            key(&loc, name),
            Entry {
                hash: source_hash(name),
                text: leaked,
            },
        );
    }
    Ok(())
}

/// 调一次分析模型完成翻译；失败时带一次更强约束重试。
async fn translate_text(
    source: &str,
    locale: &str,
    s: &settings::AppSettings,
    client: &LmStudioClient,
) -> AppResult<String> {
    let template = crate::prompt_i18n::zh_prompt(TRANSLATE_PROMPT);
    if template.trim().is_empty() {
        return Err(AppError::msg("missing prompt_translate.md"));
    }
    let model = s.resolve_analysis_model().to_string();
    let mut user = template
        .replace("{{locale}}", locale)
        .replace("{{lang_name}}", lang_name(locale))
        .replace("{{source}}", source);

    let max_tokens = ((source.chars().count() as u32).saturating_mul(3) + 512).clamp(1024, 8192);
    for attempt in 0..2 {
        let messages = vec![
            ChatMessage {
                role: "system".into(),
                content: "你是严谨的技术文档译者，只输出译文。".into(),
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
        let text = strip_fence(&reply.text);
        if validate(source, &text).is_ok() {
            return Ok(text);
        }
        if attempt == 0 {
            user.push_str(
                "\n\n注意：上一次译文丢失或改动了变量占位符 / JSON 键名 / 列表条目。请严格保留所有双花括号占位符、JSON 键名、枚举值与列表条数后重译。",
            );
        } else {
            return Err(AppError::msg("translation validation failed"));
        }
    }
    Err(AppError::msg("translation failed"))
}

fn strip_fence(raw: &str) -> String {
    let mut t = raw.trim();
    if let Some(rest) = t.strip_prefix("```markdown") {
        t = rest;
    } else if let Some(rest) = t.strip_prefix("```md") {
        t = rest;
    } else if let Some(rest) = t.strip_prefix("```") {
        t = rest;
    }
    let t = t.trim();
    let t = match t.rfind("```") {
        Some(i) => &t[..i],
        None => t,
    };
    t.trim().to_string()
}

fn placeholders(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            break;
        };
        let name = after[..end].trim();
        if !name.is_empty() && !out.iter().any(|x| x == name) {
            out.push(name.to_string());
        }
        rest = &after[end + 2..];
    }
    out.sort();
    out
}

fn bullet_count(text: &str) -> usize {
    text.lines()
        .map(|l| l.trim_start())
        .filter(|l| {
            (l.starts_with("- ")
                || l.starts_with("* ")
                || l.starts_with("・")
                || l.starts_with("• "))
                && l.chars().count() > 1
        })
        .count()
}

fn heading_count(text: &str) -> usize {
    text.lines()
        .filter(|l| l.trim_start().starts_with('#'))
        .count()
}

/// 反引号 / 双引号里的 ASCII 标识符（JSON 键名、字段名、枚举值）必须原样保留。
fn protected_tokens(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '`' || c == '"' {
            let quote = c;
            let mut j = i + 1;
            let mut buf = String::new();
            while j < chars.len() && chars[j] != quote {
                buf.push(chars[j]);
                j += 1;
            }
            // 只收敛“看起来像标识符 / 枚举”的内容，避免把自然语言句子当成 token。
            if !buf.is_empty()
                && buf.chars().count() <= 48
                && buf.chars().all(|x| {
                    x.is_ascii_alphanumeric()
                        || matches!(x, '_' | '-' | '.' | '|' | ':' | '/' | ' ')
                })
                && buf.chars().any(|x| x.is_ascii_alphabetic())
            {
                let token = buf.trim().to_string();
                if token.chars().count() >= 2 && !out.contains(&token) {
                    out.push(token);
                }
            }
            i = j;
        }
        i += 1;
    }
    out
}

/// 译文结构校验：占位符一致、列表/标题条数一致、受保护 token 不丢。
pub(crate) fn validate(source: &str, translated: &str) -> AppResult<()> {
    if translated.trim().is_empty() {
        return Err(AppError::msg("empty translation"));
    }
    if placeholders(source) != placeholders(translated) {
        return Err(AppError::msg(format!(
            "placeholders changed: {:?} -> {:?}",
            placeholders(source),
            placeholders(translated)
        )));
    }
    if bullet_count(source) != bullet_count(translated) {
        return Err(AppError::msg(format!(
            "bullet count changed: {} -> {}",
            bullet_count(source),
            bullet_count(translated)
        )));
    }
    if heading_count(source) != heading_count(translated) {
        return Err(AppError::msg("heading count changed"));
    }
    for token in protected_tokens(source) {
        if !translated.contains(&token) {
            return Err(AppError::msg(format!("missing token: {token}")));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str =
        "# 标题\n\n硬规则：\n- 只输出正文 {{target_chars}}\n- 遵守 `must_do` 与 \"hook_type\"\n";

    #[test]
    fn validate_accepts_structural_copy() {
        let translated =
            "# Title\n\nRules:\n- Output prose only {{target_chars}}\n- Follow `must_do` and \"hook_type\"\n";
        assert!(validate(SOURCE, translated).is_ok());
    }

    #[test]
    fn validate_rejects_lost_placeholder() {
        let translated =
            "# Title\n\nRules:\n- Output prose only\n- Follow `must_do` and \"hook_type\"\n";
        assert!(validate(SOURCE, translated).is_err());
    }

    #[test]
    fn validate_rejects_lost_bullet() {
        let translated = "# Title\n\nRules:\n- Output prose only {{target_chars}}\n";
        assert!(validate(SOURCE, translated).is_err());
    }

    #[test]
    fn validate_rejects_missing_protected_token() {
        let translated =
            "# Title\n\nRules:\n- Output prose only {{target_chars}}\n- Follow `must_do` and hook type\n";
        assert!(validate(SOURCE, translated).is_err());
    }

    #[test]
    fn strip_fence_removes_markdown_wrapper() {
        assert_eq!(strip_fence("```markdown\n# 标题\n```"), "# 标题");
        assert_eq!(strip_fence("```\n正文\n```"), "正文");
        assert_eq!(strip_fence("正文"), "正文");
    }

    #[test]
    fn hash_changes_with_source() {
        assert_ne!(fnv1a(b"a"), fnv1a(b"b"));
        assert_eq!(fnv1a(b"same"), fnv1a(b"same"));
    }

    #[test]
    fn cached_skips_chinese_and_translate_prompt() {
        assert!(cached("polish.md", "zh-CN").is_none());
        assert!(cached(TRANSLATE_PROMPT, "en").is_none());
    }

    #[test]
    fn failed_backoff_is_per_prompt_and_clears() {
        let key = "en/polish.md";
        assert!(!recently_failed(key));
        mark_failed(key);
        assert!(recently_failed(key));
        invalidate("polish.md");
        assert!(!recently_failed(key));
    }

    #[test]
    fn disk_cache_is_used_when_hash_matches() {
        // 用一个不存在的模板名，避免污染真实提示词缓存。
        let name = "zz_prompt_translate_test.md";
        let loc = "en";
        let hash = source_hash(name);
        let fake = "# Cached translation\n";
        write_disk(name, loc, hash, fake).expect("write cache");
        invalidate(name);
        assert_eq!(crate::prompt_i18n::prompt_in_locale(name, loc), fake);
        // 哈希不匹配时视为过期。
        write_disk(name, loc, hash.wrapping_add(1), fake).expect("write stale cache");
        invalidate(name);
        assert!(cached(name, loc).is_none());
        if let Ok((path, hash_path)) = cache_paths(name, loc) {
            let _ = std::fs::remove_file(path);
            let _ = std::fs::remove_file(hash_path);
        }
        invalidate(name);
    }

    #[tokio::test]
    async fn translation_round_trip_against_mock_server() {
        use std::io::{Read, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let addr = listener.local_addr().expect("mock addr");
        let source = "# 润色任务\n\n硬规则：\n- 只输出润色后的段落 {{target_chars}}\n- 保持文风\n";
        let translated =
            "# Polish task\n\nHard rules:\n- Output polished prose only {{target_chars}}\n- Keep the style\n";

        let payload = serde_json::json!({
            "choices": [{ "message": { "role": "assistant", "content": translated } }],
            "usage": { "prompt_tokens": 12, "completion_tokens": 12, "total_tokens": 24 }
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
                                    let lower = line.to_ascii_lowercase();
                                    lower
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
            api_key: "test-key".into(),
            model: "test-model".into(),
            analysis_model: "test-model".into(),
            ..Default::default()
        };
        let client = LmStudioClient::from_settings(&s);
        let out = translate_text(source, "en", &s, &client)
            .await
            .expect("translated text");
        assert!(out.contains("{{target_chars}}"), "{out}");
        assert!(out.contains("Polish"), "{out}");
        server.join().expect("mock server join");
    }
}
