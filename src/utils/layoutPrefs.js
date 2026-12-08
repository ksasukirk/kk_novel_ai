/**
 * 布局偏好（侧栏 / 写作页目录 / 情节卡片栏 / AI 面板）localStorage
 * 代码路径: kk_novel_ai/src/utils/layoutPrefs.js
 */
import { t } from "../i18n/index.js";

export const SIDEBAR_MODE_KEY = "kk_sidebar_mode";
export const UI_MODE_KEY = "kk_ui_mode";
export const PLAN_TAB_KEY = "kk_plan_tab";
export const LORE_TAB_KEY = "kk_lore_tab";
export const EDITOR_TOC_VISIBLE_KEY = "kk_editor_toc_visible";
export const EDITOR_TROPE_PICKER_KEY = "kk_editor_trope_picker";
export const AI_PANEL_LAYOUT_KEY = "kk_ai_panel_layout";

/** @typedef {'longform' | 'full'} UiMode */

/** @returns {UiMode} */
export function readUiMode() {
  try {
    if (localStorage.getItem(UI_MODE_KEY) === "full") return "full";
  } catch {
    /* ignore */
  }
  return "longform";
}

/** @param {UiMode} mode */
export function saveUiMode(mode) {
  try {
    localStorage.setItem(UI_MODE_KEY, mode === "full" ? "full" : "longform");
  } catch {
    /* ignore */
  }
}

/** @typedef {'outline' | 'engine'} PlanTab */
/** @typedef {'characters' | 'lore' | 'story' | 'tropes'} LoreTab */

/** @returns {PlanTab} */
export function readPlanTab() {
  try {
    if (localStorage.getItem(PLAN_TAB_KEY) === "engine") return "engine";
  } catch {
    /* ignore */
  }
  return "outline";
}

/** @param {PlanTab} tab */
export function savePlanTab(tab) {
  try {
    localStorage.setItem(PLAN_TAB_KEY, tab === "engine" ? "engine" : "outline");
  } catch {
    /* ignore */
  }
}

/** @returns {LoreTab} */
export function readLoreTab() {
  try {
    const v = localStorage.getItem(LORE_TAB_KEY);
    if (v === "lore" || v === "story" || v === "tropes") return v;
  } catch {
    /* ignore */
  }
  return "characters";
}

/** @param {LoreTab} tab */
export function saveLoreTab(tab) {
  const value = ["lore", "story", "tropes"].includes(tab) ? tab : "characters";
  try {
    localStorage.setItem(LORE_TAB_KEY, value);
  } catch {
    /* ignore */
  }
}

/** @typedef {'expanded' | 'compact' | 'closed'} SidebarMode */
/** @typedef {'dock' | 'float' | 'hidden'} AiPanelLayout */

/** @returns {SidebarMode} */
export function readSidebarMode() {
  try {
    const v = localStorage.getItem(SIDEBAR_MODE_KEY);
    if (v === "compact" || v === "closed") return v;
  } catch {
    /* ignore */
  }
  return "expanded";
}

/** @param {SidebarMode} mode */
export function saveSidebarMode(mode) {
  try {
    localStorage.setItem(SIDEBAR_MODE_KEY, mode);
  } catch {
    /* ignore */
  }
}

/** @param {SidebarMode} mode @returns {SidebarMode} */
export function cycleSidebarMode(mode) {
  /** @type {Record<SidebarMode, SidebarMode>} */
  const next = { expanded: "compact", compact: "closed", closed: "expanded" };
  return next[mode] || "expanded";
}

/** @param {SidebarMode} mode */
export function sidebarToggleTitle(mode) {
  if (mode === "expanded") return t("header.collapseIcons");
  if (mode === "compact") return t("header.hideNav");
  return t("header.expandNav");
}

export function readEditorTocVisible() {
  try {
    const v = localStorage.getItem(EDITOR_TOC_VISIBLE_KEY);
    if (v === "0" || v === "false") return false;
  } catch {
    /* ignore */
  }
  return true;
}

/** @param {boolean} visible */
export function saveEditorTocVisible(visible) {
  try {
    localStorage.setItem(EDITOR_TOC_VISIBLE_KEY, visible ? "1" : "0");
  } catch {
    /* ignore */
  }
}

export function readEditorTropePickerVisible() {
  try {
    const v = localStorage.getItem(EDITOR_TROPE_PICKER_KEY);
    if (v === "0" || v === "false") return false;
  } catch {
    /* ignore */
  }
  return true;
}

/** @param {boolean} visible */
export function saveEditorTropePickerVisible(visible) {
  try {
    localStorage.setItem(EDITOR_TROPE_PICKER_KEY, visible ? "1" : "0");
  } catch {
    /* ignore */
  }
}

/** @returns {AiPanelLayout} */
export function readAiPanelLayout() {
  try {
    const v = localStorage.getItem(AI_PANEL_LAYOUT_KEY);
    if (v === "dock" || v === "float" || v === "hidden") return v;
  } catch {
    /* ignore */
  }
  return "float";
}

