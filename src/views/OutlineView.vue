<!--
  大纲视图 + 卷弧 + 思维导图 + 右侧角色栏
  代码路径: kk_novel_ai/src/views/OutlineView.vue
-->
<script setup>
import { computed, onActivated, onMounted, ref, watch } from "vue";
import { appState } from "../stores/appState.js";
import * as project from "../services/projectClient.js";
import * as story from "../services/storyClient.js";
import MindMapBoard from "../components/MindMapBoard.vue";
import CastSidePanel from "../components/CastSidePanel.vue";
import { buildNovelMindTree } from "../utils/mindmapLayout.js";
import {
  buildOutlinePageTree,
  hasStructuredOutline,
} from "../utils/outlineMindTree.js";
import { runOutlineToMindmap } from "../services/outlineMindmap.js";
import { generateOutlinePatch } from "../services/aiAssist.js";
import { appConfirm } from "../services/confirmDialog.js";
import { toastError, toastSuccess, toastWarning, useToastError } from "../services/toast.js";
import { t } from "../i18n/index.js";

const error = useToastError();
const drafts = ref({});
const volumeDrafts = ref({});
const bookOutlineDraft = ref("");
/** 与磁盘对齐的基线；不同则视为大纲页未保存草稿 */
let bookOutlineDraftSynced = "";
/** @type {Record<string, string>} */
const chapterDraftSynced = {};
/** @type {Record<string, string>} */
const volumeDraftSynced = {};
const snapshots = ref({});
const mapPrefer = ref("auto");
const mapBusy = ref(false);
/** map | edit */
const outlineTab = ref("map");

// AI 大纲助手
const aiOpen = ref(false);
const aiPrompt = ref("");
const aiBusy = ref(false);
const aiApplying = ref(false);
const aiStatus = ref("");
const aiCost = ref(0);
const aiPreview = ref(null);
const aiUndo = ref(null);
const aiUndoBusy = ref(false);
const aiUpdateCount = computed(
  () => (aiPreview.value?.chapter_updates || []).filter((x) => x.selected).length
);
const aiNewCount = computed(
  () => (aiPreview.value?.new_chapters || []).filter((x) => x.selected).length
);

watch(
  () => [appState.projectRoot, appState.project && appState.project.book_outline],
  ([root, outline], prev) => {
    const next = String(outline || "");
    const prevRoot = prev && prev[0];
    const rootChanged = root !== prevRoot;
    if (rootChanged) {
      aiUndo.value = null;
      aiPreview.value = null;
    }
    const cur = String(bookOutlineDraft.value || "");
    if (!rootChanged && cur !== bookOutlineDraftSynced) {
      if (cur === next) bookOutlineDraftSynced = next;
      return;
    }
    bookOutlineDraft.value = next;
    bookOutlineDraftSynced = next;
  },
  { immediate: true }
);
const plot = ref({ arcs: [], promises: [] });
const timeline = ref({ events: [] });
const canon = ref({ facts: [] });
const relations = ref({ edges: [] });
const loreItems = ref([]);

const chapters = computed(() => (appState.project && appState.project.chapters) || []);
const volumes = computed(() => (appState.project && appState.project.volumes) || []);
const structuredReady = computed(() => hasStructuredOutline(appState.project));

function buildStructureTree() {
  const full = buildNovelMindTree({
    title: (appState.project && appState.project.title) || t("outline.workDefault"),
    volumes: volumes.value,
    chapters: chapters.value,
    plot: plot.value,
    timeline: timeline.value,
    canon: canon.value,
    relations: relations.value,
    loreItems: loreItems.value,
    snapshots: snapshots.value,
  });
  return {
    id: full.id,
    label: full.label,
    kind: "root",
    meta: t("outline.mapMeta"),
    children: (full.children || []).filter((c) =>
      ["branch:outline", "branch:characters", "branch:plot"].includes(c.id)
    ),
  };
}

