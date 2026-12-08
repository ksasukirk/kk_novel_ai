//! 网文节奏检查：钩子重复、爽点断档、信息密度、复读率。
//! 代码路径: kk_novel_ai/src-tauri/src/longform/pacing.rs

use super::{AuditIssue, ContractRecord};
use crate::error::{AppError, AppResult};
use rusqlite::params;
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
pub struct PacingProfile {
    pub genre_pack: String,
    pub small_climax_every: u32,
    pub mid_climax_every: u32,
    pub payoff_every: u32,
    pub min_info_density: f64,
    pub max_repeat_ratio: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PacingSlot {
    pub chapter_no: u32,
    pub slot: String,
    pub label: String,
    pub requirements: Vec<String>,
    pub payoff_required: bool,
    pub hook_hint: String,
}

pub fn slot_for(chapter_no: u32, genre_pack: &str) -> PacingSlot {
    slot_for_with_volume(chapter_no, genre_pack, false)
}

pub fn slot_for_with_volume(chapter_no: u32, genre_pack: &str, volume_end: bool) -> PacingSlot {
    let p = profile_for(genre_pack);
    let n = chapter_no.max(1);
    if volume_end && n > 3 {
        return PacingSlot {
            chapter_no: n,
            slot: "volume_climax".into(),
            label: "卷末大高潮".into(),
            requirements: vec![
                "兑现本卷最大承诺或击败本卷主要对手".into(),
                "给本卷主角/关系/战力一个阶段性结果".into(),
                "结尾留下下一卷的更大钩子".into(),
            ],
            payoff_required: true,
            hook_hint: "优先：反转 / 危机 / 期待".into(),
        };
    }
    if n == 1 {
        return PacingSlot {
            chapter_no: n,
            slot: "golden_1".into(),
            label: "黄金第一章".into(),
            requirements: vec![
                "开篇 300 字内出现主角/目标/冲突".into(),
                "不要大段世界观说明".into(),
                "结尾必须留一个追读钩子".into(),
            ],
            payoff_required: false,
            hook_hint: "优先：危机 / 悬念 / 期待".into(),
        };
    }
    if n == 2 {
        return PacingSlot {
            chapter_no: n,
            slot: "golden_2".into(),
            label: "黄金第二章".into(),
            requirements: vec![
                "第一次明确爽点或能力展示".into(),
                "让读者看到主角的独特优势".into(),
                "结尾钩子升级".into(),
            ],
            payoff_required: true,
            hook_hint: "优先：奖励 / 反转 / 期待".into(),
        };
    }
    if n == 3 {
        return PacingSlot {
            chapter_no: n,
            slot: "golden_3".into(),
            label: "黄金第三章".into(),
            requirements: vec![
                "给出更大的目标或更强阻力".into(),
                "兑现一个小爽点，同时抛出更大悬念".into(),
                "让读者愿意追下一章".into(),
            ],
            payoff_required: true,
            hook_hint: "优先：反转 / 危机 / 倒计时".into(),
        };
    }
    if p.mid_climax_every > 0 && n % p.mid_climax_every == 0 {
        return PacingSlot {
            chapter_no: n,
            slot: "mid_climax".into(),
            label: "中高潮".into(),
            requirements: vec![
                "冲突升级到本弧最高点".into(),
                "必须有一个明确爽点或重大代价".into(),
                "卷/弧目标推进一大步".into(),
            ],
            payoff_required: true,
            hook_hint: "优先：反转 / 危机".into(),
        };
    }
    if p.small_climax_every > 0 && n % p.small_climax_every == 0 {
        return PacingSlot {
            chapter_no: n,
            slot: "small_climax".into(),
            label: "小高潮".into(),
            requirements: vec![
                "本章要有一个小规模冲突爆发".into(),
                "给出阶段性结果或小爽点".into(),
                "结尾留新的问题".into(),
            ],
            payoff_required: true,
            hook_hint: "优先：奖励 / 期待".into(),
        };
    }
    PacingSlot {
        chapter_no: n,
        slot: "normal".into(),
        label: "常规推进".into(),
        requirements: vec![
            "推进一个小目标".into(),
            "不要连续复述上一章".into(),
            "结尾钩子与最近 3 章不同类型".into(),
        ],
        payoff_required: false,
        hook_hint: "六类钩子轮换".into(),
    }
}

pub fn slot_prompt_with_volume(chapter_no: u32, genre_pack: &str, volume_end: bool) -> String {
    let s = slot_for_with_volume(chapter_no, genre_pack, volume_end);
    let req = s
        .requirements
        .iter()
        .map(|x| format!("- {x}"))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "第 {} 章节奏槽：{}（{}）\n要求：\n{}\n钩子建议：{}\npayoff_required={}",
        s.chapter_no, s.label, s.slot, req, s.hook_hint, s.payoff_required
    )
}

