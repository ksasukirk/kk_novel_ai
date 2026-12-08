//! 长篇章节流水线：合同 → 正文 → 审计 → P0 重写 → P1 修复 → 覆盖率补写 → 提交 → 状态抽取
//! 代码路径: kk_novel_ai/src-tauri/src/longform/pipeline.rs
//!
//! GUI / CLI / 基准测试都调用同一个 `run_chapter()`；LLM 调用通过 `TaskRunner` 注入，
//! 测试用 `MockRunner` 覆盖成功、P0 阻断、预算阻断等分支。

use super::{
    add_volume_cost, append_event, clear_chapter_state, deterministic_audit, get_contract,
    get_volume_cost, list_entities, load_config, save_contract, save_quality, save_snapshot,
    save_state_backup, upsert_entity, upsert_knowledge, upsert_thread, EntityRecord,
    LongformConfig,
};
use crate::error::{AppError, AppResult};
use crate::project::{self, ChapterMetaPatch};
use crate::settings::AppSettings;
use crate::usage;
use crate::writing::{self, WritingRequest};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct TaskOutput {
    pub text: String,
    pub raw_text: String,
    pub cost: f64,
}

/// 可注入的写作任务执行器：生产用 `WritingTaskRunner`，测试用 mock。
pub trait TaskRunner: Send + Sync {
    fn run<'a>(
        &'a self,
        req: WritingRequest,
    ) -> Pin<Box<dyn Future<Output = AppResult<TaskOutput>> + Send + 'a>>;
}

pub struct WritingTaskRunner {
    client: crate::llm::LmStudioClient,
    settings: AppSettings,
}

impl WritingTaskRunner {
    pub fn new(settings: AppSettings) -> Self {
        let client = crate::llm::LmStudioClient::from_settings(&settings);
        Self { client, settings }
    }
}

impl TaskRunner for WritingTaskRunner {
    fn run<'a>(
        &'a self,
        req: WritingRequest,
    ) -> Pin<Box<dyn Future<Output = AppResult<TaskOutput>> + Send + 'a>> {
        Box::pin(async move {
            let out =
                writing::run_writing(&self.client, &self.settings, &req, None, |_| {}).await?;
            let out =
                crate::api::log_and_enrich_outcome(&req, out, "longform_pipeline", &self.settings);
            let cost = usage::calc_cost_cny(&out.usage, &self.settings, &out.model_used);
            Ok(TaskOutput {
                text: out.text.trim().to_string(),
                raw_text: out.raw_text,
                cost,
            })
        })
    }
}

#[derive(Clone)]
pub struct ChapterRunOptions {
    pub chapter_id: String,
    pub force: bool,
    pub repair: bool,
    pub dry_run: bool,
    pub max_p0_retries: usize,
    pub on_step: Option<Arc<dyn Fn(&str) + Send + Sync>>,
}

