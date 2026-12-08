<!--
  写作编辑器 + Ctrl+K 行内幽灵文本（分块 UI）
  代码路径: kk_novel_ai/src/views/EditorView.vue
-->
<script setup>
import { computed, nextTick, onActivated, onMounted, onUnmounted, reactive, ref, watch } from "vue";
import { appState } from "../stores/appState.js";
import * as project from "../services/projectClient.js";
import { runWriting, cancelGeneration, saveSettings } from "../services/llmClient.js";
import { pushAiUndo, undoLastAi } from "../services/aiUndo.js";
import { refreshCharacterNameIndex } from "../services/characterIndex.js";
import { refreshTropeIndex } from "../services/tropeIndex.js";
import AiPanel from "../components/AiPanel.vue";
import CapsuleSwitch from "../components/CapsuleSwitch.vue";
import ChapterBlockEditor from "../components/ChapterBlockEditor.vue";
import ContinuousChapterRead from "../components/ContinuousChapterRead.vue";
import EditorDraftPreview from "../components/EditorDraftPreview.vue";
import { isTrailingEditorDraft, noteEditorUserScroll, noteEditorScrollIntent, rejectDraft, deleteGenBlock, withBranchContext, trailingDraftJobs, anchoredJobsFor, translateOpenChapter } from "../services/draftAccept.js";
import { visibleGenJobs } from "../stores/genJobs.js";
import { appConfirmDelete } from "../services/confirmDialog.js";
import {
  blocksFromContent,
  contentFromBlocks,
  genBlocksToc,
  isIllustrationBlock,
} from "../utils/genBlock.js";
import {
  activatePathToNode,
  activePathBlocks,
  branchTocTree,
  migrateBlocksToBranchDoc,
} from "../utils/branchModel.js";
import { applyBranchDoc, syncBranchDocFromEditor } from "../services/projectClient.js";
import { switchBlockVariant } from "../services/draftAccept.js";
import BranchTreePanel from "../components/BranchTreePanel.vue";
import {
  EDITOR_FONT_PRESETS,
  EDITOR_FONT_SIZES,
  DEFAULT_EDITOR_FONT_SIZE,
  presetIdFromSettings,
  applyEditorTypography,
} from "../utils/editorTypography.js";
import {
  activePathKey,
  applyScrollerProgress,
  getChapterProgress,
  saveChapterProgress,
} from "../services/editorReadingProgress.js";
import { isMobileUx, watchMobileViewport } from "../utils/platform.js";
import { t, tLocale, UI_LOCALES, normalizeLocale } from "../i18n/index.js";
import TropePickPanel from "../components/TropePickPanel.vue";
import ChapterHistoryDialog from "../components/ChapterHistoryDialog.vue";
import ChapterSearchDialog from "../components/ChapterSearchDialog.vue";
import {
  aiPanelLayoutButtonLabel,
  cycleAiPanelLayout,
  EDITOR_TROPE_PICKER_KEY,
  readAiPanelLayout,
  readEditorReadingPrefs,
  readEditorTocVisible,
  readEditorTropePickerVisible,
  saveAiPanelLayout,
  saveEditorReadingPrefs,
  saveEditorTocVisible,
  saveEditorTropePickerVisible,
} from "../utils/layoutPrefs.js";
import {
  chapterQueueStatus,
  chapterQueueStatusClass,
  isChapterBodyEmpty,
} from "../utils/chapterStatus.js";
import {
  runContinueOutline,
  runFullOutlinePipeline,
  runSingleChapterOutline,
} from "../services/bookOutlineQueue.js";
import { outlineQueueState } from "../services/outlineQueue.js";
import { invoke } from "../services/tauri.js";
import { appConfirm } from "../services/confirmDialog.js";
import { updateChapterMeta } from "../services/projectClient.js";
import { runChapterAiSummary, isChapterSummaryBusy } from "../services/chapterSummary.js";
import { tropesScanConfirmText } from "../utils/usageEstimate.js";
import { aiPanelForm } from "../stores/aiPanelState.js";
import { useToastError } from "../services/toast.js";

function writingT(key, values) {
  return tLocale(appState.settings?.writing_locale || "zh-CN", key, values);
}

const mobileUx = ref(isMobileUx());
const tocDrawerOpen = ref(false);
const chapterTranslateLocale = ref(
  normalizeLocale(appState.settings && appState.settings.ui_locale)
);
const translatingChapter = ref(false);
const summarizingChapter = ref(false);
const initialReadingPrefs = readEditorReadingPrefs(appState.projectRoot || "");
const readingLocale = ref(initialReadingPrefs.readingLocale || "");
const bilingualView = ref(!!initialReadingPrefs.bilingualView);

function persistReadingPrefs() {
  saveEditorReadingPrefs(appState.projectRoot || "", {
    readingLocale: readingLocale.value || "",
    bilingualView: !!bilingualView.value,
  });
}

watch(
  () => appState.projectRoot,
  (root) => {
    const p = readEditorReadingPrefs(root || "");
    readingLocale.value = p.readingLocale || "";
    bilingualView.value = !!p.bilingualView;
  }
);
watch(readingLocale, persistReadingPrefs);
watch(bilingualView, persistReadingPrefs);
const tocVisible = ref(readEditorTocVisible());
const tropesDrawerOpen = ref(false);
const chapterHistoryOpen = ref(false);
const chapterSearchOpen = ref(false);

async function onSearchSelect(chapterId) {
  chapterSearchOpen.value = false;
  if (!chapterId) return;
  try {
    await project.loadChapter(chapterId);
  } catch {
    /* 跳转失败保留当前页 */
  }
}

async function onHistoryRestored() {
  chapterHistoryOpen.value = false;
  try {
    await project.loadChapter(appState.chapterId);
  } catch {
    /* 恢复失败时由弹窗自己提示 */
  }
}
/** 默认收起情节卡栏，把宽度让给正文；用户手动切换后会记住 */
const tropesVisible = ref(
  (() => {
    try {
      if (localStorage.getItem(EDITOR_TROPE_PICKER_KEY) != null) {
        return readEditorTropePickerVisible();
      }
    } catch {
      /* ignore */
    }
    return false;
  })()
);
const aiPanelLayout = ref(readAiPanelLayout());

const isAiHidden = computed(() => aiPanelLayout.value === "hidden");
const isAiFloat = computed(
  () => !isAiHidden.value && (mobileUx.value || aiPanelLayout.value === "float")
);
const aiLayoutButtonLabel = computed(() => aiPanelLayoutButtonLabel(aiPanelLayout.value));

function toggleTocVisible() {
  if (mobileUx.value) {
    tocDrawerOpen.value = !tocDrawerOpen.value;
    if (tocDrawerOpen.value) tropesDrawerOpen.value = false;
    return;
  }
  tocVisible.value = !tocVisible.value;
  saveEditorTocVisible(tocVisible.value);
}

function toggleTropesVisible() {
  if (mobileUx.value) {
    tropesDrawerOpen.value = !tropesDrawerOpen.value;
    if (tropesDrawerOpen.value) tocDrawerOpen.value = false;
    return;
  }
  tropesVisible.value = !tropesVisible.value;
  saveEditorTropePickerVisible(tropesVisible.value);
}

function setAiPanelLayout(layout) {
  aiPanelLayout.value = layout;
  saveAiPanelLayout(layout);
}

/** 工具栏：侧栏 → 浮条 → 隐藏 → 侧栏 */
function toggleAiPanelLayout() {
  if (mobileUx.value) {
    setAiPanelLayout("float");
    return;
  }
  setAiPanelLayout(cycleAiPanelLayout(aiPanelLayout.value));
}

/** AI 面板内：侧栏 ↔ 浮条（不进入 hidden） */
function onAiPanelToggleLayout() {
  if (mobileUx.value) {
    setAiPanelLayout("float");
    return;
  }
  if (isAiHidden.value || aiPanelLayout.value === "float") {
    setAiPanelLayout("dock");
  } else {
    setAiPanelLayout("float");
  }
}

const newTitle = ref("");
const error = useToastError();
const blockEditor = ref(null);

/** v-for 内挂载编辑器：避免 ref 变成数组 */
function setBlockEditorRef(el) {
  blockEditor.value = el || null;
}
const showInline = ref(false);
const inlinePrompt = ref("");
const caret = ref({ index: 0, start: 0, end: 0 });
const ghostText = ref("");
const ghostActive = ref(false);
const ghostBlockIndex = ref(0);
const ghostOffset = ref(0);
const inlineBusy = ref(false);
const fontPresets = EDITOR_FONT_PRESETS;
const fontSizes = EDITOR_FONT_SIZES;
const showBranchGraph = ref(true);

/** chapterId -> 是否展开 */
const expanded = reactive({});
/** chapterId -> toc items (flat or branch) */
const tocByChapter = reactive({});
/** chapterId -> branch toc (仅当前章详细) */
const branchTocByChapter = reactive({});
const tocLoading = reactive({});
/** chapterId -> 正文是否为空（待写判定） */
const bodyEmptyByChapter = reactive({});
const editingSummaryId = ref("");
const editingSummaryDraft = ref("");
const tocQueueBusy = ref(false);
const activeBlockKey = ref("");
/** 滚动阅读焦点章（可与正在编辑章不同） */
const tocFocusChapterId = ref(appState.chapterId || "");
/** chapterId -> 邻章只读块缓存（连续阅读） */
const chapterBodyCache = reactive({});
/** 程序滚动 TOC / 冻结写回时跳过 spy，避免抢激活 */
let suppressTocSpyUntil = 0;
let tocSpyRaf = 0;
/** 阅读进度防抖写入 */
let progressSaveTimer = 0;
/** 避免同一次切章重复恢复 */
let restoringProgress = false;
/** 邻章正文预载去重 */
let preloadBodiesToken = 0;
/** 写作页补水：避免切作品时旧 load 覆盖新书 */
let hydrateEditorToken = 0;
/** 连续阅读可见窗口半径（当前章 ±N） */
function perfMark(label, ms) {
  try {
    window.__kkPerf = window.__kkPerf || [];
    window.__kkPerf.push({ label, ms: Math.round(ms) });
    if (window.__kkPerf.length > 80) window.__kkPerf.shift();
  } catch {
    /* ignore */
  }
}

const EDITOR_WINDOW_RADIUS = 2;
const PRELOAD_CONCURRENCY = 4;
/** 可见窗口下标（含端） */
const windowLo = ref(0);
const windowHi = ref(0);
/** 切作品 / 清缓存后需强制补水 */
let editorHydrateDirty = true;
let lastHydratedRoot = "";
let lastHydratedChapterKey = "";

function clearEditorCaches() {
  preloadBodiesToken += 1;
  hydrateEditorToken += 1;
  editorHydrateDirty = true;
  lastHydratedRoot = "";
  lastHydratedChapterKey = "";
  windowLo.value = 0;
  windowHi.value = 0;
  for (const bag of [
    chapterBodyCache,
    tocByChapter,
    branchTocByChapter,
    bodyEmptyByChapter,
    expanded,
    tocLoading,
  ]) {
    for (const k of Object.keys(bag)) delete bag[k];
  }
  activeBlockKey.value = "";
}

function chapterIndexOf(id) {
  if (!id) return -1;
  return chapters.value.findIndex((c) => c && c.id === id);
}

function resetWindowAround(chapterId) {
  const list = chapters.value;
  if (!list.length) {
    windowLo.value = 0;
    windowHi.value = 0;
    return;
  }
  let idx = chapterIndexOf(chapterId);
  if (idx < 0) idx = 0;
  windowLo.value = Math.max(0, idx - EDITOR_WINDOW_RADIUS);
  windowHi.value = Math.min(list.length - 1, idx + EDITOR_WINDOW_RADIUS);
}

