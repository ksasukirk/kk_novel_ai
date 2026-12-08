//! 提示词覆盖管理：列出、读取、保存、恢复默认。
//! 代码路径: kk_novel_ai/src-tauri/src/prompt_store.rs
//!
//! 覆盖文件：`{app_data}/prompts/zh-CN/{name}.md`
//! 内置模板只保留中文；英文 / 日文由 `prompt_translate` 在运行时翻译并缓存。

use crate::error::{AppError, AppResult};
use crate::paths;
use crate::prompt_i18n;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub struct PromptInfo {
    pub name: &'static str,
    pub group: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

/// 所有可编辑提示词。新增提示词时必须同时加到 `prompt_i18n` 的内置 match。
pub const PROMPTS: &[PromptInfo] = &[
    PromptInfo {
        name: "continue_chapter.md",
        group: "核心写作",
        label: "续写正文",
        description: "常规续写；未开启缓存友好时使用。",
    },
    PromptInfo {
        name: "continue_chapter_cache.md",
        group: "核心写作",
        label: "续写正文（缓存友好）",
        description: "默认续写模板；稳定内容在前，易变内容在后。",
    },
    PromptInfo {
        name: "same_slot_variant.md",
        group: "核心写作",
        label: "同位置重写",
        description: "按当前块指令从零重写同一段。",
    },
    PromptInfo {
        name: "polish.md",
        group: "核心写作",
        label: "润色",
        description: "润色选中文本。",
    },
    PromptInfo {
        name: "length_fill.md",
        group: "核心写作",
        label: "字数补写",
        description: "未到目标字数时在同一场景补写。",
    },
    PromptInfo {
        name: "scene_complete.md",
        group: "核心写作",
        label: "收束补全",
        description: "半句或场景未收束时补完。",
    },
    PromptInfo {
        name: "outline_expand.md",
        group: "大纲与结构",
        label: "章纲扩写",
        description: "把一个想法扩成章纲。",
    },
    PromptInfo {
        name: "outline_to_chapters.md",
        group: "大纲与结构",
        label: "全书拆章",
        description: "把全书大纲拆成章节列表。",
    },
    PromptInfo {
        name: "outline_to_beats.md",
        group: "大纲与结构",
        label: "章纲拆节拍",
        description: "把章纲拆成场景节拍。",
    },
    PromptInfo {
        name: "outline_to_mindmap.md",
        group: "大纲与结构",
        label: "大纲思维导图",
        description: "把大纲整理成思维导图 JSON。",
    },
    PromptInfo {
        name: "section_plan.md",
        group: "大纲与结构",
        label: "分节规划",
        description: "分析本章需要几节。",
    },
    PromptInfo {
        name: "plan_volume.md",
        group: "长篇规划",
        label: "卷规划",
        description: "生成 50–150 章的卷纲、地图、反派阶梯、卷末高潮。",
    },
    PromptInfo {
        name: "plan_arc.md",
        group: "长篇规划",
        label: "弧规划",
        description: "把卷纲拆成 10–30 章的弧，含小高潮与伏笔。",
    },
    PromptInfo {
        name: "chapter_contract.md",
        group: "长篇规划",
        label: "章节合同",
        description: "生成单章结构化合同：必达、禁止、状态变化、钩子。",
    },
    PromptInfo {
        name: "chapter_summary.md",
        group: "记忆与状态",
        label: "章摘要",
        description: "写后生成章摘要快照。",
    },
    PromptInfo {
        name: "block_digest.md",
        group: "记忆与状态",
        label: "块摘要",
        description: "生成块级记忆，供下一轮续写。",
    },
    PromptInfo {
        name: "story_sync.md",
        group: "记忆与状态",
        label: "总谱同步",
        description: "从正文抽取故事线/时间线/关系/Canon 补丁。",
    },
    PromptInfo {
        name: "state_extract.md",
        group: "记忆与状态",
        label: "状态抽取",
        description: "从正文抽取实体状态变化，写入故事状态库。",
    },
    PromptInfo {
        name: "quality_audit.md",
        group: "记忆与状态",
        label: "质量审计",
        description: "检查合同覆盖、连续性、节奏与注水。",
    },
    PromptInfo {
        name: "repair_chapter.md",
        group: "记忆与状态",
        label: "P1 章节修复",
        description: "只修复审计列出的 P1 问题，尽量保留原文。",
    },
    PromptInfo {
        name: "cast_extract.md",
        group: "角色与素材",
        label: "角色抽取",
        description: "从正文抽取新出场角色。",
    },
    PromptInfo {
        name: "lore_extract.md",
        group: "角色与素材",
        label: "设定蒸馏",
        description: "从正文/导入文本蒸馏设定卡。",
    },
    PromptInfo {
        name: "trope_extract.md",
        group: "角色与素材",
        label: "情节抽取",
        description: "从正文抽取情节/喜好卡。",
    },
    PromptInfo {
        name: "trope_refine.md",
        group: "角色与素材",
        label: "情节卡优化",
        description: "优化单张情节/喜好卡。",
    },
    PromptInfo {
        name: "rebuild_chapter_from_body.md",
        group: "角色与素材",
        label: "正文反推结构",
        description: "从已有正文反推章纲与结构。",
    },
    PromptInfo {
        name: "suggest_book_title.md",
        group: "辅助",
        label: "生成书名",
        description: "根据大纲生成书名。",
    },
    PromptInfo {
        name: "novel_search.md",
        group: "辅助",
        label: "作品搜索",
        description: "智能搜索作品库。",
    },
    PromptInfo {
        name: "consistency_check.md",
        group: "辅助",
        label: "一致性检查",
        description: "检查设定与正文矛盾。",
    },
    PromptInfo {
        name: "beats_to_storyboard.md",
        group: "辅助",
        label: "分镜表",
        description: "节拍转分镜 JSON。",
    },
    PromptInfo {
        name: "content_to_image_prompt.md",
        group: "辅助",
        label: "绘图提示词",
        description: "正文/分镜转绘图提示词。",
    },
    PromptInfo {
        name: "title_translate.md",
        group: "辅助",
        label: "标题翻译",
        description: "书名与章标题翻译。",
    },
    PromptInfo {
        name: "body_translate.md",
        group: "辅助",
        label: "正文翻译",
        description: "按块翻译正文。",
    },
    PromptInfo {
        name: "prompt_translate.md",
        group: "辅助",
        label: "提示词模板翻译",
        description: "把中文提示词翻译成英文 / 日文时使用的指令。",
    },
    PromptInfo {
        name: "json_translate.md",
        group: "辅助",
        label: "JSON 文案翻译",
        description: "把界面文案、长篇指令、提示词元数据翻译成目标语时使用的指令。",
    },
    PromptInfo {
        name: "ai_outline_patch.md",
        group: "AI 助手",
        label: "AI 大纲助手",
        description: "一句话指令修改全书大纲与章纲，返回可勾选应用的 JSON 补丁。",
    },
    PromptInfo {
        name: "ai_lore_patch.md",
        group: "AI 助手",
        label: "AI 设定助手",
        description: "一句话指令新增/修改角色与世界观设定，返回可勾选应用的 JSON 补丁。",
    },
];

#[derive(Serialize)]
pub struct PromptListItem {
    pub name: String,
    pub group: String,
    pub label: String,
    pub description: String,
    pub locale: String,
    pub overridden: bool,
    pub default_chars: usize,
    pub override_chars: usize,
    pub variables: Vec<String>,
}

#[derive(Serialize)]
pub struct PromptDetail {
    pub name: String,
    pub group: String,
    pub label: String,
    pub description: String,
    pub locale: String,
    pub overridden: bool,
    pub default_text: String,
    pub override_text: Option<String>,
    pub effective_text: String,
    pub path: String,
    pub variables: Vec<String>,
}

fn normalize_locale(_raw: &str) -> String {
    // 内置模板只保留中文；英文 / 日文由 prompt_translate 在运行时即时翻译。
    "zh-CN".into()
}

/// 提示词分组 / 标题 / 说明的中文源，供 `i18n_translate` 翻译成界面语言。
pub fn meta_source() -> serde_json::Value {
    let mut groups = serde_json::Map::new();
    let mut items = serde_json::Map::new();
    for info in PROMPTS {
        groups
            .entry(info.group.to_string())
            .or_insert_with(|| serde_json::Value::String(info.group.to_string()));
        items.insert(
            info.name.to_string(),
            serde_json::json!({ "label": info.label, "description": info.description }),
        );
    }
    serde_json::json!({ "groups": groups, "items": items })
}

fn translated_group(group: &str) -> Option<String> {
    let locale = crate::i18n::ui_locale();
    if locale == "zh-CN" {
        return None;
    }
    let meta = crate::i18n_translate::prompt_meta(&locale)?;
    meta.get("groups")?
        .get(group)?
        .as_str()
        .map(|s| s.to_string())
}

fn translated_item(name: &str, field: &str) -> Option<String> {
    let locale = crate::i18n::ui_locale();
    if locale == "zh-CN" {
        return None;
    }
    let meta = crate::i18n_translate::prompt_meta(&locale)?;
    meta.get("items")?
        .get(name)?
        .get(field)?
        .as_str()
        .map(|s| s.to_string())
}

fn find(name: &str) -> AppResult<&'static PromptInfo> {
    PROMPTS
        .iter()
        .find(|p| p.name == name)
        .ok_or_else(|| AppError::msg(format!("unknown prompt: {name}")))
}

