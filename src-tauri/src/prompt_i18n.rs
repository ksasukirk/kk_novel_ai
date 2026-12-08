//! 写作 prompt：内置模板只保留中文；英文 / 日文按需即时翻译（见 `prompt_translate`）。
//! 代码路径: kk_novel_ai/src-tauri/src/prompt_i18n.rs
//!
//! 运行时优先读取用户覆盖：`{app_data}/prompts/zh-CN/{name}.md`
//! 覆盖文件缺失或为空时回退到编译期内置中文模板。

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

fn override_path(name: &str) -> Option<PathBuf> {
    crate::paths::prompts_dir()
        .ok()
        .map(|dir| dir.join("zh-CN").join(name))
}

/// 按当前写作语言取实际生效的 prompt（用户覆盖 > 中文内置 > 目标语翻译缓存）。
pub fn prompt(name: &str) -> &'static str {
    let loc = prompt_locale_for(name);
    prompt_in_locale(name, &loc)
}

/// 指定语言的 prompt：中文直接走覆盖 / 内置，其它语言优先用已缓存的翻译。
pub fn prompt_in_locale(name: &str, locale: &str) -> &'static str {
    let loc = crate::settings::AppSettings::normalize_locale_code(locale);
    if loc != "zh-CN" {
        if let Some(text) = crate::prompt_translate::cached(name, &loc) {
            return text;
        }
    }
    zh_prompt(name)
}

/// 中文模板（用户覆盖优先）。其它语言的翻译源也取自这里。
pub fn zh_prompt(name: &str) -> &'static str {
    let Some(path) = override_path(name) else {
        return builtin_prompt(name);
    };
    let mtime = std::fs::metadata(&path)
        .ok()
        .and_then(|m| m.modified().ok());
    if mtime.is_none() {
        cache().lock().ok().map(|mut c| c.remove(name));
        return builtin_prompt(name);
    }
    if let Ok(guard) = cache().lock() {
        if let Some(entry) = guard.get(name) {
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
        _ => builtin_prompt(name),
    };
    if let Ok(mut guard) = cache().lock() {
        guard.insert(name.to_string(), CacheEntry { mtime, text });
    }
    text
}

/// 保存 / 重置覆盖文件后调用：清中文覆盖缓存，并让翻译缓存失效。
pub fn invalidate_override(name: &str, _locale: &str) {
    if let Ok(mut guard) = cache().lock() {
        guard.remove(name);
    }
    crate::prompt_translate::invalidate(name);
}

/// 编译期内置中文模板（不读磁盘）。
pub fn builtin_prompt(name: &str) -> &'static str {
    match name {
        "prompt_translate.md" => include_str!("../prompts/prompt_translate.md"),
        "json_translate.md" => include_str!("../prompts/json_translate.md"),
        "ai_outline_patch.md" => include_str!("../prompts/ai_outline_patch.md"),
        "ai_lore_patch.md" => include_str!("../prompts/ai_lore_patch.md"),
        "continue_chapter.md" => include_str!("../prompts/continue_chapter.md"),
        "continue_chapter_cache.md" => include_str!("../prompts/continue_chapter_cache.md"),
        "same_slot_variant.md" => include_str!("../prompts/same_slot_variant.md"),
        "polish.md" => include_str!("../prompts/polish.md"),
        "outline_expand.md" => include_str!("../prompts/outline_expand.md"),
        "consistency_check.md" => include_str!("../prompts/consistency_check.md"),
        "chapter_summary.md" => include_str!("../prompts/chapter_summary.md"),
        "story_sync.md" => include_str!("../prompts/story_sync.md"),
        "block_digest.md" => include_str!("../prompts/block_digest.md"),
        "rebuild_chapter_from_body.md" => include_str!("../prompts/rebuild_chapter_from_body.md"),
        "cast_extract.md" => include_str!("../prompts/cast_extract.md"),
        "section_plan.md" => include_str!("../prompts/section_plan.md"),
        "outline_to_beats.md" => include_str!("../prompts/outline_to_beats.md"),
        "outline_to_chapters.md" => include_str!("../prompts/outline_to_chapters.md"),
        "outline_to_mindmap.md" => include_str!("../prompts/outline_to_mindmap.md"),
        "beats_to_storyboard.md" => include_str!("../prompts/beats_to_storyboard.md"),
        "content_to_image_prompt.md" => include_str!("../prompts/content_to_image_prompt.md"),
        "length_fill.md" => include_str!("../prompts/length_fill.md"),
        "scene_complete.md" => include_str!("../prompts/scene_complete.md"),
        "suggest_book_title.md" => include_str!("../prompts/suggest_book_title.md"),
        "lore_extract.md" => include_str!("../prompts/lore_extract.md"),
        "trope_extract.md" => include_str!("../prompts/trope_extract.md"),
        "trope_refine.md" => include_str!("../prompts/trope_refine.md"),
        "novel_search.md" => include_str!("../prompts/novel_search.md"),
        "title_translate.md" => include_str!("../prompts/title_translate.md"),
        "body_translate.md" => include_str!("../prompts/body_translate.md"),
        "plan_volume.md" => include_str!("../prompts/plan_volume.md"),
        "plan_arc.md" => include_str!("../prompts/plan_arc.md"),
        "chapter_contract.md" => include_str!("../prompts/chapter_contract.md"),
        "state_extract.md" => include_str!("../prompts/state_extract.md"),
        "quality_audit.md" => include_str!("../prompts/quality_audit.md"),
        "repair_chapter.md" => include_str!("../prompts/repair_chapter.md"),
        _ => "",
    }
}

/// 标题翻译 prompt 跟目标语。
pub fn title_translate_prompt(locale: &str) -> &'static str {
    prompt_in_locale("title_translate.md", locale)
}

/// 正文翻译 prompt 跟目标语。
pub fn body_translate_prompt(locale: &str) -> &'static str {
    prompt_in_locale("body_translate.md", locale)
}