/** @param {AiPanelLayout} layout */
export function saveAiPanelLayout(layout) {
  try {
    localStorage.setItem(AI_PANEL_LAYOUT_KEY, layout);
  } catch {
    /* ignore */
  }
}

/** @param {AiPanelLayout} layout @returns {AiPanelLayout} */
export function cycleAiPanelLayout(layout) {
  /** @type {Record<AiPanelLayout, AiPanelLayout>} */
  const next = { dock: "float", float: "hidden", hidden: "dock" };
  return next[layout] || "float";
}

/** @param {AiPanelLayout} layout */
export function aiPanelLayoutButtonLabel(layout) {
  if (layout === "dock") return t("header.aiDock");
  if (layout === "float") return t("header.aiHide");
  return t("header.aiShow");
}

export const TROPE_CARD_FIELDS_KEY = "kk_trope_card_fields";
export const TROPE_CARD_DENSITY_KEY = "kk_trope_card_density";

/** @typedef {'keywords' | 'snippet' | 'tags' | 'styles' | 'intensity' | 'doDont' | 'evidence'} TropeCardField */
/** @typedef {'compact' | 'standard'} TropeCardDensity */

export const TROPE_CARD_FIELD_IDS = [
  "keywords",
  "snippet",
  "tags",
  "styles",
  "intensity",
  "doDont",
  "evidence",
];

export const DEFAULT_TROPE_CARD_FIELDS = {
  keywords: true,
  snippet: true,
  tags: true,
  styles: true,
  intensity: true,
  doDont: false,
  evidence: false,
};

/** @returns {Record<TropeCardField, boolean>} */
export function readTropeCardFields() {
  const out = { ...DEFAULT_TROPE_CARD_FIELDS };
  try {
    const raw = localStorage.getItem(TROPE_CARD_FIELDS_KEY);
    if (!raw) return out;
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") return out;
    for (const id of TROPE_CARD_FIELD_IDS) {
      if (typeof parsed[id] === "boolean") out[id] = parsed[id];
    }
  } catch {
    /* ignore */
  }
  return out;
}

/** @param {Record<string, boolean>} fields */
export function saveTropeCardFields(fields) {
  const next = { ...DEFAULT_TROPE_CARD_FIELDS, ...(fields || {}) };
  try {
    localStorage.setItem(TROPE_CARD_FIELDS_KEY, JSON.stringify(next));
  } catch {
    /* ignore */
  }
}

/** @returns {TropeCardDensity} */
export function readTropeCardDensity() {
  try {
    const v = localStorage.getItem(TROPE_CARD_DENSITY_KEY);
    if (v === "compact") return v;
  } catch {
    /* ignore */
  }
  return "standard";
}

/** @param {TropeCardDensity} density */
export function saveTropeCardDensity(density) {
  try {
    localStorage.setItem(TROPE_CARD_DENSITY_KEY, density === "compact" ? "compact" : "standard");
  } catch {
    /* ignore */
  }
}

/** 写作页阅读语种 / 对照（按工程 root 分存） */
export const EDITOR_READING_PREFS_KEY = "kk_editor_reading_prefs";

/**
 * @typedef {{ readingLocale: string, bilingualView: boolean }} EditorReadingPrefs
 */

/**
 * @param {string} [root]
 * @returns {EditorReadingPrefs}
 */
export function readEditorReadingPrefs(root = "") {
  const fallback = { readingLocale: "", bilingualView: false };
  try {
    const raw = localStorage.getItem(EDITOR_READING_PREFS_KEY);
    if (!raw) return fallback;
    const all = JSON.parse(raw);
    if (!all || typeof all !== "object") return fallback;
    const key = String(root || "").trim() || "_default";
    const p = all[key];
    if (!p || typeof p !== "object") return fallback;
    return {
      readingLocale: typeof p.readingLocale === "string" ? p.readingLocale : "",
      bilingualView: !!p.bilingualView,
    };
  } catch {
    return fallback;
  }
}

/**
 * @param {string} root
 * @param {Partial<EditorReadingPrefs>} prefs
 */
export function saveEditorReadingPrefs(root, prefs) {
  try {
    const key = String(root || "").trim() || "_default";
    let all = {};
    try {
      const raw = localStorage.getItem(EDITOR_READING_PREFS_KEY);
      if (raw) {
        const parsed = JSON.parse(raw);
        if (parsed && typeof parsed === "object") all = parsed;
      }
    } catch {
      all = {};
    }
    const prev = all[key] && typeof all[key] === "object" ? all[key] : {};
    all[key] = {
      readingLocale:
        prefs.readingLocale != null
          ? String(prefs.readingLocale)
          : typeof prev.readingLocale === "string"
            ? prev.readingLocale
            : "",
      bilingualView:
        prefs.bilingualView != null
          ? !!prefs.bilingualView
          : !!prev.bilingualView,
    };
    localStorage.setItem(EDITOR_READING_PREFS_KEY, JSON.stringify(all));
  } catch {
    /* ignore */
  }
}