fn override_path(name: &str, locale: &str) -> AppResult<PathBuf> {
    Ok(paths::prompts_dir()?.join(locale).join(name))
}

fn read_override(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .filter(|text| !text.trim().is_empty())
}

pub fn extract_variables(template: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut rest = template;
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
    out
}

pub fn list(locale: &str) -> AppResult<Vec<PromptListItem>> {
    let loc = normalize_locale(locale);
    let mut out = Vec::with_capacity(PROMPTS.len());
    for info in PROMPTS {
        let path = override_path(info.name, &loc)?;
        let over = read_override(&path);
        let default_text = prompt_i18n::builtin_prompt(info.name);
        out.push(PromptListItem {
            name: info.name.into(),
            group: translated_group(info.group).unwrap_or_else(|| info.group.into()),
            label: translated_item(info.name, "label").unwrap_or_else(|| info.label.into()),
            description: translated_item(info.name, "description")
                .unwrap_or_else(|| info.description.into()),
            locale: loc.clone(),
            overridden: over.is_some(),
            default_chars: default_text.chars().count(),
            override_chars: over.as_ref().map(|s| s.chars().count()).unwrap_or(0),
            variables: extract_variables(default_text),
        });
    }
    Ok(out)
}

pub fn get(name: &str, locale: &str) -> AppResult<PromptDetail> {
    let info = find(name)?;
    let loc = normalize_locale(locale);
    let path = override_path(name, &loc)?;
    let default_text = prompt_i18n::builtin_prompt(name).to_string();
    let override_text = read_override(&path);
    let effective_text = override_text
        .clone()
        .unwrap_or_else(|| default_text.clone());
    Ok(PromptDetail {
        name: info.name.into(),
        group: translated_group(info.group).unwrap_or_else(|| info.group.into()),
        label: translated_item(info.name, "label").unwrap_or_else(|| info.label.into()),
        description: translated_item(info.name, "description")
            .unwrap_or_else(|| info.description.into()),
        locale: loc,
        overridden: override_text.is_some(),
        default_text: default_text.clone(),
        override_text,
        effective_text,
        path: path.display().to_string(),
        variables: extract_variables(&default_text),
    })
}