function ensureChapterInWindow(chapterId) {
  const idx = chapterIndexOf(chapterId);
  if (idx < 0) return;
  if (idx < windowLo.value || idx > windowHi.value) {
    resetWindowAround(chapterId);
  }
}

/**
 * 向上扩窗时补偿 scrollTop，避免正文跳动
 * @param {"up"|"down"} direction
 */
async function expandWindowToward(direction) {
  const list = chapters.value;
  if (!list.length) return false;
  if (direction === "up" && windowLo.value > 0) {
    const scroller = getEditorScroller();
    const anchorId = list[windowLo.value] && list[windowLo.value].id;
    const beforeTop =
      (anchorId && findChapterSection(scroller, anchorId)?.offsetTop) || 0;
    const scrollBefore = (scroller && scroller.scrollTop) || 0;
    windowLo.value = Math.max(0, windowLo.value - EDITOR_WINDOW_RADIUS);
    await nextTick();
    const afterTop =
      (anchorId && findChapterSection(scroller, anchorId)?.offsetTop) || 0;
    if (scroller) scroller.scrollTop = scrollBefore + (afterTop - beforeTop);
    return true;
  }
  if (direction === "down" && windowHi.value < list.length - 1) {
    windowHi.value = Math.min(list.length - 1, windowHi.value + EDITOR_WINDOW_RADIUS);
    return true;
  }
  return false;
}

async function mapPool(items, limit, fn) {
  if (!items.length) return [];
  const ret = new Array(items.length);
  let cursor = 0;
  async function worker() {
    while (cursor < items.length) {
      const i = cursor++;
      ret[i] = await fn(items[i], i);
    }
  }
  const n = Math.min(Math.max(1, limit), items.length);
  await Promise.all(Array.from({ length: n }, () => worker()));
  return ret;
}

function needsEditorHydrate() {
  if (editorHydrateDirty) return true;
  if (!appState.projectRoot || !appState.chapterId) return false;
  if (appState.projectRoot !== lastHydratedRoot) return true;
  const key = chapters.value.map((c) => c.id).join("|");
  if (key !== lastHydratedChapterKey) return true;
  if (!appState.chapterBranchDoc) return true;
  if (!(appState.chapterId in chapterBodyCache) && !appState.chapterBlocks?.length) {
    return true;
  }
  return false;
}

async function hydrateEditor() {
  if (appState.activeNav !== "editor") return;
  if (!appState.projectRoot || !appState.chapterId) {
    syncCurrentToc();
    return;
  }
  const h0 = performance.now();
  const token = ++hydrateEditorToken;
  const root = appState.projectRoot;
  const chapterId = appState.chapterId;
  ensureChapterInWindow(chapterId);
  resetWindowAround(chapterId);
  const needLoad =
    !appState.chapterBranchDoc ||
    !(Array.isArray(appState.chapterBlocks) && appState.chapterBlocks.length);
  if (needLoad) {
    try {
      await project.loadChapter(chapterId);
      perfMark("hydrate.loadChapter", performance.now() - h0);
    } catch (e) {
      if (token !== hydrateEditorToken) return;
      error.value = String(e.message || e);
      return;
    }
  }
  if (
    token !== hydrateEditorToken ||
    appState.projectRoot !== root ||
    appState.chapterId !== chapterId
  ) {
    return;
  }
  ensureBlocks();
  perfMark("hydrate.ensureBlocks", performance.now() - h0);
  cacheCurrentChapterBody();
  syncCurrentToc();
  void preloadChapterBodies();
  void refreshWindowTocs();
  lastHydratedRoot = root;
  lastHydratedChapterKey = chapters.value.map((c) => c.id).join("|");
  editorHydrateDirty = false;
  perfMark("hydrate.total", performance.now() - h0);
}

function cacheCurrentChapterBody() {
  const id = appState.chapterId;
  if (!id) return;
  // 切作品后块尚未读回时不要把空数组当成「本章就是空的」
  if (
    !appState.chapterBranchDoc &&
    (!Array.isArray(appState.chapterBlocks) || !appState.chapterBlocks.length)
  ) {
    return;
  }
  chapterBodyCache[id] = snapshotBlocks(appState.chapterBlocks);
}

/**
 * 预载可见窗口内邻章正文（优先 batch IPC）
 */
async function preloadChapterBodies() {
  if (!appState.projectRoot) return;
  const token = ++preloadBodiesToken;
  const list = visibleChapters.value;
  const missing = [];
  for (const ch of list) {
    if (!ch?.id) continue;
    if (ch.id === appState.chapterId) {
      if (appState.chapterBranchDoc) {
        chapterBodyCache[ch.id] = snapshotBlocks(appState.chapterBlocks);
      }
      continue;
    }
    if (!chapterBodyCache[ch.id]) missing.push(ch);
  }
  if (!missing.length) return;
  try {
    const rows = await project.peekChaptersBatch(missing.map((c) => c.id));
    if (token !== preloadBodiesToken) return;
    const byId = new Map(rows.map((r) => [r.id, r]));
    for (const ch of missing) {
      const peek = byId.get(ch.id);
      if (!peek || peek.error) {
        chapterBodyCache[ch.id] = [];
        continue;
      }
      chapterBodyCache[ch.id] = snapshotBlocks(peek.blocks || []);
      if (bodyEmptyByChapter[ch.id] === undefined) {
        bodyEmptyByChapter[ch.id] =
          peek.body_empty != null
            ? !!peek.body_empty
            : isChapterBodyEmpty(peek.content || "", ch.title || "");
      }
      if (peek.doc && !tocByChapter[ch.id]) {
        branchTocByChapter[ch.id] = branchTocTree(peek.doc);
        tocByChapter[ch.id] = genBlocksToc(peek.blocks || []);
      }
    }
  } catch {
    // batch 失败则逐章回退
    await mapPool(missing, PRELOAD_CONCURRENCY, async (ch) => {
      if (token !== preloadBodiesToken) return;
      try {
        const peek = await project.peekChapterRead(ch.id);
        if (token !== preloadBodiesToken) return;
        chapterBodyCache[ch.id] = snapshotBlocks(peek.blocks || []);
        if (bodyEmptyByChapter[ch.id] === undefined) {
          bodyEmptyByChapter[ch.id] = isChapterBodyEmpty(
            peek.content || "",
            ch.title || ""
          );
        }
      } catch {
        if (token !== preloadBodiesToken) return;
        chapterBodyCache[ch.id] = [];
      }
    });
  }
}

function escapeAttrSelector(value) {
  const s = String(value || "");
  if (typeof CSS !== "undefined" && typeof CSS.escape === "function") {
    return CSS.escape(s);
  }
  return s.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
}

/**
 * @param {Element | null | undefined} scroller
 * @param {string} chapterId
 * @returns {HTMLElement | null}
 */
function findChapterSection(scroller, chapterId) {
  if (!scroller || !chapterId) return null;
  return scroller.querySelector(
    `.continuous-chapter[data-chapter-id="${escapeAttrSelector(chapterId)}"]`
  );
}

/**
 * 相对章顶的阅读进度（连续叠章后绝对 scrollTop 会串章）
 * @param {Element | null | undefined} scroller
 * @param {string} chapterId
 * @param {string} [blockKey]
 */
function captureRelativeChapterProgress(scroller, chapterId, blockKey = "") {
  const sec = findChapterSection(scroller, chapterId);
  const base = sec && typeof sec.offsetTop === "number" ? sec.offsetTop : 0;
  return {
    scrollTop: Math.max(0, (scroller && scroller.scrollTop) || 0) - base,
    blockKey: String(blockKey || ""),
  };
}

/**
 * @param {Element | null | undefined} scroller
 * @param {string} chapterId
 * @param {number} scrollTop
 */
function applyRelativeChapterProgress(scroller, chapterId, scrollTop) {
  const sec = findChapterSection(scroller, chapterId);
  const base = sec && typeof sec.offsetTop === "number" ? sec.offsetTop : 0;
  applyScrollerProgress(scroller, base + Math.max(0, Number(scrollTop) || 0));
}

function snapshotBlocks(blocks) {
  if (!Array.isArray(blocks)) return [];
  return blocks.map((b) => (b && typeof b === "object" ? { ...b } : b));
}

function scrollChapterSectionToTop(chapterId) {
  const scroller = getEditorScroller();
  const sec = findChapterSection(scroller, chapterId);
  if (!scroller || !sec) return;
  scroller.scrollTop = sec.offsetTop;
}

const fontFamily = computed({
  get() {
    return presetIdFromSettings(appState.settings || {});
  },
  set(v) {
    void patchTypography({ editor_font_family: v });
  },
});

const fontSize = computed({
  get() {
    const n = Number(appState.settings && appState.settings.editor_font_size);
    return Number.isFinite(n) && n >= 10 ? n : DEFAULT_EDITOR_FONT_SIZE;
  },
  set(v) {
    void patchTypography({ editor_font_size: Number(v) || DEFAULT_EDITOR_FONT_SIZE });
  },
});

async function patchTypography(partial) {
  error.value = "";
  try {
    const base = { ...(appState.settings || {}) };
    const next = { ...base, ...partial };
    await saveSettings(next);
    applyEditorTypography(next);
  } catch (e) {
    error.value = String(e.message || e);
  }
}

const chapters = computed(() => (appState.project && appState.project.chapters) || []);
const visibleChapters = computed(() => {
  const list = chapters.value;
  if (!list.length) return [];
  const lo = Math.max(0, Math.min(windowLo.value, list.length - 1));
  const hi = Math.max(lo, Math.min(windowHi.value, list.length - 1));
  return list.slice(lo, hi + 1);
});
const wordCount = computed(() => (appState.chapterContent || "").replace(/\s/g, "").length);
const showEditorDraft = computed(() => trailingDraftJobs().length > 0 || isTrailingEditorDraft());
const trailingJobs = computed(() => trailingDraftJobs());
/** Esc 取消：任一路编辑区草稿 */
const anyEditorDraft = computed(
  () =>
    visibleGenJobs.value.length > 0 ||
    isTrailingEditorDraft() ||
    !!(appState.draftAnchorBlockKey && appState.draftPlacement === "editor")
);

function ensureBlocks() {
  const raw = appState.chapterContent || "";
  if (/<!--\s*kk-gen\b/i.test(raw)) {
    const migrated = blocksFromContent(raw);
    applyBranchDoc(migrateBlocksToBranchDoc(migrated));
    appState.dirty = true;
    return;
  }
  if (!appState.chapterBranchDoc) {
    if (Array.isArray(appState.chapterBlocks) && appState.chapterBlocks.length) {
      applyBranchDoc(migrateBlocksToBranchDoc(appState.chapterBlocks));
    }
    return;
  }
  if (!Array.isArray(appState.chapterBlocks) || !appState.chapterBlocks.length) {
    applyBranchDoc(appState.chapterBranchDoc);
  }
}

function onCaret(info) {
  caret.value = info;
  const list = appState.chapterBlocks || [];
  const b = list[info?.index];
  if (b && b.type === "gen" && b.key) {
    setActiveBlockKey(b.key, { scrollToc: true });
  }
}

function getEditorScroller() {
  return document.querySelector(".editor-scroll");
}

/** 保存当前焦点章（及激活分支路径）阅读进度 */
function saveReadingProgress(chapterId = tocFocusChapterId.value || appState.chapterId) {
  if (!chapterId || !appState.projectRoot) return;
  if (appState.editorScrollFreezeTop != null) return;
  if (restoringProgress) return;
  const scroller = getEditorScroller();
  if (!scroller) return;
  saveChapterProgress(
    appState.projectRoot,
    chapterId,
    captureRelativeChapterProgress(scroller, chapterId, activeBlockKey.value || ""),
    chapterId === appState.chapterId ? activePathKey(appState.chapterBranchDoc) : ""
  );
}

