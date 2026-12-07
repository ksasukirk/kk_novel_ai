//! 长篇生成基础模型：项目配置、章节合同、进度统计。
//! 代码路径: kk_novel_ai/src-tauri/src/longform/mod.rs
//!
//! 存储：作品自己的 `work.sqlite`
//! - longform_config：单行项目配置
//! - longform_contracts：章节合同 JSON
//! - longform_entities / longform_threads：后续状态库使用

pub mod pacing;

use crate::error::{AppError, AppResult};
use crate::storage::work_store;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

fn default_target_words() -> u64 {
    3_000_000
}
fn default_target_chapters() -> u32 {
    1000
}
fn default_planning_horizon() -> u32 {
    50
}
fn default_genre_pack() -> String {
    "auto".into()
}
fn default_update_cadence() -> String {
    "daily_2".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LongformConfig {
    pub enabled: bool,
    pub target_words: u64,
    pub target_chapters: u32,
    pub genre_pack: String,
    pub update_cadence: String,
    pub planning_horizon: u32,
    pub current_volume_id: Option<String>,
    /// 总成本预算（人民币，0=不限）
    pub budget_cny: f64,
    /// 单章成本上限（人民币，0=不限）
    pub chapter_budget_cny: f64,
    /// 单卷成本上限（人民币，0=不限）
    pub volume_budget_cny: f64,
    /// 状态备份保留章数
    pub backup_keep: u32,
}

impl Default for LongformConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            target_words: default_target_words(),
            target_chapters: default_target_chapters(),
            genre_pack: default_genre_pack(),
            update_cadence: default_update_cadence(),
            planning_horizon: default_planning_horizon(),
            current_volume_id: None,
            budget_cny: 0.0,
            chapter_budget_cny: 0.0,
            volume_budget_cny: 0.0,
            backup_keep: 100,
        }
    }
}

