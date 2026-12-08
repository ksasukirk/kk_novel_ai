<!--
  长篇生成：目标规模、题材、规划窗口、合同进度
  代码路径: kk_novel_ai/src/views/LongformView.vue
-->
<script setup>
import { computed, onMounted, ref, watch } from "vue";
import { appState } from "../stores/appState.js";
import { t } from "../i18n/index.js";
import { toastError, toastSuccess, toastWarning } from "../services/toast.js";
import { appConfirm } from "../services/confirmDialog.js";
import {
  getLongformConfig,
  saveLongformConfig,
  getLongformProgress,
  listLongformContracts,
  listLongformPlans,
  getLongformQuality,
  getLongformMetrics,
  probeLongform,
  clearLongformChapterState,
  rollbackLongformTo,
} from "../services/longformClient.js";
import {
  generateVolumePlan,
  generateArcPlan,
  generateChapterContract,
  generateOpening,
} from "../services/longformPlan.js";
import {
  loadStateSummary,
  extractChapterState,
} from "../services/longformState.js";
import { writeChapterFromContract } from "../services/longformChapter.js";
import {
  longformQueueState,
  longformQueueRestore,
  startLongformQueue,
  pauseLongformQueue,
  resumeLongformQueue,
  cancelLongformQueue,
} from "../services/longformQueue.js";

const GENRE_PACKS = [
  { id: "auto", zh: "自动 / 不限", en: "Auto / any", ja: "自動 / 不限" },
  { id: "xuanhuan", zh: "玄幻", en: "Xuanhuan", ja: "玄幻" },
  { id: "xianxia", zh: "仙侠", en: "Xianxia", ja: "仙侠" },
  { id: "dushi", zh: "都市", en: "Urban", ja: "都市" },
  { id: "kehuan", zh: "科幻", en: "Sci-fi", ja: "SF" },
  { id: "yanqing", zh: "言情", en: "Romance", ja: "恋愛" },
];

const CADENCES = [
  { id: "daily_1", zh: "日更 1 章", en: "1 chapter/day", ja: "毎日 1 章" },
  { id: "daily_2", zh: "日更 2 章", en: "2 chapters/day", ja: "毎日 2 章" },
  { id: "daily_3", zh: "日更 3 章", en: "3 chapters/day", ja: "毎日 3 章" },
  { id: "weekly_5", zh: "周更 5 章", en: "5 chapters/week", ja: "週 5 章" },
];

const config = ref(null);
const progress = ref(null);
const contracts = ref([]);
const plans = ref([]);
const stateSummary = ref(null);
const stateBusy = ref(false);
const stateClearBusy = ref(false);
const stateRollbackBusy = ref(false);
const pipelineBusy = ref(false);
const pipelineMsg = ref("");
const auditReport = ref(null);
const savedQuality = ref(null);
const queueLimit = ref(5);
const benchmarkLimit = ref(10);
const benchmarkResult = ref(null);
const metrics = ref(null);
const probeKind = ref("where");
const probeQuery = ref("");
const probeResult = ref(null);
const probeBusy = ref(false);
const loading = ref(false);
const saving = ref(false);
const dirty = ref(false);
const busy = ref("");
const stepMsg = ref("");
const planInstruction = ref("");

const locale = computed(() => appState.settings?.ui_locale || "zh-CN");
const isZh = computed(() => locale.value === "zh-CN");
const isJa = computed(() => locale.value === "ja");
const label = (row) => (isZh.value ? row.zh : isJa.value ? row.ja : row.en);

const chapterTitle = (id) => {
  const ch = ((appState.project && appState.project.chapters) || []).find(
    (c) => c.id === id
  );
  return (ch && ch.title) || id;
};

const chapterRatio = computed(() =>
  progress.value ? Math.round((progress.value.chapter_ratio || 0) * 100) : 0
);
const wordRatio = computed(() =>
  progress.value ? Math.round((progress.value.word_ratio || 0) * 100) : 0
);

const latestVolume = computed(
  () => plans.value.find((p) => p.kind === "volume") || null
);
const latestArc = computed(
  () => plans.value.find((p) => p.kind === "arc") || null
);
const currentContract = computed(
  () =>
    contracts.value.find((row) => row.chapter_id === appState.chapterId) || null
);
const auditIssues = computed(() => {
  const a = auditReport.value;
  if (!a) return [];
  const p0 = Array.isArray(a.p0) ? a.p0 : [];
  const p1 = Array.isArray(a.p1) ? a.p1 : [];
  return [...p0, ...p1];
});
const auditScores = computed(() => {
  const p2 = auditReport.value && auditReport.value.p2;
  return p2 && typeof p2 === "object" ? Object.entries(p2) : [];
});
const pacingMetrics = computed(() => {
  const p = auditReport.value && auditReport.value.pacing;
  return p && p.metrics ? p.metrics : null;
});