const outlinePageTree = computed(() =>
  buildOutlinePageTree({
    project: appState.project,
    snapshots: snapshots.value,
    prefer: mapPrefer.value,
    buildStructureTree,
  })
);

const outlineMindTree = computed(() => outlinePageTree.value.tree);
const mapEmptyHint = computed(() => {
  if (!appState.projectRoot) return t("outline.emptyOpen");
  const book = String((appState.project && appState.project.book_outline) || "").trim();
  if (!book && !structuredReady.value) return t("outline.emptyNeed");
  if (outlinePageTree.value.thin) return t("outline.emptyThin");
  return t("outline.emptyData");
});

watch(
  chapters,
  (list) => {
    const next = {};
    const seen = new Set();
    for (const ch of list) {
      if (!ch || !ch.id) continue;
      seen.add(ch.id);
      const incoming = {
        title: ch.title,
        summary: ch.summary || "",
        must_do: ch.must_do || "",
        must_not: ch.must_not || "",
      };
      const cur = drafts.value[ch.id];
      const synced = chapterDraftSynced[ch.id];
      if (cur && synced && JSON.stringify(cur) !== synced) {
        next[ch.id] = cur;
      } else {
        next[ch.id] = incoming;
        chapterDraftSynced[ch.id] = JSON.stringify(incoming);
      }
    }
    for (const id of Object.keys(chapterDraftSynced)) {
      if (!seen.has(id)) delete chapterDraftSynced[id];
    }
    drafts.value = next;
  },
  { immediate: true }
);

watch(
  volumes,
  (list) => {
    const next = {};
    const seen = new Set();
    for (const v of list) {
      if (!v || !v.id) continue;
      seen.add(v.id);
      const incoming = {
        title: v.title,
        arc_goal: v.arc_goal || "",
        arc_summary: v.arc_summary || "",
      };
      const cur = volumeDrafts.value[v.id];
      const synced = volumeDraftSynced[v.id];
      if (cur && synced && JSON.stringify(cur) !== synced) {
        next[v.id] = cur;
      } else {
        next[v.id] = incoming;
        volumeDraftSynced[v.id] = JSON.stringify(incoming);
      }
    }
    for (const id of Object.keys(volumeDraftSynced)) {
      if (!seen.has(id)) delete volumeDraftSynced[id];
    }
    volumeDrafts.value = next;
  },
  { immediate: true }
);

function flattenScopedLore(scoped) {
  const local = (scoped.local || []).map((row) => row.entry);
  const global = (scoped.global || []).map((row) => row.entry);
  const byTitle = new Map();
  for (const e of global) {
    if (!e) continue;
    byTitle.set((e.title || "").trim() || e.id, e);
  }
  for (const e of local) {
    if (!e) continue;
    byTitle.set((e.title || "").trim() || e.id, e);
  }
  return [...byTitle.values()];
}

async function loadStoryLite() {
  if (!appState.projectRoot) return;
  try {
    await project.ensureCharactersLink();
    const [p, t, c, r, lore] = await Promise.all([
      story.getPlot(),
      story.getTimeline(),
      story.getCanon(),
      story.getRelations(),
      project.listLoreScoped(),
    ]);
    plot.value = p.plot || { arcs: [], promises: [] };
    timeline.value = t.timeline || { events: [] };
    canon.value = c.canon || { facts: [] };
    relations.value = r.relations || { edges: [] };
    loreItems.value = flattenScopedLore(lore);
    try {
      const memory = await project.getMemory();
      const next = {};
      for (const s of (memory && memory.chapter_snapshots) || []) {
        if (!s || !s.chapter_id) continue;
        const text = String(s.summary || "").trim();
        if (text) next[s.chapter_id] = text;
      }
      snapshots.value = next;
    } catch {
      snapshots.value = {};
    }
  } catch {
    /* 无总谱也可只看大纲树 */
  }
}

