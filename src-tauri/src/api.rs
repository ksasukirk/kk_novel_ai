//! 共享业务 API（Tauri 与 CLI 共用）
//! 代码路径: kk_novel_ai/src-tauri/src/api.rs

use crate::error::{AppError, AppResult};
use crate::export;
use crate::genlog;
use crate::import::{self, ApplyMode};
use crate::llm::{ChatMessage, ChatOptions, LmStudioClient};
use crate::project::{self, LoreEntry};
use crate::settings::{self, AppSettings};
use crate::writing::{self, WritingRequest};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// 开发验收：chapter_read / peek_batch 累计次数
static CHAPTER_READ_COUNT: AtomicU64 = AtomicU64::new(0);
static CHAPTER_PEEK_BATCH_COUNT: AtomicU64 = AtomicU64::new(0);

fn note_chapter_read() {
    CHAPTER_READ_COUNT.fetch_add(1, Ordering::Relaxed);
}

/// 调试用：读章计数（打开多章后应 ≈ 窗口大小，而非全书）
pub fn chapter_io_debug_stats() -> Value {
    json!({
        "ok": true,
        "chapter_read": CHAPTER_READ_COUNT.load(Ordering::Relaxed),
        "chapters_peek_batch": CHAPTER_PEEK_BATCH_COUNT.load(Ordering::Relaxed),
    })
}

pub fn chapter_io_debug_reset() {
    CHAPTER_READ_COUNT.store(0, Ordering::Relaxed);
    CHAPTER_PEEK_BATCH_COUNT.store(0, Ordering::Relaxed);
}

pub fn settings_get() -> AppResult<Value> {
    let settings = settings::load_settings()?;
    let peak = settings.resolve_deepseek_peak();
    Ok(json!({
        "ok": true,
        "settings": settings,
        "deepseek_peak_now": settings.is_deepseek() && peak,
        "deepseek_peak_notice": settings.deepseek_peak_notice(),
    }))
}

pub fn settings_save(settings: AppSettings) -> AppResult<Value> {
    settings::validate_for_platform(&settings)?;
    settings::save_settings(&settings)?;
    Ok(json!({ "ok": true, "settings": settings }))
}

pub async fn llm_health() -> AppResult<Value> {
    let s = settings::load_settings()?;
    LmStudioClient::new().health(&s).await
}

pub async fn llm_list_models() -> AppResult<Value> {
    let s = settings::load_settings()?;
    let body = LmStudioClient::new().list_models(&s).await?;
    Ok(json!({ "ok": true, "models": body }))
}

pub async fn llm_chat(messages: Vec<ChatMessage>, options: ChatOptions) -> AppResult<Value> {
    let s = settings::load_settings()?;
    let r = LmStudioClient::new().chat(&s, &messages, &options).await?;
    let model = options.model.clone().unwrap_or_else(|| s.model.clone());
    let entry = genlog::record_llm_call(
        "llm_chat",
        "",
        "",
        &r.text,
        &r.text,
        "llm_chat",
        false,
        &model,
        "",
        &messages,
        Some(r.usage.clone()),
        &s,
    )?;
    Ok(json!({
        "ok": true,
        "text": r.text,
        "usage": r.usage,
        "log_id": entry.id,
        "cost_cny": entry.cost_cny,
    }))
}

pub(crate) fn log_and_enrich_outcome(
    req: &WritingRequest,
    mut out: writing::WritingOutcome,
    source: &str,
    settings: &AppSettings,
) -> writing::WritingOutcome {
    let mut entry = genlog::make_entry_full(
        &req.task,
        &req.project_root,
        &req.chapter_id,
        &out.raw_text,
        &out.text,
        source,
        out.truncated,
        &out.model_used,
        &req.instruction,
        &out.prompt_messages,
        Some(out.usage.clone()),
        settings,
    );
    entry.context_sources = serde_json::to_value(&out.context_sources).ok();
    out.log_id = entry.id.clone();
    if let Some(u) = entry.usage.clone() {
        out.usage = u;
    }
    let _ = genlog::append_log(&entry);
    out
}

fn writing_outcome_json(
    out: &writing::WritingOutcome,
    task: &str,
    settings: &AppSettings,
) -> Value {
    json!({
        "ok": true,
        "text": out.text,
        "raw_text": out.raw_text,
        "task": task,
        "model_used": out.model_used,
        "fallback_from": out.fallback_from,
        "truncated": out.truncated,
        "loop_retried": out.loop_retried,
        "usage": out.usage,
        "log_id": out.log_id,
        "cost_cny": crate::usage::calc_cost_cny(&out.usage, settings, &out.model_used),
        "context_sources": out.context_sources,
    })
}

pub async fn writing_run_blocking(
    req: WritingRequest,
    source: &str,
    on_delta: impl FnMut(&str),
) -> AppResult<Value> {
    let s = settings::load_settings()?;
    let client = LmStudioClient::from_settings(&s);
    let out = writing::run_writing(&client, &s, &req, None, on_delta).await?;
    let out = log_and_enrich_outcome(&req, out, source, &s);
    Ok(writing_outcome_json(&out, &req.task, &s))
}

pub fn project_create(root: &str, title: &str) -> AppResult<Value> {
    let opened = project::create_project(Path::new(root), title)?;
    let mut s = settings::load_settings()?;
    s.touch_recent_project(&opened.root.to_string_lossy(), title);
    let _ = settings::save_settings(&s);
    Ok(project::project_to_value(&opened.root, &opened.project))
}

/// 默认在软件运行根目录/novels 下按书名建独立文件夹（重名自动加数字）
pub fn project_create_in_novels(title: &str) -> AppResult<Value> {
    let title = title.trim();
    let title = if title.is_empty() {
        "未命名小说"
    } else {
        title
    };
    let root = crate::paths::allocate_novel_folder(title)?;
    std::fs::create_dir_all(&root)?;
    let opened = project::create_project(&root, title)?;
    let mut s = settings::load_settings()?;
    s.touch_recent_project(&opened.root.to_string_lossy(), title);
    let _ = settings::save_settings(&s);
    Ok(project::project_to_value(&opened.root, &opened.project))
}

/// 返回默认 novels 目录路径（供 UI 提示）
pub fn novels_dir_info() -> AppResult<Value> {
    let root = crate::paths::runtime_root_dir()?;
    let novels = crate::paths::novels_dir()?;
    Ok(json!({
        "ok": true,
        "runtime_root": root.to_string_lossy(),
        "novels_dir": novels.to_string_lossy(),
    }))
}

/// 列出默认 novels 目录下全部作品（含最近列表中的小说，去重），供分析页作品列表分页。
pub fn novels_list_projects() -> AppResult<Value> {
    let primary = crate::paths::novels_dir()?;
    let mut items: Vec<Value> = Vec::new();
    let mut seen = std::collections::HashSet::<String>::new();
    let mut scanned: Vec<String> = Vec::new();

    let mut push_root = |root: &Path, title_hint: Option<&str>| {
        let root_s = root.to_string_lossy().to_string();
        let key = root_s
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase();
        if key.is_empty() || !seen.insert(key) {
            return;
        }
        let (title, kind) = match project::open_project(root) {
            Ok(opened) => (opened.project.title.clone(), opened.project.kind.clone()),
            Err(_) => (
                title_hint.map(|s| s.to_string()).unwrap_or_else(|| {
                    root.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("未命名小说")
                        .to_string()
                }),
                "novel".into(),
            ),
        };
        if project::is_knowledge_kind(&kind) {
            return;
        }
        items.push(json!({
            "root": root_s,
            "title": title,
            "kind": kind,
        }));
    };

    let mut scan_dirs: Vec<PathBuf> = vec![primary.clone()];
    if let Ok(cwd) = std::env::current_dir() {
        scan_dirs.push(cwd.join("novels"));
        scan_dirs.push(cwd.join("dist").join("novels"));
    }
    if let Ok(root) = crate::paths::runtime_root_dir() {
        scan_dirs.push(root.join("novels"));
        if let Some(p1) = root.parent() {
            scan_dirs.push(p1.join("novels"));
            scan_dirs.push(p1.join("dist").join("novels"));
            if let Some(p2) = p1.parent() {
                scan_dirs.push(p2.join("novels"));
                scan_dirs.push(p2.join("dist").join("novels"));
            }
        }
    }

    let mut seen_dirs = std::collections::HashSet::<String>::new();
    for dir in scan_dirs {
        let key = dir
            .canonicalize()
            .unwrap_or_else(|_| dir.clone())
            .to_string_lossy()
            .replace('\\', "/")
            .to_lowercase();
        if !seen_dirs.insert(key) {
            continue;
        }
        if !dir.is_dir() {
            continue;
        }
        scanned.push(dir.to_string_lossy().to_string());
        if let Ok(roots) = project::discover_project_roots(&dir, 1) {
            for root in roots {
                push_root(&root, None);
            }
        }
    }

    let s = settings::load_settings().unwrap_or_default();
    for p in &s.recent_projects {
        push_root(Path::new(&p.path), Some(&p.title));
    }

    items.sort_by(|a, b| {
        let ta = a.get("title").and_then(|v| v.as_str()).unwrap_or("");
        let tb = b.get("title").and_then(|v| v.as_str()).unwrap_or("");
        ta.cmp(tb)
    });

    Ok(json!({
        "ok": true,
        "novels_dir": primary.to_string_lossy(),
        "scanned_dirs": scanned,
        "count": items.len(),
        "items": items,
    }))
}

