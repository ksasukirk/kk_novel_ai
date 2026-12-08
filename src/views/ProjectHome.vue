<!--
  作品首页：网格卡片 + 新建 +
  代码路径: kk_novel_ai/src/views/ProjectHome.vue
-->
<script setup>
import { computed, onActivated, onMounted, onUnmounted, reactive, ref, watch } from "vue";
import { appState, isKbProject } from "../stores/appState.js";
import * as project from "../services/projectClient.js";
import { loadSettings } from "../services/llmClient.js";
import { invoke } from "../services/tauri.js";
import { getDashboard } from "../services/storyClient.js";
import * as kb from "../services/kbClient.js";
import { appConfirm, appConfirmDelete } from "../services/confirmDialog.js";
import { createBackdropDismiss } from "../utils/backdropDismiss.js";
import { isMobileUx } from "../utils/platform.js";
import { useToastError } from "../services/toast.js";
import { isCancelledMsg, msgMatchesKey, t, UI_LOCALES } from "../i18n/index.js";
import { scanTropesFromRoot, scanTropesQueue, cancelTropeScan, isTropeScanBusy, tropeScanState } from "../services/tropeScan.js";
import {
  beginBulkRename,
  tickBulkRename,
  endBulkRename,
  requestBulkRenameAbort,
  bulkRenameState,
} from "../services/bulkRenameProgress.js";
import {
  importAutoSummaryEnabled,
  importNovelFile,
  persistImportAutoSummary,
} from "../services/novelImportFlow.js";
import { tropesScanConfirmText } from "../utils/usageEstimate.js";
import { ensureWorkCatalog, localSearchCatalog, novelsSearchAi } from "../services/novelSearch.js";
import { normalizeRoot } from "../utils/novelSearchScore.js";

const title = ref(t("project.untitled"));
const error = useToastError();
const stats = ref(null);
const goalInput = ref(2000);
const dash = ref(null);
const showCreate = ref(false);
const showImportNovel = ref(false);
const importNovelTitle = ref("");
const importNovelTranslate = ref(false);
const importNovelLocale = ref("zh-CN");
const importNovelAutoSummary = ref(true);
const importingNovel = ref(false);
const creating = ref(false);
const novelsDirHint = ref("");
const mobileUx = ref(isMobileUx());
const backupInput = ref(null);
/** path -> 正在 AI 生成书名 */
const titleBusy = reactive({});
/** path -> { status, summary_at, dirty } */
const summaryByPath = reactive({});
/** 多选模式 */
const selectMode = ref(false);
const selectedPaths = ref([]);
const bulkBusy = ref(false);
const createBackdrop = createBackdropDismiss(() => {
  showCreate.value = false;
});
const importNovelBackdrop = createBackdropDismiss(() => {
  showImportNovel.value = false;
});

const recentList = computed(() => {
  const list = (appState.settings && appState.settings.recent_projects) || [];
  return Array.isArray(list) ? list : [];
});

const searchQuery = ref("");
const searchHits = ref([]);
const searchBusy = ref(false);
const searchMode = ref("");
let searchDebounce = 0;
let searchSeq = 0;

const searching = computed(() => !!String(searchQuery.value || "").trim());

const visibleWorks = computed(() => {
  if (!searching.value) return recentList.value;
  const byPath = new Map();
  for (const item of recentList.value) {
    if (item && item.path) byPath.set(normalizeRoot(item.path), item);
  }
  return (searchHits.value || []).map((h) => {
    const root = h.root || "";
    const rec = byPath.get(normalizeRoot(root));
    return {
      path: rec ? rec.path : root,
      title: (rec && rec.title) || h.title || "",
      opened_at: rec ? rec.opened_at : "",
      reason: h.reason || "",
      matchFields: h.match_fields || h.matchFields || [],
    };
  });
});

const selectedCount = computed(() => selectedPaths.value.length);

const allSelected = computed(
  () => visibleWorks.value.length > 0 && selectedCount.value === visibleWorks.value.length
);

function isSelected(path) {
  return selectedPaths.value.includes(path);
}

function toggleSelectMode() {
  selectMode.value = !selectMode.value;
  if (!selectMode.value) selectedPaths.value = [];
}

function toggleSelect(path) {
  if (isSelected(path)) {
    selectedPaths.value = selectedPaths.value.filter((p) => p !== path);
  } else {
    selectedPaths.value = [...selectedPaths.value, path];
  }
}

function selectAllRecent() {
  selectedPaths.value = visibleWorks.value.map((item) => item.path).filter(Boolean);
}

function isInRecent(path) {
  const key = normalizeRoot(path);
  return recentList.value.some((item) => normalizeRoot(item.path) === key);
}

function matchFieldLabel(field) {
  const map = {
    title: t("project.searchMatchTitle"),
    tropes: t("project.searchMatchTropes"),
    outline: t("project.searchMatchOutline"),
    chapters: t("project.searchMatchChapters"),
    memory: t("project.searchMatchMemory"),
    genre: t("project.searchMatchGenre"),
    path: t("project.searchMatchPath"),
  };
  return map[field] || "";
}

function hitMatchLabels(item) {
  const fields = (item && item.matchFields) || [];
  return fields.map(matchFieldLabel).filter(Boolean);
}

function runLocalSearch() {
  const q = String(searchQuery.value || "").trim();
  if (!q) {
    searchHits.value = [];
    searchMode.value = "";
    return;
  }
  searchHits.value = localSearchCatalog(q);
  searchMode.value = "local";
}

async function warmupCatalog() {
  try {
    await ensureWorkCatalog(false);
    catalogState.sig = recentSignature();
    catalogState.at = Date.now();
    if (searching.value && searchMode.value !== "ai") runLocalSearch();
  } catch {
    /* 目录未就绪时本地搜空列表，不挡开页 */
  }
}

async function onAiSearch() {
  const q = String(searchQuery.value || "").trim();
  if (searchDebounce) {
    clearTimeout(searchDebounce);
    searchDebounce = 0;
  }
  if (searchBusy.value) {
    searchSeq += 1;
    searchBusy.value = false;
    return;
  }
  if (!q) return;
  const seq = ++searchSeq;
  searchBusy.value = true;
  try {
    await ensureWorkCatalog(false);
    if (seq !== searchSeq) return;
    runLocalSearch();
    const r = await novelsSearchAi(q);
    if (seq !== searchSeq) return;
    if (String(searchQuery.value || "").trim() !== q) return;
    const items = Array.isArray(r && r.items) ? r.items : [];
    searchHits.value = items;
    searchMode.value = "ai";
  } catch (e) {
    if (seq !== searchSeq) return;
    error.value = String(e.message || e);
    if (!searchHits.value.length) runLocalSearch();
  } finally {
    if (seq === searchSeq) searchBusy.value = false;
  }
}

function onSearchKeydown(ev) {
  if (ev.key === "Enter") {
    ev.preventDefault();
    void onAiSearch();
  }
}

function clearSearch() {
  searchSeq += 1;
  searchQuery.value = "";
  searchHits.value = [];
  searchMode.value = "";
  searchBusy.value = false;
}

function clearSelection() {
  selectedPaths.value = [];
}

function onCardClick(item) {
  if (selectMode.value) {
    toggleSelect(item.path);
    return;
  }
  openByPath(item.path, { goEditorNow: true });
}

function clearActiveProjectIfNeeded(paths) {
  if (!paths.includes(appState.projectRoot)) return;
  appState.projectRoot = "";
  appState.project = null;
  appState.chapterId = "";
  appState.chapterContent = "";
  dash.value = null;
  stats.value = null;
}

