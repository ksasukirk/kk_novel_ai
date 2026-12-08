<script setup>
// 代码路径: kk_novel_ai/src/App.vue
import {
  computed,
  defineAsyncComponent,
  onMounted,
  onUnmounted,
  ref,
  watch,
} from "vue";
import { useI18n } from "vue-i18n";
import { appState } from "./stores/appState.js";
import { loadSettings, refreshHealth } from "./services/llmClient.js";
import { applyUiLocale, msgMatchesKey } from "./i18n/index.js";
import { scheduleStartupUpdateCheck } from "./services/updateFlow.js";
import { startGuiBridge, resolveExternalConflict } from "./services/guiBridge.js";
import { startAutomationBridge } from "./services/automationBridge.js";
import ConfirmDialog from "./components/ConfirmDialog.vue";
import UpdateDialog from "./components/UpdateDialog.vue";
import IllustrationPromptDialog from "./components/IllustrationPromptDialog.vue";
import ToastHost from "./components/ToastHost.vue";
import AppSidebar from "./components/shell/AppSidebar.vue";
import PageHeader from "./components/shell/PageHeader.vue";
import PageBackground from "./components/shell/PageBackground.vue";
import { tropeScanState } from "./services/tropeScan.js";
import ProjectHome from "./views/ProjectHome.vue";
// 低频/重页面按需加载，降低首包体积；ProjectHome 是首页保持同步。
const KnowledgeHome = defineAsyncComponent(() => import("./views/KnowledgeHome.vue"));
const EditorView = defineAsyncComponent(() => import("./views/EditorView.vue"));
const OutlineView = defineAsyncComponent(() => import("./views/OutlineView.vue"));
const LongformView = defineAsyncComponent(() => import("./views/LongformView.vue"));
const PlanningView = defineAsyncComponent(() => import("./views/PlanningView.vue"));
const LoreHubView = defineAsyncComponent(() => import("./views/LoreHubView.vue"));
const MoreView = defineAsyncComponent(() => import("./views/MoreView.vue"));
const LoreView = defineAsyncComponent(() => import("./views/LoreView.vue"));
const CharacterRosterView = defineAsyncComponent(
  () => import("./views/CharacterRosterView.vue")
);
const TropeLibraryView = defineAsyncComponent(
  () => import("./views/TropeLibraryView.vue")
);
const SettingsView = defineAsyncComponent(() => import("./views/SettingsView.vue"));
const PromptsView = defineAsyncComponent(() => import("./views/PromptsView.vue"));
const GenLogView = defineAsyncComponent(() => import("./views/GenLogView.vue"));
const UsageAnalyticsView = defineAsyncComponent(
  () => import("./views/UsageAnalyticsView.vue")
);
const StoryView = defineAsyncComponent(() => import("./views/StoryView.vue"));
const ChatView = defineAsyncComponent(() => import("./views/ChatView.vue"));
import MigrationGate from "./views/MigrationGate.vue";
import ChapterFlowBar from "./components/ChapterFlowBar.vue";
import { ensureStorageReady } from "./services/storageMigrate.js";
import { isKbProject, restoreWritingSnapshot } from "./stores/appState.js";
import { isMobileUx, isTauriMobile, watchMobileViewport } from "./utils/platform.js";
import {
  novelDropState,
  startNovelDropImport,
  stopNovelDropImport,
} from "./services/novelDropImport.js";
import {
  cycleSidebarMode,
  readLoreTab,
  readPlanTab,
  readSidebarMode,
  readUiMode,
  saveLoreTab,
  savePlanTab,
  saveSidebarMode,
  saveUiMode,
  sidebarToggleTitle,
} from "./utils/layoutPrefs.js";

const THEME_KEY = "kk_novel_ai_theme";
const { t, locale } = useI18n();
const isWindowMaximized = ref(false);
const theme = ref("light");
const mobileUx = ref(isMobileUx());
const tauriMobile = ref(isTauriMobile());
/** 桌面：expanded | compact | closed；移动抽屉打开时为 expanded */
const sidebarMode = ref(readSidebarMode());
const sidebarDrawerOpen = ref(false);

