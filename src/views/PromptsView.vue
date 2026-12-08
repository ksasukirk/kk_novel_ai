<!--
  提示词管理：用户可编辑全部内置模板，保存后立即生效
  代码路径: kk_novel_ai/src/views/PromptsView.vue
-->
<script setup>
import { computed, onMounted, ref, watch } from "vue";
import { appState } from "../stores/appState.js";
import { t, UI_LOCALES } from "../i18n/index.js";
import {
  listPrompts,
  getPrompt,
  savePrompt,
  resetPrompt,
} from "../services/promptClient.js";
import { appConfirm } from "../services/confirmDialog.js";
import { toastError, toastSuccess } from "../services/toast.js";

const locale = ref(normalizeLocale(appState.settings?.writing_locale));
const rows = ref([]);
const query = ref("");
const selected = ref("");
const detail = ref(null);
const draft = ref("");
const loading = ref(false);
const saving = ref(false);
/** 列表加载失败时直接显示错误与重试，避免整页空白 */
const loadError = ref("");
/** 用户手动切过语言后，不再跟随写作语言自动切换 */
const localeTouched = ref(false);

function normalizeLocale(raw) {
  const v = String(raw || "").trim();
  return UI_LOCALES.some((loc) => loc.id === v) ? v : "zh-CN";
}

const dirty = computed(
  () => !!detail.value && draft.value !== (detail.value.effective_text || "")
);

const variablesOf = (text) => {
  const out = [];
  const src = String(text || "");
  let rest = src;
  while (true) {
    const start = rest.indexOf("{{");
    if (start < 0) break;
    const after = rest.slice(start + 2);
    const end = after.indexOf("}}");
    if (end < 0) break;
    const name = after.slice(0, end).trim();
    if (name && !out.includes(name)) out.push(name);
    rest = after.slice(end + 2);
  }
  return out;
};

const draftVars = computed(() => variablesOf(draft.value));
const defaultVars = computed(() => (detail.value && detail.value.variables) || []);
const missingVars = computed(() =>
  defaultVars.value.filter((v) => !draftVars.value.includes(v))
);
const extraVars = computed(() =>
  draftVars.value.filter((v) => !defaultVars.value.includes(v))
);

const filteredRows = computed(() => {
  const q = query.value.trim().toLowerCase();
  if (!q) return rows.value;
  return rows.value.filter(
    (r) =>
      r.name.toLowerCase().includes(q) ||
      r.label.toLowerCase().includes(q) ||
      r.description.toLowerCase().includes(q)
  );
});

const groupedRows = computed(() => {
  const map = new Map();
  for (const row of filteredRows.value) {
    if (!map.has(row.group)) map.set(row.group, []);
    map.get(row.group).push(row);
  }
  return [...map.entries()].map(([group, items]) => ({ group, items }));
});

const current = computed(
  () => rows.value.find((r) => r.name === selected.value) || null
);

const overrideCount = computed(() => rows.value.filter((r) => r.overridden).length);

const charCount = computed(() => [...draft.value].length);

async function loadList(prefer = "") {
  loading.value = true;
  loadError.value = "";
  try {
    rows.value = await listPrompts(locale.value);
    const name =
      prefer && rows.value.some((r) => r.name === prefer)
        ? prefer
        : (rows.value[0] && rows.value[0].name) || "";
    if (name) {
      try {
        await loadDetail(name);
      } catch (e) {
        // 列表已拿到，单条详情失败只提示，不清空列表。
        detail.value = null;
        draft.value = "";
        selected.value = "";
        toastError(String(e.message || e));
      }
    } else {
      selected.value = "";
      detail.value = null;
      draft.value = "";
    }
  } catch (e) {
    rows.value = [];
    selected.value = "";
    detail.value = null;
    draft.value = "";
    loadError.value = String(e.message || e);
    toastError(String(e.message || e));
  } finally {
    loading.value = false;
  }
}

async function loadDetail(name) {
  if (!name) return;
  const res = await getPrompt(name, locale.value);
  if (!res) throw new Error(t("prompts.loadFailed", { msg: name }));
  detail.value = res;
  draft.value = res.effective_text || "";
  selected.value = name;
}