impl Default for ChapterRunOptions {
    fn default() -> Self {
        Self {
            chapter_id: String::new(),
            force: false,
            repair: true,
            dry_run: false,
            max_p0_retries: 2,
            on_step: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ChapterRunOutcome {
    pub ok: bool,
    pub committed: bool,
    pub blocked: bool,
    pub need_confirm: bool,
    pub budget: bool,
    pub dry_run: bool,
    pub text: String,
    pub audit: Value,
    pub contract: Option<Value>,
    pub state: Option<Value>,
    pub cost: f64,
    pub cost_cny: f64,
    pub existing_chars: usize,
}

/// 执行一章完整流水线。任何未预期的错误都会把合同标为 blocked 并恢复旧正文。
pub async fn run_chapter(
    runner: &dyn TaskRunner,
    root: &Path,
    opts: &ChapterRunOptions,
) -> AppResult<ChapterRunOutcome> {
    let cid = opts.chapter_id.trim();
    if cid.is_empty() {
        return Err(AppError::t("longform.needChapter"));
    }
    // 长篇指令按写作语言取文案；非中文时先确保翻译缓存就绪。
    let writing_locale = crate::prompt_i18n::writing_locale();
    let _ = crate::i18n_translate::ensure_messages(&writing_locale).await;
    let record = get_contract(root, cid)?.ok_or_else(|| AppError::t("longform.needContract"))?;
    let contract = record.contract;
    if !contract.is_object() {
        return Err(AppError::t("longform.needContract"));
    }
    if opts.dry_run {
        super::validate_contract(&contract)?;
        return Ok(ChapterRunOutcome {
            ok: true,
            dry_run: true,
            contract: Some(contract),
            ..Default::default()
        });
    }

    let existing = project::read_chapter(root, cid)
        .map(|(_, c)| c)
        .unwrap_or_default()
        .trim()
        .to_string();
    if !existing.is_empty() && !opts.force {
        return Ok(ChapterRunOutcome {
            need_confirm: true,
            existing_chars: existing.chars().count(),
            ..Default::default()
        });
    }

    save_contract(root, cid, "drafted", contract.clone())?;
    let patch = ChapterMetaPatch {
        summary: Some(contract_summary(&contract)),
        must_do: Some(join_list(contract.get("must_do"))),
        must_not: Some(join_list(contract.get("must_not"))),
        ..Default::default()
    };
    project::update_chapter_meta(root, cid, patch)?;

    let backup = if opts.force && !existing.is_empty() {
        existing.clone()
    } else {
        String::new()
    };
    if !backup.is_empty() {
        write_text(root, cid, "")?;
    }

    let cfg = load_config(root)?;
    let project = project::open_project(root)?.project;
    let volume_id = project::volume_for_chapter(&project, cid)
        .map(|v| v.id.clone())
        .unwrap_or_default();
    let prior_volume_cost = if volume_id.is_empty() {
        0.0
    } else {
        get_volume_cost(root, &volume_id).unwrap_or(0.0)
    };

    let pipe = Pipeline {
        runner,
        root,
        cid,
        contract: contract.clone(),
        cfg,
        volume_id,
        prior_volume_cost,
        backup: backup.clone(),
        cost: 0.0,
        opts,
    };
    let result = pipe.run().await;
    if result.is_err() {
        let _ = save_contract(root, cid, "blocked", contract);
        restore_text(root, cid, &backup);
    }
    result
}

struct Pipeline<'a> {
    runner: &'a dyn TaskRunner,
    root: &'a Path,
    cid: &'a str,
    contract: Value,
    cfg: LongformConfig,
    volume_id: String,
    prior_volume_cost: f64,
    backup: String,
    cost: f64,
    opts: &'a ChapterRunOptions,
}

impl<'a> Pipeline<'a> {
    async fn run(mut self) -> AppResult<ChapterRunOutcome> {
        self.step("longform.stepProse");
        let mut text = self.prose().await?;
        self.step("longform.stepAudit");
        let mut audit = self.audit_text(&text).await?;

        let p0_before = arr_len(&audit, "p0");
        let max_retries = self.opts.max_p0_retries.min(5);
        let mut attempt = 0usize;
        while arr_len(&audit, "p0") > 0 && attempt < max_retries {
            self.step(if attempt == 0 {
                "longform.retryingP0"
            } else {
                "longform.retryingP0Again"
            });
            let instruction = self.retry_instruction(attempt, &audit);
            let req = WritingRequest {
                project_root: self.root.to_string_lossy().to_string(),
                chapter_id: self.cid.to_string(),
                task: "continue".into(),
                instruction,
                outline_run: Some(true),
                ..Default::default()
            };
            let out = match self.runner.run(req).await {
                Ok(o) => o,
                Err(_) => break,
            };
            self.cost += out.cost;
            let retry_text = out.text.trim().to_string();
            if retry_text.is_empty() || retry_text == text {
                break;
            }
            text = retry_text;
            audit = self.audit_text(&text).await?;
            audit["p0_retry"] = json!({
                "attempted": true,
                "attempts": attempt + 1,
                "before": p0_before,
                "after": arr_len(&audit, "p0"),
            });
            attempt += 1;
        }

        if arr_len(&audit, "p0") > 0 {
            return self.blocked(audit, text, false).await;
        }

        let coverage_before = coverage_of(&audit);
        let mut final_text = text;
        let mut final_audit = audit;

        if self.opts.repair && arr_len(&final_audit, "p1") > 0 {
            self.step("longform.repairing");
            if let Ok((revised, repaired_audit)) = self
                .try_repair(&final_text, &final_audit, coverage_before)
                .await
            {
                final_text = revised;
                final_audit = repaired_audit;
            }
        }

        let coverage_now = coverage_of(&final_audit);
        if coverage_now < 0.9 {
            self.step("longform.repairingCoverage");
            if let Ok((revised, repaired_audit)) = self
                .try_coverage_repair(&final_text, &final_audit, coverage_now)
                .await
            {
                final_text = revised;
                final_audit = repaired_audit;
            }
        }

        if self.cfg.chapter_budget_cny > 0.0 && self.cost > self.cfg.chapter_budget_cny {
            let mut report = final_audit;
            report["verdict"] = json!("blocked");
            report["budget"] = json!({
                "scope": "chapter",
                "cap": self.cfg.chapter_budget_cny,
                "cost": self.cost,
            });
            return self.blocked(report, final_text, true).await;
        }
        if self.cfg.volume_budget_cny > 0.0
            && !self.volume_id.is_empty()
            && self.prior_volume_cost + self.cost > self.cfg.volume_budget_cny
        {
            let mut report = final_audit;
            report["verdict"] = json!("blocked");
            report["budget"] = json!({
                "scope": "volume",
                "cap": self.cfg.volume_budget_cny,
                "cost": self.prior_volume_cost + self.cost,
            });
            return self.blocked(report, final_text, true).await;
        }

        let _ = save_contract(self.root, self.cid, "validated", self.contract.clone());
        self.step("longform.stepCommit");
        write_text(self.root, self.cid, &final_text)?;
        let _ = project::update_chapter_meta(
            self.root,
            self.cid,
            ChapterMetaPatch {
                status: Some("outline_complete".into()),
                ..Default::default()
            },
        );
        let _ = save_contract(self.root, self.cid, "committed", self.contract.clone());
        let _ = save_quality(self.root, self.cid, "pass", final_audit.clone());
        if !self.volume_id.is_empty() && self.cost > 0.0 {
            let _ = add_volume_cost(self.root, &self.volume_id, self.cost);
        }

        self.step("longform.stepExtract");
        let state = match self.extract_state().await {
            Ok(v) => Some(v),
            Err(_) => None,
        };

        Ok(ChapterRunOutcome {
            ok: true,
            committed: true,
            text: final_text,
            audit: final_audit,
            state,
            cost: self.cost,
            cost_cny: self.cost,
            ..Default::default()
        })
    }

    fn step(&self, key: &str) {
        if let Some(cb) = &self.opts.on_step {
            cb(&crate::i18n::t(key));
        }
    }

    async fn prose(&mut self) -> AppResult<String> {
        let locale = crate::prompt_i18n::writing_locale();
        let instruction = crate::i18n::t_fmt_in(
            &locale,
            "longform.contractInstruction",
            &[("json", &self.contract_json())],
        );
        let req = WritingRequest {
            project_root: self.root.to_string_lossy().to_string(),
            chapter_id: self.cid.to_string(),
            task: "continue".into(),
            instruction,
            outline_run: Some(true),
            ..Default::default()
        };
        let out = self.runner.run(req).await?;
        self.cost += out.cost;
        let text = out.text.trim().to_string();
        if text.is_empty() {
            return Err(AppError::t("longform.emptyProse"));
        }
        Ok(text)
    }

    async fn audit_text(&mut self, text: &str) -> AppResult<Value> {
        let det = deterministic_audit(self.root, self.cid, text)?;
        let pacing = super::pacing::audit(self.root, self.cid, text, &self.cfg.genre_pack).ok();
        let req = WritingRequest {
            project_root: self.root.to_string_lossy().to_string(),
            chapter_id: self.cid.to_string(),
            task: "quality_audit".into(),
            branch_context_text: Some(text.to_string()),
            ..Default::default()
        };
        let out = self.runner.run(req).await?;
        self.cost += out.cost;
        let llm = parse_json(&out.raw_text).ok_or_else(|| AppError::t("longform.badAuditJson"))?;
        if !llm.is_object() {
            return Err(AppError::t("longform.badAuditJson"));
        }

        let det_value = serde_json::to_value(&det)?;
        let pacing_value = match pacing {
            Some(p) => serde_json::to_value(p)?,
            None => Value::Null,
        };
        let mut p0 = det_value
            .get("p0")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut p1 = det_value
            .get("p1")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if let Some(arr) = pacing_value.get("issues").and_then(Value::as_array) {
            p1.extend(arr.iter().cloned());
        }
        if let Some(arr) = llm.get("p0").and_then(Value::as_array) {
            p0.extend(arr.iter().cloned());
        }
        if let Some(arr) = llm.get("p1").and_then(Value::as_array) {
            p1.extend(arr.iter().cloned());
        }

        let mut merged = llm;
        merged["p0"] = Value::Array(p0);
        merged["p1"] = Value::Array(p1);
        merged["deterministic"] = det_value;
        merged["pacing"] = pacing_value;
        Ok(normalize_audit(merged))
    }

    async fn try_repair(
        &mut self,
        text: &str,
        audit: &Value,
        coverage_before: f64,
    ) -> AppResult<(String, Value)> {
        let issues = audit.get("p1").cloned().unwrap_or_else(|| json!([]));
        let req = WritingRequest {
            project_root: self.root.to_string_lossy().to_string(),
            chapter_id: self.cid.to_string(),
            task: "quality_repair".into(),
            instruction: issues.to_string(),
            branch_context_text: Some(text.to_string()),
            // 修复要重写整章：按原文长度给足预算，避免在 2k tokens 处截断后被比例守卫丢弃。
            max_tokens: Some(repair_max_tokens(text)),
            ..Default::default()
        };
        let out = self.runner.run(req).await?;
        self.cost += out.cost;
        let revised = out.text.trim().to_string();
        if revised.is_empty() || revised == text {
            return Ok((text.to_string(), audit.clone()));
        }

        let ratio = paragraph_change_ratio(text, &revised);
        let too_much = ratio > 0.5
            || revised.chars().count() < text.chars().count() / 2
            || revised.chars().count() > text.chars().count() * 3 / 2;
        if too_much {
            let mut report = audit.clone();
            report["repair"] = json!({
                "attempted": true,
                "rejected": "not_targeted",
                "changed_ratio": round3(ratio),
            });
            return Ok((text.to_string(), report));
        }

        let re = self.audit_text(&revised).await?;
        let coverage_after = coverage_of(&re);
        let common = json!({
            "attempted": true,
            "changed_ratio": round3(ratio),
            "coverage_before": round3(coverage_before),
            "coverage_after": round3(coverage_after),
        });
        if arr_len(&re, "p0") == 0 && coverage_after + 0.01 >= coverage_before {
            let mut report = re;
            report["repair"] = json!({
                "attempted": true,
                "before": arr_len(audit, "p1"),
                "after": arr_len(&report, "p1"),
                "changed_ratio": round3(ratio),
                "coverage_before": round3(coverage_before),
                "coverage_after": round3(coverage_after),
            });
            Ok((revised, report))
        } else {
            let mut report = audit.clone();
            let rejected = if arr_len(&re, "p0") > 0 {
                "p0_after_repair"
            } else {
                "coverage_drop"
            };
            report["repair"] = json!({
                "attempted": true,
                "rejected": rejected,
                "changed_ratio": common["changed_ratio"],
                "coverage_before": common["coverage_before"],
                "coverage_after": common["coverage_after"],
            });
            Ok((text.to_string(), report))
        }
    }

    async fn try_coverage_repair(
        &mut self,
        text: &str,
        audit: &Value,
        coverage_now: f64,
    ) -> AppResult<(String, Value)> {
        let locale = crate::prompt_i18n::writing_locale();
        let instruction = crate::i18n::t_fmt_in(
            &locale,
            "longform.coverageRepairInstruction",
            &[
                ("json", &self.contract_json()),
                ("coverage", &format!("{:.0}%", coverage_now * 100.0)),
            ],
        );
        let req = WritingRequest {
            project_root: self.root.to_string_lossy().to_string(),
            chapter_id: self.cid.to_string(),
            task: "continue".into(),
            instruction,
            outline_run: Some(true),
            branch_context_text: Some(text.to_string()),
            ..Default::default()
        };
        let out = self.runner.run(req).await?;
        self.cost += out.cost;
        let revised = out.text.trim().to_string();
        if revised.is_empty() || revised == text {
            return Ok((text.to_string(), audit.clone()));
        }
        let re = self.audit_text(&revised).await?;
        let coverage_after = coverage_of(&re);
        if arr_len(&re, "p0") == 0 && coverage_after > coverage_now {
            let mut report = re;
            report["coverage_repair"] = json!({
                "attempted": true,
                "before": round3(coverage_now),
                "after": round3(coverage_after),
            });
            Ok((revised, report))
        } else {
            Ok((text.to_string(), audit.clone()))
        }
    }

    async fn blocked(
        &self,
        mut audit: Value,
        text: String,
        budget: bool,
    ) -> AppResult<ChapterRunOutcome> {
        audit["verdict"] = json!("blocked");
        let _ = save_contract(self.root, self.cid, "blocked", self.contract.clone());
        let _ = save_quality(self.root, self.cid, "blocked", audit.clone());
        restore_text(self.root, self.cid, &self.backup);
        Ok(ChapterRunOutcome {
            ok: false,
            blocked: true,
            budget,
            text,
            audit,
            cost: self.cost,
            cost_cny: self.cost,
            ..Default::default()
        })
    }

    async fn extract_state(&mut self) -> AppResult<Value> {
        let req = WritingRequest {
            project_root: self.root.to_string_lossy().to_string(),
            chapter_id: self.cid.to_string(),
            task: "state_extract".into(),
            ..Default::default()
        };
        let out = self.runner.run(req).await?;
        self.cost += out.cost;
        let data = parse_json(&out.raw_text).ok_or_else(|| AppError::t("longform.badStateJson"))?;
        if !data.is_object() {
            return Err(AppError::t("longform.badStateJson"));
        }
        apply_state(self.root, self.cid, &data)
    }

    fn contract_json(&self) -> String {
        serde_json::to_string_pretty(&self.contract).unwrap_or_default()
    }

    fn retry_instruction(&self, attempt: usize, audit: &Value) -> String {
        let issues = audit.get("p0").cloned().unwrap_or_else(|| json!([]));
        let key = if attempt == 0 {
            "longform.p0RetryInstruction"
        } else {
            "longform.p0RetryInstruction2"
        };
        crate::i18n::t_fmt_in(
            &crate::prompt_i18n::writing_locale(),
            key,
            &[
                ("json", &self.contract_json()),
                (
                    "issues",
                    &serde_json::to_string_pretty(&issues).unwrap_or_default(),
                ),
            ],
        )
    }
}

/// 修复要重写整章：按原文长度估算输出预算（中文约 1.5 字/token，留 1.3 倍余量）。
fn repair_max_tokens(text: &str) -> u32 {
    let chars = text.chars().count() as f64;
    ((chars * 1.3).ceil() as u32 + 512).clamp(1536, 16384)
}

fn write_text(root: &Path, chapter_id: &str, text: &str) -> AppResult<()> {
    let clean = crate::export::strip_kk_gen_markers(text);
    project::write_chapter(root, chapter_id, &clean)?;
    if clean.trim().is_empty()
        || clean
            .lines()
            .all(|l| l.trim().is_empty() || l.trim().starts_with('#'))
    {
        let _ = project::clear_chapter_memory(root, chapter_id);
    }
    Ok(())
}

fn restore_text(root: &Path, chapter_id: &str, backup: &str) {
    if !backup.is_empty() {
        let _ = write_text(root, chapter_id, backup);
    }
}

fn parse_json(text: &str) -> Option<Value> {
    let cleaned = crate::import::strip_json_fence(text);
    serde_json::from_str(&cleaned).ok()
}

fn arr_len(value: &Value, key: &str) -> usize {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0)
}

fn coverage_of(audit: &Value) -> f64 {
    if let Some(total) = audit
        .get("contract_coverage")
        .and_then(|cc| cc.get("must_do_total"))
        .and_then(Value::as_f64)
    {
        if total > 0.0 {
            let hit = audit
                .get("contract_coverage")
                .and_then(|cc| cc.get("must_do_hit"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            return (hit / total).clamp(0.0, 1.0);
        }
    }
    let metrics = audit.get("deterministic").and_then(|d| d.get("metrics"));
    let total = metrics
        .and_then(|m| m.get("must_do_total"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    if total > 0.0 {
        let hit = metrics
            .and_then(|m| m.get("must_do_hit"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        return (hit / total).clamp(0.0, 1.0);
    }
    1.0
}

/// 合同覆盖/时间线/背景新角色属于可修复项，从 P0 降到 P1。
fn normalize_audit(mut audit: Value) -> Value {
    let soft = ["contract_missing", "timeline", "unknown_entity"];
    let p0 = audit
        .get("p0")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut kept = Vec::new();
    let mut moved = Vec::new();
    for item in p0 {
        let code = item.get("code").and_then(Value::as_str).unwrap_or("");
        if soft.contains(&code) {
            moved.push(item);
        } else {
            kept.push(item);
        }
    }
    if moved.is_empty() {
        return audit;
    }
    let mut p1 = audit
        .get("p1")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for mut item in moved {
        if let Some(obj) = item.as_object_mut() {
            obj.insert("severity".into(), json!("p1"));
            obj.insert("moved_from_p0".into(), json!(true));
        }
        p1.push(item);
    }
    audit["p0"] = Value::Array(kept);
    audit["p1"] = Value::Array(p1);
    audit
}

fn paragraph_change_ratio(original: &str, revised: &str) -> f64 {
    let before: Vec<&str> = original
        .split("\n\n")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let after: Vec<&str> = revised
        .split("\n\n")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if before.is_empty() || after.is_empty() {
        return 1.0;
    }
    let set: std::collections::HashSet<&str> = before.into_iter().collect();
    let changed = after.iter().filter(|p| !set.contains(*p)).count();
    changed as f64 / after.len() as f64
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn contract_summary(contract: &Value) -> String {
    let parts: Vec<String> = ["goal", "conflict", "turn", "result"]
        .iter()
        .filter_map(|k| contract.get(*k).and_then(Value::as_str))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        contract
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string()
    } else {
        parts.join("；")
    }
}

fn join_list(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("；"),
        _ => String::new(),
    }
}

fn apply_state(root: &Path, chapter_id: &str, data: &Value) -> AppResult<Value> {
    let entities = data
        .get("new_entities")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let events = data
        .get("events")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let threads = data
        .get("threads")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let knowledge = data
        .get("knowledge")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let uncertain = data
        .get("uncertain")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);

    // 同一章重复抽取时先清掉本章事件/知识差，避免事件翻倍。
    clear_chapter_state(root, chapter_id)?;
    let mut by_name: HashMap<String, EntityRecord> = list_entities(root, "", 200)?
        .into_iter()
        .map(|e| (e.name.clone(), e))
        .collect();

    for item in &entities {
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if name.is_empty() {
            continue;
        }
        let kind = item.get("kind").and_then(Value::as_str).unwrap_or("entity");
        let id = item.get("id").and_then(Value::as_str).unwrap_or("");
        if let Ok(saved) = upsert_entity(root, id, kind, name, item.clone()) {
            by_name.insert(saved.name.clone(), saved);
        }
    }

    for item in &events {
        let _ = append_event(root, chapter_id, item.clone());
        if let Some(changes) = item.get("changes").and_then(Value::as_array) {
            for change in changes {
                let name = change
                    .get("entity")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                let field = change
                    .get("field")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if name.is_empty() || field.is_empty() {
                    continue;
                }
                let existing = by_name.get(name);
                let mut value = existing
                    .map(|e| e.value.clone())
                    .unwrap_or_else(|| json!({}));
                if !value.is_object() {
                    value = json!({});
                }
                value["name"] = json!(name);
                let mut state = value.get("state").cloned().unwrap_or_else(|| json!({}));
                if !state.is_object() {
                    state = json!({});
                }
                state[field] = change.get("to").cloned().unwrap_or(Value::Null);
                value["state"] = state;
                let saved = upsert_entity(
                    root,
                    existing.map(|e| e.id.as_str()).unwrap_or(""),
                    existing.map(|e| e.kind.as_str()).unwrap_or("entity"),
                    name,
                    value,
                )?;
                by_name.insert(saved.name.clone(), saved);
            }
        }
    }

    for item in &threads {
        let op = item
            .get("op")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_lowercase();
        let status = if op == "payoff" || op == "close" {
            "closed"
        } else {
            "open"
        };
        let id = item.get("id").and_then(Value::as_str).unwrap_or("");
        let _ = upsert_thread(root, id, status, item.clone());
    }

    for item in &knowledge {
        let character = item
            .get("character")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let fact = item
            .get("knows")
            .or_else(|| item.get("fact"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if character.is_empty() || fact.is_empty() {
            continue;
        }
        let id = item.get("id").and_then(Value::as_str).unwrap_or("");
        let _ = upsert_knowledge(root, id, character, fact, chapter_id, item.clone());
    }

    let snapshot = json!({
        "chapter_no": data.get("chapter_no").cloned().unwrap_or(Value::Null),
        "extracted_at": chrono::Utc::now().to_rfc3339(),
        "counts": {
            "entities": entities.len(),
            "events": events.len(),
            "threads": threads.len(),
            "knowledge": knowledge.len(),
            "uncertain": uncertain,
        },
        "events": events,
        "threads": threads,
        "knowledge": knowledge,
        "uncertain": data.get("uncertain").cloned().unwrap_or_else(|| json!([])),
    });
    let _ = save_snapshot(root, chapter_id, snapshot.clone());
    let _ = save_state_backup(root, chapter_id);
    Ok(json!({
        "counts": snapshot["counts"].clone(),
        "snapshot": data,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{ChapterMeta, NovelProject, VolumeMeta};
    use crate::storage::work_store;
    use parking_lot::Mutex;
    use std::collections::VecDeque;
    use std::path::PathBuf;

    struct MockResponse {
        task: String,
        text: String,
        cost: f64,
    }

    struct MockRunner {
        queue: Mutex<VecDeque<MockResponse>>,
    }

    impl MockRunner {
        fn new(items: Vec<(&str, &str, f64)>) -> Self {
            Self {
                queue: Mutex::new(
                    items
                        .into_iter()
                        .map(|(task, text, cost)| MockResponse {
                            task: task.into(),
                            text: text.into(),
                            cost,
                        })
                        .collect(),
                ),
            }
        }
    }

    impl TaskRunner for MockRunner {
        fn run<'a>(
            &'a self,
            req: WritingRequest,
        ) -> Pin<Box<dyn Future<Output = AppResult<TaskOutput>> + Send + 'a>> {
            let result = {
                let mut queue = self.queue.lock();
                let pos = queue.iter().position(|r| r.task == req.task);
                match pos {
                    Some(i) => {
                        let r = queue.remove(i).unwrap();
                        Ok(TaskOutput {
                            text: r.text.clone(),
                            raw_text: r.text,
                            cost: r.cost,
                        })
                    }
                    None => Err(AppError::msg(format!(
                        "MockRunner 没有为 task={} 准备响应",
                        req.task
                    ))),
                }
            };
            Box::pin(async move { result })
        }
    }

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join("kk_longform_pipeline_test")
            .join(format!("{tag}-{}", uuid::Uuid::new_v4()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn chapter_meta(id: &str) -> ChapterMeta {
        ChapterMeta {
            id: id.into(),
            file: "0001-第一章.md".into(),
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
        }
    }

    fn seed_project(root: &Path, chapter_id: &str) {
        let project = NovelProject {
            id: "p1".into(),
            title: "测试书".into(),
            kind: "novel".into(),
            genre: "xuanhuan".into(),
            style: String::new(),
            book_outline: String::new(),
            source_file: None,
            title_src: String::new(),
            linked_kb_roots: vec![],
            volumes: vec![VolumeMeta {
                id: "v1".into(),
                title: "第一卷".into(),
                chapter_ids: vec![chapter_id.into()],
                arc_goal: String::new(),
                arc_summary: String::new(),
            }],
            chapters: vec![chapter_meta(chapter_id)],
            outline_mindmap: None,
            created_at: "t".into(),
            updated_at: "t".into(),
            trope_summary_at: None,
            trope_summary_fingerprint: None,
            trope_summary_dirty: false,
            legacy_sections_collapsed: true,
        };
        work_store::save_full_project(
            root,
            &project,
            &[(chapter_id.into(), "# 第一章\n\n种子正文".into())],
        )
        .unwrap();
        let mut cfg = LongformConfig::default();
        cfg.enabled = true;
        cfg.genre_pack = "xuanhuan".into();
        save_config_for_test(root, cfg);
    }

    fn save_config_for_test(root: &Path, cfg: LongformConfig) {
        super::super::save_config(root, cfg).unwrap();
    }

    fn save_contract_for_test(root: &Path, chapter_id: &str, contract: Value) {
        super::save_contract(root, chapter_id, "drafted", contract).unwrap();
    }

    #[tokio::test]
    async fn pipeline_commits_on_pass() {
        let root = temp_root("ok");
        let cid = "ch-1";
        seed_project(&root, cid);
        save_contract_for_test(
            &root,
            cid,
            json!({
                "goal": "拿下外门大比",
                "must_do": ["击败对手"],
                "must_not": [],
                "pov": "林凡",
                "hook_type": "cliffhanger"
            }),
        );
        let runner = MockRunner::new(vec![
            ("continue", "林凡击败对手。\n\n他收剑入鞘。", 0.01),
            (
                "quality_audit",
                r#"{"p0":[],"p1":[],"contract_coverage":{"must_do_total":1,"must_do_hit":1}}"#,
                0.02,
            ),
            (
                "state_extract",
                r#"{"new_entities":[],"events":[],"threads":[],"knowledge":[],"chapter_no":1}"#,
                0.01,
            ),
        ]);
        let opts = ChapterRunOptions {
            chapter_id: cid.into(),
            force: true,
            ..Default::default()
        };
        let out = run_chapter(&runner, &root, &opts).await.unwrap();
        assert!(out.ok, "{out:?}");
        assert!(out.committed);
        assert!(!out.blocked);
        assert!(out.cost > 0.0);

        let (_, body) = project::read_chapter(&root, cid).unwrap();
        assert!(body.contains("林凡击败对手"));
        let record = get_contract(&root, cid).unwrap().unwrap();
        assert_eq!(record.status, "committed");
        assert!(super::super::get_quality(&root, cid).unwrap().is_some());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn pipeline_blocks_p0_and_restores_backup() {
        let root = temp_root("blocked");
        let cid = "ch-1";
        seed_project(&root, cid);
        save_contract_for_test(
            &root,
            cid,
            json!({
                "goal": "测试阻断",
                "must_do": [],
                "must_not": ["禁止事项"],
                "pov": "林凡"
            }),
        );
        let runner = MockRunner::new(vec![
            ("continue", "林凡说出了禁止事项。", 0.01),
            (
                "quality_audit",
                r#"{"p0":[],"p1":[],"contract_coverage":{"must_do_total":0,"must_do_hit":0}}"#,
                0.02,
            ),
            ("continue", "林凡说出了禁止事项。", 0.01),
        ]);
        let opts = ChapterRunOptions {
            chapter_id: cid.into(),
            force: true,
            ..Default::default()
        };
        let out = run_chapter(&runner, &root, &opts).await.unwrap();
        assert!(!out.ok, "{out:?}");
        assert!(out.blocked);

        let (_, body) = project::read_chapter(&root, cid).unwrap();
        assert!(body.contains("种子正文"));
        let record = get_contract(&root, cid).unwrap().unwrap();
        assert_eq!(record.status, "blocked");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn pipeline_dry_run_does_not_write() {
        let root = temp_root("dry");
        let cid = "ch-1";
        seed_project(&root, cid);
        save_contract_for_test(&root, cid, json!({ "goal": "试运行", "must_do": [] }));
        let runner = MockRunner::new(vec![]);
        let opts = ChapterRunOptions {
            chapter_id: cid.into(),
            dry_run: true,
            ..Default::default()
        };
        let out = run_chapter(&runner, &root, &opts).await.unwrap();
        assert!(out.ok);
        assert!(out.dry_run);
        let (_, body) = project::read_chapter(&root, cid).unwrap();
        assert!(body.contains("种子正文"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn pipeline_asks_confirmation_when_body_exists() {
        let root = temp_root("confirm");
        let cid = "ch-1";
        seed_project(&root, cid);
        save_contract_for_test(&root, cid, json!({ "goal": "确认", "must_do": [] }));
        let runner = MockRunner::new(vec![]);
        let opts = ChapterRunOptions {
            chapter_id: cid.into(),
            ..Default::default()
        };
        let out = run_chapter(&runner, &root, &opts).await.unwrap();
        assert!(out.need_confirm);
        assert!(out.existing_chars > 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn repair_budget_scales_with_chapter_length() {
        let short = repair_max_tokens("字".repeat(500).as_str());
        let long = repair_max_tokens("字".repeat(6000).as_str());
        assert!(short >= 1536 && short <= 16384, "{short}");
        assert!(long > short, "{long} vs {short}");
        assert!(long <= 16384, "{long}");
    }

    #[test]
    fn coverage_and_audit_helpers() {
        let audit = json!({"contract_coverage":{"must_do_total":4,"must_do_hit":3}});
        assert!((coverage_of(&audit) - 0.75).abs() < 1e-9);

        let audit = json!({
            "p0": [
                {"code": "pov"},
                {"code": "timeline"},
                {"code": "contract_missing"}
            ],
            "p1": []
        });
        let normalized = normalize_audit(audit);
        assert_eq!(arr_len(&normalized, "p0"), 1);
        assert_eq!(arr_len(&normalized, "p1"), 2);
        assert_eq!(paragraph_change_ratio("a\n\nb", "a\n\nb"), 0.0);
        assert_eq!(paragraph_change_ratio("a\n\nb", "a\n\nc"), 0.5);
    }
}
