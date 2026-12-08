//! TXT 导入与知识库蒸馏
//! 代码路径: kk_novel_ai/src-tauri/src/import/mod.rs

use crate::error::{AppError, AppResult};
use crate::genlog;
use crate::llm::{ChatMessage, ChatOptions, LmStudioClient, TokenUsage};
use crate::project::{self, LoreEntry, LoreLink};
use crate::settings::AppSettings;
use crate::writing::{self, WritingRequest};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::OnceLock;
use uuid::Uuid;

mod rebuild_structure;
mod title_translate;

pub use rebuild_structure::{rebuild_structure_from_prose, RebuildStructureReport};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedChapter {
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportReport {
    pub ok: bool,
    pub root: String,
    pub title: String,
    pub chapter_count: usize,
    pub titles_sample: Vec<String>,
    pub source: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub translate_attempted: bool,
    #[serde(default)]
    pub translate_ok: bool,
    #[serde(default)]
    pub translate_skipped: bool,
    #[serde(default)]
    pub translate_error: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyMode {
    None,
    Auto,
}

impl ApplyMode {
    pub fn parse(s: &str) -> AppResult<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "none" | "" => Ok(Self::None),
            "auto" => Ok(Self::Auto),
            other => Err(AppError::t_fmt(
                "errors.unknownApplyMode",
                &[("mode", other)],
            )),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistillReport {
    pub ok: bool,
    pub root: String,
    pub job_id: String,
    pub job_dir: String,
    pub from: usize,
    pub to: usize,
    pub processed: usize,
    pub skipped_resume: usize,
    pub failed: Vec<String>,
    pub entity_count: usize,
    pub fact_count: usize,
    pub edge_count: usize,
    pub event_count: usize,
    pub applied: bool,
}

/// 情节/喜好扫描结果（只写入全局仓，不改本章 trope_ids）
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TropesScanReport {
    pub ok: bool,
    pub root: String,
    pub from: usize,
    pub to: usize,
    pub scanned: usize,
    pub skipped: usize,
    pub added: Vec<String>,
    pub updated: Vec<String>,
    pub failed: Vec<String>,
    pub cancelled: bool,
    #[serde(default)]
    pub prompt_tokens: u32,
    #[serde(default)]
    pub completion_tokens: u32,
    #[serde(default)]
    pub total_tokens: u32,
    #[serde(default)]
    pub prompt_cache_hit_tokens: u32,
    #[serde(default)]
    pub prompt_cache_miss_tokens: u32,
    #[serde(default)]
    pub usage_source: String,
    #[serde(default)]
    pub calls: u64,
    #[serde(default)]
    pub cost_cny: f64,
    #[serde(default)]
    pub model_used: String,
}

#[derive(Debug, Clone)]
pub struct TropeDraft {
    pub kind: String,
    pub title: String,
    pub title_en: String,
    pub content: String,
    pub content_en: String,
    pub keywords: Vec<String>,
    pub evidence: String,
    pub tags: Vec<String>,
    pub styles: Vec<String>,
}

fn eq_heading() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^===\s*(.+?)\s*===$").expect("eq heading regex"))
}

fn cn_chapter_heading() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^第[0-9一二三四五六七八九十百千零〇两]+章\s*.*$").expect("cn chapter regex")
    })
}

fn match_heading(line: &str) -> Option<String> {
    let t = line.trim();
    if let Some(c) = eq_heading().captures(t) {
        let title = c
            .get(1)
            .map(|m| m.as_str().trim())
            .unwrap_or("")
            .to_string();
        if !title.is_empty() {
            return Some(title);
        }
    }
    None
}

fn match_fallback_heading(line: &str) -> Option<String> {
    let t = line.trim();
    if cn_chapter_heading().is_match(t) {
        return Some(t.to_string());
    }
    None
}

fn non_ws_chars(s: &str) -> usize {
    s.chars().filter(|c| !c.is_whitespace()).count()
}

fn split_plain_paragraphs(text: &str) -> Vec<String> {
    let t = text.trim_start_matches('\u{feff}').trim();
    if t.is_empty() {
        return vec![];
    }
    let by_blank: Vec<String> = t
        .split("\n\n")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if by_blank.len() >= 2 {
        return by_blank;
    }
    let by_line: Vec<String> = t
        .lines()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if by_line.len() >= 2 {
        return by_line;
    }
    vec![t.to_string()]
}

fn flush_range_buf(buf: &mut String, out: &mut Vec<ParsedChapter>, start: &mut usize) {
    let body = buf.trim().to_string();
    buf.clear();
    let n = non_ws_chars(&body);
    if n == 0 {
        return;
    }
    let from = *start;
    let to = from + n - 1;
    out.push(ParsedChapter {
        title: format!("第{}段（约{}–{}字）", out.len() + 1, from, to),
        body,
    });
    *start = to + 1;
}

/// 无标题标记时：按空行/换行段落攒成大致字数块，标题带约起止字数
fn chapters_from_paragraph_ranges(text: &str) -> Vec<ParsedChapter> {
    const SOFT: usize = 3500;
    const HARD: usize = 4500;
    let paras = split_plain_paragraphs(text);
    let mut out: Vec<ParsedChapter> = Vec::new();
    let mut buf = String::new();
    let mut start = 1usize;
    for p in paras {
        let extra = if buf.is_empty() { 0 } else { 2 };
        let next = buf.chars().count() + extra + p.chars().count();
        if !buf.is_empty() && next > HARD {
            flush_range_buf(&mut buf, &mut out, &mut start);
        }
        if !buf.is_empty() {
            buf.push_str("\n\n");
        }
        buf.push_str(&p);
        while buf.chars().count() > HARD {
            let take: String = buf.chars().take(HARD).collect();
            let rest: String = buf.chars().skip(HARD).collect();
            buf = take;
            flush_range_buf(&mut buf, &mut out, &mut start);
            buf = rest;
        }
        if buf.chars().count() >= SOFT {
            flush_range_buf(&mut buf, &mut out, &mut start);
        }
    }
    flush_range_buf(&mut buf, &mut out, &mut start);
    out
}

/// 流式按行切章：优先 `===标题===`；否则「第N章」；再否则按段落大致范围切
pub fn parse_txt_chapters(path: &Path) -> AppResult<Vec<ParsedChapter>> {
    let file = File::open(path)
        .map_err(|e| AppError::t_fmt("errors.openTxtFailed", &[("e", &e.to_string())]))?;
    let reader = BufReader::new(file);
    let mut chapters: Vec<ParsedChapter> = Vec::new();
    let mut cur_title: Option<String> = None;
    let mut cur_body = String::new();
    let mut saw_eq = false;
    let mut all_lines: Vec<String> = Vec::new();

    for line in reader.lines() {
        let line =
            line.map_err(|e| AppError::t_fmt("errors.readTxtFailed", &[("e", &e.to_string())]))?;
        // 剥 UTF-8 BOM / CR，避免首行 `\u{feff}第一章` 匹配失败导致丢章
        let line = line
            .trim_start_matches('\u{feff}')
            .trim_end_matches('\r')
            .to_string();
        all_lines.push(line.clone());
        if let Some(title) = match_heading(&line) {
            saw_eq = true;
            if let Some(prev) = cur_title.take() {
                chapters.push(ParsedChapter {
                    title: prev,
                    body: cur_body.trim().to_string(),
                });
                cur_body.clear();
            }
            cur_title = Some(title);
        } else if cur_title.is_some() {
            cur_body.push_str(&line);
            cur_body.push('\n');
        }
    }
    if let Some(prev) = cur_title.take() {
        chapters.push(ParsedChapter {
            title: prev,
            body: cur_body.trim().to_string(),
        });
    }

    if saw_eq && !chapters.is_empty() {
        return Ok(chapters);
    }

    // 回退：第N章
    chapters.clear();
    cur_title = None;
    cur_body.clear();
    for line in &all_lines {
        if let Some(title) = match_fallback_heading(line) {
            if let Some(prev) = cur_title.take() {
                chapters.push(ParsedChapter {
                    title: prev,
                    body: cur_body.trim().to_string(),
                });
                cur_body.clear();
            }
            cur_title = Some(title);
        } else if cur_title.is_some() {
            cur_body.push_str(line);
            cur_body.push('\n');
        }
    }
    if let Some(prev) = cur_title {
        chapters.push(ParsedChapter {
            title: prev,
            body: cur_body.trim().to_string(),
        });
    }

    if chapters.is_empty() {
        chapters = chapters_from_paragraph_ranges(&all_lines.join("\n"));
    }

    if chapters.is_empty() {
        return Err(AppError::t("errors.noChapterHeadings"));
    }
    Ok(chapters)
}

pub fn import_txt(root: &Path, source: &Path, title: &str) -> AppResult<ImportReport> {
    if !source.is_file() {
        return Err(AppError::t_fmt(
            "errors.sourceFileMissing",
            &[("path", &source.display().to_string())],
        ));
    }
    let parsed = parse_txt_chapters(source)?;
    let count = parsed.len();
    let sample: Vec<String> = parsed
        .iter()
        .take(5)
        .map(|c| c.title.clone())
        .chain(
            parsed
                .iter()
                .rev()
                .take(if count > 5 { 1 } else { 0 })
                .map(|c| c.title.clone()),
        )
        .collect();

    let source_s = source.to_string_lossy().to_string();
    let opened = project::create_knowledge_base(root, title, Some(&source_s))?;
    let pairs: Vec<(String, String)> = parsed.into_iter().map(|c| (c.title, c.body)).collect();
    project::replace_all_chapters(root, &pairs)?;

    let _ = crate::kb::register_knowledge_base(root, title, &opened.project.id);
    let mut s = crate::settings::load_settings().unwrap_or_default();
    s.touch_recent_knowledge_base(&root.to_string_lossy(), title);
    let _ = crate::settings::save_settings(&s);

    let _ = genlog::append_log(&genlog::make_entry(
        "kb_import_txt",
        &root.to_string_lossy(),
        "",
        &format!(
            "imported {count} chapters into knowledge_base from {}",
            source.display()
        ),
        "kb",
    ));

    Ok(ImportReport {
        ok: true,
        root: root.to_string_lossy().to_string(),
        title: title.to_string(),
        chapter_count: count,
        titles_sample: sample,
        source: source_s,
        kind: "knowledge_base".into(),
        translate_attempted: false,
        translate_ok: false,
        translate_skipped: false,
        translate_error: String::new(),
    })
}