async function refreshNovelsHint() {
  try {
    const r = await project.novelsDirInfo();
    novelsDirHint.value = r.novels_dir || "";
  } catch {
    novelsDirHint.value = "";
  }
}

async function refreshSettings() {
  try {
    await loadSettings();
  } catch {
    /* ignore */
  }
}

async function openCreateDialog() {
  showCreate.value = true;
  await refreshNovelsHint();
}

function openImportNovelDialog() {
  importNovelTitle.value = "";
  importNovelTranslate.value = false;
  importNovelAutoSummary.value = importAutoSummaryEnabled();
  const loc = (appState.settings && appState.settings.ui_locale) || "zh-CN";
  importNovelLocale.value = loc === "en" || loc === "ja" ? loc : "zh-CN";
  showImportNovel.value = true;
}

async function onImportAutoSummaryChange() {
  try {
    await persistImportAutoSummary(importNovelAutoSummary.value);
  } catch {
    /* 勾选仍生效于本次导入 */
  }
}

async function onImportNovelConfirm() {
  error.value = "";
  importingNovel.value = true;
  try {
    const filePicked = await project.pickFile(t("project.importNovelPick"), [
      "txt",
      "md",
      "epub",
    ]);
    const filePath = String((filePicked && filePicked.path) || "");
    if (!filePath) return;
    try {
      await persistImportAutoSummary(importNovelAutoSummary.value);
    } catch {
      /* ignore */
    }
    const r = await importNovelFile(filePath, {
      title: importNovelTitle.value.trim(),
      translateTitles: importNovelTranslate.value,
      translateLocale: importNovelLocale.value,
      autoSummary: importNovelAutoSummary.value,
      openAfter: true,
    });
    await refreshSettings();
    showImportNovel.value = false;
    if (r && r.translate_attempted && r.translate_error) {
      error.value = t("project.importNovelTranslateWarn");
    } else if (!importNovelAutoSummary.value) {
      appState.statusMessage = t("project.importNovelOk");
    }
    await refreshSummaryStatus({ force: true });
  } catch (e) {
    if (isCancelledMsg(e && e.message ? e.message : e)) return;
    error.value = String(e.message || e);
  } finally {
    importingNovel.value = false;
  }
}

async function onCreateConfirm() {
  error.value = "";
  creating.value = true;
  try {
    await project.createProjectInNovels(title.value.trim() || t("project.untitled"));
    showCreate.value = false;
    appState.activeNav = "editor";
    if (appState.chapterId) await project.loadChapter(appState.chapterId);
    void refreshSettings();
    void refreshStats();
  } catch (e) {
    error.value = String(e.message || e);
  } finally {
    creating.value = false;
  }
}

/** 仍支持自选目录创建（高级） */
async function onCreateInPickedDir() {
  error.value = "";
  creating.value = true;
  try {
    const picked = await project.pickDirectory();
    await project.createProject(picked.path, title.value.trim() || t("project.untitled"));
    showCreate.value = false;
    appState.activeNav = "editor";
    if (appState.chapterId) await project.loadChapter(appState.chapterId);
    void refreshSettings();
    void refreshStats();
  } catch (e) {
    error.value = String(e.message || e);
  } finally {
    creating.value = false;
  }
}

async function refreshStats() {
  if (!appState.projectRoot) {
    stats.value = null;
    dash.value = null;
    return;
  }
  try {
    const r = await invoke("stats_get", { root: appState.projectRoot });
    stats.value = r.stats || null;
    if (stats.value && stats.value.goal_chars) goalInput.value = stats.value.goal_chars;
  } catch {
    stats.value = null;
  }
  try {
    dash.value = await getDashboard();
  } catch {
    dash.value = null;
  }
  try {
    await project.loadUsageSummary(appState.projectRoot);
  } catch {
    /* ignore */
  }
}

watch(() => appState.projectRoot, refreshStats, { immediate: true });
watch(
  () => recentSignature(),
  () => {
    const keep = new Set(recentList.value.map((item) => item.path));
    for (const k of Object.keys(summaryByPath)) {
      if (!keep.has(k)) delete summaryByPath[k];
    }
    scheduleSummaryRefresh();
    scheduleCatalogWarm();
  }
);
watch(() => appState.tropeRevision, () => {
  for (const k of Object.keys(summaryByPath)) delete summaryByPath[k];
  scheduleSummaryRefresh();
});
watch(searchQuery, () => {
  searchSeq += 1;
  searchBusy.value = false;
  searchMode.value = "local";
  if (searchDebounce) clearTimeout(searchDebounce);
  searchDebounce = setTimeout(() => {
    runLocalSearch();
  }, 150);
});
onMounted(async () => {
  await refreshSettings();
  try {
    const pruned = await project.pruneStaleRecentProjects();
    const n = Number((pruned && pruned.removed_count) || 0);
    if (n > 0) {
      appState.statusMessage = t("project.stalePruned", { n });
      await refreshSettings();
    }
  } catch {
    /* 清理失败不挡进页 */
  }
  scheduleSummaryRefresh();
  scheduleCatalogWarm(true);
});
onActivated(() => {
  void project.pruneStaleRecentProjects().then((pruned) => {
    const n = Number((pruned && pruned.removed_count) || 0);
    if (n > 0) {
      appState.statusMessage = t("project.stalePruned", { n });
      return refreshSettings();
    }
    return null;
  });
  scheduleSummaryRefresh();
  scheduleCatalogWarm();
});
onUnmounted(() => {
  if (searchDebounce) clearTimeout(searchDebounce);
  if (summaryTimer) clearTimeout(summaryTimer);
  if (catalogTimer) clearTimeout(catalogTimer);
});

function isActive(path) {
  return path && appState.projectRoot && path === appState.projectRoot;
}

// ---- 作品页重活调度 -------------------------------------------------------
// 以前进入作品页 / 最近列表变化 / 情节总结都会同步跑
// `trope_summary_status`（184 本，2~3s）和 `work_catalog_ensure`（~0.5s），
// 主线程被占满，切页和点开作品都会卡。现在：按需 + 缓存 + 分批 + 延迟到渲染之后。
const SUMMARY_TTL = 5 * 60 * 1000;
const SUMMARY_BATCH = 24;
const CATALOG_TTL = 5 * 60 * 1000;
const catalogState = { sig: "", at: 0 };
let summaryTimer = 0;
let summarySeq = 0;
let summaryBusy = false;
let catalogTimer = 0;

function recentSignature() {
  return recentList.value.map((item) => item.path).join("\n");
}

function scheduleSummaryRefresh({ force = false } = {}) {
  if (appState.activeNav !== "project") return;
  if (summaryTimer) clearTimeout(summaryTimer);
  summaryTimer = setTimeout(() => {
    summaryTimer = 0;
    void refreshSummaryStatus({ force });
  }, 150);
}

