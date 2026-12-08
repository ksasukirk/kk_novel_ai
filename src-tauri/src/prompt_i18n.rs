//! 写作 prompt 按 AppSettings.writing_locale 选择
//! 代码路径: kk_novel_ai/src-tauri/src/prompt_i18n.rs
//!
//! 运行时优先读取用户覆盖：`{app_data}/prompts/{locale}/{name}.md`
//! 覆盖文件缺失或为空时回退到编译期内置模板。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

/// 当前写作语言：`zh-CN` | `en` | `ja`
pub fn writing_locale() -> String {
    match crate::settings::load_settings() {
        Ok(s) => crate::settings::AppSettings::normalize_locale_code(&s.writing_locale),
        Err(_) => "zh-CN".into(),
    }
}

fn prompt_locale_for(name: &str) -> String {
    if name == "novel_search.md" {
        match crate::settings::load_settings() {
            Ok(s) => crate::settings::AppSettings::normalize_locale_code(&s.ui_locale),
            Err(_) => "zh-CN".into(),
        }
    } else {
        writing_locale()
    }
}

struct CacheEntry {
    mtime: Option<SystemTime>,
    text: &'static str,
}

static CACHE: OnceLock<Mutex<HashMap<String, CacheEntry>>> = OnceLock::new();

fn cache() -> &'static Mutex<HashMap<String, CacheEntry>> {
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn override_path(name: &str, locale: &str) -> Option<PathBuf> {
    crate::paths::prompts_dir()
        .ok()
        .map(|dir| dir.join(locale).join(name))
}

/// 按 writing_locale 取实际生效的 prompt（用户覆盖优先）。
pub fn prompt(name: &str) -> &'static str {
    let loc = prompt_locale_for(name);
    prompt_in_locale(name, &loc)
}

/// 指定语言的 prompt（用户覆盖优先）。
pub fn prompt_in_locale(name: &str, locale: &str) -> &'static str {
    let loc = crate::settings::AppSettings::normalize_locale_code(locale);
    let Some(path) = override_path(name, &loc) else {
        return builtin_prompt_in_locale(name, &loc);
    };
    let key = format!("{loc}/{name}");
    let mtime = std::fs::metadata(&path)
        .ok()
        .and_then(|m| m.modified().ok());
    if mtime.is_none() {
        cache().lock().ok().map(|mut c| c.remove(&key));
        return builtin_prompt_in_locale(name, &loc);
    }
    if let Ok(guard) = cache().lock() {
        if let Some(entry) = guard.get(&key) {
            if entry.mtime == mtime {
                return entry.text;
            }
        }
    }
    let text = match std::fs::read_to_string(&path) {
        Ok(text) if !text.trim().is_empty() => {
            let leaked: &'static str = Box::leak(text.into_boxed_str());
            leaked
        }
        _ => builtin_prompt_in_locale(name, &loc),
    };
    if let Ok(mut guard) = cache().lock() {
        guard.insert(key, CacheEntry { mtime, text });
    }
    text
}

/// 保存/重置覆盖文件后调用，确保下一次立即读到新内容。
pub fn invalidate_override(name: &str, locale: &str) {
    let loc = crate::settings::AppSettings::normalize_locale_code(locale);
    if let Ok(mut guard) = cache().lock() {
        guard.remove(&format!("{loc}/{name}"));
    }
}

