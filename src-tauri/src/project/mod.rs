//! 作品目录存储
//! 代码路径: kk_novel_ai/src-tauri/src/project/mod.rs
pub mod backup;
mod digest_sanitize;
mod trope_merge;
pub(crate) mod trope_styles;
mod trope_summary;
pub(crate) mod trope_tags;
pub mod work_catalog;

pub use digest_sanitize::{clamp_block_digest, sanitize_block_digest};
pub use trope_merge::{
    compact_similar_tropes, find_similar_trope, merge_trope_lore, remap_chapter_trope_ids,
    tropes_are_similar,
};
pub use trope_summary::{mark_trope_summary_dirty, stamp_trope_summary, trope_summary_status_list};

use crate::error::{AppError, AppResult};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneBeat {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub purpose: String,
    #[serde(default)]
    pub conflict: String,
    #[serde(default)]
    pub emotion: String,
    #[serde(default)]
    pub location: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChapterMeta {
    pub id: String,
    pub file: String,
    pub title: String,
    /// 导入时原文标题（翻译后 `title` 为译文）
    #[serde(default)]
    pub title_src: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default = "default_status")]
    pub status: String,
    #[serde(default)]
    pub pov_lore_id: Option<String>,
    #[serde(default)]
    pub focus_arc_ids: Vec<String>,
    #[serde(default)]
    pub must_do: String,
    #[serde(default)]
    pub must_not: String,
    #[serde(default)]
    pub reader_knows: String,
    #[serde(default)]
    pub character_knows: String,
    #[serde(default)]
    pub beats: Vec<SceneBeat>,
    /// 本章勾选的情节/喜好库条目 id（生成强制注入，不进普通 lore RAG）
    #[serde(default)]
    pub trope_ids: Vec<String>,
}
fn default_status() -> String {
    "draft".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeMeta {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub chapter_ids: Vec<String>,
    #[serde(default)]
    pub arc_goal: String,
    #[serde(default)]
    pub arc_summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ChapterMetaPatch {
    pub title: Option<String>,
    pub summary: Option<String>,
    pub status: Option<String>,
    /// Some("") 或空串表示清空 POV
    pub pov_lore_id: Option<String>,
    pub focus_arc_ids: Option<Vec<String>>,
    pub must_do: Option<String>,
    pub must_not: Option<String>,
    pub reader_knows: Option<String>,
    pub character_knows: Option<String>,
    pub beats: Option<Vec<SceneBeat>>,
    pub trope_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NovelProject {
    pub id: String,
    pub title: String,
    /// novel | knowledge_base | universal
    #[serde(default = "default_kind_novel")]
    pub kind: String,
    #[serde(default)]
    pub genre: String,
    #[serde(default)]
    pub style: String,
    /// 全书大纲（写作页按纲生成 / 大纲页共用）
    #[serde(default)]
    pub book_outline: String,
    /// 导入源 TXT 路径（知识库 / 写作导入）
    #[serde(default)]
    pub source_file: Option<String>,
    /// 导入时原文书名（翻译后 `title` 为译文）
    #[serde(default)]
    pub title_src: String,
    /// 写作作品挂接的知识库根路径；可用 "@universal" 表示通用库
    #[serde(default)]
    pub linked_kb_roots: Vec<String>,
    #[serde(default)]
    pub volumes: Vec<VolumeMeta>,
    #[serde(default)]
    pub chapters: Vec<ChapterMeta>,
    /// AI/本地整理的情节导图（与章纲分开；旧工程缺字段视为无）
    #[serde(default)]
    pub outline_mindmap: Option<OutlineMindMap>,
    pub created_at: String,
    pub updated_at: String,
    /// 上次成功全书情节/喜好扫描完成时间（RFC3339）；空=未总结
    #[serde(default)]
    pub trope_summary_at: Option<String>,
    /// 总结时各章 id+正文的 SHA-256
    #[serde(default)]
    pub trope_summary_fingerprint: Option<String>,
    /// 总结后正文已变，待重扫
    #[serde(default)]
    pub trope_summary_dirty: bool,
    /// 各章多小节已合并为整章一块；为 true 时打开跳过前端 migrate 全扫
    #[serde(default)]
    pub legacy_sections_collapsed: bool,
}

struct ProjectMetaCacheEntry {
    mtime: SystemTime,
    project: NovelProject,
}

static PROJECT_META_CACHE: Mutex<Option<HashMap<PathBuf, ProjectMetaCacheEntry>>> =
    Mutex::new(None);

fn project_cache_key(root: &Path) -> PathBuf {
    root.canonicalize().unwrap_or_else(|_| root.to_path_buf())
}

fn project_json_mtime(root: &Path) -> Option<SystemTime> {
    fs::metadata(project_json(root))
        .and_then(|m| m.modified())
        .ok()
}

/// 丢弃指定作品的元数据缓存（重命名文件夹前后必须调用）
pub fn invalidate_project_cache(root: &Path) {
    if let Ok(mut guard) = PROJECT_META_CACHE.lock() {
        if let Some(map) = guard.as_mut() {
            map.remove(&project_cache_key(root));
        }
    }
}

fn put_project_cache(root: &Path, project: &NovelProject) {
    let mtime = project_json_mtime(root).unwrap_or(SystemTime::UNIX_EPOCH);
    if let Ok(mut guard) = PROJECT_META_CACHE.lock() {
        let map = guard.get_or_insert_with(HashMap::new);
        map.insert(
            project_cache_key(root),
            ProjectMetaCacheEntry {
                mtime,
                project: project.clone(),
            },
        );
    }
}

fn get_cached_project(root: &Path) -> Option<NovelProject> {
    let mtime = project_json_mtime(root)?;
    let guard = PROJECT_META_CACHE.lock().ok()?;
    let map = guard.as_ref()?;
    let entry = map.get(&project_cache_key(root))?;
    if entry.mtime == mtime {
        Some(entry.project.clone())
    } else {
        None
    }
}

fn default_kind_novel() -> String {
    "novel".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OutlineMindNode {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub children: Vec<OutlineMindNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OutlineMindMap {
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub generated_at: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub root: OutlineMindNode,
}

pub fn is_knowledge_kind(kind: &str) -> bool {
    kind == "knowledge_base" || kind == "universal" || kind == "character_roster"
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MemoryStore {
    #[serde(default)]
    pub rolling_summary: String,
    #[serde(default)]
    pub chapter_snapshots: Vec<ChapterSnapshot>,
    /// 块级蒸馏笔记（续写写入后自动追加）
    #[serde(default)]
    pub block_notes: Vec<BlockNote>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChapterSnapshot {
    pub chapter_id: String,
    pub summary: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockNote {
    pub id: String,
    pub chapter_id: String,
    pub block_key: String,
    pub summary: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LoreLink {
    pub target_id: String,
    #[serde(default)]
    pub relation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LoreSource {
    pub kb_id: String,
    #[serde(default)]
    pub kb_title: String,
    #[serde(default)]
    pub local_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoreEntry {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub links: Vec<LoreLink>,
    #[serde(default)]
    pub attrs: std::collections::BTreeMap<String, String>,
    /// 通用库溯源（跨书不自动合并）
    #[serde(default)]
    pub sources: Vec<LoreSource>,
    /// 唯一性：同名角色跨本篇/全局只保留一条（本篇覆盖全局）；可改
    #[serde(default)]
    pub unique: bool,
    pub updated_at: String,
}

impl LoreEntry {
    /// 是否按唯一角色合并（字段或 attrs.unique=true/1）
    pub fn is_unique(&self) -> bool {
        if self.unique {
            return true;
        }
        self.attrs
            .get("unique")
            .map(|v| {
                let t = v.trim().to_lowercase();
                t == "true" || t == "1" || t == "yes"
            })
            .unwrap_or(false)
    }
    /// 唯一键：规范化标题（去掉挂接库前缀 `[书名]`）
    pub fn unique_key(&self) -> Option<String> {
        if !self.is_unique() {
            return None;
        }
        Some(normalize_lore_title(&self.title))
    }
}
pub fn normalize_lore_title(title: &str) -> String {
    let t = title.trim();
    let stripped = if t.starts_with('[') {
        if let Some(end) = t.find(']') {
            t[end + 1..].trim()
        } else {
            t
        }
    } else {
        t
    };
    stripped.to_lowercase()
}

/// 合并 lore：带 unique 的同名只留优先级更高的一条；`entries` 须已按优先级从高到低排列。
pub fn coalesce_unique_lore(entries: Vec<LoreEntry>) -> Vec<LoreEntry> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for e in entries {
        if let Some(key) = e.unique_key() {
            if !seen.insert(key) {
                continue;
            }
        }
        out.push(e);
    }
    out
}

#[derive(Debug, Clone)]
pub struct OpenedProject {
    pub root: PathBuf,
    pub project: NovelProject,
}
fn now() -> String {
    Utc::now().to_rfc3339()
}
pub(crate) fn project_json(root: &Path) -> PathBuf {
    root.join("project.json")
}
fn memory_json(root: &Path) -> PathBuf {
    root.join("memory.json")
}
fn chapters_dir(root: &Path) -> PathBuf {
    root.join("chapters")
}

fn beat_progress_dir(root: &Path) -> PathBuf {
    chapters_dir(root).join(".progress")
}

fn beat_progress_path(root: &Path, chapter_id: &str) -> PathBuf {
    beat_progress_dir(root).join(format!("{chapter_id}.json"))
}

/// 章节节拍写作进度（sidecar，与 SceneBeat 定义分离）
/// 路径: chapters/.progress/{chapter_id}.json
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ChapterBeatProgress {
    #[serde(default)]
    pub current_beat_id: String,
    /// beat_id -> pending | in_progress | completed | skipped
    #[serde(default)]
    pub beats: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub updated_at: String,
}

pub fn load_beat_progress(root: &Path, chapter_id: &str) -> AppResult<ChapterBeatProgress> {
    if use_work_db(root) {
        if let Some(v) = crate::storage::work_store::load_beat_progress(root, chapter_id) {
            return Ok(serde_json::from_value(v).unwrap_or_default());
        }
        return Ok(ChapterBeatProgress::default());
    }
    let path = beat_progress_path(root, chapter_id);
    if !path.exists() {
        return Ok(ChapterBeatProgress::default());
    }
    let text = fs::read_to_string(&path)?;
    Ok(serde_json::from_str(&text).unwrap_or_default())
}

pub fn save_beat_progress(
    root: &Path,
    chapter_id: &str,
    progress: &ChapterBeatProgress,
) -> AppResult<()> {
    let mut p = progress.clone();
    p.updated_at = now();
    if use_work_db(root) || crate::storage::is_storage_migrated() {
        let v = serde_json::to_value(&p)?;
        return crate::storage::work_store::save_beat_progress(root, chapter_id, &v);
    }
    fs::create_dir_all(beat_progress_dir(root))?;
    fs::write(
        beat_progress_path(root, chapter_id),
        serde_json::to_string_pretty(&p)?,
    )?;
    Ok(())
}

pub fn reset_beat_progress(root: &Path, chapter_id: &str) -> AppResult<()> {
    if use_work_db(root) || crate::storage::is_storage_migrated() {
        let v = serde_json::to_value(ChapterBeatProgress::default())?;
        return crate::storage::work_store::save_beat_progress(root, chapter_id, &v);
    }
    let path = beat_progress_path(root, chapter_id);
    if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(())
}

/// 查找章节所属卷（首个包含该 chapter_id 的卷）
pub fn volume_for_chapter<'a>(
    project: &'a NovelProject,
    chapter_id: &str,
) -> Option<&'a VolumeMeta> {
    project
        .volumes
        .iter()
        .find(|v| v.chapter_ids.iter().any(|id| id == chapter_id))
}
fn lore_dir(root: &Path) -> PathBuf {
    root.join("lore")
}

pub fn create_project(root: &Path, title: &str) -> AppResult<OpenedProject> {
    if crate::storage::is_project_root(root) {
        return Err(AppError::t("errors.dirAlreadyHasProject"));
    }
    fs::create_dir_all(root)?;
    let chapter_id = Uuid::new_v4().to_string();
    let file = "0001-第一章.md".to_string();
    let seed = format!("# 第一章\n\n");
    let project = NovelProject {
        id: Uuid::new_v4().to_string(),
        title: title.to_string(),
        kind: "novel".into(),
        genre: String::new(),
        style: "文笔流畅，节奏紧凑，避免流水账。禁止「不是…是…」「并非…而是…」式否定对照修辞，感官与判断直接写。".into(),
        book_outline: String::new(),
        source_file: None,
        title_src: String::new(),
        linked_kb_roots: vec![crate::kb::CHARACTERS_MARKER.to_string()],
        volumes: vec![VolumeMeta {
            id: Uuid::new_v4().to_string(),
            title: "第一卷".into(),
            chapter_ids: vec![chapter_id.clone()],
            arc_goal: String::new(),
            arc_summary: String::new(),
        }],
        chapters: vec![ChapterMeta {
            id: chapter_id.clone(),
            file: file.clone(),
            title: "第一章".into(),
            title_src: String::new(),
            summary: String::new(),
            status: "draft".into(),
            pov_lore_id: None,
            focus_arc_ids: vec![],
            must_do: String::new(),
            must_not: String::new(),
            reader_knows: String::new(),
            character_knows: String::new(),
            beats: vec![],
            trope_ids: vec![],
        }],
        outline_mindmap: None,
        created_at: now(),
        updated_at: now(),
        trope_summary_at: None,
        trope_summary_fingerprint: None,
        trope_summary_dirty: false,
        legacy_sections_collapsed: true,
    };
    let _ = crate::kb::ensure_character_roster();
    if crate::storage::is_storage_migrated() {
        crate::storage::work_store::save_full_project(root, &project, &[(chapter_id, seed)])?;
        let _ = crate::storage::work_store::save_memory(root, &MemoryStore::default());
    } else {
        fs::create_dir_all(chapters_dir(root))?;
        fs::create_dir_all(lore_dir(root).join("characters"))?;
        fs::create_dir_all(lore_dir(root).join("world"))?;
        fs::create_dir_all(lore_dir(root).join("tropes"))?;
        fs::create_dir_all(lore_dir(root).join("kinks"))?;
        save_project_meta(root, &project)?;
        fs::write(chapters_dir(root).join(&file), seed)?;
        fs::write(
            memory_json(root),
            serde_json::to_string_pretty(&MemoryStore::default())?,
        )?;
    }
    put_project_cache(root, &project);
    Ok(OpenedProject {
        root: root.to_path_buf(),
        project,
    })
}

/// 创建空知识库（无写作种子章；导入时会 replace_all_chapters）
pub fn create_knowledge_base(
    root: &Path,
    title: &str,
    source_file: Option<&str>,
) -> AppResult<OpenedProject> {
    if crate::storage::is_project_root(root) {
        return Err(AppError::t("errors.dirAlreadyHasProjectOrKb"));
    }
    let project = NovelProject {
        id: Uuid::new_v4().to_string(),
        title: title.to_string(),
        kind: "knowledge_base".into(),
        genre: String::new(),
        style: String::new(),
        book_outline: String::new(),
        source_file: source_file.map(|s| s.to_string()),
        title_src: String::new(),
        linked_kb_roots: vec![],
        volumes: vec![VolumeMeta {
            id: Uuid::new_v4().to_string(),
            title: "语料".into(),
            chapter_ids: vec![],
            arc_goal: String::new(),
            arc_summary: String::new(),
        }],
        chapters: vec![],
        outline_mindmap: None,
        created_at: now(),
        updated_at: now(),
        trope_summary_at: None,
        trope_summary_fingerprint: None,
        trope_summary_dirty: false,
        legacy_sections_collapsed: true,
    };
    if crate::storage::is_storage_migrated() {
        fs::create_dir_all(root)?;
        crate::storage::work_store::save_full_project(root, &project, &[])?;
        let _ = crate::storage::work_store::save_memory(root, &MemoryStore::default());
    } else {
        fs::create_dir_all(chapters_dir(root))?;
        fs::create_dir_all(lore_dir(root).join("characters"))?;
        fs::create_dir_all(lore_dir(root).join("world"))?;
        fs::create_dir_all(lore_dir(root).join("tropes"))?;
        fs::create_dir_all(lore_dir(root).join("kinks"))?;
        fs::create_dir_all(root.join("story"))?;
        save_project_meta(root, &project)?;
        fs::write(
            memory_json(root),
            serde_json::to_string_pretty(&MemoryStore::default())?,
        )?;
    }
    put_project_cache(root, &project);
    Ok(OpenedProject {
        root: root.to_path_buf(),
        project,
    })
}

/// 将已有目录标记为知识库并写回 source
pub fn migrate_to_knowledge_base(
    root: &Path,
    source_file: Option<&str>,
) -> AppResult<OpenedProject> {
    let mut opened = open_project(root)?;
    opened.project.kind = "knowledge_base".into();
    if let Some(s) = source_file {
        opened.project.source_file = Some(s.to_string());
    }
    opened.project.updated_at = now();
    save_project_meta(root, &opened.project)?;
    Ok(opened)
}

fn folder_title(root: &Path) -> String {
    root.file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "未命名小说".into())
}

fn blank_chapter_meta(file: &str, title: &str) -> ChapterMeta {
    ChapterMeta {
        id: Uuid::new_v4().to_string(),
        file: file.to_string(),
        title: title.to_string(),
        title_src: String::new(),
        summary: String::new(),
        status: "draft".into(),
        pov_lore_id: None,
        focus_arc_ids: vec![],
        must_do: String::new(),
        must_not: String::new(),
        reader_knows: String::new(),
        character_knows: String::new(),
        beats: vec![],
        trope_ids: vec![],
    }
}

/// 空 `project.json` 从目录名 + chapters 正文文件拼回一份元数据（避免 serde EOF 弹窗）
fn recover_empty_project(root: &Path) -> NovelProject {
    let mut chapters: Vec<ChapterMeta> = Vec::new();
    if let Ok(rd) = fs::read_dir(chapters_dir(root)) {
        let mut files: Vec<String> = rd
            .flatten()
            .filter(|e| e.path().is_file())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| {
                !n.starts_with('.')
                    && (n.ends_with(".md") || n.ends_with(".txt") || n.ends_with(".markdown"))
            })
            .collect();
        files.sort();
        for file in files {
            let stem = file.rsplit_once('.').map(|(s, _)| s).unwrap_or(&file);
            let title = stem
                .split_once('-')
                .map(|(_, rest)| rest.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or(stem)
                .to_string();
            chapters.push(blank_chapter_meta(&file, &title));
        }
    }
    let chapter_ids: Vec<String> = chapters.iter().map(|c| c.id.clone()).collect();
    let volumes = if chapter_ids.is_empty() {
        vec![]
    } else {
        vec![VolumeMeta {
            id: Uuid::new_v4().to_string(),
            title: "第一卷".into(),
            chapter_ids,
            arc_goal: String::new(),
            arc_summary: String::new(),
        }]
    };
    NovelProject {
        id: Uuid::new_v4().to_string(),
        title: folder_title(root),
        kind: "novel".into(),
        genre: String::new(),
        style: String::new(),
        book_outline: String::new(),
        source_file: None,
        title_src: String::new(),
        linked_kb_roots: vec![],
        volumes,
        chapters,
        outline_mindmap: None,
        created_at: now(),
        updated_at: now(),
        trope_summary_at: None,
        trope_summary_fingerprint: None,
        trope_summary_dirty: false,
        legacy_sections_collapsed: false,
    }
}

fn roots_equal(a: &Path, b: &Path) -> bool {
    a == b
        || a.canonicalize()
            .ok()
            .zip(b.canonicalize().ok())
            .map(|(x, y)| x == y)
            .unwrap_or(false)
}

fn use_characters_db(root: &Path) -> bool {
    crate::storage::is_storage_migrated()
        && crate::paths::character_roster_dir()
            .map(|p| roots_equal(root, &p))
            .unwrap_or(false)
}

fn use_kb_db(root: &Path) -> bool {
    crate::storage::is_storage_migrated()
        && crate::paths::universal_kb_dir()
            .map(|p| roots_equal(root, &p))
            .unwrap_or(false)
}

fn use_work_db(root: &Path) -> bool {
    crate::storage::work_db_exists(root)
}

/// 始终从磁盘 project.json 读取（迁移引擎用）
pub fn open_project_fs(root: &Path) -> AppResult<OpenedProject> {
    let path = project_json(root);
    if !path.exists() {
        return Err(AppError::t_fmt(
            "errors.projectJsonMissing",
            &[("path", &path.display().to_string())],
        ));
    }
    let text = fs::read_to_string(&path)?;
    let project: NovelProject = if crate::error::json_is_blank(&text) {
        let recovered = recover_empty_project(root);
        let _ = fs::write(
            project_json(root),
            serde_json::to_string_pretty(&recovered)?,
        );
        recovered
    } else {
        crate::error::parse_json_at(&text, &path)?
    };
    Ok(OpenedProject {
        root: root.to_path_buf(),
        project,
    })
}

pub fn open_project(root: &Path) -> AppResult<OpenedProject> {
    // 缓存命中也必须仍是作品根；否则 AI 重命名后可能用旧路径「复活」空目录
    if let Some(project) = get_cached_project(root) {
        if crate::storage::is_project_root(root) {
            return Ok(OpenedProject {
                root: root.to_path_buf(),
                project,
            });
        }
        invalidate_project_cache(root);
    }
    if !root.exists() {
        return Err(AppError::t_fmt(
            "errors.projectRootMissing",
            &[("path", &root.display().to_string())],
        ));
    }
    if use_characters_db(root) {
        if let Some(project) = crate::storage::characters_store::load_meta()? {
            put_project_cache(root, &project);
            return Ok(OpenedProject {
                root: root.to_path_buf(),
                project,
            });
        }
    }
    if use_kb_db(root) {
        if let Some(project) = crate::storage::kb_store::load_meta()? {
            put_project_cache(root, &project);
            return Ok(OpenedProject {
                root: root.to_path_buf(),
                project,
            });
        }
    }
    if use_work_db(root) {
        let project = crate::storage::work_store::load_project(root)?;
        put_project_cache(root, &project);
        return Ok(OpenedProject {
            root: root.to_path_buf(),
            project,
        });
    }
    if !project_json(root).is_file() {
        return Err(AppError::t_fmt(
            "errors.projectRootInvalid",
            &[("path", &root.display().to_string())],
        ));
    }
    let opened = open_project_fs(root)?;
    if !memory_json(root).exists() {
        fs::write(
            memory_json(root),
            serde_json::to_string_pretty(&MemoryStore::default())?,
        )?;
    }
    fs::create_dir_all(chapters_dir(root))?;
    fs::create_dir_all(lore_dir(root))?;
    put_project_cache(root, &opened.project);
    Ok(opened)
}

fn should_skip_scan_dir(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | ".svn"
            | "node_modules"
            | "target"
            | "frontend-dist"
            | "dist"
            | "__pycache__"
            | ".cursor"
            | ".tmp-napcat-shots"
            | "ref"
            | "outputs"
            | "_library"
    ) || name.starts_with('.')
}

/// 在父目录下发现作品根（含自身与子目录中的 `project.json`）。
/// `max_depth=0` 只检查自身；`1` 检查子目录；建议导入用 `2`。
pub fn discover_project_roots(parent: &Path, max_depth: usize) -> AppResult<Vec<PathBuf>> {
    if !parent.exists() {
        return Err(AppError::t_fmt(
            "errors.dirMissing",
            &[("path", &parent.display().to_string())],
        ));
    }
    if !parent.is_dir() {
        return Err(AppError::t_fmt(
            "errors.notADirectory",
            &[("path", &parent.display().to_string())],
        ));
    }

    let mut found: Vec<PathBuf> = Vec::new();
    let mut seen = std::collections::HashSet::<PathBuf>::new();
    let mut queue: Vec<(PathBuf, usize)> = vec![(parent.to_path_buf(), 0)];

    while let Some((dir, depth)) = queue.pop() {
        let canonical = dir.canonicalize().unwrap_or_else(|_| dir.clone());
        if !seen.insert(canonical.clone()) {
            continue;
        }

        if crate::storage::is_project_root(&dir) {
            found.push(dir.clone());
            // 作品根内部不再往下扫，避免 chapters 等误命中
            continue;
        }

        if depth >= max_depth {
            continue;
        }

        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for ent in entries.flatten() {
            let path = ent.path();
            if !path.is_dir() {
                continue;
            }
            let name = ent.file_name().to_string_lossy().to_string();
            if should_skip_scan_dir(&name) {
                continue;
            }
            queue.push((path, depth + 1));
        }
    }

    found.sort_by(|a, b| {
        a.to_string_lossy()
            .to_lowercase()
            .cmp(&b.to_string_lossy().to_lowercase())
    });
    Ok(found)
}

pub fn save_project_meta(root: &Path, project: &NovelProject) -> AppResult<()> {
    let mut p = project.clone();
    p.updated_at = now();
    if use_characters_db(root) {
        crate::storage::characters_store::save_meta(&p)?;
    } else if use_kb_db(root) {
        crate::storage::kb_store::save_meta(&p)?;
    } else if use_work_db(root) || crate::storage::is_storage_migrated() {
        crate::storage::work_store::save_project_meta_only(root, &p)?;
    } else {
        fs::write(project_json(root), serde_json::to_string_pretty(&p)?)?;
    }
    put_project_cache(root, &p);
    Ok(())
}

pub fn read_chapter(root: &Path, chapter_id: &str) -> AppResult<(ChapterMeta, String)> {
    if use_work_db(root) {
        return crate::storage::work_store::read_chapter_content(root, chapter_id);
    }
    let opened = open_project(root)?;
    let meta = opened
        .project
        .chapters
        .iter()
        .find(|c| c.id == chapter_id)
        .cloned()
        .ok_or_else(|| AppError::t("errors.chapterMissing"))?;
    let path = chapters_dir(root).join(&meta.file);
    let content = if path.exists() {
        fs::read_to_string(path)?
    } else {
        String::new()
    };
    Ok((meta, content))
}

#[derive(Debug, Clone, Serialize)]
pub struct ChapterSearchHit {
    pub chapter_id: String,
    pub title: String,
    pub snippet: String,
}

fn escape_like(query: &str) -> String {
    query
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

fn snippet_around(content: &str, query: &str) -> String {
    let Some(byte_idx) = content.find(query) else {
        return content
            .chars()
            .take(160)
            .collect::<String>()
            .replace('\n', " ");
    };
    let before = content[..byte_idx].chars().count();
    let total = content.chars().count();
    let start = before.saturating_sub(50);
    let end = (before + query.chars().count() + 70).min(total);
    let mut out: String = content
        .chars()
        .skip(start)
        .take(end.saturating_sub(start))
        .collect();
    out = out.replace('\n', " ").trim().to_string();
    if start > 0 {
        out = format!("…{out}");
    }
    if end < total {
        out = format!("{out}…");
    }
    out
}

/// 全书章节正文 / 标题 / 章纲搜索（最多 50 条）。
pub fn search_chapters(root: &Path, query: &str, limit: usize) -> AppResult<Vec<ChapterSearchHit>> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(vec![]);
    }
    let limit = limit.clamp(1, 200) as i64;
    let pattern = format!("%{}%", escape_like(query));
    let conn = crate::storage::work_store::open_work_db(root)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, title, summary, content FROM chapters
             WHERE content LIKE ?1 ESCAPE '\\'
                OR title LIKE ?1 ESCAPE '\\'
                OR summary LIKE ?1 ESCAPE '\\'
             ORDER BY sort_order LIMIT ?2",
        )
        .map_err(|e| AppError::msg(format!("search chapters: {e}")))?;
    let rows = stmt
        .query_map(rusqlite::params![pattern, limit], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .map_err(|e| AppError::msg(format!("search chapters: {e}")))?;
    let mut out = Vec::new();
    for row in rows {
        let (chapter_id, title, summary, content) =
            row.map_err(|e| AppError::msg(format!("search chapters: {e}")))?;
        let snippet = if content.contains(query) {
            snippet_around(&content, query)
        } else if summary.contains(query) {
            snippet_around(&summary, query)
        } else {
            title.clone()
        };
        out.push(ChapterSearchHit {
            chapter_id,
            title,
            snippet,
        });
    }
    Ok(out)
}

pub fn write_chapter(root: &Path, chapter_id: &str, content: &str) -> AppResult<()> {
    let mut opened = open_project(root)?;
    let meta = opened
        .project
        .chapters
        .iter()
        .find(|c| c.id == chapter_id)
        .cloned()
        .ok_or_else(|| AppError::t("errors.chapterMissing"))?;
    let old = if use_work_db(root) {
        crate::storage::work_store::read_chapter_content(root, chapter_id)
            .map(|(_, c)| c)
            .unwrap_or_default()
    } else {
        let path = chapters_dir(root).join(&meta.file);
        if path.exists() {
            fs::read_to_string(&path).unwrap_or_default()
        } else {
            String::new()
        }
    };
    let old_chars = count_non_ws(&old);
    let new_chars = count_non_ws(content);
    if use_work_db(root) || crate::storage::is_storage_migrated() {
        if !use_work_db(root) {
            // 迁完后新建作品：先落库 meta
            crate::storage::work_store::save_full_project(root, &opened.project, &[])?;
        }
        crate::storage::work_store::write_chapter_content(root, chapter_id, content)?;
    } else {
        let path = chapters_dir(root).join(&meta.file);
        fs::write(&path, content)?;
    }
    opened.project.updated_at = now();
    if old != content {
        mark_trope_summary_dirty(&mut opened.project);
    }
    save_project_meta(root, &opened.project)?;
    if new_chars > old_chars {
        let _ = add_daily_chars(root, (new_chars - old_chars) as u64);
    }
    let _ = crate::project_genlog::record_chapter_save(
        root,
        chapter_id,
        &old,
        content,
        "chapter_write",
    );
    Ok(())
}

fn genblocks_dir(root: &Path) -> PathBuf {
    chapters_dir(root).join(".genblocks")
}

fn genblocks_path(root: &Path, chapter_id: &str) -> PathBuf {
    genblocks_dir(root).join(format!("{chapter_id}.json"))
}

/// 读章节 UI 分块 sidecar（可能不存在）
pub fn read_genblocks(root: &Path, chapter_id: &str) -> Option<serde_json::Value> {
    if use_work_db(root) {
        return crate::storage::work_store::load_genblocks(root, chapter_id);
    }
    let path = genblocks_path(root, chapter_id);
    if !path.exists() {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// 写章节 UI 分块 sidecar
pub fn write_genblocks(root: &Path, chapter_id: &str, blocks: &serde_json::Value) -> AppResult<()> {
    if use_work_db(root) || crate::storage::is_storage_migrated() {
        return crate::storage::work_store::save_genblocks(root, chapter_id, blocks);
    }
    let dir = genblocks_dir(root);
    fs::create_dir_all(&dir)?;
    let path = genblocks_path(root, chapter_id);
    fs::write(path, serde_json::to_string_pretty(blocks)?)?;
    Ok(())
}

pub fn delete_genblocks(root: &Path, chapter_id: &str) {
    let path = genblocks_path(root, chapter_id);
    if path.exists() {
        let _ = fs::remove_file(path);
    }
}
fn count_non_ws(s: &str) -> usize {
    s.chars().filter(|c| !c.is_whitespace()).count()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProjectStats {
    #[serde(default)]
    pub daily: std::collections::BTreeMap<String, u64>,
    #[serde(default = "default_goal")]
    pub goal_chars: u64,
    #[serde(default)]
    pub title: Option<String>,
}
fn default_goal() -> u64 {
    2000
}
fn stats_json(root: &Path) -> PathBuf {
    root.join("stats.json")
}

pub fn load_stats(root: &Path) -> AppResult<ProjectStats> {
    if use_work_db(root) {
        if let Ok(Some(v)) = crate::storage::work_store::load_stats_json(root) {
            return Ok(serde_json::from_value(v).unwrap_or_else(|_| ProjectStats {
                goal_chars: default_goal(),
                ..Default::default()
            }));
        }
    }
    let path = stats_json(root);
    if !path.exists() {
        return Ok(ProjectStats {
            goal_chars: default_goal(),
            ..Default::default()
        });
    }
    let text = fs::read_to_string(path)?;
    if crate::error::json_is_blank(&text) {
        return Ok(ProjectStats {
            goal_chars: default_goal(),
            ..Default::default()
        });
    }
    Ok(
        serde_json::from_str(&text).unwrap_or_else(|_| ProjectStats {
            goal_chars: default_goal(),
            ..Default::default()
        }),
    )
}

pub fn save_stats(root: &Path, stats: &ProjectStats) -> AppResult<()> {
    if use_work_db(root) || crate::storage::is_storage_migrated() {
        let v = serde_json::to_value(stats)?;
        return crate::storage::work_store::save_stats_json(root, &v);
    }
    fs::write(stats_json(root), serde_json::to_string_pretty(stats)?)?;
    Ok(())
}

pub fn add_daily_chars(root: &Path, delta: u64) -> AppResult<ProjectStats> {
    if delta == 0 {
        return load_stats(root);
    }
    let mut stats = load_stats(root)?;
    let day = Utc::now().format("%Y-%m-%d").to_string();
    *stats.daily.entry(day).or_insert(0) += delta;
    save_stats(root, &stats)?;
    Ok(stats)
}

pub fn set_stats_goal(root: &Path, goal_chars: u64) -> AppResult<ProjectStats> {
    let mut stats = load_stats(root)?;
    stats.goal_chars = goal_chars;
    save_stats(root, &stats)?;
    Ok(stats)
}

#[derive(Debug, Clone, Serialize)]
pub struct ChapterHistoryItem {
    pub name: String,
    pub ts: String,
    pub bytes: u64,
}

fn chapter_history_dir(root: &Path) -> PathBuf {
    chapters_dir(root).join(".history")
}

fn valid_chapter_history_name(chapter_id: &str, name: &str) -> bool {
    !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && name.starts_with(&format!("{chapter_id}-"))
        && name.ends_with(".md")
}

/// 列出某章的历史快照（按文件名倒序，最新在前）。
pub fn list_chapter_history(root: &Path, chapter_id: &str) -> AppResult<Vec<ChapterHistoryItem>> {
    let dir = chapter_history_dir(root);
    if !dir.exists() {
        return Ok(vec![]);
    }
    let prefix = format!("{chapter_id}-");
    let mut items = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        if !valid_chapter_history_name(chapter_id, &name) {
            continue;
        }
        let bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let ts = name
            .trim_start_matches(&prefix)
            .trim_end_matches(".md")
            .to_string();
        items.push(ChapterHistoryItem { name, ts, bytes });
    }
    items.sort_by(|a, b| b.name.cmp(&a.name));
    Ok(items)
}

pub fn read_chapter_history(root: &Path, chapter_id: &str, name: &str) -> AppResult<String> {
    if !valid_chapter_history_name(chapter_id, name) {
        return Err(AppError::msg("非法历史文件名"));
    }
    let path = chapter_history_dir(root).join(name);
    if !path.is_file() {
        return Err(AppError::t("errors.chapterMissing"));
    }
    Ok(fs::read_to_string(path)?)
}

/// 清空某章历史快照，返回删除数量。
pub fn clear_chapter_history(root: &Path, chapter_id: &str) -> AppResult<usize> {
    let dir = chapter_history_dir(root);
    if !dir.exists() {
        return Ok(0);
    }
    let mut removed = 0usize;
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        if valid_chapter_history_name(chapter_id, &name) && entry.path().is_file() {
            if fs::remove_file(entry.path()).is_ok() {
                removed += 1;
            }
        }
    }
    Ok(removed)
}

/// 恢复历史快照；恢复前把当前正文再压一份，避免误操作丢稿。
pub fn restore_chapter_history(root: &Path, chapter_id: &str, name: &str) -> AppResult<()> {
    let text = read_chapter_history(root, chapter_id, name)?;
    let current = read_chapter(root, chapter_id)
        .map(|(_, c)| c)
        .unwrap_or_default();
    if !current.trim().is_empty() {
        let _ = push_chapter_history(root, chapter_id, &current);
    }
    write_chapter(root, chapter_id, &text)
}

/// AI 写入前可选落盘历史，保留最近 20 份
pub fn push_chapter_history(root: &Path, chapter_id: &str, content: &str) -> AppResult<()> {
    let dir = chapter_history_dir(root);
    fs::create_dir_all(&dir)?;
    let ts = Utc::now().format("%Y%m%d%H%M%S%3f").to_string();
    let mut name = format!("{chapter_id}-{ts}.md");
    let mut n = 1;
    while dir.join(&name).exists() {
        name = format!("{chapter_id}-{ts}-{n}.md");
        n += 1;
    }
    fs::write(dir.join(&name), content)?;
    let mut files: Vec<_> = fs::read_dir(&dir)?
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.path()
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with(chapter_id))
                .unwrap_or(false)
        })
        .collect();
    files.sort_by_key(|e| e.file_name());
    while files.len() > 20 {
        if let Some(oldest) = files.first() {
            let _ = fs::remove_file(oldest.path());
            files.remove(0);
        } else {
            break;
        }
    }
    Ok(())
}

pub fn create_chapter(root: &Path, title: &str, summary: &str) -> AppResult<ChapterMeta> {
    let mut opened = open_project(root)?;
    let idx = opened.project.chapters.len() + 1;
    let file = format!("{:04}-{}.md", idx, sanitize_filename(title));
    let meta = ChapterMeta {
        id: Uuid::new_v4().to_string(),
        file: file.clone(),
        title: title.to_string(),
        title_src: String::new(),
        summary: summary.to_string(),
        status: "draft".into(),
        pov_lore_id: None,
        focus_arc_ids: vec![],
        must_do: String::new(),
        must_not: String::new(),
        reader_knows: String::new(),
        character_knows: String::new(),
        beats: vec![],
        trope_ids: vec![],
    };
    let seed = format!("# {}\n\n", title);
    // 迁库后作品常只有 work.sqlite、无 chapters/ 目录；勿再写磁盘 md
    let use_db = use_work_db(root) || crate::storage::is_storage_migrated();
    if !use_db {
        fs::create_dir_all(chapters_dir(root))?;
        fs::write(chapters_dir(root).join(&file), &seed)?;
    }
    if let Some(vol) = opened.project.volumes.first_mut() {
        vol.chapter_ids.push(meta.id.clone());
    }
    opened.project.chapters.push(meta.clone());
    mark_trope_summary_dirty(&mut opened.project);
    save_project_meta(root, &opened.project)?;
    if use_db {
        crate::storage::work_store::write_chapter_content(root, &meta.id, &seed)?;
    }
    Ok(meta)
}

pub fn delete_chapter(root: &Path, chapter_id: &str) -> AppResult<()> {
    let mut opened = open_project(root)?;
    let Some(pos) = opened
        .project
        .chapters
        .iter()
        .position(|c| c.id == chapter_id)
    else {
        return Err(AppError::t("errors.chapterMissing"));
    };
    let meta = opened.project.chapters.remove(pos);
    let path = chapters_dir(root).join(&meta.file);
    if path.exists() {
        fs::remove_file(path)?;
    }
    delete_genblocks(root, chapter_id);
    let _ = clear_chapter_memory(root, chapter_id);
    for vol in &mut opened.project.volumes {
        vol.chapter_ids.retain(|id| id != chapter_id);
    }
    mark_trope_summary_dirty(&mut opened.project);
    save_project_meta(root, &opened.project)?;
    Ok(())
}

pub fn update_chapter_meta(
    root: &Path,
    chapter_id: &str,
    patch: ChapterMetaPatch,
) -> AppResult<ChapterMeta> {
    let mut opened = open_project(root)?;
    let meta = opened
        .project
        .chapters
        .iter_mut()
        .find(|c| c.id == chapter_id)
        .ok_or_else(|| AppError::t("errors.chapterMissing"))?;
    if let Some(t) = patch.title {
        meta.title = t;
    }
    if let Some(s) = patch.summary {
        meta.summary = s;
    }
    if let Some(st) = patch.status {
        meta.status = st;
    }
    if let Some(pov) = patch.pov_lore_id {
        meta.pov_lore_id = if pov.is_empty() { None } else { Some(pov) };
    }
    if let Some(ids) = patch.focus_arc_ids {
        meta.focus_arc_ids = ids;
    }
    if let Some(v) = patch.must_do {
        meta.must_do = v;
    }
    if let Some(v) = patch.must_not {
        meta.must_not = v;
    }
    if let Some(v) = patch.reader_knows {
        meta.reader_knows = v;
    }
    if let Some(v) = patch.character_knows {
        meta.character_knows = v;
    }
    if let Some(beats) = patch.beats {
        meta.beats = beats;
    }
    if let Some(ids) = patch.trope_ids {
        meta.trope_ids = ids;
    }
    let out = meta.clone();
    save_project_meta(root, &opened.project)?;
    Ok(out)
}

pub fn load_memory(root: &Path) -> AppResult<MemoryStore> {
    if use_work_db(root) {
        return crate::storage::work_store::load_memory(root);
    }
    let path = memory_json(root);
    if !path.exists() {
        return Ok(MemoryStore::default());
    }
    let text = fs::read_to_string(path)?;
    if crate::error::json_is_blank(&text) {
        return Ok(MemoryStore::default());
    }
    Ok(serde_json::from_str(&text).unwrap_or_default())
}

pub fn save_memory(root: &Path, memory: &MemoryStore) -> AppResult<()> {
    if use_work_db(root) || crate::storage::is_storage_migrated() {
        return crate::storage::work_store::save_memory(root, memory);
    }
    fs::write(memory_json(root), serde_json::to_string_pretty(memory)?)?;
    Ok(())
}

/// 本章块笔记在滚动摘要中的软上限（字符）
const BLOCK_NOTES_BUDGET: usize = 1200;
/// 单条它章快照写入滚动摘要的上限，防止正文复读撑爆上下文
const CROSS_CHAPTER_SNIPPET_MAX: usize = 400;

fn clip_snapshot_for_rolling(s: &str) -> String {
    let t = s.trim();
    let n = t.chars().count();
    if n <= CROSS_CHAPTER_SNIPPET_MAX {
        return t.to_string();
    }
    format!("{}…", t.chars().take(280).collect::<String>())
}

fn snapshot_usable_for_rolling(summary: &str) -> bool {
    let t = summary.trim();
    if t.is_empty() {
        return false;
    }
    if t.contains("写后总结过长或复读正文") {
        return false;
    }
    let n = t.chars().count();
    n >= 24 && n <= 400
}

/// 重建 rolling_summary：其它章用 chapter_snapshots（无快照则回退该章最新块笔记）；指定章用块笔记优先
pub fn rebuild_rolling_summary(memory: &mut MemoryStore, focus_chapter_id: Option<&str>) {
    let mut parts: Vec<String> = Vec::new();

    if let Some(fid) = focus_chapter_id {
        // 跨章：先收集其它章摘要（快照优先，否则用该章最新块笔记）
        let mut other_ids: Vec<String> = Vec::new();
        for s in &memory.chapter_snapshots {
            if s.chapter_id != fid && !other_ids.contains(&s.chapter_id) {
                other_ids.push(s.chapter_id.clone());
            }
        }
        for n in &memory.block_notes {
            if n.chapter_id != fid && !other_ids.contains(&n.chapter_id) {
                other_ids.push(n.chapter_id.clone());
            }
        }
        // 取最近出现的若干其它章（保持 snapshots 原顺序偏旧→新，再补笔记章）
        let mut cross: Vec<String> = Vec::new();
        for cid in other_ids.iter().rev().take(8) {
            if let Some(snap) = memory
                .chapter_snapshots
                .iter()
                .find(|s| &s.chapter_id == cid)
            {
                if snapshot_usable_for_rolling(&snap.summary) {
                    cross.push(format!(
                        "【它章】{}",
                        clip_snapshot_for_rolling(&snap.summary)
                    ));
                    continue;
                }
            }
            if let Some(note) = memory
                .block_notes
                .iter()
                .filter(|n| &n.chapter_id == cid)
                .max_by(|a, b| a.updated_at.cmp(&b.updated_at))
            {
                if !note.summary.trim().is_empty() {
                    cross.push(format!(
                        "【它章】{}",
                        clip_snapshot_for_rolling(&note.summary)
                    ));
                }
            }
        }
        cross.reverse();
        // 只保留末尾 6 条，避免爆预算
        if cross.len() > 6 {
            cross = cross.split_off(cross.len() - 6);
        }
        parts.extend(cross);
    } else {
        let snaps: Vec<String> = memory
            .chapter_snapshots
            .iter()
            .rev()
            .filter(|s| snapshot_usable_for_rolling(&s.summary))
            .take(6)
            .map(|s| clip_snapshot_for_rolling(&s.summary))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        parts.extend(snaps);
    }

    if let Some(cid) = focus_chapter_id {
        let mut notes: Vec<&BlockNote> = memory
            .block_notes
            .iter()
            .filter(|n| n.chapter_id == cid)
            .collect();
        notes.sort_by(|a, b| a.updated_at.cmp(&b.updated_at));
        let mut chapter_parts: Vec<String> = notes.iter().map(|n| n.summary.clone()).collect();
        // 超预算：合并最旧若干条为一条「前期摘要」占位（截断保留最新）
        let mut total: usize = chapter_parts.iter().map(|s| s.chars().count()).sum();
        while total > BLOCK_NOTES_BUDGET && chapter_parts.len() > 1 {
            let dropped = chapter_parts.remove(0);
            if !chapter_parts.is_empty() {
                let merged = format!(
                    "【本章前期】{}",
                    dropped.chars().take(180).collect::<String>()
                );
                // 若仍超：直接丢掉最旧，只保最新
                if chapter_parts
                    .iter()
                    .map(|s| s.chars().count())
                    .sum::<usize>()
                    + merged.chars().count()
                    > BLOCK_NOTES_BUDGET
                {
                    // drop merged too, keep trimming
                } else {
                    chapter_parts.insert(0, merged);
                }
            }
            total = chapter_parts.iter().map(|s| s.chars().count()).sum();
            if chapter_parts.len() == 1 && total > BLOCK_NOTES_BUDGET {
                let t = chapter_parts[0].chars().take(BLOCK_NOTES_BUDGET).collect();
                chapter_parts[0] = t;
                break;
            }
        }
        if !chapter_parts.is_empty() {
            parts.push(format!("【本章进行】\n{}", chapter_parts.join("\n---\n")));
        }
    } else {
        // 无 focus：把各章最新几条块笔记短摘附上
        let mut by_ch: std::collections::BTreeMap<String, Vec<&BlockNote>> =
            std::collections::BTreeMap::new();
        for n in &memory.block_notes {
            by_ch.entry(n.chapter_id.clone()).or_default().push(n);
        }
        for (_cid, mut ns) in by_ch {
            ns.sort_by(|a, b| a.updated_at.cmp(&b.updated_at));
            if let Some(last) = ns.last() {
                parts.push(last.summary.clone());
            }
        }
    }

    memory.rolling_summary = parts.join("\n\n");
    if memory.rolling_summary.chars().count() > 4000 {
        memory.rolling_summary = memory
            .rolling_summary
            .chars()
            .rev()
            .take(4000)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
    }
}

/// 用本章块笔记合成章快照（供跨章记忆）；无笔记则用传入 fallback
pub fn sync_chapter_snapshot_from_notes(
    root: &Path,
    chapter_id: &str,
    fallback: &str,
) -> AppResult<String> {
    let memory = load_memory(root)?;
    let mut notes: Vec<&BlockNote> = memory
        .block_notes
        .iter()
        .filter(|n| n.chapter_id == chapter_id)
        .collect();
    notes.sort_by(|a, b| a.updated_at.cmp(&b.updated_at));
    let summary = if let Some(last) = notes.last() {
        let head = if notes.len() > 1 {
            let first = notes[0].summary.chars().take(120).collect::<String>();
            format!("【章初】{}…；【章末】{}", first, last.summary.trim())
        } else {
            last.summary.trim().to_string()
        };
        let mut s = head;
        if s.chars().count() > 900 {
            s = s.chars().take(900).collect();
        }
        s
    } else {
        let fb = fallback.trim();
        if fb.is_empty() {
            return Ok(String::new());
        }
        fb.chars().take(900).collect()
    };
    if summary.is_empty() {
        return Ok(String::new());
    }
    upsert_chapter_snapshot(root, chapter_id, &summary)?;
    Ok(summary)
}

pub fn upsert_chapter_snapshot(root: &Path, chapter_id: &str, summary: &str) -> AppResult<()> {
    let mut memory = load_memory(root)?;
    if let Some(snap) = memory
        .chapter_snapshots
        .iter_mut()
        .find(|s| s.chapter_id == chapter_id)
    {
        snap.summary = summary.to_string();
        snap.updated_at = now();
    } else {
        memory.chapter_snapshots.push(ChapterSnapshot {
            chapter_id: chapter_id.to_string(),
            summary: summary.to_string(),
            updated_at: now(),
        });
    }
    rebuild_rolling_summary(&mut memory, Some(chapter_id));
    save_memory(root, &memory)?;
    Ok(())
}

/// 追加或按 block_key 覆盖块笔记，并重建滚动摘要。
/// summary 清洗后为空则删除该笔记（避免空摘要占坑）。
pub fn append_block_note(
    root: &Path,
    chapter_id: &str,
    block_key: &str,
    summary: &str,
) -> AppResult<BlockNote> {
    let summary = sanitize_block_digest(summary.trim());
    if summary.is_empty() {
        remove_block_note(root, chapter_id, block_key)?;
        return Ok(BlockNote {
            id: String::new(),
            chapter_id: chapter_id.to_string(),
            block_key: block_key.to_string(),
            summary: String::new(),
            updated_at: now(),
        });
    }
    let mut memory = load_memory(root)?;
    let note = if let Some(existing) = memory
        .block_notes
        .iter_mut()
        .find(|n| n.chapter_id == chapter_id && n.block_key == block_key)
    {
        existing.summary = summary;
        existing.updated_at = now();
        existing.clone()
    } else {
        let note = BlockNote {
            id: format!("note-{}", uuid_like()),
            chapter_id: chapter_id.to_string(),
            block_key: block_key.to_string(),
            summary,
            updated_at: now(),
        };
        memory.block_notes.push(note.clone());
        note
    };
    rebuild_rolling_summary(&mut memory, Some(chapter_id));
    save_memory(root, &memory)?;
    Ok(note)
}

/// 删除指定块笔记并重建滚动摘要
pub fn remove_block_note(root: &Path, chapter_id: &str, block_key: &str) -> AppResult<bool> {
    let mut memory = load_memory(root)?;
    let before = memory.block_notes.len();
    memory
        .block_notes
        .retain(|n| !(n.chapter_id == chapter_id && n.block_key == block_key));
    let removed = memory.block_notes.len() != before;
    if removed {
        rebuild_rolling_summary(&mut memory, Some(chapter_id));
        save_memory(root, &memory)?;
    }
    Ok(removed)
}

/// 清除某章全部块笔记与章摘要快照，并重建滚动摘要
pub fn clear_chapter_memory(root: &Path, chapter_id: &str) -> AppResult<()> {
    let mut memory = load_memory(root)?;
    memory.block_notes.retain(|n| n.chapter_id != chapter_id);
    memory
        .chapter_snapshots
        .retain(|s| s.chapter_id != chapter_id);
    rebuild_rolling_summary(&mut memory, None);
    save_memory(root, &memory)?;
    Ok(())
}

/// format2 分支文档：沿激活路径收集 (key, text, digest)
fn iter_active_path_variants(blocks: &serde_json::Value) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let Some(obj) = blocks.as_object() else {
        return out;
    };
    let format = obj.get("format").and_then(|v| v.as_u64()).unwrap_or(0);
    if format < 2 {
        return out;
    }
    let Some(nodes) = obj.get("nodes").and_then(|v| v.as_array()) else {
        return out;
    };

    fn variant_fields(v: &serde_json::Value) -> Option<(String, String, String)> {
        let key = v.get("key").and_then(|x| x.as_str()).unwrap_or("").trim();
        if key.is_empty() {
            return None;
        }
        let text = v
            .get("text")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let digest = v
            .get("digest")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        Some((key.to_string(), text, digest))
    }

    fn walk(
        nodes: &[serde_json::Value],
        parent_id: Option<&str>,
        from_variant: Option<&str>,
        out: &mut Vec<(String, String, String)>,
    ) {
        for n in nodes {
            let pid = n
                .get("parentId")
                .and_then(|x| x.as_str())
                .filter(|s| !s.is_empty());
            let from = n
                .get("fromVariantId")
                .and_then(|x| x.as_str())
                .filter(|s| !s.is_empty());
            let match_parent = match (parent_id, pid) {
                (None, None) => true,
                (Some(a), Some(b)) => a == b,
                _ => false,
            };
            if !match_parent {
                continue;
            }
            let match_from = match (from_variant, from) {
                (None, None) => true,
                (Some(a), Some(b)) => a == b,
                (None, Some(_)) => false,
                (Some(_), None) => parent_id.is_none(),
            };
            if !match_from {
                continue;
            }
            let active = n
                .get("activeVariantId")
                .and_then(|x| x.as_str())
                .unwrap_or("");
            let Some(variants) = n.get("variants").and_then(|x| x.as_array()) else {
                continue;
            };
            let mut chosen = None;
            for v in variants {
                let id = v.get("id").and_then(|x| x.as_str()).unwrap_or("");
                if id == active {
                    chosen = Some(v);
                    break;
                }
            }
            if chosen.is_none() {
                chosen = variants.first();
            }
            if let Some(v) = chosen {
                if let Some(fields) = variant_fields(v) {
                    let vid = v.get("id").and_then(|x| x.as_str()).unwrap_or("");
                    out.push(fields);
                    let nid = n.get("id").and_then(|x| x.as_str()).unwrap_or("");
                    if !nid.is_empty() && !vid.is_empty() {
                        walk(nodes, Some(nid), Some(vid), out);
                    }
                }
            }
        }
    }

    walk(nodes, None, None, &mut out);
    out
}

fn collect_gen_from_array_item(
    b: &serde_json::Value,
    keys: &mut std::collections::BTreeSet<String>,
    digests: &mut std::collections::BTreeMap<String, String>,
    collect_digest: bool,
) {
    let key = b.get("key").and_then(|v| v.as_str()).unwrap_or("").trim();
    if key.is_empty() {
        return;
    }
    let typ = b.get("type").and_then(|v| v.as_str()).unwrap_or("");
    if typ != "gen" {
        return;
    }
    let text = b.get("text").and_then(|v| v.as_str()).unwrap_or("").trim();
    if text.is_empty() {
        return;
    }
    keys.insert(key.to_string());
    if collect_digest {
        let digest = sanitize_block_digest(
            b.get("digest")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim(),
        );
        if !digest.is_empty() {
            digests.insert(key.to_string(), digest);
        }
    }
}

/// 仍存活的生成块 key：type=gen 且正文非空（数组或 format2 激活路径）
pub fn alive_gen_block_keys(blocks: &serde_json::Value) -> std::collections::BTreeSet<String> {
    let mut keys = std::collections::BTreeSet::new();
    if let Some(arr) = blocks.as_array() {
        let mut digests = std::collections::BTreeMap::new();
        for b in arr {
            collect_gen_from_array_item(b, &mut keys, &mut digests, false);
        }
        return keys;
    }
    for (key, text, _) in iter_active_path_variants(blocks) {
        if !text.trim().is_empty() {
            keys.insert(key);
        }
    }
    keys
}

/// sidecar 里非空 digest：key -> digest（仅激活路径 / 数组 gen 块）
pub fn digests_from_blocks(
    blocks: &serde_json::Value,
) -> std::collections::BTreeMap<String, String> {
    let mut map = std::collections::BTreeMap::new();
    if let Some(arr) = blocks.as_array() {
        let mut keys = std::collections::BTreeSet::new();
        for b in arr {
            collect_gen_from_array_item(b, &mut keys, &mut map, true);
        }
        return map;
    }
    for (key, text, digest) in iter_active_path_variants(blocks) {
        if text.trim().is_empty() {
            continue;
        }
        let d = sanitize_block_digest(digest.trim());
        if !d.is_empty() {
            map.insert(key, d);
        }
    }
    map
}

/// 按当前分块同步本章记忆：删孤儿/空 digest 笔记；有 digest 的块写回
pub fn sync_chapter_block_notes_from_blocks(
    root: &Path,
    chapter_id: &str,
    blocks: &serde_json::Value,
) -> AppResult<()> {
    let alive = alive_gen_block_keys(blocks);
    let digests = digests_from_blocks(blocks);
    let mut memory = load_memory(root)?;
    let before_len = memory.block_notes.len();
    // 块已删 / 正文空：丢笔记；digest 显式为空：也丢（旧摘要作废）
    memory.block_notes.retain(|n| {
        if n.chapter_id != chapter_id {
            return true;
        }
        alive.contains(&n.block_key) && digests.contains_key(&n.block_key)
    });

    let mut changed = memory.block_notes.len() != before_len;
    for (key, digest) in &digests {
        if let Some(existing) = memory
            .block_notes
            .iter_mut()
            .find(|n| n.chapter_id == chapter_id && n.block_key == *key)
        {
            if existing.summary != *digest {
                existing.summary = digest.clone();
                existing.updated_at = now();
                changed = true;
            }
        } else {
            memory.block_notes.push(BlockNote {
                id: format!("note-{}", uuid_like()),
                chapter_id: chapter_id.to_string(),
                block_key: key.clone(),
                summary: digest.clone(),
                updated_at: now(),
            });
            changed = true;
        }
    }
    if changed {
        rebuild_rolling_summary(&mut memory, Some(chapter_id));
        save_memory(root, &memory)?;
    }
    Ok(())
}

/// 组装 prompt 用：只保留仍存活生成块的本章笔记（不落盘）
pub fn memory_filtered_for_chapter(root: &Path, chapter_id: &str) -> AppResult<MemoryStore> {
    let mut memory = load_memory(root)?;
    if let Some(blocks) = read_genblocks(root, chapter_id) {
        let alive = alive_gen_block_keys(&blocks);
        let digests = digests_from_blocks(&blocks);
        memory
            .block_notes
            .retain(|n| n.chapter_id != chapter_id || alive.contains(&n.block_key));
        // sidecar 有更新的 digest 时覆盖（防 memory 残留旧摘要）
        for n in memory.block_notes.iter_mut() {
            if n.chapter_id == chapter_id {
                if let Some(d) = digests.get(&n.block_key) {
                    n.summary = d.clone();
                }
            }
        }
    } else {
        // 无分块 sidecar：正文几乎为空则丢掉本章块笔记
        let content = read_chapter(root, chapter_id)
            .map(|(_, c)| c)
            .unwrap_or_default();
        if content.trim().is_empty()
            || content
                .lines()
                .all(|l| l.trim().is_empty() || l.trim().starts_with('#'))
        {
            memory.block_notes.retain(|n| n.chapter_id != chapter_id);
        }
    }
    rebuild_rolling_summary(&mut memory, Some(chapter_id));
    Ok(memory)
}

fn uuid_like() -> String {
    format!(
        "{}{:x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0),
        (std::process::id() % 0xffff) as u32
    )
}

/// 始终从磁盘 lore/ 读取（迁移用）
pub fn list_lore_fs(root: &Path) -> AppResult<Vec<LoreEntry>> {
    let _ = migrate_trope_kind_lists(root);
    let mut entries = Vec::new();
    let base = lore_dir(root);
    if !base.exists() {
        return Ok(entries);
    }
    collect_lore_json(&base, &mut entries)?;
    dedupe_lore_by_id(&mut entries);
    Ok(entries)
}

pub fn list_lore(root: &Path) -> AppResult<Vec<LoreEntry>> {
    if use_characters_db(root) {
        return crate::storage::characters_store::list_lore();
    }
    if use_kb_db(root) {
        return crate::storage::kb_store::list_lore();
    }
    if use_work_db(root) {
        return crate::storage::work_store::list_lore(root);
    }
    list_lore_fs(root)
}

/// 迁移用：读 tropes.json / kinks.json
pub fn read_lore_kind_list_fs(root: &Path, kind: &str) -> AppResult<Vec<LoreEntry>> {
    read_lore_kind_list(root, kind)
}

pub fn is_trope_kind(kind: &str) -> bool {
    kind == "trope" || kind == "kink" || kind == "style"
}

fn lore_list_filename(kind: &str) -> &'static str {
    match kind {
        "kink" => "kinks.json",
        "style" => "styles.json",
        _ => "tropes.json",
    }
}

fn lore_kind_dirname(kind: &str) -> &'static str {
    match kind {
        "kink" => "kinks",
        "style" => "styles",
        _ => "tropes",
    }
}