/** 完整模式下的全部页面 */
const FULL_TAB_IDS = [
  "project",
  "knowledge",
  "characters",
  "tropes",
  "story",
  "outline",
  "longform",
  "editor",
  "chat",
  "lore",
  "analytics",
  "log",
  "prompts",
];
/** 长篇模式：作品 / 规划 / 写作 / 设定 / 更多 */
const LONGFORM_TAB_IDS = ["project", "plan", "editor", "loreHub", "more"];
const UTILITY_TAB_IDS = new Set(["knowledge", "chat", "analytics", "log", "settings", "prompts"]);
const SETTING_TAB_IDS = new Set(["characters", "lore", "story", "tropes"]);

appState.uiMode = readUiMode();
appState.planTab = readPlanTab();
appState.loreTab = readLoreTab();
watch(
  () => appState.uiMode,
  (v) => saveUiMode(v)
);
watch(
  () => appState.planTab,
  (v) => savePlanTab(v)
);
watch(
  () => appState.loreTab,
  (v) => saveLoreTab(v)
);

// 切换界面模式时，把当前页落到目标模式可见的入口，避免停在侧栏没有的页面。
watch(
  () => appState.uiMode,
  (mode) => {
    const nav = appState.activeNav;
    if (mode === "longform") {
      if (SETTING_TAB_IDS.has(nav)) {
        appState.loreTab = nav;
        appState.activeNav = "loreHub";
      } else if (nav === "outline" || nav === "longform") {
        appState.planTab = nav === "longform" ? "engine" : "outline";
        appState.activeNav = "plan";
      }
    } else {
      if (nav === "plan") {
        appState.activeNav = appState.planTab === "engine" ? "longform" : "outline";
      } else if (nav === "loreHub") {
        appState.activeNav = appState.loreTab || "characters";
      } else if (nav === "more") {
        appState.activeNav = "settings";
      }
    }
  }
);

const sidebarTabIds = computed(() =>
  appState.uiMode === "full" ? FULL_TAB_IDS : LONGFORM_TAB_IDS
);
const bottomPrimaryIds = computed(() =>
  appState.uiMode === "full"
    ? ["project", "editor", "chat", "outline", "story"]
    : ["project", "editor", "plan", "loreHub"]
);

const sidebarTabs = computed(() => {
  void locale.value;
  return sidebarTabIds.value.map((id) => ({ id, label: t(`nav.${id}`) }));
});
const bottomPrimary = computed(() => {
  void locale.value;
  return bottomPrimaryIds.value.map((id) => ({ id, label: t(`nav.${id}`) }));
});

/** 侧栏高亮：子页面（大纲/长篇/角色/…）归到所属的一级入口 */
const sidebarActiveId = computed(() => {
  const id = appState.activeNav;
  if (appState.uiMode === "full") return id;
  if (id === "plan" || id === "outline" || id === "longform") return "plan";
  if (id === "loreHub" || SETTING_TAB_IDS.has(id)) return "loreHub";
  if (id === "settings") return "settings";
  if (id === "more" || UTILITY_TAB_IDS.has(id)) return "more";
  return id;
});

const navViews = {
  project: ProjectHome,
  plan: PlanningView,
  loreHub: LoreHubView,
  more: MoreView,
  knowledge: KnowledgeHome,
  story: StoryView,
  outline: OutlineView,
  longform: LongformView,
  editor: EditorView,
  chat: ChatView,
  characters: CharacterRosterView,
  tropes: TropeLibraryView,
  lore: LoreView,
  analytics: UsageAnalyticsView,
  log: GenLogView,
  settings: SettingsView,
  prompts: PromptsView,
};

const navComponent = computed(() => navViews[appState.activeNav] || ProjectHome);

const ALL_TAB_IDS = [...FULL_TAB_IDS, "plan", "loreHub", "more", "settings"];

const titleSuffix = computed(() => {
  void locale.value;
  if (appState.activeNav === "knowledge" && appState.project && isKbProject(appState.project)) {
    if (appState.project.kind === "universal") return t("app.kbUniversal");
    return t("app.kbTitled", { title: appState.project.title });
  }
  if (appState.project && appState.project.title && !isKbProject(appState.project)) {
    return appState.project.title;
  }
  if (appState.writingSnapshot && appState.writingSnapshot.project) {
    return appState.writingSnapshot.project.title || t("app.studio");
  }
  return t("app.studio");
});

const pageTitle = computed(() => {
  void locale.value;
  return ALL_TAB_IDS.includes(appState.activeNav) ? t(`nav.${appState.activeNav}`) : t("nav.project");
});

const moreActive = computed(() => sidebarActiveId.value === "more");