const queuePercent = computed(() => {
  if (!longformQueueState.total) return 0;
  return Math.round(
    ((longformQueueState.done + longformQueueState.failed + longformQueueState.skipped) /
      longformQueueState.total) *
      100
  );
});
const volumeChapterCount = computed(() => {
  const v = latestVolume.value && latestVolume.value.plan;
  return v && Array.isArray(v.chapters) ? v.chapters.length : 0;
});
const volumeMeta = computed(() => {
  const v = latestVolume.value && latestVolume.value.plan;
  return v && v.volume ? v.volume : null;
});
const arcChapterCount = computed(() => {
  const a = latestArc.value && latestArc.value.plan;
  if (!a || !Array.isArray(a.arcs)) return 0;
  return a.arcs.reduce(
    (n, arc) => n + (Array.isArray(arc.chapters) ? arc.chapters.length : 0),
    0
  );
});

function markDirty() {
  dirty.value = true;
}

async function load() {
  if (!appState.projectRoot) {
    config.value = null;
    progress.value = null;
    contracts.value = [];
    return;
  }
  loading.value = true;
  try {
    const [cfg, pr, list, planRows, summary, mx] = await Promise.all([
      getLongformConfig(appState.projectRoot),
      getLongformProgress(appState.projectRoot),
      listLongformContracts(appState.projectRoot),
      listLongformPlans(appState.projectRoot, ""),
      loadStateSummary(),
      getLongformMetrics(appState.projectRoot),
    ]);
    config.value = cfg;
    progress.value = pr;
    contracts.value = list;
    plans.value = planRows;
    stateSummary.value = summary;
    metrics.value = mx;
    savedQuality.value = appState.chapterId
      ? await getLongformQuality(appState.projectRoot, appState.chapterId)
      : null;
    dirty.value = false;
  } catch (e) {
    toastError(String(e.message || e));
  } finally {
    loading.value = false;
  }
}

async function onSave() {
  if (!appState.projectRoot || !config.value || saving.value) return;
  saving.value = true;
  try {
    config.value = await saveLongformConfig(appState.projectRoot, config.value);
    progress.value = await getLongformProgress(appState.projectRoot);
    dirty.value = false;
    toastSuccess(t("longform.saved"));
  } catch (e) {
    toastError(String(e.message || e));
  } finally {
    saving.value = false;
  }
}

async function onExtractState() {
  if (!appState.chapterId) {
    toastError(t("longform.needChapter"));
    return;
  }
  if (stateBusy.value) return;
  stateBusy.value = true;
  try {
    const r = await extractChapterState({ chapterId: appState.chapterId });
    await load();
    toastSuccess(
      t("longform.stateExtracted", {
        events: r.counts.events,
        threads: r.counts.threads,
        knowledge: r.counts.knowledge,
      })
    );
  } catch (e) {
    toastError(String(e.message || e));
  } finally {
    stateBusy.value = false;
  }
}

function threadTitle(row) {
  return (row.thread && (row.thread.title || row.thread.note)) || row.id;
}

function entityName(row) {
  return row.name || row.id;
}

async function onClearState() {
  if (!appState.chapterId || stateClearBusy.value) return;
  const ok = await appConfirm(t("longform.clearStateQ"), {
    title: t("longform.clearStateTitle"),
    confirmText: t("longform.clearState"),
    cancelText: t("common.cancel"),
    danger: true,
  });
  if (!ok) return;
  stateClearBusy.value = true;
  try {
    await clearLongformChapterState(appState.projectRoot, appState.chapterId);
    await load();
    toastSuccess(t("longform.clearStateDone"));
  } catch (e) {
    toastError(String(e.message || e));
  } finally {
    stateClearBusy.value = false;
  }
}

async function onRollbackState() {
  if (!appState.chapterId || stateRollbackBusy.value) return;
  const ok = await appConfirm(t("longform.rollbackQ"), {
    title: t("longform.rollbackTitle"),
    confirmText: t("longform.rollback"),
    cancelText: t("common.cancel"),
    danger: true,
  });
  if (!ok) return;
  stateRollbackBusy.value = true;
  try {
    const r = await rollbackLongformTo(appState.projectRoot, appState.chapterId);
    await load();
    toastSuccess(
      t("longform.rollbackDone", {
        entities: r ? r.entities : 0,
        threads: r ? r.threads : 0,
      })
    );
  } catch (e) {
    toastError(String(e.message || e));
  } finally {
    stateRollbackBusy.value = false;
  }
}

async function onWriteContract() {
  if (!appState.chapterId) {
    toastError(t("longform.needChapter"));
    return;
  }
  if (!currentContract.value) {
    toastError(t("longform.needContract"));
    return;
  }
  if (pipelineBusy.value) return;

  const existing = String(appState.chapterContent || "").trim();
  let force = false;
  if (existing) {
    const ok = await appConfirm(t("longform.rewriteQ"), {
      title: t("longform.rewriteTitle"),
      confirmText: t("longform.rewriteStart"),
      cancelText: t("common.cancel"),
      danger: true,
    });
    if (!ok) return;
    force = true;
  }

  pipelineBusy.value = true;
  auditReport.value = null;
  pipelineMsg.value = t("longform.pipelineRunning");
  try {
    let r = null;
    for (let attempt = 0; attempt < 2; attempt += 1) {
      r = await writeChapterFromContract({
        chapterId: appState.chapterId,
        force,
        onStep: (msg) => {
          pipelineMsg.value = msg;
        },
      });
      if (!r.needConfirm) break;
      const ok = await appConfirm(t("longform.rewriteQ"), {
        title: t("longform.rewriteTitle"),
        confirmText: t("longform.rewriteStart"),
        cancelText: t("common.cancel"),
        danger: true,
      });
      if (!ok) return;
      force = true;
    }
    if (!r) return;
    if (r.ok) {
      auditReport.value = r.audit;
      toastSuccess(t("longform.writeDone"));
      await load();
    } else if (r.blocked) {
      auditReport.value = r.audit;
      toastWarning(t("longform.auditBlocked"));
    }
  } catch (e) {
    toastError(String(e.message || e));
  } finally {
    pipelineBusy.value = false;
    pipelineMsg.value = "";
  }
}