/// 编译期内置模板（不读磁盘）。
pub(crate) fn builtin_prompt_in_locale(name: &str, loc: &str) -> &'static str {
    match (loc, name) {
        ("en", "continue_chapter.md") => include_str!("../prompts/en/continue_chapter.md"),
        ("ja", "continue_chapter.md") => include_str!("../prompts/ja/continue_chapter.md"),
        (_, "continue_chapter.md") => include_str!("../prompts/continue_chapter.md"),

        ("en", "continue_chapter_cache.md") => {
            include_str!("../prompts/en/continue_chapter_cache.md")
        }
        ("ja", "continue_chapter_cache.md") => {
            include_str!("../prompts/ja/continue_chapter_cache.md")
        }
        (_, "continue_chapter_cache.md") => include_str!("../prompts/continue_chapter_cache.md"),

        ("en", "same_slot_variant.md") => include_str!("../prompts/en/same_slot_variant.md"),
        ("ja", "same_slot_variant.md") => include_str!("../prompts/ja/same_slot_variant.md"),
        (_, "same_slot_variant.md") => include_str!("../prompts/same_slot_variant.md"),

        ("en", "polish.md") => include_str!("../prompts/en/polish.md"),
        ("ja", "polish.md") => include_str!("../prompts/ja/polish.md"),
        (_, "polish.md") => include_str!("../prompts/polish.md"),

        ("en", "outline_expand.md") => include_str!("../prompts/en/outline_expand.md"),
        ("ja", "outline_expand.md") => include_str!("../prompts/ja/outline_expand.md"),
        (_, "outline_expand.md") => include_str!("../prompts/outline_expand.md"),

        ("en", "consistency_check.md") => include_str!("../prompts/en/consistency_check.md"),
        ("ja", "consistency_check.md") => include_str!("../prompts/ja/consistency_check.md"),
        (_, "consistency_check.md") => include_str!("../prompts/consistency_check.md"),

        ("en", "chapter_summary.md") => include_str!("../prompts/en/chapter_summary.md"),
        ("ja", "chapter_summary.md") => include_str!("../prompts/ja/chapter_summary.md"),
        (_, "chapter_summary.md") => include_str!("../prompts/chapter_summary.md"),

        ("en", "story_sync.md") => include_str!("../prompts/en/story_sync.md"),
        ("ja", "story_sync.md") => include_str!("../prompts/ja/story_sync.md"),
        (_, "story_sync.md") => include_str!("../prompts/story_sync.md"),

        ("en", "block_digest.md") => include_str!("../prompts/en/block_digest.md"),
        ("ja", "block_digest.md") => include_str!("../prompts/ja/block_digest.md"),
        (_, "block_digest.md") => include_str!("../prompts/block_digest.md"),

        ("en", "rebuild_chapter_from_body.md") => {
            include_str!("../prompts/en/rebuild_chapter_from_body.md")
        }
        ("ja", "rebuild_chapter_from_body.md") => {
            include_str!("../prompts/ja/rebuild_chapter_from_body.md")
        }
        (_, "rebuild_chapter_from_body.md") => {
            include_str!("../prompts/rebuild_chapter_from_body.md")
        }

        ("en", "cast_extract.md") => include_str!("../prompts/en/cast_extract.md"),
        ("ja", "cast_extract.md") => include_str!("../prompts/ja/cast_extract.md"),
        (_, "cast_extract.md") => include_str!("../prompts/cast_extract.md"),

        ("en", "section_plan.md") => include_str!("../prompts/en/section_plan.md"),
        ("ja", "section_plan.md") => include_str!("../prompts/ja/section_plan.md"),
        (_, "section_plan.md") => include_str!("../prompts/section_plan.md"),

        ("en", "outline_to_beats.md") => include_str!("../prompts/en/outline_to_beats.md"),
        ("ja", "outline_to_beats.md") => include_str!("../prompts/ja/outline_to_beats.md"),
        (_, "outline_to_beats.md") => include_str!("../prompts/outline_to_beats.md"),

        ("en", "outline_to_chapters.md") => include_str!("../prompts/en/outline_to_chapters.md"),
        ("ja", "outline_to_chapters.md") => include_str!("../prompts/ja/outline_to_chapters.md"),
        (_, "outline_to_chapters.md") => include_str!("../prompts/outline_to_chapters.md"),

        ("en", "outline_to_mindmap.md") => include_str!("../prompts/en/outline_to_mindmap.md"),
        ("ja", "outline_to_mindmap.md") => include_str!("../prompts/ja/outline_to_mindmap.md"),
        (_, "outline_to_mindmap.md") => include_str!("../prompts/outline_to_mindmap.md"),

        ("en", "beats_to_storyboard.md") => include_str!("../prompts/en/beats_to_storyboard.md"),
        ("ja", "beats_to_storyboard.md") => include_str!("../prompts/ja/beats_to_storyboard.md"),
        (_, "beats_to_storyboard.md") => include_str!("../prompts/beats_to_storyboard.md"),

        ("en", "content_to_image_prompt.md") => {
            include_str!("../prompts/en/content_to_image_prompt.md")
        }
        ("ja", "content_to_image_prompt.md") => {
            include_str!("../prompts/ja/content_to_image_prompt.md")
        }
        (_, "content_to_image_prompt.md") => include_str!("../prompts/content_to_image_prompt.md"),

        ("en", "length_fill.md") => include_str!("../prompts/en/length_fill.md"),
        ("ja", "length_fill.md") => include_str!("../prompts/ja/length_fill.md"),
        (_, "length_fill.md") => include_str!("../prompts/length_fill.md"),

        ("en", "scene_complete.md") => include_str!("../prompts/en/scene_complete.md"),
        ("ja", "scene_complete.md") => include_str!("../prompts/ja/scene_complete.md"),
        (_, "scene_complete.md") => include_str!("../prompts/scene_complete.md"),

        ("en", "suggest_book_title.md") => include_str!("../prompts/en/suggest_book_title.md"),
        ("ja", "suggest_book_title.md") => include_str!("../prompts/ja/suggest_book_title.md"),
        (_, "suggest_book_title.md") => include_str!("../prompts/suggest_book_title.md"),

        ("en", "lore_extract.md") => include_str!("../prompts/en/lore_extract.md"),
        ("ja", "lore_extract.md") => include_str!("../prompts/ja/lore_extract.md"),
        (_, "lore_extract.md") => include_str!("../prompts/lore_extract.md"),

        ("en", "trope_extract.md") => include_str!("../prompts/en/trope_extract.md"),
        ("ja", "trope_extract.md") => include_str!("../prompts/ja/trope_extract.md"),
        (_, "trope_extract.md") => include_str!("../prompts/trope_extract.md"),

        ("en", "trope_refine.md") => include_str!("../prompts/en/trope_refine.md"),
        ("ja", "trope_refine.md") => include_str!("../prompts/ja/trope_refine.md"),
        (_, "trope_refine.md") => include_str!("../prompts/trope_refine.md"),

        ("en", "novel_search.md") => include_str!("../prompts/en/novel_search.md"),
        ("ja", "novel_search.md") => include_str!("../prompts/ja/novel_search.md"),
        (_, "novel_search.md") => include_str!("../prompts/novel_search.md"),

        ("en", "title_translate.md") => include_str!("../prompts/en/title_translate.md"),
        ("ja", "title_translate.md") => include_str!("../prompts/ja/title_translate.md"),
        (_, "title_translate.md") => include_str!("../prompts/title_translate.md"),

        ("en", "body_translate.md") => include_str!("../prompts/en/body_translate.md"),
        ("ja", "body_translate.md") => include_str!("../prompts/ja/body_translate.md"),
        (_, "body_translate.md") => include_str!("../prompts/body_translate.md"),

        // 长篇生成任务：三语均已覆盖
        ("en", "plan_volume.md") => include_str!("../prompts/en/plan_volume.md"),
        ("ja", "plan_volume.md") => include_str!("../prompts/ja/plan_volume.md"),
        (_, "plan_volume.md") => include_str!("../prompts/plan_volume.md"),

        ("en", "plan_arc.md") => include_str!("../prompts/en/plan_arc.md"),
        ("ja", "plan_arc.md") => include_str!("../prompts/ja/plan_arc.md"),
        (_, "plan_arc.md") => include_str!("../prompts/plan_arc.md"),

        ("en", "chapter_contract.md") => include_str!("../prompts/en/chapter_contract.md"),
        ("ja", "chapter_contract.md") => include_str!("../prompts/ja/chapter_contract.md"),
        (_, "chapter_contract.md") => include_str!("../prompts/chapter_contract.md"),

        ("en", "state_extract.md") => include_str!("../prompts/en/state_extract.md"),
        ("ja", "state_extract.md") => include_str!("../prompts/ja/state_extract.md"),
        (_, "state_extract.md") => include_str!("../prompts/state_extract.md"),

        ("en", "quality_audit.md") => include_str!("../prompts/en/quality_audit.md"),
        ("ja", "quality_audit.md") => include_str!("../prompts/ja/quality_audit.md"),
        (_, "quality_audit.md") => include_str!("../prompts/quality_audit.md"),

        ("en", "repair_chapter.md") => include_str!("../prompts/en/repair_chapter.md"),
        ("ja", "repair_chapter.md") => include_str!("../prompts/ja/repair_chapter.md"),
        (_, "repair_chapter.md") => include_str!("../prompts/repair_chapter.md"),

        _ => "",
    }
}

/// 标题翻译 prompt 跟目标语，不跟 writing_locale。
pub fn title_translate_prompt(locale: &str) -> &'static str {
    prompt_in_locale("title_translate.md", locale)
}

/// 正文翻译 prompt 跟目标语。
pub fn body_translate_prompt(locale: &str) -> &'static str {
    prompt_in_locale("body_translate.md", locale)
}