fn novel_roots_from_list() -> AppResult<Vec<(String, String)>> {
    let listed = novels_list_projects()?;
    let mut roots = Vec::new();
    if let Some(arr) = listed.get("items").and_then(|v| v.as_array()) {
        for it in arr {
            let root = it.get("root").and_then(|v| v.as_str()).unwrap_or("");
            if root.is_empty() {
                continue;
            }
            let title = it
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            roots.push((root.to_string(), title));
        }
    }
    Ok(roots)
}

/// 懒建 / 刷新跨书压缩目录卡
pub fn work_catalog_ensure(force: bool) -> AppResult<Value> {
    let roots = novel_roots_from_list()?;
    let items = project::work_catalog::ensure_cards(&roots, force)?;
    Ok(json!({
        "ok": true,
        "count": items.len(),
        "items": items,
    }))
}

/// 作品智能搜索：`mode=local` 仅本地打分；`mode=ai` 分析模型重排
pub async fn novels_search(query: &str, mode: &str) -> AppResult<Value> {
    let catalog = work_catalog_ensure(false)?;
    let cards: Vec<project::work_catalog::WorkCatalogCard> = catalog
        .get("items")
        .cloned()
        .map(serde_json::from_value)
        .transpose()?
        .unwrap_or_default();
    let q = query.trim();
    if q.is_empty() {
        return Ok(json!({
            "ok": true,
            "mode": mode,
            "items": [],
        }));
    }
    if mode != "ai" {
        let items = project::work_catalog::score_local(q, &cards);
        return Ok(json!({
            "ok": true,
            "mode": "local",
            "items": items,
        }));
    }
    project::work_catalog::search_ai(q, &cards).await
}

pub fn project_open(root: &str) -> AppResult<Value> {
    let opened = project::open_project(Path::new(root))?;
    let mut s = settings::load_settings()?;
    if project::is_knowledge_kind(&opened.project.kind) {
        s.touch_recent_knowledge_base(root, &opened.project.title);
    } else {
        s.touch_recent_project(root, &opened.project.title);
    }
    let _ = settings::save_settings(&s);
    let emb_path = Path::new(root).join("embeddings.sqlite");
    if !emb_path.exists()
        && s.resolve_embedding_model().is_some()
        && !crate::storage::migration_in_progress()
    {
        let root_owned = root.to_string();
        // 延迟重建，避免与打开后章节 peek 抢盘
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(4)).await;
            if crate::storage::migration_in_progress() {
                return;
            }
            let Ok(settings) = settings::load_settings() else {
                return;
            };
            let client = LmStudioClient::new();
            let _ = crate::rag::rebuild_index(&client, &settings, Path::new(&root_owned)).await;
        });
    }
    Ok(project::project_to_value(&opened.root, &opened.project))
}

/// 扫描目录（含自身与最多两级子目录），把找到的作品根（`work.sqlite` 或 `project.json`）登记到最近列表。
/// 不切换当前打开作品；知识库类会进最近知识库列表。
pub fn project_import_directory(parent: &str, max_depth: Option<u32>) -> AppResult<Value> {
    if crate::paths::is_mobile() {
        return Err(AppError::t("errors.mobileNoBatchImport"));
    }
    let parent_path = Path::new(parent);
    let depth = max_depth.unwrap_or(2).min(4) as usize;
    let roots = project::discover_project_roots(parent_path, depth)?;
    if roots.is_empty() {
        return Ok(json!({
            "ok": true,
            "parent": parent,
            "found": 0,
            "imported_novels": 0,
            "imported_knowledge": 0,
            "failed": [],
            "items": [],
            "settings": settings::load_settings()?,
            "message": format!("未在「{parent}」下发现含 work.sqlite 或 project.json 的作品（扫描深度 {depth}）"),
        }));
    }

    let mut s = settings::load_settings()?;
    let mut items: Vec<Value> = Vec::new();
    let mut failed: Vec<Value> = Vec::new();
    let mut imported_novels = 0u32;
    let mut imported_knowledge = 0u32;

    // 倒序 touch，使扫描排序靠前的作品排在最近列表前面
    for root in roots.iter().rev() {
        let root_str = root.to_string_lossy().to_string();
        match project::open_project(root) {
            Ok(opened) => {
                let title = opened.project.title.clone();
                let kind = opened.project.kind.clone();
                let is_kb = project::is_knowledge_kind(&kind);
                if is_kb {
                    s.touch_recent_knowledge_base(&root_str, &title);
                    imported_knowledge += 1;
                } else {
                    s.touch_recent_project(&root_str, &title);
                    imported_novels += 1;
                }
                items.push(json!({
                    "root": root_str,
                    "title": title,
                    "kind": kind,
                    "is_knowledge": is_kb,
                }));
            }
            Err(e) => {
                failed.push(json!({
                    "root": root_str,
                    "error": e.to_string(),
                }));
            }
        }
    }
    // items 当前是倒序登记顺序，翻回与扫描排序一致
    items.reverse();
    settings::save_settings(&s)?;

    Ok(json!({
        "ok": true,
        "parent": parent,
        "found": roots.len(),
        "imported_novels": imported_novels,
        "imported_knowledge": imported_knowledge,
        "failed": failed,
        "items": items,
        "settings": s,
        "message": format!(
            "已导入 {} 个写作作品、{} 个知识库（共发现 {}，失败 {}）",
            imported_novels,
            imported_knowledge,
            roots.len(),
            failed.len()
        ),
    }))
}

fn is_named_global_kb_dir(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|n| n == "universal_kb" || n == "character_roster")
        .unwrap_or(false)
}

/// 检测最近列表：路径不存在或没有作品根标记的项自动移除；并清理目录卡脏键。
pub fn recent_projects_prune_stale() -> AppResult<Value> {
    let mut s = settings::load_settings()?;
    let mut removed: Vec<Value> = Vec::new();
    s.recent_projects.retain(|p| {
        let path = Path::new(&p.path);
        let ok = path.is_dir() && crate::storage::is_project_root(path);
        if !ok {
            removed.push(json!({
                "path": p.path,
                "title": p.title,
                "reason": if !path.exists() { "missing" } else { "no_work_root" },
            }));
        }
        ok
    });
    let mut removed_kb: Vec<Value> = Vec::new();
    s.recent_knowledge_bases.retain(|p| {
        let path = Path::new(&p.path);
        let ok = if is_named_global_kb_dir(path) {
            path.is_dir()
        } else {
            path.is_dir() && crate::storage::is_project_root(path)
        };
        if !ok {
            removed_kb.push(json!({
                "path": p.path,
                "title": p.title,
            }));
        }
        ok
    });
    let mut last_fixed = false;
    if let Some(last) = s.last_project_path.clone() {
        let p = Path::new(&last);
        if !(p.is_dir() && crate::storage::is_project_root(p)) {
            s.last_project_path = s.recent_projects.first().map(|x| x.path.clone());
            last_fixed = true;
        }
    }
    let catalog_pruned = crate::project::work_catalog::prune_missing_roots().unwrap_or(0);
    let changed = !removed.is_empty() || !removed_kb.is_empty() || catalog_pruned > 0 || last_fixed;
    if changed {
        settings::save_settings(&s)?;
    }
    Ok(json!({
        "ok": true,
        "removed": removed,
        "removed_knowledge": removed_kb,
        "removed_count": removed.len(),
        "catalog_pruned": catalog_pruned,
        "settings": s,
    }))
}

pub fn project_forget_recent(root: &str) -> AppResult<Value> {
    let mut s = settings::load_settings()?;
    s.remove_recent_project(root);
    settings::save_settings(&s)?;
    Ok(json!({ "ok": true, "settings": s }))
}

/// 从最近列表移除；`purge=true` 时若目录为作品根（`work.sqlite` 或 `project.json`）则删除整目录。
/// 硬安全：无作品根标记不删；Downloads/Desktop/Documents 等用户根目录永不 purge。
pub fn project_delete(root: &str, purge: bool) -> AppResult<Value> {
    let path = Path::new(root);
    let had_work_root = crate::storage::is_project_root(path);
    let mut s = settings::load_settings()?;
    s.remove_recent_project(root);
    settings::save_settings(&s)?;

    let mut purged = false;
    if purge {
        if let Some(reason) = purge_path_blocked(path) {
            return Err(AppError::t_fmt(
                "errors.purgeBlocked",
                &[("reason", reason), ("root", root)],
            ));
        }
        if !had_work_root {
            return Err(AppError::t_fmt("errors.purgeNoWorkRoot", &[("root", root)]));
        }
        if path.exists() {
            fs::remove_dir_all(path).map_err(|e| {
                AppError::t_fmt(
                    "errors.deleteProjectDirFailed",
                    &[("root", root), ("e", &e.to_string())],
                )
            })?;
            purged = true;
        }
    }
    Ok(json!({
        "ok": true,
        "root": root,
        "forgotten": true,
        "purged": purged,
        "had_work_root": had_work_root
    }))
}