function scheduleSaveReadingProgress() {
  if (Date.now() < suppressTocSpyUntil) return;
  if (appState.editorScrollFreezeTop != null) return;
  if (restoringProgress) return;
  if (!appState.chapterId || !appState.projectRoot) return;
  if (progressSaveTimer) clearTimeout(progressSaveTimer);
  progressSaveTimer = window.setTimeout(() => {
    progressSaveTimer = 0;
    saveReadingProgress();
  }, 180);
}

/**
 * 恢复某章阅读进度：优先精确 scrollTop，块 key 仍在则同步目录高亮
 * @param {string} chapterId
 * @param {{ pathKey?: string }} [opts]
 */
async function restoreReadingProgress(chapterId, opts = {}) {
  if (!chapterId || !appState.projectRoot) return;
  const pathKey =
    opts.pathKey != null ? opts.pathKey : activePathKey(appState.chapterBranchDoc);
  const prog = getChapterProgress(appState.projectRoot, chapterId, pathKey);
  if (!prog) {
    tocFocusChapterId.value = chapterId;
    scrollChapterSectionToTop(chapterId);
    return;
  }

  restoringProgress = true;
  suppressTocSpyUntil = Date.now() + 560;
  tocFocusChapterId.value = chapterId;
  try {
    await nextTick();
    await nextTick();
    const scroller = getEditorScroller();
    const blocks =
      chapterId === appState.chapterId
        ? appState.chapterBlocks || []
        : chapterBodyCache[chapterId] || [];
    const key = prog.blockKey;
    const hasKey = !!(key && blocks.some((b) => b && b.key === key));
    if (hasKey) {
      setActiveBlockKey(key, { scrollToc: true, chapterId });
    }

    const apply = () => {
      if (hasKey && scroller) {
        const el = scroller.querySelector(
          `.continuous-chapter[data-chapter-id="${escapeAttrSelector(chapterId)}"] .chapter-block[data-block-key="${escapeAttrSelector(key)}"]`
        );
        if (el) {
          const rootRect = scroller.getBoundingClientRect();
          const r = el.getBoundingClientRect();
          scroller.scrollTop += r.top - rootRect.top - 8;
        } else {
          applyRelativeChapterProgress(scroller, chapterId, prog.scrollTop);
        }
      } else {
        applyRelativeChapterProgress(scroller, chapterId, prog.scrollTop);
      }
      if (hasKey) setActiveBlockKey(key, { scrollToc: true, chapterId });
    };
    apply();
    await nextTick();
    requestAnimationFrame(() => {
      apply();
      window.setTimeout(apply, 40);
    });
  } finally {
    window.setTimeout(() => {
      restoringProgress = false;
    }, 80);
  }
}

/**
 * 根据编辑区滚动位置，激活「阅读线」上对应的章 + 生成块目录项
 */
function syncActiveBlockFromScroll() {
  if (Date.now() < suppressTocSpyUntil) return;
  if (appState.editorScrollFreezeTop != null) return;
  if (restoringProgress) return;
  if (appState.activeNav !== "editor") return;
  const scroller = getEditorScroller();
  if (!scroller) return;
  const sections = scroller.querySelectorAll(".continuous-chapter[data-chapter-id]");
  const rootRect = scroller.getBoundingClientRect();
  // 略低于顶栏/吸顶条，当作当前「正在看」的位置
  const probeY = rootRect.top + Math.min(120, Math.max(48, rootRect.height * 0.18));

  let focusCh = "";
  for (const sec of sections) {
    const id = sec.getAttribute("data-chapter-id") || "";
    if (!id) continue;
    const r = sec.getBoundingClientRect();
    if (r.top <= probeY + 10) focusCh = id;
  }
  if (!focusCh && sections.length) {
    focusCh = sections[0].getAttribute("data-chapter-id") || "";
  }
  if (focusCh && focusCh !== tocFocusChapterId.value) {
    tocFocusChapterId.value = focusCh;
    expanded[focusCh] = true;
    void loadTocForChapter(focusCh);
    nextTick(() => {
      const row = document.querySelector(".toc-chapter-row.active");
      if (row && typeof row.scrollIntoView === "function") {
        row.scrollIntoView({ block: "nearest", inline: "nearest" });
      }
    });
  }

  const scope = focusCh ? findChapterSection(scroller, focusCh) : null;
  const nodes = (scope || scroller).querySelectorAll(".chapter-block.is-gen[data-block-key]");
  if (!nodes.length) {
    if (activeBlockKey.value) activeBlockKey.value = "";
    return;
  }
  let key = "";
  for (const el of nodes) {
    const k = el.getAttribute("data-block-key") || "";
    if (!k) continue;
    const r = el.getBoundingClientRect();
    if (r.top <= probeY + 10) key = k;
  }
  if (!key) {
    key = nodes[0].getAttribute("data-block-key") || "";
  }
  if (key) setActiveBlockKey(key, { scrollToc: true, chapterId: focusCh });
}

function setActiveBlockKey(key, opts = {}) {
  if (!key || key === activeBlockKey.value) return;
  activeBlockKey.value = key;
  const chapterId = opts.chapterId || tocFocusChapterId.value || appState.chapterId;
  if (chapterId) expanded[chapterId] = true;
  if (opts.scrollToc) {
    nextTick(() => {
      const row = document.querySelector(".toc-block-row.active");
      if (row && typeof row.scrollIntoView === "function") {
        row.scrollIntoView({ block: "nearest", inline: "nearest" });
      }
    });
  }
}

function isExpanded(chapterId) {
  if (expanded[chapterId] === undefined) {
    return (
      chapterId === tocFocusChapterId.value || chapterId === appState.chapterId
    );
  }
  return !!expanded[chapterId];
}

function toggleExpand(chapterId, ev) {
  if (ev) {
    ev.preventDefault();
    ev.stopPropagation();
  }
  const next = !isExpanded(chapterId);
  expanded[chapterId] = next;
  if (next) void loadTocForChapter(chapterId);
}

function syncCurrentToc() {
  const t0 = performance.now();
  const id = appState.chapterId;
  if (!id) return;
  if (appState.chapterBranchDoc) {
    branchTocByChapter[id] = branchTocTree(appState.chapterBranchDoc);
    tocByChapter[id] = genBlocksToc(appState.chapterBlocks || []);
  } else {
    tocByChapter[id] = genBlocksToc(appState.chapterBlocks || []);
    branchTocByChapter[id] = [];
  }
  if (expanded[id] === undefined) expanded[id] = true;
  syncCurrentBodyEmpty();
  perfMark("syncCurrentToc", performance.now() - t0);
}

function syncCurrentBodyEmpty() {
  const id = appState.chapterId;
  if (!id) return;
  const ch = chapters.value.find((c) => c.id === id);
  bodyEmptyByChapter[id] = isChapterBodyEmpty(
    appState.chapterContent || "",
    (ch && ch.title) || ""
  );
}

/**
 * @param {object} ch
 */
function tocStatusOf(ch) {
  if (!ch) return "writing";
  const known = Object.prototype.hasOwnProperty.call(bodyEmptyByChapter, ch.id);
  return chapterQueueStatus(ch, {
    bodyEmpty: known ? bodyEmptyByChapter[ch.id] : undefined,
  });
}

function tocStatusLabel(ch) {
  const st = tocStatusOf(ch);
  if (st === "pending") return t("editor.pending");
  if (st === "done") return t("editor.done");
  return t("editor.writing");
}

function tocStatusClass(ch) {
  return chapterQueueStatusClass(tocStatusOf(ch));
}

async function refreshBodyEmpty(chapterId) {
  if (!chapterId || !appState.projectRoot) return;
  if (chapterId === appState.chapterId) {
    syncCurrentBodyEmpty();
    return;
  }
  const ch = chapters.value.find((c) => c.id === chapterId);
  try {
    const r = await invoke("chapter_read", {
      root: appState.projectRoot,
      chapterId,
    });
    bodyEmptyByChapter[chapterId] = isChapterBodyEmpty(
      r.content || "",
      (ch && ch.title) || ""
    );
  } catch {
    /* 保持未知 */
  }
}

function startEditSummary(ch, ev) {
  if (ev) {
    ev.preventDefault();
    ev.stopPropagation();
  }
  if (!ch) return;
  editingSummaryId.value = ch.id;
  editingSummaryDraft.value = String(ch.summary || "");
}

async function saveEditSummary(ch) {
  if (!ch || editingSummaryId.value !== ch.id) return;
  const summary = String(editingSummaryDraft.value || "").trim();
  error.value = "";
  try {
    const patch = { summary };
    if (summary && (!ch.status || ch.status === "draft")) {
      patch.status = "pending";
    }
    await updateChapterMeta(ch.id, patch);
    editingSummaryId.value = "";
    appState.statusMessage = t("editor.outlineSaved");
  } catch (e) {
    error.value = String(e.message || e);
  }
}

function cancelEditSummary() {
  editingSummaryId.value = "";
  editingSummaryDraft.value = "";
}

async function onTocWriteChapter(ch, ev) {
  if (ev) {
    ev.preventDefault();
    ev.stopPropagation();
  }
  if (!ch) return;
  error.value = "";
  tocQueueBusy.value = true;
  try {
    if (ch.id !== appState.chapterId) await selectChapter(ch.id);
    await runSingleChapterOutline(ch.id, {
      instruction: aiPanelForm.instruction,
    });
  } catch (e) {
    error.value = String(e.message || e);
  } finally {
    tocQueueBusy.value = false;
  }
}

async function onTocContinueSplit() {
  error.value = "";
  tocQueueBusy.value = true;
  try {
    const r = await runContinueOutline({
      instruction: aiPanelForm.instruction,
    });
    appState.statusMessage = r.writingCancelled
      ? t("editor.continueSplitCancel", { n: (r.createdIds || []).length })
      : t("editor.continueSplitDone", { n: (r.createdIds || []).length });
    await refreshAllTocs();
  } catch (e) {
    error.value = String(e.message || e);
  } finally {
    tocQueueBusy.value = false;
  }
}

async function onTocWriteAll() {
  error.value = "";
  const ok = await appConfirm(t("editor.writeAllConfirm"), {
    title: t("editor.writeAll"),
    confirmText: t("common.start"),
    cancelText: t("common.cancel"),
  });
  if (!ok) return;
  tocQueueBusy.value = true;
  try {
    await runFullOutlinePipeline({
      instruction: aiPanelForm.instruction,
    });
  } catch (e) {
    error.value = String(e.message || e);
  } finally {
    tocQueueBusy.value = false;
  }
}

function currentBranchToc(chapterId) {
  if (chapterId === appState.chapterId && appState.chapterBranchDoc) {
    return branchTocTree(appState.chapterBranchDoc);
  }
  return branchTocByChapter[chapterId] || [];
}

/** 某生成块是否正被改写 / 锚定生成 */
function isBlockGenerating(blockKey) {
  if (!blockKey) return false;
  if (anchoredJobsFor(blockKey).length) return true;
  return visibleGenJobs.value.some(
    (j) =>
      (j.status === "pending" || j.status === "streaming" || (j.status === "done" && !j.accepted)) &&
      (j.draftRewriteBlockKey === blockKey || j.draftAnchorBlockKey === blockKey)
  );
}

/**
 * 尚未落盘的「正在生成」小节占位（按纲节拍 / 尾部草稿）
 * @param {string} chapterId
 */