fn title_from_source(source: &Path, title: &str) -> String {
    let t = title.trim();
    if !t.is_empty() {
        return t.to_string();
    }
    source
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "未命名小说".into())
}

fn write_imported_novel(
    root: &Path,
    source: &Path,
    display_title: &str,
    orig_title: &str,
    parsed: &[ParsedChapter],
    display_chapters: &[String],
) -> AppResult<ImportReport> {
    if parsed.is_empty() {
        return Err(AppError::t("errors.importChapterEmpty"));
    }
    fs::create_dir_all(root)?;
    let opened = project::create_project(root, display_title)?;
    let pairs: Vec<(String, String)> = parsed
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let t = display_chapters
                .get(i)
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or(c.title.as_str());
            (t.to_string(), c.body.clone())
        })
        .collect();
    project::replace_all_chapters(root, &pairs)?;

    let mut opened = project::open_project(root).unwrap_or(opened);
    opened.project.source_file = Some(source.to_string_lossy().into());
    if orig_title.trim() != display_title.trim() {
        opened.project.title_src = orig_title.trim().to_string();
    }
    for (i, meta) in opened.project.chapters.iter_mut().enumerate() {
        if let Some(src) = parsed.get(i) {
            if src.title.trim() != meta.title.trim() {
                meta.title_src = src.title.trim().to_string();
            }
        }
    }
    project::save_project_meta(root, &opened.project)?;

    let count = parsed.len();
    let sample: Vec<String> = opened
        .project
        .chapters
        .iter()
        .take(5)
        .map(|c| c.title.clone())
        .collect();
    Ok(ImportReport {
        ok: true,
        root: root.to_string_lossy().to_string(),
        title: display_title.to_string(),
        chapter_count: count,
        titles_sample: sample,
        source: source.to_string_lossy().into(),
        kind: "novel".into(),
        translate_attempted: false,
        translate_ok: false,
        translate_skipped: false,
        translate_error: String::new(),
    })
}

/// 作品库导入 TXT 为写作小说（kind=novel）。`translate_titles=false` 时不调用模型。
fn decode_html_entities(text: &str) -> String {
    let mut out = text
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&mdash;", "—")
        .replace("&hellip;", "…");
    static NUM: OnceLock<Regex> = OnceLock::new();
    static HEX: OnceLock<Regex> = OnceLock::new();
    let num = NUM.get_or_init(|| Regex::new(r"&#(\d+);").unwrap());
    let hex = HEX.get_or_init(|| Regex::new(r"&#[xX]([0-9a-fA-F]+);").unwrap());
    out = num
        .replace_all(&out, |caps: &regex::Captures| {
            caps[1]
                .parse::<u32>()
                .ok()
                .and_then(char::from_u32)
                .map(|c| c.to_string())
                .unwrap_or_default()
        })
        .to_string();
    out = hex
        .replace_all(&out, |caps: &regex::Captures| {
            u32::from_str_radix(&caps[1], 16)
                .ok()
                .and_then(char::from_u32)
                .map(|c| c.to_string())
                .unwrap_or_default()
        })
        .to_string();
    out
}

fn epub_html_to_chapter(html: &str, entry_name: &str) -> Option<(String, String)> {
    static SCRIPT: OnceLock<Regex> = OnceLock::new();
    static BODY: OnceLock<Regex> = OnceLock::new();
    static TITLE: OnceLock<Regex> = OnceLock::new();
    static TITLE_FALLBACK: OnceLock<Regex> = OnceLock::new();
    static BLOCK: OnceLock<Regex> = OnceLock::new();
    static TAGS: OnceLock<Regex> = OnceLock::new();

    let script = SCRIPT.get_or_init(|| {
        Regex::new(r"(?is)<script[^>]*>.*?</script>|<style[^>]*>.*?</style>").unwrap()
    });
    let body_re = BODY.get_or_init(|| Regex::new(r"(?is)<body[^>]*>(.*?)</body>").unwrap());
    let title_re = TITLE.get_or_init(|| Regex::new(r"(?is)<h[1-2][^>]*>(.*?)</h[1-2]>").unwrap());
    let title_fallback =
        TITLE_FALLBACK.get_or_init(|| Regex::new(r"(?is)<title[^>]*>(.*?)</title>").unwrap());
    let block = BLOCK.get_or_init(|| {
        Regex::new(r"(?i)<br\s*/?>|</(?:p|div|h[1-6]|li|tr|section|article|blockquote|td)>")
            .unwrap()
    });
    let tags = TAGS.get_or_init(|| Regex::new(r"(?s)<[^>]+>").unwrap());

    let cleaned = script.replace_all(html, " ");
    let body_html = body_re
        .captures(&cleaned)
        .map(|c| c[1].to_string())
        .unwrap_or_else(|| cleaned.to_string());
    let raw_title = title_re
        .captures(&body_html)
        .or_else(|| title_re.captures(&cleaned))
        .or_else(|| title_fallback.captures(&cleaned))
        .map(|c| c[1].to_string())
        .unwrap_or_default();
    let title = decode_html_entities(&tags.replace_all(&raw_title, ""))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let with_breaks = block.replace_all(&body_html, "\n");
    let no_tags = tags.replace_all(&with_breaks, "");
    let text = decode_html_entities(&no_tags)
        .replace('\r', "\n")
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    if text.chars().count() < 20 {
        return None;
    }
    let lower = title.to_lowercase();
    if lower.contains("目录") || lower.contains("contents") || lower.contains("toc") {
        return None;
    }
    let fallback = Path::new(entry_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("chapter")
        .replace('_', " ")
        .replace('-', " ");
    let title = if title.is_empty() { fallback } else { title };
    Some((title, text))
}

fn extract_epub_chapters(source: &Path) -> AppResult<Vec<(String, String)>> {
    let file = File::open(source)?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| AppError::msg(format!("打开 EPUB 失败: {e}")))?;
    let mut entries: Vec<(String, String, String)> = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| AppError::msg(format!("读取 EPUB 条目失败: {e}")))?;
        let name = entry.name().to_string();
        let lower = name.to_lowercase();
        if !(lower.ends_with(".xhtml") || lower.ends_with(".html") || lower.ends_with(".htm")) {
            continue;
        }
        if lower.contains("nav") || lower.contains("toc") {
            continue;
        }
        let mut html = String::new();
        entry
            .read_to_string(&mut html)
            .map_err(|e| AppError::msg(format!("读取 EPUB 正文失败: {e}")))?;
        if let Some((title, body)) = epub_html_to_chapter(&html, &name) {
            entries.push((name, title, body));
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(entries
        .into_iter()
        .map(|(_, title, body)| (title, body))
        .collect())
}

/// 导入 EPUB 为写作小说：按 OPF/HTML 文件顺序拆章，复用 TXT 导入的落盘与标题翻译。
pub async fn import_novel_epub(
    source: &Path,
    title: &str,
    translate_titles: bool,
    translate_locale: &str,
) -> AppResult<ImportReport> {
    if !source.is_file() {
        return Err(AppError::t_fmt(
            "errors.sourceFileMissing",
            &[("path", &source.display().to_string())],
        ));
    }
    let chapters = extract_epub_chapters(source)?;
    if chapters.is_empty() {
        return Err(AppError::msg("EPUB 中没有找到可导入的正文"));
    }
    let tmp = std::env::temp_dir().join(format!("kk_epub_import_{}.txt", Uuid::new_v4()));
    let mut txt = String::new();
    for (title, body) in &chapters {
        txt.push_str(&format!("=== {} ===\n\n{}\n\n", title, body));
    }
    fs::write(&tmp, txt)?;
    let result = import_novel_txt(&tmp, title, translate_titles, translate_locale).await;
    let _ = fs::remove_file(&tmp);
    result
}

pub async fn import_novel_txt(
    source: &Path,
    title: &str,
    translate_titles: bool,
    translate_locale: &str,
) -> AppResult<ImportReport> {
    if !source.is_file() {
        return Err(AppError::t_fmt(
            "errors.sourceFileMissing",
            &[("path", &source.display().to_string())],
        ));
    }
    let parsed = parse_txt_chapters(source)?;
    let orig_title = title_from_source(source, title);
    let orig_chapters: Vec<String> = parsed.iter().map(|c| c.title.clone()).collect();
    let mut display_title = orig_title.clone();
    let mut display_chapters = orig_chapters.clone();
    let mut translate_attempted = false;
    let mut translate_ok = false;
    let mut translate_skipped = false;
    let mut translate_error = String::new();

    if translate_titles {
        translate_attempted = true;
        match title_translate::maybe_translate_titles(
            &orig_title,
            &orig_chapters,
            translate_locale,
            "",
        )
        .await
        {
            Ok(None) => {
                translate_skipped = true;
                translate_ok = true;
            }
            Ok(Some(out)) => {
                display_title = out.book_title;
                display_chapters = out.chapters;
                translate_ok = true;
            }
            Err(e) => {
                translate_error = e.to_string();
            }
        }
    }

    let root = crate::paths::allocate_novel_folder(&display_title)?;
    let mut report = write_imported_novel(
        &root,
        source,
        &display_title,
        &orig_title,
        &parsed,
        &display_chapters,
    )?;
    let mut s = crate::settings::load_settings().unwrap_or_default();
    s.touch_recent_project(&root.to_string_lossy(), &display_title);
    let _ = crate::settings::save_settings(&s);
    report.translate_attempted = translate_attempted;
    report.translate_ok = translate_ok;
    report.translate_skipped = translate_skipped;
    report.translate_error = translate_error;
    Ok(report)
}