fn purge_path_blocked(path: &Path) -> Option<&'static str> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_lowercase();
    const BLOCK_NAMES: &[&str] = &[
        "downloads",
        "download",
        "desktop",
        "documents",
        "pictures",
        "music",
        "videos",
        "onedrive",
        "appdata",
        "users",
        "windows",
        "program files",
        "program files (x86)",
    ];
    if BLOCK_NAMES.iter().any(|b| name == *b) {
        return Some("系统/用户常用根目录禁止 purge");
    }
    if let Ok(home) = std::env::var("USERPROFILE") {
        let home_p = Path::new(&home);
        if path == home_p {
            return Some("不能删除用户主目录");
        }
    }
    if path.parent().is_none() {
        return Some("不能删除盘符根");
    }
    None
}

/// 清空全部最近「小说」作品；`purge=true` 时删除各自目录（仅含作品根标记的）。
pub fn project_forget_all_novels(purge: bool) -> AppResult<Value> {
    let s = settings::load_settings()?;
    let roots: Vec<String> = s.recent_projects.iter().map(|p| p.path.clone()).collect();
    let mut results = Vec::new();
    for root in &roots {
        match project_delete(root, purge) {
            Ok(v) => results.push(v),
            Err(e) => results.push(json!({
                "ok": false,
                "root": root,
                "error": e.to_string()
            })),
        }
    }
    let s2 = settings::load_settings()?;
    Ok(json!({
        "ok": true,
        "purge": purge,
        "count": roots.len(),
        "results": results,
        "recent_projects_left": s2.recent_projects.len()
    }))
}

pub fn project_get(root: &str) -> AppResult<Value> {
    let opened = project::open_project(Path::new(root))?;
    Ok(project::project_to_value(&opened.root, &opened.project))
}

pub fn project_save_meta(root: &str, project: project::NovelProject) -> AppResult<Value> {
    project::save_project_meta(Path::new(root), &project)?;
    Ok(json!({ "ok": true }))
}

fn take_chars(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        s.to_string()
    } else {
        s.chars().take(max).collect::<String>() + "…"
    }
}

/// 汇总大纲 / 章纲 / 记忆 / 正文摘录，供 AI 起书名
fn build_book_title_seed(root: &Path, project: &project::NovelProject) -> (String, usize) {
    let mut parts: Vec<String> = Vec::new();
    let mut substance = 0usize;

    parts.push(format!("当前书名：{}", project.title.trim()));
    let outline = project.book_outline.trim();
    if !outline.is_empty() {
        substance += outline.chars().count();
        parts.push(format!("全书大纲：\n{}", take_chars(outline, 1400)));
    }

    if !project.chapters.is_empty() {
        let mut lines = Vec::new();
        for ch in project.chapters.iter().take(16) {
            let title = ch.title.trim();
            let summary = ch.summary.trim();
            substance += title.chars().count() + summary.chars().count();
            if summary.is_empty() {
                lines.push(format!("- {}", title));
            } else {
                lines.push(format!("- {}：{}", title, take_chars(summary, 180)));
            }
        }
        parts.push(format!("章节目录：\n{}", lines.join("\n")));
    }

    if let Ok(mem) = project::load_memory(root) {
        let roll = mem.rolling_summary.trim();
        if !roll.is_empty() {
            substance += roll.chars().count();
            parts.push(format!("记忆摘要：\n{}", take_chars(roll, 900)));
        }
        for snap in mem.chapter_snapshots.iter().take(8) {
            let s = snap.summary.trim();
            if s.is_empty() {
                continue;
            }
            substance += s.chars().count();
            parts.push(format!("章快照：\n{}", take_chars(s, 240)));
        }
    }

    // 取前两章正文摘录（空章跳过）
    let mut body_budget = 1800usize;
    for ch in project.chapters.iter().take(3) {
        if body_budget == 0 {
            break;
        }
        if let Ok((_, content)) = project::read_chapter(root, &ch.id) {
            let clean = content.trim();
            if clean.is_empty() {
                continue;
            }
            let take = body_budget.min(900);
            substance += clean.chars().count().min(take);
            parts.push(format!(
                "正文摘录（{}）：\n{}",
                ch.title.trim(),
                take_chars(clean, take)
            ));
            body_budget = body_budget.saturating_sub(take);
        }
    }

    (parts.join("\n\n"), substance)
}

const EMPTY_SUBSTANCE_THRESHOLD: usize = 20;

/// 检测作品有效内容量（与 AI 起书名同一套汇总逻辑）
pub fn project_content_substance(root: &str) -> AppResult<Value> {
    let path = Path::new(root);
    let opened = project::open_project(path)?;
    if project::is_knowledge_kind(&opened.project.kind) {
        return Ok(json!({
            "ok": true,
            "substance_chars": 0,
            "is_empty": false,
            "empty_threshold": EMPTY_SUBSTANCE_THRESHOLD,
            "kind": opened.project.kind,
        }));
    }
    let (_, substance) = build_book_title_seed(path, &opened.project);
    Ok(json!({
        "ok": true,
        "substance_chars": substance,
        "is_empty": substance < EMPTY_SUBSTANCE_THRESHOLD,
        "empty_threshold": EMPTY_SUBSTANCE_THRESHOLD,
    }))
}

fn sanitize_book_title(raw: &str) -> AppResult<String> {
    let mut t = raw.trim().to_string();
    if let Some(line) = t.lines().next() {
        t = line.trim().to_string();
    }
    for prefix in ["书名：", "书名:", "标题：", "标题:", "Title:", "title:"] {
        if let Some(rest) = t.strip_prefix(prefix) {
            t = rest.trim().to_string();
        }
    }
    t = t
        .trim_matches(|c: char| {
            matches!(
                c,
                '"' | '\''
                    | '“'
                    | '”'
                    | '‘'
                    | '’'
                    | '《'
                    | '》'
                    | '「'
                    | '」'
                    | '【'
                    | '】'
                    | '*'
                    | '`'
                    | '#'
            )
        })
        .trim()
        .to_string();
    // 去掉尾部句号类
    while t.ends_with('。') || t.ends_with('.') || t.ends_with('！') || t.ends_with('!') {
        t.pop();
        t = t.trim_end().to_string();
    }
    if t.is_empty() {
        return Err(AppError::t("errors.invalidBookTitle"));
    }
    if t.chars().count() > 24 {
        t = t.chars().take(24).collect();
    }
    Ok(t)
}

/// AI 根据作品内容建议书名（不自动写入）
pub async fn project_suggest_title(root: &str) -> AppResult<Value> {
    let path = Path::new(root);
    let opened = project::open_project(path)?;
    if project::is_knowledge_kind(&opened.project.kind) {
        return Err(AppError::t("errors.kbNoSuggestTitle"));
    }
    let (seed, substance) = build_book_title_seed(path, &opened.project);
    if substance < EMPTY_SUBSTANCE_THRESHOLD {
        return Err(AppError::t("errors.titleNeedMoreContent"));
    }

    let s = settings::load_settings()?;
    let model = s.resolve_analysis_model().to_string();
    crate::prompt_translate::ensure(
        "suggest_book_title.md",
        &crate::prompt_i18n::writing_locale(),
    )
    .await;
    let tpl = crate::prompt_i18n::prompt("suggest_book_title.md");
    let user = tpl.replace("{{seed}}", &seed);
    let messages = vec![
        ChatMessage {
            role: "system".into(),
            content: "你是网文书名助理，只输出一个中文书名，不要解释。".into(),
        },
        ChatMessage {
            role: "user".into(),
            content: user,
        },
    ];
    let options = ChatOptions {
        model: Some(model.clone()),
        temperature: Some(0.75),
        max_tokens: Some(64),
        stream: false,
        ..Default::default()
    };
    let client = LmStudioClient::from_settings(&s);
    let r = client.chat(&s, &messages, &options).await?;
    let title = sanitize_book_title(&r.text)?;
    let entry = genlog::record_llm_call(
        "suggest_title",
        root,
        "",
        &r.text,
        &title,
        "project_suggest_title",
        false,
        &model,
        "suggest_book_title",
        &messages,
        Some(r.usage.clone()),
        &s,
    )?;
    Ok(json!({
        "ok": true,
        "title": title,
        "previous_title": opened.project.title,
        "model": model,
        "substance_chars": substance,
        "usage": r.usage,
        "log_id": entry.id,
        "cost_cny": entry.cost_cny,
    }))
}