function tocGeneratingPhantoms(chapterId) {
  if (!chapterId) return [];
  /** @type {Array<{kind:string,key:string,label:string,generating:boolean,genIndex:number,depth:number,active?:boolean}>} */
  const out = [];
  const oq = outlineQueueState;
  if (
    oq.running &&
    oq.chapterId === chapterId &&
    (oq.phase === "writing" || oq.phase === "splitting")
  ) {
    const label =
      oq.phase === "splitting"
        ? t("editor.splittingBeats")
        : oq.beatTitle
          ? oq.beatTitle
          : oq.beatIndex
            ? t("editor.beatProgress", { index: oq.beatIndex, total: oq.beatTotal || "?" })
            : t("status.generating");
    out.push({
      kind: "generating",
      key: `__generating_outline_${oq.phase}_${oq.beatIndex || 0}`,
      label,
      generating: true,
      genIndex: -1,
      depth: 0,
      active: true,
    });
    return out;
  }

  if (chapterId !== appState.chapterId) return out;
  for (const job of visibleGenJobs.value) {
    if (job.draftAnchorBlockKey || job.draftRewriteBlockKey) continue;
    if (!(job.status === "pending" || job.status === "streaming" || (job.status === "done" && !job.accepted))) {
      continue;
    }
    out.push({
      kind: "generating",
      key: `__generating_job_${job.id}`,
      label: String(job.label || t("common.generating")).trim() || t("common.generating"),
      generating: true,
      genIndex: -1,
      depth: 0,
      active: true,
    });
  }
  return out;
}

/**
 * 目录小节行：已有块 + 生成中占位，并给正在改写的块打标
 * @param {{ id: string }} ch
 */
function tocRowsForChapter(ch) {
  if (!ch?.id) return [];
  const chapterId = ch.id;
  let rows = [];
  const branchRows = currentBranchToc(chapterId);
  if (branchRows.length) {
    rows = branchRows.map((item) => ({
      ...item,
      generating: !!(item.key && isBlockGenerating(item.key)),
    }));
  } else {
    rows = tocItems(chapterId).map((item) => ({
      kind: "section",
      key: item.key,
      label: item.label,
      genIndex: item.genIndex,
      depth: 0,
      active: true,
      generating: !!(item.key && isBlockGenerating(item.key)),
    }));
  }
  const phantoms = tocGeneratingPhantoms(chapterId);
  return [...rows, ...phantoms];
}

function scrollTocGeneratingIntoView() {
  nextTick(() => {
    const row = document.querySelector(".toc-block-row.is-generating");
    if (row && typeof row.scrollIntoView === "function") {
      row.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
  });
}

/** 点击生成中占位：切到该章并滚到草稿区 */
async function onTocGeneratingClick(chapterId) {
  error.value = "";
  try {
    if (chapterId && chapterId !== appState.chapterId) {
      await selectChapter(chapterId, { skipRestore: true, preserveViewport: true });
    }
    tocFocusChapterId.value = chapterId;
    expanded[chapterId] = true;
    await nextTick();
    const scroller = getEditorScroller();
    if (!scroller) return;
    const draft = scroller.querySelector(".editor-draft");
    if (draft) {
      const rootRect = scroller.getBoundingClientRect();
      const r = draft.getBoundingClientRect();
      scroller.scrollTop += r.top - rootRect.top - 24;
    } else {
      scroller.scrollTop = scroller.scrollHeight;
    }
  } catch (e) {
    error.value = String(e.message || e);
  }
}

async function selectTocItem(chapterId, item) {
  error.value = "";
  if (!item) return;
  try {
    if (chapterId !== appState.chapterId) {
      await selectChapter(chapterId, { skipRestore: true, preserveViewport: true });
      await nextTick();
    } else {
      saveReadingProgress(chapterId);
    }
    if (item.kind === "variant" && item.nodeId && item.variantId) {
      switchBlockVariant(item.nodeId, item.variantId);
    } else if (item.kind === "branchHint" && item.parentNodeId && item.parentVariantId) {
      switchBlockVariant(item.parentNodeId, item.parentVariantId);
      await nextTick();
      if (item.nodeId) {
        applyBranchDoc(activatePathToNode(appState.chapterBranchDoc, item.nodeId));
      }
    } else if (item.nodeId && appState.chapterBranchDoc) {
      applyBranchDoc(activatePathToNode(appState.chapterBranchDoc, item.nodeId));
    }
    const key =
      item.key ||
      (appState.chapterBlocks || []).find((b) => b._nodeId === item.nodeId)?.key ||
      "";
    if (key) await selectBlock(chapterId, key);
  } catch (e) {
    error.value = String(e.message || e);
  }
}

function onBranchGraphSelect(blockKey) {
  if (!blockKey || !appState.chapterId) return;
  void selectBlock(appState.chapterId, blockKey);
  syncCurrentToc();
}

async function loadTocForChapter(chapterId) {
  if (!chapterId || !appState.projectRoot) return;
  if (chapterId === appState.chapterId) {
    syncCurrentToc();
    syncCurrentBodyEmpty();
    return;
  }
  if (tocLoading[chapterId]) return;
  if (tocByChapter[chapterId] && bodyEmptyByChapter[chapterId] !== undefined) return;
  tocLoading[chapterId] = true;
  try {
    const peek = await project.peekChapterRead(chapterId);
    const doc = peek.doc;
    if (doc) {
      branchTocByChapter[chapterId] = branchTocTree(doc);
      tocByChapter[chapterId] = genBlocksToc(peek.blocks || activePathBlocks(doc));
    } else {
      tocByChapter[chapterId] = genBlocksToc(peek.blocks || []);
      branchTocByChapter[chapterId] = [];
    }
    const ch = chapters.value.find((c) => c.id === chapterId);
    bodyEmptyByChapter[chapterId] = isChapterBodyEmpty(
      peek.content || "",
      (ch && ch.title) || ""
    );
  } catch (e) {
    tocByChapter[chapterId] = [];
    branchTocByChapter[chapterId] = [];
    error.value = String(e.message || e);
  } finally {
    tocLoading[chapterId] = false;
  }
}

/** 仅刷新可见窗口内章节 TOC（不再全书扫；缺 TOC 的走 batch） */
async function refreshWindowTocs() {
  const list = visibleChapters.value;
  if (!list.length) return;
  syncCurrentToc();
  syncCurrentBodyEmpty();
  const need = list.filter(
    (ch) =>
      ch?.id &&
      ch.id !== appState.chapterId &&
      !(tocByChapter[ch.id] && bodyEmptyByChapter[ch.id] !== undefined)
  );
  if (!need.length) return;
  try {
    const rows = await project.peekChaptersBatch(need.map((c) => c.id));
    const byId = new Map(rows.map((r) => [r.id, r]));
    for (const ch of need) {
      const peek = byId.get(ch.id);
      if (!peek || peek.error) continue;
      if (peek.doc) {
        branchTocByChapter[ch.id] = branchTocTree(peek.doc);
        tocByChapter[ch.id] = genBlocksToc(peek.blocks || []);
      } else {
        tocByChapter[ch.id] = genBlocksToc(peek.blocks || []);
        branchTocByChapter[ch.id] = [];
      }
      bodyEmptyByChapter[ch.id] =
        peek.body_empty != null
          ? !!peek.body_empty
          : isChapterBodyEmpty(peek.content || "", ch.title || "");
      if (!chapterBodyCache[ch.id]) {
        chapterBodyCache[ch.id] = snapshotBlocks(peek.blocks || []);
      }
    }
  } catch {
    await mapPool(need, PRELOAD_CONCURRENCY, async (ch) => {
      await loadTocForChapter(ch.id);
    });
  }
}

/** @deprecated 兼容旧调用名 */
async function refreshAllTocs() {
  return refreshWindowTocs();
}

async function selectChapter(id, opts = {}) {
  error.value = "";
  try {
    clearGhost();
    const prevId = appState.chapterId;
    if (prevId && prevId !== id) {
      saveReadingProgress(prevId);
      chapterBodyCache[prevId] = snapshotBlocks(appState.chapterBlocks);
    }

    const scroller = getEditorScroller();
    let anchorDelta = null;
    if (scroller && opts.preserveViewport) {
      const sec = findChapterSection(scroller, id);
      if (sec) {
        const sr = scroller.getBoundingClientRect();
        anchorDelta = sec.getBoundingClientRect().top - sr.top;
      }
    }

    if (appState.dirty) await project.saveChapter();
    await project.loadChapter(id);
    tocFocusChapterId.value = id;
    expanded[id] = true;
    resetWindowAround(id);
    chapterBodyCache[id] = snapshotBlocks(appState.chapterBlocks);
    syncCurrentToc();
    void preloadChapterBodies();
    void refreshWindowTocs();

    await nextTick();
    await nextTick();

    if (opts.preserveViewport && scroller && anchorDelta != null) {
      const sec = findChapterSection(scroller, id);
      if (sec) {
        const sr = scroller.getBoundingClientRect();
        const now = sec.getBoundingClientRect().top - sr.top;
        scroller.scrollTop += now - anchorDelta;
      }
    }

    if (opts.skipRestore) {
      activeBlockKey.value = "";
    } else if (opts.jumpTop) {
      scrollChapterSectionToTop(id);
      activeBlockKey.value = "";
    } else {
      await restoreReadingProgress(id);
    }
    if (mobileUx.value) tocDrawerOpen.value = false;
  } catch (e) {
    error.value = String(e.message || e);
  }
}

/** 点击邻章只读区：切入编辑且尽量不跳滚动 */
async function onActivateNeighborChapter(id) {
  if (!id || id === appState.chapterId) return;
  await selectChapter(id, { skipRestore: true, preserveViewport: true });
}

async function selectBlock(chapterId, blockKey) {
  error.value = "";
  suppressTocSpyUntil = Date.now() + 450;
  tocFocusChapterId.value = chapterId;
  setActiveBlockKey(blockKey || "", { scrollToc: false, chapterId });
  try {
    if (chapterId !== appState.chapterId) {
      await selectChapter(chapterId, { skipRestore: true, preserveViewport: true });
      await nextTick();
      await nextTick();
    }
    const ed = blockEditor.value;
    if (ed && typeof ed.scrollBlockIntoView === "function") {
      ed.scrollBlockIntoView(blockKey, { force: true });
    } else {
      const scroller = getEditorScroller();
      const el = scroller?.querySelector(
        `.chapter-block[data-block-key="${escapeAttrSelector(blockKey)}"]`
      );
      if (el && scroller) {
        const rootRect = scroller.getBoundingClientRect();
        const r = el.getBoundingClientRect();
        scroller.scrollTop += r.top - rootRect.top - 8;
      } else {
        appState.pendingScrollBlockKey = blockKey;
      }
    }
    window.setTimeout(() => saveReadingProgress(chapterId), 120);
  } catch (e) {
    error.value = String(e.message || e);
  }
}

async function deleteTocBlock(chapterId, blockKey, ev) {
  if (ev) {
    ev.preventDefault();
    ev.stopPropagation();
  }
  error.value = "";
  if (!blockKey || anchoredJobsFor(blockKey).length) {
    if (anchoredJobsFor(blockKey).length || appState.generating) {
      error.value = t("editor.waitDelete");
    }
    return;
  }
  if (
    !(await appConfirmDelete(t("editor.deleteBlockQ"), {
      title: t("editor.deleteBlockTitle"),
    }))
  ) {
    return;
  }
  try {
    if (chapterId !== appState.chapterId) {
      await selectChapter(chapterId);
    }
    await deleteGenBlock(blockKey);
    if (activeBlockKey.value === blockKey) activeBlockKey.value = "";
    syncCurrentToc();
    appState.statusMessage = t("editor.deletedBlock");
  } catch (e) {
    error.value = String(e.message || e);
  }
}

/**
 * 从目录删除整章（含正文）
 * @param {{ id: string, title?: string }} ch
 * @param {Event} [ev]
 */
async function deleteTocChapter(ch, ev) {
  if (ev) {
    ev.preventDefault();
    ev.stopPropagation();
  }
  error.value = "";
  if (!ch?.id) return;
  if (appState.generating || outlineQueueState.running || tocQueueBusy.value) {
    error.value = t("editor.waitDelete");
    return;
  }
  const title = String(ch.title || t("editor.thisChapter")).trim() || t("editor.thisChapter");
  if (
    !(await appConfirmDelete(t("editor.deleteChapterQ", { title }), {
      title: t("editor.deleteChapterDlg"),
    }))
  ) {
    return;
  }
  try {
    const deletedId = ch.id;
    const wasCurrent = deletedId === appState.chapterId;
    if (wasCurrent) {
      clearGhost();
      appState.dirty = false;
    }
    await project.deleteChapter(deletedId);

    delete chapterBodyCache[deletedId];
    delete tocByChapter[deletedId];
    delete branchTocByChapter[deletedId];
    delete bodyEmptyByChapter[deletedId];
    delete expanded[deletedId];
    delete tocLoading[deletedId];

    const nextId = appState.chapterId;
    const stillThere = chapters.value.some((c) => c.id === nextId);
    if (nextId && stillThere) {
      if (wasCurrent) {
        await project.loadChapter(nextId);
        cacheCurrentChapterBody();
        syncCurrentToc();
        tocFocusChapterId.value = nextId;
        expanded[nextId] = true;
        activeBlockKey.value = "";
        await nextTick();
        scrollChapterSectionToTop(nextId);
      } else if (tocFocusChapterId.value === deletedId) {
        tocFocusChapterId.value = nextId;
        expanded[nextId] = true;
        activeBlockKey.value = "";
      }
    } else {
      tocFocusChapterId.value = "";
      activeBlockKey.value = "";
      appState.chapterId = "";
      appState.chapterContent = "";
      appState.chapterBlocks = [];
      appState.chapterBranchDoc = null;
    }
    if (editingSummaryId.value === deletedId) {
      editingSummaryId.value = "";
      editingSummaryDraft.value = "";
    }
    appState.statusMessage = t("editor.deletedChapter", { title });
  } catch (e) {
    error.value = String(e.message || e);
  }
}

async function onTranslateChapter() {
  error.value = "";
  if (!appState.chapterId || translatingChapter.value) return;
  const n = (appState.chapterBlocks || []).filter(
    (b) => b && b.key && !isIllustrationBlock(b) && String(b.text || "").trim()
  ).length;
  if (!n) {
    error.value = t("draft.needTranslate");
    return;
  }
  if (n > 1) {
    const ok = await appConfirm(t("editor.translateChapterQ", { n }), {
      title: t("editor.translateChapter"),
      confirmText: t("common.start"),
      cancelText: t("common.cancel"),
    });
    if (!ok) return;
  }
  translatingChapter.value = true;
  try {
    await translateOpenChapter(chapterTranslateLocale.value);
  } catch (e) {
    error.value = String(e.message || e);
  } finally {
    translatingChapter.value = false;
  }
}

async function onSummarizeChapter() {
  error.value = "";
  if (!appState.projectRoot || summarizingChapter.value || isChapterSummaryBusy()) return;
  // 与作品页「重新总结」同一确认与链路（情节扫描 + 重建章纲）
  let msg = t("project.tropeSummaryAgainConfirm");
  try {
    const n = Math.max(1, chapters.value.length || 1);
    const one = String(appState.chapterContent || "").replace(/\s/g, "").length;
    const chars = Math.max(one, one * n);
    const priced = tropesScanConfirmText({
      settings: appState.settings,
      books: [{ chars }],
      n: 1,
      variant: "again",
    });
    if (priced) msg = priced;
  } catch {
    /* 约算失败仍用模糊句 */
  }
  const ok = await appConfirm(msg, {
    title: t("editor.summaryChapter"),
    confirmText: t("common.start"),
    cancelText: t("common.cancel"),
  });
  if (!ok) return;
  summarizingChapter.value = true;
  try {
    const r = await runChapterAiSummary({ root: appState.projectRoot });
    if (r && !r.cancelled && Number(r.scanned || 0) === 0 && Number(r.rebuilt || 0) === 0) {
      error.value = t("project.tropeSummaryEmpty");
    }
  } catch (e) {
    error.value = String(e.message || e);
  } finally {
    summarizingChapter.value = false;
  }
}

async function onSave() {
  try {
    await project.saveChapter();
    syncCurrentToc();
  } catch (e) {
    error.value = String(e.message || e);
  }
}

async function onAdd() {
  const title = newTitle.value.trim() || t("editor.chapterN", { n: chapters.value.length + 1 });
  try {
    await project.createChapter(title);
    newTitle.value = "";
    await refreshAllTocs();
  } catch (e) {
    error.value = String(e.message || e);
  }
}

function clearGhost() {
  ghostText.value = "";
  ghostActive.value = false;
  inlineBusy.value = false;
  showInline.value = false;
  inlinePrompt.value = "";
}

function openInline() {
  ensureBlocks();
  ghostBlockIndex.value = caret.value.index || 0;
  ghostOffset.value = caret.value.end ?? caret.value.start ?? 0;
  showInline.value = true;
  inlinePrompt.value = "";
  nextTick(() => {
    const el = document.getElementById("inline-cmd");
    if (el) el.focus();
  });
}

async function runInline() {
  if (!appState.projectRoot || !appState.chapterId) {
    error.value = t("editor.needProjectChapter");
    return;
  }
  ensureBlocks();
  const bi = ghostBlockIndex.value;
  const blocks = appState.chapterBlocks;
  const block = blocks[bi] || blocks[0];
  const text = block?.text || "";
  const selStart = caret.value.index === bi ? caret.value.start : ghostOffset.value;
  const selEnd = caret.value.index === bi ? caret.value.end : ghostOffset.value;
  const selected = selStart !== selEnd ? text.slice(selStart, selEnd) : "";
  ghostOffset.value = selected ? selEnd : selStart;
  ghostBlockIndex.value = bi;
  const task = selected ? "polish" : "continue";
  showInline.value = false;
  ghostActive.value = true;
  ghostText.value = "";
  inlineBusy.value = true;
  error.value = "";
  appState.draftPlacement = "";
  appState.draftTask = "";
  appState.draftSelection = "";
  try {
    if (appState.dirty) await project.saveChapter();
    const stop = watch(
      () => appState.previewText,
      (v) => {
        if (ghostActive.value) ghostText.value = v || "";
      },
    );
    await runWriting(
      task === "continue"
        ? withBranchContext(
            {
              project_root: appState.projectRoot,
              chapter_id: appState.chapterId,
              task,
              instruction: inlinePrompt.value || writingT("writingSys.continueAtCursor"),
              selection: selected,
            },
            "continue",
            ""
          )
        : {
            project_root: appState.projectRoot,
            chapter_id: appState.chapterId,
            task,
            instruction: inlinePrompt.value || writingT("writingSys.polishSelection"),
            selection: selected,
          }
    );
    stop();
    ghostText.value = appState.previewText || ghostText.value;
  } catch (e) {
    error.value = String(e.message || e);
    clearGhost();
  } finally {
    inlineBusy.value = false;
  }
}

async function acceptGhost() {
  if (!ghostActive.value || !ghostText.value) return;
  await pushAiUndo(t("editor.inlineUndo"));
  ensureBlocks();
  const bi = ghostBlockIndex.value;
  const list = appState.chapterBlocks.map((b) => ({ ...b }));
  const block = list[bi] || list[0];
  if (!block) return;
  const i = ghostOffset.value;
  const text = block.text || "";
  block.text = text.slice(0, i) + ghostText.value + text.slice(i);
  if (block.type === "gen") block.chars = [...block.text].length;
  list[bi] = block;
  appState.chapterBlocks = list;
  appState.chapterContent = contentFromBlocks(list);
  syncBranchDocFromEditor();
  appState.dirty = true;
  clearGhost();
}

function rejectGhost() {
  if (inlineBusy.value) cancelGeneration();
  clearGhost();
}

function onKeydown(e) {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
    e.preventDefault();
    void onSave();
    return;
  }
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
    e.preventDefault();
    openInline();
    return;
  }
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z" && !e.shiftKey) {
    if (appState.aiUndoStack && appState.aiUndoStack.length) {
      e.preventDefault();
      undoLastAi();
    }
    return;
  }
  if (ghostActive.value && e.key === "Tab") {
    e.preventDefault();
    acceptGhost();
    return;
  }
  if (ghostActive.value && e.key === "Escape") {
    e.preventDefault();
    rejectGhost();
    return;
  }
  if (anyEditorDraft.value && !ghostActive.value && e.key === "Escape") {
    e.preventDefault();
    void rejectDraft();
  }
}