pub fn save(name: &str, locale: &str, text: &str) -> AppResult<PromptDetail> {
    let _ = find(name)?;
    let loc = normalize_locale(locale);
    let text = text.replace("\r\n", "\n");
    if text.chars().count() > 200_000 {
        return Err(AppError::msg("prompt too large (max 200000 chars)"));
    }
    if text.trim().is_empty() {
        return Err(AppError::msg("prompt is empty"));
    }
    let path = override_path(name, &loc)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("md.tmp");
    std::fs::write(&tmp, text.as_bytes())?;
    match std::fs::rename(&tmp, &path) {
        Ok(()) => {}
        Err(_) => {
            // Windows 上目标存在时 rename 可能失败：退化为直接覆盖。
            let _ = std::fs::remove_file(&path);
            std::fs::rename(&tmp, &path)?;
        }
    }
    prompt_i18n::invalidate_override(name, &loc);
    get(name, &loc)
}

pub fn reset(name: &str, locale: &str) -> AppResult<PromptDetail> {
    let _ = find(name)?;
    let loc = normalize_locale(locale);
    let path = override_path(name, &loc)?;
    match std::fs::remove_file(&path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    prompt_i18n::invalidate_override(name, &loc);
    get(name, &loc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variables_are_deduped_in_order() {
        let vars = extract_variables("a {{x}} b {{ y }} c {{x}}");
        assert_eq!(vars, vec!["x".to_string(), "y".to_string()]);
    }

    #[test]
    fn all_prompts_resolve_to_non_empty_builtin() {
        for info in PROMPTS {
            let text = prompt_i18n::builtin_prompt(info.name);
            assert!(
                !text.trim().is_empty(),
                "missing builtin prompt: {}",
                info.name
            );
        }
    }

    /// 中文模板是唯一内置来源；英文 / 日文由运行时翻译缓存提供。
    #[test]
    fn translated_prompt_dirs_are_gone() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("prompts");
        for loc in ["en", "ja"] {
            let dir = root.join(loc);
            assert!(!dir.exists(), "不应再保留 {loc} 提示词目录");
        }
    }

    /// `src-tauri/prompts/` 下的每个 md 都必须能在提示词页里编辑。
    #[test]
    fn every_prompt_file_is_registered() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("prompts");
        let mut on_disk: Vec<String> = Vec::new();
        for entry in std::fs::read_dir(&root).expect("prompts dir") {
            let path = entry.expect("entry").path();
            if path.is_file() && path.extension().map(|e| e == "md").unwrap_or(false) {
                on_disk.push(path.file_name().unwrap().to_string_lossy().to_string());
            }
        }
        on_disk.sort();
        let mut registered: Vec<String> = PROMPTS.iter().map(|p| p.name.to_string()).collect();
        registered.sort();
        assert_eq!(
            on_disk, registered,
            "src-tauri/prompts 下的 md 与 PROMPTS 注册表不一致"
        );
    }

    /// 列表要覆盖注册表里的全部提示词，并带出默认文本与变量。
    #[test]
    fn list_returns_every_prompt() {
        let rows = list("zh-CN").expect("list prompts");
        assert_eq!(rows.len(), PROMPTS.len());
        assert!(rows.iter().all(|r| r.default_chars > 0), "存在空内置模板");
        assert!(
            rows.iter().any(|r| !r.variables.is_empty()),
            "未解析出任何变量"
        );
        assert!(rows.iter().all(|r| r.locale == "zh-CN"));
    }

    #[test]
    fn meta_source_covers_every_prompt_and_group() {
        let meta = meta_source();
        let items = meta["items"].as_object().expect("items");
        let groups = meta["groups"].as_object().expect("groups");
        assert_eq!(items.len(), PROMPTS.len());
        for info in PROMPTS {
            assert!(items.contains_key(info.name), "{}", info.name);
            assert!(groups.contains_key(info.group), "{}", info.group);
        }
    }

    /// 内置提示词里不写露骨解剖 / 性行为规则。
    #[test]
    fn builtin_prompts_stay_clean() {
        const BANNED: &[&str] = &[
            "阴茎", "阴道", "尿道", "后穴", "射精", "鸡巴", "睾丸", "penis", "vagina", "urethra",
            "ejaculat", "testes", "cock",
        ];
        for info in PROMPTS {
            let text = prompt_i18n::builtin_prompt(info.name).to_lowercase();
            for word in BANNED {
                assert!(
                    !text.contains(&word.to_lowercase()),
                    "{} 含露骨用语 {word}",
                    info.name
                );
            }
        }
    }
}