async function refreshSummaryStatus({ force = false } = {}) {
  if (appState.activeNav !== "project") return;
  if (summaryBusy) {
    // 用户动作触发的强制刷新优先：取消上一轮，避免读旧状态
    if (!force) return;
    summarySeq += 1;
    summaryBusy = false;
  }
  const now = Date.now();
  const roots = recentList.value.map((item) => item.path).filter(Boolean);
  const targets = force
    ? roots
    : roots.filter((p) => {
        const row = summaryByPath[p];
        return !row || !row.__at || now - row.__at > SUMMARY_TTL;
      });
  if (!targets.length) return;
  summaryBusy = true;
  const seq = ++summarySeq;
  try {
    for (let i = 0; i < targets.length; i += SUMMARY_BATCH) {
      if (seq !== summarySeq || appState.activeNav !== "project") return;
      const batch = targets.slice(i, i + SUMMARY_BATCH);
      const r = await project.listTropeSummaryStatus(batch);
      if (seq !== summarySeq) return;
      for (const row of (r && r.items) || []) {
        if (!row || !row.root) continue;
        summaryByPath[row.root] = { ...row, __at: Date.now() };
      }
      // 让出一帧，避免连续批次和渲染抢同一个线程
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
  } catch {
    /* 忽略：下次进页会重试 */
  } finally {
    if (seq === summarySeq) summaryBusy = false;
  }
}

function scheduleCatalogWarm(force = false) {
  if (appState.activeNav !== "project") return;
  if (catalogTimer) clearTimeout(catalogTimer);
  catalogTimer = setTimeout(() => {
    catalogTimer = 0;
    if (appState.activeNav !== "project") return;
    const sig = recentSignature();
    if (
      !force &&
      sig === catalogState.sig &&
      Date.now() - catalogState.at < CATALOG_TTL
    ) {
      return;
    }
    void warmupCatalog();
  }, 180);
}

function summaryStatus(path) {
  const row = summaryByPath[path];
  const s = row && row.status;
  if (s === "current" || s === "stale" || s === "none") return s;
  return "none";
}

function summaryLabel(path) {
  const s = summaryStatus(path);
  if (s === "current") return t("project.tropeSummaryOk");
  if (s === "stale") return t("project.tropeSummaryDirty");
  return t("project.tropeSummaryNone");
}

function summaryActionLabel(path) {
  return summaryStatus(path) === "current"
    ? t("project.tropeSummaryAgain")
    : t("project.tropeSummary");
}

function summaryActionHint(path) {
  return summaryStatus(path) === "current"
    ? t("project.tropeSummaryAgainHint")
    : t("project.tropeSummaryHint");
}

function isSummaryBusy(path) {
  return !!(tropeScanState.running && tropeScanState.root === path);
}

function isSummaryDisabled(path) {
  return !!(isTropeScanBusy() && !isSummaryBusy(path));
}

const pendingSummaryItems = computed(() =>
  recentList.value.filter((item) => {
    const s = summaryStatus(item.path);
    if (s === "stale") return true;
    if (s !== "none") return false;
    const row = summaryByPath[item.path];
    return !row || row.has_prose !== false;
  })
);

const rescanAllItems = computed(() =>
  recentList.value.filter((item) => {
    const row = summaryByPath[item.path];
    return !row || row.has_prose !== false;
  })
);

const summarizeAllLabel = computed(() => {
  if (tropeScanState.batchRunning) {
    return t("project.tropeSummaryAllBusy", {
      current: tropeScanState.batchIndex || 1,
      total: tropeScanState.batchTotal || pendingSummaryItems.value.length,
    });
  }
  const n = pendingSummaryItems.value.length;
  return n ? t("project.tropeSummaryAllN", { n }) : t("project.tropeSummaryAll");
});

const rescanAllLabel = computed(() => {
  const n = rescanAllItems.value.length;
  return n ? t("project.tropeSummaryAllAgainN", { n }) : t("project.tropeSummaryAllAgain");
});

async function onSummarizeTropes(item, ev) {
  if (ev) {
    ev.preventDefault();
    ev.stopPropagation();
  }
  if (!item || !item.path || isTropeScanBusy()) return;
  error.value = "";
  if (summaryStatus(item.path) === "current") {
    let msg = t("project.tropeSummaryAgainConfirm");
    try {
      const chars = Number(
        (summaryByPath[item.path] && summaryByPath[item.path].prose_chars) || 0
      );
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
      title: t("project.tropeSummaryAgain"),
      confirmText: t("common.start"),
      cancelText: t("common.cancel"),
    });
    if (!ok) return;
  }
  try {
    const r = await scanTropesFromRoot(item.path);
    if (!r) return;
    if (!r.cancelled && Number(r.scanned || 0) === 0) {
      error.value = t("project.tropeSummaryEmpty");
    }
    await refreshSummaryStatus({ force: true });
  } catch (e) {
    error.value = String(e.message || e);
  }
}

async function onSummarizeAllPending() {
  if (isTropeScanBusy()) return;
  error.value = "";
  await refreshSummaryStatus({ force: true });
  const items = pendingSummaryItems.value.map((it) => ({
    path: it.path,
    title: it.title || "",
  }));
  if (!items.length) {
    error.value = t("project.tropeSummaryAllNone");
    return;
  }
  let msg = t("project.tropeSummaryAllConfirm", { n: items.length });
  try {
    const books = items.map((it) => ({
      chars: Number((summaryByPath[it.path] && summaryByPath[it.path].prose_chars) || 0),
    }));
    const priced = tropesScanConfirmText({
      settings: appState.settings,
      books,
      n: items.length,
      variant: "all",
    });
    if (priced) msg = priced;
  } catch {
    /* 约算失败仍用模糊句 */
  }
  const ok = await appConfirm(msg, {
    title: t("project.tropeSummaryAll"),
    confirmText: t("common.start"),
    cancelText: t("common.cancel"),
  });
  if (!ok) return;
  try {
    const r = await scanTropesQueue(items);
    await refreshSummaryStatus({ force: true });
    if (!r) return;
    if (r.cancelled) {
      appState.statusMessage = t("project.tropeSummaryAllCancelled", {
        ok: r.ok,
        total: r.total,
      });
    } else {
      appState.statusMessage = t("project.tropeSummaryAllDone", {
        ok: r.ok,
        empty: r.empty,
        failed: r.failed,
      });
    }
  } catch (e) {
    error.value = String(e.message || e);
    await refreshSummaryStatus({ force: true });
  }
}

async function onRescanAll() {
  if (isTropeScanBusy()) return;
  error.value = "";
  await refreshSummaryStatus({ force: true });
  const items = rescanAllItems.value.map((it) => ({
    path: it.path,
    title: it.title || "",
  }));
  if (!items.length) {
    error.value = t("project.tropeSummaryAllAgainNone");
    return;
  }
  let msg = t("project.tropeSummaryAllAgainConfirm", { n: items.length });
  try {
    const books = items.map((it) => ({
      chars: Number((summaryByPath[it.path] && summaryByPath[it.path].prose_chars) || 0),
    }));
    const priced = tropesScanConfirmText({
      settings: appState.settings,
      books,
      n: items.length,
      variant: "allAgain",
    });
    if (priced) msg = priced;
  } catch {
    /* 约算失败仍用模糊句 */
  }
  const ok = await appConfirm(msg, {
    title: t("project.tropeSummaryAllAgain"),
    confirmText: t("common.start"),
    cancelText: t("common.cancel"),
  });
  if (!ok) return;
  try {
    const r = await scanTropesQueue(items);
    await refreshSummaryStatus({ force: true });
    if (!r) return;
    if (r.cancelled) {
      appState.statusMessage = t("project.tropeSummaryAllCancelled", {
        ok: r.ok,
        total: r.total,
      });
    } else {
      appState.statusMessage = t("project.tropeSummaryAllDone", {
        ok: r.ok,
        empty: r.empty,
        failed: r.failed,
      });
    }
  } catch (e) {
    error.value = String(e.message || e);
    await refreshSummaryStatus({ force: true });
  }
}

function shortPath(path) {
  if (!path) return "";
  const parts = path.replace(/\\/g, "/").split("/").filter(Boolean);
  if (parts.length <= 2) return parts.join("/") || path;
  return parts.slice(-2).join("/");
}