function formatNum(n) {
  return Number(n || 0).toLocaleString();
}

async function onStartQueue() {
  if (longformQueueState.running) return;
  try {
    await startLongformQueue({ limit: Number(queueLimit.value) || 1 });
    await load();
  } catch (e) {
    toastError(String(e.message || e));
  }
}

async function onRestoreQueue() {
  if (longformQueueState.running) return;
  const ids = [...(longformQueueRestore.chapterIds || [])];
  if (!ids.length) return;
  try {
    await startLongformQueue({ chapterIds: ids, continueOnError: true });
    await load();
  } catch (e) {
    toastError(String(e.message || e));
  }
}

function onPauseQueue() {
  pauseLongformQueue();
}

function onResumeQueue() {
  resumeLongformQueue();
}

function onStopQueue() {
  cancelLongformQueue();
}

async function onRunBenchmark() {
  if (longformQueueState.running) return;
  const n = Math.max(1, Number(benchmarkLimit.value) || 1);
  const ok = await appConfirm(t("longform.benchmarkQ", { n }), {
    title: t("longform.benchmarkTitle"),
    confirmText: t("longform.benchmarkRun"),
    cancelText: t("common.cancel"),
  });
  if (!ok) return;
  const before = metrics.value ? { ...metrics.value } : null;
  const started = Date.now();
  try {
    await startLongformQueue({ limit: n });
    const seconds = Math.round((Date.now() - started) / 100) / 10;
    await load();
    const after = metrics.value || {};
    benchmarkResult.value = {
      seconds,
      chapters: (after.chapters || 0) - (before ? before.chapters || 0 : 0),
      words: (after.words || 0) - (before ? before.words || 0 : 0),
      committed:
        (after.committed || 0) - (before ? before.committed || 0 : 0),
      failed: longformQueueState.failed,
      skipped: longformQueueState.skipped,
    };
    toastSuccess(t("longform.benchmarkDone"));
  } catch (e) {
    toastError(String(e.message || e));
  }
}

async function onProbe() {
  if (!appState.projectRoot || probeBusy.value) return;
  probeBusy.value = true;
  try {
    probeResult.value = await probeLongform(
      appState.projectRoot,
      probeKind.value,
      probeQuery.value
    );
  } catch (e) {
    toastError(String(e.message || e));
  } finally {
    probeBusy.value = false;
  }
}

async function runPlanStep(label, fn) {
  if (busy.value) return;
  busy.value = label;
  stepMsg.value = label;
  try {
    await fn();
    await load();
    toastSuccess(t("longform.generated"));
  } catch (e) {
    toastError(String(e.message || e));
  } finally {
    busy.value = "";
    stepMsg.value = "";
  }
}

function onGenerateVolume() {
  return runPlanStep(t("longform.generatingVolume"), () =>
    generateVolumePlan({ instruction: planInstruction.value })
  );
}

function onGenerateArc() {
  if (!latestVolume.value) {
    toastError(t("longform.needVolumePlan"));
    return;
  }
  return runPlanStep(t("longform.generatingArc"), () =>
    generateArcPlan({
      volumePlan: latestVolume.value,
      instruction: planInstruction.value,
    })
  );
}

function onGenerateContract() {
  if (!appState.chapterId) {
    toastError(t("longform.needChapter"));
    return;
  }
  return runPlanStep(t("longform.generatingContract"), () =>
    generateChapterContract({
      chapterId: appState.chapterId,
      arcPlan: latestArc.value || latestVolume.value,
      instruction: planInstruction.value,
    })
  );
}

async function onGenerateOpening() {
  const ok = await appConfirm(t("longform.openingQ"), {
    title: t("longform.openingTitle"),
    confirmText: t("longform.openingStart"),
    cancelText: t("common.cancel"),
  });
  if (!ok) return;
  await runPlanStep(t("longform.generatingOpening"), () =>
    generateOpening({
      count: 5,
      instruction: planInstruction.value,
      onStep: (msg) => {
        stepMsg.value = msg;
      },
    })
  );
}

onMounted(load);
watch(
  () => appState.projectRoot,
  () => {
    void load();
  }
);
</script>