impl LongformConfig {
    fn normalized(mut self) -> Self {
        if self.target_words < 10_000 {
            self.target_words = default_target_words();
        }
        if self.target_chapters == 0 {
            self.target_chapters = default_target_chapters();
        }
        self.target_words = self.target_words.clamp(10_000, 100_000_000);
        self.target_chapters = self.target_chapters.clamp(1, 20_000);
        self.planning_horizon = self.planning_horizon.clamp(5, 200);
        if !self.budget_cny.is_finite() || self.budget_cny < 0.0 {
            self.budget_cny = 0.0;
        }
        if !self.chapter_budget_cny.is_finite() || self.chapter_budget_cny < 0.0 {
            self.chapter_budget_cny = 0.0;
        }
        if !self.volume_budget_cny.is_finite() || self.volume_budget_cny < 0.0 {
            self.volume_budget_cny = 0.0;
        }
        self.backup_keep = self.backup_keep.clamp(10, 1000);
        self.genre_pack = self.genre_pack.trim().to_string();
        if self.genre_pack.is_empty() {
            self.genre_pack = default_genre_pack();
        }
        self.update_cadence = self.update_cadence.trim().to_string();
        if self.update_cadence.is_empty() {
            self.update_cadence = default_update_cadence();
        }
        self.current_volume_id = self
            .current_volume_id
            .take()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        self
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct LongformProgress {
    pub chapters: i64,
    pub words: i64,
    pub target_chapters: u32,
    pub target_words: u64,
    pub contracts: i64,
    pub chapter_ratio: f64,
    pub word_ratio: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContractListItem {
    pub chapter_id: String,
    pub title: String,
    pub status: String,
    pub updated_at: String,
    pub quality: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContractRecord {
    pub chapter_id: String,
    pub status: String,
    pub updated_at: String,
    pub contract: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlanRecord {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub status: String,
    pub updated_at: String,
    pub plan: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct EntityRecord {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub updated_at: String,
    pub value: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct EventRecord {
    pub id: String,
    pub chapter_id: String,
    pub story_time: String,
    pub created_at: String,
    pub event: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadRecord {
    pub id: String,
    pub status: String,
    pub updated_at: String,
    pub thread: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct KnowledgeRecord {
    pub id: String,
    pub character: String,
    pub fact: String,
    pub chapter_id: String,
    pub updated_at: String,
    pub knowledge: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct SnapshotRecord {
    pub chapter_id: String,
    pub created_at: String,
    pub snapshot: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuditIssue {
    pub severity: String,
    pub code: String,
    pub message: String,
    pub evidence: String,
    pub suggestion: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeterministicAudit {
    pub chapter_id: String,
    pub chars: usize,
    pub p0: Vec<AuditIssue>,
    pub p1: Vec<AuditIssue>,
    pub metrics: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct QualityRecord {
    pub chapter_id: String,
    pub verdict: String,
    pub created_at: String,
    pub report: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct StateBackupRecord {
    pub chapter_id: String,
    pub created_at: String,
    pub snapshot: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct RollbackResult {
    pub chapter_id: String,
    pub entities: usize,
    pub threads: usize,
    pub knowledge: usize,
    pub removed_events: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct LongformMetrics {
    pub chapters: i64,
    pub words: i64,
    pub contracts: i64,
    pub committed: i64,
    pub planned: i64,
    pub entities: i64,
    pub events: i64,
    pub knowledge: i64,
    pub open_threads: i64,
    pub snapshots: i64,
    pub quality_total: i64,
    pub quality_pass: i64,
    pub quality_blocked: i64,
    pub avg_info_density: f64,
    pub avg_repeat_ratio: f64,
    pub avg_dialogue_ratio: f64,
    pub avg_action_ratio: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProbeResult {
    pub kind: String,
    pub query: String,
    pub answer: String,
    pub hits: Vec<Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StateSummary {
    pub entities: i64,
    pub events: i64,
    pub threads: i64,
    pub open_threads: i64,
    pub knowledge: i64,
    pub snapshots: i64,
    pub latest_snapshot: Option<SnapshotRecord>,
    pub open_thread_list: Vec<ThreadRecord>,
    pub entity_preview: Vec<EntityRecord>,
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

pub fn load_config(root: &Path) -> AppResult<LongformConfig> {
    let conn = work_store::open_work_db(root)?;
    let row: Option<String> = conn
        .query_row(
            "SELECT value_json FROM longform_config WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| AppError::msg(format!("load longform config: {e}")))?;
    let cfg = row
        .and_then(|text| serde_json::from_str::<LongformConfig>(&text).ok())
        .unwrap_or_default();
    Ok(cfg.normalized())
}

pub fn save_config(root: &Path, config: LongformConfig) -> AppResult<LongformConfig> {
    let cfg = config.normalized();
    let conn = work_store::open_work_db(root)?;
    let text = serde_json::to_string(&cfg)?;
    conn.execute(
        "INSERT INTO longform_config(id, value_json) VALUES(1, ?1)
         ON CONFLICT(id) DO UPDATE SET value_json = excluded.value_json",
        params![text],
    )
    .map_err(|e| AppError::msg(format!("save longform config: {e}")))?;
    Ok(cfg)
}

pub fn progress(root: &Path) -> AppResult<LongformProgress> {
    let cfg = load_config(root)?;
    let conn = work_store::open_work_db(root)?;
    let chapters: i64 = conn
        .query_row("SELECT COUNT(*) FROM chapters", [], |r| r.get(0))
        .unwrap_or(0);
    let words: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(length(content)), 0) FROM chapters",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let contracts: i64 = conn
        .query_row("SELECT COUNT(*) FROM longform_contracts", [], |r| r.get(0))
        .unwrap_or(0);
    Ok(LongformProgress {
        chapters,
        words,
        target_chapters: cfg.target_chapters,
        target_words: cfg.target_words,
        contracts,
        chapter_ratio: if cfg.target_chapters == 0 {
            0.0
        } else {
            (chapters as f64 / cfg.target_chapters as f64).min(1.0)
        },
        word_ratio: if cfg.target_words == 0 {
            0.0
        } else {
            (words as f64 / cfg.target_words as f64).min(1.0)
        },
    })
}

pub fn get_contract(root: &Path, chapter_id: &str) -> AppResult<Option<ContractRecord>> {
    let conn = work_store::open_work_db(root)?;
    let row = conn
        .query_row(
            "SELECT status, updated_at, value_json FROM longform_contracts WHERE chapter_id = ?1",
            params![chapter_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .optional()
        .map_err(|e| AppError::msg(format!("get longform contract: {e}")))?;
    Ok(row.map(|(status, updated_at, text)| ContractRecord {
        chapter_id: chapter_id.to_string(),
        status,
        updated_at,
        contract: serde_json::from_str(&text).unwrap_or(Value::Null),
    }))
}

/// 合同结构校验：拒绝明显坏数据，但允许空字段（生成器会补齐）。
pub fn validate_contract(value: &Value) -> AppResult<()> {
    if !value.is_object() {
        return Err(AppError::msg("contract must be a JSON object"));
    }
    for key in ["must_do", "must_not", "intended_state_delta", "thread_ops", "new_entities"] {
        if let Some(v) = value.get(key) {
            if !v.is_null() && !v.is_array() {
                return Err(AppError::msg(format!("contract.{key} must be an array")));
            }
        }
    }
    if let Some(v) = value.get("chapter_no") {
        if !v.is_null() && !v.is_number() && !v.is_string() {
            return Err(AppError::msg("contract.chapter_no must be number or string"));
        }
    }
    if let Some(v) = value.get("hook_type") {
        if !v.is_null() && !v.is_string() {
            return Err(AppError::msg("contract.hook_type must be string"));
        }
    }
    Ok(())
}

pub fn save_contract(
    root: &Path,
    chapter_id: &str,
    status: &str,
    contract: Value,
) -> AppResult<ContractRecord> {
    validate_contract(&contract)?;
    let id = chapter_id.trim();
    if id.is_empty() {
        return Err(AppError::msg("chapter_id is empty"));
    }
    let text = serde_json::to_string(&contract)?;
    if text.len() > 2_000_000 {
        return Err(AppError::msg("contract too large"));
    }
    let ts = now();
    let conn = work_store::open_work_db(root)?;
    conn.execute(
        "INSERT INTO longform_contracts(chapter_id, status, value_json, updated_at)
         VALUES(?1, ?2, ?3, ?4)
         ON CONFLICT(chapter_id) DO UPDATE SET
            status = excluded.status,
            value_json = excluded.value_json,
            updated_at = excluded.updated_at",
        params![id, status, text, ts],
    )
    .map_err(|e| AppError::msg(format!("save longform contract: {e}")))?;
    Ok(ContractRecord {
        chapter_id: id.to_string(),
        status: status.to_string(),
        updated_at: ts,
        contract,
    })
}

pub fn list_contracts(root: &Path) -> AppResult<Vec<ContractListItem>> {
    let conn = work_store::open_work_db(root)?;
    let mut stmt = conn
        .prepare(
            "SELECT c.chapter_id, COALESCE(ch.title, ''), c.status, c.updated_at,
                    COALESCE(q.verdict, '')
             FROM longform_contracts c
             LEFT JOIN chapters ch ON ch.id = c.chapter_id
             LEFT JOIN longform_quality q ON q.chapter_id = c.chapter_id
             ORDER BY ch.sort_order, c.updated_at",
        )
        .map_err(|e| AppError::msg(format!("list longform contracts: {e}")))?;
    let rows = stmt
        .query_map([], |r| {
            Ok(ContractListItem {
                chapter_id: r.get(0)?,
                title: r.get(1)?,
                status: r.get(2)?,
                updated_at: r.get(3)?,
                quality: r.get(4)?,
            })
        })
        .map_err(|e| AppError::msg(format!("list longform contracts: {e}")))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| AppError::msg(format!("list longform contracts: {e}")))?);
    }
    Ok(out)
}

pub fn save_plan(
    root: &Path,
    id: &str,
    kind: &str,
    title: &str,
    status: &str,
    plan: Value,
) -> AppResult<PlanRecord> {
    let id = id.trim();
    if id.is_empty() {
        return Err(AppError::msg("plan id is empty"));
    }
    let kind = kind.trim();
    let text = serde_json::to_string(&plan)?;
    if text.len() > 4_000_000 {
        return Err(AppError::msg("plan too large"));
    }
    let ts = now();
    let conn = work_store::open_work_db(root)?;
    conn.execute(
        "INSERT INTO longform_plans(id, kind, title, status, value_json, updated_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(id) DO UPDATE SET
            kind = excluded.kind,
            title = excluded.title,
            status = excluded.status,
            value_json = excluded.value_json,
            updated_at = excluded.updated_at",
        params![id, kind, title.trim(), status.trim(), text, ts],
    )
    .map_err(|e| AppError::msg(format!("save longform plan: {e}")))?;
    Ok(PlanRecord {
        id: id.to_string(),
        kind: kind.to_string(),
        title: title.trim().to_string(),
        status: status.trim().to_string(),
        updated_at: ts,
        plan,
    })
}

pub fn get_plan(root: &Path, id: &str) -> AppResult<Option<PlanRecord>> {
    let conn = work_store::open_work_db(root)?;
    let row = conn
        .query_row(
            "SELECT kind, title, status, updated_at, value_json FROM longform_plans WHERE id = ?1",
            params![id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            },
        )
        .optional()
        .map_err(|e| AppError::msg(format!("get longform plan: {e}")))?;
    Ok(row.map(|(kind, title, status, updated_at, text)| PlanRecord {
        id: id.to_string(),
        kind,
        title,
        status,
        updated_at,
        plan: serde_json::from_str(&text).unwrap_or(Value::Null),
    }))
}

pub fn list_plans(root: &Path, kind: &str) -> AppResult<Vec<PlanRecord>> {
    let conn = work_store::open_work_db(root)?;
    let kind = kind.trim();
    let mut out = Vec::new();
    if kind.is_empty() {
        let mut stmt = conn
            .prepare(
                "SELECT id, kind, title, status, updated_at, value_json
                 FROM longform_plans ORDER BY updated_at DESC",
            )
            .map_err(|e| AppError::msg(format!("list longform plans: {e}")))?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })
            .map_err(|e| AppError::msg(format!("list longform plans: {e}")))?;
        for row in rows {
            let (id, kind, title, status, updated_at, text) =
                row.map_err(|e| AppError::msg(format!("list longform plans: {e}")))?;
            out.push(PlanRecord {
                id,
                kind,
                title,
                status,
                updated_at,
                plan: serde_json::from_str(&text).unwrap_or(Value::Null),
            });
        }
    } else {
        let mut stmt = conn
            .prepare(
                "SELECT id, title, status, updated_at, value_json
                 FROM longform_plans WHERE kind = ?1 ORDER BY updated_at DESC",
            )
            .map_err(|e| AppError::msg(format!("list longform plans: {e}")))?;
        let rows = stmt
            .query_map(params![kind], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })
            .map_err(|e| AppError::msg(format!("list longform plans: {e}")))?;
        for row in rows {
            let (id, title, status, updated_at, text) =
                row.map_err(|e| AppError::msg(format!("list longform plans: {e}")))?;
            out.push(PlanRecord {
                id,
                kind: kind.to_string(),
                title,
                status,
                updated_at,
                plan: serde_json::from_str(&text).unwrap_or(Value::Null),
            });
        }
    }
    Ok(out)
}

fn stable_id(prefix: &str, name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, ':' | '/' | '\\' | '*' | '?' | '"' | '<' | '>' | '|'))
        .take(80)
        .collect();
    if cleaned.is_empty() {
        format!("{prefix}:{}", uuid::Uuid::new_v4())
    } else {
        format!("{prefix}:{cleaned}")
    }
}

pub fn upsert_entity(
    root: &Path,
    id: &str,
    kind: &str,
    name: &str,
    value: Value,
) -> AppResult<EntityRecord> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::msg("entity name is empty"));
    }
    let id = if id.trim().is_empty() {
        stable_id(kind.trim(), name)
    } else {
        id.trim().to_string()
    };
    let kind = kind.trim();
    let text = serde_json::to_string(&value)?;
    let ts = now();
    let conn = work_store::open_work_db(root)?;
    conn.execute(
        "INSERT INTO longform_entities(id, kind, name, value_json, updated_at)
         VALUES(?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(id) DO UPDATE SET
            kind = excluded.kind,
            name = excluded.name,
            value_json = excluded.value_json,
            updated_at = excluded.updated_at",
        params![id, kind, name, text, ts],
    )
    .map_err(|e| AppError::msg(format!("upsert entity: {e}")))?;
    Ok(EntityRecord {
        id,
        kind: kind.to_string(),
        name: name.to_string(),
        updated_at: ts,
        value,
    })
}

pub fn list_entities(root: &Path, kind: &str, limit: i64) -> AppResult<Vec<EntityRecord>> {
    let conn = work_store::open_work_db(root)?;
    let kind = kind.trim();
    let limit = limit.clamp(1, 5000);
    let mut out = Vec::new();
    if kind.is_empty() {
        let mut stmt = conn
            .prepare(
                "SELECT id, kind, name, updated_at, value_json FROM longform_entities
                 ORDER BY updated_at DESC LIMIT ?1",
            )
            .map_err(|e| AppError::msg(format!("list entities: {e}")))?;
        let rows = stmt
            .query_map(params![limit], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })
            .map_err(|e| AppError::msg(format!("list entities: {e}")))?;
        for row in rows {
            let (id, kind, name, updated_at, text) =
                row.map_err(|e| AppError::msg(format!("list entities: {e}")))?;
            out.push(EntityRecord {
                id,
                kind,
                name,
                updated_at,
                value: serde_json::from_str(&text).unwrap_or(Value::Null),
            });
        }
    } else {
        let mut stmt = conn
            .prepare(
                "SELECT id, kind, name, updated_at, value_json FROM longform_entities
                 WHERE kind = ?1 ORDER BY updated_at DESC LIMIT ?2",
            )
            .map_err(|e| AppError::msg(format!("list entities: {e}")))?;
        let rows = stmt
            .query_map(params![kind, limit], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })
            .map_err(|e| AppError::msg(format!("list entities: {e}")))?;
        for row in rows {
            let (id, kind, name, updated_at, text) =
                row.map_err(|e| AppError::msg(format!("list entities: {e}")))?;
            out.push(EntityRecord {
                id,
                kind,
                name,
                updated_at,
                value: serde_json::from_str(&text).unwrap_or(Value::Null),
            });
        }
    }
    Ok(out)
}

pub fn append_event(root: &Path, chapter_id: &str, value: Value) -> AppResult<EventRecord> {
    let id = uuid::Uuid::new_v4().to_string();
    let story_time = value
        .get("time")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let text = serde_json::to_string(&value)?;
    let ts = now();
    let conn = work_store::open_work_db(root)?;
    conn.execute(
        "INSERT INTO longform_events(id, chapter_id, story_time, value_json, created_at)
         VALUES(?1, ?2, ?3, ?4, ?5)",
        params![id, chapter_id.trim(), story_time, text, ts],
    )
    .map_err(|e| AppError::msg(format!("append event: {e}")))?;
    Ok(EventRecord {
        id,
        chapter_id: chapter_id.trim().to_string(),
        story_time,
        created_at: ts,
        event: value,
    })
}

pub fn list_events(root: &Path, chapter_id: &str, limit: i64) -> AppResult<Vec<EventRecord>> {
    let conn = work_store::open_work_db(root)?;
    let limit = limit.clamp(1, 5000);
    let mut out = Vec::new();
    if chapter_id.trim().is_empty() {
        let mut stmt = conn
            .prepare(
                "SELECT id, chapter_id, story_time, created_at, value_json FROM longform_events
                 ORDER BY created_at DESC LIMIT ?1",
            )
            .map_err(|e| AppError::msg(format!("list events: {e}")))?;
        let rows = stmt
            .query_map(params![limit], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })
            .map_err(|e| AppError::msg(format!("list events: {e}")))?;
        for row in rows {
            let (id, chapter_id, story_time, created_at, text) =
                row.map_err(|e| AppError::msg(format!("list events: {e}")))?;
            out.push(EventRecord {
                id,
                chapter_id,
                story_time,
                created_at,
                event: serde_json::from_str(&text).unwrap_or(Value::Null),
            });
        }
    } else {
        let mut stmt = conn
            .prepare(
                "SELECT id, chapter_id, story_time, created_at, value_json FROM longform_events
                 WHERE chapter_id = ?1 ORDER BY created_at DESC LIMIT ?2",
            )
            .map_err(|e| AppError::msg(format!("list events: {e}")))?;
        let rows = stmt
            .query_map(params![chapter_id.trim(), limit], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })
            .map_err(|e| AppError::msg(format!("list events: {e}")))?;
        for row in rows {
            let (id, chapter_id, story_time, created_at, text) =
                row.map_err(|e| AppError::msg(format!("list events: {e}")))?;
            out.push(EventRecord {
                id,
                chapter_id,
                story_time,
                created_at,
                event: serde_json::from_str(&text).unwrap_or(Value::Null),
            });
        }
    }
    Ok(out)
}

pub fn upsert_thread(
    root: &Path,
    id: &str,
    status: &str,
    value: Value,
) -> AppResult<ThreadRecord> {
    let title = value
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let id = if id.trim().is_empty() {
        stable_id("thread", title)
    } else {
        id.trim().to_string()
    };
    let status = if status.trim().is_empty() {
        "open"
    } else {
        status.trim()
    };
    let text = serde_json::to_string(&value)?;
    let ts = now();
    let conn = work_store::open_work_db(root)?;
    conn.execute(
        "INSERT INTO longform_threads(id, status, value_json, updated_at)
         VALUES(?1, ?2, ?3, ?4)
         ON CONFLICT(id) DO UPDATE SET
            status = excluded.status,
            value_json = excluded.value_json,
            updated_at = excluded.updated_at",
        params![id, status, text, ts],
    )
    .map_err(|e| AppError::msg(format!("upsert thread: {e}")))?;
    Ok(ThreadRecord {
        id,
        status: status.to_string(),
        updated_at: ts,
        thread: value,
    })
}

pub fn list_threads(root: &Path, status: &str, limit: i64) -> AppResult<Vec<ThreadRecord>> {
    let conn = work_store::open_work_db(root)?;
    let limit = limit.clamp(1, 5000);
    let status = status.trim();
    let mut out = Vec::new();
    if status.is_empty() {
        let mut stmt = conn
            .prepare(
                "SELECT id, status, updated_at, value_json FROM longform_threads
                 ORDER BY updated_at DESC LIMIT ?1",
            )
            .map_err(|e| AppError::msg(format!("list threads: {e}")))?;
        let rows = stmt
            .query_map(params![limit], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })
            .map_err(|e| AppError::msg(format!("list threads: {e}")))?;
        for row in rows {
            let (id, status, updated_at, text) =
                row.map_err(|e| AppError::msg(format!("list threads: {e}")))?;
            out.push(ThreadRecord {
                id,
                status,
                updated_at,
                thread: serde_json::from_str(&text).unwrap_or(Value::Null),
            });
        }
    } else {
        let mut stmt = conn
            .prepare(
                "SELECT id, status, updated_at, value_json FROM longform_threads
                 WHERE status = ?1 ORDER BY updated_at DESC LIMIT ?2",
            )
            .map_err(|e| AppError::msg(format!("list threads: {e}")))?;
        let rows = stmt
            .query_map(params![status, limit], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })
            .map_err(|e| AppError::msg(format!("list threads: {e}")))?;
        for row in rows {
            let (id, status, updated_at, text) =
                row.map_err(|e| AppError::msg(format!("list threads: {e}")))?;
            out.push(ThreadRecord {
                id,
                status,
                updated_at,
                thread: serde_json::from_str(&text).unwrap_or(Value::Null),
            });
        }
    }
    Ok(out)
}

pub fn upsert_knowledge(
    root: &Path,
    id: &str,
    character: &str,
    fact: &str,
    chapter_id: &str,
    value: Value,
) -> AppResult<KnowledgeRecord> {
    let character = character.trim();
    let fact = fact.trim();
    let id = if id.trim().is_empty() {
        stable_id("know", &format!("{character}|{fact}"))
    } else {
        id.trim().to_string()
    };
    let text = serde_json::to_string(&value)?;
    let ts = now();
    let conn = work_store::open_work_db(root)?;
    conn.execute(
        "INSERT INTO longform_knowledge(id, character, fact, chapter_id, value_json, updated_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(id) DO UPDATE SET
            character = excluded.character,
            fact = excluded.fact,
            chapter_id = excluded.chapter_id,
            value_json = excluded.value_json,
            updated_at = excluded.updated_at",
        params![id, character, fact, chapter_id.trim(), text, ts],
    )
    .map_err(|e| AppError::msg(format!("upsert knowledge: {e}")))?;
    Ok(KnowledgeRecord {
        id,
        character: character.to_string(),
        fact: fact.to_string(),
        chapter_id: chapter_id.trim().to_string(),
        updated_at: ts,
        knowledge: value,
    })
}

pub fn list_knowledge(root: &Path, character: &str, limit: i64) -> AppResult<Vec<KnowledgeRecord>> {
    let conn = work_store::open_work_db(root)?;
    let limit = limit.clamp(1, 5000);
    let character = character.trim();
    let mut out = Vec::new();
    if character.is_empty() {
        let mut stmt = conn
            .prepare(
                "SELECT id, character, fact, chapter_id, updated_at, value_json
                 FROM longform_knowledge ORDER BY updated_at DESC LIMIT ?1",
            )
            .map_err(|e| AppError::msg(format!("list knowledge: {e}")))?;
        let rows = stmt
            .query_map(params![limit], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })
            .map_err(|e| AppError::msg(format!("list knowledge: {e}")))?;
        for row in rows {
            let (id, character, fact, chapter_id, updated_at, text) =
                row.map_err(|e| AppError::msg(format!("list knowledge: {e}")))?;
            out.push(KnowledgeRecord {
                id,
                character,
                fact,
                chapter_id,
                updated_at,
                knowledge: serde_json::from_str(&text).unwrap_or(Value::Null),
            });
        }
    } else {
        let mut stmt = conn
            .prepare(
                "SELECT id, character, fact, chapter_id, updated_at, value_json
                 FROM longform_knowledge WHERE character = ?1 ORDER BY updated_at DESC LIMIT ?2",
            )
            .map_err(|e| AppError::msg(format!("list knowledge: {e}")))?;
        let rows = stmt
            .query_map(params![character, limit], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })
            .map_err(|e| AppError::msg(format!("list knowledge: {e}")))?;
        for row in rows {
            let (id, character, fact, chapter_id, updated_at, text) =
                row.map_err(|e| AppError::msg(format!("list knowledge: {e}")))?;
            out.push(KnowledgeRecord {
                id,
                character,
                fact,
                chapter_id,
                updated_at,
                knowledge: serde_json::from_str(&text).unwrap_or(Value::Null),
            });
        }
    }
    Ok(out)
}

pub fn save_snapshot(root: &Path, chapter_id: &str, value: Value) -> AppResult<SnapshotRecord> {
    let text = serde_json::to_string(&value)?;
    let ts = now();
    let conn = work_store::open_work_db(root)?;
    conn.execute(
        "INSERT INTO longform_snapshots(chapter_id, value_json, created_at)
         VALUES(?1, ?2, ?3)
         ON CONFLICT(chapter_id) DO UPDATE SET
            value_json = excluded.value_json,
            created_at = excluded.created_at",
        params![chapter_id.trim(), text, ts],
    )
    .map_err(|e| AppError::msg(format!("save snapshot: {e}")))?;
    Ok(SnapshotRecord {
        chapter_id: chapter_id.trim().to_string(),
        created_at: ts,
        snapshot: value,
    })
}

pub fn get_snapshot(root: &Path, chapter_id: &str) -> AppResult<Option<SnapshotRecord>> {
    let conn = work_store::open_work_db(root)?;
    let row = conn
        .query_row(
            "SELECT created_at, value_json FROM longform_snapshots WHERE chapter_id = ?1",
            params![chapter_id.trim()],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(|e| AppError::msg(format!("get snapshot: {e}")))?;
    Ok(row.map(|(created_at, text)| SnapshotRecord {
        chapter_id: chapter_id.trim().to_string(),
        created_at,
        snapshot: serde_json::from_str(&text).unwrap_or(Value::Null),
    }))
}

pub fn latest_plan(root: &Path, kind: &str) -> AppResult<Option<PlanRecord>> {
    Ok(list_plans(root, kind)?.into_iter().next())
}

pub fn clear_chapter_state(root: &Path, chapter_id: &str) -> AppResult<()> {
    let conn = work_store::open_work_db(root)?;
    conn.execute(
        "DELETE FROM longform_events WHERE chapter_id = ?1",
        params![chapter_id.trim()],
    )
    .map_err(|e| AppError::msg(format!("clear chapter events: {e}")))?;
    conn.execute(
        "DELETE FROM longform_knowledge WHERE chapter_id = ?1",
        params![chapter_id.trim()],
    )
    .map_err(|e| AppError::msg(format!("clear chapter knowledge: {e}")))?;
    Ok(())
}

pub fn state_summary(root: &Path) -> AppResult<StateSummary> {
    let conn = work_store::open_work_db(root)?;
    let entities: i64 = conn
        .query_row("SELECT COUNT(*) FROM longform_entities", [], |r| r.get(0))
        .unwrap_or(0);
    let events: i64 = conn
        .query_row("SELECT COUNT(*) FROM longform_events", [], |r| r.get(0))
        .unwrap_or(0);
    let threads: i64 = conn
        .query_row("SELECT COUNT(*) FROM longform_threads", [], |r| r.get(0))
        .unwrap_or(0);
    let open_threads: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM longform_threads WHERE status = 'open'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let knowledge: i64 = conn
        .query_row("SELECT COUNT(*) FROM longform_knowledge", [], |r| r.get(0))
        .unwrap_or(0);
    let snapshots: i64 = conn
        .query_row("SELECT COUNT(*) FROM longform_snapshots", [], |r| r.get(0))
        .unwrap_or(0);
    let latest_snapshot = conn
        .query_row(
            "SELECT chapter_id, created_at, value_json FROM longform_snapshots
             ORDER BY created_at DESC LIMIT 1",
            [],
            |r| {
                Ok(SnapshotRecord {
                    chapter_id: r.get(0)?,
                    created_at: r.get(1)?,
                    snapshot: serde_json::from_str(&r.get::<_, String>(2)?)
                        .unwrap_or(Value::Null),
                })
            },
        )
        .optional()
        .unwrap_or(None);
    let open_thread_list = list_threads(root, "open", 12)?;
    let entity_preview = list_entities(root, "", 12)?;
    Ok(StateSummary {
        entities,
        events,
        threads,
        open_threads,
        knowledge,
        snapshots,
        latest_snapshot,
        open_thread_list,
        entity_preview,
    })
}

fn text_bigrams(text: &str) -> Vec<String> {
    let chars: Vec<char> = text
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '，' | '。' | '；' | '：' | '、' | '！' | '？' | ',' | '.' | '!' | '?'))
        .collect();
    if chars.len() < 2 {
        return Vec::new();
    }
    chars
        .windows(2)
        .map(|w| w.iter().collect::<String>())
        .collect()
}

fn phrase_coverage(phrase: &str, text: &str) -> f64 {
    let phrase = phrase.trim();
    if phrase.is_empty() {
        return 1.0;
    }
    if phrase.chars().count() <= 8 {
        return if text.contains(phrase) { 1.0 } else { 0.0 };
    }
    let grams = text_bigrams(phrase);
    if grams.is_empty() {
        return if text.contains(phrase) { 1.0 } else { 0.0 };
    }
    let hit = grams.iter().filter(|g| text.contains(g.as_str())).count();
    hit as f64 / grams.len() as f64
}

fn ends_sentence(text: &str) -> bool {
    match text.trim().chars().last() {
        Some(c) => matches!(c, '。' | '！' | '？' | '…' | '」' | '』' | '"' | '”' | '）' | ')' | '.' | '!' | '?'),
        None => true,
    }
}

pub fn deterministic_audit(root: &Path, chapter_id: &str, text: &str) -> AppResult<DeterministicAudit> {
    let chapter_id = chapter_id.trim();
    let text = text.trim();
    let chars = text.chars().count();
    let mut p0: Vec<AuditIssue> = Vec::new();
    let mut p1: Vec<AuditIssue> = Vec::new();
    let Some(record) = get_contract(root, chapter_id)? else {
        p0.push(AuditIssue {
            severity: "p0".into(),
            code: "no_contract".into(),
            message: "本章没有章节合同".into(),
            evidence: String::new(),
            suggestion: "先按弧计划生成章节合同".into(),
        });
        return Ok(DeterministicAudit {
            chapter_id: chapter_id.to_string(),
            chars,
            p0,
            p1,
            metrics: serde_json::json!({"chars": chars}),
        });
    };
    let contract = record.contract;

    if let Some(pov) = contract.get("pov").and_then(|v| v.as_str()) {
        let pov = pov.trim();
        if !pov.is_empty() && !text.contains(pov) {
            p0.push(AuditIssue {
                severity: "p0".into(),
                code: "pov_missing".into(),
                message: format!("合同 POV「{pov}」在正文中未出现"),
                evidence: String::new(),
                suggestion: "补回 POV 角色的视角/在场".into(),
            });
        }
    }
    let must_do = contract
        .get("must_do")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut hit = 0usize;
    for item in &must_do {
        let phrase = item.as_str().unwrap_or("").trim();
        if phrase.is_empty() {
            continue;
        }
        let cov = phrase_coverage(phrase, text);
        if cov >= 0.5 {
            hit += 1;
        } else {
            p1.push(AuditIssue {
                severity: "p1".into(),
                code: "contract_missing".into(),
                message: format!("合同必达项在正文中覆盖较低（{:.0}%）", cov * 100.0),
                evidence: phrase.chars().take(48).collect(),
                suggestion: "按合同补写该事件；语义是否兑现由 LLM 审计复核".into(),
            });
        }
    }

    let must_not = contract
        .get("must_not")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut violated = 0usize;
    for item in &must_not {
        let phrase = item.as_str().unwrap_or("").trim();
        if phrase.chars().count() >= 3 && text.contains(phrase) {
            violated += 1;
            p0.push(AuditIssue {
                severity: "p0".into(),
                code: "must_not_violated".into(),
                message: "正文出现合同禁止项".into(),
                evidence: phrase.chars().take(48).collect(),
                suggestion: "删除或改写该段".into(),
            });
        }
    }

    let target = contract
        .get("word_target")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;
    if target > 0 && chars < (target as f64 * 0.6) as usize {
        p1.push(AuditIssue {
            severity: "p1".into(),
            code: "length_short".into(),
            message: format!("正文 {chars} 字，明显低于目标 {target}"),
            evidence: String::new(),
            suggestion: "在同一场景补足过程/感官/对白".into(),
        });
    }
    if !ends_sentence(text) {
        p1.push(AuditIssue {
            severity: "p1".into(),
            code: "incomplete".into(),
            message: "正文结尾停在半句".into(),
            evidence: text.chars().rev().take(30).collect::<String>().chars().rev().collect(),
            suggestion: "补完当前句再停".into(),
        });
    }
    let hook = contract.get("hook").and_then(|v| v.as_str()).unwrap_or("").trim();
    let tail: String = text.chars().rev().take(800).collect::<String>().chars().rev().collect();
    let hook_hit = if hook.is_empty() {
        true
    } else {
        phrase_coverage(hook, &tail) >= 0.5
    };
    if !hook_hit {
        p1.push(AuditIssue {
            severity: "p1".into(),
            code: "hook_missing".into(),
            message: "结尾钩子可能与合同不一致".into(),
            evidence: hook.chars().take(48).collect(),
            suggestion: "把结尾改到合同钩子上".into(),
        });
    }
    let paragraphs: Vec<&str> = text
        .split("\n\n")
        .map(|p| p.trim())
        .filter(|p| p.chars().count() >= 30)
        .collect();
    let mut duplicate = false;
    for i in 0..paragraphs.len() {
        for j in (i + 1)..paragraphs.len() {
            if paragraphs[i] == paragraphs[j] {
                duplicate = true;
                break;
            }
        }
        if duplicate {
            break;
        }
    }
    if duplicate {
        p1.push(AuditIssue {
            severity: "p1".into(),
            code: "repetition".into(),
            message: "正文出现重复段落".into(),
            evidence: String::new(),
            suggestion: "删除重复段或改写".into(),
        });
    }

    Ok(DeterministicAudit {
        chapter_id: chapter_id.to_string(),
        chars,
        p0,
        p1,
        metrics: serde_json::json!({
            "chars": chars,
            "must_do_hit": hit,
            "must_do_total": must_do.len(),
            "must_not_hit": violated,
            "hook_hit": hook_hit,
        }),
    })
}

pub fn save_quality(
    root: &Path,
    chapter_id: &str,
    verdict: &str,
    report: Value,
) -> AppResult<QualityRecord> {
    let text = serde_json::to_string(&report)?;
    let ts = now();
    let conn = work_store::open_work_db(root)?;
    conn.execute(
        "INSERT INTO longform_quality(chapter_id, verdict, value_json, created_at)
         VALUES(?1, ?2, ?3, ?4)
         ON CONFLICT(chapter_id) DO UPDATE SET
            verdict = excluded.verdict,
            value_json = excluded.value_json,
            created_at = excluded.created_at",
        params![chapter_id.trim(), verdict.trim(), text, ts],
    )
    .map_err(|e| AppError::msg(format!("save quality: {e}")))?;
    Ok(QualityRecord {
        chapter_id: chapter_id.trim().to_string(),
        verdict: verdict.trim().to_string(),
        created_at: ts,
        report,
    })
}

pub fn get_quality(root: &Path, chapter_id: &str) -> AppResult<Option<QualityRecord>> {
    let conn = work_store::open_work_db(root)?;
    let row = conn
        .query_row(
            "SELECT verdict, created_at, value_json FROM longform_quality WHERE chapter_id = ?1",
            params![chapter_id.trim()],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)),
        )
        .optional()
        .map_err(|e| AppError::msg(format!("get quality: {e}")))?;
    Ok(row.map(|(verdict, created_at, text)| QualityRecord {
        chapter_id: chapter_id.trim().to_string(),
        verdict,
        created_at,
        report: serde_json::from_str(&text).unwrap_or(Value::Null),
    }))
}