watch(() => appState.projectRoot, () => {
  for (const k of Object.keys(chapterDraftSynced)) delete chapterDraftSynced[k];
  for (const k of Object.keys(volumeDraftSynced)) delete volumeDraftSynced[k];
  outlineActivatedKey = "";
  void loadStoryLite();
});
watch(() => appState.storyRevision, () => {
  if (appState.projectRoot) void loadStoryLite();
});
watch(() => appState.castRevision, () => {
  if (appState.projectRoot) void loadStoryLite();
});

let outlineActivatedKey = "";

onMounted(async () => {
  await loadStoryLite();
  outlineActivatedKey = `${appState.projectRoot || ""}|${Number(appState.storyRevision) || 0}|${Number(appState.castRevision) || 0}`;
});
onActivated(() => {
  const key = `${appState.projectRoot || ""}|${Number(appState.storyRevision) || 0}|${Number(appState.castRevision) || 0}`;
  if (!appState.projectRoot || key === outlineActivatedKey) return;
  outlineActivatedKey = key;
  void loadStoryLite();
});

async function saveOne(id) {
  error.value = "";
  const d = drafts.value[id];
  if (!d) return;
  try {
    await project.updateChapterMeta(id, {
      title: d.title,
      summary: d.summary,
      patch: { must_do: d.must_do, must_not: d.must_not },
    });
    chapterDraftSynced[id] = JSON.stringify(d);
  } catch (e) {
    error.value = String(e.message || e);
  }
}

async function saveStyle() {
  if (!appState.project) return;
  try {
    await project.saveProjectMeta({ ...appState.project });
  } catch (e) {
    error.value = String(e.message || e);
  }
}

async function saveBookOutlineField() {
  if (!appState.project) return;
  error.value = "";
  try {
    const text = String(bookOutlineDraft.value || "");
    await project.saveProjectMeta({
      ...appState.project,
      book_outline: text,
    });
    bookOutlineDraftSynced = text;
  } catch (e) {
    error.value = String(e.message || e);
  }
}

function normalizeAiOutline(json) {
  const bookOutlines = String(json && json.book_outline ? json.book_outline : "").trim();
  const updates = (Array.isArray(json && json.chapter_updates) ? json.chapter_updates : [])
    .map((x) => ({
      id: String((x && x.id) || "").trim(),
      title: String((x && x.title) || "").trim(),
      summary: String((x && x.summary) || "").trim(),
      selected: true,
    }))
    .filter((x) => x.id || x.title);
  const news = (Array.isArray(json && json.new_chapters) ? json.new_chapters : [])
    .map((x) => ({
      title: String((x && x.title) || "").trim(),
      summary: String((x && x.summary) || "").trim(),
      selected: true,
    }))
    .filter((x) => x.title);
  return { book_outline: bookOutlines, chapter_updates: updates, new_chapters: news };
}

async function runAiOutline() {
  if (aiBusy.value) return;
  aiStatus.value = "";
  if (!String(aiPrompt.value || "").trim()) {
    toastWarning(t("aiAssist.needPrompt"));
    return;
  }
  aiBusy.value = true;
  aiPreview.value = null;
  aiCost.value = 0;
  try {
    const { json, cost } = await generateOutlinePatch(aiPrompt.value);
    aiCost.value = Number(cost || 0);
    const next = normalizeAiOutline(json);
    if (!next.book_outline && !next.chapter_updates.length && !next.new_chapters.length) {
      throw new Error(t("aiAssist.empty"));
    }
    aiPreview.value = next;
    aiStatus.value = t("aiAssist.preview");
  } catch (e) {
    toastError(String(e.message || e));
  } finally {
    aiBusy.value = false;
  }
}