<template>
  <section class="panel longform-panel">
    <h1 class="panel-heading">{{ $t("longform.title") }}</h1>
    <p class="muted">{{ $t("longform.intro") }}</p>

    <div v-if="!appState.projectRoot" class="longform-empty">
      <p>{{ $t("longform.needProject") }}</p>
    </div>

    <template v-else-if="config">
      <div class="longform-grid">
        <div class="longform-card">
          <div class="longform-card-head">
            <h2 class="panel-sub">{{ $t("longform.modeTitle") }}</h2>
            <label class="switch-row">
              <input v-model="config.enabled" type="checkbox" @change="markDirty" />
              <span>{{ $t("longform.enabled") }}</span>
            </label>
          </div>
          <p class="muted small">{{ $t("longform.enabledHint") }}</p>

          <div class="grid2">
            <div class="field">
              <label class="field-label">{{ $t("longform.targetChapters") }}</label>
              <input
                v-model.number="config.target_chapters"
                type="number"
                min="1"
                max="20000"
                @input="markDirty"
              />
            </div>
            <div class="field">
              <label class="field-label">{{ $t("longform.targetWords") }}</label>
              <input
                v-model.number="config.target_words"
                type="number"
                min="10000"
                step="10000"
                @input="markDirty"
              />
            </div>
            <div class="field">
              <label class="field-label">{{ $t("longform.genrePack") }}</label>
              <select v-model="config.genre_pack" @change="markDirty">
                <option v-for="g in GENRE_PACKS" :key="g.id" :value="g.id">
                  {{ label(g) }}
                </option>
              </select>
            </div>
            <div class="field">
              <label class="field-label">{{ $t("longform.updateCadence") }}</label>
              <select v-model="config.update_cadence" @change="markDirty">
                <option v-for="c in CADENCES" :key="c.id" :value="c.id">
                  {{ label(c) }}
                </option>
              </select>
            </div>
            <div class="field">
              <label class="field-label">{{ $t("longform.planningHorizon") }}</label>
              <input
                v-model.number="config.planning_horizon"
                type="number"
                min="5"
                max="200"
                @input="markDirty"
              />
            </div>
            <div class="field">
              <label class="field-label">{{ $t("longform.chapterBudget") }}</label>
              <input
                v-model.number="config.chapter_budget_cny"
                type="number"
                min="0"
                step="0.05"
                @input="markDirty"
              />
            </div>
            <div class="field">
              <label class="field-label">{{ $t("longform.volumeBudget") }}</label>
              <input
                v-model.number="config.volume_budget_cny"
                type="number"
                min="0"
                step="0.1"
                @input="markDirty"
              />
            </div>
            <div class="field">
              <label class="field-label">{{ $t("longform.backupKeep") }}</label>
              <input
                v-model.number="config.backup_keep"
                type="number"
                min="10"
                max="1000"
                @input="markDirty"
              />
            </div>
          </div>

          <div class="actions">
            <button
              type="button"
              class="app-btn app-btn-primary"
              :disabled="saving || !dirty"
              @click="onSave"
            >
              {{ saving ? $t("longform.saving") : $t("longform.save") }}
            </button>
            <button type="button" class="app-btn" :disabled="loading" @click="load">
              {{ $t("longform.reload") }}
            </button>
            <span v-if="dirty" class="badge badge-dirty">{{ $t("longform.unsaved") }}</span>
          </div>
        </div>

        <div class="longform-card">
          <h2 class="panel-sub">{{ $t("longform.progressTitle") }}</h2>
          <div v-if="progress" class="progress-list">
            <div class="progress-row">
              <div class="progress-label">
                <span>{{ $t("longform.chapters") }}</span>
                <strong>{{ formatNum(progress.chapters) }} / {{ formatNum(progress.target_chapters) }}</strong>
              </div>
              <div class="bar"><i :style="{ width: chapterRatio + '%' }"></i></div>
            </div>
            <div class="progress-row">
              <div class="progress-label">
                <span>{{ $t("longform.words") }}</span>
                <strong>{{ formatNum(progress.words) }} / {{ formatNum(progress.target_words) }}</strong>
              </div>
              <div class="bar"><i :style="{ width: wordRatio + '%' }"></i></div>
            </div>
            <p class="muted small">
              {{ $t("longform.contractCount", { n: formatNum(progress.contracts) }) }}
            </p>
          </div>
        </div>
      </div>

      <div class="longform-card">
        <div class="longform-card-head">
          <h2 class="panel-sub">{{ $t("longform.generateTitle") }}</h2>
          <span v-if="busy || stepMsg" class="badge">{{ stepMsg || busy }}</span>
        </div>
        <p class="muted small">{{ $t("longform.generateHint") }}</p>
        <input
          v-model="planInstruction"
          class="plan-instruction"
          type="text"
          :placeholder="$t('longform.instructionHint')"
        />
        <div class="plan-summary">
          <div>
            <span class="muted small">{{ $t("longform.volumePlan") }}</span>
            <strong v-if="latestVolume">{{ latestVolume.title }} · {{ volumeChapterCount }}{{ $t("longform.chapterUnit") }}</strong>
            <span v-else class="muted">{{ $t("longform.noVolumePlan") }}</span>
            <p v-if="volumeMeta" class="volume-meta">
              <span v-if="volumeMeta.antagonist">{{ $t("longform.volumeAntagonist") }}：{{ volumeMeta.antagonist }}</span>
              <span v-if="volumeMeta.map">{{ $t("longform.volumeMap") }}：{{ volumeMeta.map }}</span>
              <span v-if="volumeMeta.power_ceiling">{{ $t("longform.volumePower") }}：{{ volumeMeta.power_ceiling }}</span>
            </p>
          </div>
          <div>
            <span class="muted small">{{ $t("longform.arcPlan") }}</span>
            <strong v-if="latestArc">{{ latestArc.title }} · {{ arcChapterCount }}{{ $t("longform.chapterUnit") }}</strong>
            <span v-else class="muted">{{ $t("longform.noArcPlan") }}</span>
          </div>
        </div>
        <div class="actions">
          <button type="button" class="app-btn app-btn-primary" :disabled="!!busy" @click="onGenerateOpening">
            {{ $t("longform.generateOpening") }}
          </button>
          <button type="button" class="app-btn" :disabled="!!busy" @click="onGenerateVolume">
            {{ $t("longform.generateVolume") }}
          </button>
          <button type="button" class="app-btn" :disabled="!!busy || !latestVolume" @click="onGenerateArc">
            {{ $t("longform.generateArc") }}
          </button>
          <button type="button" class="app-btn" :disabled="!!busy || !appState.chapterId" @click="onGenerateContract">
            {{ $t("longform.generateContract") }}
          </button>
        </div>
      </div>

      <div class="longform-card">
        <div class="longform-card-head">
          <h2 class="panel-sub">{{ $t("longform.stateTitle") }}</h2>
          <button type="button" class="app-btn" :disabled="stateBusy || !appState.chapterId" @click="onExtractState">
            {{ stateBusy ? $t("longform.extractingState") : $t("longform.extractState") }}
          </button>
          <button type="button" class="app-btn" :disabled="stateClearBusy || !appState.chapterId" @click="onClearState">
            {{ stateClearBusy ? $t("longform.clearingState") : $t("longform.clearState") }}
          </button>
          <button type="button" class="app-btn" :disabled="stateRollbackBusy || !appState.chapterId" @click="onRollbackState">
            {{ stateRollbackBusy ? $t("longform.rollingBack") : $t("longform.rollback") }}
          </button>
        </div>
        <p class="muted small">{{ $t("longform.stateHint") }}</p>
        <div v-if="stateSummary" class="state-grid">
          <div><span>{{ $t("longform.statEntities") }}</span><strong>{{ formatNum(stateSummary.entities) }}</strong></div>
          <div><span>{{ $t("longform.statEvents") }}</span><strong>{{ formatNum(stateSummary.events) }}</strong></div>
          <div><span>{{ $t("longform.statThreads") }}</span><strong>{{ formatNum(stateSummary.open_threads) }}</strong></div>
          <div><span>{{ $t("longform.statKnowledge") }}</span><strong>{{ formatNum(stateSummary.knowledge) }}</strong></div>
          <div><span>{{ $t("longform.statSnapshots") }}</span><strong>{{ formatNum(stateSummary.snapshots) }}</strong></div>
        </div>
        <div v-if="stateSummary" class="state-lists">
          <div>
            <h3 class="state-sub">{{ $t("longform.openThreads") }}</h3>
            <p v-if="!stateSummary.open_thread_list.length" class="muted small">{{ $t("longform.noThreads") }}</p>
            <ul v-else class="state-list">
              <li v-for="row in stateSummary.open_thread_list" :key="row.id">
                {{ threadTitle(row) }}
              </li>
            </ul>
          </div>
          <div>
            <h3 class="state-sub">{{ $t("longform.entityPreview") }}</h3>
            <p v-if="!stateSummary.entity_preview.length" class="muted small">{{ $t("longform.noEntities") }}</p>
            <ul v-else class="state-list">
              <li v-for="row in stateSummary.entity_preview" :key="row.id">
                {{ entityName(row) }} <span class="muted">({{ row.kind }})</span>
              </li>
            </ul>
          </div>
        </div>
        <p v-if="stateSummary && stateSummary.latest_snapshot" class="muted small">
          {{ $t("longform.latestSnapshot") }}：{{ (stateSummary.latest_snapshot.created_at || "").slice(0, 19) }}
        </p>
      </div>

      <div class="longform-card">
        <div class="longform-card-head">
          <h2 class="panel-sub">{{ $t("longform.pipelineTitle") }}</h2>
          <span v-if="currentContract" class="badge">{{ currentContract.status || "planned" }}</span>
        </div>
        <p class="muted small">{{ $t("longform.pipelineHint") }}</p>
        <div class="actions">
          <button
            type="button"
            class="app-btn app-btn-primary"
            :disabled="pipelineBusy || !currentContract"
            @click="onWriteContract"
          >
            {{ pipelineBusy ? $t("longform.pipelineRunning") : $t("longform.writeWithContract") }}
          </button>
          <span v-if="pipelineMsg" class="muted small">{{ pipelineMsg }}</span>
        </div>
        <p v-if="!currentContract" class="muted small">{{ $t("longform.needContract") }}</p>
        <p v-if="savedQuality" class="muted small">
          {{ $t("longform.savedQuality") }}：{{ savedQuality.verdict || "—" }} ·
          {{ (savedQuality.created_at || "").slice(0, 19) }}
        </p>

        <div v-if="auditReport" class="audit-box">
          <h3 class="state-sub">{{ $t("longform.auditIssues") }} · {{ auditReport.verdict || "—" }}</h3>
          <p v-if="!auditIssues.length" class="muted small">P0/P1 通过</p>
          <ul v-else class="audit-list">
            <li v-for="(issue, i) in auditIssues" :key="i">
              <code>{{ issue.code || "issue" }}</code>
              {{ issue.message }}
              <span v-if="issue.evidence" class="muted"> · {{ issue.evidence }}</span>
            </li>
          </ul>
          <div v-if="auditScores.length" class="audit-scores">
            <span v-for="[k, v] in auditScores" :key="k">{{ k }}: {{ v }}</span>
          </div>
          <div v-if="pacingMetrics" class="audit-scores">
            <span>{{ $t("longform.pacingHook") }}: {{ pacingMetrics.hook_type || "—" }}</span>
            <span v-if="pacingMetrics.pacing_slot">{{ $t("longform.pacingSlot") }}: {{ pacingMetrics.pacing_slot.label }}</span>
            <span>{{ $t("longform.pacingInfo") }}: {{ pacingMetrics.info_density }}</span>
            <span>{{ $t("longform.pacingDialogue") }}: {{ pacingMetrics.dialogue_ratio }}</span>
            <span>{{ $t("longform.pacingAction") }}: {{ pacingMetrics.action_ratio }}</span>
            <span>{{ $t("longform.pacingRepeat") }}: {{ pacingMetrics.repeat_ratio }}</span>
            <span>{{ $t("longform.pacingPayoffGap") }}: {{ pacingMetrics.payoff_gap }}</span>
          </div>
        </div>
      </div>

      <div class="longform-card">
        <div class="longform-card-head">
          <h2 class="panel-sub">{{ $t("longform.dashboardTitle") }}</h2>
        </div>
        <p class="muted small">{{ $t("longform.dashboardHint") }}</p>
        <div v-if="metrics" class="metric-grid">
          <div><span>{{ $t("longform.chapters") }}</span><strong>{{ formatNum(metrics.chapters) }}</strong></div>
          <div><span>{{ $t("longform.words") }}</span><strong>{{ formatNum(metrics.words) }}</strong></div>
          <div><span>{{ $t("longform.metricContracts") }}</span><strong>{{ formatNum(metrics.contracts) }}</strong></div>
          <div><span>{{ $t("longform.metricCommitted") }}</span><strong>{{ formatNum(metrics.committed) }}</strong></div>
          <div><span>{{ $t("longform.metricQuality") }}</span><strong>{{ formatNum(metrics.quality_pass) }} / {{ formatNum(metrics.quality_total) }}</strong></div>
          <div><span>{{ $t("longform.metricOpenThreads") }}</span><strong>{{ formatNum(metrics.open_threads) }}</strong></div>
          <div><span>{{ $t("longform.metricEvents") }}</span><strong>{{ formatNum(metrics.events) }}</strong></div>
          <div><span>{{ $t("longform.metricKnowledge") }}</span><strong>{{ formatNum(metrics.knowledge) }}</strong></div>
          <div><span>{{ $t("longform.metricDialogue") }}</span><strong>{{ Math.round((metrics.avg_dialogue_ratio || 0) * 100) }}%</strong></div>
          <div><span>{{ $t("longform.metricAction") }}</span><strong>{{ Math.round((metrics.avg_action_ratio || 0) * 100) }}%</strong></div>
          <div><span>{{ $t("longform.metricCost") }}</span><strong>¥{{ Number(metrics.cost_cny || 0).toFixed(2) }}</strong></div>
        </div>

        <div class="probe-box">
          <h3 class="state-sub">{{ $t("longform.benchmarkTitle") }}</h3>
          <p class="muted small">{{ $t("longform.benchmarkHint") }}</p>
          <div class="probe-controls">
            <label class="switch-row">
              {{ $t("longform.queueLimit") }}
              <input v-model.number="benchmarkLimit" type="number" min="1" max="50" />
            </label>
            <button
              type="button"
              class="app-btn"
              :disabled="longformQueueState.running"
              @click="onRunBenchmark"
            >
              {{ $t("longform.benchmarkRun") }}
            </button>
          </div>
          <p v-if="benchmarkResult" class="probe-result">
            {{ $t("longform.benchmarkResult", {
              n: benchmarkResult.chapters,
              sec: benchmarkResult.seconds,
              words: benchmarkResult.words,
              committed: benchmarkResult.committed,
              failed: benchmarkResult.failed,
              skipped: benchmarkResult.skipped,
            }) }}
          </p>
        </div>

        <div class="probe-box">
          <h3 class="state-sub">{{ $t("longform.probeTitle") }}</h3>
          <p class="muted small">{{ $t("longform.probeHint") }}</p>
          <div class="probe-controls">
            <select v-model="probeKind">
              <option value="where">{{ $t("longform.probeWhere") }}</option>
              <option value="power">{{ $t("longform.probePower") }}</option>
              <option value="knows">{{ $t("longform.probeKnows") }}</option>
              <option value="threads">{{ $t("longform.probeThreads") }}</option>
              <option value="snapshot">{{ $t("longform.probeSnapshot") }}</option>
              <option value="contracts">{{ $t("longform.probeContracts") }}</option>
            </select>
            <input v-model="probeQuery" type="text" placeholder="角色/关键词" />
            <button type="button" class="app-btn" :disabled="probeBusy" @click="onProbe">
              {{ $t("longform.probeRun") }}
            </button>
          </div>
          <div v-if="probeResult" class="probe-result">
            <p>
              <strong>{{ $t("longform.probeAnswer") }}：</strong>{{ probeResult.answer || "—" }}
              <span class="muted"> · {{ $t("longform.probeHits") }} {{ probeResult.hits.length }}</span>
            </p>
          </div>
        </div>
      </div>

      <div class="longform-card">
        <div class="longform-card-head">
          <h2 class="panel-sub">{{ $t("longform.queueTitle") }}</h2>
          <span v-if="longformQueueState.running" class="badge">{{ $t("longform.queueRunning") }}</span>
        </div>
        <p class="muted small">{{ $t("longform.queueHint") }}</p>
        <div class="queue-controls">
          <label class="switch-row">
            {{ $t("longform.queueLimit") }}
            <input
              v-model.number="queueLimit"
              type="number"
              min="1"
              max="100"
              :disabled="longformQueueState.running"
            />
          </label>
          <button
            v-if="longformQueueRestore.available && !longformQueueState.running"
            type="button"
            class="app-btn app-btn-info"
            :title="$t('longform.queueRestoreHint')"
            @click="onRestoreQueue"
          >
            {{ $t("longform.queueRestore", { n: longformQueueRestore.chapterIds.length }) }}
          </button>
          <button
            type="button"
            class="app-btn app-btn-primary"
            :disabled="longformQueueState.running"
            @click="onStartQueue"
          >
            {{ $t("longform.queueStart") }}
          </button>
          <button
            type="button"
            class="app-btn"
            :disabled="!longformQueueState.running || longformQueueState.paused"
            @click="onPauseQueue"
          >
            {{ $t("longform.queuePause") }}
          </button>
          <button
            type="button"
            class="app-btn"
            :disabled="!longformQueueState.paused"
            @click="onResumeQueue"
          >
            {{ $t("longform.queueResume") }}
          </button>
          <button
            type="button"
            class="app-btn"
            :disabled="!longformQueueState.running"
            @click="onStopQueue"
          >
            {{ $t("longform.queueStop") }}
          </button>
        </div>
        <div v-if="longformQueueState.total" class="queue-progress">
          <div class="progress-label">
            <span>{{ longformQueueState.currentTitle || $t("longform.queueProgress") }}</span>
            <strong>{{ queuePercent }}%</strong>
          </div>
          <div class="bar"><i :style="{ width: queuePercent + '%' }"></i></div>
          <p class="muted small">{{ longformQueueState.message }}</p>
          <p class="muted small">
            {{ $t("longform.queueDone", {
              ok: longformQueueState.done,
              failed: longformQueueState.failed,
              skipped: longformQueueState.skipped,
            }) }}
          </p>
          <p v-if="longformQueueState.budgetCny > 0" class="muted small">
            {{ $t("longform.queueCost", {
              cost: Number(longformQueueState.costCny || 0).toFixed(3),
              budget: Number(longformQueueState.budgetCny || 0).toFixed(2),
            }) }}
          </p>
        </div>
        <div v-if="longformQueueState.log.length" class="queue-log">
          <h3 class="state-sub">{{ $t("longform.queueLog") }}</h3>
          <ul>
            <li v-for="(row, i) in longformQueueState.log" :key="i">
              <span :class="row.ok ? 'queue-ok' : 'queue-bad'">{{ row.ok ? "✓" : "✗" }}</span>
              {{ row.title }} · {{ row.message }}
            </li>
          </ul>
        </div>
      </div>

      <div class="longform-card">
        <div class="longform-card-head">
          <h2 class="panel-sub">{{ $t("longform.contractsTitle") }}</h2>
          <span class="muted small">{{ contracts.length }}</span>
        </div>
        <div v-if="!contracts.length" class="longform-empty small">
          {{ $t("longform.noContracts") }}
        </div>
        <div v-else class="contract-table">
          <div class="contract-row contract-head">
            <span>{{ $t("longform.chapter") }}</span>
            <span>{{ $t("longform.status") }}</span>
            <span>{{ $t("longform.quality") }}</span>
            <span>{{ $t("longform.updatedAt") }}</span>
          </div>
          <div v-for="row in contracts" :key="row.chapter_id" class="contract-row">
            <span class="contract-title">{{ row.title || chapterTitle(row.chapter_id) }}</span>
            <span><code>{{ row.status || "—" }}</code></span>
            <span>
              <code :class="row.quality === 'blocked' ? 'q-bad' : row.quality === 'pass' ? 'q-ok' : ''">
                {{ row.quality || "—" }}
              </code>
            </span>
            <span class="muted">{{ (row.updated_at || "").slice(0, 19) }}</span>
          </div>
        </div>
      </div>

      <p class="muted small longform-next">{{ $t("longform.nextHint") }}</p>
    </template>
  </section>