fn lore_list_path(root: &Path, kind: &str) -> PathBuf {
    lore_dir(root).join(lore_list_filename(kind))
}

fn parse_lore_list_bytes(text: &str) -> Vec<LoreEntry> {
    if let Ok(items) = serde_json::from_str::<Vec<LoreEntry>>(text) {
        return items;
    }
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(text) {
        if let Some(arr) = v.get("items").and_then(|x| x.as_array()) {
            return arr
                .iter()
                .filter_map(|x| serde_json::from_value(x.clone()).ok())
                .collect();
        }
        if let Ok(one) = serde_json::from_value::<LoreEntry>(v) {
            return vec![one];
        }
    }
    vec![]
}

pub fn read_lore_kind_list(root: &Path, kind: &str) -> AppResult<Vec<LoreEntry>> {
    let path = lore_list_path(root, kind);
    if !path.exists() {
        return Ok(vec![]);
    }
    let text = fs::read_to_string(&path)?;
    Ok(parse_lore_list_bytes(&text))
}

fn write_lore_kind_list(root: &Path, kind: &str, items: &[LoreEntry]) -> AppResult<()> {
    let path = lore_list_path(root, kind);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_string_pretty(items)?)?;
    Ok(())
}

fn dedupe_lore_by_id(items: &mut Vec<LoreEntry>) {
    let mut seen = HashSet::new();
    items.retain(|e| {
        if e.id.is_empty() {
            return true;
        }
        seen.insert(e.id.clone())
    });
}