async function undoAiOutline() {
  const snap = aiUndo.value;
  if (!snap || aiUndoBusy.value) return;
  const ok = await appConfirm(t("aiAssist.undoQ"), {
    title: t("aiAssist.undo"),
    confirmText: t("aiAssist.undo"),
    cancelText: t("common.cancel"),
    danger: true,
  });
  if (!ok) return;
  aiUndoBusy.value = true;
  try {
    await project.saveProjectMeta({
      ...appState.project,
      book_outline: snap.book_outline,
    });
    bookOutlineDraft.value = snap.book_outline;
    bookOutlineDraftSynced = snap.book_outline;
    for (const ch of snap.chapters) {
      await project.updateChapterMeta(ch.id, { summary: ch.summary });
      const draft = drafts.value[ch.id];
      if (draft) draft.summary = ch.summary;
    }
    for (const id of [...snap.createdIds].reverse()) {
      try {
        await project.deleteChapter(id);
      } catch {
        /* 已被用户删除时忽略 */
      }
    }
    aiUndo.value = null;
    toastSuccess(t("aiAssist.undone"));
  } catch (e) {
    toastError(String(e.message || e));
  } finally {
    aiUndoBusy.value = false;
  }
}

async function applyAiOutline() {
  const p = aiPreview.value;
  if (!p || aiApplying.value) return;
  aiApplying.value = true;
  const snapshot = {
    book_outline: String(appState.project?.book_outline || ""),
    chapters: (chapters.value || []).map((c) => ({
      id: c.id,
      summary: String(c.summary || ""),
    })),
    createdIds: [],
  };
  try {
    const updatesToApply = p.chapter_updates.filter((u) => u.selected);
    const newsToApply = p.new_chapters.filter((n) => n.selected);
    if (!p.book_outline && !updatesToApply.length && !newsToApply.length) {
      throw new Error(t("aiAssist.selectNone"));
    }
    if (p.book_outline) {
      await project.saveProjectMeta({
        ...appState.project,
        book_outline: p.book_outline,
      });
      bookOutlineDraft.value = p.book_outline;
      bookOutlineDraftSynced = p.book_outline;
    }
    for (const u of updatesToApply) {
      const ch =
        (u.id && chapters.value.find((c) => c.id === u.id)) ||
        chapters.value.find((c) => String(c.title || "").trim() === u.title);
      if (!ch) continue;
      await project.updateChapterMeta(ch.id, { summary: u.summary });
      const draft = drafts.value[ch.id];
      if (draft) draft.summary = u.summary;
    }
    for (const n of newsToApply) {
      const created = await project.createChapter(n.title, n.summary || "", {
        load: false,
      });
      if (created && created.chapter && created.chapter.id) {
        snapshot.createdIds.push(created.chapter.id);
      }
    }
    aiUndo.value = snapshot;
    aiPreview.value = null;
    aiPrompt.value = "";
    aiStatus.value = t("aiAssist.applied");
    toastSuccess(t("aiAssist.applied"));
  } catch (e) {
    toastError(String(e.message || e));
  } finally {
    aiApplying.value = false;
  }
}

async function saveVolume(id) {
  if (!appState.project) return;
  const d = volumeDrafts.value[id];
  if (!d) return;
  try {
    const vols = (appState.project.volumes || []).map((v) => {
      if (v.id !== id) return v;
      return { ...v, title: d.title, arc_goal: d.arc_goal, arc_summary: d.arc_summary };
    });
    await project.saveProjectMeta({ ...appState.project, volumes: vols });
    volumeDraftSynced[id] = JSON.stringify(d);
  } catch (e) {
    error.value = String(e.message || e);
  }
}

function onMapSelect(n) {
  if (n.id && n.id.startsWith("ch:")) {
    appState.chapterId = n.id.slice(3);
    appState.activeNav = "editor";
  }
}

async function onCastChanged() {
  await loadStoryLite();
}