function tocItems(chapterId) {
  return tocByChapter[chapterId] || [];
}

function onEditorScroll() {
  noteEditorUserScroll();
  scheduleSaveReadingProgress();
  if (tocSpyRaf) return;
  tocSpyRaf = requestAnimationFrame(() => {
    tocSpyRaf = 0;
    syncActiveBlockFromScroll();
    void maybeExpandWindowFromScroll();
  });
}

async function maybeExpandWindowFromScroll() {
  if (appState.activeNav !== "editor") return;
  const scroller = getEditorScroller();
  if (!scroller) return;
  const list = chapters.value;
  if (!list.length) return;
  const nearTop = scroller.scrollTop < 140;
  const nearBottom =
    scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 180;
  let changed = false;
  if (nearTop) changed = (await expandWindowToward("up")) || changed;
  if (nearBottom) changed = (await expandWindowToward("down")) || changed;
  const focusId = tocFocusChapterId.value || appState.chapterId;
  const idx = chapterIndexOf(focusId);
  if (idx >= 0) {
    if (idx <= windowLo.value) {
      changed = (await expandWindowToward("up")) || changed;
    }
    if (idx >= windowHi.value) {
      changed = (await expandWindowToward("down")) || changed;
    }
  }
  if (changed) {
    void preloadChapterBodies();
    void refreshWindowTocs();
  }
}

function onEditorScrollIntent() {
  noteEditorScrollIntent();
}

/** 浮动按钮：跳到当前阅读块顶部 */
function jumpToCurrentBlockTop() {
  noteEditorScrollIntent();
  const key = activeBlockKey.value;
  const scroller = getEditorScroller();
  if (key && scroller) {
    const focusId = tocFocusChapterId.value || appState.chapterId;
    const scoped = focusId
      ? scroller.querySelector(
          `.continuous-chapter[data-chapter-id="${escapeAttrSelector(focusId)}"] .chapter-block[data-block-key="${escapeAttrSelector(key)}"]`
        )
      : null;
    const el =
      scoped ||
      scroller.querySelector(`.chapter-block[data-block-key="${escapeAttrSelector(key)}"]`);
    if (el) {
      const rootRect = scroller.getBoundingClientRect();
      const r = el.getBoundingClientRect();
      scroller.scrollTop += r.top - rootRect.top - 8;
      return;
    }
  }
  const ed = blockEditor.value;
  if (ed && typeof ed.scrollBlockIntoView === "function" && key) {
    ed.scrollBlockIntoView(key, { force: true });
    return;
  }
  jumpToChapterTop();
}

/** 浮动按钮：跳到当前阅读章最顶 */
function jumpToChapterTop() {
  noteEditorScrollIntent();
  const id = tocFocusChapterId.value || appState.chapterId;
  if (id) scrollChapterSectionToTop(id);
  else {
    const scroller = getEditorScroller();
    if (scroller) scroller.scrollTop = 0;
  }
}

let unwatchMobile = () => {};