const effectiveSidebarMode = computed(() => {
  if (mobileUx.value) return sidebarDrawerOpen.value ? "expanded" : "closed";
  return sidebarMode.value;
});

const sidebarMenuTitle = computed(() => sidebarToggleTitle(effectiveSidebarMode.value));

function setActiveNav(tab) {
  // 设定中心 / 更多 / 角色定义 / 设定：全局入口，不强制先开写作工程
  if (
    tab.id === "loreHub" ||
    tab.id === "more" ||
    tab.id === "settings" ||
    tab.id === "lore" ||
    tab.id === "characters" ||
    tab.id === "tropes" ||
    tab.id === "chat" ||
    tab.id === "prompts"
  ) {
    appState.activeNav = tab.id;
    if (mobileUx.value) sidebarDrawerOpen.value = false;
    return;
  }
  // 离开知识库、进入写作相关页时，恢复写作作品；没有写作快照则留在知识库页
  if (tab.id !== "knowledge" && isKbProject(appState.project)) {
    if (["project", "editor", "outline", "story", "longform", "plan"].includes(tab.id)) {
      const ok = restoreWritingSnapshot();
      if (!ok && tab.id !== "project") {
        appState.statusMessage = t("app.kbNeedWriting");
        appState.activeNav = "knowledge";
        if (mobileUx.value) sidebarDrawerOpen.value = false;
        return;
      }
    }
  }
  appState.activeNav = tab.id;
  if (mobileUx.value) sidebarDrawerOpen.value = false;
}

function openMoreDrawer() {
  sidebarDrawerOpen.value = true;
}

const themeLabel = computed(() => {
  void locale.value;
  return theme.value === "dark" ? t("app.themeLight") : t("app.themeDark");
});

function applyTheme(next) {
  theme.value = next === "dark" ? "dark" : "light";
  document.documentElement.setAttribute("data-theme", theme.value);
  try {
    localStorage.setItem(THEME_KEY, theme.value);
  } catch {
    /* ignore */
  }
}

function toggleTheme() {
  applyTheme(theme.value === "dark" ? "light" : "dark");
}

function toggleSidebar() {
  if (mobileUx.value) {
    sidebarDrawerOpen.value = !sidebarDrawerOpen.value;
    return;
  }
  sidebarMode.value = cycleSidebarMode(sidebarMode.value);
  saveSidebarMode(sidebarMode.value);
}

function getCurrentWindow() {
  const t = globalThis.__TAURI__;
  if (!t || !t.window) return null;
  if (typeof t.window.getCurrentWindow === "function") return t.window.getCurrentWindow();
  if (t.window.appWindow) return t.window.appWindow;
  return null;
}

async function minimizeWindow() {
  const win = getCurrentWindow();
  if (win && typeof win.minimize === "function") await win.minimize();
}

async function toggleMaximizeWindow() {
  const win = getCurrentWindow();
  if (!win) return;
  if (typeof win.toggleMaximize === "function") {
    await win.toggleMaximize();
  } else if (
    typeof win.isMaximized === "function" &&
    typeof win.maximize === "function" &&
    typeof win.unmaximize === "function"
  ) {
    const isMax = await win.isMaximized();
    if (isMax) await win.unmaximize();
    else await win.maximize();
  }
  await syncWindowMaximizedState();
}

async function closeWindow() {
  const win = getCurrentWindow();
  if (win && typeof win.close === "function") await win.close();
}

async function startWindowDrag(event) {
  if (mobileUx.value || tauriMobile.value) return;
  if (event && event.button !== 0) return;
  const win = getCurrentWindow();
  if (win && typeof win.startDragging === "function") await win.startDragging();
}

async function syncWindowMaximizedState() {
  try {
    const win = getCurrentWindow();
    if (win && typeof win.isMaximized === "function") {
      isWindowMaximized.value = await win.isMaximized();
    }
  } catch {
    isWindowMaximized.value = false;
  }
}

let unwatchMobile = () => {};

watch(
  () => appState.settings && appState.settings.ui_locale,
  (loc) => {
    if (loc) applyUiLocale(loc);
    if (msgMatchesKey(appState.statusMessage, "common.ready") || !appState.statusMessage) {
      appState.statusMessage = t("common.ready");
    }
  }
);