/// 将书名写入作品元数据（sqlite / 遗留 json），并刷新最近列表标题；可选同步重命名作品文件夹
pub fn project_apply_title(root: &str, title: &str, rename_folder: bool) -> AppResult<Value> {
    let title = sanitize_book_title(title)?;
    let path = Path::new(root);
    let mut opened = project::open_project(path)?;
    if project::is_knowledge_kind(&opened.project.kind) {
        return Err(AppError::t("errors.kbNoRenameTitle"));
    }
    opened.project.title = title.clone();
    project::save_project_meta(path, &opened.project)?;

    let mut final_path = path.to_path_buf();
    let mut folder_renamed = false;
    let mut folder_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();

    if rename_folder {
        let parent = path.parent().ok_or_else(|| {
            AppError::t_fmt("errors.cannotResolveProjectParent", &[("root", root)])
        })?;
        let dest = crate::paths::allocate_folder_in_parent(parent, &title, path)?;
        if dest != path {
            // 先丢掉旧路径缓存，避免改名后旧 root 命中缓存并 create_dir 复活空壳
            project::invalidate_project_cache(path);
            fs::rename(path, &dest).map_err(|e| {
                AppError::t_fmt(
                    "errors.renameProjectFolderFailed",
                    &[
                        ("from", &path.display().to_string()),
                        ("to", &dest.display().to_string()),
                        ("e", &e.to_string()),
                    ],
                )
            })?;
            final_path = dest;
            folder_renamed = true;
            folder_name = final_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            project::invalidate_project_cache(&final_path);
        }
    }

    let final_root = final_path.to_string_lossy().to_string();
    let mut s = settings::load_settings()?;
    if folder_renamed {
        s.replace_recent_project_path(root, &final_root, &title);
        let _ = crate::project::work_catalog::forget_root(root);
    } else {
        s.touch_recent_project(root, &title);
    }
    let _ = settings::save_settings(&s);
    Ok(json!({
        "ok": true,
        "title": title,
        "root": final_root,
        "previous_root": root,
        "folder_renamed": folder_renamed,
        "folder_name": folder_name,
        "project": project::project_to_value(&final_path, &opened.project),
        "settings": s,
    }))
}

pub fn chapter_read(root: &str, chapter_id: &str) -> AppResult<Value> {
    note_chapter_read();
    let (meta, content) = project::read_chapter(Path::new(root), chapter_id)?;
    let blocks = project::read_genblocks(Path::new(root), chapter_id);
    Ok(json!({ "ok": true, "meta": meta, "content": content, "blocks": blocks }))
}

/// 一次 IPC 批量 peek 多章（窗口预载用）；复用工程缓存，减少往返
pub fn chapters_peek_batch(root: &str, chapter_ids: &[String]) -> AppResult<Value> {
    CHAPTER_PEEK_BATCH_COUNT.fetch_add(1, Ordering::Relaxed);
    // 预热缓存
    let _ = project::open_project(Path::new(root))?;
    let mut items: Vec<Value> = Vec::with_capacity(chapter_ids.len());
    for id in chapter_ids {
        note_chapter_read();
        match project::read_chapter(Path::new(root), id) {
            Ok((meta, content)) => {
                let blocks = project::read_genblocks(Path::new(root), id);
                let body_empty = chapter_body_empty_rough(&content, &meta.title);
                items.push(json!({
                    "id": id,
                    "content": content,
                    "blocks": blocks,
                    "body_empty": body_empty,
                    "meta": meta,
                }));
            }
            Err(e) => {
                items.push(json!({
                    "id": id,
                    "error": e.to_string(),
                    "content": "",
                    "blocks": Value::Null,
                    "body_empty": true,
                }));
            }
        }
    }
    Ok(json!({ "ok": true, "items": items }))
}

fn chapter_body_empty_rough(content: &str, title: &str) -> bool {
    let mut t = content.trim().to_string();
    if t.is_empty() {
        return true;
    }
    // 粗对齐前端 isChapterBodyEmpty：去标题行后过短则空
    if let Some(rest) = t.strip_prefix('#') {
        let line_end = rest.find('\n').unwrap_or(rest.len());
        let head = rest[..line_end].trim();
        if head == title || head.is_empty() {
            t = rest[line_end..].trim().to_string();
        }
    }
    t.chars().filter(|c| !c.is_whitespace()).count() < 8
}

pub fn chapter_write(
    root: &str,
    chapter_id: &str,
    content: &str,
    blocks: Option<&Value>,
) -> AppResult<Value> {
    let clean = export::strip_kk_gen_markers(content);
    project::write_chapter(Path::new(root), chapter_id, &clean)?;
    if let Some(b) = blocks {
        project::write_genblocks(Path::new(root), chapter_id, b)?;
        // 删块/清空正文后同步清掉孤儿记忆，避免续写仍吃旧摘要
        let _ = project::sync_chapter_block_notes_from_blocks(Path::new(root), chapter_id, b);
    } else if clean.trim().is_empty()
        || clean
            .lines()
            .all(|l| l.trim().is_empty() || l.trim().starts_with('#'))
    {
        let _ = project::clear_chapter_memory(Path::new(root), chapter_id);
    }
    crate::rag::spawn_index_chapter(root.to_string(), chapter_id.to_string(), clean.clone());
    Ok(json!({ "ok": true }))
}

pub fn chapters_search(root: &str, query: &str, limit: Option<usize>) -> AppResult<Value> {
    let items = project::search_chapters(Path::new(root), query, limit.unwrap_or(50))?;
    Ok(json!({ "ok": true, "items": items }))
}

pub fn chapter_history_list(root: &str, chapter_id: &str) -> AppResult<Value> {
    let items = project::list_chapter_history(Path::new(root), chapter_id)?;
    Ok(json!({ "ok": true, "items": items }))
}

pub fn chapter_history_read(root: &str, chapter_id: &str, name: &str) -> AppResult<Value> {
    let content = project::read_chapter_history(Path::new(root), chapter_id, name)?;
    Ok(json!({ "ok": true, "content": content }))
}

pub fn chapter_history_restore(root: &str, chapter_id: &str, name: &str) -> AppResult<Value> {
    project::restore_chapter_history(Path::new(root), chapter_id, name)?;
    Ok(json!({ "ok": true }))
}

pub fn chapter_history_clear(root: &str, chapter_id: &str) -> AppResult<Value> {
    let removed = project::clear_chapter_history(Path::new(root), chapter_id)?;
    Ok(json!({ "ok": true, "removed": removed }))
}

pub fn chapter_create(root: &str, title: &str, summary: &str) -> AppResult<Value> {
    let meta = project::create_chapter(Path::new(root), title, summary)?;
    Ok(json!({ "ok": true, "chapter": meta }))
}

pub fn chapter_delete(root: &str, chapter_id: &str) -> AppResult<Value> {
    project::delete_chapter(Path::new(root), chapter_id)?;
    Ok(json!({ "ok": true }))
}

pub fn chapter_update_meta(
    root: &str,
    chapter_id: &str,
    patch: project::ChapterMetaPatch,
) -> AppResult<Value> {
    let meta = project::update_chapter_meta(Path::new(root), chapter_id, patch)?;
    Ok(json!({ "ok": true, "chapter": meta }))
}

pub fn beat_progress_get(root: &str, chapter_id: &str) -> AppResult<Value> {
    let progress = crate::writing::beat_progress_get(Path::new(root), chapter_id)?;
    Ok(json!({ "ok": true, "progress": progress }))
}

pub fn beat_progress_advance(root: &str, chapter_id: &str, beat_id: &str) -> AppResult<Value> {
    let progress = crate::writing::beat_progress_advance(Path::new(root), chapter_id, beat_id)?;
    Ok(json!({ "ok": true, "progress": progress }))
}

pub fn beat_progress_reset(root: &str, chapter_id: &str) -> AppResult<Value> {
    crate::writing::beat_progress_reset(Path::new(root), chapter_id)?;
    Ok(json!({ "ok": true }))
}

pub fn beat_progress_skip(root: &str, chapter_id: &str, beat_id: &str) -> AppResult<Value> {
    let progress = crate::writing::beat_progress_skip(Path::new(root), chapter_id, beat_id)?;
    Ok(json!({ "ok": true, "progress": progress }))
}

pub fn lore_list(root: &str) -> AppResult<Value> {
    Ok(json!({ "ok": true, "items": project::list_lore(Path::new(root))? }))
}

/// 列出本篇 + 全局角色仓（带 scope），供设定页分栏
pub fn lore_list_scoped(novel_root: &str, lite: bool) -> AppResult<Value> {
    let local = project::list_lore(Path::new(novel_root))?;
    let library_root = crate::kb::ensure_trope_library()?;
    let library = if lite {
        crate::kb::list_trope_library_entries_lite()
    } else {
        crate::kb::list_trope_library_entries()
    };
    let roster = crate::kb::ensure_character_roster()?;
    let global = project::list_lore(&roster.root)?;
    let local_items: Vec<Value> = local
        .into_iter()
        .map(|e| {
            json!({
                "scope": "local",
                "root": novel_root,
                "entry": e,
            })
        })
        .collect();
    let mut global_items: Vec<Value> = global
        .into_iter()
        .map(|e| {
            json!({
                "scope": "global",
                "root": roster.root.to_string_lossy(),
                "entry": e,
            })
        })
        .collect();
    for e in library {
        global_items.push(json!({
            "scope": "global",
            "root": library_root.to_string_lossy(),
            "entry": e,
        }));
    }
    Ok(json!({
        "ok": true,
        "character_roster": {
            "path": roster.root.to_string_lossy(),
            "marker": crate::kb::CHARACTERS_MARKER,
            "title": roster.project.title,
        },
        "local": local_items,
        "global": global_items,
    }))
}

pub fn character_roster_ensure() -> AppResult<Value> {
    let roster = crate::kb::ensure_character_roster()?;
    Ok(json!({
        "ok": true,
        "root": roster.root.to_string_lossy(),
        "marker": crate::kb::CHARACTERS_MARKER,
        "project": roster.project,
    }))
}

