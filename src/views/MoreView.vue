<!--
  更多：低频工具入口（知识库/对话/分析/日志/提示词/设置）
  代码路径: kk_novel_ai/src/views/MoreView.vue
-->
<script setup>
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import { appState } from "../stores/appState.js";

const { t } = useI18n();
const items = computed(() => [
  { id: "knowledge", hint: t("more.hintKnowledge") },
  { id: "chat", hint: t("more.hintChat") },
  { id: "analytics", hint: t("more.hintAnalytics") },
  { id: "log", hint: t("more.hintLog") },
  { id: "prompts", hint: t("more.hintPrompts") },
]);

function open(id) {
  appState.activeNav = id;
}
</script>

<template>
  <section class="panel">
    <h1 class="panel-heading">{{ t("more.title") }}</h1>
    <p class="muted">{{ t("more.intro") }}</p>
    <div class="more-grid">
      <button
        v-for="it in items"
        :key="it.id"
        type="button"
        class="more-card"
        @click="open(it.id)"
      >
        <span class="more-card-title">{{ t(`nav.${it.id}`) }}</span>
        <span class="more-card-hint">{{ it.hint }}</span>
      </button>
    </div>
  </section>
</template>

<style scoped>
.more-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
  gap: 12px;
  margin-top: 16px;
}
.more-card {
  display: flex;
  flex-direction: column;
  gap: 6px;
  align-items: flex-start;
  text-align: left;
  padding: 16px;
  border: none;
  border-radius: var(--radius-md, 14px);
  background: var(--surface-2, rgba(127, 127, 127, 0.08));
  color: inherit;
  cursor: pointer;
  box-shadow: var(--shadow-sm, 0 1px 2px rgba(0, 0, 0, 0.08));
}
.more-card:hover {
  background: var(--surface-3, rgba(127, 127, 127, 0.14));
}
.more-card-title {
  font-weight: 700;
  font-size: 15px;
}
.more-card-hint {
  font-size: 12px;
  color: var(--muted);
  line-height: 1.5;
}
</style>