async function openByPath(path, opts = {}) {
  error.value = "";
  const goEditorNow = !!opts.goEditorNow;
  const prevNav = appState.activeNav;
  if (goEditorNow) {
    appState.activeNav = "editor";
  }
  try {
    const r = await project.openProject(path);
    if (r.project && isKbProject(r.project)) {
      // 知识库目录：交给知识库页，不占用写作导航
      await kb.openKnowledgeBase(path);
      appState.kbSubNav = "home";
      appState.activeNav = "knowledge";
      appState.statusMessage = t("project.switchedToKb");
      return;
    }
    appState.activeNav = "editor";
    // 这本刚被写过，回作品页时重新取它的总结状态
    delete summaryByPath[path];
    if (appState.chapterId) await project.loadChapter(appState.chapterId);
    void refreshSettings();
    void refreshStats();
  } catch (e) {
    error.value = String(e.message || e);
    if (goEditorNow) appState.activeNav = prevNav;
  }
}

async function onBrowseOpen() {
  error.value = "";
  try {
    const picked = await project.pickDirectory();
    await openByPath(picked.path);
  } catch (e) {
    error.value = String(e.message || e);
  }
}

/** 选父目录，检测并批量导入其下所有作品到最近列表 */
async function onImportDirectoryProjects() {
  error.value = "";
  try {
    const picked = await project.pickImportDirectory();
    const parent = picked && picked.path;
    if (!parent) throw new Error(t("project.noDirSelected"));
    appState.statusMessage = t("project.scanning", { path: parent });
    const r = await project.importProjectsFromDirectory(parent, { maxDepth: 2 });
    if (r.settings) appState.settings = r.settings;
    else await refreshSettings();
    const msg =
      r.message ||
      t("project.importedCount", {
        novels: r.imported_novels || 0,
        kb: r.imported_knowledge || 0,
      });
    appState.statusMessage = msg;
    if ((r.found || 0) === 0) {
      error.value = msg;
    } else if (Array.isArray(r.failed) && r.failed.length) {
      error.value = t("project.withFailed", { msg, n: r.failed.length });
    }
  } catch (e) {
    error.value = String(e.message || e);
  }
}

async function onForget(path, ev) {
  ev.stopPropagation();
  error.value = "";
  if (
    !(await appConfirmDelete(t("project.forgetQ"), {
      title: t("project.forgetTitle"),
    }))
  ) {
    return;
  }
  try {
    await project.forgetRecentProject(path);
    clearActiveProjectIfNeeded([path]);
    selectedPaths.value = selectedPaths.value.filter((p) => p !== path);
  } catch (e) {
    error.value = String(e.message || e);
  }
}

/** 取消进行中的批量 AI 重命名 */
function cancelBulkAiRename() {
  requestBulkRenameAbort();
}

/**
 * 批量 AI 生成书名并应用，同时重命名作品文件夹。
 * @param {string[]} paths
 * @param {{ confirmMsg?: string, confirmTitle?: string }} [opts]
 */
async function runBulkAiRename(paths, opts = {}) {
  const list = (paths || []).filter(Boolean);
  if (!list.length || bulkBusy.value) return;
  error.value = "";
  const ok = await appConfirm(
    opts.confirmMsg || t("project.bulkTitleQ", { n: list.length }),
    {
      title: opts.confirmTitle || t("project.bulkTitleTitle"),
      confirmText: t("common.start"),
      cancelText: t("common.cancel"),
    }
  );
  if (!ok) return;
  bulkBusy.value = true;
  beginBulkRename(list.length);
  let okN = 0;
  let renamedN = 0;
  const failed = [];
  try {
    const total = list.length;
    for (let i = 0; i < list.length; i += 1) {
      if (bulkRenameState.abort) break;
      const path = list[i];
      const item = recentList.value.find((x) => x.path === path);
      const label = (item && item.title) || shortPath(path);
      titleBusy[path] = true;
      tickBulkRename(i + 1, total, label);
      appState.statusMessage = t("project.bulkTitleProgress", {
        i: i + 1,
        total,
        name: label,
      });
      try {
        const r = await project.suggestBookTitle(path);
        const next = (r && r.title) || "";
        if (!next) throw new Error(t("project.noTitleGenerated"));
        const applied = await project.applyBookTitle(path, next, { renameFolder: true });
        okN += 1;
        if (applied && applied.folder_renamed) renamedN += 1;
        const newRoot = (applied && applied.root) || path;
        if (normalizeRoot(newRoot) !== normalizeRoot(path)) {
          selectedPaths.value = selectedPaths.value.map((p) =>
            normalizeRoot(p) === normalizeRoot(path) ? newRoot : p
          );
          // 后续批量列表若还含旧路径则替换，避免再打开已搬走目录
          list[i] = newRoot;
          for (let j = i + 1; j < list.length; j += 1) {
            if (normalizeRoot(list[j]) === normalizeRoot(path)) list[j] = newRoot;
          }
        }
      } catch (e) {
        failed.push(`${label}: ${e.message || e}`);
      } finally {
        titleBusy[path] = false;
      }
    }
    try {
      await project.pruneStaleRecentProjects();
    } catch {
      /* ignore */
    }
    await refreshSettings();
    const parts = [t("project.bulkTitleResult", { n: okN })];
    if (renamedN) parts.push(t("project.bulkTitleFolders", { n: renamedN }));
    if (bulkRenameState.abort) parts.push(t("project.bulkTitleCancelled"));
    if (failed.length) parts.push(t("project.failTail", { n: failed.length }));
    appState.statusMessage = parts.join("");
    if (failed.length) error.value = failed.slice(0, 5).join("\n");
  } finally {
    endBulkRename();
    bulkBusy.value = false;
  }
}

/** 多选：批量 AI 重命名（含文件夹） */
async function onBulkSuggestTitles() {
  await runBulkAiRename(selectedPaths.value.slice());
}

/** 一键：最近列表全部作品 AI 重命名（含文件夹） */
async function onAiRenameAll() {
  const paths = recentList.value.map((item) => item.path).filter(Boolean);
  if (!paths.length || bulkBusy.value) return;
  await runBulkAiRename(paths, {
    confirmMsg: t("project.aiRenameAllQ", { n: paths.length }),
    confirmTitle: t("project.aiRenameAllTitle"),
  });
}

/** 批量从最近列表移除 */
async function onBulkForget() {
  const paths = selectedPaths.value.slice();
  if (!paths.length || bulkBusy.value) return;
  error.value = "";
  if (
    !(await appConfirmDelete(t("project.bulkForgetQ", { n: paths.length }), {
      title: t("project.bulkForgetTitle"),
      confirmText: t("project.remove"),
    }))
  ) {
    return;
  }
  bulkBusy.value = true;
  try {
    for (const path of paths) {
      await project.forgetRecentProject(path);
    }
    clearActiveProjectIfNeeded(paths);
    selectedPaths.value = [];
    appState.statusMessage = t("project.bulkForgetDone", { n: paths.length });
  } catch (e) {
    error.value = String(e.message || e);
  } finally {
    bulkBusy.value = false;
  }
}