pub fn trope_library_ensure(maintain: Option<bool>) -> AppResult<Value> {
    let force = maintain.unwrap_or(false);
    let root = crate::kb::ensure_trope_library_with_opts(force)?;
    let marker_ok = root.join(".trope_lib_maintained").exists();
    Ok(json!({
        "ok": true,
        "root": root.to_string_lossy(),
        "novels_dir": crate::paths::novels_dir()?.to_string_lossy(),
        "maintained": marker_ok,
    }))
}

/// 情节库轻量列表（tropes.json + kinks.json）
pub fn trope_library_list() -> AppResult<Value> {
    let root = crate::kb::ensure_trope_library_with_opts(false)?;
    let items = crate::kb::list_trope_library_entries_lite();
    Ok(json!({
        "ok": true,
        "root": root.to_string_lossy(),
        "items": items,
    }))
}

pub fn storage_migration_status() -> AppResult<Value> {
    let st = crate::storage::migration_status()?;
    Ok(serde_json::to_value(st)?)
}

pub fn storage_migration_run(app: tauri::AppHandle) -> AppResult<Value> {
    use tauri::Emitter;
    crate::storage::set_progress_emitter(Some(std::sync::Arc::new(move |p| {
        let _ = app.emit("storage-migrate-progress", p);
    })));
    let result = crate::storage::migration_run();
    crate::storage::set_progress_emitter(None);
    result
}

pub fn trope_summary_status(roots: Vec<String>) -> AppResult<Value> {
    Ok(project::trope_summary_status_list(&roots))
}

/// 确保作品挂接了 @characters；已有则不动
pub fn project_ensure_characters_link(root: &str) -> AppResult<Value> {
    let mut opened = project::open_project(Path::new(root))?;
    let marker = crate::kb::CHARACTERS_MARKER.to_string();
    let _ = crate::kb::ensure_character_roster()?;
    if !opened
        .project
        .linked_kb_roots
        .iter()
        .any(|l| l == &marker || l == "characters")
    {
        opened.project.linked_kb_roots.insert(0, marker);
        project::save_project_meta(Path::new(root), &opened.project)?;
    }
    Ok(json!({
        "ok": true,
        "linked_kb_roots": opened.project.linked_kb_roots,
        "project": opened.project,
    }))
}

pub fn lore_upsert(root: &str, entry: LoreEntry) -> AppResult<Value> {
    let item = project::upsert_lore(Path::new(root), entry)?;
    crate::rag::spawn_index_lore(root.to_string(), item.clone());
    Ok(json!({ "ok": true, "item": item }))
}

/// 读取记忆（滚动摘要 / 章快照 / 块笔记）
pub fn memory_get(root: &str) -> AppResult<Value> {
    let memory = project::load_memory(Path::new(root))?;
    Ok(json!({ "ok": true, "memory": memory }))
}

/// 手动写入/覆盖块记忆摘要（会清洗婴儿相关词并重建 rolling_summary）
pub fn memory_upsert_block_note(
    root: &str,
    chapter_id: &str,
    block_key: &str,
    summary: &str,
) -> AppResult<Value> {
    let note = project::append_block_note(Path::new(root), chapter_id, block_key, summary)?;
    Ok(json!({
        "ok": true,
        "note": note,
        "summary": note.summary,
    }))
}

/// 删除指定块记忆笔记
pub fn memory_remove_block_note(root: &str, chapter_id: &str, block_key: &str) -> AppResult<Value> {
    let removed = project::remove_block_note(Path::new(root), chapter_id, block_key)?;
    Ok(json!({ "ok": true, "removed": removed }))
}

/// 用本章块笔记合成章快照，供跨章记忆
pub fn memory_sync_chapter_snapshot(
    root: &str,
    chapter_id: &str,
    fallback: &str,
) -> AppResult<Value> {
    let summary = project::sync_chapter_snapshot_from_notes(Path::new(root), chapter_id, fallback)?;
    Ok(json!({ "ok": true, "summary": summary }))
}

pub fn lore_delete(root: &str, lore_id: &str) -> AppResult<Value> {
    project::delete_lore(Path::new(root), lore_id)?;
    Ok(json!({ "ok": true }))
}

pub fn story_plot_get(root: &str) -> AppResult<Value> {
    Ok(json!({ "ok": true, "plot": crate::story::load_plot(Path::new(root))? }))
}

pub fn story_plot_save(root: &str, plot: crate::story::PlotStore) -> AppResult<Value> {
    crate::story::save_plot(Path::new(root), &plot)?;
    Ok(json!({ "ok": true, "plot": plot }))
}

pub fn story_timeline_get(root: &str) -> AppResult<Value> {
    Ok(json!({ "ok": true, "timeline": crate::story::load_timeline(Path::new(root))? }))
}

pub fn story_timeline_save(root: &str, timeline: crate::story::TimelineStore) -> AppResult<Value> {
    crate::story::save_timeline(Path::new(root), &timeline)?;
    Ok(json!({ "ok": true, "timeline": timeline }))
}

pub fn story_relations_get(root: &str) -> AppResult<Value> {
    Ok(json!({ "ok": true, "relations": crate::story::load_relations(Path::new(root))? }))
}

pub fn story_relations_save(
    root: &str,
    relations: crate::story::RelationsStore,
) -> AppResult<Value> {
    crate::story::save_relations(Path::new(root), &relations)?;
    Ok(json!({ "ok": true, "relations": relations }))
}

pub fn story_canon_get(root: &str) -> AppResult<Value> {
    Ok(json!({ "ok": true, "canon": crate::story::load_canon(Path::new(root))? }))
}

pub fn story_canon_save(root: &str, canon: crate::story::CanonStore) -> AppResult<Value> {
    crate::story::save_canon(Path::new(root), &canon)?;
    Ok(json!({ "ok": true, "canon": canon }))
}

pub fn story_storyboard_get(root: &str) -> AppResult<Value> {
    Ok(json!({
        "ok": true,
        "storyboard": crate::story::load_storyboard(Path::new(root))?
    }))
}

pub fn story_storyboard_save(
    root: &str,
    storyboard: crate::story::StoryboardStore,
) -> AppResult<Value> {
    crate::story::save_storyboard(Path::new(root), &storyboard)?;
    Ok(json!({ "ok": true, "storyboard": storyboard }))
}

pub fn chat_session_get(mode: &str, project_root: Option<&str>) -> AppResult<Value> {
    crate::chat::chat_session_get(mode, project_root)
}

pub fn chat_session_save(
    mode: &str,
    project_root: Option<&str>,
    session: crate::chat::ChatSession,
) -> AppResult<Value> {
    crate::chat::chat_session_save(mode, project_root, session)
}

pub fn story_apply_patch(root: &str, patch: Value) -> AppResult<Value> {
    crate::story::apply_story_patch(Path::new(root), &patch)
}

pub fn story_dashboard(root: &str) -> AppResult<Value> {
    crate::story::dashboard_summary(Path::new(root))
}

pub fn export_txt(root: &str, output: &str) -> AppResult<Value> {
    export::export_txt(Path::new(root), Path::new(output))?;
    Ok(json!({ "ok": true, "output": output }))
}

pub fn export_markdown(root: &str, output: &str) -> AppResult<Value> {
    export::export_markdown(Path::new(root), Path::new(output))?;
    Ok(json!({ "ok": true, "output": output }))
}

pub fn export_docx(root: &str, output: &str) -> AppResult<Value> {
    export::export_docx(Path::new(root), Path::new(output))?;
    Ok(json!({ "ok": true, "output": output }))
}

pub fn export_epub(root: &str, output: &str) -> AppResult<Value> {
    export::export_epub(Path::new(root), Path::new(output))?;
    Ok(json!({ "ok": true, "output": output }))
}

pub fn export_pdf(root: &str, output: &str) -> AppResult<Value> {
    export::export_pdf(Path::new(root), Path::new(output))?;
    Ok(json!({ "ok": true, "output": output }))
}

pub fn import_txt(root: &str, file: &str, title: &str) -> AppResult<Value> {
    let title = if title.trim().is_empty() {
        "未命名小说"
    } else {
        title
    };
    let root_buf = if root.trim().is_empty() {
        crate::paths::allocate_novel_folder(title)?
    } else {
        PathBuf::from(root)
    };
    let report = import::import_txt(&root_buf, Path::new(file), title)?;
    // import_txt 内部已登记 registry + recent_knowledge_bases
    Ok(serde_json::to_value(report)?)
}

pub async fn import_novel_txt(
    file: &str,
    title: &str,
    translate_titles: bool,
    translate_locale: &str,
) -> AppResult<Value> {
    let report =
        import::import_novel_txt(Path::new(file), title, translate_titles, translate_locale)
            .await?;
    Ok(serde_json::to_value(report)?)
}

pub async fn import_novel_epub(
    file: &str,
    title: &str,
    translate_titles: bool,
    translate_locale: &str,
) -> AppResult<Value> {
    let report =
        import::import_novel_epub(Path::new(file), title, translate_titles, translate_locale)
            .await?;
    Ok(serde_json::to_value(report)?)
}

pub async fn import_distill(
    root: &str,
    from: u64,
    to: u64,
    apply: &str,
    resume: bool,
    job_id: Option<&str>,
    instruction: &str,
) -> AppResult<Value> {
    let mode = ApplyMode::parse(apply)?;
    let report = import::distill_range(
        Path::new(root),
        from as usize,
        to as usize,
        mode,
        resume,
        job_id,
        instruction,
    )
    .await?;
    Ok(serde_json::to_value(report)?)
}