pub fn profile_for(genre_pack: &str) -> PacingProfile {
    let g = genre_pack.trim().to_ascii_lowercase();
    let (small, mid, payoff) = match g.as_str() {
        "xuanhuan" => (5, 15, 3),
        "xianxia" => (6, 18, 4),
        "dushi" => (4, 12, 3),
        "kehuan" => (6, 18, 4),
        "yanqing" => (5, 12, 3),
        _ => (5, 15, 3),
    };
    PacingProfile {
        genre_pack: if g.is_empty() { "auto".into() } else { g },
        small_climax_every: small,
        mid_climax_every: mid,
        payoff_every: payoff,
        min_info_density: 0.55,
        max_repeat_ratio: 0.25,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PacingAudit {
    pub chapter_id: String,
    pub profile: PacingProfile,
    pub issues: Vec<AuditIssue>,
    pub metrics: Value,
}

fn ngrams(text: &str, n: usize) -> Vec<String> {
    let chars: Vec<char> = text
        .chars()
        .filter(|c| {
            !c.is_whitespace()
                && !matches!(
                    c,
                    '，' | '。' | '；' | '：' | '、' | '！' | '？' | ',' | '.' | '!' | '?'
                )
        })
        .collect();
    if chars.len() < n {
        return Vec::new();
    }
    chars
        .windows(n)
        .map(|w| w.iter().collect::<String>())
        .collect()
}

fn contract_of(value: &Value) -> &Value {
    value
}

fn hook_type(value: &Value) -> String {
    contract_of(value)
        .get("hook_type")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn payoff(value: &Value) -> String {
    contract_of(value)
        .get("payoff")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn chapter_no(value: &Value, fallback: i64) -> i64 {
    contract_of(value)
        .get("chapter_no")
        .and_then(|v| v.as_i64())
        .unwrap_or(fallback)
}

fn dialogue_and_action_ratios(text: &str) -> (f64, f64) {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return (0.0, 0.0);
    }
    let mut in_quote = false;
    let mut dialogue = 0usize;
    for c in &chars {
        match c {
            '“' | '「' | '『' => in_quote = true,
            '”' | '」' | '』' => in_quote = false,
            _ if in_quote => dialogue += 1,
            _ => {}
        }
    }
    let action_words = [
        "打", "踢", "跑", "冲", "抓", "推", "拉", "拽", "挥", "砍", "刺", "射", "扑", "躲", "挡",
        "摔", "砸", "踩", "跃", "追", "逃", "撞", "掐", "按", "踹",
    ];
    let mut action_chars = 0usize;
    let mut sentence = String::new();
    for c in &chars {
        if matches!(c, '。' | '！' | '？' | '\n') {
            if action_words.iter().any(|w| sentence.contains(w)) {
                action_chars += sentence.chars().count();
            }
            sentence.clear();
        } else {
            sentence.push(*c);
        }
    }
    if action_words.iter().any(|w| sentence.contains(w)) {
        action_chars += sentence.chars().count();
    }
    (
        dialogue as f64 / chars.len() as f64,
        action_chars.min(chars.len()) as f64 / chars.len() as f64,
    )
}

fn load_contracts(root: &Path) -> AppResult<Vec<(String, Value)>> {
    let conn = crate::storage::work_store::open_work_db(root)?;
    let mut stmt = conn
        .prepare(
            "SELECT c.chapter_id, c.value_json
             FROM longform_contracts c
             LEFT JOIN chapters ch ON ch.id = c.chapter_id
             ORDER BY COALESCE(ch.sort_order, 999999), c.updated_at",
        )
        .map_err(|e| AppError::msg(format!("pacing contracts: {e}")))?;
    let rows = stmt
        .query_map(params![], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(|e| AppError::msg(format!("pacing contracts: {e}")))?;
    let mut out = Vec::new();
    for row in rows {
        let (id, text) = row.map_err(|e| AppError::msg(format!("pacing contracts: {e}")))?;
        let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        out.push((id, value));
    }
    Ok(out)
}

pub fn audit(
    root: &Path,
    chapter_id: &str,
    text: &str,
    genre_pack: &str,
) -> AppResult<PacingAudit> {
    let chapter_id = chapter_id.trim();
    let text = text.trim();
    let profile = profile_for(genre_pack);
    let mut issues: Vec<AuditIssue> = Vec::new();
    let contracts = load_contracts(root)?;
    let pos = contracts
        .iter()
        .position(|(id, _)| id == chapter_id)
        .unwrap_or(contracts.len());
    let current = contracts
        .get(pos)
        .map(|(_, v)| v.clone())
        .or_else(|| {
            super::get_contract(root, chapter_id)
                .ok()
                .flatten()
                .map(|r: ContractRecord| r.contract)
        })
        .unwrap_or(Value::Null);
    let current_no = chapter_no(&current, pos as i64 + 1);
    let slot = slot_for(current_no.max(1) as u32, &profile.genre_pack);

    let current_hook = hook_type(&current);
    let mut same_hook = 0usize;
    for (_, prev) in contracts
        .iter()
        .rev()
        .skip(contracts.len().saturating_sub(pos))
        .take(2)
    {
        if !current_hook.is_empty() && hook_type(prev) == current_hook {
            same_hook += 1;
        }
    }
    if same_hook >= 2 {
        issues.push(AuditIssue {
            severity: "p1".into(),
            code: "hook_repeat".into(),
            message: format!("最近 3 章连续使用同一种钩子「{current_hook}」"),
            evidence: String::new(),
            suggestion: "换一种钩子类型：危机/悬念/期待/反转/奖励/倒计时".into(),
        });
    }
    if current_hook.is_empty() {
        issues.push(AuditIssue {
            severity: "p1".into(),
            code: "missing_hook_type".into(),
            message: "合同没有 hook_type".into(),
            evidence: String::new(),
            suggestion: "给本章合同补一个钩子类型".into(),
        });
    }

    let mut payoff_gap = 0usize;
    for (_, prev) in contracts
        .iter()
        .rev()
        .skip(contracts.len().saturating_sub(pos))
        .take(profile.payoff_every as usize)
    {
        if payoff(prev).is_empty() {
            payoff_gap += 1;
        }
    }
    if payoff(&current).is_empty() && payoff_gap >= profile.payoff_every as usize {
        issues.push(AuditIssue {
            severity: "p1".into(),
            code: "no_payoff".into(),
            message: format!(
                "连续 {} 章没有爽点/承诺兑现，题材建议每 {} 章一次",
                payoff_gap, profile.payoff_every
            ),
            evidence: String::new(),
            suggestion: "补一个打脸/升级/获得/反转型爽点".into(),
        });
    }
    if slot.payoff_required && payoff(&current).is_empty() {
        issues.push(AuditIssue {
            severity: "p1".into(),
            code: "pacing_payoff_required".into(),
            message: format!("本章节奏槽「{}」要求有 payoff", slot.label),
            evidence: String::new(),
            suggestion: "补一个阶段性爽点/承诺兑现".into(),
        });
    }

    let chars = text.chars().count();
    let (dialogue_ratio, action_ratio) = dialogue_and_action_ratios(text);
    let grams = ngrams(text, 4);
    let total = grams.len().max(1);
    let unique: HashSet<&String> = grams.iter().collect();
    let mut counts: HashMap<&String, usize> = HashMap::new();
    for g in &grams {
        *counts.entry(g).or_insert(0) += 1;
    }
    let repeated: usize = counts.values().filter(|n| **n > 1).sum();
    let info_density = unique.len() as f64 / total as f64;
    let repeat_ratio = repeated as f64 / total as f64;

    if info_density < profile.min_info_density {
        issues.push(AuditIssue {
            severity: "p1".into(),
            code: "low_info_density".into(),
            message: format!(
                "信息密度偏低：{:.0}%（阈值 {:.0}%）",
                info_density * 100.0,
                profile.min_info_density * 100.0
            ),
            evidence: String::new(),
            suggestion: "删掉复述/车轱辘话，增加新信息、新动作或新冲突".into(),
        });
    }
    if repeat_ratio > profile.max_repeat_ratio {
        issues.push(AuditIssue {
            severity: "p1".into(),
            code: "high_repetition".into(),
            message: format!(
                "复读率偏高：{:.0}%（阈值 {:.0}%）",
                repeat_ratio * 100.0,
                profile.max_repeat_ratio * 100.0
            ),
            evidence: String::new(),
            suggestion: "合并重复句，换动作/感官/对白推进".into(),
        });
    }

    let target = current
        .get("word_target")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;
    if target > 0 && chars < (target as f64 * 0.6) as usize {
        issues.push(AuditIssue {
            severity: "p1".into(),
            code: "length_short".into(),
            message: format!("正文 {chars} 字，明显低于目标 {target}"),
            evidence: String::new(),
            suggestion: "在同一场景补足过程与冲突，不要跳场".into(),
        });
    }

    let metrics = serde_json::json!({
        "chapter_no": current_no,
        "chars": chars,
        "info_density": (info_density * 1000.0).round() / 1000.0,
        "repeat_ratio": (repeat_ratio * 1000.0).round() / 1000.0,
        "dialogue_ratio": (dialogue_ratio * 1000.0).round() / 1000.0,
        "action_ratio": (action_ratio * 1000.0).round() / 1000.0,
        "hook_type": current_hook,
        "same_hook_prev": same_hook,
        "payoff_gap": payoff_gap,
        "pacing_slot": slot,
        "profile": profile,
    });
    Ok(PacingAudit {
        chapter_id: chapter_id.to_string(),
        profile,
        issues,
        metrics,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialogue_and_action_ratio_are_positive() {
        let (d, a) = dialogue_and_action_ratios("“你来了。”他推开门，冲了进去。");
        assert!(d > 0.0, "dialogue={d}");
        assert!(a > 0.0, "action={a}");
    }

    #[test]
    fn volume_end_overrides_climax() {
        assert_eq!(
            slot_for_with_volume(15, "xuanhuan", true).slot,
            "volume_climax"
        );
        assert!(slot_for_with_volume(15, "xuanhuan", true).payoff_required);
    }
}
