<!--
  全书章节搜索：标题 / 章纲 / 正文
  代码路径: kk_novel_ai/src/components/ChapterSearchDialog.vue
-->
<script setup>
import { nextTick, ref, watch } from "vue";
import { invoke } from "../services/tauri.js";
import { appState } from "../stores/appState.js";
import { useToastError } from "../services/toast.js";
import { t } from "../i18n/index.js";

const props = defineProps({
  open: { type: Boolean, default: false },
});
const emit = defineEmits(["close", "select"]);

const error = useToastError();
const query = ref("");
const items = ref([]);
const loading = ref(false);
const searched = ref(false);
const inputRef = ref(null);

watch(
  () => props.open,
  async (open) => {
    if (!open) return;
    query.value = "";
    items.value = [];
    searched.value = false;
    error.value = "";
    await nextTick();
    inputRef.value?.focus();
  }
);

async function run() {
  const q = query.value.trim();
  if (!q) return;
  error.value = "";
  loading.value = true;
  try {
    const r = await invoke("chapters_search", {
      root: appState.projectRoot,
      query: q,
      limit: 50,
    });
    items.value = r.items || [];
    searched.value = true;
  } catch (e) {
    error.value = String(e.message || e);
  } finally {
    loading.value = false;
  }
}

function choose(item) {
  emit("select", item.chapter_id);
  emit("close");
}
</script>

<template>
  <div v-if="open" class="search-mask" @click.self="$emit('close')">
    <section class="search-card">
      <header class="search-head">
        <strong>{{ $t("search.title") }}</strong>
        <span class="muted">{{ $t("search.hint") }}</span>
        <button type="button" class="link-btn" @click="$emit('close')">
          {{ $t("search.close") }}
        </button>
      </header>
      <div class="search-bar">
        <input
          ref="inputRef"
          v-model="query"
          type="text"
          :placeholder="$t('search.placeholder')"
          @keydown.enter.prevent="run"
          @keydown.esc.prevent="$emit('close')"
        />
        <button type="button" class="app-btn app-btn-primary" :disabled="loading || !query.trim()" @click="run">
          {{ loading ? $t("search.searching") : $t("search.search") }}
        </button>
      </div>
      <p v-if="error" class="search-error">{{ error }}</p>
      <div class="search-results">
        <button
          v-for="item in items"
          :key="item.chapter_id"
          type="button"
          class="search-hit"
          @click="choose(item)"
        >
          <strong>{{ item.title }}</strong>
          <span class="search-snippet">{{ item.snippet }}</span>
        </button>
        <p v-if="searched && !items.length && !loading" class="muted">
          {{ $t("search.empty") }}
        </p>
      </div>
    </section>
  </div>
</template>

<style scoped>
.search-mask {
  position: fixed;
  inset: 0;
  z-index: 82;
  display: flex;
  align-items: flex-start;
  justify-content: center;
  padding: 8vh 20px 20px;
  background: rgba(0, 0, 0, 0.45);
}
.search-card {
  width: min(760px, 100%);
  max-height: 72vh;
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 16px 18px;
  border-radius: 16px;
  background: var(--panel, #fff);
  box-shadow: var(--shadow, 0 16px 48px rgba(0, 0, 0, 0.24));
}
.search-head {
  display: flex;
  align-items: baseline;
  gap: 10px;
  flex-wrap: wrap;
}
.search-head .link-btn {
  margin-left: auto;
}
.search-bar {
  display: flex;
  gap: 8px;
}
.search-bar input {
  flex: 1;
  min-width: 0;
  padding: 8px 10px;
  border: 1px solid var(--divider, rgba(127, 127, 127, 0.28));
  border-radius: 9px;
  background: var(--surface, transparent);
  color: inherit;
  font-size: 14px;
}
.search-results {
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.search-hit {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 9px 11px;
  border: none;
  border-radius: 9px;
  background: var(--surface-2, rgba(127, 127, 127, 0.08));
  color: inherit;
  text-align: left;
  cursor: pointer;
}
.search-hit:hover {
  background: var(--surface-3, rgba(127, 127, 127, 0.14));
}
.search-snippet {
  font-size: 12px;
  color: var(--muted);
  line-height: 1.6;
  word-break: break-word;
}
.search-error {
  margin: 0;
  color: var(--danger, #dc2626);
  font-size: 12px;
}
</style>