pub fn import_apply_pending(root: &str, job_id: &str) -> AppResult<Value> {
    import::apply_pending_job(Path::new(root), job_id)
}

pub async fn tropes_scan(
    root: &str,
    from: u64,
    to: u64,
    cancel: Arc<AtomicBool>,
    on_progress: impl FnMut(Value),
) -> AppResult<Value> {
    let report = import::tropes_scan_range(
        Path::new(root),
        from as usize,
        to as usize,
        cancel,
        on_progress,
    )
    .await?;
    Ok(serde_json::to_value(report)?)
}

pub async fn rebuild_structure_from_prose(
    root: &str,
    from: u64,
    to: u64,
    cancel: Arc<AtomicBool>,
    on_progress: impl FnMut(Value),
) -> AppResult<Value> {
    let report = import::rebuild_structure_from_prose(
        Path::new(root),
        from as usize,
        to as usize,
        cancel,
        on_progress,
    )
    .await?;
    Ok(serde_json::to_value(report)?)
}

pub fn kb_registry_list() -> AppResult<Value> {
    crate::kb::registry_list_json()
}

pub fn kb_universal_open() -> AppResult<Value> {
    let opened = crate::kb::ensure_universal()?;
    let mut s = settings::load_settings()?;
    s.touch_recent_knowledge_base(
        opened.root.to_string_lossy().as_ref(),
        &opened.project.title,
    );
    let _ = settings::save_settings(&s);
    Ok(project::project_to_value(&opened.root, &opened.project))
}

pub fn kb_sync(root: &str) -> AppResult<Value> {
    crate::kb::sync_to_universal(Path::new(root))
}

pub fn kb_sync_all() -> AppResult<Value> {
    crate::kb::sync_all()
}

pub async fn kb_universal_rebuild_rag() -> AppResult<Value> {
    let uni = crate::kb::ensure_universal()?;
    let s = settings::load_settings()?;
    let client = LmStudioClient::new();
    let count = crate::rag::rebuild_index(&client, &s, &uni.root).await?;
    Ok(json!({ "ok": true, "indexed": count, "root": uni.root.to_string_lossy() }))
}

pub fn kb_migrate(root: &str, source_file: Option<&str>, sync: bool) -> AppResult<Value> {
    crate::kb::migrate_root(Path::new(root), source_file, sync)
}

pub fn pick_file(title: Option<&str>, extensions: Option<Vec<String>>) -> AppResult<Value> {
    if crate::paths::is_mobile() {
        return Err(AppError::t("errors.mobileNoDesktopFileDialog"));
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = (title, extensions);
        return Err(AppError::t("errors.platformNoFileDialog"));
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let mut dlg = rfd::FileDialog::new().set_title(title.unwrap_or("选择文件"));
        if let Some(exts) = extensions {
            if !exts.is_empty() {
                let owned: Vec<String> = exts;
                let refs: Vec<&str> = owned.iter().map(|s| s.as_str()).collect();
                dlg = dlg.add_filter("files", &refs);
            }
        }
        let file = dlg
            .pick_file()
            .ok_or_else(|| AppError::t("errors.pickCancelled"))?;
        Ok(json!({ "ok": true, "path": file.to_string_lossy() }))
    }
}

pub fn stats_get(root: &str) -> AppResult<Value> {
    let stats = project::load_stats(Path::new(root))?;
    Ok(json!({ "ok": true, "stats": stats }))
}

pub fn stats_set_goal(root: &str, goal_chars: u64) -> AppResult<Value> {
    let stats = project::set_stats_goal(Path::new(root), goal_chars)?;
    Ok(json!({ "ok": true, "stats": stats }))
}

pub fn chapter_push_history(root: &str, chapter_id: &str, content: &str) -> AppResult<Value> {
    project::push_chapter_history(Path::new(root), chapter_id, content)?;
    Ok(json!({ "ok": true }))
}

pub async fn chapter_translate(
    root: &str,
    chapter_id: &str,
    locale: &str,
    selection: &str,
) -> AppResult<Value> {
    writing::translate::chapter_translate_json(root, chapter_id, locale, selection).await
}

pub async fn rag_rebuild(root: &str) -> AppResult<Value> {
    let s = settings::load_settings()?;
    let client = LmStudioClient::new();
    let count = crate::rag::rebuild_index(&client, &s, Path::new(root)).await?;
    Ok(json!({ "ok": true, "indexed": count }))
}

pub fn pick_directory() -> AppResult<Value> {
    if crate::paths::is_mobile() {
        return Err(AppError::t("errors.mobileNoArbitraryPath"));
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        return Err(AppError::t("errors.platformNoDirDialog"));
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let folder = rfd::FileDialog::new()
            .set_title("选择作品目录")
            .pick_folder()
            .ok_or_else(|| AppError::t("errors.pickCancelled"))?;
        Ok(json!({ "ok": true, "path": folder.to_string_lossy() }))
    }
}

/// 选择要批量扫描导入的父目录
pub fn pick_import_directory() -> AppResult<Value> {
    if crate::paths::is_mobile() {
        return Err(AppError::t("errors.mobileNoBatchImportShort"));
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        return Err(AppError::t("errors.platformNoDirDialog"));
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let folder = rfd::FileDialog::new()
            .set_title("选择含有多个作品的目录")
            .pick_folder()
            .ok_or_else(|| AppError::t("errors.pickCancelled"))?;
        Ok(json!({ "ok": true, "path": folder.to_string_lossy() }))
    }
}

pub fn project_export_backup(root: &str) -> AppResult<Value> {
    crate::project::backup::export_project_zip(Path::new(root))
}

pub fn project_import_backup_base64(data_b64: &str, title: Option<&str>) -> AppResult<Value> {
    let imported = crate::project::backup::import_project_zip_base64(data_b64, title)?;
    if let Some(root) = imported.get("root").and_then(|v| v.as_str()) {
        if let Some(project) = imported.get("project") {
            let title = project
                .get("title")
                .and_then(|t| t.as_str())
                .unwrap_or("导入作品");
            let mut s = settings::load_settings()?;
            s.touch_recent_project(root, title);
            let _ = settings::save_settings(&s);
        }
    }
    Ok(imported)
}

pub fn export_file_read_base64(path: &str) -> AppResult<Value> {
    crate::project::backup::read_export_file_base64(path)
}

pub fn platform_info() -> AppResult<Value> {
    Ok(json!({
        "ok": true,
        "os": std::env::consts::OS,
        "mobile": crate::paths::is_mobile(),
        "novels_dir": crate::paths::novels_dir()?.to_string_lossy(),
        "app_data_dir": crate::paths::app_data_dir()?.to_string_lossy(),
    }))
}

