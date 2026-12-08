<!--
  写作页顶部：本章合同状态 + 一键按合同写作（合同 → 正文 → 审计 → 修复 → 提交）
  代码路径: kk_novel_ai/src/components/ChapterFlowBar.vue
-->
<script setup>
import { computed, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { appState } from "../stores/appState.js";
import {
  getLongformContract,
  getLongformQuality,
  listLongformPlans,
} from "../services/longformClient.js";
import { writeChapterFromContract } from "../services/longformChapter.js";
import { generateChapterContract } from "../services/longformPlan.js";
import { loadChapter } from "../services/projectClient.js";
import { appConfirm } from "../services/confirmDialog.js";
import { toastError, toastSuccess, toastWarning } from "../services/toast.js";

const { t } = useI18n();
const record = ref(null);
const quality = ref(null);
const busy = ref(false);
const genBusy = ref(false);
const step = ref("");
let seq = 0;

const ready = computed(
  () =>
    !!appState.projectRoot &&
    !!appState.chapterId &&
    !!appState.project &&
    appState.project.kind === "novel"
);
const contractReady = computed(() => !!(record.value && record.value.contract));
const statusLabel = computed(() => {
  if (!record.value) return t("flow.contractNone");
  if (record.value.status === "blocked") return t("flow.contractBlocked");
  return t("flow.contractReady");
});
const qualityLabel = computed(() => {
  const v = quality.value && quality.value.verdict;
  if (v === "pass") return t("flow.qualityPass");
  if (v === "blocked") return t("flow.qualityBlocked");
  return t("flow.qualityNone");
});
const qualityOk = computed(() => (quality.value && quality.value.verdict) === "pass");

async function refresh() {
  const token = ++seq;
  record.value = null;
  quality.value = null;
  if (!ready.value) return;
  const root = appState.projectRoot;
  const cid = appState.chapterId;
  const [c, q] = await Promise.all([
    getLongformContract(root, cid).catch(() => null),
    getLongformQuality(root, cid).catch(() => null),
  ]);
  if (token !== seq) return;
  record.value = c;
  quality.value = q;
}

watch(
  () => [appState.projectRoot, appState.chapterId],
  () => {
    if (!busy.value) void refresh();
  },
  { immediate: true }
);

function goPlan() {
  appState.planTab = "engine";
  appState.activeNav = "plan";
}

async function onGenerateContract() {
  if (genBusy.value || !ready.value) return;
  genBusy.value = true;
  step.value = t("flow.generatingContract");
  try {
    const plans = await listLongformPlans(appState.projectRoot, "arc");
    const arc = plans.length ? plans[plans.length - 1] : null;
    if (!arc) {
      toastWarning(t("flow.needArcPlan"));
      appState.planTab = "engine";
      appState.activeNav = "plan";
      return;
    }
    const r = await generateChapterContract({
      chapterId: appState.chapterId,
      arcPlan: arc,
    });
    const cost = Number((r && r.cost) || 0);
    toastSuccess(
      cost > 0
        ? t("flow.contractDoneCost", { cost: cost.toFixed(4) })
        : t("flow.contractDone")
    );
    await refresh();
  } catch (e) {
    toastError(String(e.message || e));
  } finally {
    genBusy.value = false;
    step.value = "";
  }
}

async function onWrite() {
  if (busy.value || !ready.value) return;
  if (!contractReady.value) {
    toastWarning(t("flow.needContract"));
    return;
  }
  busy.value = true;
  step.value = t("flow.preparing");
  try {
    const cid = appState.chapterId;
    let force = false;
    let r = await writeChapterFromContract({
      chapterId: cid,
      force,
      onStep: (msg) => {
        step.value = msg;
      },
    });
    if (r && r.needConfirm) {
      const ok = await appConfirm(t("flow.rewriteQ"), {
        title: t("flow.write"),
        confirmText: t("common.confirm"),
        cancelText: t("common.cancel"),
        danger: true,
      });
      if (!ok) return;
      force = true;
      r = await writeChapterFromContract({
        chapterId: cid,
        force,
        onStep: (msg) => {
          step.value = msg;
        },
      });
    }
    if (r && r.ok) {
      await loadChapter(cid);
      toastSuccess(t("flow.done"));
      await refresh();
    } else if (r && r.blocked) {
      toastWarning(t("flow.blocked"));
      await refresh();
    }
  } catch (e) {
    toastError(String(e.message || e));
  } finally {
    busy.value = false;
    step.value = "";
  }
}
</script>

<template>
  <div v-if="ready" class="chapter-flow-bar">
    <span class="flow-chip" :class="contractReady ? 'is-ok' : 'is-warn'">{{ statusLabel }}</span>
    <span class="flow-chip" :class="qualityOk ? 'is-ok' : 'is-muted'">
      {{ qualityLabel }}
    </span>
    <span v-if="step" class="flow-step">{{ step }}</span>
    <span class="flow-spacer" />
    <button type="button" class="flow-btn" :disabled="busy" @click="goPlan">
      {{ t("flow.plan") }}
    </button>
    <button
      v-if="!contractReady"
      type="button"
      class="flow-btn flow-btn-primary"
      :disabled="busy || genBusy"
      @click="onGenerateContract"
    >
      {{ genBusy ? t("flow.generatingContract") : t("flow.generateContract") }}
    </button>
    <button
      type="button"
      class="flow-btn flow-btn-primary"
      :disabled="busy || !contractReady"
      :title="contractReady ? t('flow.writeHint') : t('flow.needContract')"
      @click="onWrite"
    >
      {{ busy ? t("flow.running") : t("flow.write") }}
    </button>
  </div>
</template>

<style scoped>
.chapter-flow-bar {
  position: sticky;
  top: 0;
  z-index: 6;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 10px;
  margin: 0 10px 8px;
  border-radius: 12px;
  background: var(--content, rgba(255, 255, 255, 0.92));
  box-shadow: var(--shadow-sm, 0 1px 2px rgba(0, 0, 0, 0.08));
  font-size: 12px;
}
.flow-chip {
  padding: 3px 8px;
  border-radius: 999px;
  background: rgba(127, 127, 127, 0.12);
  white-space: nowrap;
}
.flow-chip.is-ok {
  color: var(--success, #15803d);
  background: rgba(34, 197, 94, 0.14);
}
.flow-chip.is-warn {
  color: var(--warning, #b45309);
  background: rgba(245, 158, 11, 0.16);
}
.flow-chip.is-muted {
  color: var(--muted);
}
.flow-step {
  color: var(--muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 36%;
}
.flow-spacer {
  flex: 1;
}
.flow-btn {
  border: none;
  border-radius: 10px;
  padding: 5px 12px;
  font-size: 12px;
  cursor: pointer;
  background: rgba(127, 127, 127, 0.12);
  color: inherit;
  white-space: nowrap;
}
.flow-btn:disabled {
  opacity: 0.5;
  cursor: default;
}
.flow-btn-primary {
  background: var(--accent, #f472b6);
  color: #fff;
}
@media (max-width: 720px) {
  .chapter-flow-bar {
    margin: 0 4px 6px;
    gap: 6px;
  }
  .flow-step {
    display: none;
  }
}
</style>