onMounted(() => {
  mobileUx.value = isMobileUx();
  if (mobileUx.value) aiPanelLayout.value = "float";
  unwatchMobile = watchMobileViewport((m) => {
    mobileUx.value = m;
    if (m) {
      aiPanelLayout.value = "float";
      tocDrawerOpen.value = false;
    }
  });
  window.addEventListener("keydown", onKeydown);
  void hydrateEditor();
  void refreshCharacterNameIndex().catch(() => {});
  void refreshTropeIndex().catch(() => {});
  nextTick(() => {
    const el = getEditorScroller();
    if (el) {
      el.addEventListener("scroll", onEditorScroll, { passive: true });
      el.addEventListener("wheel", onEditorScrollIntent, { passive: true });
      el.addEventListener("touchmove", onEditorScrollIntent, { passive: true });
    }
    if (appState.chapterId) {
      tocFocusChapterId.value = appState.chapterId;
      void restoreReadingProgress(appState.chapterId);
    } else {
      syncActiveBlockFromScroll();
    }
  });
});
onUnmounted(() => {
  unwatchMobile();
  saveReadingProgress();
  window.removeEventListener("keydown", onKeydown);
  const el = getEditorScroller();
  if (el) {
    el.removeEventListener("scroll", onEditorScroll);
    el.removeEventListener("wheel", onEditorScrollIntent);
    el.removeEventListener("touchmove", onEditorScrollIntent);
  }
  if (tocSpyRaf) {
    cancelAnimationFrame(tocSpyRaf);
    tocSpyRaf = 0;
  }
  if (progressSaveTimer) {
    clearTimeout(progressSaveTimer);
    progressSaveTimer = 0;
  }
});

watch(
  () => appState.projectRoot,
  (next, prev) => {
    if (next !== prev) clearEditorCaches();
    void refreshCharacterNameIndex().catch(() => {});
    void refreshTropeIndex().catch(() => {});
    if (next && appState.activeNav === "editor") {
      void hydrateEditor();
    }
  }
);

watch(
  () => appState.activeNav,
  (v) => {
    if (v === "editor") {
      const t0 = performance.now();
      void refreshCharacterNameIndex().catch(() => {});
      void refreshTropeIndex().catch(() => {});
      if (needsEditorHydrate()) {
        void hydrateEditor();
      } else {
        syncCurrentToc();
      }
      perfMark("editor.navWatch.sync", performance.now() - t0);
      nextTick(() => syncActiveBlockFromScroll());
    }
  }
);

onActivated(() => {
  if (appState.activeNav !== "editor") return;
  const t0 = performance.now();
  const tc = performance.now();
  Promise.resolve(refreshCharacterNameIndex())
    .catch(() => {})
    .finally(() => perfMark("editor.charIndex", performance.now() - tc));
  const tt = performance.now();
  Promise.resolve(refreshTropeIndex())
    .catch(() => {})
    .finally(() => perfMark("editor.tropeIndex", performance.now() - tt));
  if (needsEditorHydrate()) {
    void hydrateEditor();
  } else {
    syncCurrentToc();
  }
  perfMark("editor.onActivated.sync", performance.now() - t0);
  nextTick(() => syncActiveBlockFromScroll());
});

watch(
  () => appState.chapterId,
  (id) => {
    if (!id) return;
    tocFocusChapterId.value = id;
    expanded[id] = true;
    ensureChapterInWindow(id);
    cacheCurrentChapterBody();
    syncCurrentToc();
    nextTick(() => syncActiveBlockFromScroll());
  }
);

watch(
  () => appState.chapterBlocks,
  () => {
    cacheCurrentChapterBody();
    if (appState.editorScrollFreezeTop != null) return;
    if (restoringProgress) return;
    syncCurrentToc();
    nextTick(() => syncActiveBlockFromScroll());
  },
  { deep: true }
);

watch(
  () => chapters.value.map((c) => c.id).join("|"),
  () => {
    const id = appState.chapterId;
    if (id) {
      expanded[id] = true;
      tocFocusChapterId.value = id;
      resetWindowAround(id);
      syncCurrentToc();
    }
    editorHydrateDirty = true;
    void refreshWindowTocs();
    void preloadChapterBodies();
  }
);

watch(
  () => appState.chapterContent,
  () => {
    syncCurrentBodyEmpty();
  }
);

watch(
  () => appState.editorScrollFreezeTop,
  (top) => {
    if (top == null) {
      // 冻结结束后补一次 TOC，写入过程中故意跳过以免侧栏重绘抢布局
      syncCurrentToc();
      nextTick(() => syncActiveBlockFromScroll());
    }
  }
);

watch(
  () => appState.draftPlacement,
  (v) => {
    if (v === "editor") clearGhost();
  }
);

watch(
  () => [
    outlineQueueState.running,
    outlineQueueState.chapterId,
    outlineQueueState.beatIndex,
    outlineQueueState.phase,
    visibleGenJobs.value.map((j) => `${j.id}:${j.status}:${j.label}`).join("|"),
  ],
  () => {
    const cid = outlineQueueState.chapterId || appState.chapterId;
    if (
      cid &&
      (outlineQueueState.running ||
        visibleGenJobs.value.some(
          (j) => j.status === "pending" || j.status === "streaming"
        ))
    ) {
      expanded[cid] = true;
      if (outlineQueueState.running && outlineQueueState.chapterId) {
        tocFocusChapterId.value = outlineQueueState.chapterId;
      }
      scrollTocGeneratingIntoView();
    }
  }
);
</script>