/// 把旧的 lore/tropes/*.json、lore/kinks/*.json 收进 tropes.json / kinks.json 列表。
fn migrate_trope_kind_lists(root: &Path) -> AppResult<()> {
    for kind in ["trope", "kink", "style"] {
        let dir = lore_dir(root).join(lore_kind_dirname(kind));
        let mut from_files = Vec::new();
        if dir.exists() {
            collect_lore_json_files_only(&dir, &mut from_files)?;
        }
        if from_files.is_empty() {
            continue;
        }
        let mut list = read_lore_kind_list(root, kind)?;
        for e in from_files {
            if !list.iter().any(|x| x.id == e.id) {
                list.push(e);
            }
        }
        write_lore_kind_list(root, kind, &list)?;
        if dir.exists() {
            let mut paths = Vec::new();
            collect_lore_paths(&dir, &mut paths)?;
            for p in paths {
                let _ = fs::remove_file(p);
            }
        }
    }
    Ok(())
}

fn prune_legacy_trope_files(root: &Path, lore_id: &str) -> AppResult<()> {
    for kind in ["trope", "kink", "style"] {
        let dir = lore_dir(root).join(lore_kind_dirname(kind));
        if !dir.exists() {
            continue;
        }
        let mut paths = Vec::new();
        collect_lore_paths(&dir, &mut paths)?;
        for path in paths {
            let text = fs::read_to_string(&path).unwrap_or_default();
            if let Ok(item) = serde_json::from_str::<LoreEntry>(&text) {
                if item.id == lore_id {
                    let _ = fs::remove_file(path);
                }
            }
        }
    }
    Ok(())
}

