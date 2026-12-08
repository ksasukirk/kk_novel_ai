<!--
  规划：全书大纲 + 长篇引擎（卷/弧/合同/队列）合并为一个入口
  代码路径: kk_novel_ai/src/views/PlanningView.vue
-->
<script setup>
import { computed, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { appState } from "../stores/appState.js";
import OutlineView from "./OutlineView.vue";
import LongformView from "./LongformView.vue";

const { t } = useI18n();
const tab = ref(appState.planTab === "engine" ? "engine" : "outline");
const tabs = computed(() => [
  { id: "outline", label: t("nav.outline") },
  { id: "engine", label: t("nav.longform") },
]);

watch(
  () => appState.planTab,
  (v) => {
    tab.value = v === "engine" ? "engine" : "outline";
  }
);

function setTab(id) {
  tab.value = id;
  appState.planTab = id;
}
</script>

<template>
  <div class="hub-page">
    <div class="hub-tabs tabs">
      <button
        v-for="x in tabs"
        :key="x.id"
        type="button"
        class="chip"
        :class="{ 'chip-active': tab === x.id }"
        @click="setTab(x.id)"
      >
        {{ x.label }}
      </button>
    </div>
    <div class="hub-body">
      <KeepAlive>
        <component :is="tab === 'outline' ? OutlineView : LongformView" :key="tab" />
      </KeepAlive>
    </div>
  </div>
</template>

<style scoped>
.hub-page {
  display: flex;
  flex-direction: column;
  gap: 10px;
  height: 100%;
  min-height: 0;
}
.hub-tabs {
  position: sticky;
  top: 0;
  z-index: 3;
  padding: 2px 2px 8px;
  background: var(--content, transparent);
}
.hub-body {
  flex: 1;
  min-height: 0;
  overflow: auto;
}
</style>
