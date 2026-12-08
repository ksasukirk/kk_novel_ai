<!--
  生成日志 + token/费用累计
  代码路径: kk_novel_ai/src/views/GenLogView.vue
-->
<script setup>
import { computed, onMounted, ref, watch } from "vue";
import { appState } from "../stores/appState.js";
import {
  loadGenLogs,
  loadUsageSummary,
  exportTxt,
  exportMarkdown,
  exportDocx,
  exportPdf,
  exportEpub,
  pickDirectory,
  pruneGenLog,
} from "../services/projectClient.js";
import CapsuleSwitch from "../components/CapsuleSwitch.vue";
import { useToastError, toastSuccess } from "../services/toast.js";
import { appConfirm } from "../services/confirmDialog.js";
import { formatCost, formatMessages, formatTokens } from "../utils/usageFormat.js";
import { t } from "../i18n/index.js";

const error = useToastError();
const exportMsg = ref("");
const exporting = ref(false);
/** 历史对话默认隐藏；用户明确打开后才加载并展示 */
const showHistory = ref(false);
/** 默认只看当前作品；需要排查时可手动查看全部作品 */
const showAllProjects = ref(false);
const historyLoaded = ref(false);
/** 清理时保留的最近条数（与后端默认一致） */
const PRUNE_KEEP = 3000;
const pruning = ref(false);

async function onPruneHistory() {
  const ok = await appConfirm(t("log.pruneConfirm", { n: PRUNE_KEEP }), {
    title: t("log.pruneTitle"),
    confirmText: t("log.prune"),
    cancelText: t("common.cancel"),
    danger: true,
  });
  if (!ok) return;
  pruning.value = true;
  error.value = "";
  try {
    const r = await pruneGenLog(PRUNE_KEEP, true);
    const saved = Math.max(0, Number(r.size_before || 0) - Number(r.size_after || 0));
    toastSuccess(
      t("log.pruneDone", {
        deleted: Number(r.deleted || 0),
        kept: Number(r.kept || 0),
        mb: (saved / 1048576).toFixed(1),
      })
    );
    if (historyLoaded.value) await refreshHistory();
    await refreshUsage();
  } catch (e) {
    error.value = String(e.message || e);
  } finally {
    pruning.value = false;
  }
}

const visibleLogs = computed(() => {
  const logs = Array.isArray(appState.genLogs) ? appState.genLogs : [];
  if (showAllProjects.value) return logs;
  const root = String(appState.projectRoot || "");
  if (!root) return [];
  return logs.filter((item) => String(item.project_root || "") === root);
});

const usageLine = computed(() => {
  const g = appState.usageSummary && appState.usageSummary.global;
  if (!g) return "";
  const p = appState.usageSummary.project;
  const hit = g.prompt_cache_hit_tokens || 0;
  const miss = g.prompt_cache_miss_tokens || 0;
  const parts = [
    t("log.usageGlobal", {
      tokens: g.total_tokens || (g.prompt_tokens || 0) + (g.completion_tokens || 0),
    }),
    `¥${Number(g.cost_cny || 0).toFixed(4)}`,
    t("log.usageCalls", { n: g.calls || 0 }),
  ];
  if (hit > 0 || miss > 0) {
    const rate = hit + miss > 0 ? Math.round((hit / (hit + miss)) * 100) : 0;
    parts.push(t("log.usageCache", { hit, total: hit + miss, pct: rate }));
  }
  if (p) {
    parts.push(
      t("log.usageProject", {
        tokens: (p.prompt_tokens || 0) + (p.completion_tokens || 0),
        cost: Number(p.cost_cny || 0).toFixed(4),
      })
    );
  }
  return parts.join(" · ");
});