/** 批量彻底删除作品目录 */
async function onBulkPurge() {
  const paths = selectedPaths.value.slice();
  if (!paths.length || bulkBusy.value) return;
  error.value = "";
  if (
    !(await appConfirmDelete(t("project.bulkPurgeQ", { n: paths.length }), {
      title: t("project.bulkPurgeTitle"),
      confirmText: t("project.purge"),
    }))
  ) {
    return;
  }
  bulkBusy.value = true;
  let purged = 0;
  const failed = [];
  try {
    for (const path of paths) {
      try {
        const r = await project.deleteProject(path, { purge: true });
        if (r && r.purged) purged += 1;
      } catch (e) {
        const item = recentList.value.find((x) => x.path === path);
        failed.push(`${item && item.title ? item.title : shortPath(path)}: ${e.message || e}`);
      }
    }
    clearActiveProjectIfNeeded(paths);
    await refreshSettings();
    selectedPaths.value = selectedPaths.value.filter((p) => !paths.includes(p));
    const tail = failed.length ? t("project.failTail", { n: failed.length }) : "";
    appState.statusMessage = `${t("project.bulkPurgeDone", { n: purged })}${tail}`;
    if (failed.length) error.value = failed.slice(0, 5).join("\n");
  } finally {
    bulkBusy.value = false;
  }
}

function emptyContentMsg() {
  return t("project.emptyContent");
}

/** 空内容作品：提示是否彻底删除 */
async function offerPurgeEmptyProject(item, path) {
  const name = (item && item.title) || t("project.untitled");
  const purge = await appConfirmDelete(t("project.emptyPurgeQ", { name }), {
    title: t("project.emptyWorkTitle"),
    confirmText: t("project.purge"),
  });
  if (!purge) {
    error.value = emptyContentMsg();
    return;
  }
  await project.deleteProject(path, { purge: true });
  clearActiveProjectIfNeeded([path]);
  selectedPaths.value = selectedPaths.value.filter((p) => p !== path);
  await refreshSettings();
  appState.statusMessage = t("project.emptyPurged", { name });
}

/** AI 根据内容生成书名，确认后写入 */
async function onSuggestTitle(item, ev) {
  ev.stopPropagation();
  const path = item && item.path;
  if (!path || titleBusy[path]) return;
  error.value = "";
  titleBusy[path] = true;
  try {
    const check = await project.getContentSubstance(path);
    if (check && check.is_empty) {
      await offerPurgeEmptyProject(item, path);
      return;
    }
    const r = await project.suggestBookTitle(path);
    const next = (r && r.title) || "";
    if (!next) throw new Error(t("project.noTitleGenerated"));
    const prev = (r && r.previous_title) || item.title || t("project.untitled");
    const choice = await appConfirm(t("project.suggestTitleQ", { next, prev }), {
      title: t("project.suggestTitleTitle"),
      confirmText: t("project.apply"),
      cancelText: t("project.decline"),
      extraText: t("project.applyAndRename"),
    });
    if (!choice) return;
    const renameFolder = choice === "extra";
    const applied = await project.applyBookTitle(path, next, { renameFolder });
    await refreshSettings();
    if (renameFolder && applied && applied.folder_renamed) {
      const folder = applied.folder_name || next;
      selectedPaths.value = selectedPaths.value.map((p) => (p === path ? applied.root : p));
      appState.statusMessage = t("project.titleRenamedFolder", { folder });
    } else if (renameFolder && applied && !applied.folder_renamed) {
      appState.statusMessage = t("project.titleFolderSame", {
        folder: applied.folder_name || next,
      });
    } else {
      appState.statusMessage = t("project.titleUpdated", { title: next });
    }
  } catch (e) {
    const msg = String(e.message || e);
    if (
      msgMatchesKey(msg, "project.emptyContent") ||
      /内容太少|Too little content|少なすぎ/.test(msg)
    ) {
      await offerPurgeEmptyProject(item, path);
      return;
    }
    error.value = msg;
  } finally {
    titleBusy[path] = false;
  }
}

async function onSaveGoal() {
  if (!appState.projectRoot) return;
  try {
    await invoke("stats_set_goal", {
      root: appState.projectRoot,
      goalChars: Number(goalInput.value) || 2000,
    });
    await refreshStats();
  } catch (e) {
    error.value = String(e.message || e);
  }
}