fn jobs_dir(root: &Path) -> PathBuf {
    root.join("import").join("jobs")
}

fn ensure_job_dir(root: &Path, job_id: &str) -> AppResult<PathBuf> {
    let dir = jobs_dir(root).join(job_id);
    fs::create_dir_all(dir.join("per_chapter"))?;
    Ok(dir)
}

fn normalize_name(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_lowercase()
}

fn take_tail(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return text.to_string();
    }
    chars[chars.len() - max_chars..].iter().collect()
}

pub(crate) fn strip_json_fence(raw: &str) -> String {
    let t = raw.trim();
    if let Some(rest) = t.strip_prefix("```json") {
        if let Some(end) = rest.rfind("```") {
            return rest[..end].trim().to_string();
        }
    }
    if let Some(rest) = t.strip_prefix("```") {
        if let Some(end) = rest.rfind("```") {
            return rest[..end].trim().to_string();
        }
    }
    // 尝试截取第一个 { 到最后一个 }
    if let (Some(s), Some(e)) = (t.find('{'), t.rfind('}')) {
        if e > s {
            return t[s..=e].to_string();
        }
    }
    t.to_string()
}

fn lore_catalog_text(entries: &[LoreEntry]) -> String {
    if entries.is_empty() {
        return "（无）".into();
    }
    entries
        .iter()
        .take(80)
        .map(|e| {
            let aliases: Vec<&str> = e
                .keywords
                .iter()
                .filter(|k| k.starts_with("alias:"))
                .map(|k| k.trim_start_matches("alias:"))
                .collect();
            if aliases.is_empty() {
                format!("- {} [{}] id={}", e.title, e.kind, e.id)
            } else {
                format!(
                    "- {} [{}] id={} aliases={}",
                    e.title,
                    e.kind,
                    e.id,
                    aliases.join("/")
                )
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

struct AliasIndex {
    map: HashMap<String, String>,
}

impl AliasIndex {
    fn from_lore(entries: &[LoreEntry]) -> Self {
        let mut map = HashMap::new();
        for e in entries {
            map.insert(normalize_name(&e.title), e.id.clone());
            for k in &e.keywords {
                if let Some(a) = k.strip_prefix("alias:") {
                    map.insert(normalize_name(a), e.id.clone());
                }
            }
        }
        Self { map }
    }

    fn resolve(&self, name: &str) -> Option<String> {
        let n = normalize_name(name);
        if n.is_empty() {
            return None;
        }
        self.map.get(&n).cloned()
    }

    fn register(&mut self, title: &str, id: &str, aliases: &[String]) {
        self.map.insert(normalize_name(title), id.to_string());
        for a in aliases {
            self.map.insert(normalize_name(a), id.to_string());
        }
    }
}

fn render_lore_extract(
    lore: &str,
    canon: &str,
    chapter_title: &str,
    recent: &str,
    instruction: &str,
    known_tropes: &str,
) -> String {
    let tpl = crate::prompt_i18n::prompt("lore_extract.md");
    tpl.replace("{{lore}}", lore)
        .replace("{{canon}}", canon)
        .replace("{{chapter_title}}", chapter_title)
        .replace("{{recent_text}}", recent)
        .replace("{{known_tropes}}", known_tropes)
        .replace(
            "{{instruction}}",
            if instruction.is_empty() {
                "（无额外指令）"
            } else {
                instruction
            },
        )
}

async fn call_lore_extract(
    client: &LmStudioClient,
    settings: &AppSettings,
    root: &Path,
    chapter_id: &str,
    chapter_title: &str,
    content: &str,
    instruction: &str,
) -> AppResult<Value> {
    // 非中文写作时先确保 lore_extract 模板已翻译。
    let prompt_locale = AppSettings::normalize_locale_code(&settings.writing_locale);
    crate::prompt_translate::ensure("lore_extract.md", &prompt_locale).await;
    let lore_entries = project::list_lore(root)?;
    let canon = crate::story::load_canon(root).unwrap_or_default();
    let entity_lore: Vec<LoreEntry> = lore_entries
        .iter()
        .filter(|e| e.kind != "trope" && e.kind != "kink")
        .cloned()
        .collect();
    let lore_text = lore_catalog_text(&entity_lore);
    let mut known_tropes: Vec<String> = lore_entries
        .iter()
        .filter(|e| e.kind == "trope" || e.kind == "kink")
        .map(|e| format!("- {} ({})", e.title, e.kind))
        .collect();
    for e in crate::kb::list_trope_library_entries() {
        let line = format!("- {} ({})", e.title, e.kind);
        if !known_tropes.iter().any(|x| x == &line) {
            known_tropes.push(line);
        }
    }
    let known_tropes_text = if known_tropes.is_empty() {
        "（无）".into()
    } else {
        known_tropes.join("\n")
    };
    let canon_text = crate::story::canon_for_prompt(&canon, false);
    let recent = take_tail(content, settings.recent_window_chars.max(4000));
    let user = render_lore_extract(
        &lore_text,
        &canon_text,
        chapter_title,
        &recent,
        instruction,
        &known_tropes_text,
    );
    let model = settings.resolve_analysis_model();
    if model.is_empty() {
        return Err(AppError::t("errors.needAnalysisModel"));
    }
    let messages = vec![
        ChatMessage {
            role: "system".into(),
            content: "你是本地小说知识库助手，严格只输出 JSON。".into(),
        },
        ChatMessage {
            role: "user".into(),
            content: user,
        },
    ];
    let options = ChatOptions {
        model: Some(model.to_string()),
        temperature: Some(settings.resolve_analysis_temperature()),
        max_tokens: Some(settings.max_tokens.max(8192)),
        frequency_penalty: Some(0.0),
        presence_penalty: Some(0.0),
        stream: false,
    };
    let raw = client.chat(settings, &messages, &options).await?;
    let model_used = options.model.clone().unwrap_or_else(|| model.to_string());
    let _ = genlog::record_llm_call(
        "lore_extract",
        &root.to_string_lossy(),
        chapter_id,
        &raw.text,
        &raw.text,
        "import",
        false,
        &model_used,
        instruction,
        &messages,
        Some(raw.usage.clone()),
        settings,
    );
    let cleaned = strip_json_fence(&raw.text);
    serde_json::from_str(&cleaned).map_err(|e| {
        AppError::t_fmt(
            "errors.loreExtractJsonFailed",
            &[
                ("e", &e.to_string()),
                ("preview", &raw.text.chars().take(200).collect::<String>()),
            ],
        )
    })
}

fn merge_entity_into_lore(
    existing: Option<LoreEntry>,
    kind: &str,
    title: &str,
    aliases: &[String],
    content: &str,
    keywords: &[String],
    attrs: &BTreeMap<String, String>,
    links: &[Value],
    index: &AliasIndex,
) -> LoreEntry {
    let mut entry = existing.unwrap_or_else(|| LoreEntry {
        id: Uuid::new_v4().to_string(),
        kind: if kind == "character" {
            "character".into()
        } else {
            "world".into()
        },
        title: title.to_string(),
        content: String::new(),
        keywords: vec![],
        links: vec![],
        attrs: BTreeMap::new(),
        sources: vec![],
        unique: false,
        updated_at: String::new(),
    });
    if entry.kind.is_empty() {
        entry.kind = if kind == "character" {
            "character".into()
        } else {
            "world".into()
        };
    }
    if !content.is_empty() {
        if entry.content.is_empty() {
            entry.content = content.to_string();
        } else if !entry.content.contains(content) {
            entry.content = format!("{}\n{}", entry.content, content);
        }
    }
    for (k, v) in attrs {
        entry.attrs.insert(k.clone(), v.clone());
    }
    for k in keywords {
        if !entry.keywords.iter().any(|x| x == k) {
            entry.keywords.push(k.clone());
        }
    }
    for a in aliases {
        let key = format!("alias:{a}");
        if !entry.keywords.iter().any(|x| x == &key) {
            entry.keywords.push(key);
        }
    }
    for link in links {
        let target_name = link
            .get("target")
            .or_else(|| link.get("target_id"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let relation = link
            .get("relation")
            .and_then(|v| v.as_str())
            .unwrap_or("related");
        let target_id = index
            .resolve(target_name)
            .unwrap_or_else(|| target_name.to_string());
        if target_id.is_empty() {
            continue;
        }
        if !entry
            .links
            .iter()
            .any(|l| l.target_id == target_id && l.relation == relation)
        {
            entry.links.push(LoreLink {
                target_id,
                relation: relation.to_string(),
            });
        }
    }
    entry
}

fn extract_to_story_patch(extracted: &Value, chapter_id: &str, index: &AliasIndex) -> Value {
    let mut facts = Vec::new();
    if let Some(arr) = extracted.get("facts").and_then(|v| v.as_array()) {
        for f in arr {
            let text = f
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if text.is_empty() {
                continue;
            }
            let evidence = f.get("evidence").and_then(|v| v.as_str()).unwrap_or("");
            let full_text = if evidence.is_empty() {
                text
            } else {
                format!("{text}（证据：{evidence}）")
            };
            let mut related = Vec::new();
            if let Some(titles) = f.get("related_titles").and_then(|v| v.as_array()) {
                for t in titles {
                    if let Some(name) = t.as_str() {
                        if let Some(id) = index.resolve(name) {
                            related.push(id);
                        }
                    }
                }
            }
            facts.push(json!({
                "id": f.get("id").and_then(|v| v.as_str()).unwrap_or(""),
                "text": full_text,
                "locked": f.get("locked").and_then(|v| v.as_bool()).unwrap_or(false),
                "evidence_chapter_ids": [chapter_id],
                "related_lore_ids": related,
                "tags": f.get("tags").cloned().unwrap_or(json!([]))
            }));
        }
    }

    let mut events = Vec::new();
    if let Some(arr) = extracted.get("events").and_then(|v| v.as_array()) {
        for e in arr {
            let title = e
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if title.is_empty() {
                continue;
            }
            let mut participants = Vec::new();
            if let Some(titles) = e.get("participant_titles").and_then(|v| v.as_array()) {
                for t in titles {
                    if let Some(name) = t.as_str() {
                        if let Some(id) = index.resolve(name) {
                            participants.push(id);
                        }
                    }
                }
            }
            events.push(json!({
                "id": e.get("id").and_then(|v| v.as_str()).unwrap_or(""),
                "story_time": e.get("story_time").and_then(|v| v.as_str()).unwrap_or(""),
                "title": title,
                "summary": e.get("summary").and_then(|v| v.as_str()).unwrap_or(""),
                "location": e.get("location").and_then(|v| v.as_str()).unwrap_or(""),
                "chapter_ids": [chapter_id],
                "participant_lore_ids": participants
            }));
        }
    }

    let mut edges = Vec::new();
    if let Some(arr) = extracted.get("edges").and_then(|v| v.as_array()) {
        for e in arr {
            let from_n = e
                .get("from")
                .or_else(|| e.get("from_id"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let to_n = e
                .get("to")
                .or_else(|| e.get("to_id"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let from_id = index.resolve(from_n).unwrap_or_else(|| from_n.to_string());
            let to_id = index.resolve(to_n).unwrap_or_else(|| to_n.to_string());
            if from_id.is_empty() || to_id.is_empty() {
                continue;
            }
            edges.push(json!({
                "id": e.get("id").and_then(|v| v.as_str()).unwrap_or(""),
                "from_id": from_id,
                "to_id": to_id,
                "kind": e.get("kind").and_then(|v| v.as_str()).unwrap_or("related"),
                "label": e.get("label").and_then(|v| v.as_str()).unwrap_or(""),
                "strength": e.get("strength").and_then(|v| v.as_u64()).unwrap_or(3),
                "public": e.get("public").and_then(|v| v.as_bool()).unwrap_or(true),
                "note": e.get("note").cloned().unwrap_or(Value::Null)
            }));
        }
    }

    let mut arcs = Vec::new();
    if let Some(arr) = extracted.get("arcs").and_then(|v| v.as_array()) {
        for a in arr {
            let title = a
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if title.is_empty() {
                continue;
            }
            let mut related = Vec::new();
            if let Some(titles) = a.get("related_titles").and_then(|v| v.as_array()) {
                for t in titles {
                    if let Some(name) = t.as_str() {
                        if let Some(id) = index.resolve(name) {
                            related.push(id);
                        }
                    }
                }
            }
            arcs.push(json!({
                "id": a.get("id").and_then(|v| v.as_str()).unwrap_or(""),
                "kind": a.get("kind").and_then(|v| v.as_str()).unwrap_or("sub"),
                "title": title,
                "goal": a.get("goal").and_then(|v| v.as_str()).unwrap_or(""),
                "status": a.get("status").and_then(|v| v.as_str()).unwrap_or("planted"),
                "progress_note": a.get("progress_note").and_then(|v| v.as_str()).unwrap_or(""),
                "related_lore_ids": related
            }));
        }
    }

    let mut promises = Vec::new();
    if let Some(arr) = extracted.get("promises").and_then(|v| v.as_array()) {
        for p in arr {
            let text = p
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if text.is_empty() {
                continue;
            }
            promises.push(json!({
                "id": p.get("id").and_then(|v| v.as_str()).unwrap_or(""),
                "text": text,
                "status": p.get("status").and_then(|v| v.as_str()).unwrap_or("open"),
                "planted_chapter_id": chapter_id,
                "arc_id": ""
            }));
        }
    }

    json!({
        "facts": facts,
        "events": events,
        "edges": edges,
        "arcs": arcs,
        "promises": promises
    })
}

fn apply_chapter_extract(
    root: &Path,
    chapter_id: &str,
    extracted: &Value,
    index: &mut AliasIndex,
) -> AppResult<(usize, usize, usize, usize)> {
    let mut entity_n = 0usize;
    // First pass: register / upsert entities so edges can resolve
    if let Some(entities) = extracted.get("entities").and_then(|v| v.as_array()) {
        for ent in entities {
            let title = ent
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if title.is_empty() {
                continue;
            }
            let kind = ent.get("kind").and_then(|v| v.as_str()).unwrap_or("world");
            let aliases: Vec<String> = ent
                .get("aliases")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            let content = ent.get("content").and_then(|v| v.as_str()).unwrap_or("");
            let keywords: Vec<String> = ent
                .get("keywords")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            let attrs: BTreeMap<String, String> = ent
                .get("attrs")
                .and_then(|v| v.as_object())
                .map(|o| {
                    o.iter()
                        .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                        .collect()
                })
                .unwrap_or_default();
            let links = ent
                .get("links")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();

            let existing_id = index
                .resolve(title)
                .or_else(|| aliases.iter().find_map(|a| index.resolve(a)));
            let existing = if let Some(id) = &existing_id {
                project::list_lore(root)?.into_iter().find(|e| &e.id == id)
            } else {
                None
            };
            let entry = merge_entity_into_lore(
                existing, kind, title, &aliases, content, &keywords, &attrs, &links, index,
            );
            let saved = project::upsert_lore(root, entry)?;
            index.register(&saved.title, &saved.id, &aliases);
            entity_n += 1;
        }
    }

    if let Some(tropes) = extracted.get("tropes").and_then(|v| v.as_array()) {
        for row in tropes {
            let title = row
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if title.is_empty() {
                continue;
            }
            let kind_raw = row
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("trope")
                .trim();
            let kind = if kind_raw == "kink" { "kink" } else { "trope" };
            let content = row.get("content").and_then(|v| v.as_str()).unwrap_or("");
            let evidence = row.get("evidence").and_then(|v| v.as_str()).unwrap_or("");
            let keywords: Vec<String> = row
                .get("keywords")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            let tags: Vec<String> = row
                .get("tags")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let styles: Vec<String> = row
                .get("styles")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let existing_id = index.resolve(title);
            let existing = if let Some(id) = &existing_id {
                project::list_lore(root)?
                    .into_iter()
                    .find(|e| &e.id == id && (e.kind == "trope" || e.kind == "kink"))
            } else {
                None
            };
            let draft = TropeDraft {
                kind: kind.into(),
                title: title.to_string(),
                title_en: String::new(),
                content: content.to_string(),
                content_en: String::new(),
                keywords,
                evidence: evidence.to_string(),
                tags: project::trope_tags::parse_tag_values(&tags),
                styles: project::trope_styles::parse_style_values(&styles),
            };
            let (saved, _) = upsert_trope_entry(root, &draft, existing)?;
            index.register(&saved.title, &saved.id, &[]);
            entity_n += 1;
            let _ = upsert_trope_to_roster(&draft);
        }
    }

    // Refresh index from disk for link resolution
    let lore_now = project::list_lore(root)?;
    *index = AliasIndex::from_lore(&lore_now);

    let patch = extract_to_story_patch(extracted, chapter_id, index);
    let mut fact_n = 0usize;
    let mut edge_n = 0usize;
    let mut event_n = 0usize;
    if let Some(a) = patch.get("facts").and_then(|v| v.as_array()) {
        fact_n = a.len();
    }
    if let Some(a) = patch.get("edges").and_then(|v| v.as_array()) {
        edge_n = a.len();
    }
    if let Some(a) = patch.get("events").and_then(|v| v.as_array()) {
        event_n = a.len();
    }

    let has_any = ["facts", "events", "edges", "arcs", "promises"]
        .iter()
        .any(|k| {
            patch
                .get(*k)
                .and_then(|v| v.as_array())
                .map(|a| !a.is_empty())
                .unwrap_or(false)
        });
    if has_any {
        let _ = crate::story::apply_story_patch(root, &patch)?;
    }

    if let Some(summary) = extracted.get("summary").and_then(|v| v.as_str()) {
        if !summary.is_empty() {
            let _ = project::update_chapter_meta(
                root,
                chapter_id,
                project::ChapterMetaPatch {
                    summary: Some(summary.to_string()),
                    ..Default::default()
                },
            );
            let _ = project::upsert_chapter_snapshot(root, chapter_id, summary);
        }
    }

    Ok((entity_n, fact_n, edge_n, event_n))
}

fn merge_pending_json(path: &Path, key: &str, items: &[Value]) -> AppResult<()> {
    let mut root: Value = if path.exists() {
        serde_json::from_str(&fs::read_to_string(path)?)?
    } else {
        json!({})
    };
    let arr = root
        .as_object_mut()
        .ok_or_else(|| AppError::t("errors.pendingJsonRootMustBeObject"))?
        .entry(key.to_string())
        .or_insert_with(|| json!([]));
    if let Some(a) = arr.as_array_mut() {
        a.extend(items.iter().cloned());
    }
    fs::write(path, serde_json::to_string_pretty(&root)?)?;
    Ok(())
}

/// 按章蒸馏知识库。`from`/`to` 为 1-based 章序（含端点）。
pub async fn distill_range(
    root: &Path,
    from: usize,
    to: usize,
    apply: ApplyMode,
    resume: bool,
    job_id: Option<&str>,
    instruction: &str,
) -> AppResult<DistillReport> {
    if from == 0 || to == 0 || to < from {
        return Err(AppError::t("errors.fromToMustBeChapterIndex"));
    }
    let opened = project::open_project(root)?;
    let total_chapters = opened.project.chapters.len();
    if from > total_chapters {
        return Err(AppError::t_fmt(
            "errors.fromExceedsChapters",
            &[
                ("from", &from.to_string()),
                ("total", &total_chapters.to_string()),
            ],
        ));
    }
    let to = to.min(total_chapters);
    let job_id = job_id
        .map(|s| s.to_string())
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let job_dir = ensure_job_dir(root, &job_id)?;
    let pending_lore = job_dir.join("pending_lore.json");
    let pending_story = job_dir.join("pending_story.json");

    let settings = crate::settings::load_settings()?;
    let client = LmStudioClient::new();
    let mut index = AliasIndex::from_lore(&project::list_lore(root)?);

    let mut processed = 0usize;
    let mut skipped = 0usize;
    let mut failed: Vec<String> = Vec::new();
    let mut entity_count = 0usize;
    let mut fact_count = 0usize;
    let mut edge_count = 0usize;
    let mut event_count = 0usize;

    let slice: Vec<_> = opened.project.chapters[(from - 1)..to].to_vec();
    let n = slice.len();

    for (i, ch) in slice.iter().enumerate() {
        let chap_no = from + i;
        let per_path = job_dir.join("per_chapter").join(format!("{chap_no}.json"));
        let _ = writeln!(
            std::io::stderr(),
            "[import distill] {}/{} chapter {chap_no}/{} {}",
            i + 1,
            n,
            to,
            ch.title
        );

        if resume && per_path.exists() {
            if let Ok(prev) = serde_json::from_str::<Value>(&fs::read_to_string(&per_path)?) {
                if prev.get("ok").and_then(|v| v.as_bool()) == Some(true) {
                    skipped += 1;
                    if apply == ApplyMode::Auto {
                        if let Some(extracted) = prev.get("extract") {
                            match apply_chapter_extract(root, &ch.id, extracted, &mut index) {
                                Ok((e, f, ed, ev)) => {
                                    entity_count += e;
                                    fact_count += f;
                                    edge_count += ed;
                                    event_count += ev;
                                }
                                Err(err) => failed.push(format!("{chap_no}: resume-apply {err}")),
                            }
                        }
                    }
                    continue;
                }
            }
        }

        let (_, content) = match project::read_chapter(root, &ch.id) {
            Ok(v) => v,
            Err(e) => {
                failed.push(format!("{chap_no}: read {e}"));
                continue;
            }
        };

        // 1) lore extract（含 summary；不再单独跑 chapter_summary，省一次 LLM）
        let extracted = match call_lore_extract(
            &client,
            &settings,
            root,
            &ch.id,
            &ch.title,
            &content,
            instruction,
        )
        .await
        {
            Ok(v) => v,
            Err(e) => {
                failed.push(format!("{chap_no}: lore_extract {e}"));
                let err_doc = json!({
                    "ok": false,
                    "chapter_id": ch.id,
                    "title": ch.title,
                    "error": e.to_string()
                });
                let _ = fs::write(&per_path, serde_json::to_string_pretty(&err_doc)?);
                continue;
            }
        };
        let summary_text = extracted
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        // 2) story_sync 增量（失败不阻断）
        let sync_req = WritingRequest {
            project_root: root.to_string_lossy().to_string(),
            chapter_id: ch.id.clone(),
            task: "story_sync".into(),
            instruction: instruction.to_string(),
            selection: String::new(),
            block_key: String::new(),
            model: None,
            temperature: None,
            max_tokens: None,
            frequency_penalty: None,
            presence_penalty: None,
            fallback_model: None,
            retry_on_loop: Some(false),
            branch_context_text: None,
            active_beat_id: None,
            outline_run: None,
            split_mode: None,
            selected_trope_ids: None,
            known_tropes_snapshot: None,
            volume_index: None,
            target_chapters: None,
            chapter_start: None,
            batch_chapters: None,
            existing_chapter_titles: None,
            plan_json: None,
        };
        let sync_patch =
            match writing::run_writing(&client, &settings, &sync_req, None, |_| {}).await {
                Ok(out) => {
                    let mut entry = genlog::make_entry_full(
                        &sync_req.task,
                        &sync_req.project_root,
                        &sync_req.chapter_id,
                        &out.raw_text,
                        &out.text,
                        "import",
                        out.truncated,
                        &out.model_used,
                        &sync_req.instruction,
                        &out.prompt_messages,
                        Some(out.usage.clone()),
                        &settings,
                    );
                    entry.context_sources = serde_json::to_value(&out.context_sources).ok();
                    let _ = genlog::append_log(&entry);
                    let cleaned = strip_json_fence(&out.text);
                    serde_json::from_str::<Value>(&cleaned).ok()
                }
                Err(e) => {
                    eprintln!("[import distill] story_sync failed {chap_no}: {e}");
                    None
                }
            };

        let doc = json!({
            "ok": true,
            "chapter_id": ch.id,
            "chapter_index": chap_no,
            "title": ch.title,
            "summary": summary_text,
            "extract": extracted,
            "story_sync": sync_patch
        });
        fs::write(&per_path, serde_json::to_string_pretty(&doc)?)?;

        // accumulate pending
        if let Some(ents) = extracted.get("entities").and_then(|v| v.as_array()) {
            let _ = merge_pending_json(&pending_lore, "entities", ents);
        }
        if let Some(tropes) = extracted.get("tropes").and_then(|v| v.as_array()) {
            let _ = merge_pending_json(&pending_lore, "tropes", tropes);
        }
        let story_bits = extract_to_story_patch(&extracted, &ch.id, &index);
        for key in ["facts", "events", "edges", "arcs", "promises"] {
            if let Some(arr) = story_bits.get(key).and_then(|v| v.as_array()) {
                let _ = merge_pending_json(&pending_story, key, arr);
            }
        }
        if let Some(sp) = &sync_patch {
            for key in ["facts", "events", "edges", "arcs", "promises"] {
                if let Some(arr) = sp.get(key).and_then(|v| v.as_array()) {
                    let _ = merge_pending_json(&pending_story, key, arr);
                }
            }
        }

        if apply == ApplyMode::Auto {
            match apply_chapter_extract(root, &ch.id, &extracted, &mut index) {
                Ok((e, f, ed, ev)) => {
                    entity_count += e;
                    fact_count += f;
                    edge_count += ed;
                    event_count += ev;
                }
                Err(err) => failed.push(format!("{chap_no}: apply {err}")),
            }
            if let Some(sp) = &sync_patch {
                let has_any = ["facts", "events", "edges", "arcs", "promises"]
                    .iter()
                    .any(|k| {
                        sp.get(*k)
                            .and_then(|v| v.as_array())
                            .map(|a| !a.is_empty())
                            .unwrap_or(false)
                    });
                if has_any {
                    if let Err(err) = crate::story::apply_story_patch(root, sp) {
                        failed.push(format!("{chap_no}: story_sync apply {err}"));
                    }
                }
            }
        } else if let Some(ents) = extracted.get("entities").and_then(|v| v.as_array()) {
            entity_count += ents.len();
            if let Some(a) = extracted.get("facts").and_then(|v| v.as_array()) {
                fact_count += a.len();
            }
            if let Some(a) = extracted.get("edges").and_then(|v| v.as_array()) {
                edge_count += a.len();
            }
            if let Some(a) = extracted.get("events").and_then(|v| v.as_array()) {
                event_count += a.len();
            }
        }

        let _ = genlog::append_log(&genlog::make_entry(
            "import_distill",
            &root.to_string_lossy(),
            &ch.id,
            &format!("distilled chapter {chap_no} {}", ch.title),
            "import",
        ));
        // note: lore_extract / story_sync already recorded with usage above; this marks chapter done
        processed += 1;

        // flush progress hint
        let _ = writeln!(
            std::io::stderr(),
            "[import distill] {chap_no}/{to} {} ok",
            ch.title
        );
    }

    let applied = apply == ApplyMode::Auto;
    if applied && failed.is_empty() {
        if let Err(e) = crate::kb::sync_to_universal(root) {
            eprintln!("[import distill] sync_to_universal failed: {e}");
        }
    }
    let report = DistillReport {
        ok: failed.is_empty(),
        root: root.to_string_lossy().to_string(),
        job_id: job_id.clone(),
        job_dir: job_dir.to_string_lossy().to_string(),
        from,
        to,
        processed,
        skipped_resume: skipped,
        failed: failed.clone(),
        entity_count,
        fact_count,
        edge_count,
        event_count,
        applied,
    };
    fs::write(
        job_dir.join("report.json"),
        serde_json::to_string_pretty(&report)?,
    )?;
    Ok(report)
}

/// 将某次 job 的 pending 应用到作品（apply none 之后的确认步骤）
pub fn apply_pending_job(root: &Path, job_id: &str) -> AppResult<Value> {
    let job_dir = jobs_dir(root).join(job_id);
    if !job_dir.is_dir() {
        return Err(AppError::t_fmt(
            "errors.jobMissing",
            &[("path", &job_dir.display().to_string())],
        ));
    }
    let mut index = AliasIndex::from_lore(&project::list_lore(root)?);
    let mut entity_count = 0usize;
    let mut fact_count = 0usize;
    let mut edge_count = 0usize;
    let mut event_count = 0usize;

    let per_dir = job_dir.join("per_chapter");
    if per_dir.is_dir() {
        let mut files: Vec<_> = fs::read_dir(&per_dir)?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
            .collect();
        files.sort();
        for path in files {
            let doc: Value = serde_json::from_str(&fs::read_to_string(&path)?)?;
            if doc.get("ok").and_then(|v| v.as_bool()) != Some(true) {
                continue;
            }
            let chapter_id = doc.get("chapter_id").and_then(|v| v.as_str()).unwrap_or("");
            if chapter_id.is_empty() {
                continue;
            }
            if let Some(extracted) = doc.get("extract") {
                let (e, f, ed, ev) =
                    apply_chapter_extract(root, chapter_id, extracted, &mut index)?;
                entity_count += e;
                fact_count += f;
                edge_count += ed;
                event_count += ev;
            }
            if let Some(sp) = doc.get("story_sync") {
                let has_any = ["facts", "events", "edges", "arcs", "promises"]
                    .iter()
                    .any(|k| {
                        sp.get(*k)
                            .and_then(|v| v.as_array())
                            .map(|a| !a.is_empty())
                            .unwrap_or(false)
                    });
                if has_any {
                    let _ = crate::story::apply_story_patch(root, sp);
                }
            }
        }
    }

    Ok(json!({
        "ok": true,
        "job_id": job_id,
        "entity_count": entity_count,
        "fact_count": fact_count,
        "edge_count": edge_count,
        "event_count": event_count
    }))
}

fn trope_key(title: &str) -> String {
    project::normalize_lore_title(title)
}

fn find_existing_trope(
    root: &Path,
    title: &str,
    keywords: &[String],
    kind: &str,
) -> AppResult<Option<LoreEntry>> {
    let list = project::list_lore(root)?;
    Ok(project::find_similar_trope(&list, title, keywords, kind).cloned())
}

/// 按标题去重写入指定仓（情节/喜好）。返回 (条目, 是否新建)
pub fn upsert_trope_entry(
    root: &Path,
    draft: &TropeDraft,
    existing: Option<LoreEntry>,
) -> AppResult<(LoreEntry, bool)> {
    let title = draft.title.trim();
    if title.is_empty() {
        return Err(AppError::t("errors.tropeNeedTitle"));
    }
    let kind = if draft.kind.trim() == "kink" {
        "kink"
    } else {
        "trope"
    };
    let found = match existing {
        Some(e) => Some(e),
        None => {
            let mut kws = draft.keywords.clone();
            if !draft.title_en.trim().is_empty() {
                kws.push(draft.title_en.trim().to_string());
            }
            find_existing_trope(root, title, &kws, kind)?
        }
    };
    let created = found.is_none();
    let mut incoming = LoreEntry {
        id: String::new(),
        kind: kind.into(),
        title: title.to_string(),
        content: draft.content.trim().to_string(),
        keywords: draft.keywords.clone(),
        links: vec![],
        attrs: BTreeMap::new(),
        sources: vec![],
        unique: true,
        updated_at: String::new(),
    };
    let evidence = draft.evidence.trim();
    if !evidence.is_empty() {
        incoming
            .attrs
            .insert("evidence".into(), evidence.to_string());
    }
    let title_en = draft.title_en.trim();
    if !title_en.is_empty() {
        incoming
            .attrs
            .insert("title_en".into(), title_en.to_string());
        if !incoming
            .keywords
            .iter()
            .any(|x| trope_key(x) == trope_key(title_en))
        {
            incoming.keywords.push(title_en.to_string());
        }
    }
    let content_en = draft.content_en.trim();
    if !content_en.is_empty() {
        incoming
            .attrs
            .insert("content_en".into(), content_en.to_string());
    }
    let tags = project::trope_tags::parse_tag_values(&draft.tags);
    if !tags.is_empty() {
        incoming
            .attrs
            .insert("tags".into(), project::trope_tags::format_tag_list(&tags));
    }
    let styles = project::trope_styles::parse_style_values(&draft.styles);
    if !styles.is_empty() {
        incoming.attrs.insert(
            "styles".into(),
            project::trope_styles::format_style_list(&styles),
        );
    }
    let entry = if let Some(keep) = found {
        project::merge_trope_lore(&keep, &incoming)
    } else {
        incoming.id = Uuid::new_v4().to_string();
        if !incoming
            .keywords
            .iter()
            .any(|x| trope_key(x) == trope_key(title))
        {
            incoming.keywords.push(title.to_string());
        }
        incoming
    };
    let saved = project::upsert_lore(root, entry)?;
    Ok((saved, created))
}

/// 写入全局情节库（`novels/_library`），不改本章 trope_ids
pub fn upsert_trope_to_roster(draft: &TropeDraft) -> AppResult<(LoreEntry, bool)> {
    let root = crate::kb::ensure_trope_library()?;
    upsert_trope_entry(&root, draft, None)
}

fn chunk_prose(text: &str) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return vec![];
    }
    const SOFT: usize = 7000;
    const HARD: usize = 8000;
    if trimmed.chars().count() <= SOFT {
        return vec![trimmed.to_string()];
    }
    let paras: Vec<&str> = trimmed.split("\n\n").collect();
    let mut chunks: Vec<String> = Vec::new();
    let mut buf = String::new();
    let flush = |buf: &mut String, chunks: &mut Vec<String>| {
        let t = buf.trim();
        if !t.is_empty() {
            chunks.push(t.to_string());
        }
        buf.clear();
    };
    for p in paras {
        let extra = if buf.is_empty() { 0 } else { 2 };
        let next = buf.chars().count() + extra + p.chars().count();
        if !buf.is_empty() && next > HARD {
            flush(&mut buf, &mut chunks);
        }
        if !buf.is_empty() {
            buf.push_str("\n\n");
        }
        buf.push_str(p);
        while buf.chars().count() > HARD {
            let take: String = buf.chars().take(HARD).collect();
            chunks.push(take);
            buf = buf.chars().skip(HARD).collect();
        }
    }
    flush(&mut buf, &mut chunks);
    chunks
}

fn split_compact_title(raw: &str) -> (String, String) {
    let raw = raw.trim();
    if let Some((zh, en)) = raw.split_once('|') {
        let zh = zh.trim().to_string();
        let en = en.trim().to_string();
        if !zh.is_empty() {
            return (zh, en);
        }
    }
    (raw.to_string(), String::new())
}

fn json_trimmed(row: &Value, key: &str) -> String {
    row.get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn parse_trope_drafts(raw: &str) -> Vec<TropeDraft> {
    let cleaned = strip_json_fence(raw);
    if cleaned.is_empty() {
        return vec![];
    }
    let obj: Value = match serde_json::from_str(&cleaned) {
        Ok(v) => v,
        Err(_) => return vec![],
    };
    let list = if let Some(arr) = obj.get("tropes").and_then(|v| v.as_array()) {
        arr.clone()
    } else if let Some(arr) = obj.as_array() {
        arr.clone()
    } else {
        return vec![];
    };
    let mut out = Vec::new();
    for row in list {
        let matched = json_trimmed(&row, "matched_title");
        let raw_title = if !matched.is_empty() {
            matched
        } else {
            json_trimmed(&row, "title")
        };
        let (title, compact_en) = split_compact_title(&raw_title);
        if title.is_empty() || title.chars().count() > 24 {
            continue;
        }
        let kind_raw = json_trimmed(&row, "kind");
        let kind = if kind_raw == "kink" { "kink" } else { "trope" };
        let keywords: Vec<String> = row
            .get("keywords")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let tags: Vec<String> = row
            .get("tags")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let styles: Vec<String> = row
            .get("styles")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let mut title_en = json_trimmed(&row, "title_en");
        if title_en.is_empty() {
            title_en = compact_en;
        }
        out.push(TropeDraft {
            kind: kind.into(),
            title,
            title_en,
            content: json_trimmed(&row, "content"),
            content_en: json_trimmed(&row, "content_en"),
            keywords,
            evidence: json_trimmed(&row, "evidence"),
            tags: crate::project::trope_tags::parse_tag_values(&tags),
            styles: crate::project::trope_styles::parse_style_values(&styles),
        });
    }
    out
}

fn push_unique_name(list: &mut Vec<String>, name: &str) {
    let n = name.trim();
    if n.is_empty() {
        return;
    }
    if !list.iter().any(|x| trope_key(x) == trope_key(n)) {
        list.push(n.to_string());
    }
}

struct PreparedScanChapter {
    chap_no: usize,
    title: String,
    id: String,
    chunks: Vec<String>,
    read_err: Option<String>,
}

fn tropes_scan_pct(step: usize, steps: usize, current: usize, total: usize) -> u32 {
    let raw = if steps > 0 {
        (step as f64 / steps as f64) * 100.0
    } else if total > 0 {
        (current as f64 / total as f64) * 100.0
    } else {
        0.0
    };
    raw.clamp(0.0, 100.0).round() as u32
}

#[allow(clippy::too_many_arguments)]
fn tropes_scan_progress_json(
    current: usize,
    total: usize,
    title: &str,
    added: usize,
    updated: usize,
    skipped: usize,
    chunk: usize,
    chunks: usize,
    step: usize,
    steps: usize,
    usage: &TokenUsage,
    calls: u64,
    cost_cny: f64,
    model_used: &str,
) -> Value {
    json!({
        "phase": "tropes",
        "current": current,
        "total": total,
        "title": title,
        "added": added,
        "updated": updated,
        "skipped": skipped,
        "chunk": chunk,
        "chunks": chunks,
        "step": step,
        "steps": steps,
        "pct": tropes_scan_pct(step, steps, current, total),
        "tokens": usage.total_tokens,
        "prompt_tokens": usage.prompt_tokens,
        "completion_tokens": usage.completion_tokens,
        "cache_hit": usage.prompt_cache_hit_tokens,
        "cache_miss": usage.prompt_cache_miss_tokens,
        "usage_source": usage.source,
        "calls": calls,
        "cost_cny": cost_cny,
        "model_used": model_used,
    })
}

fn apply_usage_to_scan_report(
    report: &mut TropesScanReport,
    usage: &TokenUsage,
    calls: u64,
    cost_cny: f64,
    model_used: &str,
) {
    report.prompt_tokens = usage.prompt_tokens;
    report.completion_tokens = usage.completion_tokens;
    report.total_tokens = usage.total_tokens;
    report.prompt_cache_hit_tokens = usage.prompt_cache_hit_tokens;
    report.prompt_cache_miss_tokens = usage.prompt_cache_miss_tokens;
    report.usage_source = usage.source.clone();
    report.calls = calls;
    report.cost_cny = cost_cny;
    report.model_used = model_used.to_string();
}

/// 按章扫描正文，抽取情节/喜好写入全局仓。`to==0` 表示扫到最后一章。
pub async fn tropes_scan_range(
    root: &Path,
    from: usize,
    to: usize,
    cancel: Arc<AtomicBool>,
    mut on_progress: impl FnMut(Value),
) -> AppResult<TropesScanReport> {
    if from == 0 {
        return Err(AppError::t("errors.fromToMustBeChapterIndex"));
    }
    let opened = project::open_project(root)?;
    let total_chapters = opened.project.chapters.len();
    if total_chapters == 0 {
        return Ok(TropesScanReport {
            ok: true,
            root: root.to_string_lossy().to_string(),
            from,
            to: 0,
            skipped: 0,
            ..Default::default()
        });
    }
    if from > total_chapters {
        return Err(AppError::t_fmt(
            "errors.fromExceedsChapters",
            &[
                ("from", &from.to_string()),
                ("total", &total_chapters.to_string()),
            ],
        ));
    }
    let to = if to == 0 {
        total_chapters
    } else {
        to.min(total_chapters)
    };
    if to < from {
        return Err(AppError::t("errors.fromToMustBeChapterIndex"));
    }

    let settings = crate::settings::load_settings()?;
    let client = LmStudioClient::new();
    let slice: Vec<_> = opened.project.chapters[(from - 1)..to].to_vec();
    let n = slice.len();
    let mut report = TropesScanReport {
        ok: true,
        root: root.to_string_lossy().to_string(),
        from,
        to,
        ..Default::default()
    };

    let mut acc_usage = TokenUsage::default();
    let mut acc_cost = 0.0_f64;
    let mut acc_calls = 0_u64;
    let mut last_model = String::new();
    let mut done_steps = 0_usize;
    // 先报章数，避免读盘/切块阶段前端一直显示 0/0
    on_progress(tropes_scan_progress_json(
        0,
        n,
        "",
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &acc_usage,
        acc_calls,
        acc_cost,
        &last_model,
    ));

    let mut prepared = Vec::with_capacity(n);
    for (i, ch) in slice.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            report.cancelled = true;
            break;
        }
        let chap_no = from + i;
        on_progress(tropes_scan_progress_json(
            i + 1,
            n,
            &ch.title,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            &acc_usage,
            acc_calls,
            acc_cost,
            &last_model,
        ));
        match project::read_chapter(root, &ch.id) {
            Ok((_, content)) => prepared.push(PreparedScanChapter {
                chap_no,
                title: ch.title.clone(),
                id: ch.id.clone(),
                chunks: chunk_prose(&content),
                read_err: None,
            }),
            Err(e) => prepared.push(PreparedScanChapter {
                chap_no,
                title: ch.title.clone(),
                id: ch.id.clone(),
                chunks: vec![],
                read_err: Some(format!("{chap_no}: read {e}")),
            }),
        }
    }
    if report.cancelled {
        return Ok(report);
    }
    let total_steps: usize = prepared.iter().map(|p| p.chunks.len()).sum();

    let mut emit = |current: usize,
                    title: &str,
                    chunk: usize,
                    chunks: usize,
                    step: usize,
                    added: usize,
                    updated: usize,
                    skipped: usize,
                    usage: &TokenUsage,
                    calls: u64,
                    cost: f64,
                    model: &str| {
        on_progress(tropes_scan_progress_json(
            current,
            n,
            title,
            added,
            updated,
            skipped,
            chunk,
            chunks,
            step,
            total_steps,
            usage,
            calls,
            cost,
            model,
        ));
    };

    emit(
        0,
        "",
        0,
        0,
        0,
        0,
        0,
        0,
        &acc_usage,
        acc_calls,
        acc_cost,
        &last_model,
    );

    let known_tropes_snapshot = Some(writing::format_known_tropes_compact(
        &crate::kb::list_trope_library_entries(),
    ));

    for (i, ch) in prepared.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            report.cancelled = true;
            break;
        }
        let _ = writeln!(
            std::io::stderr(),
            "[tropes scan] {}/{} chapter {} {}",
            i + 1,
            n,
            ch.chap_no,
            ch.title
        );
        emit(
            i + 1,
            &ch.title,
            0,
            ch.chunks.len(),
            done_steps,
            report.added.len(),
            report.updated.len(),
            report.skipped,
            &acc_usage,
            acc_calls,
            acc_cost,
            &last_model,
        );

        if let Some(err) = &ch.read_err {
            report.failed.push(err.clone());
            continue;
        }
        if ch.chunks.is_empty() {
            report.skipped += 1;
            emit(
                i + 1,
                &ch.title,
                0,
                0,
                done_steps,
                report.added.len(),
                report.updated.len(),
                report.skipped,
                &acc_usage,
                acc_calls,
                acc_cost,
                &last_model,
            );
            continue;
        }

        let mut chapter_ok = false;
        for (ci, chunk) in ch.chunks.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                report.cancelled = true;
                break;
            }
            emit(
                i + 1,
                &ch.title,
                ci + 1,
                ch.chunks.len(),
                done_steps,
                report.added.len(),
                report.updated.len(),
                report.skipped,
                &acc_usage,
                acc_calls,
                acc_cost,
                &last_model,
            );
            let req = WritingRequest {
                project_root: root.to_string_lossy().to_string(),
                chapter_id: ch.id.clone(),
                task: "trope_extract".into(),
                selection: chunk.clone(),
                retry_on_loop: Some(false),
                known_tropes_snapshot: known_tropes_snapshot.clone(),
                ..Default::default()
            };
            match writing::run_writing(&client, &settings, &req, Some(cancel.clone()), |_| {}).await
            {
                Ok(out) => {
                    chapter_ok = true;
                    let instruction = format!(
                        "tropes_scan ch{} chunk {}/{}",
                        ch.chap_no,
                        ci + 1,
                        ch.chunks.len()
                    );
                    let mut entry = genlog::make_entry_full(
                        &req.task,
                        &req.project_root,
                        &req.chapter_id,
                        &out.raw_text,
                        &out.text,
                        "tropes_scan",
                        out.truncated,
                        &out.model_used,
                        &instruction,
                        &out.prompt_messages,
                        Some(out.usage.clone()),
                        &settings,
                    );
                    entry.context_sources = serde_json::to_value(&out.context_sources).ok();
                    acc_cost += entry.cost_cny;
                    let _ = genlog::append_log(&entry);
                    acc_usage.saturating_add_assign(&out.usage);
                    acc_calls += 1;
                    if !out.model_used.trim().is_empty() {
                        last_model = out.model_used.clone();
                    }
                    done_steps += 1;
                    let drafts = parse_trope_drafts(&out.text);
                    for draft in drafts.into_iter().take(5) {
                        match upsert_trope_to_roster(&draft) {
                            Ok((_, created)) => {
                                if created {
                                    push_unique_name(&mut report.added, &draft.title);
                                } else {
                                    push_unique_name(&mut report.updated, &draft.title);
                                }
                            }
                            Err(e) => {
                                report.failed.push(format!(
                                    "{}.{}: upsert {} {e}",
                                    ch.chap_no, ci, draft.title
                                ));
                            }
                        }
                    }
                }
                Err(e) => {
                    done_steps += 1;
                    report
                        .failed
                        .push(format!("{}.{}: trope_extract {e}", ch.chap_no, ci));
                }
            }
            emit(
                i + 1,
                &ch.title,
                ci + 1,
                ch.chunks.len(),
                done_steps,
                report.added.len(),
                report.updated.len(),
                report.skipped,
                &acc_usage,
                acc_calls,
                acc_cost,
                &last_model,
            );
        }
        if report.cancelled {
            break;
        }
        if chapter_ok {
            report.scanned += 1;
        }
        emit(
            i + 1,
            &ch.title,
            ch.chunks.len(),
            ch.chunks.len(),
            done_steps,
            report.added.len(),
            report.updated.len(),
            report.skipped,
            &acc_usage,
            acc_calls,
            acc_cost,
            &last_model,
        );
    }

    apply_usage_to_scan_report(&mut report, &acc_usage, acc_calls, acc_cost, &last_model);
    if !report.cancelled && report.scanned > 0 {
        let _ = project::stamp_trope_summary(root);
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_tmp(name: &str, content: &str) -> PathBuf {
        let dir = std::env::temp_dir().join("kk_novel_import_test");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join(name);
        let mut f = File::create(&path).unwrap();
        f.write_all(content.as_bytes()).unwrap();
        path
    }

    #[test]
    fn parse_eq_headings() {
        let path = write_tmp(
            "sample.txt",
            "来源: http://example.com\n\n===序章 缘起===\n\n正文甲\n\n===第一章 寻仙===\n\n正文乙\n",
        );
        let ch = parse_txt_chapters(&path).unwrap();
        assert_eq!(ch.len(), 2);
        assert_eq!(ch[0].title, "序章 缘起");
        assert!(ch[0].body.contains("正文甲"));
        assert_eq!(ch[1].title, "第一章 寻仙");
        assert!(ch[1].body.contains("正文乙"));
    }

    #[test]
    fn parse_cn_chapter_headings() {
        let path = write_tmp(
            "cn_chap.txt",
            "第1章 开头\n\n正文甲\n\n第2章 后续\n\n正文乙\n",
        );
        let ch = parse_txt_chapters(&path).unwrap();
        assert_eq!(ch.len(), 2);
        assert_eq!(ch[0].title, "第1章 开头");
        assert!(ch[0].body.contains("正文甲"));
        assert_eq!(ch[1].title, "第2章 后续");
    }

    /// 首行带 UTF-8 BOM 时仍识别「第一章」，不丢开头正文
    #[test]
    fn parse_cn_chapter_with_bom_keeps_first() {
        let path = write_tmp("bom_chap.txt", "\u{feff}第一章\n\n正文\n\n第六章\n\n后文\n");
        let ch = parse_txt_chapters(&path).unwrap();
        assert_eq!(
            ch.len(),
            2,
            "got {:?}",
            ch.iter().map(|c| &c.title).collect::<Vec<_>>()
        );
        assert_eq!(ch[0].title, "第一章");
        assert!(ch[0].body.contains("正文"), "body={:?}", ch[0].body);
        assert_eq!(ch[1].title, "第六章");
        assert!(ch[1].body.contains("后文"));
    }

    /// 样例路径存在时验收：BOM + 第一章后直接第六章（无二～五章标题）
    #[test]
    fn parse_real_bom_sample_if_present() {
        let path = PathBuf::from(
            r"U:\WaitingClassify\Kids\Novel\NTR\我超绝可爱白胖雌肉飞机杯似的双胞胎女儿.txt",
        );
        if !path.is_file() {
            return;
        }
        let ch = parse_txt_chapters(&path).unwrap();
        assert!(ch.len() >= 2, "got {} chapters", ch.len());
        assert!(
            ch[0].title.contains("第一"),
            "first title={:?}",
            ch[0].title
        );
        assert!(
            non_ws_chars(&ch[0].body) > 1000,
            "first body too short: {}",
            non_ws_chars(&ch[0].body)
        );
    }

    #[test]
    fn parse_plain_prose_uses_paragraph_ranges() {
        let mut raw = String::new();
        for i in 0..12 {
            raw.push_str(&format!("第{i}段散文。{}\n\n", "啊".repeat(400)));
        }
        let path = write_tmp("plain_paras.txt", &raw);
        let ch = parse_txt_chapters(&path).unwrap();
        assert!(ch.len() >= 2, "got {} chunks", ch.len());
        assert!(ch[0].title.starts_with("第1段（约"), "{}", ch[0].title);
        assert!(ch[0].title.contains("字）"), "{}", ch[0].title);
        assert!(ch.iter().all(|c| !c.body.trim().is_empty()));
        let last = ch.last().unwrap();
        assert!(last.title.contains("段（约"), "{}", last.title);
    }

    #[test]
    fn parse_empty_txt_still_errors() {
        let path = write_tmp("empty_prose.txt", "  \n\n  ");
        let err = parse_txt_chapters(&path).unwrap_err().to_string();
        assert!(err.contains("正文") || err.to_lowercase().contains("prose") || !err.is_empty());
    }

    #[test]
    fn chunk_prose_keeps_short_text() {
        let chunks = chunk_prose("短正文");
        assert_eq!(chunks, vec!["短正文".to_string()]);
        assert!(chunk_prose("   \n\n  ").is_empty());
    }

    #[test]
    fn chunk_prose_keeps_medium_chapter() {
        let text = "甲".repeat(5000);
        let chunks = chunk_prose(&text);
        assert_eq!(chunks.len(), 1, "5000 chars should stay one chunk");
    }

    #[test]
    fn chunk_prose_splits_over_hard() {
        let text = "乙".repeat(9000);
        let chunks = chunk_prose(&text);
        assert!(
            chunks.len() >= 2,
            "9000 chars should split, got {}",
            chunks.len()
        );
        assert!(chunks.iter().all(|c| c.chars().count() <= 8000));
    }

    #[test]
    fn parse_trope_drafts_from_json() {
        let drafts = parse_trope_drafts(
            r#"{"tropes":[{"kind":"kink","title":"真空出门","title_en":"outdoor exhibitionism","matched_title":"","content":"写过程","content_en":"write the outing","keywords":["暴露"],"evidence":"裙摆","tags":["暴露","真空出门"]}]} "#,
        );
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts[0].kind, "kink");
        assert_eq!(drafts[0].title, "真空出门");
        assert_eq!(drafts[0].title_en, "outdoor exhibitionism");
        assert_eq!(drafts[0].content_en, "write the outing");
        assert_eq!(drafts[0].tags, vec!["暴露".to_string()]);
    }

    #[test]
    fn parse_trope_drafts_strips_compact_en() {
        let drafts = parse_trope_drafts(
            r#"{"tropes":[{"kind":"kink","title":"真空出门|outdoor exhibitionism","matched_title":"真空出门|outdoor exhibitionism","content":"写过程","title_en":"","content_en":""}]}"#,
        );
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts[0].title, "真空出门");
        assert_eq!(drafts[0].title_en, "outdoor exhibitionism");
    }

    #[test]
    fn import_novel_without_translate_is_kind_novel() {
        let path = write_tmp(
            "novel_plain.txt",
            "===Alpha===\n\nbody a\n\n===Beta===\n\nbody b\n",
        );
        let parsed = parse_txt_chapters(&path).unwrap();
        let root = std::env::temp_dir()
            .join("kk_novel_import_novel_test")
            .join(format!(
                "n-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        let _ = fs::remove_dir_all(&root);
        let report = write_imported_novel(
            &root,
            &path,
            "Plain Book",
            "Plain Book",
            &parsed,
            &["Alpha".into(), "Beta".into()],
        )
        .unwrap();
        assert_eq!(report.kind, "novel");
        assert!(!report.translate_attempted);
        let opened = crate::project::open_project(&root).unwrap();
        assert_eq!(opened.project.kind, "novel");
        assert_eq!(opened.project.chapters.len(), 2);
        assert_eq!(opened.project.chapters[0].title, "Alpha");
        assert!(opened.project.chapters[0].title_src.is_empty());
        let (_meta, body) =
            crate::project::read_chapter(&root, &opened.project.chapters[0].id).unwrap();
        assert!(body.contains("body a"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn tropes_scan_progress_includes_usage_and_pct() {
        let usage = TokenUsage {
            prompt_tokens: 10,
            completion_tokens: 5,
            total_tokens: 15,
            prompt_cache_hit_tokens: 2,
            prompt_cache_miss_tokens: 8,
            source: "api".into(),
        };
        let v = tropes_scan_progress_json(
            2, 3, "回家", 5, 5, 0, 1, 2, 3, 6, &usage, 3, 0.12, "deepseek",
        );
        assert_eq!(v["current"], 2);
        assert_eq!(v["total"], 3);
        assert_eq!(v["chunk"], 1);
        assert_eq!(v["steps"], 6);
        assert_eq!(v["pct"], 50);
        assert_eq!(v["tokens"], 15);
        assert_eq!(v["calls"], 3);
        assert_eq!(v["model_used"], "deepseek");
        assert!((v["cost_cny"].as_f64().unwrap() - 0.12).abs() < 1e-9);
    }

    #[test]
    fn tropes_scan_pct_falls_back_to_chapters() {
        assert_eq!(tropes_scan_pct(0, 0, 1, 4), 25);
        assert_eq!(tropes_scan_pct(2, 8, 1, 4), 25);
        assert_eq!(tropes_scan_pct(8, 8, 4, 4), 100);
    }

    #[test]
    fn epub_html_to_chapter_extracts_title_and_text() {
        let html = r#"<html><head><title>Book</title></head><body>
            <h1>第一章 雨夜</h1>
            <p>林凡推门而入。</p>
            <p>雨声盖住了脚步。</p>
        </body></html>"#;
        let (title, body) = epub_html_to_chapter(html, "chapter-1.xhtml").unwrap();
        assert_eq!(title, "第一章 雨夜");
        assert!(body.contains("林凡推门而入"));
        assert!(body.contains("雨声盖住了脚步"));
        assert!(!body.contains("<p>"));
    }

    #[test]
    fn epub_html_skips_toc_and_short_entries() {
        let toc = r#"<html><body><nav><h1>目录</h1></nav></body></html>"#;
        assert!(epub_html_to_chapter(toc, "nav.xhtml").is_none());

        let short = r#"<html><body><h1>起点</h1><p>短</p></body></html>"#;
        assert!(epub_html_to_chapter(short, "c1.xhtml").is_none());
    }
}