<template>
  <div v-if="!appState.projectRoot" class="panel">
    <h1 class="panel-heading">{{ $t("editor.title") }}</h1>
    <p class="muted">{{ $t("editor.needProject") }}</p>
  </div>
  <div
    v-else
    class="editor-layout"
    :class="{
      'is-float-ai': isAiFloat,
      'is-mobile': mobileUx,
      'toc-hidden': !mobileUx && !tocVisible,
      'tropes-hidden': !mobileUx && !tropesVisible,
    }"
  >
    <div
      v-if="mobileUx && (tocDrawerOpen || tropesDrawerOpen)"
      class="toc-backdrop"
      @click="tocDrawerOpen = false; tropesDrawerOpen = false"
    />
    <aside
      v-show="mobileUx || tocVisible"
      class="chapter-tree"
      :class="{ 'toc-drawer-open': !mobileUx || tocDrawerOpen }"
    >
      <div class="tree-head-row">
        <span class="tree-head">{{ $t("editor.toc") }}</span>
        <div class="tree-head-actions">
          <button
            type="button"
            class="tree-head-toggle"
            :title="$t('editor.continueSplitTitle')"
            :disabled="tocQueueBusy || outlineQueueState.running || !appState.chapterId"
            @click="onTocContinueSplit"
          >
            {{ $t("editor.expandMore") }}
          </button>
          <button
            type="button"
            class="tree-head-toggle"
            :title="$t('editor.writeAllTitle')"
            :disabled="tocQueueBusy || outlineQueueState.running || !appState.chapterId"
            @click="onTocWriteAll"
          >
            {{ $t("editor.writeAll") }}
          </button>
          <button
            v-if="!mobileUx"
            type="button"
            class="tree-head-toggle"
            :title="$t('editor.hideTocBar')"
            @click="toggleTocVisible"
          >
            {{ $t("editor.hideToc") }}
          </button>
        </div>
      </div>
      <div class="toc-list">
        <div
          v-for="ch in chapters"
          :key="ch.id"
          class="toc-node"
          :class="tocStatusClass(ch)"
        >
          <div
            class="toc-chapter-row"
            :class="{
              active: ch.id === tocFocusChapterId,
              editing: ch.id === appState.chapterId && ch.id !== tocFocusChapterId,
              [tocStatusClass(ch)]: true,
            }"
          >
            <button
              type="button"
              class="toc-caret"
              :class="{ open: isExpanded(ch.id) }"
              :title="isExpanded(ch.id) ? $t('editor.collapseOutline') : $t('editor.expandOutline')"
              @click="toggleExpand(ch.id, $event)"
            >
              ›
            </button>
            <button
              type="button"
              class="toc-chapter"
              :class="{
                active: ch.id === tocFocusChapterId,
                editing: ch.id === appState.chapterId,
              }"
              @click="selectChapter(ch.id)"
            >
              <span class="toc-chapter-title">{{ ch.title }}</span>
              <span class="toc-status-badge" :class="tocStatusClass(ch)">{{
                tocStatusLabel(ch)
              }}</span>
            </button>
            <div class="toc-chapter-ops">
              <button
                v-if="tocStatusOf(ch) !== 'done'"
                type="button"
                class="toc-op-btn"
                :title="$t('editor.writeChapterTitle')"
                :disabled="tocQueueBusy || outlineQueueState.running"
                @click="onTocWriteChapter(ch, $event)"
              >
                {{ $t("editor.write") }}
              </button>
              <button
                type="button"
                class="toc-op-btn"
                :title="$t('editor.editOutlineTitle')"
                @click="startEditSummary(ch, $event)"
              >
                {{ $t("editor.outline") }}
              </button>
              <button
                type="button"
                class="toc-op-btn toc-op-del"
                :title="$t('editor.deleteChapterTitle')"
                :disabled="tocQueueBusy || outlineQueueState.running || appState.generating"
                @click="deleteTocChapter(ch, $event)"
              >
                {{ $t("editor.deleteShort") }}
              </button>
            </div>
          </div>
          <div
            v-if="editingSummaryId === ch.id"
            class="toc-summary-edit"
            @click.stop
          >
            <textarea
              v-model="editingSummaryDraft"
              rows="3"
              :placeholder="$t('outline.chSummaryPh')"
            />
            <div class="toc-summary-actions">
              <button type="button" class="app-btn" @click="saveEditSummary(ch)">
                {{ $t("common.save") }}
              </button>
              <button type="button" class="app-btn" @click="cancelEditSummary">
                {{ $t("common.cancel") }}
              </button>
            </div>
          </div>
          <div v-if="isExpanded(ch.id)" class="toc-children">
            <p v-if="ch.summary && editingSummaryId !== ch.id" class="toc-summary-preview muted">
              {{ ch.summary }}
            </p>
            <p
              v-else-if="!ch.summary && editingSummaryId !== ch.id && !tocRowsForChapter(ch).length"
              class="toc-empty muted"
            >
              {{ $t("editor.noOutline") }}
            </p>
            <p v-if="tocLoading[ch.id]" class="toc-empty muted">{{ $t("common.loading") }}</p>
            <template v-else>
              <div
                v-for="(item, ti) in tocRowsForChapter(ch)"
                :key="`${item.kind}-${item.nodeId || ''}-${item.variantId || item.key || ti}`"
                class="toc-block-row"
                :class="{
                  active:
                    item.kind === 'generating'
                      ? ch.id === tocFocusChapterId || ch.id === outlineQueueState.chapterId
                      : ch.id === tocFocusChapterId &&
                        item.key &&
                        item.key === activeBlockKey &&
                        (item.kind === 'section' || item.active),
                  'toc-variant': item.kind === 'variant',
                  'toc-hint': item.kind === 'branchHint',
                  'is-generating': item.generating || item.kind === 'generating',
                }"
                :style="{ paddingLeft: 6 + (item.depth || 0) * 10 + 'px' }"
              >
                <button
                  type="button"
                  class="toc-block"
                  :title="
                    item.generating || item.kind === 'generating'
                      ? `${item.label} (${$t('common.generating')})`
                      : item.label
                  "
                  @click="
                    item.kind === 'generating'
                      ? onTocGeneratingClick(ch.id)
                      : selectTocItem(ch.id, item)
                  "
                >
                  <span
                    v-if="item.generating || item.kind === 'generating'"
                    class="toc-gen-spin"
                    aria-hidden="true"
                  />
                  <span v-else-if="item.kind === 'section'" class="toc-block-idx">{{
                    item.genIndex + 1
                  }}</span>
                  <span v-else-if="item.kind === 'variant'" class="toc-block-idx toc-var">{{
                    item.active ? "*" : "-"
                  }}</span>
                  <span v-else class="toc-block-idx toc-var">~</span>
                  <span class="toc-block-label">{{ item.label }}</span>
                  <span
                    v-if="item.generating || item.kind === 'generating'"
                    class="toc-gen-badge"
                  >{{ $t("common.generating") }}</span>
                </button>
                <button
                  v-if="item.kind === 'section' && item.key && !item.generating"
                  type="button"
                  class="toc-block-del"
                  :title="$t('editor.deleteBlockTitle')"
                  :disabled="appState.generating"
                  @click="deleteTocBlock(ch.id, item.key, $event)"
                >
                  {{ $t("editor.deleteShort") }}
                </button>
              </div>
              <p v-if="!tocRowsForChapter(ch).length" class="toc-empty muted">{{
                $t("editor.noGenBlocks")
              }}</p>
            </template>
          </div>
        </div>
      </div>
      <div class="field toc-add">
        <input v-model="newTitle" type="text" :placeholder="$t('editor.newTitle')" />
        <button type="button" class="app-btn" style="margin-top: 6px; width: 100%" @click="onAdd">{{ $t("editor.addChapter") }}</button>
      </div>
      <div class="branch-graph-slot">
        <button
          type="button"
          class="branch-graph-toggle"
          @click="showBranchGraph = !showBranchGraph"
        >
          {{ showBranchGraph ? $t("editor.collapseGraph") : $t("editor.expandGraph") }}
        </button>
        <BranchTreePanel
          v-if="showBranchGraph && appState.chapterId"
          :height="220"
          @select-block="onBranchGraphSelect"
        />
      </div>
    </aside>

    <section class="editor-main">
      <div class="editor-toolbar">
        <button
          v-if="mobileUx"
          type="button"
          class="app-btn"
          @click="tocDrawerOpen = !tocDrawerOpen"
        >
          {{ $t("editor.toc") }}
        </button>
        <button
          v-else-if="!tocVisible"
          type="button"
          class="app-btn"
          :title="$t('editor.showTocHint')"
          @click="toggleTocVisible"
        >
          {{ $t("editor.showToc") }}
        </button>
        <button
          v-if="mobileUx"
          type="button"
          class="app-btn"
          :title="$t('editor.showTropesHint')"
          @click="toggleTropesVisible"
        >
          {{ $t("editor.showTropes") }}
        </button>
        <button
          v-else-if="!tropesVisible"
          type="button"
          class="app-btn"
          :title="$t('editor.showTropesHint')"
          @click="toggleTropesVisible"
        >
          {{ $t("editor.showTropes") }}
        </button>
        <strong>{{
          chapters.find((c) => c.id === tocFocusChapterId)?.title ||
          chapters.find((c) => c.id === appState.chapterId)?.title ||
          $t("editor.noChapter")
        }}</strong>
        <span
          v-if="
            tocFocusChapterId &&
            appState.chapterId &&
            tocFocusChapterId !== appState.chapterId
          "
          class="muted tip"
        >{{ $t("editor.reading") }}</span>
        <span class="muted">{{ $t("editor.chars", { n: wordCount }) }}{{ appState.dirty ? $t("editor.unsaved") : "" }}</span>
        <label class="typo-ctrl muted" :title="$t('editor.readingLocaleHint')">
          {{ $t("editor.readingLocale") }}
          <select
            v-model="readingLocale"
            class="typo-select"
          >
            <option value="">{{ $t("editor.readingLocaleSource") }}</option>
            <option v-for="loc in UI_LOCALES" :key="loc.id" :value="loc.id">{{ loc.native }}</option>
          </select>
        </label>
        <span class="typo-ctrl reading-bilingual-switch">
          <CapsuleSwitch
            v-model="bilingualView"
            :label="$t('editor.bilingualView')"
          />
        </span>
        <label class="typo-ctrl muted" :title="$t('editor.translateChapterHint')">
          {{ $t("editor.translateTo") }}
          <select
            v-model="chapterTranslateLocale"
            class="typo-select"
            :disabled="translatingChapter"
          >
            <option v-for="loc in UI_LOCALES" :key="loc.id" :value="loc.id">{{ loc.native }}</option>
          </select>
        </label>
        <button
          type="button"
          class="app-btn"
          :disabled="translatingChapter || !appState.chapterId"
          :title="$t('editor.translateChapterHint')"
          @click="onTranslateChapter"
        >
          {{ translatingChapter ? $t("editor.translating") : $t("editor.translateChapter") }}
        </button>
        <button
          type="button"
          class="app-btn"
          :disabled="
            summarizingChapter ||
            translatingChapter ||
            appState.generating ||
            isChapterSummaryBusy() ||
            !appState.projectRoot
          "
          :title="$t('editor.summaryChapterHint')"
          @click="onSummarizeChapter"
        >
          {{
            summarizingChapter || isChapterSummaryBusy()
              ? $t("editor.summarizingChapter")
              : $t("editor.summaryChapter")
          }}
        </button>
        <button
          type="button"
          class="app-btn"
          :disabled="!appState.projectRoot"
          :title="$t('search.hint')"
          @click="chapterSearchOpen = true"
        >
          {{ $t("search.title") }}
        </button>
        <button
          type="button"
          class="app-btn"
          :disabled="!appState.chapterId"
          :title="$t('history.hint')"
          @click="chapterHistoryOpen = true"
        >
          {{ $t("history.title") }}
        </button>
        <label class="typo-ctrl muted">
          {{ $t("editor.font") }}
          <select v-model="fontFamily" class="typo-select">
            <option v-for="p in fontPresets" :key="p.id" :value="p.id">{{ $t("editor.fonts." + p.id) }}</option>
          </select>
        </label>
        <label class="typo-ctrl muted">
          {{ $t("editor.fontSize") }}
          <select v-model="fontSize" class="typo-select">
            <option v-for="n in fontSizes" :key="n" :value="n">{{ n }}</option>
          </select>
        </label>
        <span v-if="!mobileUx" class="muted tip">{{ $t("editor.hotkeys") }}</span>
        <button
          v-if="!mobileUx"
          type="button"
          class="app-btn"
          :title="
            aiPanelLayout === 'dock'
              ? $t('editor.aiToFloat')
              : aiPanelLayout === 'float'
                ? $t('editor.aiHidePanel')
                : $t('editor.aiShowDock')
          "
          @click="toggleAiPanelLayout"
        >
          {{ aiLayoutButtonLabel }}
        </button>
        <button type="button" class="app-btn app-btn-primary" @click="onSave">{{ $t("editor.save") }}</button>
      </div>
      <div class="editor-wrap">
        <div class="editor-scroll">
          <section
            v-for="ch in visibleChapters"
            :key="ch.id"
            class="continuous-chapter"
            :class="{
              'is-editing': ch.id === appState.chapterId,
              'is-focus': ch.id === tocFocusChapterId,
            }"
            :data-chapter-id="ch.id"
          >
            <h2 class="continuous-chapter-title">{{ ch.title }}</h2>
            <ChapterBlockEditor
              v-if="ch.id === appState.chapterId"
              :ref="setBlockEditorRef"
              :readonly="ghostActive"
              :ghost-text="ghostActive ? ghostText : ''"
              :ghost-block-index="ghostBlockIndex"
              :ghost-offset="ghostOffset"
              :reading-locale="readingLocale"
              :bilingual-view="bilingualView"
              :translate-locale="chapterTranslateLocale"
              @caret="onCaret"
            />
            <ContinuousChapterRead
              v-else
              :chapter-id="ch.id"
              :title="ch.title"
              :blocks="chapterBodyCache[ch.id] || []"
              :reading-locale="readingLocale"
              :bilingual-view="bilingualView"
              @activate="onActivateNeighborChapter"
            />
            <template v-if="ch.id === appState.chapterId && trailingJobs.length">
              <EditorDraftPreview
                v-for="job in trailingJobs"
                :key="job.id"
                :job="job"
              />
            </template>
            <EditorDraftPreview
              v-else-if="ch.id === appState.chapterId && showEditorDraft"
            />
          </section>
          <div class="editor-jump-fabs" :aria-label="$t('editor.jump')">
            <div class="editor-jump-inner">
              <button
                type="button"
                class="editor-jump-fab"
                :title="$t('editor.jumpBlock')"
                :aria-label="$t('editor.jumpBlock')"
                @click="jumpToCurrentBlockTop"
              >
                <svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true">
                  <path
                    fill="none"
                    stroke="currentColor"
                    stroke-width="2"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                    d="M5 9h14M12 19V11M8 14l4-4 4 4"
                  />
                </svg>
              </button>
              <button
                type="button"
                class="editor-jump-fab"
                :title="$t('editor.jumpChapter')"
                :aria-label="$t('editor.jumpChapter')"
                @click="jumpToChapterTop"
              >
                <svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true">
                  <path
                    fill="none"
                    stroke="currentColor"
                    stroke-width="2"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                    d="M5 5h14M12 20V9M8 13l4-4 4 4M8 17l4-4 4 4"
                  />
                </svg>
              </button>
            </div>
          </div>
        </div>
        <div v-if="showInline" class="inline-box">
          <input
            id="inline-cmd"
            v-model="inlinePrompt"
            type="text"
            :placeholder="$t('editor.instructionPh')"
            @keydown.enter.prevent="runInline"
            @keydown.escape.prevent="showInline = false"
          />
          <button type="button" class="app-btn app-btn-primary" @click="runInline">{{ $t("editor.generate") }}</button>
        </div>
        <p v-if="ghostActive" class="ghost-hint muted">
          {{ inlineBusy ? $t("common.generating") : $t("editor.ghostReady") }}{{ $t("editor.ghostHint") }}
        </p>
        <AiPanel
          v-if="isAiFloat"
          layout="float"
          @toggle-layout="onAiPanelToggleLayout"
        />
      </div>
    </section>

    <TropePickPanel
      v-show="mobileUx || tropesVisible"
      class="trope-pick-slot"
      :class="{ 'tropes-drawer-open': !mobileUx || tropesDrawerOpen }"
      @hide="toggleTropesVisible"
    />

    <AiPanel
      v-if="!isAiFloat && !isAiHidden"
      class="ai-panel-slot"
      layout="dock"
      @toggle-layout="onAiPanelToggleLayout"
    />
    <ChapterSearchDialog
      :open="chapterSearchOpen"
      @close="chapterSearchOpen = false"
      @select="onSearchSelect"
    />
    <ChapterHistoryDialog
      :open="chapterHistoryOpen"
      :chapter-id="appState.chapterId"
      @close="chapterHistoryOpen = false"
      @restored="onHistoryRestored"
    />
  </div>
</template>