async function finishBootstrapAfterStorage() {
  try {
    await loadSettings();
    applyUiLocale(appState.settings && appState.settings.ui_locale);
    await refreshHealth();
  } catch {
    /* 设置页可再试 */
  }
  scheduleStartupUpdateCheck();
  try {
    await startNovelDropImport((msg) => {
      appState.statusMessage = msg;
    });
  } catch {
    /* 无拖放 API 时忽略 */
  }
}

onMounted(async () => {
  try {
    const saved = localStorage.getItem(THEME_KEY);
    applyTheme(saved === "dark" ? "dark" : "light");
  } catch {
    applyTheme("light");
  }
  mobileUx.value = isMobileUx();
  tauriMobile.value = isTauriMobile();
  if (mobileUx.value) sidebarDrawerOpen.value = false;
  unwatchMobile = watchMobileViewport((m) => {
    mobileUx.value = m || isTauriMobile();
    if (mobileUx.value) sidebarDrawerOpen.value = false;
  });
  void syncWindowMaximizedState();
  try {
    await startGuiBridge();
  } catch {
    /* 非 Tauri 预览时可忽略 */
  }
  try {
    await startAutomationBridge();
  } catch {
    /* 非 Tauri 预览时可忽略 */
  }
  try {
    await ensureStorageReady();
    await finishBootstrapAfterStorage();
  } catch {
    /* MigrationGate 展示错误；重试成功后由 watch 继续 */
  }
});

watch(
  () => appState.storageMigrate.done,
  async (done) => {
    if (done && !appState.settings) {
      await finishBootstrapAfterStorage();
    }
  }
);

onUnmounted(() => {
  unwatchMobile();
  stopNovelDropImport();
});
</script>

<template>
  <MigrationGate
    v-if="
      appState.storageMigrate.needed &&
      (!appState.storageMigrate.done || appState.storageMigrate.error)
    "
  />
  <div
    v-else
    class="app-shell"
    :class="{ 'is-mobile': mobileUx }"
  >
    <header class="titlebar" :class="{ 'titlebar-mobile': mobileUx || tauriMobile }">
      <div class="titlebar-left" @mousedown="startWindowDrag">
        <div class="titlebar-logo" aria-hidden="true">K</div>
        <div class="titlebar-brand">Kk Novel Ai</div>
        <div class="titlebar-title">{{ titleSuffix }}</div>
      </div>
      <div v-if="!mobileUx && !tauriMobile" class="titlebar-controls">
        <button type="button" class="titlebar-btn" @click="minimizeWindow" :title="$t('app.minimize')">
          <span class="icon icon-minimize"></span>
        </button>
        <button type="button" class="titlebar-btn" @click="toggleMaximizeWindow" :title="isWindowMaximized ? $t('app.restore') : $t('app.maximize')">
          <span class="icon icon-maximize" :class="isWindowMaximized ? 'restore' : ''"></span>
        </button>
        <button type="button" class="titlebar-btn titlebar-btn-close" @click="closeWindow" :title="$t('app.close')">
          <span class="icon icon-close"></span>
        </button>
      </div>
    </header>

    <div class="layout-body">
      <PageBackground />
      <div
        v-if="mobileUx && sidebarDrawerOpen"
        class="sidebar-backdrop"
        @click="sidebarDrawerOpen = false"
      />
      <AppSidebar
        :mode="effectiveSidebarMode"
        :tabs="sidebarTabs"
        :active-id="sidebarActiveId"
        :theme="theme"
        :theme-label="themeLabel"
        :overlay="mobileUx"
        @select="setActiveNav"
        @toggle-theme="toggleTheme"
      />
      <main
        class="content-surface main-panel"
        :class="{
          'sidebar-collapsed': effectiveSidebarMode === 'closed',
          'sidebar-compact': effectiveSidebarMode === 'compact',
        }"
      >
        <PageHeader
          :sidebar-mode="effectiveSidebarMode"
          :sidebar-menu-title="sidebarMenuTitle"
          :title="pageTitle"
          :llm-online="appState.llmOnline"
          :llm-model="appState.llmModel || ''"
          :has-project="!!appState.projectRoot"
          :status-message="appState.statusMessage || ''"
          :show-gen-progress="appState.generating || appState.genProgressPct > 0 || tropeScanState.running || tropeScanState.batchRunning"
          :keep-status-with-progress="tropeScanState.running || tropeScanState.batchRunning"
          @toggle-sidebar="toggleSidebar"
        />
        <div
          class="main-scroll"
          :class="{
            'main-scroll-lock':
              appState.activeNav === 'characters' ||
              appState.activeNav === 'story' ||
              appState.activeNav === 'outline' ||
              appState.activeNav === 'knowledge' ||
              appState.activeNav === 'chat' ||
              appState.activeNav === 'plan' ||
              appState.activeNav === 'loreHub' ||
              appState.activeNav === 'more' ||
              appState.activeNav === 'editor',
          }"
        >
          <ChapterFlowBar v-if="appState.activeNav === 'editor'" />
          <KeepAlive :max="20">
            <component :is="navComponent" :key="appState.activeNav" />
          </KeepAlive>
        </div>
      </main>
    </div>

    <nav v-if="mobileUx" class="bottom-nav" :aria-label="$t('app.mainNav')">
      <button
        v-for="tab in bottomPrimary"
        :key="tab.id"
        type="button"
        class="bottom-nav-item"
        :class="{ active: appState.activeNav === tab.id }"
        @click="setActiveNav(tab)"
      >
        {{ tab.label }}
      </button>
      <button
        type="button"
        class="bottom-nav-item"
        :class="{ active: moreActive || sidebarDrawerOpen }"
        @click="openMoreDrawer"
      >
        {{ $t("app.more") }}
      </button>
    </nav>

    <div v-if="appState.externalConflict" class="conflict-mask">
      <div class="conflict-card">
        <h2>{{ $t("app.conflictTitle") }}</h2>
        <p>{{ $t("app.conflictBody") }}</p>
        <div class="conflict-actions">
          <button type="button" class="app-btn app-btn-primary" @click="resolveExternalConflict(true)">
            {{ $t("app.keepLocal") }}
          </button>
          <button type="button" class="app-btn" @click="resolveExternalConflict(false)">
            {{ $t("app.acceptExternal") }}
          </button>
        </div>
      </div>
    </div>

    <div
      v-if="novelDropState.hovering || novelDropState.busy"
      class="novel-drop-mask"
      :class="{ busy: novelDropState.busy }"
      aria-live="polite"
    >
      <div class="novel-drop-card">
        <p class="novel-drop-title">
          {{
            novelDropState.busy
              ? $t("project.importingNovel")
              : $t("project.importNovelDropHint")
          }}
        </p>
      </div>
    </div>

    <ConfirmDialog />
    <UpdateDialog />
    <IllustrationPromptDialog />
    <ToastHost />
  </div>