fn upsert_trope_list_entry(root: &Path, entry: LoreEntry) -> AppResult<LoreEntry> {
    migrate_trope_kind_lists(root)?;
    let kind = match entry.kind.as_str() {
        "kink" => "kink",
        "style" => "style",
        _ => "trope",
    };
    for other in ["trope", "kink", "style"] {
        if other == kind {
            continue;
        }
        let mut other_items = read_lore_kind_list(root, other)?;
        let before = other_items.len();
        other_items.retain(|e| e.id != entry.id);
        if other_items.len() != before {
            write_lore_kind_list(root, other, &other_items)?;
        }
    }
    let mut items = read_lore_kind_list(root, kind)?;
    if !entry.id.is_empty() {
        if let Some(pos) = items.iter().position(|e| e.id == entry.id) {
            items[pos] = entry.clone();
            write_lore_kind_list(root, kind, &items)?;
            prune_legacy_trope_files(root, &entry.id)?;
            return Ok(entry);
        }
    }
    // 文风种子条按标题精确去重，避免近义合并吃掉规范名
    if kind == "style" {
        if let Some(pos) = items
            .iter()
            .position(|e| normalize_lore_title(&e.title) == normalize_lore_title(&entry.title))
        {
            let mut keep = items[pos].clone();
            if keep.content.trim().is_empty() && !entry.content.trim().is_empty() {
                keep.content = entry.content.clone();
            }
            for k in &entry.keywords {
                if !keep
                    .keywords
                    .iter()
                    .any(|x| normalize_lore_title(x) == normalize_lore_title(k))
                {
                    keep.keywords.push(k.clone());
                }
            }
            items[pos] = keep.clone();
            write_lore_kind_list(root, kind, &items)?;
            prune_legacy_trope_files(root, &keep.id)?;
            return Ok(keep);
        }
    } else if let Some(pos) = items.iter().position(|e| tropes_are_similar(e, &entry)) {
        let merged = merge_trope_lore(&items[pos], &entry);
        items[pos] = merged.clone();
        write_lore_kind_list(root, kind, &items)?;
        prune_legacy_trope_files(root, &merged.id)?;
        return Ok(merged);
    }
    let mut entry = entry;
    entry.kind = kind.into();
    if entry.id.is_empty() {
        entry.id = Uuid::new_v4().to_string();
    }
    items.insert(0, entry.clone());
    write_lore_kind_list(root, kind, &items)?;
    prune_legacy_trope_files(root, &entry.id)?;
    Ok(entry)
}