<style scoped>
.editor-layout {
  display: flex;
  height: 100%;
  min-height: 480px;
  gap: 10px;
  border: none;
  overflow: hidden;
  background: transparent;
  position: relative;
}
.editor-layout.is-mobile {
  min-height: 0;
}
.editor-layout.is-mobile .chapter-tree {
  position: absolute;
  left: 0;
  top: 0;
  bottom: 0;
  z-index: 20;
  width: min(86vw, 300px);
  transform: translateX(-105%);
  transition: transform 0.22s ease;
  box-shadow: var(--shadow);
}
.editor-layout.is-mobile .chapter-tree.toc-drawer-open {
  transform: translateX(0);
}
.trope-pick-slot {
  width: 300px;
  flex-shrink: 0;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.editor-layout.is-mobile .trope-pick-slot {
  position: absolute;
  right: 0;
  top: 0;
  bottom: 0;
  z-index: 20;
  width: min(90vw, 340px);
  transform: translateX(105%);
  transition: transform 0.22s ease;
  box-shadow: var(--shadow);
}
.editor-layout.is-mobile .trope-pick-slot.tropes-drawer-open {
  transform: translateX(0);
}
.toc-backdrop {
  position: absolute;
  inset: 0;
  z-index: 18;
  background: rgba(20, 16, 24, 0.35);
}
@media (max-width: 720px) {
  .editor-jump-fabs {
    bottom: calc(88px + env(safe-area-inset-bottom, 0px));
  }
  .editor-toolbar {
    flex-wrap: wrap;
  }
}
.chapter-tree {
  width: 300px;
  flex-shrink: 0;
  padding: 14px 10px;
  overflow: hidden;
  background: var(--panel);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow);
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.tree-head-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  padding: 0 4px;
}
.tree-head {
  font-weight: 700;
  font-size: 13px;
  color: var(--text);
  flex-shrink: 0;
}
.tree-head-actions {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: 2px;
}
.tree-head-toggle {
  border: none;
  background: transparent;
  color: var(--muted);
  font-size: 11px;
  font-weight: 600;
  cursor: pointer;
  padding: 2px 4px;
  border-radius: 4px;
}
.tree-head-toggle:hover:not(:disabled) {
  color: var(--text);
  background: var(--hover, rgba(0, 0, 0, 0.04));
}
.tree-head-toggle:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
.toc-list {
  flex: 1;
  min-height: 0;
  overflow: auto;
}
.toc-node {
  margin-bottom: 4px;
  /* 章与章同级，禁止被上一章 toc-children 的左边线「看起来像嵌套」 */
  position: relative;
  z-index: 1;
  clear: both;
}
.toc-node.toc-status-pending {
  opacity: 0.92;
}
.toc-children {
  margin: 2px 0 8px 22px;
  padding-left: 8px;
  border-left: 1px solid color-mix(in srgb, var(--muted) 35%, transparent);
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.toc-chapter-row {
  display: flex;
  align-items: center;
  gap: 2px;
  border-radius: var(--radius-pill);
  border-left: 3px solid transparent;
}
.toc-chapter-row.toc-status-pending {
  border-left-color: var(--accent, #7c6cf0);
  opacity: 0.88;
}
.toc-chapter-row.toc-status-done {
  border-left-color: transparent;
}
.toc-chapter-row.toc-status-writing {
  border-left-color: var(--muted);
}
.toc-chapter-row.active {
  background: var(--accent-soft);
}
.toc-chapter-row.editing:not(.active) {
  box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent) 35%, transparent);
}
.toc-caret {
  width: 22px;
  height: 28px;
  flex-shrink: 0;
  border: none;
  background: transparent;
  color: var(--muted);
  cursor: pointer;
  font-size: 14px;
  line-height: 1;
  border-radius: 6px;
  transform: rotate(0deg);
  transition: transform 0.12s ease;
}
.toc-caret.open {
  transform: rotate(90deg);
  color: var(--text);
}
.toc-caret:hover {
  background: var(--accent-soft);
  color: var(--text);
}
.toc-chapter {
  flex: 1;
  min-width: 0;
  text-align: left;
  border: none;
  background: transparent;
  color: var(--muted);
  padding: 7px 6px 7px 4px;
  border-radius: var(--radius-pill);
  cursor: pointer;
  font-size: 12px;
  font-weight: 600;
  display: flex;
  align-items: center;
  gap: 6px;
}
.toc-chapter-title {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.toc-status-badge {
  flex-shrink: 0;
  font-size: 10px;
  font-weight: 700;
  padding: 1px 5px;
  border-radius: 4px;
  line-height: 1.4;
}
.toc-status-badge.toc-status-pending {
  color: var(--accent, #5b4fcf);
  background: var(--accent-soft, rgba(124, 108, 240, 0.15));
}
.toc-status-badge.toc-status-writing {
  color: var(--muted);
  background: rgba(0, 0, 0, 0.05);
}
.toc-status-badge.toc-status-done {
  color: #2f6b3a;
  background: rgba(47, 107, 58, 0.12);
}
.toc-chapter-ops {
  display: flex;
  flex-shrink: 0;
  gap: 2px;
  padding-right: 2px;
}
.toc-op-btn {
  border: none;
  background: transparent;
  color: var(--muted);
  font-size: 11px;
  font-weight: 700;
  cursor: pointer;
  padding: 4px 5px;
  border-radius: 4px;
}
.toc-op-btn:hover:not(:disabled) {
  color: var(--accent);
  background: var(--accent-soft);
}
.toc-op-btn:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}
.toc-op-btn.toc-op-del:hover:not(:disabled) {
  color: #b33a3a;
  background: rgba(179, 58, 58, 0.12);
}
.toc-summary-edit {
  padding: 4px 6px 8px 26px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.toc-summary-edit textarea {
  width: 100%;
  font-size: 12px;
  resize: vertical;
  min-height: 54px;
}
.toc-summary-actions {
  display: flex;
  gap: 6px;
}
.toc-summary-preview {
  margin: 0 0 6px;
  padding: 0 4px;
  font-size: 11px;
  line-height: 1.45;
  display: -webkit-box;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
.toc-chapter:hover {
  color: var(--text);
}
.toc-chapter.active {
  color: var(--accent);
}
.toc-block-row {
  display: flex;
  align-items: stretch;
  gap: 2px;
  width: 100%;
  border-radius: 8px;
}
.toc-block-row:hover {
  background: var(--accent-soft);
}
.toc-block-row.active {
  background: var(--accent);
  box-shadow: var(--shadow-nav);
}
.toc-block-row.is-generating {
  background: color-mix(in srgb, var(--accent-soft, #fde8ee) 80%, transparent);
}
.toc-block-row.is-generating.active {
  background: color-mix(in srgb, var(--accent) 88%, #fff);
}
.toc-block {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  flex: 1 1 auto;
  min-width: 0;
  text-align: left;
  border: none;
  background: transparent;
  color: var(--muted);
  padding: 5px 4px 5px 8px;
  border-radius: 8px;
  cursor: pointer;
  font-size: 11px;
  line-height: 1.35;
}
.toc-block-row.is-generating .toc-block {
  color: var(--accent-hover, var(--accent));
  font-weight: 650;
}
.toc-gen-spin {
  flex: 0 0 auto;
  width: 12px;
  height: 12px;
  margin-top: 2px;
  border: 2px solid color-mix(in srgb, var(--accent) 28%, transparent);
  border-top-color: var(--accent);
  border-radius: 50%;
  animation: toc-gen-spin 0.7s linear infinite;
}
.toc-gen-badge {
  flex: 0 0 auto;
  margin-left: auto;
  padding: 0 5px;
  border-radius: 999px;
  font-size: 10px;
  font-weight: 700;
  line-height: 1.5;
  color: var(--accent-hover, var(--accent));
  background: color-mix(in srgb, var(--accent) 14%, transparent);
  white-space: nowrap;
}
@keyframes toc-gen-spin {
  to {
    transform: rotate(360deg);
  }
}
.toc-block-row:hover .toc-block,
.toc-block:hover {
  color: var(--text);
}
.toc-block-row.active .toc-block {
  color: #fff;
}
.toc-block-del {
  flex: 0 0 auto;
  align-self: center;
  border: none;
  background: transparent;
  color: inherit;
  opacity: 0.45;
  cursor: pointer;
  font-size: 10px;
  line-height: 1;
  padding: 4px 6px;
  margin-right: 2px;
  border-radius: 6px;
}
.toc-block-row:hover .toc-block-del {
  opacity: 0.85;
}
.toc-block-row.active .toc-block-del {
  color: #fff;
  opacity: 0.9;
}
.toc-block-del:hover:not(:disabled) {
  opacity: 1;
  background: color-mix(in srgb, #c0392b 22%, transparent);
  color: #c0392b;
}
.toc-block-row.active .toc-block-del:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.22);
  color: #fff;
}
.toc-block-del:disabled {
  opacity: 0.3;
  cursor: not-allowed;
}
.toc-block-idx {
  flex-shrink: 0;
  opacity: 0.7;
  font-variant-numeric: tabular-nums;
  min-width: 1.1em;
}
.toc-block-label {
  min-width: 0;
  overflow: hidden;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
}
.toc-empty {
  margin: 4px 0 4px 8px;
  font-size: 11px;
}
.toc-add {
  margin-top: 0;
  padding-top: 6px;
  flex-shrink: 0;
}
.toc-block-row.toc-variant .toc-block-label {
  font-weight: 500;
  opacity: 0.92;
}
.toc-block-row.toc-hint .toc-block-label {
  font-style: italic;
  opacity: 0.75;
}
.toc-block-idx.toc-var {
  font-size: 10px;
}
.branch-graph-slot {
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
  max-height: 48%;
  min-height: 0;
  overflow: hidden;
}
.branch-graph-toggle {
  border: none;
  background: transparent;
  color: var(--muted);
  font-size: 11px;
  font-weight: 600;
  cursor: pointer;
  text-align: left;
  padding: 2px 4px;
}
.branch-graph-toggle:hover {
  color: var(--accent);
}
.editor-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  padding: 12px 14px;
  background: var(--panel);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow);
}
.editor-toolbar {
  display: flex;
  align-items: center;
  gap: 12px;
  margin-bottom: 8px;
  flex-wrap: wrap;
}
.tip {
  font-size: 11px;
}
.editor-wrap {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  position: relative;
}
.editor-scroll {
  flex: 1;
  min-height: 0;
  overflow: auto;
  /* 不用 flex：否则子项撑满视口时 sticky 总结条容易失效 */
  display: block;
  overflow-anchor: none;
}
@media (max-width: 1500px) {
  .chapter-tree {
    width: 264px;
  }
  .trope-pick-slot {
    width: 280px;
  }
}
.continuous-chapter {
  padding: 8px 4px 28px;
  border-bottom: 1px solid color-mix(in srgb, var(--muted) 22%, transparent);
  scroll-margin-top: 8px;
}
.continuous-chapter:last-of-type {
  border-bottom: none;
  padding-bottom: 48px;
}
.continuous-chapter.is-focus .continuous-chapter-title {
  color: var(--accent-hover, var(--accent));
}
.continuous-chapter-title {
  margin: 0 0 12px;
  padding: 4px 2px 8px;
  font-size: 1.15rem;
  font-weight: 700;
  line-height: 1.35;
  color: var(--text);
  border-bottom: 1px dashed color-mix(in srgb, var(--muted) 28%, transparent);
}
.editor-jump-fabs {
  position: sticky;
  bottom: 12px;
  height: 0;
  z-index: 9;
  pointer-events: none;
}
.editor-jump-inner {
  position: absolute;
  right: 14px;
  bottom: 0;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.editor-jump-fab {
  pointer-events: auto;
  width: 32px;
  height: 32px;
  padding: 0;
  border: 1px solid color-mix(in srgb, var(--muted) 28%, transparent);
  border-radius: 999px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  background: color-mix(in srgb, var(--panel, #fff) 92%, transparent);
  color: var(--muted);
  box-shadow: var(--shadow-sm, 0 2px 8px rgba(0, 0, 0, 0.08));
  cursor: pointer;
  backdrop-filter: blur(6px);
}
.editor-jump-fab:hover {
  color: var(--accent-hover, var(--accent));
  border-color: color-mix(in srgb, var(--accent) 40%, transparent);
  background: var(--accent-soft, #fde8ee);
}
.editor-jump-fab:active {
  transform: translateY(1px);
}
.typo-ctrl {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 11px;
  margin-left: 8px;
}
.reading-bilingual-switch :deep(.capsule-switch) {
  font-size: 11px;
  font-weight: 500;
  gap: 6px;
}
.reading-bilingual-switch :deep(.capsule-switch-track) {
  width: 36px;
  height: 20px;
}
.reading-bilingual-switch :deep(.capsule-switch-track::after) {
  width: 14px;
  height: 14px;
  top: 3px;
  left: 3px;
}
.reading-bilingual-switch :deep(.capsule-switch-input:checked + .capsule-switch-track::after) {
  transform: translateX(16px);
}
.typo-select {
  width: auto;
  min-width: 88px;
  padding: 4px 8px;
  font-size: 12px;
}
.inline-box {
  position: absolute;
  top: 12px;
  left: 14px;
  right: 14px;
  display: flex;
  gap: 8px;
  padding: 8px;
  background: var(--panel);
  border-radius: var(--radius-pill);
  box-shadow: var(--shadow);
  z-index: 2;
}
.inline-box input {
  flex: 1;
  border-radius: var(--radius-pill);
}
.ghost-hint {
  margin-top: 6px;
  font-size: 12px;
}
.error { color: var(--error); }
</style>
