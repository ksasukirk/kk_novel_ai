<!--
  设定：角色定义 / 设定 / 总谱 / 情节库 合并为一个入口
  代码路径: kk_novel_ai/src/views/LoreHubView.vue
-->
<script setup>
import { computed, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { appState } from "../stores/appState.js";
import CharacterRosterView from "./CharacterRosterView.vue";
import LoreView from "./LoreView.vue";
import StoryView from "./StoryView.vue";
import TropeLibraryView from "./TropeLibraryView.vue";

const { t } = useI18n();
const tab = ref(appState.loreTab || "characters");
const tabs = computed(() => [
  { id: "characters", label: t("nav.characters") },
  { id: "lore", label: t("nav.lore") },
  { id: "story", label: t("nav.story") },
  { id: "tropes", label: t("nav.tropes") },
]);
const views = {
  characters: CharacterRosterView,
  lore: LoreView,
  story: StoryView,
  tropes: TropeLibraryView,
};
const view = computed(() => views[tab.value] || CharacterRosterView);

watch(
  () => appState.loreTab,
  (v) => {
    if (v && v !== tab.value) tab.value = v;
  }
);

function setTab(id) {
  tab.value = id;
  appState.loreTab = id;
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
        <component :is="view" :key="tab" />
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