fn collect_lore_json(dir: &Path, out: &mut Vec<LoreEntry>) -> AppResult<()> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_lore_json(&path, out)?;
        } else if path.extension().and_then(|s| s.to_str()) == Some("json") {
            let text = fs::read_to_string(&path)?;
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if name == "tropes.json" || name == "kinks.json" {
                out.extend(parse_lore_list_bytes(&text));
            } else if let Ok(item) = serde_json::from_str::<LoreEntry>(&text) {
                out.push(item);
            }
        }
    }
    Ok(())
}

/// 只收单条 LoreEntry 文件（迁移旧目录用，不把 tropes.json 当列表再读一遍）
fn collect_lore_json_files_only(dir: &Path, out: &mut Vec<LoreEntry>) -> AppResult<()> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_lore_json_files_only(&path, out)?;
        } else if path.extension().and_then(|s| s.to_str()) == Some("json") {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if name == "tropes.json" || name == "kinks.json" || name == "styles.json" {
                continue;
            }
            let text = fs::read_to_string(&path)?;
            if let Ok(item) = serde_json::from_str::<LoreEntry>(&text) {
                out.push(item);
            }
        }
    }
    Ok(())
}

pub fn upsert_lore(root: &Path, mut entry: LoreEntry) -> AppResult<LoreEntry> {
    // 同步 unique 字段与 attrs.unique
    if entry.is_unique() {
        entry.unique = true;
        entry.attrs.insert("unique".into(), "true".into());
    } else {
        entry.unique = false;
        entry.attrs.remove("unique");
    }
    entry.updated_at = now();
    if entry.id.is_empty() {
        entry.id = Uuid::new_v4().to_string();
    }
    if use_characters_db(root) {
        crate::storage::characters_store::upsert_lore(&entry)?;
        return Ok(entry);
    }
    if use_kb_db(root) {
        crate::storage::kb_store::upsert_lore(&entry)?;
        return Ok(entry);
    }
    if use_work_db(root) || crate::storage::is_storage_migrated() {
        if is_trope_kind(&entry.kind) && roots_equal(root, &crate::paths::trope_library_dir()?) {
            crate::storage::library_store::upsert_entry(&entry)?;
            return Ok(entry);
        }
        if use_work_db(root) || crate::storage::is_storage_migrated() {
            crate::storage::work_store::upsert_lore(root, &entry)?;
            return Ok(entry);
        }
    }
    if is_trope_kind(&entry.kind) {
        return upsert_trope_list_entry(root, entry);
    }
    let kind_dir = match entry.kind.as_str() {
        "character" => "characters",
        "trope" => "tropes",
        "kink" => "kinks",
        "style" => "styles",
        _ => "world",
    };
    let dir = lore_dir(root).join(kind_dir);
    fs::create_dir_all(&dir)?;
    let filename = format!("{}.json", sanitize_filename(&entry.title));
    fs::write(dir.join(filename), serde_json::to_string_pretty(&entry)?)?;
    prune_duplicate_lore(root, &entry.id, &entry.title)?;
    Ok(entry)
}
fn prune_duplicate_lore(root: &Path, id: &str, keep_title: &str) -> AppResult<()> {
    let keep = format!("{}.json", sanitize_filename(keep_title));
    let mut all = Vec::new();
    collect_lore_paths(&lore_dir(root), &mut all)?;
    for path in all {
        let text = fs::read_to_string(&path)?;
        if let Ok(item) = serde_json::from_str::<LoreEntry>(&text) {
            if item.id == id {
                let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if name != keep {
                    let _ = fs::remove_file(path);
                }
            }
        }
    }
    Ok(())
}
fn collect_lore_paths(dir: &Path, out: &mut Vec<PathBuf>) -> AppResult<()> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_lore_paths(&path, out)?;
        } else if path.extension().and_then(|s| s.to_str()) == Some("json") {
            out.push(path);
        }
    }
    Ok(())
}