pub async fn dispatch_rpc(req: Value) -> AppResult<Value> {
    let cmd = req
        .get("cmd")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::t("errors.missingCmd"))?;

    match cmd {
        "ping" => Ok(json!({ "ok": true, "message": "pong" })),
        "settings_get" => settings_get(),
        "settings_save" => {
            let settings: AppSettings = serde_json::from_value(
                req.get("settings")
                    .cloned()
                    .ok_or_else(|| AppError::t("errors.missingSettings"))?,
            )?;
            settings_save(settings)
        }
        "llm_health" => llm_health().await,
        "llm_list_models" => llm_list_models().await,
        "llm_chat" => {
            let messages: Vec<ChatMessage> = serde_json::from_value(
                req.get("messages")
                    .cloned()
                    .ok_or_else(|| AppError::t("errors.missingMessages"))?,
            )?;
            let options: ChatOptions = req
                .get("options")
                .cloned()
                .map(serde_json::from_value)
                .transpose()?
                .unwrap_or_default();
            llm_chat(messages, options).await
        }
        "writing_run" => {
            let writing_req: WritingRequest = serde_json::from_value(
                req.get("request")
                    .cloned()
                    .ok_or_else(|| AppError::t("errors.missingRequest"))?,
            )?;
            writing_run_blocking(writing_req, "cli-rpc", |_| {}).await
        }
        "project_create" => {
            let root = req_str(&req, "root")?;
            let title = req
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("未命名");
            project_create(root, title)
        }
        "project_create_in_novels" => {
            let title = req
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("未命名小说");
            project_create_in_novels(title)
        }
        "novels_dir_info" => novels_dir_info(),
        "novels_list_projects" => novels_list_projects(),
        "work_catalog_ensure" => {
            let force = req.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
            work_catalog_ensure(force)
        }
        "novels_search" => {
            let query = req.get("query").and_then(|v| v.as_str()).unwrap_or("");
            let mode = req.get("mode").and_then(|v| v.as_str()).unwrap_or("local");
            novels_search(query, mode).await
        }
        "project_open" | "project_get" => {
            let root = req_str(&req, "root")?;
            if cmd == "project_open" {
                project_open(root)
            } else {
                project_get(root)
            }
        }
        "project_forget_recent" => project_forget_recent(req_str(&req, "root")?),
        "recent_projects_prune_stale" => recent_projects_prune_stale(),
        "project_import_directory" => {
            let root = req_str(&req, "root")?;
            let max_depth = req
                .get("max_depth")
                .and_then(|v| v.as_u64())
                .map(|n| n as u32);
            project_import_directory(root, max_depth)
        }
        "project_delete" => {
            let purge = req.get("purge").and_then(|v| v.as_bool()).unwrap_or(false);
            project_delete(req_str(&req, "root")?, purge)
        }
        "project_forget_all_novels" => {
            let purge = req.get("purge").and_then(|v| v.as_bool()).unwrap_or(false);
            project_forget_all_novels(purge)
        }
        "project_save_meta" => {
            let root = req_str(&req, "root")?;
            let project: project::NovelProject = serde_json::from_value(
                req.get("project")
                    .cloned()
                    .ok_or_else(|| AppError::t("errors.missingProject"))?,
            )?;
            project_save_meta(root, project)
        }
        "project_suggest_title" => project_suggest_title(req_str(&req, "root")?).await,
        "project_content_substance" => project_content_substance(req_str(&req, "root")?),
        "project_apply_title" => {
            let rename_folder = req
                .get("rename_folder")
                .or_else(|| req.get("renameFolder"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            project_apply_title(
                req_str(&req, "root")?,
                req_str(&req, "title")?,
                rename_folder,
            )
        }
        "chapter_read" => chapter_read(req_str(&req, "root")?, req_str(&req, "chapter_id")?),
        "chapters_peek_batch" => {
            let root = req_str(&req, "root")?;
            let ids: Vec<String> = req
                .get("chapter_ids")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            chapters_peek_batch(root, &ids)
        }
        "chapter_io_debug_stats" => Ok(chapter_io_debug_stats()),
        "chapter_io_debug_reset" => {
            chapter_io_debug_reset();
            Ok(json!({ "ok": true }))
        }
        "chapter_write" => {
            let content = req_str(&req, "content")?;
            let blocks = req.get("blocks");
            chapter_write(
                req_str(&req, "root")?,
                req_str(&req, "chapter_id")?,
                content,
                blocks,
            )
        }
        "chapters_search" => {
            let limit = req
                .get("limit")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            chapters_search(req_str(&req, "root")?, req_str(&req, "query")?, limit)
        }
        "chapter_history_list" => {
            chapter_history_list(req_str(&req, "root")?, req_str(&req, "chapter_id")?)
        }
        "chapter_history_read" => chapter_history_read(
            req_str(&req, "root")?,
            req_str(&req, "chapter_id")?,
            req_str(&req, "name")?,
        ),
        "chapter_history_restore" => chapter_history_restore(
            req_str(&req, "root")?,
            req_str(&req, "chapter_id")?,
            req_str(&req, "name")?,
        ),
        "chapter_history_clear" => {
            chapter_history_clear(req_str(&req, "root")?, req_str(&req, "chapter_id")?)
        }
        "chapter_create" => {
            let title = req_str(&req, "title")?;
            let summary = req.get("summary").and_then(|v| v.as_str()).unwrap_or("");
            chapter_create(req_str(&req, "root")?, title, summary)
        }
        "chapter_delete" => chapter_delete(req_str(&req, "root")?, req_str(&req, "chapter_id")?),
        "chapter_update_meta" => {
            let mut patch = project::ChapterMetaPatch::default();
            patch.title = req
                .get("title")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            patch.summary = req
                .get("summary")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            patch.status = req
                .get("status")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            if let Some(p) = req.get("patch") {
                patch = serde_json::from_value(p.clone())?;
            } else {
                // 兼容扁平字段
                if req.get("focus_arc_ids").is_some() {
                    patch.focus_arc_ids = serde_json::from_value(req["focus_arc_ids"].clone()).ok();
                }
                if req.get("must_do").is_some() {
                    patch.must_do = req
                        .get("must_do")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                }
                if req.get("must_not").is_some() {
                    patch.must_not = req
                        .get("must_not")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                }
                if req.get("pov_lore_id").is_some() {
                    patch.pov_lore_id = req
                        .get("pov_lore_id")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                }
                if req.get("beats").is_some() {
                    patch.beats = serde_json::from_value(req["beats"].clone()).ok();
                }
                if req.get("reader_knows").is_some() {
                    patch.reader_knows = req
                        .get("reader_knows")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                }
                if req.get("character_knows").is_some() {
                    patch.character_knows = req
                        .get("character_knows")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                }
                if req.get("trope_ids").is_some() {
                    patch.trope_ids = serde_json::from_value(req["trope_ids"].clone()).ok();
                }
            }
            chapter_update_meta(req_str(&req, "root")?, req_str(&req, "chapter_id")?, patch)
        }
        "story_plot_get" => story_plot_get(req_str(&req, "root")?),
        "story_plot_save" => {
            let plot = serde_json::from_value(
                req.get("plot")
                    .cloned()
                    .ok_or_else(|| AppError::t("errors.missingPlot"))?,
            )?;
            story_plot_save(req_str(&req, "root")?, plot)
        }
        "story_timeline_get" => story_timeline_get(req_str(&req, "root")?),
        "story_timeline_save" => {
            let timeline = serde_json::from_value(
                req.get("timeline")
                    .cloned()
                    .ok_or_else(|| AppError::t("errors.missingTimeline"))?,
            )?;
            story_timeline_save(req_str(&req, "root")?, timeline)
        }
        "story_relations_get" => story_relations_get(req_str(&req, "root")?),
        "story_relations_save" => {
            let relations = serde_json::from_value(
                req.get("relations")
                    .cloned()
                    .ok_or_else(|| AppError::t("errors.missingRelations"))?,
            )?;
            story_relations_save(req_str(&req, "root")?, relations)
        }
        "story_canon_get" => story_canon_get(req_str(&req, "root")?),
        "story_canon_save" => {
            let canon = serde_json::from_value(
                req.get("canon")
                    .cloned()
                    .ok_or_else(|| AppError::t("errors.missingCanon"))?,
            )?;
            story_canon_save(req_str(&req, "root")?, canon)
        }
        "story_apply_patch" => {
            let patch = req
                .get("patch")
                .cloned()
                .ok_or_else(|| AppError::t("errors.missingPatch"))?;
            story_apply_patch(req_str(&req, "root")?, patch)
        }
        "story_dashboard" => story_dashboard(req_str(&req, "root")?),
        "story_storyboard_get" => story_storyboard_get(req_str(&req, "root")?),
        "story_storyboard_save" => {
            let storyboard = serde_json::from_value(
                req.get("storyboard")
                    .cloned()
                    .ok_or_else(|| AppError::t("errors.missingStoryboard"))?,
            )?;
            story_storyboard_save(req_str(&req, "root")?, storyboard)
        }
        "chat_session_get" => {
            let mode = req_str(&req, "mode")?;
            let root = req.get("root").and_then(|v| v.as_str());
            chat_session_get(mode, root)
        }
        "chat_session_save" => {
            let mode = req_str(&req, "mode")?;
            let root = req.get("root").and_then(|v| v.as_str());
            let session = serde_json::from_value(
                req.get("session")
                    .cloned()
                    .ok_or_else(|| AppError::t("errors.missingSession"))?,
            )?;
            chat_session_save(mode, root, session)
        }
        "lore_list" => lore_list(req_str(&req, "root")?),
        "lore_list_scoped" => {
            let lite = req.get("lite").and_then(|v| v.as_bool()).unwrap_or(false);
            lore_list_scoped(req_str(&req, "root")?, lite)
        }
        "character_roster_ensure" => character_roster_ensure(),
        "trope_library_ensure" => {
            let maintain = req.get("maintain").and_then(|v| v.as_bool());
            trope_library_ensure(maintain)
        }
        "trope_library_list" => trope_library_list(),
        "trope_summary_status" => {
            let mut roots: Vec<String> = req
                .get("roots")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            if roots.is_empty() {
                if let Ok(one) = req_str(&req, "root") {
                    if !one.is_empty() {
                        roots.push(one.to_string());
                    }
                }
            }
            trope_summary_status(roots)
        }
        "project_ensure_characters_link" => project_ensure_characters_link(req_str(&req, "root")?),
        "lore_upsert" => {
            let entry: LoreEntry = serde_json::from_value(
                req.get("entry")
                    .cloned()
                    .ok_or_else(|| AppError::t("errors.missingEntry"))?,
            )?;
            lore_upsert(req_str(&req, "root")?, entry)
        }
        "memory_get" => memory_get(req_str(&req, "root")?),
        "memory_upsert_block_note" => memory_upsert_block_note(
            req_str(&req, "root")?,
            req_str(&req, "chapter_id")?,
            req_str(&req, "block_key")?,
            req_str(&req, "summary")?,
        ),
        "memory_remove_block_note" => memory_remove_block_note(
            req_str(&req, "root")?,
            req_str(&req, "chapter_id")?,
            req_str(&req, "block_key")?,
        ),
        "memory_sync_chapter_snapshot" => memory_sync_chapter_snapshot(
            req_str(&req, "root")?,
            req_str(&req, "chapter_id")?,
            req.get("fallback").and_then(|v| v.as_str()).unwrap_or(""),
        ),
        "lore_delete" => lore_delete(req_str(&req, "root")?, req_str(&req, "lore_id")?),
        "export_txt" => export_txt(req_str(&req, "root")?, req_str(&req, "output")?),
        "export_markdown" => export_markdown(req_str(&req, "root")?, req_str(&req, "output")?),
        "export_docx" => export_docx(req_str(&req, "root")?, req_str(&req, "output")?),
        "export_epub" => export_epub(req_str(&req, "root")?, req_str(&req, "output")?),
        "export_pdf" => export_pdf(req_str(&req, "root")?, req_str(&req, "output")?),
        "import_txt" => {
            let title = req
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("未命名小说");
            let root = req.get("root").and_then(|v| v.as_str()).unwrap_or("");
            import_txt(root, req_str(&req, "file")?, title)
        }
        "import_novel_txt" => {
            let title = req.get("title").and_then(|v| v.as_str()).unwrap_or("");
            let translate = req
                .get("translate_titles")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let locale = req
                .get("translate_locale")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            import_novel_txt(req_str(&req, "file")?, title, translate, locale).await
        }
        "import_novel_epub" => {
            let title = req.get("title").and_then(|v| v.as_str()).unwrap_or("");
            let translate = req
                .get("translate_titles")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let locale = req
                .get("translate_locale")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            import_novel_epub(req_str(&req, "file")?, title, translate, locale).await
        }
        "import_distill" => {
            let from = req.get("from").and_then(|v| v.as_u64()).unwrap_or(1);
            let to = req.get("to").and_then(|v| v.as_u64()).unwrap_or(20);
            let apply = req.get("apply").and_then(|v| v.as_str()).unwrap_or("none");
            let resume = req.get("resume").and_then(|v| v.as_bool()).unwrap_or(false);
            let job_id = req.get("job_id").and_then(|v| v.as_str());
            let instruction = req
                .get("instruction")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            import_distill(
                req_str(&req, "root")?,
                from,
                to,
                apply,
                resume,
                job_id,
                instruction,
            )
            .await
        }
        "tropes_scan" => {
            let from = req.get("from").and_then(|v| v.as_u64()).unwrap_or(1);
            let to = req.get("to").and_then(|v| v.as_u64()).unwrap_or(0);
            tropes_scan(
                req_str(&req, "root")?,
                from,
                to,
                Arc::new(AtomicBool::new(false)),
                |p| {
                    eprintln!("[tropes scan] {p}");
                },
            )
            .await
        }
        "rebuild_structure_from_prose" => {
            let from = req.get("from").and_then(|v| v.as_u64()).unwrap_or(1);
            let to = req.get("to").and_then(|v| v.as_u64()).unwrap_or(0);
            rebuild_structure_from_prose(
                req_str(&req, "root")?,
                from,
                to,
                Arc::new(AtomicBool::new(false)),
                |p| {
                    eprintln!("[rebuild structure] {p}");
                },
            )
            .await
        }
        "import_apply_pending" => {
            import_apply_pending(req_str(&req, "root")?, req_str(&req, "job_id")?)
        }
        "kb_registry_list" => kb_registry_list(),
        "kb_universal_open" => kb_universal_open(),
        "kb_sync" => kb_sync(req_str(&req, "root")?),
        "kb_sync_all" => kb_sync_all(),
        "kb_universal_rebuild_rag" => kb_universal_rebuild_rag().await,
        "kb_migrate" => {
            let source = req.get("source_file").and_then(|v| v.as_str());
            let sync = req.get("sync").and_then(|v| v.as_bool()).unwrap_or(true);
            kb_migrate(req_str(&req, "root")?, source, sync)
        }
        "pick_file" => {
            let title = req.get("title").and_then(|v| v.as_str());
            let extensions = req.get("extensions").and_then(|v| v.as_array()).map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect::<Vec<_>>()
            });
            pick_file(title, extensions)
        }
        "stats_get" => stats_get(req_str(&req, "root")?),
        "stats_set_goal" => {
            let goal = req
                .get("goal_chars")
                .and_then(|v| v.as_u64())
                .unwrap_or(2000);
            stats_set_goal(req_str(&req, "root")?, goal)
        }
        "chapter_push_history" => chapter_push_history(
            req_str(&req, "root")?,
            req_str(&req, "chapter_id")?,
            req_str(&req, "content")?,
        ),
        "chapter_translate" => {
            let locale = req.get("locale").and_then(|v| v.as_str()).unwrap_or("");
            let selection = req.get("selection").and_then(|v| v.as_str()).unwrap_or("");
            chapter_translate(
                req_str(&req, "root")?,
                req_str(&req, "chapter_id")?,
                locale,
                selection,
            )
            .await
        }
        "rag_rebuild" => rag_rebuild(req_str(&req, "root")?).await,
        "gen_log_list" => {
            let limit = req.get("limit").and_then(|v| v.as_u64()).unwrap_or(50) as usize;
            genlog::list_as_json(limit)
        }
        "longform_run_chapter" => {
            let force = req.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
            let repair = req.get("repair").and_then(|v| v.as_bool()).unwrap_or(true);
            let dry_run = req
                .get("dry_run")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let max_p0_retries = req
                .get("max_p0_retries")
                .and_then(|v| v.as_u64())
                .unwrap_or(2) as usize;
            let out = longform_run_chapter(
                req_str(&req, "root")?,
                req_str(&req, "chapter_id")?,
                force,
                repair,
                dry_run,
                max_p0_retries,
                None,
            )
            .await?;
            Ok(serde_json::to_value(out)?)
        }
        "genlog_prune" => {
            let keep = req.get("keep").and_then(|v| v.as_u64()).map(|v| v as usize);
            let vacuum = req.get("vacuum").and_then(|v| v.as_bool());
            genlog_prune(keep, vacuum)
        }
        "project_gen_log_list" => {
            let root = req_str(&req, "root")?;
            let limit = req.get("limit").and_then(|v| v.as_u64()).unwrap_or(200) as usize;
            crate::project_genlog::list_as_json(Path::new(root), limit)
        }
        "usage_summary" => {
            let root = req.get("root").and_then(|v| v.as_str());
            usage_summary(root)
        }
        "usage_backfill_costs" => {
            let s = settings::load_settings()?;
            crate::usage::backfill_costs_from_genlog(&s)
        }
        "provider_balance" => {
            crate::llm::balance::fetch_provider_balance(&settings::load_settings()?).await
        }
        "image_generate" => {
            let request: crate::image::ImageGenerateRequest = serde_json::from_value(
                req.get("request")
                    .cloned()
                    .ok_or_else(|| AppError::t("errors.missingRequest"))?,
            )?;
            crate::image::generate(&settings::load_settings()?, request).await
        }
        "image_read_data_url" => {
            crate::image::read_data_url(req_str(&req, "root")?, req_str(&req, "rel")?)
        }
        other => Err(AppError::t_fmt("errors.unknownCmd", &[("cmd", other)])),
    }
}