async function onExportTxt() {
  error.value = "";
  if (!appState.projectRoot) {
    error.value = t("project.needProject");
    return;
  }
  try {
    const picked = await project.pickDirectory();
    const stem = String((appState.project && appState.project.title) || "novel")
      .replace(/[<>:"/\\|?*\u0000-\u001f]/g, "_")
      .trim() || "novel";
    const out = `${picked.path}\\${stem}.txt`;
    await project.exportTxt(out);
    appState.statusMessage = t("project.exported", { label: "TXT", path: out });
  } catch (e) {
    error.value = String(e.message || e);
  }
}

async function onExportPdf() {
  error.value = "";
  if (!appState.projectRoot) {
    error.value = t("project.needProject");
    return;
  }
  try {
    const picked = await project.pickDirectory();
    const stem = String((appState.project && appState.project.title) || "novel")
      .replace(/[<>:"/\\|?*\u0000-\u001f]/g, "_")
      .trim() || "novel";
    const out = `${picked.path}\\${stem}.pdf`;
    await project.exportPdf(out);
    appState.statusMessage = t("project.exported", { label: "PDF", path: out });
  } catch (e) {
    error.value = String(e.message || e);
  }
}

async function onExportEpub() {
  error.value = "";
  if (!appState.projectRoot) {
    error.value = t("project.needProject");
    return;
  }
  try {
    const picked = await project.pickDirectory();
    const stem = String((appState.project && appState.project.title) || "novel")
      .replace(/[<>:"/\\|?*\u0000-\u001f]/g, "_")
      .trim() || "novel";
    const out = `${picked.path}\\${stem}.epub`;
    await project.exportEpub(out);
    appState.statusMessage = t("project.exported", { label: "EPUB", path: out });
  } catch (e) {
    error.value = String(e.message || e);
  }
}

async function onExportBackup() {
  error.value = "";
  if (!appState.projectRoot) {
    error.value = t("project.needProject");
    return;
  }
  try {
    const r = await project.exportProjectBackup(appState.projectRoot);
    const file = await project.readExportFileBase64(r.path);
    project.downloadBase64File(file.filename || r.filename, file.base64, "application/zip");
    appState.statusMessage = t("project.exportedBackup", {
      name: file.filename || r.filename,
    });
  } catch (e) {
    error.value = String(e.message || e);
  }
}

async function onImportBackupPick() {
  if (backupInput.value) backupInput.value.click();
}

async function onImportBackupFile(ev) {
  error.value = "";
  const file = ev.target && ev.target.files && ev.target.files[0];
  if (ev.target) ev.target.value = "";
  if (!file) return;
  try {
    const b64 = await project.fileToBase64(file);
    const r = await project.importProjectBackupBase64(b64, null);
    appState.activeNav = "editor";
    if (appState.chapterId) await project.loadChapter(appState.chapterId);
    void refreshSettings();
    void refreshStats();
    appState.statusMessage = t("project.importedBackup", {
      title: (r.project && r.project.title) || t("nav.project"),
    });
  } catch (e) {
    error.value = String(e.message || e);
  }
}

const todayKey = computed(() => {
  const d = new Date();
  const m = `${d.getMonth() + 1}`.padStart(2, "0");
  const day = `${d.getDate()}`.padStart(2, "0");
  return `${d.getFullYear()}-${m}-${day}`;
});

const todayChars = computed(() => {
  if (!stats.value || !stats.value.daily) return 0;
  return stats.value.daily[todayKey.value] || 0;
});

const goal = computed(() => (stats.value && stats.value.goal_chars) || goalInput.value || 2000);

const progressPct = computed(() => {
  const g = goal.value || 1;
  return Math.min(100, Math.round((todayChars.value / g) * 100));
});

const heatDays = computed(() => {
  const daily = (stats.value && stats.value.daily) || {};
  const out = [];
  const now = new Date();
  for (let i = 83; i >= 0; i--) {
    const d = new Date(now);
    d.setDate(now.getDate() - i);
    const key = `${d.getFullYear()}-${`${d.getMonth() + 1}`.padStart(2, "0")}-${`${d.getDate()}`.padStart(2, "0")}`;
    const n = daily[key] || 0;
    let level = 0;
    if (n > 0) level = 1;
    if (n >= 500) level = 2;
    if (n >= 1500) level = 3;
    if (n >= 3000) level = 4;
    out.push({ key, n, level });
  }
  return out;
});

function heatCellTitle(d) {
  return t("project.heatCell", { date: d.key, n: d.n });
}
</script>

<template>
  <section class="panel">
    <div class="page-head">
      <div>
        <h1 class="panel-heading">{{ $t("project.title") }}</h1>
        <p class="muted">{{ $t("project.intro") }}</p>
      </div>
      <div class="head-actions">
        <button
          v-if="!mobileUx"
          type="button"
          class="app-btn"
          @click="onBrowseOpen"
        >
          {{ $t("project.openOther") }}
        </button>
        <button
          v-if="!mobileUx"
          type="button"
          class="app-btn"
          :title="$t('project.importDirHint')"
          @click="onImportDirectoryProjects"
        >
          {{ $t("project.importDir") }}
        </button>
        <button
          v-if="!mobileUx"
          type="button"
          class="app-btn"
          :title="$t('project.importNovelHint')"
          @click="openImportNovelDialog"
        >
          {{ $t("project.importNovel") }}
        </button>
        <button type="button" class="app-btn" @click="onImportBackupPick">{{ $t("project.importBackup") }}</button>
        <button
          type="button"
          class="app-btn"
          :disabled="!appState.projectRoot"
          @click="onExportBackup"
        >
          {{ $t("project.exportBackup") }}
        </button>
        <button
          v-if="!mobileUx"
          type="button"
          class="app-btn"
          @click="appState.activeNav = 'knowledge'"
        >
          {{ $t("project.gotoKb") }}
        </button>
        <button
          v-if="!mobileUx"
          type="button"
          class="app-btn"
          :disabled="!appState.projectRoot"
          @click="onExportTxt"
        >
          {{ $t("project.exportTxt") }}
        </button>
        <button
          v-if="!mobileUx"
          type="button"
          class="app-btn"
          :disabled="!appState.projectRoot"
          @click="onExportPdf"
        >
          {{ $t("project.exportPdf") }}
        </button>
        <button
          v-if="!mobileUx"
          type="button"
          class="app-btn"
          :disabled="!appState.projectRoot"
          @click="onExportEpub"
        >
          {{ $t("project.exportEpub") }}
        </button>
        <input
          ref="backupInput"
          type="file"
          accept=".zip,application/zip"
          class="hidden-file"
          @change="onImportBackupFile"
        />
      </div>
    </div>

    <div class="search-row">
      <input
        v-model="searchQuery"
        type="search"
        class="search-input"
        :placeholder="$t('project.searchPlaceholder')"
        :aria-label="$t('project.searchPlaceholder')"
        @keydown="onSearchKeydown"
      />
      <button
        type="button"
        class="app-btn"
        :class="{ 'app-btn-primary': searchBusy || searchMode === 'ai' }"
        :disabled="!searchQuery.trim() && !searchBusy"
        @click="onAiSearch"
      >
        {{ searchBusy ? $t("project.searchCancel") : (mobileUx ? $t("project.searchAiShort") : $t("project.searchAi")) }}
      </button>
      <button
        type="button"
        class="app-btn"
        :disabled="!searchQuery && !searchHits.length"
        @click="clearSearch"
      >
        {{ $t("project.searchClear") }}
      </button>
      <span v-if="searching" class="search-count muted">
        {{
          searchBusy
            ? $t("project.searching")
            : $t("project.searchHits", { n: visibleWorks.length })
        }}
      </span>
    </div>

    <div v-if="recentList.length" class="select-bar">
      <button
        type="button"
        class="app-btn"
        :class="{ 'app-btn-primary': selectMode }"
        @click="toggleSelectMode"
      >
        {{ selectMode ? $t("project.doneSelect") : $t("project.multiSelect") }}
      </button>
      <button
        type="button"
        class="app-btn"
        :disabled="isTropeScanBusy() || (!tropeScanState.batchRunning && !pendingSummaryItems.length)"
        :title="$t('project.tropeSummaryAllHint')"
        @click="onSummarizeAllPending"
      >
        {{ summarizeAllLabel }}
      </button>
      <button
        type="button"
        class="app-btn"
        :disabled="isTropeScanBusy() || !rescanAllItems.length"
        :title="$t('project.tropeSummaryAllAgainHint')"
        @click="onRescanAll"
      >
        {{ rescanAllLabel }}
      </button>
      <button
        type="button"
        class="app-btn"
        :disabled="bulkBusy || !recentList.length"
        :title="$t('project.aiRenameAllHint')"
        @click="onAiRenameAll"
      >
        {{ bulkBusy ? $t("common.processing") : $t("project.aiRenameAll") }}
      </button>
      <button
        v-if="tropeScanState.batchRunning"
        type="button"
        class="app-btn"
        @click="cancelTropeScan"
      >
        {{ $t("common.cancel") }}
      </button>
      <button
        v-if="bulkBusy"
        type="button"
        class="app-btn"
        @click="cancelBulkAiRename"
      >
        {{ $t("common.cancel") }}
      </button>
      <template v-if="selectMode">
        <span class="select-hint muted">
          {{ $t("project.selectedCount", { n: selectedCount, total: visibleWorks.length }) }}
        </span>
        <button
          type="button"
          class="app-btn"
          :disabled="bulkBusy || !visibleWorks.length"
          @click="allSelected ? clearSelection() : selectAllRecent()"
        >
          {{ allSelected ? $t("project.deselectAll") : $t("project.selectAll") }}
        </button>
        <button
          type="button"
          class="app-btn"
          :disabled="bulkBusy || selectedCount < 1"
          @click="onBulkSuggestTitles"
        >
          {{ bulkBusy ? $t("common.processing") : $t("project.aiTitle") }}
        </button>
        <button
          type="button"
          class="app-btn"
          :disabled="bulkBusy || selectedCount < 1"
          @click="onBulkForget"
        >
          {{ $t("project.removeFromList") }}
        </button>
        <button
          type="button"
          class="app-btn app-btn-danger"
          :disabled="bulkBusy || selectedCount < 1"
          @click="onBulkPurge"
        >
          {{ $t("project.purge") }}
        </button>
      </template>
    </div>

    <div class="work-grid">
      <button type="button" class="work-bar work-bar-add" @click="openCreateDialog">
        <span class="plus" aria-hidden="true">+</span>
        <span class="add-label">{{ $t("project.newWork") }}</span>
      </button>

      <button
        v-for="item in visibleWorks"
        :key="item.path"
        type="button"
        class="work-bar"
        :class="{
          active: isActive(item.path),
          selected: selectMode && isSelected(item.path),
          'has-reason': !!(item.reason || (item.matchFields && item.matchFields.length)),
        }"
        :title="item.path"
        @click="onCardClick(item)"
      >
        <span
          v-if="selectMode"
          class="bar-check"
          :class="{ on: isSelected(item.path) }"
          aria-hidden="true"
        />
        <div class="bar-body">
          <div class="bar-head">
            <span class="row-badge">{{ $t("project.novel") }}</span>
            <span
              class="row-summary-tag"
              :class="'is-' + summaryStatus(item.path)"
            >{{ summaryLabel(item.path) }}</span>
            <span v-if="isActive(item.path)" class="row-active-tag">{{ $t("project.current") }}</span>
            <div v-if="!selectMode" class="row-actions" @click.stop>
              <span
                class="card-ai-title card-trope-summary"
                :class="{
                  busy: isSummaryBusy(item.path),
                  disabled: isSummaryDisabled(item.path),
                }"
                :title="summaryActionHint(item.path)"
                @click="onSummarizeTropes(item, $event)"
              >{{ isSummaryBusy(item.path) ? "…" : summaryActionLabel(item.path) }}</span>
              <span
                class="card-ai-title"
                :class="{ busy: titleBusy[item.path] }"
                :title="$t('project.aiTitleHint')"
                @click="onSuggestTitle(item, $event)"
              >{{ titleBusy[item.path] ? "…" : "AI" }}</span>
              <span
                v-if="isInRecent(item.path)"
                class="card-forget"
                :title="$t('project.removeFromList')"
                @click="onForget(item.path, $event)"
              >×</span>
            </div>
          </div>
          <span class="row-title">{{ item.title || $t("project.untitled") }}</span>
          <span
            v-if="item.reason"
            class="row-reason muted"
          >{{ item.reason }}</span>
          <span
            v-else-if="hitMatchLabels(item).length"
            class="row-reason muted"
          >{{ hitMatchLabels(item).join(" · ") }}</span>
          <span class="row-path muted">{{ shortPath(item.path) }}</span>
        </div>
      </button>
    </div>
    <p
      v-if="searching && !searchBusy && !visibleWorks.length"
      class="search-empty muted"
    >
      {{ $t("project.searchEmpty") }}
    </p>

    <div
      v-if="showCreate"
      class="create-mask"
      @mousedown="createBackdrop.onMouseDown"
      @click="createBackdrop.onClick"
    >
      <div class="create-dialog">
        <h2>{{ $t("project.newWork") }}</h2>
        <p class="muted">
          {{ $t("project.createHintBefore") }}
          <code>novels</code>
          {{ $t("project.createHintAfter") }}
        </p>
        <p v-if="novelsDirHint" class="muted novels-hint" :title="novelsDirHint">
          {{ $t("project.currentPath", { path: novelsDirHint }) }}
        </p>
        <div class="field">
          <label class="field-label">{{ $t("project.bookTitle") }}</label>
          <input v-model="title" type="text" :placeholder="$t('project.bookTitlePh')" @keydown.enter.prevent="onCreateConfirm" />
        </div>
        <div class="dialog-actions">
          <button type="button" class="app-btn" @click="showCreate = false">{{ $t("common.cancel") }}</button>
          <button
            type="button"
            class="app-btn"
            :disabled="creating"
            :title="$t('project.pickDirHint')"
            @click="onCreateInPickedDir"
          >
            {{ $t("project.pickDir") }}
          </button>
          <button
            type="button"
            class="app-btn app-btn-primary"
            :disabled="creating"
            @click="onCreateConfirm"
          >
            {{ creating ? $t("project.creating") : $t("common.create") }}
          </button>
        </div>
      </div>
    </div>

    <div
      v-if="showImportNovel"
      class="create-mask"
      @mousedown="importNovelBackdrop.onMouseDown"
      @click="importNovelBackdrop.onClick"
    >
      <div class="create-dialog">
        <h2>{{ $t("project.importNovelTitle") }}</h2>
        <p class="muted">{{ $t("project.importNovelHint") }}</p>
        <div class="field">
          <label class="field-label">{{ $t("project.importNovelBookTitle") }}</label>
          <input
            v-model="importNovelTitle"
            type="text"
            :placeholder="$t('project.bookTitlePh')"
            @keydown.enter.prevent="onImportNovelConfirm"
          />
        </div>
        <label class="check-row">
          <input v-model="importNovelTranslate" type="checkbox" />
          {{ $t("project.importNovelTranslate") }}
        </label>
        <div v-if="importNovelTranslate" class="field">
          <label class="field-label">{{ $t("project.importNovelLocale") }}</label>
          <select v-model="importNovelLocale">
            <option v-for="loc in UI_LOCALES" :key="'imp-' + loc.id" :value="loc.id">{{ loc.native }}</option>
          </select>
        </div>
        <label class="check-row">
          <input
            v-model="importNovelAutoSummary"
            type="checkbox"
            @change="onImportAutoSummaryChange"
          />
          {{ $t("project.importNovelAutoSummary") }}
        </label>
        <p class="muted">{{ $t("project.importNovelDropHint") }}</p>
        <div class="dialog-actions">
          <button type="button" class="app-btn" @click="showImportNovel = false">{{ $t("common.cancel") }}</button>
          <button
            type="button"
            class="app-btn app-btn-primary"
            :disabled="importingNovel"
            @click="onImportNovelConfirm"
          >
            {{ importingNovel ? $t("project.importingNovel") : $t("project.importNovelPick") }}
          </button>
        </div>
      </div>
    </div>

    <div v-if="appState.projectRoot && dash" class="stats-block">
      <h2 class="sub-head">{{ $t("project.dashTitle") }}</h2>
      <p class="muted">
        {{
          $t("project.dashLine", {
            time: dash.current_story_time || $t("common.none"),
            promises: dash.open_promises ?? 0,
            canon: dash.locked_canon ?? 0,
            edges: dash.edge_count ?? 0,
            events: dash.event_count ?? 0,
          })
        }}
      </p>
      <p v-if="dash.main_arc" class="muted">
        {{
          $t("project.mainArc", {
            title: dash.main_arc.title,
            status: dash.main_arc.status,
            note: dash.main_arc.progress_note || $t("project.noProgressNote"),
          })
        }}
      </p>
      <ul v-if="dash.active_arcs && dash.active_arcs.length" class="arc-list">
        <li v-for="a in dash.active_arcs" :key="a.id">
          [{{ a.kind }}] {{ a.title }} · {{ a.status }}
        </li>
      </ul>
      <button type="button" class="app-btn" @click="appState.activeNav = 'story'">{{ $t("project.openStory") }}</button>
    </div>

    <div v-if="appState.projectRoot" class="stats-block">
      <h2 class="sub-head">{{ $t("project.statsTitle") }}</h2>
      <p v-if="appState.usageSummary && appState.usageSummary.global" class="muted">
        {{
          $t("project.tokenGlobal", {
            tokens:
              appState.usageSummary.global.total_tokens ||
              (appState.usageSummary.global.prompt_tokens || 0) +
                (appState.usageSummary.global.completion_tokens || 0),
            cost: Number(appState.usageSummary.global.cost_cny || 0).toFixed(4),
          })
        }}
        <span v-if="appState.usageSummary.project">
          {{
            $t("project.tokenProject", {
              tokens:
                (appState.usageSummary.project.prompt_tokens || 0) +
                (appState.usageSummary.project.completion_tokens || 0),
            })
          }}
        </span>
      </p>
      <p class="muted">{{ $t("project.todayGoal", { today: todayChars, goal, pct: progressPct }) }}</p>
      <div class="bar">
        <div class="bar-fill" :style="{ width: progressPct + '%' }" />
      </div>
      <div class="goal-row">
        <input v-model.number="goalInput" type="number" min="100" step="100" />
        <button type="button" class="app-btn" @click="onSaveGoal">{{ $t("project.saveGoal") }}</button>
        <button type="button" class="app-btn" @click="refreshStats">{{ $t("project.refreshStats") }}</button>
      </div>
      <div class="heat" :title="$t('project.heatTitle')">
        <div
          v-for="d in heatDays"
          :key="d.key"
          class="heat-cell"
          :class="'lv' + d.level"
          :title="heatCellTitle(d)"
        />
      </div>
    </div>

  </section>
</template>

<style scoped>
.panel {
  min-height: calc(100% - 8px);
}
.page-head {
  display: flex;
  flex-wrap: wrap;
  gap: 12px;
  align-items: flex-start;
  justify-content: space-between;
  margin-bottom: 16px;
}
.head-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.search-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  margin-bottom: 12px;
}
.search-input {
  flex: 1 1 220px;
  min-width: 160px;
}
.search-count {
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.search-empty {
  margin: 8px 2px 16px;
  font-size: 13px;
}
.select-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  margin-bottom: 12px;
}
.select-hint {
  font-size: 12px;
}
.hidden-file {
  display: none;
}
.work-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
  gap: 10px;
}
.work-bar {
  min-height: 72px;
  padding: 10px 12px;
  border: none;
  border-radius: var(--radius-md);
  background: var(--surface-solid);
  box-shadow: var(--shadow-sm);
  text-align: left;
  cursor: pointer;
  display: flex;
  flex-direction: row;
  align-items: stretch;
  gap: 8px;
  color: var(--text);
  overflow: hidden;
  transition: box-shadow 0.15s ease, background 0.15s ease, transform 0.15s ease;
}
.work-bar.has-reason {
  min-height: 88px;
}
.work-bar.selected {
  box-shadow: 0 0 0 2px var(--accent), var(--shadow-sm);
  background: var(--accent-soft);
}
.bar-check {
  flex-shrink: 0;
  width: 18px;
  height: 18px;
  margin-top: 2px;
  border-radius: 4px;
  border: 1.5px solid color-mix(in srgb, var(--muted) 55%, transparent);
  background: var(--panel);
  position: relative;
}
.bar-check.on {
  border-color: var(--accent);
  background: var(--accent);
}
.bar-check.on::after {
  content: "";
  position: absolute;
  left: 5px;
  top: 2px;
  width: 5px;
  height: 9px;
  border: solid #fff;
  border-width: 0 2px 2px 0;
  transform: rotate(45deg);
}
.work-bar:hover {
  transform: translateY(-1px);
  box-shadow: var(--shadow);
  background: var(--accent-soft);
}
.work-bar.active {
  box-shadow: 0 0 0 2px var(--accent), var(--shadow-sm);
}
.work-bar-add {
  flex-direction: row;
  align-items: center;
  justify-content: center;
  gap: 8px;
  background: var(--panel-2);
  border: 1.5px dashed color-mix(in srgb, var(--accent) 45%, transparent);
  box-shadow: none;
}
.work-bar-add:hover {
  background: var(--accent-soft);
  border-style: solid;
  transform: none;
}
.bar-body {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
  flex: 1;
}
.bar-head {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  flex-shrink: 0;
}
.plus {
  font-size: 22px;
  font-weight: 300;
  line-height: 1;
  color: var(--accent-hover);
}
.add-label {
  font-size: 13px;
  font-weight: 650;
  color: var(--muted);
}
.row-badge {
  flex-shrink: 0;
  font-size: 10px;
  font-weight: 700;
  color: var(--accent-hover);
  background: var(--accent-soft);
  border-radius: 999px;
  padding: 1px 7px;
}
.row-summary-tag {
  flex-shrink: 0;
  font-size: 10px;
  font-weight: 700;
  border-radius: 999px;
  padding: 1px 7px;
}
.row-summary-tag.is-none {
  color: var(--muted);
  background: rgba(128, 128, 128, 0.12);
}
.row-summary-tag.is-current {
  color: var(--accent-hover);
  background: var(--accent-soft);
}
.row-summary-tag.is-stale {
  color: var(--error);
  background: rgba(180, 60, 80, 0.12);
}
.row-title {
  flex-shrink: 0;
  font-size: 14px;
  font-weight: 750;
  line-height: 1.25;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.row-path {
  flex-shrink: 0;
  font-size: 11px;
  line-height: 1.3;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.row-reason {
  font-size: 11px;
  line-height: 1.3;
  overflow: hidden;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
}
.row-active-tag {
  flex-shrink: 0;
  font-size: 10px;
  font-weight: 700;
  color: var(--accent-hover);
}
.row-actions {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  flex-shrink: 0;
  margin-left: auto;
}
.card-ai-title {
  min-width: 22px;
  height: 22px;
  padding: 0 5px;
  border-radius: 999px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--accent-hover);
  font-size: 11px;
  font-weight: 750;
  letter-spacing: 0.02em;
  line-height: 1;
}
.card-ai-title:hover {
  background: var(--accent-soft);
}
.card-ai-title.busy {
  opacity: 0.65;
  pointer-events: none;
}
.card-ai-title.disabled {
  opacity: 0.4;
  pointer-events: none;
}
.card-trope-summary {
  min-width: 36px;
  white-space: nowrap;
}
.card-forget {
  width: 22px;
  height: 22px;
  border-radius: 999px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--muted);
  font-size: 16px;
  line-height: 1;
}
.card-forget:hover {
  background: rgba(0, 0, 0, 0.06);
  color: var(--error);
}
.create-mask {
  position: fixed;
  inset: 0;
  z-index: 80;
  background: rgba(20, 16, 24, 0.4);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 20px;
}
.create-dialog {
  width: min(420px, 100%);
  padding: 22px;
  border-radius: var(--radius-lg);
  background: var(--panel);
  box-shadow: var(--shadow);
}
.create-dialog h2 {
  margin: 0 0 8px;
  font-size: 17px;
}
.novels-hint {
  font-size: 12px;
  margin: 0 0 10px;
  word-break: break-all;
}
.create-dialog code {
  font-size: 12px;
  padding: 1px 6px;
  border-radius: 4px;
  background: var(--chip-bg, #f0f0f0);
}
.check-row {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 10px 0 4px;
  font-size: 13px;
}
.dialog-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  margin-top: 14px;
}
.stats-block {
  margin-top: 22px;
  padding: 16px 18px;
  border-radius: var(--radius-lg);
  background: var(--panel-2);
  box-shadow: var(--shadow-sm);
}
.sub-head {
  font-size: 15px;
  margin: 0 0 8px;
}
.bar {
  height: 10px;
  border-radius: 999px;
  background: var(--accent-soft);
  overflow: hidden;
  margin: 8px 0 12px;
}
.bar-fill {
  height: 100%;
  background: var(--accent);
  border-radius: 999px;
  transition: width 0.2s ease;
  box-shadow: var(--shadow-nav);
}
.goal-row {
  display: flex;
  gap: 8px;
  align-items: center;
  margin-bottom: 12px;
  flex-wrap: wrap;
}
.goal-row input {
  width: 120px;
}
.arc-list {
  margin: 8px 0 12px;
  padding-left: 18px;
  color: var(--muted);
  font-size: 13px;
}
.heat {
  display: grid;
  grid-template-columns: repeat(7, 1fr);
  grid-auto-flow: column;
  grid-template-rows: repeat(12, 12px);
  gap: 3px;
  max-width: 220px;
}
.heat-cell {
  border-radius: 3px;
  background: var(--chip-bg);
  box-shadow: inset 0 0 0 1px var(--divider);
}
.heat-cell.lv1 { background: rgba(244, 63, 94, 0.25); }
.heat-cell.lv2 { background: rgba(244, 63, 94, 0.45); }
.heat-cell.lv3 { background: rgba(244, 63, 94, 0.7); }
.heat-cell.lv4 { background: rgba(244, 63, 94, 0.95); }
.error {
  color: var(--error);
}
</style>