pub fn delete_lore(root: &Path, lore_id: &str) -> AppResult<()> {
    if use_characters_db(root) {
        return crate::storage::characters_store::delete_lore(lore_id);
    }
    if use_kb_db(root) {
        return crate::storage::kb_store::delete_lore(lore_id);
    }
    if use_work_db(root) {
        return crate::storage::work_store::delete_lore(root, lore_id);
    }
    if crate::storage::is_storage_migrated() {
        if let Ok(lib) = crate::paths::trope_library_dir() {
            if roots_equal(root, &lib) {
                let _ = crate::storage::library_store::delete_entry("trope", lore_id);
                let _ = crate::storage::library_store::delete_entry("kink", lore_id);
                let _ = crate::storage::library_store::delete_entry("style", lore_id);
                return Ok(());
            }
        }
    }
    migrate_trope_kind_lists(root)?;
    let mut found = false;
    for kind in ["trope", "kink", "style"] {
        let mut items = read_lore_kind_list(root, kind)?;
        let before = items.len();
        items.retain(|e| e.id != lore_id);
        if items.len() != before {
            write_lore_kind_list(root, kind, &items)?;
            found = true;
        }
    }
    if found {
        let _ = prune_legacy_trope_files(root, lore_id);
        return Ok(());
    }
    let mut all = Vec::new();
    collect_lore_paths(&lore_dir(root), &mut all)?;
    for path in all {
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if name == "tropes.json" || name == "kinks.json" || name == "styles.json" {
            continue;
        }
        let text = fs::read_to_string(&path)?;
        if let Ok(item) = serde_json::from_str::<LoreEntry>(&text) {
            if item.id == lore_id {
                fs::remove_file(path)?;
                return Ok(());
            }
        }
    }
    Err(AppError::t("errors.loreEntryMissing"))
}