async function selectPrompt(name) {
  if (name === selected.value) return;
  if (dirty.value) {
    const ok = await appConfirm(t("prompts.discardQ"), {
      title: t("prompts.discardTitle"),
      confirmText: t("prompts.discard"),
      cancelText: t("prompts.keepEditing"),
      danger: true,
    });
    if (!ok) return;
  }
  try {
    await loadDetail(name);
  } catch (e) {
    toastError(String(e.message || e));
  }
}

async function onLocaleChange(e) {
  const next = normalizeLocale(e.target.value);
  if (dirty.value) {
    const ok = await appConfirm(t("prompts.discardQ"), {
      title: t("prompts.discardTitle"),
      confirmText: t("prompts.discard"),
      cancelText: t("prompts.keepEditing"),
      danger: true,
    });
    if (!ok) {
      e.target.value = locale.value;
      return;
    }
  }
  localeTouched.value = true;
  locale.value = next;
  selected.value = "";
  detail.value = null;
  draft.value = "";
  await loadList();
}

async function onSave() {
  if (!detail.value || saving.value) return;
  saving.value = true;
  try {
    const res = await savePrompt(detail.value.name, locale.value, draft.value);
    if (!res) throw new Error(t("prompts.loadFailed", { msg: detail.value.name }));
    detail.value = res;
    draft.value = res.effective_text || "";
    const name = res.name;
    rows.value = await listPrompts(locale.value);
    selected.value = name;
    loadError.value = "";
    toastSuccess(t("prompts.saved"));
  } catch (e) {
    toastError(String(e.message || e));
  } finally {
    saving.value = false;
  }
}

async function onReset() {
  if (!detail.value || saving.value) return;
  const ok = await appConfirm(t("prompts.resetQ", { name: detail.value.name }), {
    title: t("prompts.resetTitle"),
    confirmText: t("prompts.reset"),
    cancelText: t("common.cancel"),
    danger: true,
  });
  if (!ok) return;
  saving.value = true;
  try {
    const res = await resetPrompt(detail.value.name, locale.value);
    if (!res) throw new Error(t("prompts.loadFailed", { msg: detail.value.name }));
    detail.value = res;
    draft.value = res.effective_text || "";
    rows.value = await listPrompts(locale.value);
    toastSuccess(t("prompts.resetDone"));
  } catch (e) {
    toastError(String(e.message || e));
  } finally {
    saving.value = false;
  }
}

function loadDefaultIntoEditor() {
  if (!detail.value) return;
  draft.value = detail.value.default_text;
}

function onKeydown(e) {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
    e.preventDefault();
    void onSave();
  }
}

// 设置加载晚于页面挂载时，跟随写作语言；用户手动切过语言后不再跟随。
watch(
  () => appState.settings?.writing_locale,
  (raw) => {
    if (localeTouched.value || dirty.value) return;
    const next = normalizeLocale(raw);
    if (!next || next === locale.value) return;
    locale.value = next;
    selected.value = "";
    detail.value = null;
    draft.value = "";
    void loadList();
  }
);

onMounted(() => loadList());
</script>