function safeFileStem(name) {
  return String(name || "novel")
    .replace(/[<>:"/\\|?*\u0000-\u001f]/g, "_")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 80) || "novel";
}

async function exportToDir(ext, runner, label) {
  error.value = "";
  exportMsg.value = "";
  if (!appState.projectRoot) {
    error.value = t("project.needProject");
    return;
  }
  exporting.value = true;
  try {
    const picked = await pickDirectory();
    const stem = safeFileStem(appState.project && appState.project.title);
    const out = `${picked.path}\\${stem}.${ext}`;
    await runner(out);
    exportMsg.value = t("project.exported", { label, path: out });
  } catch (e) {
    error.value = String(e.message || e);
  } finally {
    exporting.value = false;
  }
}

async function refreshUsage() {
  error.value = "";
  try {
    await loadUsageSummary(appState.projectRoot || null);
  } catch (e) {
    error.value = String(e.message || e);
  }
}

async function refreshHistory() {
  error.value = "";
  try {
    await loadGenLogs(80);
    historyLoaded.value = true;
  } catch (e) {
    error.value = String(e.message || e);
  }
}

async function onHistoryToggle(enabled) {
  showHistory.value = !!enabled;
  if (showHistory.value && !historyLoaded.value) {
    await refreshHistory();
  }
}

onMounted(refreshUsage);

watch(
  () => appState.projectRoot,
  () => {
    // 切换 / 新建作品后不沿用旧作品的展开状态。
    showHistory.value = false;
    showAllProjects.value = false;
    historyLoaded.value = false;
    appState.genLogs = [];
    void refreshUsage();
  }
);

function usageLabel(item) {
  return formatTokens(item.usage);
}

async function onExport() {
  await exportToDir("txt", exportTxt, "TXT");
}

async function onExportMarkdown() {
  await exportToDir("md", exportMarkdown, "Markdown");
}

async function onExportDocx() {
  await exportToDir("docx", exportDocx, "DOCX");
}

async function onExportPdf() {
  await exportToDir("pdf", exportPdf, "PDF");
}

async function onExportEpub() {
  await exportToDir("epub", exportEpub, "EPUB");
}
</script>

<template>
  <section class="panel">
    <h1 class="panel-heading">{{ $t("log.title") }}</h1>
    <p v-if="usageLine" class="muted usage-sum">{{ usageLine }}</p>
    <div class="actions">
      <button type="button" class="app-btn app-btn-primary" :disabled="exporting" @click="onExport">
        {{ $t("project.exportTxt") }}
      </button>
      <button type="button" class="app-btn" :disabled="exporting" @click="onExportMarkdown">
        {{ $t("project.exportMarkdown") }}
      </button>
      <button type="button" class="app-btn" :disabled="exporting" @click="onExportDocx">
        {{ $t("project.exportDocx") }}
      </button>
      <button type="button" class="app-btn" :disabled="exporting" @click="onExportPdf">
        {{ $t("project.exportPdf") }}
      </button>
      <button type="button" class="app-btn app-btn-warning" :disabled="exporting" @click="onExportEpub">
        {{ $t("project.exportEpub") }}
      </button>
    </div>
    <p v-if="exportMsg" class="muted">{{ exportMsg }}</p>

    <div class="history-controls">
      <CapsuleSwitch
        :model-value="showHistory"
        :label="$t('log.showHistory')"
        @update:model-value="onHistoryToggle"
      />
      <template v-if="showHistory">
        <CapsuleSwitch
          v-model="showAllProjects"
          :label="$t('analytics.includeOthers')"
        />
        <button type="button" class="app-btn app-btn-info" @click="refreshHistory">
          {{ $t("log.refreshHistory") }}
        </button>
        <button
          type="button"
          class="app-btn app-btn-warning"
          :disabled="pruning"
          :title="$t('log.pruneHint', { n: PRUNE_KEEP })"
          @click="onPruneHistory"
        >
          {{ pruning ? $t("log.pruning") : $t("log.prune") }}
        </button>
      </template>
    </div>
    <p v-if="!showHistory" class="muted history-hint">
      {{ $t("log.historyHint") }}
    </p>

    <template v-if="showHistory">
      <div v-for="(item, idx) in visibleLogs" :key="item.id || idx" class="log-card">
        <div class="log-meta">
          {{ item.ts }} · {{ item.source }} · {{ item.task }}
          <span v-if="item.model_used"> · {{ item.model_used }}</span>
          <span v-if="item.truncated"> · {{ $t("log.truncated") }}</span>
          <span v-if="usageLabel(item)"> · {{ usageLabel(item) }}</span>
          <span v-if="item.cost_cny"> · {{ formatCost(item.cost_cny) }}</span>
        </div>
        <div class="muted">{{ item.project_root }} / {{ item.chapter_id }}</div>
        <details v-if="item.final_text || item.preview">
          <summary>{{ $t("log.body") }}</summary>
          <pre class="preview">{{ item.final_text || item.preview }}</pre>
        </details>
        <details v-if="(item.messages && item.messages.length) || item.instruction">
          <summary>{{ $t("log.prompt") }}</summary>
          <pre class="preview">{{ formatMessages(item) }}</pre>
        </details>
        <details v-if="item.raw_text && item.raw_text !== item.final_text">
          <summary>{{ $t("log.rawFull") }}</summary>
          <pre class="preview">{{ item.raw_text }}</pre>
        </details>
      </div>
      <p v-if="historyLoaded && !visibleLogs.length" class="muted">
        {{ showAllProjects ? $t("log.emptyAll") : $t("log.emptyCurrent") }}
      </p>
    </template>
  </section>
</template>

<style scoped>
.panel {
  min-height: calc(100% - 8px);
}
.usage-sum {
  margin: 8px 0 0;
  font-size: 13px;
}
.actions {
  display: flex;
  gap: 8px;
  margin: 10px 0;
  flex-wrap: wrap;
}
.history-controls {
  display: flex;
  align-items: center;
  gap: 10px 18px;
  flex-wrap: wrap;
  margin: 14px 0 8px;
  padding-top: 12px;
  border-top: 1px solid var(--divider);
}
.history-hint {
  margin: 6px 0 0;
}
.log-card {
  margin-top: 12px;
  padding: 16px 18px;
  border: none;
  border-radius: var(--radius-lg);
  background: var(--surface-solid);
  box-shadow: var(--shadow);
}
.log-meta {
  font-weight: 700;
  color: var(--accent-hover);
  margin-bottom: 4px;
}
.preview {
  white-space: pre-wrap;
  font-size: 12px;
  margin: 10px 0 0;
  padding: 10px 12px;
  border-radius: var(--radius-md);
  background: var(--panel-2);
  color: var(--text);
  font-family: var(--font-mono);
  box-shadow: var(--shadow-sm);
}
.error {
  color: var(--error);
}
</style>
