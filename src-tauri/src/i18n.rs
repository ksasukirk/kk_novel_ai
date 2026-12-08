//! 后端面向用户的文案：只保留中文目录，英文 / 日文按需即时翻译（i18n_translate）。
//! 代码路径: kk_novel_ai/src-tauri/src/i18n.rs

use serde_json::Value;
use std::cell::Cell;
use std::sync::OnceLock;

const ZH_CN_JSON: &str = include_str!("../locales/zh-CN.json");
/// 中文目录的内容哈希：内容变了，旧译文缓存自动失效。
pub const MESSAGES_VERSION: u64 = crate::i18n_translate::version_of(ZH_CN_JSON.as_bytes());

static ZH_CN: OnceLock<Value> = OnceLock::new();

fn parse_catalog(raw: &'static str) -> Value {
    serde_json::from_str(raw).unwrap_or(Value::Null)
}

/// 中文文案目录（翻译源）。
pub(crate) fn zh_catalog() -> &'static Value {
    ZH_CN.get_or_init(|| parse_catalog(ZH_CN_JSON))
}

fn lookup(root: &Value, key: &str) -> Option<String> {
    let mut cur = root;
    for part in key.split('.') {
        cur = cur.get(part)?;
    }
    cur.as_str().map(|s| s.to_string())
}

fn current_ui_locale() -> String {
    thread_local! {
        static IN_LOAD: Cell<bool> = Cell::new(false);
    }
    IN_LOAD.with(|flag| {
        if flag.get() {
            return "zh-CN".to_string();
        }
        flag.set(true);
        let loc = crate::settings::load_settings()
            .map(|s| crate::settings::AppSettings::normalize_locale_code(&s.ui_locale))
            .unwrap_or_else(|_| "zh-CN".into());
        flag.set(false);
        loc
    })
}

/// 当前界面语言（zh-CN / en / ja）。
pub fn ui_locale() -> String {
    current_ui_locale()
}

/// 指定语言取文案：已翻译 → 中文 → key 本身。
pub fn t_in(locale: &str, key: &str) -> String {
    let loc = crate::settings::AppSettings::normalize_locale_code(locale);
    if loc != "zh-CN" {
        if let Some(catalog) = crate::i18n_translate::messages(&loc) {
            if let Some(s) = lookup(&catalog, key) {
                return s;
            }
        }
    }
    if let Some(s) = lookup(zh_catalog(), key) {
        return s;
    }
    key.to_string()
}

/// 按当前设置 `ui_locale` 取文案。
pub fn t(key: &str) -> String {
    t_in(&current_ui_locale(), key)
}

/// `{name}` 占位替换。
pub fn t_fmt_in(locale: &str, key: &str, args: &[(&str, &str)]) -> String {
    let mut s = t_in(locale, key);
    for (name, value) in args {
        s = s.replace(&format!("{{{name}}}"), value);
    }
    s
}

/// 按当前界面语言取文案并替换占位符。
pub fn t_fmt(key: &str, args: &[(&str, &str)]) -> String {
    t_fmt_in(&current_ui_locale(), key, args)
}