async function organizeMindMap() {
  const book = String(bookOutlineDraft.value || (appState.project && appState.project.book_outline) || "").trim();
  const ready = hasStructuredOutline(appState.project);
  if (!book && !ready) {
    toastWarning(t("outline.needBook"));
    return;
  }
  if (book && String(bookOutlineDraft.value || "") !== bookOutlineDraftSynced) {
    await saveBookOutlineField();
  }
  mapBusy.value = true;
  error.value = "";
  try {
    await runOutlineToMindmap();
    mapPrefer.value = "plot";
    await loadStoryLite();
  } catch (e) {
    error.value = String(e.message || e);
  } finally {
    mapBusy.value = false;
  }
}

function useStructureTree() {
  mapPrefer.value = "structure";
}
</script>

<template>
  <section class="panel outline-panel">
    <h1 class="panel-heading">{{ $t("outline.title") }}</h1>
    <p v-if="!appState.projectRoot" class="muted">{{ $t("outline.needProject") }}</p>
    <template v-else>
      <div class="outline-subtabs" role="radiogroup" :aria-label="$t('outline.subview')">
        <label class="outline-subtab" :class="{ 'is-active': outlineTab === 'map' }">
          <input v-model="outlineTab" type="radio" name="outline-subview" value="map" />
          {{ $t("outline.tabMap") }}
        </label>
        <label class="outline-subtab" :class="{ 'is-active': outlineTab === 'edit' }">
          <input v-model="outlineTab" type="radio" name="outline-subview" value="edit" />
          {{ $t("outline.tabEdit") }}
        </label>
      </div>

      <div v-show="outlineTab === 'map'" class="outline-map-view">
        <div class="map-head">
          <h2 class="sub">{{ $t("outline.tabMap") }}</h2>
          <button type="button" class="app-btn" :disabled="mapBusy" @click="organizeMindMap">
            {{ mapBusy ? $t("outline.organizing") : $t("outline.organize") }}
          </button>
          <button
            v-if="structuredReady"
            type="button"
            class="app-btn"
            :disabled="mapBusy"
            @click="useStructureTree"
          >
            {{ $t("outline.useTree") }}
          </button>
          <button type="button" class="app-btn" @click="loadStoryLite">{{ $t("common.refresh") }}</button>
        </div>
        <MindMapBoard
          fill
          :tree="outlineMindTree"
          :empty-text="mapEmptyHint"
          @select="onMapSelect"
        />
      </div>

      <div v-show="outlineTab === 'edit'" class="outline-layout">
        <div class="outline-main">
          <div class="outline-scroll">
            <div class="ai-assist">
              <button type="button" class="ai-assist-head" @click="aiOpen = !aiOpen">
                <span aria-hidden="true">{{ aiOpen ? "▾" : "▸" }}</span>
                <strong>{{ $t("aiAssist.outlineTitle") }}</strong>
                <span class="muted small">{{ $t("aiAssist.outlineHint") }}</span>
              </button>
              <div v-if="aiOpen" class="ai-assist-body">
                <textarea
                  v-model="aiPrompt"
                  rows="2"
                  :placeholder="$t('aiAssist.outlinePh')"
                />
                <div class="ai-assist-actions">
                  <button
                    type="button"
                    class="app-btn app-btn-primary"
                    :disabled="aiBusy || !aiPrompt.trim()"
                    @click="runAiOutline"
                  >
                    {{ aiBusy ? $t("aiAssist.generating") : $t("aiAssist.generate") }}
                  </button>
                  <span v-if="aiStatus" class="muted small">{{ aiStatus }}</span>
                  <span v-if="aiCost > 0" class="muted small">¥{{ aiCost.toFixed(4) }}</span>
                </div>
                <div v-if="aiPreview" class="ai-assist-preview">
                  <p class="small"><strong>{{ $t("aiAssist.preview") }}</strong></p>
                  <textarea :value="aiPreview.book_outline" rows="6" readonly />
                  <ul v-if="aiPreview.chapter_updates.length" class="ai-assist-list">
                    <li v-for="(u, i) in aiPreview.chapter_updates" :key="'u' + i">
                      <label class="ai-check">
                        <input v-model="u.selected" type="checkbox" />
                        <strong>{{ u.title }}</strong>
                        <span v-if="u.summary" class="muted"> — {{ u.summary.slice(0, 70) }}</span>
                      </label>
                    </li>
                  </ul>
                  <ul v-if="aiPreview.new_chapters.length" class="ai-assist-list">
                    <li v-for="(n, i) in aiPreview.new_chapters" :key="'n' + i">
                      <label class="ai-check">
                        <input v-model="n.selected" type="checkbox" />
                        <span class="muted">{{ $t("aiAssist.outlineNewLabel") }}</span>
                        <strong>{{ n.title }}</strong>
                      </label>
                    </li>
                  </ul>
                  <p v-if="aiUpdateCount" class="muted small">
                    {{ $t("aiAssist.outlineUpdates", { n: aiUpdateCount }) }}
                  </p>
                  <p v-if="aiNewCount" class="muted small">
                    {{ $t("aiAssist.outlineNew", { n: aiNewCount }) }}
                  </p>
                  <div class="ai-assist-actions">
                    <button
                      type="button"
                      class="app-btn app-btn-primary"
                      :disabled="aiApplying"
                      @click="applyAiOutline"
                    >
                      {{ $t("aiAssist.apply") }}
                    </button>
                    <button type="button" class="app-btn" @click="aiPreview = null">
                      {{ $t("aiAssist.discard") }}
                    </button>
                  </div>
                </div>
                <div v-if="aiUndo" class="ai-assist-actions">
                  <span class="muted small">{{ $t("aiAssist.undoHint") }}</span>
                  <button
                    type="button"
                    class="app-btn"
                    :disabled="aiUndoBusy"
                    @click="undoAiOutline"
                  >
                    {{ aiUndoBusy ? $t("aiAssist.undoBusy") : $t("aiAssist.undo") }}
                  </button>
                </div>
              </div>
            </div>

            <div class="field">
              <label class="field-label">{{ $t("outline.book") }}</label>
              <textarea
                v-model="bookOutlineDraft"
                rows="6"
                :placeholder="$t('outline.bookPh')"
              />
              <button type="button" class="app-btn" style="margin-top: 8px" @click="saveBookOutlineField">
                {{ $t("outline.saveBook") }}
              </button>
            </div>

            <div class="field" style="margin-top: 16px">
              <label class="field-label">{{ $t("outline.style") }}</label>
              <textarea v-model="appState.project.style" rows="3" @change="saveStyle" />
            </div>

            <h2 class="sub">{{ $t("outline.volumes") }}</h2>
            <div v-for="vol in volumes" :key="vol.id" class="outline-card">
              <input v-model="volumeDrafts[vol.id].title" type="text" :placeholder="$t('outline.volTitle')" />
              <input v-model="volumeDrafts[vol.id].arc_goal" type="text" :placeholder="$t('outline.volGoal')" />
              <textarea v-model="volumeDrafts[vol.id].arc_summary" rows="2" :placeholder="$t('outline.volSummary')" />
              <button type="button" class="app-btn" @click="saveVolume(vol.id)">{{ $t("outline.saveVolume") }}</button>
            </div>

            <h2 class="sub">{{ $t("outline.chapters") }}</h2>
            <div v-for="ch in chapters" :key="ch.id" class="outline-card">
              <input v-model="drafts[ch.id].title" type="text" />
              <textarea
                v-model="drafts[ch.id].summary"
                class="ch-summary-area"
                rows="3"
                :placeholder="$t('outline.chSummaryPh')"
              />
              <textarea v-model="drafts[ch.id].must_do" rows="2" :placeholder="$t('outline.mustDo')" />
              <textarea v-model="drafts[ch.id].must_not" rows="2" :placeholder="$t('outline.mustNot')" />
              <p v-if="snapshots[ch.id]" class="written-sum muted">
                {{ $t("outline.writtenSum", { text: snapshots[ch.id] }) }}
              </p>
              <button type="button" class="app-btn" @click="saveOne(ch.id)">{{ $t("outline.saveChapter") }}</button>
            </div>
          </div>
        </div>
        <CastSidePanel class="outline-cast" @changed="onCastChanged" />
      </div>
    </template>
  </section>