<template>
  <section class="panel prompts-panel">
    <h1 class="panel-heading">{{ $t("prompts.title") }}</h1>
    <p class="muted">{{ $t("prompts.intro") }}</p>

    <div v-if="loadError" class="prompt-load-error" role="alert">
      <span class="prompt-load-error-text">
        {{ $t("prompts.loadFailed", { msg: loadError }) }}
      </span>
      <button type="button" class="app-btn" :disabled="loading" @click="loadList(selected)">
        {{ $t("prompts.retry") }}
      </button>
    </div>

    <div class="prompts-toolbar">
      <div class="field prompts-locale">
        <label class="field-label">{{ $t("prompts.locale") }}</label>
        <select :value="locale" @change="onLocaleChange">
          <option v-for="loc in UI_LOCALES" :key="loc.id" :value="loc.id">
            {{ loc.native }}
          </option>
        </select>
      </div>
      <div class="field prompts-search">
        <label class="field-label">{{ $t("prompts.search") }}</label>
        <input v-model="query" type="search" :placeholder="$t('prompts.searchHint')" />
      </div>
      <div class="prompts-status">
        <span v-if="current && current.overridden" class="badge badge-over">
          {{ $t("prompts.overridden") }}
        </span>
        <span v-else class="badge">{{ $t("prompts.builtin") }}</span>
        <span v-if="dirty" class="badge badge-dirty">{{ $t("prompts.unsaved") }}</span>
      </div>
    </div>

    <div class="prompts-layout">
      <aside class="prompts-list" :aria-busy="loading">
        <div v-if="rows.length" class="prompts-list-head">
          <span>{{ $t("prompts.count", { n: rows.length }) }}</span>
          <span v-if="overrideCount" class="badge badge-over">
            {{ $t("prompts.overriddenCount", { n: overrideCount }) }}
          </span>
        </div>
        <div v-for="group in groupedRows" :key="group.group" class="prompt-group">
          <div class="prompt-group-title">{{ group.group }}</div>
          <button
            v-for="row in group.items"
            :key="row.name"
            type="button"
            class="prompt-item"
            :class="{ active: row.name === selected }"
            @click="selectPrompt(row.name)"
          >
            <span class="prompt-item-main">
              <span class="prompt-item-label">{{ row.label }}</span>
              <span class="prompt-item-file">{{ row.name }}</span>
            </span>
            <span v-if="row.overridden" class="prompt-dot" :title="$t('prompts.overridden')"></span>
          </button>
        </div>
        <p v-if="!groupedRows.length && !loading" class="muted pad">{{ $t("prompts.empty") }}</p>
      </aside>

      <div v-if="detail" class="prompts-editor">
        <div class="prompt-head">
          <div>
            <h2 class="prompt-title">{{ detail.label }}</h2>
            <p class="prompt-desc">{{ detail.description }}</p>
            <p class="prompt-path">{{ detail.path }}</p>
          </div>
          <div class="prompt-head-meta">
            <span class="muted">{{ $t("prompts.chars", { n: charCount }) }}</span>
          </div>
        </div>

        <div class="prompt-vars">
          <span class="prompt-vars-label">{{ $t("prompts.variables") }}</span>
          <code v-for="v in draftVars" :key="v" class="prompt-var">{{ v }}</code>
          <span v-if="!draftVars.length" class="muted">{{ $t("prompts.noVariables") }}</span>
        </div>

        <p v-if="missingVars.length" class="prompt-warn">
          {{ $t("prompts.missingVars") }}
          <code v-for="v in missingVars" :key="v">{{ v }}</code>
        </p>
        <p v-if="extraVars.length" class="prompt-warn prompt-warn-soft">
          {{ $t("prompts.extraVars") }}
          <code v-for="v in extraVars" :key="v">{{ v }}</code>
        </p>

        <textarea
          v-model="draft"
          class="prompt-textarea"
          spellcheck="false"
          @keydown="onKeydown"
        ></textarea>

        <div class="prompt-actions">
          <button type="button" class="app-btn app-btn-primary" :disabled="saving || !dirty" @click="onSave">
            {{ saving ? $t("prompts.saving") : $t("prompts.save") }}
          </button>
          <button type="button" class="app-btn" :disabled="saving" @click="loadDefaultIntoEditor">
            {{ $t("prompts.loadDefault") }}
          </button>
          <button type="button" class="app-btn" :disabled="saving || !detail.overridden" @click="onReset">
            {{ $t("prompts.reset") }}
          </button>
          <span class="muted prompt-save-hint">{{ $t("prompts.saveHint") }}</span>
        </div>
      </div>

      <div v-else-if="!loading" class="prompts-editor prompts-editor-empty">
        <p class="muted">{{ $t("prompts.pickHint") }}</p>
      </div>
    </div>
  </section>
</template>

<style scoped>
.prompts-panel {
  min-height: 70vh;
}

.prompts-toolbar {
  display: flex;
  align-items: flex-end;
  gap: 12px;
  flex-wrap: wrap;
  margin: 14px 0 16px;
}

.prompt-load-error {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
  margin: 12px 0 0;
  padding: 10px 12px;
  border-radius: 12px;
  background: rgba(239, 68, 68, 0.12);
  color: #b91c1c;
  font-size: 13px;
}

.prompt-load-error-text {
  min-width: 0;
  word-break: break-word;
}

.prompts-locale {
  width: 160px;
}