pub fn metrics(root: &Path) -> AppResult<LongformMetrics> {
    let conn = work_store::open_work_db(root)?;
    let one = |sql: &str| -> i64 {
        conn.query_row(sql, [], |r| r.get(0)).unwrap_or(0)
    };
    let chapters = one("SELECT COUNT(*) FROM chapters");
    let words = conn
        .query_row(
            "SELECT COALESCE(SUM(length(content)), 0) FROM chapters",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let contracts = one("SELECT COUNT(*) FROM longform_contracts");
    let committed = one("SELECT COUNT(*) FROM longform_contracts WHERE status = 'committed'");
    let planned = one("SELECT COUNT(*) FROM longform_contracts WHERE status != 'committed'");
    let entities = one("SELECT COUNT(*) FROM longform_entities");
    let events = one("SELECT COUNT(*) FROM longform_events");
    let knowledge = one("SELECT COUNT(*) FROM longform_knowledge");
    let open_threads = one("SELECT COUNT(*) FROM longform_threads WHERE status = 'open'");
    let snapshots = one("SELECT COUNT(*) FROM longform_snapshots");
    let quality_total = one("SELECT COUNT(*) FROM longform_quality");
    let quality_pass = one("SELECT COUNT(*) FROM longform_quality WHERE verdict = 'pass'");
    let quality_blocked = one("SELECT COUNT(*) FROM longform_quality WHERE verdict = 'blocked'");

    let mut info_sum = 0.0f64;
    let mut repeat_sum = 0.0f64;
    let mut dialogue_sum = 0.0f64;
    let mut action_sum = 0.0f64;
    let mut samples = 0usize;
    let mut stmt = conn
        .prepare("SELECT value_json FROM longform_quality")
        .map_err(|e| AppError::msg(format!("metrics quality: {e}")))?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| AppError::msg(format!("metrics quality: {e}")))?;
    for row in rows {
        let text = row.map_err(|e| AppError::msg(format!("metrics quality: {e}")))?;
        let Ok(value) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        let Some(metrics) = value.get("pacing").and_then(|p| p.get("metrics")) else {
            continue;
        };
        if let Some(v) = metrics.get("info_density").and_then(|v| v.as_f64()) {
            info_sum += v;
        }
        if let Some(v) = metrics.get("repeat_ratio").and_then(|v| v.as_f64()) {
            repeat_sum += v;
        }
        if let Some(v) = metrics.get("dialogue_ratio").and_then(|v| v.as_f64()) {
            dialogue_sum += v;
        }
        if let Some(v) = metrics.get("action_ratio").and_then(|v| v.as_f64()) {
            action_sum += v;
        }
        samples += 1;
    }
    Ok(LongformMetrics {
        chapters,
        words,
        contracts,
        committed,
        planned,
        entities,
        events,
        knowledge,
        open_threads,
        snapshots,
        quality_total,
        quality_pass,
        quality_blocked,
        avg_info_density: if samples == 0 { 0.0 } else { info_sum / samples as f64 },
        avg_repeat_ratio: if samples == 0 { 0.0 } else { repeat_sum / samples as f64 },
        avg_dialogue_ratio: if samples == 0 { 0.0 } else { dialogue_sum / samples as f64 },
        avg_action_ratio: if samples == 0 { 0.0 } else { action_sum / samples as f64 },
    })
}