</template>

<style scoped>
.app-shell {
  height: 100vh;
  height: 100dvh;
  display: flex;
  flex-direction: column;
  background: var(--bg);
  color: var(--text);
  font-family: var(--font-ui);
  overflow: hidden;
}

.app-shell.is-mobile {
  padding-bottom: calc(56px + env(safe-area-inset-bottom, 0px));
}

.titlebar-mobile {
  padding-top: env(safe-area-inset-top, 0px);
  min-height: calc(38px + env(safe-area-inset-top, 0px));
}

.sidebar-backdrop {
  position: absolute;
  inset: 0;
  z-index: 28;
  background: rgba(20, 16, 24, 0.35);
}

.bottom-nav {
  position: fixed;
  left: 0;
  right: 0;
  bottom: 0;
  z-index: 45;
  display: flex;
  align-items: stretch;
  gap: 2px;
  min-height: calc(56px + env(safe-area-inset-bottom, 0px));
  padding: 4px 6px calc(4px + env(safe-area-inset-bottom, 0px));
  background: var(--panel);
  border-top: 1px solid var(--divider);
  box-shadow: 0 -4px 18px rgba(0, 0, 0, 0.08);
}

.bottom-nav-item {
  flex: 1;
  min-height: 44px;
  border: none;
  border-radius: 12px;
  background: transparent;
  color: var(--muted);
  font-size: 12px;
  font-weight: 700;
  cursor: pointer;
}

.bottom-nav-item.active {
  color: var(--accent-hover);
  background: var(--accent-soft);
}

.titlebar {
  height: 38px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  border-bottom: none;
  background: var(--titlebar-bg);
  backdrop-filter: var(--glass-blur);
  -webkit-backdrop-filter: var(--glass-blur);
  user-select: none;
  flex-shrink: 0;
  z-index: 40;
}

.titlebar-left {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 100%;
  flex: 1;
  min-width: 0;
  padding: 0 14px;
}