fn req_str<'a>(req: &'a Value, key: &str) -> AppResult<&'a str> {
    req.get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::t_fmt("errors.missingField", &[("key", key)]))
}

/// 供 GUI 流式任务使用
pub async fn writing_run_stream(
    req: WritingRequest,
    cancel: Arc<AtomicBool>,
    on_delta: impl FnMut(&str),
    source: &str,
) -> AppResult<String> {
    let out = writing_run_stream_full(req, cancel, on_delta, source).await?;
    Ok(out.text)
}

/// 带元信息的流式写作（模型回退 / 复读截断标记）
pub async fn writing_run_stream_full(
    req: WritingRequest,
    cancel: Arc<AtomicBool>,
    on_delta: impl FnMut(&str),
    source: &str,
) -> AppResult<writing::WritingOutcome> {
    let s = settings::load_settings()?;
    let client = LmStudioClient::from_settings(&s);
    let out = writing::run_writing(&client, &s, &req, Some(cancel), on_delta).await?;
    Ok(log_and_enrich_outcome(&req, out, source, &s))
}

/// 长篇单章流水线：GUI / CLI / 基准共用。
#[allow(clippy::too_many_arguments)]
pub async fn longform_run_chapter(
    root: &str,
    chapter_id: &str,
    force: bool,
    repair: bool,
    dry_run: bool,
    max_p0_retries: usize,
    on_step: Option<Arc<dyn Fn(&str) + Send + Sync>>,
) -> AppResult<crate::longform::pipeline::ChapterRunOutcome> {
    let settings = settings::load_settings()?;
    let runner = crate::longform::pipeline::WritingTaskRunner::new(settings);
    let opts = crate::longform::pipeline::ChapterRunOptions {
        chapter_id: chapter_id.to_string(),
        force,
        repair,
        dry_run,
        max_p0_retries,
        on_step,
    };
    crate::longform::pipeline::run_chapter(&runner, Path::new(root), &opts).await
}

/// 裁剪生成履历，可选压缩 activity.sqlite。
pub fn genlog_prune(keep: Option<usize>, vacuum: Option<bool>) -> AppResult<Value> {
    let outcome = genlog::prune(
        keep.unwrap_or(genlog::DEFAULT_GENLOG_KEEP),
        vacuum.unwrap_or(true),
    )?;
    let mut value = serde_json::to_value(outcome)?;
    value["ok"] = json!(true);
    Ok(value)
}

pub fn usage_summary(project_root: Option<&str>) -> AppResult<Value> {
    crate::usage::summary_json(project_root)
}