</template>

<style scoped>
.longform-panel {
  min-height: 70vh;
}

.longform-grid {
  display: grid;
  grid-template-columns: minmax(0, 1.25fr) minmax(260px, 0.75fr);
  gap: 16px;
  margin: 16px 0;
}

.longform-card {
  padding: 16px;
  border-radius: 16px;
  background: var(--surface-2, rgba(127, 127, 127, 0.08));
}

.longform-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.longform-card h2.panel-sub {
  margin: 0 0 8px;
}

.switch-row {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
}

.small {
  font-size: 12px;
}

.progress-list {
  display: flex;
  flex-direction: column;
  gap: 14px;
  margin-top: 10px;
}

.progress-row {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.progress-label {
  display: flex;
  justify-content: space-between;
  gap: 12px;
  font-size: 13px;
}

.bar {
  height: 10px;
  border-radius: 999px;
  background: var(--surface-3, rgba(127, 127, 127, 0.16));
  overflow: hidden;
}

.bar i {
  display: block;
  height: 100%;
  border-radius: inherit;
  background: linear-gradient(90deg, #f472b6, #c084fc);
  transition: width 0.3s ease;
}

.contract-table {
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin-top: 8px;
  max-height: 42vh;
  overflow: auto;
}

.contract-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 110px 90px 170px;
  gap: 10px;
  align-items: center;
  padding: 8px 10px;
  border-radius: 8px;
  font-size: 13px;
}

.contract-row:not(.contract-head):nth-child(even) {
  background: var(--surface-2, rgba(127, 127, 127, 0.08));
}

.contract-head {
  font-size: 12px;
  color: var(--muted, #666);
  font-weight: 600;
}

.contract-title {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.longform-empty {
  padding: 24px;
  border-radius: 12px;
  background: var(--surface-2, rgba(127, 127, 127, 0.08));
  color: var(--muted, #666);
}

.badge {
  display: inline-flex;
  align-items: center;
  height: 24px;
  padding: 0 10px;
  border-radius: 999px;
  font-size: 12px;
  background: var(--surface-2, rgba(127, 127, 127, 0.12));
  color: var(--muted, #666);
}

.badge-dirty {
  background: rgba(245, 158, 11, 0.18);
  color: #b45309;
}

.longform-next {
  margin-top: 12px;
}

.plan-summary {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
  margin: 10px 0 14px;
}

.plan-instruction {
  width: 100%;
  margin-top: 8px;
  padding: 8px 10px;
  border-radius: 10px;
  border: 1px solid var(--border, rgba(127, 127, 127, 0.24));
  background: var(--panel, #fff);
  color: inherit;
}

.plan-summary > div {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 10px 12px;
  border-radius: 10px;
  background: var(--surface-3, rgba(127, 127, 127, 0.1));
}

.plan-summary strong {
  font-size: 13px;
}

.volume-meta {
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin: 6px 0 0;
  font-size: 11px;
  color: var(--muted, #666);
}

.state-grid {
  display: grid;
  grid-template-columns: repeat(5, minmax(0, 1fr));
  gap: 8px;
  margin: 10px 0;
}

.state-grid > div {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 8px 10px;
  border-radius: 10px;
  background: var(--surface-3, rgba(127, 127, 127, 0.1));
  font-size: 12px;
}

.state-grid strong {
  font-size: 16px;
}

.state-lists {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
  margin: 10px 0;
}

.state-sub {
  margin: 0 0 6px;
  font-size: 13px;
}

.state-list {
  margin: 0;
  padding-left: 18px;
  font-size: 13px;
  max-height: 180px;
  overflow: auto;
}

.audit-box {
  margin-top: 12px;
  padding: 10px 12px;
  border-radius: 10px;
  background: rgba(245, 158, 11, 0.1);
}

.audit-list {
  margin: 6px 0 0;
  padding-left: 18px;
  font-size: 13px;
}

.audit-list code {
  padding: 1px 5px;
  border-radius: 5px;
  background: rgba(127, 127, 127, 0.12);
  font-size: 11px;
}

.audit-scores {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 8px;
  font-size: 12px;
}

.audit-scores span {
  padding: 2px 8px;
  border-radius: 999px;
  background: rgba(127, 127, 127, 0.12);
}

.queue-controls {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
  margin: 10px 0;
}

.queue-controls input {
  width: 80px;
}

.queue-progress {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin: 10px 0;
}

.queue-log {
  margin-top: 10px;
}

.queue-log ul {
  margin: 6px 0 0;
  padding-left: 0;
  list-style: none;
  max-height: 200px;
  overflow: auto;
  font-size: 13px;
}

.queue-log li {
  padding: 3px 0;
}

.queue-ok {
  color: #16a34a;
}

.queue-bad {
  color: #dc2626;
}

.q-ok {
  color: #16a34a;
}

.q-bad {
  color: #dc2626;
}

.metric-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 8px;
  margin: 10px 0;
}

.metric-grid > div {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 8px 10px;
  border-radius: 10px;
  background: var(--surface-3, rgba(127, 127, 127, 0.1));
  font-size: 12px;
}

.metric-grid strong {
  font-size: 16px;
}

.probe-box {
  margin-top: 12px;
  padding-top: 10px;
  border-top: 1px solid var(--border, rgba(127, 127, 127, 0.18));
}

.probe-controls {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
  margin: 8px 0;
}

.probe-controls input {
  flex: 1;
  min-width: 160px;
}

.probe-result {
  padding: 8px 10px;
  border-radius: 10px;
  background: var(--surface-3, rgba(127, 127, 127, 0.1));
  font-size: 13px;
}

@media (max-width: 900px) {
  .metric-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}

@media (max-width: 900px) {
  .state-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .state-lists {
    grid-template-columns: 1fr;
  }
}

@media (max-width: 900px) {
  .longform-grid {
    grid-template-columns: 1fr;
  }
  .contract-row {
    grid-template-columns: minmax(0, 1fr) 90px 80px;
  }
  .contract-row span:nth-child(4) {
    display: none;
  }
}
</style>