pub fn project_to_value(root: &Path, project: &NovelProject) -> serde_json::Value {
    json!({
        "ok": true,
        "root": root.to_string_lossy(),
        "project": project
    })
}

pub fn sanitize_filename(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect();
    let s = s.trim();
    if s.is_empty() {
        "untitled".into()
    } else {
        s.chars().take(40).collect()
    }
}

/// 导入用：清空现有章节并按序写入（一次保存元数据，适合大批量 TXT）
pub fn replace_all_chapters(root: &Path, chapters: &[(String, String)]) -> AppResult<()> {
    if chapters.is_empty() {
        return Err(AppError::t("errors.importChapterEmpty"));
    }
    let mut opened = open_project(root)?;
    let use_db = use_work_db(root) || crate::storage::is_storage_migrated();
    if !use_db {
        for ch in &opened.project.chapters {
            let path = chapters_dir(root).join(&ch.file);
            if path.exists() {
                let _ = fs::remove_file(&path);
            }
        }
        fs::create_dir_all(chapters_dir(root))?;
    }
    let mut metas = Vec::with_capacity(chapters.len());
    let mut ids = Vec::with_capacity(chapters.len());
    let mut bodies: Vec<(String, String)> = Vec::with_capacity(chapters.len());
    for (i, (title, body)) in chapters.iter().enumerate() {
        let idx = i + 1;
        let id = Uuid::new_v4().to_string();
        let file = format!("{:04}-{}.md", idx, sanitize_filename(title));
        let trimmed = body.trim();
        let content = if trimmed.starts_with('#') {
            format!("{trimmed}\n")
        } else {
            format!("# {title}\n\n{trimmed}\n")
        };
        if use_db {
            bodies.push((id.clone(), content));
        } else {
            fs::write(chapters_dir(root).join(&file), content)?;
        }
        ids.push(id.clone());
        metas.push(ChapterMeta {
            id,
            file,
            title: title.clone(),
            title_src: String::new(),
            summary: String::new(),
            status: "draft".into(),
            pov_lore_id: None,
            focus_arc_ids: vec![],
            must_do: String::new(),
            must_not: String::new(),
            reader_knows: String::new(),
            character_knows: String::new(),
            beats: vec![],
            trope_ids: vec![],
        });
    }
    opened.project.chapters = metas;
    if let Some(vol) = opened.project.volumes.first_mut() {
        vol.chapter_ids = ids;
    } else {
        opened.project.volumes.push(VolumeMeta {
            id: Uuid::new_v4().to_string(),
            title: "第一卷".into(),
            chapter_ids: ids,
            arc_goal: String::new(),
            arc_summary: String::new(),
        });
    }
    mark_trope_summary_dirty(&mut opened.project);
    if use_db {
        crate::storage::work_store::save_full_project(root, &opened.project, &bodies)?;
        put_project_cache(root, &opened.project);
    } else {
        save_project_meta(root, &opened.project)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(title: &str, unique: bool, id: &str) -> LoreEntry {
        LoreEntry {
            id: id.into(),
            kind: "character".into(),
            title: title.into(),
            content: "x".into(),
            keywords: vec![],
            links: vec![],
            attrs: Default::default(),
            sources: vec![],
            unique,
            updated_at: "t".into(),
        }
    }
    #[test]
    fn coalesce_keeps_higher_priority_unique() {
        let local = sample("Lele", true, "1");
        let mut global = sample("[roster] Lele", true, "2");
        global.content = "global".into();
        let out = coalesce_unique_lore(vec![local, global]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, "1");
        assert_eq!(out[0].content, "x");
    }
    #[test]
    fn non_unique_not_deduped() {
        let a = sample("NPC", false, "1");
        let b = sample("NPC", false, "2");
        let out = coalesce_unique_lore(vec![a, b]);
        assert_eq!(out.len(), 2);
    }

    fn sample_kink(title: &str, id: &str) -> LoreEntry {
        LoreEntry {
            id: id.into(),
            kind: "kink".into(),
            title: title.into(),
            content: "body".into(),
            keywords: vec!["暴露".into()],
            links: vec![],
            attrs: Default::default(),
            sources: vec![],
            unique: true,
            updated_at: "t".into(),
        }
    }

    fn tmp_lore_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join("kk_novel_lore_list_test")
            .join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("lore")).unwrap();
        dir
    }

    #[test]
    fn tropes_store_as_json_list() {
        let _legacy = crate::storage::force_legacy_storage_for_test();
        let root = tmp_lore_root("store_list");
        let a = sample_kink("真空出门", "k1");
        let b = sample_kink("憋尿", "k2");
        upsert_lore(&root, a).unwrap();
        upsert_lore(&root, b).unwrap();
        let path = lore_dir(&root).join("kinks.json");
        assert!(path.exists());
        let text = fs::read_to_string(&path).unwrap();
        let items: Vec<LoreEntry> = serde_json::from_str(&text).unwrap();
        assert_eq!(items.len(), 2);
        assert!(items.iter().any(|e| e.id == "k1"));
        assert!(items.iter().any(|e| e.id == "k2"));
        assert!(!lore_dir(&root).join("kinks").join("真空出门.json").exists());
        let listed = list_lore(&root).unwrap();
        assert_eq!(listed.iter().filter(|e| e.kind == "kink").count(), 2);
    }

    #[test]
    fn tropes_migrate_legacy_files_into_list() {
        let _legacy = crate::storage::force_legacy_storage_for_test();
        let root = tmp_lore_root("migrate_list");
        let dir = lore_dir(&root).join("kinks");
        fs::create_dir_all(&dir).unwrap();
        let entry = sample_kink("旧文件", "legacy1");
        fs::write(
            dir.join("旧文件.json"),
            serde_json::to_string_pretty(&entry).unwrap(),
        )
        .unwrap();
        let listed = list_lore(&root).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, "legacy1");
        assert!(lore_list_path(&root, "kink").exists());
        assert!(!dir.join("旧文件.json").exists());
    }

    #[test]
    fn tropes_delete_from_list() {
        let _legacy = crate::storage::force_legacy_storage_for_test();
        let root = tmp_lore_root("delete_list");
        upsert_lore(&root, sample_kink("真空出门", "k1")).unwrap();
        upsert_lore(&root, sample_kink("憋尿", "k2")).unwrap();
        delete_lore(&root, "k1").unwrap();
        let listed = list_lore(&root).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, "k2");
    }

    #[test]
    fn tropes_kind_switch_moves_list() {
        let _legacy = crate::storage::force_legacy_storage_for_test();
        let root = tmp_lore_root("kind_switch");
        let mut e = sample_kink("雨夜", "x1");
        e.kind = "trope".into();
        upsert_lore(&root, e.clone()).unwrap();
        assert_eq!(read_lore_kind_list(&root, "trope").unwrap().len(), 1);
        e.kind = "kink".into();
        upsert_lore(&root, e).unwrap();
        assert!(read_lore_kind_list(&root, "trope").unwrap().is_empty());
        assert_eq!(read_lore_kind_list(&root, "kink").unwrap().len(), 1);
    }

    #[test]
    fn tropes_similar_upsert_merges_without_replacing_title() {
        let _legacy = crate::storage::force_legacy_storage_for_test();
        let root = tmp_lore_root("similar_merge");
        let mut keep = sample_kink("裙下暴露", "k1");
        keep.keywords = vec!["短裙".into(), "真空".into(), "不穿内裤".into()];
        upsert_lore(&root, keep).unwrap();
        let mut add = sample_kink("真空短裙", "");
        add.content = "凉风钻入腿心".into();
        add.keywords = vec!["真空".into(), "短裙".into()];
        let saved = upsert_lore(&root, add).unwrap();
        assert_eq!(saved.id, "k1");
        assert_eq!(saved.title, "裙下暴露");
        assert!(saved.content.contains("body"));
        assert!(saved.content.contains("凉风钻入腿心"));
        assert!(saved.keywords.iter().any(|k| k == "真空短裙"));
        assert_eq!(list_lore(&root).unwrap().len(), 1);
    }

    #[test]
    fn tropes_id_replace_keeps_user_edit() {
        let _legacy = crate::storage::force_legacy_storage_for_test();
        let root = tmp_lore_root("id_replace");
        upsert_lore(&root, sample_kink("裙下暴露", "k1")).unwrap();
        let mut edited = sample_kink("裙下暴露改名", "k1");
        edited.content = "user rewrite".into();
        let saved = upsert_lore(&root, edited).unwrap();
        assert_eq!(saved.id, "k1");
        assert_eq!(saved.title, "裙下暴露改名");
        assert_eq!(saved.content, "user rewrite");
        assert!(!saved.content.contains("body"));
        assert_eq!(list_lore(&root).unwrap().len(), 1);
    }

    #[test]
    fn tropes_compact_similar_maps_dropped_id() {
        let _legacy = crate::storage::force_legacy_storage_for_test();
        let root = tmp_lore_root("compact");
        let mut keep = sample_kink("裙下暴露", "keep");
        keep.keywords = vec!["短裙".into(), "真空".into()];
        keep.content = "long body here".into();
        let mut drop = sample_kink("真空短裙", "drop");
        drop.content = "extra note".into();
        write_lore_kind_list(&root, "kink", &[keep, drop]).unwrap();
        let map = compact_similar_tropes(&root).unwrap();
        assert_eq!(map.get("drop").map(String::as_str), Some("keep"));
        let listed = list_lore(&root).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, "keep");
        assert_eq!(listed[0].title, "裙下暴露");
        assert!(listed[0].content.contains("long body here"));
        assert!(listed[0].content.contains("extra note"));
    }

    fn tmp_project_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join("kk_novel_open_project_test")
            .join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("chapters")).unwrap();
        dir
    }

    #[test]
    fn open_empty_project_json_recovers_from_chapter_files() {
        let root = tmp_project_root("empty_json");
        fs::write(root.join("project.json"), "").unwrap();
        fs::write(root.join("chapters").join("0001-hello.md"), "# hi\n").unwrap();
        let opened = open_project(&root).unwrap();
        assert_eq!(opened.project.chapters.len(), 1);
        assert_eq!(opened.project.chapters[0].title, "hello");
        assert!(!opened.project.title.is_empty());
        let saved = fs::read_to_string(root.join("project.json")).unwrap();
        assert!(saved.contains("hello"));
    }

    #[test]
    fn chapter_history_lists_reads_and_rejects_traversal() {
        let root = tmp_project_root("history");
        push_chapter_history(&root, "ch-1", "old body").unwrap();
        push_chapter_history(&root, "ch-1", "new body").unwrap();
        let items = list_chapter_history(&root, "ch-1").unwrap();
        assert_eq!(items.len(), 2);
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert!(names.iter().all(|n| n.starts_with("ch-1-")));

        let contents: Vec<String> = items
            .iter()
            .map(|i| read_chapter_history(&root, "ch-1", &i.name).unwrap())
            .collect();
        assert!(contents.iter().any(|c| c == "old body"));
        assert!(contents.iter().any(|c| c == "new body"));

        assert!(read_chapter_history(&root, "ch-1", "../escape.md").is_err());
        assert!(list_chapter_history(&root, "ch-2").unwrap().is_empty());

        assert_eq!(clear_chapter_history(&root, "ch-1").unwrap(), 2);
        assert!(list_chapter_history(&root, "ch-1").unwrap().is_empty());
        assert_eq!(clear_chapter_history(&root, "ch-1").unwrap(), 0);
    }

    #[test]
    fn chapters_search_matches_content_and_escapes_like() {
        let root = tmp_project_root("search");
        let mut chapters = Vec::new();
        for (id, title) in [("ch-1", "第一章"), ("ch-2", "第二章")] {
            chapters.push(ChapterMeta {
                id: id.into(),
                file: format!("{id}.md"),
                title: title.into(),
                title_src: String::new(),
                summary: String::new(),
                status: "draft".into(),
                pov_lore_id: None,
                focus_arc_ids: vec![],
                must_do: String::new(),
                must_not: String::new(),
                reader_knows: String::new(),
                character_knows: String::new(),
                beats: vec![],
                trope_ids: vec![],
            });
        }
        let project = NovelProject {
            id: "search-book".into(),
            title: "搜索测试".into(),
            kind: "novel".into(),
            genre: String::new(),
            style: String::new(),
            book_outline: String::new(),
            source_file: None,
            title_src: String::new(),
            linked_kb_roots: vec![],
            volumes: vec![VolumeMeta {
                id: "v1".into(),
                title: "第一卷".into(),
                chapter_ids: chapters.iter().map(|c| c.id.clone()).collect(),
                arc_goal: String::new(),
                arc_summary: String::new(),
            }],
            chapters: chapters.clone(),
            outline_mindmap: None,
            created_at: "t".into(),
            updated_at: "t".into(),
            trope_summary_at: None,
            trope_summary_fingerprint: None,
            trope_summary_dirty: false,
            legacy_sections_collapsed: true,
        };
        crate::storage::work_store::save_full_project(
            &root,
            &project,
            &[
                ("ch-1".into(), "# 第一章\n\n林凡击败王虎。".into()),
                ("ch-2".into(), "# 第二章\n\n雨夜赶路。".into()),
            ],
        )
        .unwrap();

        let hits = search_chapters(&root, "林凡", 20).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].chapter_id, "ch-1");
        assert!(hits[0].snippet.contains("林凡"));

        let hits = search_chapters(&root, "%", 20).unwrap();
        assert!(hits.is_empty(), "LIKE 通配符必须被转义");
        let hits = search_chapters(&root, "第二章", 20).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].chapter_id, "ch-2");
    }

    #[test]
    fn json_is_blank_treats_whitespace_and_bom() {
        assert!(crate::error::json_is_blank(""));
        assert!(crate::error::json_is_blank("  \n\t"));
        assert!(crate::error::json_is_blank("\u{feff}"));
        assert!(!crate::error::json_is_blank("{}"));
    }
}