.titlebar-logo {
  width: 20px;
  height: 20px;
  border-radius: 8px;
  border: none;
  background: linear-gradient(135deg, #f472b6, #c084fc);
  color: #fff;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 11px;
  font-weight: 700;
  line-height: 1;
  flex-shrink: 0;
  box-shadow: var(--shadow-sm);
}

.titlebar-brand {
  font-size: 12px;
  color: var(--muted);
  font-weight: 600;
}

.titlebar-title {
  font-size: 12px;
  color: var(--text);
  font-weight: 700;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.titlebar-controls {
  display: flex;
  align-items: center;
  height: 100%;
}

.titlebar-btn {
  width: 44px;
  height: 100%;
  border: none;
  background: transparent;
  color: var(--muted);
  cursor: pointer;
  padding: 0;
}

.titlebar-btn:hover {
  background: var(--accent-soft);
  color: var(--text);
}

.titlebar-btn-close:hover {
  background: rgba(239, 68, 68, 0.18);
  color: var(--warn-text);
}

.icon {
  position: relative;
  display: block;
  width: 12px;
  height: 12px;
  margin: 0 auto;
  color: currentColor;
}

.icon-minimize::before {
  content: "";
  position: absolute;
  left: 0;
  right: 0;
  bottom: 1px;
  height: 1.5px;
  border-radius: 1px;
  background: currentColor;
}

.icon-maximize::before {
  content: "";
  position: absolute;
  inset: 1px;
  border: 1.5px solid currentColor;
  border-radius: 2px;
}

.icon-maximize.restore::before {
  inset: 3px 0 0 3px;
}

.icon-maximize.restore::after {
  content: "";
  position: absolute;
  inset: 0 3px 3px 0;
  border: 1.5px solid currentColor;
  border-radius: 2px;
}

.icon-close::before,
.icon-close::after {
  content: "";
  position: absolute;
  left: 5px;
  top: 0;
  width: 1.5px;
  height: 12px;
  border-radius: 1px;
  background: currentColor;
}

.icon-close::before {
  transform: rotate(45deg);
}

.icon-close::after {
  transform: rotate(-45deg);
}

.layout-body {
  flex: 1;
  min-height: 0;
  display: flex;
  position: relative;
  background: var(--bg-grad);
  padding: 4px;
  gap: 0;
}

.main-panel {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  margin: 4px;
  overflow: hidden;
  position: relative;
  z-index: 1;
  box-shadow: var(--shadow);
}

.main-scroll {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 4px 12px 16px;
}

/* 角色定义：左右栏各自滚动，禁止外层整页同步滚 */
.main-scroll-lock {
  overflow: hidden;
  display: flex;
  flex-direction: column;
  padding-bottom: 8px;
}

.main-scroll-lock > * {
  flex: 1;
  min-height: 0;
}

/* 写作页顶部的合同流固定高度，剩余空间全部给编辑器；整页不再滚动。 */
.main-scroll-lock > .chapter-flow-bar {
  flex: 0 0 auto;
}

.main-scroll-lock > :deep(.editor-layout) {
  height: auto;
  min-height: 0;
}

.novel-drop-mask {
  position: fixed;
  inset: 0;
  z-index: 1100;
  display: flex;
  align-items: center;
  justify-content: center;
  pointer-events: none;
  background: color-mix(in srgb, var(--accent, #5b6cff) 18%, rgba(20, 16, 24, 0.35));
}

.novel-drop-mask.busy {
  background: rgba(20, 16, 24, 0.4);
}

.novel-drop-card {
  max-width: 420px;
  padding: 20px 24px;
  border-radius: var(--radius-lg);
  border: 2px dashed color-mix(in srgb, var(--accent, #5b6cff) 70%, white);
  background: var(--panel);
  box-shadow: var(--shadow);
}

.novel-drop-title {
  margin: 0;
  font-size: 15px;
  line-height: 1.5;
  text-align: center;
}

.conflict-mask {
  position: fixed;
  inset: 0;
  z-index: 1000;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgba(20, 16, 24, 0.45);
  backdrop-filter: blur(4px);
}

.conflict-card {
  max-width: 420px;
  padding: 22px 24px;
  border-radius: var(--radius-lg);
  background: var(--panel);
  box-shadow: var(--shadow);
}

.conflict-card h2 {
  margin: 0 0 10px;
  font-size: 16px;
}

.conflict-card p {
  margin: 0 0 16px;
  color: var(--muted);
  line-height: 1.5;
}

.conflict-actions {
  display: flex;
  gap: 10px;
  flex-wrap: wrap;
}
</style>