</template>

<style scoped>
.ai-assist {
  border: 1px solid color-mix(in srgb, var(--muted) 22%, transparent);
  border-radius: 10px;
  padding: 8px 10px;
  margin-bottom: 14px;
  background: var(--surface, rgba(127, 127, 127, 0.05));
}
.ai-assist-head {
  display: flex;
  align-items: baseline;
  gap: 6px;
  width: 100%;
  border: none;
  background: transparent;
  color: inherit;
  text-align: left;
  cursor: pointer;
  padding: 0;
}
.ai-assist-body {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin-top: 8px;
}
.ai-assist-body textarea,
.ai-assist-preview textarea {
  width: 100%;
  box-sizing: border-box;
}
.ai-assist-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.ai-assist-preview {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin-top: 4px;
}
.ai-assist-list {
  margin: 0;
  padding-left: 18px;
  font-size: 12px;
  line-height: 1.6;
  max-height: 160px;
  overflow: auto;
}
.ai-check {
  display: inline-flex;
  align-items: baseline;
  gap: 6px;
  cursor: pointer;
}
.outline-panel {
  height: 100%;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.outline-subtabs {
  flex-shrink: 0;
  display: flex;
  gap: 0;
  margin: 0 0 10px;
  border-radius: var(--radius-pill);
  background: var(--chip-bg);
  box-shadow: var(--shadow-sm);
  overflow: hidden;
}
.outline-subtab {
  flex: 1;
  min-width: 0;
  position: relative;
  display: flex;
  align-items: center;
  justify-content: center;
  margin: 0;
  padding: 8px 12px;
  cursor: pointer;
  font-size: 13px;
  font-weight: 700;
  color: var(--muted);
  background: transparent;
  transition: background 0.15s ease, color 0.15s ease;
}
.outline-subtab input {
  position: absolute;
  opacity: 0;
  width: 0;
  height: 0;
  pointer-events: none;
}
.outline-subtab:hover {
  color: var(--text);
  background: var(--accent-soft);
}
.outline-subtab.is-active {
  color: var(--accent-hover);
  background: var(--accent-soft);
  box-shadow: var(--shadow-nav);
}
.outline-subtab:focus-within {
  outline: 2px solid var(--accent);
  outline-offset: -2px;
}
.outline-map-view {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.outline-layout {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: minmax(0, 1fr) 280px;
  gap: 12px;
  overflow: hidden;
}
.outline-main {
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  display: flex;
  flex-direction: column;
}
.outline-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  padding-right: 4px;
}
.outline-cast {
  min-height: 0;
}
.sub {
  font-size: 14px;
  margin: 18px 0 8px;
}
.map-head {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  align-items: center;
  margin-bottom: 8px;
}
.map-head .sub {
  margin: 0;
  flex: 1;
}
.outline-card {
  margin-top: 14px;
  padding: 16px 18px;
  border: none;
  border-radius: var(--radius-lg);
  background: var(--surface-solid);
  box-shadow: var(--shadow);
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.outline-card .app-btn {
  align-self: flex-start;
}
.ch-summary-area {
  min-height: 4.8em;
  resize: vertical;
  field-sizing: content;
  overflow: auto;
  white-space: pre-wrap;
}
.written-sum {
  font-size: 12px;
  line-height: 1.5;
  margin: 0;
  white-space: pre-wrap;
}
.error {
  color: var(--error);
}
@media (max-width: 960px) {
  .outline-layout {
    grid-template-columns: 1fr;
    overflow-y: auto;
  }
  .outline-cast {
    min-height: 280px;
  }
}
</style>