fn hit_text(value: &Value) -> String {
    let state = value
        .get("state")
        .or_else(|| value.get("value").and_then(|v| v.get("state")));
    if let Some(state) = state {
        if let Some(loc) = state
            .get("location")
            .or_else(|| state.get("位置"))
            .and_then(|v| v.as_str())
        {
            return loc.to_string();
        }
        if let Some(power) = state
            .get("power")
            .or_else(|| state.get("境界"))
            .and_then(|v| v.as_str())
        {
            return power.to_string();
        }
    }
    value
        .get("title")
        .or_else(|| value.get("name"))
        .or_else(|| value.get("value").and_then(|v| v.get("name")))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

pub fn probe(root: &Path, kind: &str, query: &str) -> AppResult<ProbeResult> {
    let kind = kind.trim().to_ascii_lowercase();
    let q = query.trim();
    let mut hits: Vec<Value> = Vec::new();
    let mut answer = String::new();
    match kind.as_str() {
        "where" | "location" => {
            for e in list_entities(root, "", 1000)? {
                if q.is_empty() || e.name.contains(q) || e.value.to_string().contains(q) {
                    hits.push(serde_json::to_value(&e)?);
                }
            }
            if let Some(first) = hits.first() {
                answer = hit_text(first);
            }
        }
        "power" | "power_level" => {
            for e in list_entities(root, "", 1000)? {
                if q.is_empty() || e.name.contains(q) {
                    hits.push(serde_json::to_value(&e)?);
                }
            }
            if let Some(first) = hits.first() {
                answer = hit_text(first);
            }
        }
        "knows" | "knowledge" => {
            for k in list_knowledge(root, "", 1000)? {
                if q.is_empty()
                    || k.character.contains(q)
                    || k.fact.contains(q)
                    || k.knowledge.to_string().contains(q)
                {
                    hits.push(serde_json::to_value(&k)?);
                }
            }
            if let Some(first) = hits.first() {
                answer = first
                    .get("fact")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
            }
        }
        "threads" | "open_threads" => {
            for t in list_threads(root, "open", 1000)? {
                if q.is_empty() || t.thread.to_string().contains(q) {
                    hits.push(serde_json::to_value(&t)?);
                }
            }
            if let Some(first) = hits.first() {
                answer = first
                    .get("thread")
                    .and_then(|v| v.get("title"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
            }
        }
        "snapshot" => {
            let s = state_summary(root)?.latest_snapshot;
            if let Some(s) = s {
                hits.push(serde_json::to_value(&s)?);
                answer = s.created_at;
            }
        }
        "contracts" => {
            for c in list_contracts(root)? {
                if q.is_empty() || c.status.contains(q) || c.title.contains(q) {
                    hits.push(serde_json::to_value(&c)?);
                }
            }
            if let Some(first) = hits.first() {
                answer = first
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
            }
        }
        _ => {
            return Err(AppError::msg(format!("unknown probe kind: {kind}")));
        }
    }
    if answer.is_empty() && hits.is_empty() {
        answer = "未找到".into();
    }
    Ok(ProbeResult {
        kind,
        query: q.to_string(),
        answer,
        hits,
    })
}

/// 只保留最近 N 章的状态备份，控制 1000 章项目的磁盘占用。
pub fn prune_state_backups(root: &Path, keep: usize) -> AppResult<usize> {
    let keep = keep.max(1) as i64;
    let conn = work_store::open_work_db(root)?;
    let removed = conn
        .execute(
            "DELETE FROM longform_state_backups
             WHERE chapter_id NOT IN (
                SELECT b.chapter_id FROM longform_state_backups b
                LEFT JOIN chapters ch ON ch.id = b.chapter_id
                ORDER BY COALESCE(ch.sort_order, 999999) DESC
                LIMIT ?1
             )",
            params![keep],
        )
        .map_err(|e| AppError::msg(format!("prune state backups: {e}")))?;
    Ok(removed)
}

pub fn save_state_backup(root: &Path, chapter_id: &str) -> AppResult<StateBackupRecord> {
    let entities = list_entities(root, "", 20_000)?;
    let threads = list_threads(root, "", 20_000)?;
    let knowledge = list_knowledge(root, "", 20_000)?;
    let snapshot = serde_json::json!({
        "entities": entities,
        "threads": threads,
        "knowledge": knowledge,
    });
    let text = serde_json::to_string(&snapshot)?;
    let ts = now();
    let conn = work_store::open_work_db(root)?;
    conn.execute(
        "INSERT INTO longform_state_backups(chapter_id, value_json, created_at)
         VALUES(?1, ?2, ?3)
         ON CONFLICT(chapter_id) DO UPDATE SET
            value_json = excluded.value_json,
            created_at = excluded.created_at",
        params![chapter_id.trim(), text, ts],
    )
    .map_err(|e| AppError::msg(format!("save state backup: {e}")))?;
    let keep = load_config(root)
        .map(|c| c.backup_keep as usize)
        .unwrap_or(100);
    let _ = prune_state_backups(root, keep);
    Ok(StateBackupRecord {
        chapter_id: chapter_id.trim().to_string(),
        created_at: ts,
        snapshot,
    })
}

pub fn get_state_backup(root: &Path, chapter_id: &str) -> AppResult<Option<StateBackupRecord>> {
    let conn = work_store::open_work_db(root)?;
    let row = conn
        .query_row(
            "SELECT created_at, value_json FROM longform_state_backups WHERE chapter_id = ?1",
            params![chapter_id.trim()],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(|e| AppError::msg(format!("get state backup: {e}")))?;
    Ok(row.map(|(created_at, text)| StateBackupRecord {
        chapter_id: chapter_id.trim().to_string(),
        created_at,
        snapshot: serde_json::from_str(&text).unwrap_or(Value::Null),
    }))
}

pub fn rollback_to(root: &Path, chapter_id: &str) -> AppResult<RollbackResult> {
    let Some(backup) = get_state_backup(root, chapter_id)? else {
        return Err(AppError::msg("no state backup for this chapter"));
    };
    let entities = backup
        .snapshot
        .get("entities")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let threads = backup
        .snapshot
        .get("threads")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let knowledge = backup
        .snapshot
        .get("knowledge")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let conn = work_store::open_work_db(root)?;
    let tx = conn
        .unchecked_transaction()
        .map_err(|e| AppError::msg(format!("rollback tx: {e}")))?;
    tx.execute("DELETE FROM longform_entities", [])
        .map_err(|e| AppError::msg(format!("rollback entities: {e}")))?;
    tx.execute("DELETE FROM longform_threads", [])
        .map_err(|e| AppError::msg(format!("rollback threads: {e}")))?;
    tx.execute("DELETE FROM longform_knowledge", [])
        .map_err(|e| AppError::msg(format!("rollback knowledge: {e}")))?;

    for e in &entities {
        let id = e.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let kind = e.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        let name = e.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let updated_at = e.get("updated_at").and_then(|v| v.as_str()).unwrap_or("");
        let value = e.get("value").cloned().unwrap_or(Value::Null);
        tx.execute(
            "INSERT INTO longform_entities(id, kind, name, value_json, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5)",
            params![id, kind, name, value.to_string(), updated_at],
        )
        .map_err(|e| AppError::msg(format!("rollback entity insert: {e}")))?;
    }
    for t in &threads {
        let id = t.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let status = t.get("status").and_then(|v| v.as_str()).unwrap_or("open");
        let updated_at = t.get("updated_at").and_then(|v| v.as_str()).unwrap_or("");
        let value = t.get("thread").cloned().unwrap_or(Value::Null);
        tx.execute(
            "INSERT INTO longform_threads(id, status, value_json, updated_at)
             VALUES(?1, ?2, ?3, ?4)",
            params![id, status, value.to_string(), updated_at],
        )
        .map_err(|e| AppError::msg(format!("rollback thread insert: {e}")))?;
    }
    for k in &knowledge {
        let id = k.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let character = k.get("character").and_then(|v| v.as_str()).unwrap_or("");
        let fact = k.get("fact").and_then(|v| v.as_str()).unwrap_or("");
        let ch = k.get("chapter_id").and_then(|v| v.as_str()).unwrap_or("");
        let updated_at = k.get("updated_at").and_then(|v| v.as_str()).unwrap_or("");
        let value = k.get("knowledge").cloned().unwrap_or(Value::Null);
        tx.execute(
            "INSERT INTO longform_knowledge(id, character, fact, chapter_id, value_json, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, character, fact, ch, value.to_string(), updated_at],
        )
        .map_err(|e| AppError::msg(format!("rollback knowledge insert: {e}")))?;
    }

    let target_order: Option<i64> = tx
        .query_row(
            "SELECT sort_order FROM chapters WHERE id = ?1",
            params![chapter_id.trim()],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| AppError::msg(format!("rollback order: {e}")))?;
    let mut removed_events = 0usize;
    if let Some(order) = target_order {
        removed_events = tx
            .execute(
                "DELETE FROM longform_events WHERE chapter_id IN
                 (SELECT id FROM chapters WHERE sort_order > ?1)",
                params![order],
            )
            .unwrap_or(0);
        let _ = tx.execute(
            "DELETE FROM longform_snapshots WHERE chapter_id IN
             (SELECT id FROM chapters WHERE sort_order > ?1)",
            params![order],
        );
        let _ = tx.execute(
            "DELETE FROM longform_quality WHERE chapter_id IN
             (SELECT id FROM chapters WHERE sort_order > ?1)",
            params![order],
        );
        let _ = tx.execute(
            "DELETE FROM longform_state_backups WHERE chapter_id IN
             (SELECT id FROM chapters WHERE sort_order > ?1)",
            params![order],
        );
        // 后续章合同退回到 planned，提示需要重跑；正文不删除。
        let _ = tx.execute(
            "UPDATE longform_contracts SET status = 'planned' WHERE chapter_id IN
             (SELECT id FROM chapters WHERE sort_order > ?1)",
            params![order],
        );
    }
    tx.commit()
        .map_err(|e| AppError::msg(format!("rollback commit: {e}")))?;
    Ok(RollbackResult {
        chapter_id: chapter_id.trim().to_string(),
        entities: entities.len(),
        threads: threads.len(),
        knowledge: knowledge.len(),
        removed_events,
    })
}

pub fn get_volume_cost(root: &Path, volume_id: &str) -> AppResult<f64> {
    let conn = work_store::open_work_db(root)?;
    let cost: Option<f64> = conn
        .query_row(
            "SELECT cost_cny FROM longform_volume_costs WHERE volume_id = ?1",
            params![volume_id.trim()],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| AppError::msg(format!("get volume cost: {e}")))?;
    Ok(cost.unwrap_or(0.0))
}

pub fn add_volume_cost(root: &Path, volume_id: &str, cost: f64) -> AppResult<f64> {
    if volume_id.trim().is_empty() || !cost.is_finite() || cost <= 0.0 {
        return get_volume_cost(root, volume_id);
    }
    let conn = work_store::open_work_db(root)?;
    let ts = now();
    conn.execute(
        "INSERT INTO longform_volume_costs(volume_id, cost_cny, updated_at)
         VALUES(?1, ?2, ?3)
         ON CONFLICT(volume_id) DO UPDATE SET
            cost_cny = longform_volume_costs.cost_cny + excluded.cost_cny,
            updated_at = excluded.updated_at",
        params![volume_id.trim(), cost, ts],
    )
    .map_err(|e| AppError::msg(format!("add volume cost: {e}")))?;
    get_volume_cost(root, volume_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;
    use std::fs;

    fn temp_root(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("kk_longform_{tag}_{nanos}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn volume_cost_accumulates() {
        let root = temp_root("volume_cost");
        assert!((get_volume_cost(&root, "v1").unwrap() - 0.0).abs() < 1e-9);
        let a = add_volume_cost(&root, "v1", 0.12).unwrap();
        let b = add_volume_cost(&root, "v1", 0.08).unwrap();
        assert!((a - 0.12).abs() < 1e-9, "{a}");
        assert!((b - 0.20).abs() < 1e-9, "{b}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn contract_validation_rejects_bad_arrays() {
        let bad = serde_json::json!({"must_do": "不是数组"});
        let root = temp_root("contract_validation");
        assert!(save_contract(&root, "ch-x", "planned", bad).is_err());
        let ok = serde_json::json!({"must_do": ["A"], "chapter_no": 1});
        assert!(validate_contract(&ok).is_ok());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn config_roundtrip_and_normalize() {
        let root = temp_root("config");
        let cfg = LongformConfig {
            enabled: true,
            target_words: 3_000_000,
            target_chapters: 1000,
            genre_pack: "xuanhuan".into(),
            update_cadence: "daily_2".into(),
            planning_horizon: 50,
            current_volume_id: None,
            budget_cny: 0.0,
            chapter_budget_cny: 0.0,
            volume_budget_cny: 0.0,
            backup_keep: 100,
        };
        let saved = save_config(&root, cfg).unwrap();
        let loaded = load_config(&root).unwrap();
        assert!(loaded.enabled);
        assert_eq!(loaded.target_chapters, 1000);
        assert_eq!(loaded.genre_pack, "xuanhuan");
        assert_eq!(saved.planning_horizon, 50);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn contract_roundtrip() {
        let root = temp_root("contract");
        let value = serde_json::json!({"chapter_no": 1, "must_do": ["test"]});
        save_contract(&root, "ch-1", "planned", value.clone()).unwrap();
        let got = get_contract(&root, "ch-1").unwrap().unwrap();
        assert_eq!(got.status, "planned");
        assert_eq!(got.contract["chapter_no"], 1);
        let list = list_contracts(&root).unwrap();
        assert_eq!(list.len(), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn plan_roundtrip_and_filter() {
        let root = temp_root("plan");
        save_plan(
            &root,
            "volume:1",
            "volume",
            "第一卷",
            "planned",
            serde_json::json!({"volume": {"index": 1}}),
        )
        .unwrap();
        save_plan(
            &root,
            "arc:1:1",
            "arc",
            "第一弧",
            "planned",
            serde_json::json!({"arcs": []}),
        )
        .unwrap();
        let got = get_plan(&root, "volume:1").unwrap().unwrap();
        assert_eq!(got.kind, "volume");
        assert_eq!(got.plan["volume"]["index"], 1);
        let volumes = list_plans(&root, "volume").unwrap();
        assert_eq!(volumes.len(), 1);
        let all = list_plans(&root, "").unwrap();
        assert_eq!(all.len(), 2);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn state_backup_prune_keeps_latest_chapters() {
        let root = temp_root("backup_prune");
        {
            let conn = work_store::open_work_db(&root).unwrap();
            for i in 0..5 {
                conn.execute(
                    "INSERT INTO chapters(id, file, title, sort_order) VALUES(?1, ?2, ?3, ?4)",
                    params![
                        format!("ch-{i}"),
                        format!("{i}.md"),
                        format!("第{i}章"),
                        i as i64
                    ],
                )
                .unwrap();
            }
        }
        for i in 0..5 {
            save_state_backup(&root, &format!("ch-{i}")).unwrap();
        }
        let removed = prune_state_backups(&root, 2).unwrap();
        assert_eq!(removed, 3);
        let conn = work_store::open_work_db(&root).unwrap();
        let mut stmt = conn
            .prepare("SELECT chapter_id FROM longform_state_backups ORDER BY chapter_id")
            .unwrap();
        let ids: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(ids, vec!["ch-3".to_string(), "ch-4".to_string()]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn state_rollback_restores_entity_and_drops_later_events() {
        let root = temp_root("rollback");
        {
            let conn = work_store::open_work_db(&root).unwrap();
            conn.execute(
                "INSERT INTO chapters(id, file, title, sort_order) VALUES('ch-1','1.md','一',0)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO chapters(id, file, title, sort_order) VALUES('ch-2','2.md','二',1)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO longform_contracts(chapter_id, status, value_json, updated_at)
                 VALUES('ch-2', 'committed', '{}', '2026-01-01')",
                [],
            )
            .unwrap();
        }
        upsert_entity(
            &root,
            "",
            "character",
            "林凡",
            serde_json::json!({"state": {"power": "炼气一层"}}),
        )
        .unwrap();
        save_state_backup(&root, "ch-1").unwrap();

        upsert_entity(
            &root,
            "",
            "character",
            "林凡",
            serde_json::json!({"state": {"power": "炼气九层"}}),
        )
        .unwrap();
        append_event(
            &root,
            "ch-2",
            serde_json::json!({"time": "第二天", "result": "越级"}),
        )
        .unwrap();
        assert_eq!(list_events(&root, "ch-2", 10).unwrap().len(), 1);

        let r = rollback_to(&root, "ch-1").unwrap();
        assert_eq!(r.entities, 1);
        assert_eq!(r.removed_events, 1);
        let entities = list_entities(&root, "", 10).unwrap();
        assert_eq!(entities.len(), 1);
        assert_eq!(entities[0].value["state"]["power"], "炼气一层");
        assert_eq!(list_events(&root, "ch-2", 10).unwrap().len(), 0);
        let conn = work_store::open_work_db(&root).unwrap();
        let status: String = conn
            .query_row(
                "SELECT status FROM longform_contracts WHERE chapter_id = 'ch-2'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(status, "planned");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn thousand_chapter_metrics_smoke() {
        let root = temp_root("thousand");
        {
            let conn = work_store::open_work_db(&root).unwrap();
            let tx = conn.unchecked_transaction().unwrap();
            for i in 0..1000 {
                let cid = format!("ch-{i}");
                tx.execute(
                    "INSERT INTO chapters(id, file, title, summary, status, content, sort_order)
                     VALUES(?1, ?2, ?3, '', 'outline_complete', ?4, ?5)",
                    params![
                        cid,
                        format!("{i}.md"),
                        format!("第{}章", i + 1),
                        "字".repeat(1200),
                        i as i64
                    ],
                )
                .unwrap();
                tx.execute(
                    "INSERT INTO longform_contracts(chapter_id, status, value_json, updated_at)
                     VALUES(?1, 'committed', ?2, '2026-01-01')",
                    params![
                        &cid,
                        serde_json::json!({
                            "chapter_no": i + 1,
                            "hook_type": if i % 2 == 0 { "crisis" } else { "reward" },
                            "payoff": if i % 3 == 0 { "打脸" } else { "" }
                        })
                        .to_string()
                    ],
                )
                .unwrap();
                tx.execute(
                    "INSERT INTO longform_quality(chapter_id, verdict, value_json, created_at)
                     VALUES(?1, 'pass', ?2, '2026-01-01')",
                    params![
                        &cid,
                        serde_json::json!({
                            "pacing": {"metrics": {"info_density": 0.7, "repeat_ratio": 0.1}}
                        })
                        .to_string()
                    ],
                )
                .unwrap();
            }
            tx.commit().unwrap();
        }
        let started = std::time::Instant::now();
        let m = metrics(&root).unwrap();
        assert_eq!(m.chapters, 1000);
        assert_eq!(m.contracts, 1000);
        assert_eq!(m.committed, 1000);
        assert_eq!(m.quality_total, 1000);
        assert_eq!(m.words, 1_200_000);
        assert!((m.avg_info_density - 0.7).abs() < 0.001);
        let elapsed = started.elapsed();
        assert!(
            elapsed.as_secs() < 5,
            "1000 chapter metrics too slow: {elapsed:?}"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn pacing_slots_cover_golden_three_and_climax() {
        assert_eq!(pacing::slot_for(1, "xuanhuan").slot, "golden_1");
        assert!(pacing::slot_for(2, "xuanhuan").payoff_required);
        assert_eq!(pacing::slot_for(3, "xuanhuan").slot, "golden_3");
        assert_eq!(pacing::slot_for(5, "xuanhuan").slot, "small_climax");
        assert_eq!(pacing::slot_for(15, "xuanhuan").slot, "mid_climax");
        assert_eq!(pacing::slot_for(4, "xuanhuan").slot, "normal");
        assert_eq!(
            pacing::slot_for_with_volume(10, "xuanhuan", true).slot,
            "volume_climax"
        );
    }

    #[test]
    fn pacing_detects_hook_repeat_and_payoff_gap() {        let root = temp_root("pacing");
        for i in 1..=4 {
            save_contract(
                &root,
                &format!("ch-{i}"),
                "planned",
                serde_json::json!({
                    "chapter_no": i,
                    "hook_type": "crisis",
                    "payoff": "",
                    "word_target": 100
                }),
            )
            .unwrap();
        }
        let audit = pacing::audit(
            &root,
            "ch-4",
            "他推开门，看见长廊尽头站着一个人。",
            "xuanhuan",
        )
        .unwrap();
        let codes: Vec<&str> = audit.issues.iter().map(|i| i.code.as_str()).collect();
        assert!(codes.contains(&"hook_repeat"), "{codes:?}");
        assert!(codes.contains(&"no_payoff"), "{codes:?}");
        assert_eq!(audit.profile.payoff_every, 3);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn deterministic_audit_and_quality_roundtrip() {
        let root = temp_root("audit");
        save_contract(
            &root,
            "ch-audit",
            "planned",
            serde_json::json!({
                "pov": "林凡",
                "must_do": ["击败王虎"],
                "must_not": ["杀死长老"],
                "word_target": 10,
                "hook": "长老看见玉佩"
            }),
        )
        .unwrap();

        let ok = deterministic_audit(&root, "ch-audit", "林凡击败王虎，长老看见玉佩。").unwrap();
        assert!(ok.p0.is_empty(), "{:?}", ok.p0);

        let bad = deterministic_audit(&root, "ch-audit", "林凡转身离开。").unwrap();
        assert!(
            bad.p1.iter().any(|i| i.code == "contract_missing"),
            "{:?}",
            bad.p1
        );

        save_quality(
            &root,
            "ch-audit",
            "blocked",
            serde_json::json!({"p0": [{"code": "contract_missing"}]}),
        )
        .unwrap();
        let q = get_quality(&root, "ch-audit").unwrap().unwrap();
        assert_eq!(q.verdict, "blocked");
        assert_eq!(q.report["p0"][0]["code"], "contract_missing");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn state_roundtrip_and_summary() {        let root = temp_root("state");
        upsert_entity(
            &root,
            "",
            "character",
            "林凡",
            serde_json::json!({"state": {"power": "炼气七层"}}),
        )
        .unwrap();
        append_event(
            &root,
            "ch-1",
            serde_json::json!({"time": "第一天", "result": "赢下比试"}),
        )
        .unwrap();
        upsert_thread(
            &root,
            "",
            "open",
            serde_json::json!({"title": "家族玉佩", "plant_chapter": 1}),
        )
        .unwrap();
        upsert_knowledge(
            &root,
            "",
            "林凡",
            "长老开始怀疑身份",
            "ch-1",
            serde_json::json!({"source": "演武场"}),
        )
        .unwrap();
        save_snapshot(
            &root,
            "ch-1",
            serde_json::json!({"chapter_no": 1, "summary": "开局"}),
        )
        .unwrap();

        assert_eq!(list_entities(&root, "", 10).unwrap().len(), 1);
        assert_eq!(list_events(&root, "ch-1", 10).unwrap().len(), 1);
        assert_eq!(list_threads(&root, "open", 10).unwrap().len(), 1);
        assert_eq!(list_knowledge(&root, "林凡", 10).unwrap().len(), 1);
        assert!(get_snapshot(&root, "ch-1").unwrap().is_some());

        let s = state_summary(&root).unwrap();
        assert_eq!(s.entities, 1);
        assert_eq!(s.events, 1);
        assert_eq!(s.open_threads, 1);
        assert_eq!(s.knowledge, 1);
        assert_eq!(s.snapshots, 1);
        assert!(s.latest_snapshot.is_some());

        clear_chapter_state(&root, "ch-1").unwrap();
        assert_eq!(list_events(&root, "ch-1", 10).unwrap().len(), 0);
        assert_eq!(list_knowledge(&root, "林凡", 10).unwrap().len(), 0);
        let _ = fs::remove_dir_all(&root);
    }

    // ------------------------------------------------------------------
    // 真实模型 10 章基准（#[ignore]，只在显式运行时调用 API）
    // cargo test --lib real_model_benchmark_10_chapters -- --ignored --nocapture
    // ------------------------------------------------------------------

    fn extract_json(text: &str) -> Option<serde_json::Value> {
        let start = text.find('{')?;
        let end = text.rfind('}')?;
        if end <= start {
            return None;
        }
        serde_json::from_str(&text[start..=end]).ok()
    }

    fn join_contract_array(contract: &serde_json::Value, key: &str) -> String {
        contract
            .get(key)
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("；")
            })
            .unwrap_or_default()
    }

    fn apply_state_json(root: &Path, chapter_id: &str, state: &serde_json::Value) {
        if let Some(arr) = state.get("new_entities").and_then(|v| v.as_array()) {
            for item in arr {
                let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("");
                if name.is_empty() {
                    continue;
                }
                let kind = item.get("kind").and_then(|v| v.as_str()).unwrap_or("entity");
                let _ = upsert_entity(root, "", kind, name, item.clone());
            }
        }
        if let Some(arr) = state.get("events").and_then(|v| v.as_array()) {
            for item in arr {
                let _ = append_event(root, chapter_id, item.clone());
            }
        }
        if let Some(arr) = state.get("threads").and_then(|v| v.as_array()) {
            for item in arr {
                let op = item.get("op").and_then(|v| v.as_str()).unwrap_or("open");
                let status = if op == "payoff" || op == "close" { "closed" } else { "open" };
                let _ = upsert_thread(root, "", status, item.clone());
            }
        }
        if let Some(arr) = state.get("knowledge").and_then(|v| v.as_array()) {
            for item in arr {
                let character = item.get("character").and_then(|v| v.as_str()).unwrap_or("");
                let fact = item
                    .get("knows")
                    .or_else(|| item.get("fact"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if !character.is_empty() && !fact.is_empty() {
                    let _ = upsert_knowledge(root, "", character, fact, chapter_id, item.clone());
                }
            }
        }
        let _ = save_snapshot(root, chapter_id, state.clone());
        let _ = save_state_backup(root, chapter_id);
    }

    async fn run_bench_task(
        client: &crate::llm::LmStudioClient,
        settings: &crate::settings::AppSettings,
        req: &crate::writing::WritingRequest,
    ) -> Result<crate::writing::WritingOutcome, String> {
        crate::writing::run_writing(client, settings, req, None, |_| {})
            .await
            .map_err(|e| e.to_string())
    }

    fn coverage_of(llm: &serde_json::Value, det: &serde_json::Value) -> f64 {
        let cc = llm.get("contract_coverage");
        let total = cc
            .and_then(|v| v.get("must_do_total"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        if total > 0.0 {
            let hit = cc
                .and_then(|v| v.get("must_do_hit"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            return (hit / total).clamp(0.0, 1.0);
        }
        let metrics = det.get("metrics");
        let dt = metrics
            .and_then(|v| v.get("must_do_total"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        if dt > 0.0 {
            let dh = metrics
                .and_then(|v| v.get("must_do_hit"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            return (dh / dt).clamp(0.0, 1.0);
        }
        1.0
    }

    async fn audit_generated(
        client: &crate::llm::LmStudioClient,
        settings: &crate::settings::AppSettings,
        root: &Path,
        chapter_id: &str,
        text: &str,
        genre: &str,
    ) -> (
        serde_json::Value,
        serde_json::Value,
        serde_json::Value,
        usize,
        usize,
        u64,
        f64,
    ) {
        let det = deterministic_audit(root, chapter_id, text).unwrap();
        let pacing = crate::longform::pacing::audit(root, chapter_id, text, genre).ok();
        let mut p0 = det.p0.len();
        let mut p1 = det.p1.len() + pacing.as_ref().map(|p| p.issues.len()).unwrap_or(0);
        let audit_req = crate::writing::WritingRequest {
            project_root: root.to_string_lossy().to_string(),
            chapter_id: chapter_id.to_string(),
            task: "quality_audit".into(),
            branch_context_text: Some(text.to_string()),
            ..Default::default()
        };
        let mut tokens = 0u64;
        let llm = match run_bench_task(client, settings, &audit_req).await {
            Ok(o) => {
                tokens += o.usage.total_tokens as u64;
                extract_json(&o.raw_text).unwrap_or_else(|| serde_json::json!({}))
            }
            Err(_) => serde_json::json!({}),
        };
        if let Some(arr) = llm.get("p0").and_then(|v| v.as_array()) {
            for item in arr {
                let code = item.get("code").and_then(|v| v.as_str()).unwrap_or("");
                if matches!(code, "contract_missing" | "timeline" | "unknown_entity") {
                    p1 += 1;
                } else {
                    p0 += 1;
                }
            }
        }
        p1 += llm
            .get("p1")
            .and_then(|v| v.as_array())
            .map(|a| a.len())
            .unwrap_or(0);
        let det_value = serde_json::to_value(&det).unwrap_or(serde_json::json!({}));
        let coverage = coverage_of(&llm, &det_value);
        (
            det_value,
            serde_json::to_value(&pacing).unwrap_or(serde_json::json!({})),
            llm,
            p0,
            p1,
            tokens,
            coverage,
        )
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore]
    async fn real_model_benchmark_10_chapters() {
        let root = temp_root("real_bench");
        let opened = crate::project::create_project(&root, "长篇基准").unwrap();
        let mut project = opened.project;
        project.book_outline =
            "少年林凡被逐出宗门，凭一块残缺玉佩重新修炼，从外门杂役一步步杀回内门，最终揭开玉佩与灭门真相。第一卷写外门大比与第一次越级战斗。"
                .into();
        project.genre = "xuanhuan".into();
        project.style = "节奏紧凑，冲突密集；每章有明确目标、阻力和结尾钩子；避免流水账和重复解释。".into();
        crate::project::save_project_meta(&root, &project).unwrap();
        for i in 2..=10 {
            crate::project::create_chapter(&root, &format!("第{i}章"), "待写").unwrap();
        }
        let project = crate::project::open_project(&root).unwrap().project;
        let chapters = project.chapters.clone();
        assert_eq!(chapters.len(), 10);

        let mut cfg = LongformConfig::default();
        cfg.enabled = true;
        cfg.target_chapters = 10;
        cfg.target_words = 30_000;
        cfg.genre_pack = "xuanhuan".into();
        cfg.planning_horizon = 10;
        save_config(&root, cfg).unwrap();

        let settings = crate::settings::load_settings().expect("load settings");
        let client = crate::llm::LmStudioClient::new();
        let mut total_tokens = 0u64;
        let mut chapter_reports = Vec::new();
        let mut blocked_at: Option<usize> = None;
        let started = std::time::Instant::now();

        // 卷规划
        let vol_req = crate::writing::WritingRequest {
            project_root: root.to_string_lossy().to_string(),
            chapter_id: chapters[0].id.clone(),
            task: "plan_volume".into(),
            instruction: "按 10 章写第一卷，黄金三章后接外门大比".into(),
            volume_index: Some(1),
            target_chapters: Some(10),
            ..Default::default()
        };
        let vol_out = run_bench_task(&client, &settings, &vol_req).await;
        let volume_json = vol_out
            .as_ref()
            .ok()
            .and_then(|o| extract_json(&o.raw_text))
            .unwrap_or_else(|| serde_json::json!({}));
        if let Ok(o) = &vol_out {
            total_tokens += o.usage.total_tokens as u64;
        }
        let _ = save_plan(&root, "volume:1", "volume", "第一卷", "planned", volume_json.clone());

        // 弧规划
        let arc_req = crate::writing::WritingRequest {
            project_root: root.to_string_lossy().to_string(),
            chapter_id: chapters[0].id.clone(),
            task: "plan_arc".into(),
            instruction: "把第一卷拆成前 10 章的弧".into(),
            volume_index: Some(1),
            target_chapters: Some(10),
            plan_json: Some(volume_json.to_string()),
            ..Default::default()
        };
        let arc_out = run_bench_task(&client, &settings, &arc_req).await;
        let arc_json = arc_out
            .as_ref()
            .ok()
            .and_then(|o| extract_json(&o.raw_text))
            .unwrap_or_else(|| serde_json::json!({}));
        if let Ok(o) = &arc_out {
            total_tokens += o.usage.total_tokens as u64;
        }
        let _ = save_plan(&root, "arc:1:1", "arc", "第一弧", "planned", arc_json.clone());

        for (idx, ch) in chapters.iter().enumerate() {
            let chapter_started = std::time::Instant::now();
            let contract_req = crate::writing::WritingRequest {
                project_root: root.to_string_lossy().to_string(),
                chapter_id: ch.id.clone(),
                task: "chapter_contract".into(),
                instruction: "为本章生成可执行合同".into(),
                volume_index: Some(1),
                target_chapters: Some(1),
                plan_json: Some(arc_json.to_string()),
                ..Default::default()
            };
            let contract_out = run_bench_task(&client, &settings, &contract_req).await;
            let Some(contract) = contract_out
                .as_ref()
                .ok()
                .and_then(|o| extract_json(&o.raw_text))
            else {
                chapter_reports.push(serde_json::json!({
                    "chapter": idx + 1,
                    "error": "contract JSON parse failed",
                    "raw": contract_out.as_ref().err().cloned().unwrap_or_default(),
                }));
                continue;
            };
            if let Ok(o) = &contract_out {
                total_tokens += o.usage.total_tokens as u64;
            }
            let mut contract = contract;
            if let Some(arr) = contract.get_mut("must_do").and_then(|v| v.as_array_mut()) {
                arr.truncate(2);
            }
            let _ = save_contract(&root, &ch.id, "drafted", contract.clone());
            let summary = [
                contract.get("goal"),
                contract.get("conflict"),
                contract.get("turn"),
                contract.get("result"),
            ]
            .iter()
            .filter_map(|v| v.as_ref().and_then(|x| x.as_str()))
            .filter(|s| !s.trim().is_empty())
            .collect::<Vec<_>>()
            .join("；");
            let patch = crate::project::ChapterMetaPatch {
                summary: Some(if summary.is_empty() { ch.summary.clone() } else { summary }),
                must_do: Some(join_contract_array(&contract, "must_do")),
                must_not: Some(join_contract_array(&contract, "must_not")),
                ..Default::default()
            };
            let _ = crate::project::update_chapter_meta(&root, &ch.id, patch);

            let prose_req = crate::writing::WritingRequest {
                project_root: root.to_string_lossy().to_string(),
                chapter_id: ch.id.clone(),
                task: "continue".into(),
                instruction: format!(
                    "按以下章节合同写完整章，只写本章：\n{}",
                    serde_json::to_string_pretty(&contract).unwrap_or_default()
                ),
                outline_run: Some(true),
                ..Default::default()
            };
            let prose_out = run_bench_task(&client, &settings, &prose_req).await;
            let mut text = prose_out
                .as_ref()
                .map(|o| o.text.trim().to_string())
                .unwrap_or_default();
            if let Ok(o) = &prose_out {
                total_tokens += o.usage.total_tokens as u64;
            }
            if text.is_empty() {
                chapter_reports.push(serde_json::json!({
                    "chapter": idx + 1,
                    "error": "empty prose",
                    "raw": prose_out.as_ref().err().cloned().unwrap_or_default(),
                }));
                continue;
            }

            let (
                mut detv,
                mut pacingv,
                mut llm_audit,
                mut p0,
                mut p1,
                audit_tokens,
                mut coverage,
            ) = audit_generated(&client, &settings, &root, &ch.id, &text, "xuanhuan").await;
            total_tokens += audit_tokens;

            let mut retries = 0;
            for attempt in 0..2 {
                if p0 == 0 {
                    break;
                }
                retries += 1;
                let instruction = if attempt == 0 {
                    format!(
                        "上一次本章未通过质量审计。必须修复以下 P0：\n{}\n\n合同：\n{}\n\n重写完整本章，严格遵守 must_not。",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "deterministic": &detv,
                            "llm": &llm_audit,
                        }))
                        .unwrap_or_default(),
                        serde_json::to_string_pretty(&contract).unwrap_or_default()
                    )
                } else {
                    format!(
                        "第二次重写。上次仍未通过：\n{}\n\n合同：\n{}\n\n必须：全章只保留合同 POV 视角，其他角色只写可见动作/表情/对白，禁止写其内心；删除所有 must_not 违反项；结尾完成 must_do 并收束。只输出正文。",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "deterministic": &detv,
                            "llm": &llm_audit,
                        }))
                        .unwrap_or_default(),
                        serde_json::to_string_pretty(&contract).unwrap_or_default()
                    )
                };
                let retry_req = crate::writing::WritingRequest {
                    project_root: root.to_string_lossy().to_string(),
                    chapter_id: ch.id.clone(),
                    task: "continue".into(),
                    instruction,
                    outline_run: Some(true),
                    ..Default::default()
                };
                if let Ok(o) = run_bench_task(&client, &settings, &retry_req).await {
                    total_tokens += o.usage.total_tokens as u64;
                    let retry_text = o.text.trim().to_string();
                    if retry_text.is_empty() {
                        break;
                    }
                    text = retry_text;
                    let next =
                        audit_generated(&client, &settings, &root, &ch.id, &text, "xuanhuan")
                            .await;
                    detv = next.0;
                    pacingv = next.1;
                    llm_audit = next.2;
                    p0 = next.3;
                    p1 = next.4;
                    total_tokens += next.5;
                    coverage = next.6;
                } else {
                    break;
                }
            }

            let mut repairs = 0;
            let coverage_before_repair = coverage;
            if p0 == 0 && p1 > 0 {
                let repair_req = crate::writing::WritingRequest {
                    project_root: root.to_string_lossy().to_string(),
                    chapter_id: ch.id.clone(),
                    task: "quality_repair".into(),
                    instruction: serde_json::to_string_pretty(&serde_json::json!({
                        "deterministic": &detv,
                        "llm": &llm_audit,
                    }))
                    .unwrap_or_default(),
                    branch_context_text: Some(text.clone()),
                    ..Default::default()
                };
                if let Ok(o) = run_bench_task(&client, &settings, &repair_req).await {
                    total_tokens += o.usage.total_tokens as u64;
                    let revised = o.text.trim().to_string();
                    if !revised.is_empty() && revised != text {
                        let next =
                            audit_generated(&client, &settings, &root, &ch.id, &revised, "xuanhuan")
                                .await;
                        if next.3 == 0 && next.6 + 0.01 >= coverage_before_repair {
                            repairs = 1;
                            text = revised;
                            detv = next.0;
                            pacingv = next.1;
                            llm_audit = next.2;
                            p0 = next.3;
                            p1 = next.4;
                            total_tokens += next.5;
                            coverage = next.6;
                        }
                    }
                }
            }

            let mut coverage_repairs = 0;
            if p0 == 0 && coverage < 0.9 {
                let req = crate::writing::WritingRequest {
                    project_root: root.to_string_lossy().to_string(),
                    chapter_id: ch.id.clone(),
                    task: "continue".into(),
                    instruction: format!(
                        "合同 must_do 覆盖率只有 {:.0}%。重写完整本章：逐条兑现每一条 must_do，每条都要有具体场景/动作/结果，不能只提一句；严格遵守 must_not。合同：\n{}",
                        coverage * 100.0,
                        serde_json::to_string_pretty(&contract).unwrap_or_default()
                    ),
                    outline_run: Some(true),
                    branch_context_text: Some(text.clone()),
                    ..Default::default()
                };
                if let Ok(o) = run_bench_task(&client, &settings, &req).await {
                    total_tokens += o.usage.total_tokens as u64;
                    let revised = o.text.trim().to_string();
                    if !revised.is_empty() && revised != text {
                        let next =
                            audit_generated(&client, &settings, &root, &ch.id, &revised, "xuanhuan")
                                .await;
                        if next.3 == 0 && next.6 > coverage {
                            coverage_repairs = 1;
                            text = revised;
                            detv = next.0;
                            pacingv = next.1;
                            llm_audit = next.2;
                            p0 = next.3;
                            p1 = next.4;
                            total_tokens += next.5;
                            coverage = next.6;
                        }
                    }
                }
            }

            let report = serde_json::json!({
                "deterministic": detv,
                "pacing": pacingv,
                "llm": llm_audit,
            });
            let verdict = if p0 == 0 { "pass" } else { "blocked" };
            let _ = save_quality(&root, &ch.id, verdict, report);
            if p0 == 0 {
                let _ = crate::project::write_chapter(&root, &ch.id, &text);
                let _ = crate::project::update_chapter_meta(
                    &root,
                    &ch.id,
                    crate::project::ChapterMetaPatch {
                        status: Some("outline_complete".into()),
                        ..Default::default()
                    },
                );
                let state_req = crate::writing::WritingRequest {
                    project_root: root.to_string_lossy().to_string(),
                    chapter_id: ch.id.clone(),
                    task: "state_extract".into(),
                    ..Default::default()
                };
                if let Ok(o) = run_bench_task(&client, &settings, &state_req).await {
                    total_tokens += o.usage.total_tokens as u64;
                    if let Some(state) = extract_json(&o.raw_text) {
                        apply_state_json(&root, &ch.id, &state);
                    }
                }
                let _ = save_contract(&root, &ch.id, "committed", contract.clone());
            } else {
                // 保留被拦章正文，便于分析；不改变章节状态。
                let _ = crate::project::write_chapter(&root, &ch.id, &text);
                let _ = save_contract(&root, &ch.id, "blocked", contract.clone());
            }
            chapter_reports.push(serde_json::json!({
                "chapter": idx + 1,
                "chapter_id": ch.id,
                "title": ch.title,
                "verdict": verdict,
                "p0": p0,
                "p1": p1,
                "retries": retries,
                "repairs": repairs,
                "coverage_repairs": coverage_repairs,
                "coverage": (coverage * 1000.0).round() / 1000.0,
                "chars": text.chars().count(),
                "elapsed_sec": (chapter_started.elapsed().as_millis() as f64 / 1000.0 * 10.0).round() / 10.0,
            }));
            if p0 > 0 {
                blocked_at = Some(idx + 1);
                break;
            }
        }

        let report = serde_json::json!({
            "model": settings.model,
            "root": root.display().to_string(),
            "elapsed_sec": (started.elapsed().as_millis() as f64 / 1000.0 * 10.0).round() / 10.0,
            "total_tokens": total_tokens,
            "blocked_at": blocked_at,
            "chapters": chapter_reports,
            "metrics": metrics(&root).ok(),
        });
        let docs_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("docs");
        let _ = fs::create_dir_all(&docs_dir);
        let report_path = docs_dir.join("longform-benchmark-real.json");
        let _ = fs::write(
            &report_path,
            serde_json::to_string_pretty(&report).unwrap_or_default(),
        );
        println!("REAL_BENCHMARK_REPORT={}", report_path.display());
        println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
    }
}
