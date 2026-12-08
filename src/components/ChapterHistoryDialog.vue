<!--
  章节历史快照：查看 / 恢复 AI 写入前的正文
  代码路径: kk_novel_ai/src/components/ChapterHistoryDialog.vue
-->
<script setup>
import { computed, ref, watch } from "vue";
import { invoke } from "../services/tauri.js";
import { appState } from "../stores/appState.js";
import { appConfirm } from "../services/confirmDialog.js";
import { toastSuccess, useToastError } from "../services/toast.js";
import { t } from "../i18n/index.js";

const props = defineProps({
  open: { type: Boolean, default: false },
  chapterId: { type: String, default: "" },
});
const emit = defineEmits(["close", "restored"]);

const error = useToastError();
const items = ref([]);
const active = ref(null);
const content = ref("");
const loading = ref(false);
const restoring = ref(false);
const clearing = ref(false);

const canRestore = computed(() => !!active.value && !!props.chapterId);

watch(
  () => [props.open, props.chapterId],
  async ([open, cid]) => {
    if (!open || !cid) return;
    await load();
  },
  { immediate: true }
);

async function load() {
  error.value = "";
  loading.value = true;
  items.value = [];
  active.value = null;
  content.value = "";
  try {
    const r = await invoke("chapter_history_list", {
      root: appState.projectRoot,
      chapterId: props.chapterId,
    });
    items.value = r.items || [];
    if (items.value.length) await pick(items.value[0]);
  } catch (e) {
    error.value = String(e.message || e);
  } finally {
    loading.value = false;
  }
}

async function pick(item) {
  if (!item) return;
  error.value = "";
  try {
    const r = await invoke("chapter_history_read", {
      root: appState.projectRoot,
      chapterId: props.chapterId,
      name: item.name,
    });
    active.value = item;
    content.value = r.content || "";
  } catch (e) {
    error.value = String(e.message || e);
  }
}

async function onRestore() {
  if (!canRestore.value || restoring.value) return;
  const ok = await appConfirm(t("history.confirm"), {
    title: t("history.restore"),
    confirmText: t("history.restore"),
    cancelText: t("common.cancel"),
    danger: true,
  });
  if (!ok) return;
  restoring.value = true;
  error.value = "";
  try {
    await invoke("chapter_history_restore", {
      root: appState.projectRoot,
      chapterId: props.chapterId,
      name: active.value.name,
    });
    toastSuccess(t("history.done"));
    emit("restored");
    emit("close");
  } catch (e) {
    error.value = String(e.message || e);
  } finally {
    restoring.value = false;
  }
}

async function onClear() {
  if (clearing.value) return;
  const ok = await appConfirm(t("history.clearQ"), {
    title: t("history.clear"),
    confirmText: t("history.clear"),
    cancelText: t("common.cancel"),
    danger: true,
  });
  if (!ok) return;
  clearing.value = true;
  error.value = "";
  try {
    await invoke("chapter_history_clear", {
      root: appState.projectRoot,
      chapterId: props.chapterId,
    });
    toastSuccess(t("history.cleared"));
    await load();
  } catch (e) {
    error.value = String(e.message || e);
  } finally {
    clearing.value = false;
  }
}

function formatBytes(n) {
  const v = Number(n || 0);
  if (v >= 1024) return `${(v / 1024).toFixed(1)} KB`;
  return `${v} B`;
}
</script>

<template>
  <div v-if="open" class="history-mask" @click.self="$emit('close')">
    <section class="history-card">
      <header class="history-head">
        <strong>{{ $t("history.title") }}</strong>
        <span class="muted">{{ $t("history.hint") }}</span>
        <button type="button" class="link-btn" @click="$emit('close')">
          {{ $t("history.close") }}
        </button>
      </header>
      <p v-if="error" class="history-error">{{ error }}</p>
      <p v-if="loading" class="muted">{{ $t("history.loading") }}</p>
      <div v-else-if="!items.length" class="muted">{{ $t("history.empty") }}</div>
      <div v-else class="history-body">
        <aside class="history-list">
          <button
            v-for="item in items"
            :key="item.name"
            type="button"
            class="history-item"
            :class="{ active: active && active.name === item.name }"
            @click="pick(item)"
          >
            <span>{{ item.ts }}</span>
            <span class="muted">{{ formatBytes(item.bytes) }}</span>
          </button>
        </aside>
        <pre class="history-preview">{{ content }}</pre>
      </div>
      <footer class="history-foot">
        <span class="muted">{{ $t("history.privacy") }}</span>
        <button
          type="button"
          class="app-btn"
          :disabled="clearing || !items.length"
          @click="onClear"
        >
          {{ clearing ? $t("history.clearing") : $t("history.clear") }}
        </button>
        <button
          type="button"
          class="app-btn app-btn-primary"
          :disabled="!canRestore || restoring"
          @click="onRestore"
        >
          {{ restoring ? $t("history.restoring") : $t("history.restore") }}
        </button>
      </footer>
    </section>
  </div>
</template>

<style scoped>
.history-mask {
  position: fixed;
  inset: 0;
  z-index: 80;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 24px;
  background: rgba(0, 0, 0, 0.45);
}
.history-card {
  width: min(920px, 100%);
  height: min(640px, 100%);
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 16px 18px;
  border-radius: 16px;
  background: var(--panel, #fff);
  box-shadow: var(--shadow, 0 16px 48px rgba(0, 0, 0, 0.24));
}
.history-head {
  display: flex;
  align-items: baseline;
  gap: 10px;
  flex-wrap: wrap;
}
.history-head .link-btn {
  margin-left: auto;
}
.history-body {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: 190px minmax(0, 1fr);
  gap: 12px;
}
.history-list {
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding-right: 4px;
}
.history-item {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  padding: 7px 9px;
  border: none;
  border-radius: 8px;
  background: var(--surface-2, rgba(127, 127, 127, 0.08));
  color: inherit;
  font-size: 12px;
  text-align: left;
  cursor: pointer;
}
.history-item.active {
  background: var(--accent, #f472b6);
  color: #fff;
}
.history-preview {
  margin: 0;
  overflow: auto;
  padding: 12px;
  border-radius: 10px;
  background: var(--surface-2, rgba(127, 127, 127, 0.06));
  font-size: 13px;
  line-height: 1.7;
  white-space: pre-wrap;
  word-break: break-word;
}
.history-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}
.history-error {
  margin: 0;
  color: var(--danger, #dc2626);
  font-size: 12px;
}
@media (max-width: 720px) {
  .history-mask {
    padding: 10px;
  }
  .history-body {
    grid-template-columns: 1fr;
  }
  .history-list {
    max-height: 140px;
  }
}
</style>