.prompts-search {
  flex: 1;
  min-width: 220px;
}

.prompts-status {
  display: flex;
  gap: 6px;
  padding-bottom: 4px;
}

.badge {
  display: inline-flex;
  align-items: center;
  height: 24px;
  padding: 0 10px;
  border-radius: 999px;
  background: var(--surface-2, rgba(127, 127, 127, 0.12));
  color: var(--muted, #666);
  font-size: 12px;
}

.badge-over {
  background: rgba(244, 114, 182, 0.16);
  color: var(--accent, #db2777);
}

.badge-dirty {
  background: rgba(245, 158, 11, 0.18);
  color: #b45309;
}

.prompts-layout {
  display: grid;
  grid-template-columns: minmax(220px, 280px) minmax(0, 1fr);
  gap: 16px;
  align-items: start;
}

.prompts-list {
  max-height: 62vh;
  overflow: auto;
  padding: 8px;
  border-radius: 14px;
  background: var(--surface-2, rgba(127, 127, 127, 0.08));
}

.prompts-list-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 2px 8px 8px;
  font-size: 12px;
  color: var(--muted, #666);
}

.prompt-group + .prompt-group {
  margin-top: 10px;
}

.prompt-group-title {
  padding: 6px 8px;
  font-size: 12px;
  font-weight: 600;
  color: var(--muted, #666);
  letter-spacing: 0.04em;
}

.prompt-item {
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 8px 10px;
  border: 0;
  border-radius: 10px;
  background: transparent;
  color: inherit;
  text-align: left;
  cursor: pointer;
}

.prompt-item:hover {
  background: var(--surface-3, rgba(127, 127, 127, 0.12));
}

.prompt-item.active {
  background: var(--panel, #fff);
  box-shadow: var(--shadow-sm, 0 1px 2px rgba(0, 0, 0, 0.08));
}

.prompt-item-main {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.prompt-item-label {
  font-size: 13px;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.prompt-item-file {
  font-size: 11px;
  color: var(--muted, #888);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.prompt-dot {
  width: 7px;
  height: 7px;
  flex-shrink: 0;
  border-radius: 50%;
  background: var(--accent, #db2777);
}

.prompts-editor {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.prompts-editor-empty {
  align-items: center;
  justify-content: center;
  min-height: 40vh;
}

.prompt-head {
  display: flex;
  justify-content: space-between;
  gap: 12px;
}

.prompt-title {
  margin: 0;
  font-size: 18px;
}

.prompt-desc {
  margin: 4px 0;
  color: var(--muted, #666);
  font-size: 13px;
}

.prompt-path {
  margin: 0;
  font-family: ui-monospace, SFMono-Regular, Consolas, monospace;
  font-size: 11px;
  color: var(--muted, #888);
  word-break: break-all;
}

.prompt-vars {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  font-size: 12px;
}

.prompt-vars-label {
  color: var(--muted, #666);
}

.prompt-var,
.prompt-warn code {
  padding: 2px 6px;
  border-radius: 6px;
  background: var(--surface-2, rgba(127, 127, 127, 0.12));
  font-family: ui-monospace, SFMono-Regular, Consolas, monospace;
  font-size: 11px;
}

.prompt-warn {
  margin: 0;
  padding: 8px 10px;
  border-radius: 10px;
  background: rgba(239, 68, 68, 0.1);
  color: #b91c1c;
  font-size: 12px;
}

.prompt-warn-soft {
  background: rgba(245, 158, 11, 0.12);
  color: #b45309;
}

.prompt-textarea {
  width: 100%;
  min-height: 36vh;
  resize: vertical;
  padding: 12px 14px;
  border-radius: 12px;
  border: 1px solid var(--border, rgba(127, 127, 127, 0.24));
  background: var(--panel, #fff);
  color: inherit;
  font-family: ui-monospace, SFMono-Regular, Consolas, monospace;
  font-size: 12.5px;
  line-height: 1.6;
  tab-size: 2;
}

.prompt-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.prompt-save-hint {
  font-size: 12px;
}

.pad {
  padding: 10px;
}

@media (max-width: 860px) {
  .prompts-layout {
    grid-template-columns: 1fr;
  }
  .prompts-list {
    max-height: 34vh;
  }
}
</style>
