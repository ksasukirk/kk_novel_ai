<!--
  AI 面板：侧栏 dock / 阅读区底部 float 双形态（无 Teleport，由 EditorView 决定挂载位置）
  代码路径: kk_novel_ai/src/components/AiPanel.vue
-->
<script setup>
import { computed, nextTick, onMounted, ref, toRefs, watch } from "vue";
import { appState } from "../stores/appState.js";
import { aiPanelForm, instrCaret, activeStepId, createInstructionStep, insertInstructionText } from "../stores/aiPanelState.js";
import { runWriting } from "../services/llmClient.js";
import { withBranchContext } from "../services/draftAccept.js";
import { saveChapter, updateChapterMeta, applyBranchDoc } from "../services/projectClient.js";
import { createPlainBlock } from "../utils/genBlock.js";
import { migrateBlocksToBranchDoc } from "../utils/branchModel.js";
import { isChapterBodyEmpty } from "../utils/chapterStatus.js";
import { refreshTropeIndex } from "../services/tropeIndex.js";
import { toggleTropeSelection } from "../services/tropeSelect.js";
import { undoLastAi } from "../services/aiUndo.js";
import { applyStoryPatch } from "../services/storyClient.js";
import { lineDiff } from "../utils/lineDiff.js";
import { isBackgroundAnalysisTask } from "../utils/writingTasks.js";
import { isCancelledMsg, t } from "../i18n/index.js";
import { clearDraftPreview, rejectDraft } from "../services/draftAccept.js";
import { canStartMoreJobs } from "../stores/genJobs.js";
import {
  MAX_INSTRUCTION_STEPS,
  queueStatusLine,
  runInstructionQueue,
  sectionQueueState,
} from "../services/sectionQueue.js";
import {
  cancelOutlineQueue,
  outlineQueueStatusLine,
  outlineQueueState,
} from "../services/outlineQueue.js";
import {
  applyChapterPlan,
  findFirstPendingOutlineChapter,
  resolveBookOutlineSeed,
  runContinueOutline,
  runFullOutlinePipeline,
  runSplitAndApply,
  saveBookOutline,
} from "../services/bookOutlineQueue.js";
import { appConfirm } from "../services/confirmDialog.js";
import GenProgressBar from "./GenProgressBar.vue";
import CapsuleSwitch from "./CapsuleSwitch.vue";

const props = defineProps({
  /** dock=右侧侧栏；float=阅读区底部长条 */
  layout: {
    type: String,
    default: "float",
    validator: (v) => v === "float" || v === "dock",
  },
});

const emit = defineEmits(["toggle-layout"]);

const {
  task,
  instruction,
  selection,
  showDiff,
  sectionQueue,
  instructionQueue,
  instructionSteps,
  bookOutline,
  chapterPlan,
  syncMsg,
  error,
  floatExpanded,
  selectedTropeIds,
} = toRefs(aiPanelForm);

const instructionEl = ref(null);
const stepEls = ref({});

const isFloat = computed(() => props.layout === "float");

/** 浮条输入：按纲生成绑创作提示，其它任务绑指令 */
const floatPrompt = computed({
  get() {
    return task.value === "outline_run" ? bookOutline.value : instruction.value;
  },
  set(v) {
    if (task.value === "outline_run") bookOutline.value = v;
    else instruction.value = v;
  },
});

const filledStepCount = computed(
  () => instructionSteps.value.filter((s) => String(s.text || "").trim()).length
);

/** 本篇已有角色名（来自 characterList） */
const characterTags = computed(() => {
  const list = appState.characterList || [];
  const out = [];
  const seen = new Set();
  for (const e of list) {
    if (!e || (e.kind && e.kind !== "character")) continue;
    const title = String(e.title || "").trim();
    if (!title || seen.has(title)) continue;
    seen.add(title);
    out.push({ id: e.id || title, title });
  }
  return out;
});

const tropeTags = computed(() => appState.tropeList || []);
const selectedTropeChips = computed(() => {
  const ids = new Set((selectedTropeIds.value || []).map(String));
  return tropeTags.value.filter((x) => x && ids.has(String(x.id)));
});
const showTropeRow = computed(() => tropeTags.value.length > 0);

function tropeIdsSig(ids) {
  return JSON.stringify([...(ids || [])].map(String).sort());
}

function hydrateTropesFromChapter() {
  const ch = ((appState.project && appState.project.chapters) || []).find(
    (c) => c.id === appState.chapterId
  );
  const ids = ch && Array.isArray(ch.trope_ids) ? ch.trope_ids.map(String) : [];
  if (tropeIdsSig(ids) !== tropeIdsSig(selectedTropeIds.value)) {
    selectedTropeIds.value = ids;
  }
}

function toggleTrope(id) {
  toggleTropeSelection(id);
}

watch(() => appState.chapterId, hydrateTropesFromChapter);
watch(
  () => {
    const ch = ((appState.project && appState.project.chapters) || []).find(
      (c) => c.id === appState.chapterId
    );
    return ch ? tropeIdsSig(ch.trope_ids) : "";
  },
  hydrateTropesFromChapter
);
watch(
  () => appState.tropeRevision,
  () => {
    void refreshTropeIndex();
  }
);
onMounted(() => {
  hydrateTropesFromChapter();
  void refreshTropeIndex();
});

function rememberInstrCaret() {
  if (task.value === "outline_run") return;
  const el = instructionEl.value;
  if (!el) return;
  instrCaret.value = {
    start: el.selectionStart ?? instruction.value.length,
    end: el.selectionEnd ?? instruction.value.length,
  };
}

function rememberStepCaret(step, ev) {
  if (!step?.id) return;
  activeStepId.value = step.id;
  const el = ev?.target;
  if (!el || el.selectionStart == null) return;
  instrCaret.value = {
    start: el.selectionStart,
    end: el.selectionEnd ?? el.selectionStart,
  };
}

function setStepEl(id, el) {
  if (!id) return;
  if (el) stepEls.value[id] = el;
  else delete stepEls.value[id];
}

/** 点击角色标签：插入当前指令框（或指令队列焦点步） */
function insertCharacterName(name) {
  insertInstructionText(name);
  nextTick(() => {
    const caret = instrCaret.value.start;
    if (caret == null) return;
    if (instructionQueue.value && task.value === "continue") {
      const el = stepEls.value[activeStepId.value];
      if (!el) return;
      el.focus();
      el.setSelectionRange(caret, caret);
      return;
    }
    const el = instructionEl.value;
    if (!el) return;
    el.focus();
    el.setSelectionRange(caret, caret);
  });
}

function addInstructionStep() {
  if (instructionSteps.value.length >= MAX_INSTRUCTION_STEPS) return;
  const step = createInstructionStep("");
  instructionSteps.value.push(step);
  activeStepId.value = step.id;
  nextTick(() => {
    const el = stepEls.value[step.id];
    if (el) el.focus();
  });
}

function removeInstructionStep(id) {
  if (instructionSteps.value.length <= 1) {
    instructionSteps.value[0].text = "";
    return;
  }
  const idx = instructionSteps.value.findIndex((s) => s.id === id);
  if (idx < 0) return;
  instructionSteps.value.splice(idx, 1);
  if (activeStepId.value === id) {
    activeStepId.value = instructionSteps.value[Math.max(0, idx - 1)]?.id || "";
  }
}

function moveInstructionStep(id, dir) {
  const idx = instructionSteps.value.findIndex((s) => s.id === id);
  if (idx < 0) return;
  const j = idx + dir;
  if (j < 0 || j >= instructionSteps.value.length) return;
  const tmp = instructionSteps.value[idx];
  instructionSteps.value[idx] = instructionSteps.value[j];
  instructionSteps.value[j] = tmp;
}

function onInstructionQueueToggle(on) {
  if (on) {
    sectionQueue.value = false;
    floatExpanded.value = true;
    if (!instructionSteps.value.length) {
      instructionSteps.value.push(createInstructionStep(instruction.value || ""));
    } else if (
      instructionSteps.value.length === 1 &&
      !String(instructionSteps.value[0].text || "").trim() &&
      String(instruction.value || "").trim()
    ) {
      instructionSteps.value[0].text = instruction.value;
    }
    activeStepId.value = instructionSteps.value[0]?.id || "";
    return;
  }
  const joined = instructionSteps.value
    .map((s) => String(s.text || "").trim())
    .filter(Boolean)
    .join("\n");
  if (joined) instruction.value = joined;
}

watch(instructionQueue, (on) => {
  onInstructionQueueToggle(!!on);
});

watch(task, (id) => {
  if (id === "polish") floatExpanded.value = true;
});

const showAdvancedTasks = ref(false);
const ADVANCED_TASK_IDS = new Set([
  "outline",
  "consistency",
  "chapter_summary",
  "story_sync",
]);
const tasks = computed(() => {
  const all = [
    { id: "outline_run", label: t("ai.taskOutlineRun") },
    { id: "continue", label: t("ai.taskContinue") },
    { id: "polish", label: t("ai.taskPolish") },
    { id: "outline", label: t("ai.taskOutline") },
    { id: "consistency", label: t("ai.taskConsistency") },
    { id: "chapter_summary", label: t("ai.taskChapterSummary") },
    { id: "story_sync", label: t("ai.taskStorySync") },
  ];
  if (showAdvancedTasks.value) return all;
  return all.filter((x) => !ADVANCED_TASK_IDS.has(x.id));
});

watch(showAdvancedTasks, (on) => {
  if (!on && ADVANCED_TASK_IDS.has(task.value)) task.value = "continue";
});

const EDITOR_DRAFT_TASKS = new Set(["continue", "polish"]);

const useEditorDraft = computed(() => EDITOR_DRAFT_TASKS.has(task.value));

const currentTaskLabel = computed(() => {
  const row = tasks.value.find((x) => x.id === task.value);
  return (row && row.label) || t("ai.taskOutlineRun");
});

const selectedPlanCount = computed(
  () => (chapterPlan.value || []).filter((c) => c && c.selected !== false).length
);

/** 上方大纲或底部指令，任一有内容即可生成章节队列 */
const outlineSeedReady = computed(() => !!resolveBookOutlineSeed({
  bookOutline: bookOutline.value,
  instruction: instruction.value,
}));

const hasPendingOutlineChapter = computed(() => !!findFirstPendingOutlineChapter());

const previewMeta = computed(() => {
  const parts = [];
  const q = queueStatusLine();
  if (q) parts.push(q);
  if (appState.lastModelUsed) parts.push(appState.lastModelUsed);
  if (appState.generating) parts.push(t("status.generating"));
  if (appState.lastTruncated) parts.push(t("ai.truncatedLoop"));
  if (appState.lastIncomplete) parts.push(t("ai.incomplete"));
  const u = appState.lastUsage;
  if (u && (u.total_tokens || u.prompt_tokens || u.completion_tokens)) {
    const src = u.source === "api" ? "api" : t("ai.tokenEst");
    parts.push(
      `tokens ${u.total_tokens || (u.prompt_tokens || 0) + (u.completion_tokens || 0)} (${src})`
    );
  }
  if (appState.lastCostCny != null && appState.lastCostCny > 0) {
    parts.push(`¥${Number(appState.lastCostCny).toFixed(4)}`);
  }
  return parts.join(" · ");
});

const currentChapter = computed(() => {
  const list = (appState.project && appState.project.chapters) || [];
  return list.find((c) => c.id === appState.chapterId) || null;
});

const focusHint = computed(() => {
  const ch = currentChapter.value;
  if (!ch) return t("editor.noChapter");
  const arcs = (ch.focus_arc_ids || []).join(", ") || t("ai.noArc");
  const must = ch.must_do || t("ai.noMust");
  return t("ai.focusLine", { pov: ch.pov_lore_id || t("ai.noPov"), arcs, must });
});

const syncPatch = computed(() => {
  if (task.value !== "story_sync" || !appState.previewText) return null;
  const raw = appState.previewText.trim();
  const fence = raw.match(/```(?:json)?\s*([\s\S]*?)```/);
  const text = fence ? fence[1].trim() : raw;
  try {
    return JSON.parse(text);
  } catch {
    return null;
  }
});

const diffBase = computed(() => {
  if (task.value === "polish" && selection.value) return selection.value;
  return "";
});

const diffRows = computed(() => {
  if (!showDiff.value || !appState.previewText || !diffBase.value) return [];
  return lineDiff(diffBase.value, appState.previewText);
});

const showPanelPreview = computed(
  () => !useEditorDraft.value && task.value !== "outline_run"
);

const canSend = computed(
  () =>
    canStartMoreJobs(1) &&
    !sectionQueueState.running &&
    !outlineQueueState.running
);
const canCancel = computed(
  () =>
    !!appState.generating ||
    !!sectionQueueState.running ||
    !!outlineQueueState.running
);

/** 浮条是否处于生成中（应尽量收成单行） */
const floatBusy = computed(
  () => !!appState.generating || !!outlineQueueState.running || !!sectionQueueState.running
);

/**
 * 浮条上方扩展区可见性：
 * 生成中强制收起；任务芯片与下拉重复故不再渲染芯片行。
 */
const floatExtraVisible = computed(() => {
  if (showPanelPreview.value) return true;
  if (task.value === "continue" && instructionQueue.value) return true;
  if (task.value === "polish" && (floatExpanded.value || !!selection.value)) return true;
  if (floatBusy.value) return false;
  return !!floatExpanded.value;
});

const floatFootStatus = computed(() => {
  const oq = outlineQueueStatusLine();
  if (oq) return oq;
  const sq = queueStatusLine();
  if (sq) return sq;
  if (previewMeta.value) return previewMeta.value;
  return focusHint.value;
});

watch(floatBusy, (busy) => {
  if (busy && isFloat.value) floatExpanded.value = false;
});

async function onRun() {
  error.value = "";
  syncMsg.value = "";
  if (!appState.projectRoot) {
    error.value = t("project.needProject");
    return;
  }
  try {
    if (task.value === "outline_run") {
      // 主按钮：拆章写入目录后立刻按弹窗里的章开写正文
      // 目录可为空（会自动建占位章再拆）
      await onGenerateChapterQueue();
      return;
    }
    if (!appState.chapterId) {
      error.value = t("ai.needChapterOrOutline");
      return;
    }
    if (task.value === "continue") {
      const blocked = await guardEmptyChapterContinue();
      if (blocked) return;
    }
    if (task.value === "continue" && instructionQueue.value) {
      await runInstructionQueue({
        steps: instructionSteps.value,
        selection: selection.value,
      });
      return;
    }
    // 已取消「自动分节 / 小节」：续写与按纲都按整章一块
    sectionQueue.value = false;
    if (appState.dirty) await saveChapter();
    appState.draftPlacement = isBackgroundAnalysisTask(task.value)
      ? "panel"
      : useEditorDraft.value
        ? "editor"
        : "panel";
    appState.draftTask = task.value;
    appState.draftSelection = selection.value || "";
    appState.draftInstruction = instruction.value || "";
    appState.draftPersistInstruction = "";
    appState.draftRewriteBlockKey = "";
    appState.draftAnchorBlockKey = "";
    appState.draftBranchMode = "";
    appState.draftBranchNodeId = "";
    appState.draftForkFromVariantId = "";
    const base = {
      project_root: appState.projectRoot,
      chapter_id: appState.chapterId,
      task: task.value,
      instruction: instruction.value,
      selection: selection.value,
      selected_trope_ids: [...(selectedTropeIds.value || [])],
    };
    const req =
      task.value === "continue" || task.value === "outline"
        ? withBranchContext(base, "continue", "")
        : base;
    await runWriting(req);
  } catch (e) {
    error.value = String(e.message || e);
  }
}

/** 本章无章纲且有全书大纲时，裸续写软拦截 */
async function guardEmptyChapterContinue() {
  const project = appState.project;
  if (!project) return false;
  const ch = (project.chapters || []).find((c) => c.id === appState.chapterId);
  const hasSummary =
    ch &&
    (String(ch.summary || "").trim() ||
      (Array.isArray(ch.beats) && ch.beats.length > 0));
  if (hasSummary) return false;
  const bookOutlineText = String(
    project.book_outline || bookOutline.value || ""
  ).trim();
  if (!bookOutlineText) return false;
  const ok = await appConfirm(t("ai.noOutlineBody"), {
    title: t("ai.noOutlineTitle"),
    confirmText: t("ai.stillContinue"),
    cancelText: t("ai.goOutline"),
  });
  if (!ok) {
    task.value = "outline_run";
    floatExpanded.value = true;
    error.value = t("ai.noOutlineErr");
    return true;
  }
  return false;
}

async function onGenerateChapterQueue() {
  error.value = "";
  syncMsg.value = "";
  try {
    const seed = resolveBookOutlineSeed({
      bookOutline: bookOutline.value,
      instruction: instruction.value,
    });
    if (!seed) {
      error.value = (selectedTropeIds.value || []).length
        ? t("ai.needPromptOrTropes")
        : t("ai.needPrompt");
      floatExpanded.value = true;
      return;
    }
    const r = await runSplitAndApply({
      bookOutline: seed,
      instruction: instruction.value,
    });
    const n = (r.updatedIds || []).length + (r.createdIds || []).length;
    syncMsg.value = r.writingCancelled
      ? t("ai.wroteCancel", { n })
      : t("ai.wroteDone", { n });
  } catch (e) {
    const msg = String(e.message || e);
    if (isCancelledMsg(msg)) {
      syncMsg.value = msg;
      return;
    }
    error.value = msg;
    if (isFloat.value) floatExpanded.value = true;
  }
}

async function onSaveBookOutline() {
  error.value = "";
  try {
    const seed = resolveBookOutlineSeed({
      bookOutline: bookOutline.value,
      instruction: instruction.value,
    });
    await saveBookOutline(seed || bookOutline.value);
    syncMsg.value = t("ai.promptSaved");
  } catch (e) {
    error.value = String(e.message || e);
  }
}

async function onSplitChapters() {
  await onGenerateChapterQueue();
}

async function onContinueSplit() {
  error.value = "";
  syncMsg.value = "";
  try {
    const r = await runContinueOutline({
      instruction: instruction.value,
    });
    syncMsg.value = r.writingCancelled
      ? t("editor.continueSplitCancel", { n: (r.createdIds || []).length })
      : t("editor.continueSplitDone", { n: (r.createdIds || []).length });
  } catch (e) {
    const msg = String(e.message || e);
    if (isCancelledMsg(msg)) {
      syncMsg.value = msg;
      return;
    }
    error.value = msg;
    if (isFloat.value) floatExpanded.value = true;
  }
}

async function onApplyChapterPlan() {
  error.value = "";
  syncMsg.value = "";
  try {
    const r = await applyChapterPlan(chapterPlan.value, {
      instruction: instruction.value,
    });
    const n = r.updatedIds.length + r.createdIds.length;
    syncMsg.value = r.writingCancelled
      ? t("ai.wroteCancel", { n })
      : t("ai.wroteDone", { n });
  } catch (e) {
    error.value = String(e.message || e);
  }
}

async function onWriteAllByOutline() {
  error.value = "";
  syncMsg.value = "";
  try {
    await runFullOutlinePipeline({
      instruction: instruction.value,
      applyPlanFirst: selectedPlanCount.value > 0,
    });
  } catch (e) {
    error.value = String(e.message || e);
  }
}

async function onWriteOutlineToChapter() {
  error.value = "";
  const text = String(appState.previewText || "").trim();
  if (!text) {
    error.value = t("ai.noOutlinePreview");
    return;
  }
  if (!appState.chapterId) {
    error.value = t("editor.needChapter");
    return;
  }
  try {
    const ch = currentChapter.value;
    const bodyEmpty = isChapterBodyEmpty(
      appState.chapterContent,
      (ch && ch.title) || ""
    );
    let rewriteBody = false;
    if (!bodyEmpty) {
      const n = [...String(appState.chapterContent || "")].length;
      rewriteBody = await appConfirm(t("ai.newOutlineRewriteQ", { n }), {
        title: t("ai.newOutlineRewriteTitle"),
        confirmText: t("ai.newOutlineRewriteConfirm"),
        cancelText: t("ai.newOutlineKeep"),
      });
    }
    if (rewriteBody) {
      const empty = [createPlainBlock("")];
      applyBranchDoc(migrateBlocksToBranchDoc(empty));
      await saveChapter();
    }
    await updateChapterMeta(appState.chapterId, {
      summary: text,
      // 旧正文还在时不能标回 pending，否则目录会显示「待写」，用户再续写就会
      // 在旧结尾后追加一段，形成两个结尾。
      status: rewriteBody || bodyEmpty ? "pending" : "draft",
    });
    syncMsg.value = rewriteBody
      ? t("ai.newOutlineRewritten")
      : t("ai.wroteChapterOutline");
    appState.previewText = "";
  } catch (e) {
    error.value = String(e.message || e);
  }
}

/** 次要：把预览塞进全书大纲（慎用，章纲格式勿当全书大纲） */
async function onWriteOutlineToBook() {
  error.value = "";
  const text = String(appState.previewText || "").trim();
  if (!text) {
    error.value = t("ai.noOutlinePreview");
    return;
  }
  try {
    bookOutline.value = text;
    await saveBookOutline(text);
    syncMsg.value = t("ai.wroteBookOutline");
    task.value = "outline_run";
    floatExpanded.value = true;
  } catch (e) {
    error.value = String(e.message || e);
  }
}

function onFloatKeydown(e) {
  if (e.key !== "Enter") return;
  if (e.shiftKey) return;
  e.preventDefault();
  if (canSend.value) void onRun();
}

function clearInstruction() {
  instruction.value = "";
  instrCaret.value = { start: 0, end: 0 };
  if (instructionQueue.value) {
    instructionSteps.value = [createInstructionStep("")];
    activeStepId.value = instructionSteps.value[0].id;
  }
}

function runButtonLabel() {
  if (outlineQueueState.running) {
    if (outlineQueueState.phase === "splitting_chapters") {
      return isFloat.value ? t("ai.splittingShort") : t("ai.splittingLong");
    }
    return isFloat.value ? t("ai.outliningShort") : t("ai.outliningLong");
  }
  if (sectionQueueState.running) return isFloat.value ? t("ai.queueShort") : t("ai.queueLong");
  if (appState.generating) return isFloat.value ? t("ai.sendAgainShort") : t("ai.sendAgainLong");
  if (task.value === "outline_run") {
    return isFloat.value ? t("ai.genQueueShort") : t("ai.genChapterQueue");
  }
  if (task.value === "continue" && instructionQueue.value) {
    return isFloat.value ? t("ai.runQueueShort") : t("ai.runQueueLong", { n: filledStepCount.value });
  }
  return isFloat.value ? t("common.send") : t("ai.startGen");
}
function clearSelection() {
  selection.value = "";
}

async function onCancelAll() {
  if (outlineQueueState.running) cancelOutlineQueue();
  await rejectDraft();
}

async function onDiscard() {
  if (outlineQueueState.running) {
    cancelOutlineQueue();
  }
  if (appState.draftPlacement === "editor") {
    await rejectDraft();
  } else {
    clearDraftPreview();
    syncMsg.value = "";
  }
}

function onUndoAi() {
  undoLastAi();
}

async function onApplySync() {
  error.value = "";
  syncMsg.value = "";
  if (!syncPatch.value) {
    error.value = t("ai.badPatch");
    return;
  }
  try {
    const r = await applyStoryPatch(syncPatch.value);
    syncMsg.value = t("ai.applied", { items: (r.updated || []).join(", ") });
  } catch (e) {
    error.value = String(e.message || e);
  }
}

function onToggleLayout() {
  emit("toggle-layout");
}
</script>

<template>
  <div class="ai-panel-root" :data-layout="layout">
    <div v-if="isFloat" class="ai-float" :class="{ 'is-busy': floatBusy }" role="region" :aria-label="$t('ai.region')">
      <div v-if="floatExtraVisible" class="ai-float-extra">
        <!-- 浮条用下拉选任务，不再重复渲染芯片行 -->
        <div v-if="task === 'polish'" class="ai-float-selection">
          <div class="field-label-row">
            <span class="field-label">{{ $t("ai.selectionPolish") }}</span>
            <button
              type="button"
              class="clear-btn"
              :title="$t('ai.clearSelection')"
              :disabled="!selection"
              @click="clearSelection"
            >
              {{ $t("ai.clearShort") }}
            </button>
          </div>
          <textarea
            v-model="selection"
            rows="2"
            :placeholder="$t('ai.pastePolish')"
          />
        </div>
        <div
          v-if="characterTags.length && floatExpanded && !floatBusy"
          class="char-tag-row float-char-tags"
          :aria-label="$t('ai.localCast')"
        >
          <button
            v-for="c in characterTags"
            :key="c.id"
            type="button"
            class="char-tag"
            :title="$t('ai.insertChar', { title: c.title })"
            @click="insertCharacterName(c.title)"
          >
            {{ c.title }}
          </button>
        </div>
        <div
          v-if="showTropeRow && floatExpanded && !floatBusy"
          class="char-tag-row float-char-tags"
          :aria-label="$t('ai.localTropes')"
        >
          <span class="muted trope-row-label">{{ $t("ai.localTropes") }}</span>
          <button
            v-for="c in selectedTropeChips"
            :key="c.id"
            type="button"
            class="char-tag is-on"
            :class="{ 'is-kink': c.kind === 'kink' }"
            :title="$t('trope.selectHint')"
            @click="toggleTrope(c.id)"
          >
            {{ c.title }}
          </button>
          <span v-if="!selectedTropeChips.length" class="muted">{{ $t("ai.localTropesHint") }}</span>
        </div>
        <div v-if="task === 'continue'" class="ai-float-queue">
          <CapsuleSwitch
            v-model="instructionQueue"
            :label="$t('ai.instructionQueue')"
            :disabled="sectionQueueState.running"
          />
        </div>
        <div
          v-if="task === 'continue' && instructionQueue"
          class="instr-step-list float-steps"
        >
          <div
            v-for="(step, si) in instructionSteps"
            :key="step.id"
            class="instr-step"
            :class="{
              current:
                sectionQueueState.mode === 'manual' &&
                sectionQueueState.phase === 'writing' &&
                si === sectionQueueState.index - 1,
              done:
                sectionQueueState.mode === 'manual' &&
                (sectionQueueState.phase === 'done' ||
                  (sectionQueueState.phase === 'writing' && si < sectionQueueState.index - 1)),
            }"
          >
            <div class="instr-step-head">
              <span class="instr-step-idx">{{ si + 1 }}</span>
              <button
                type="button"
                class="step-icon-btn"
                :title="$t('common.up')"
                :disabled="si === 0 || sectionQueueState.running"
                @click="moveInstructionStep(step.id, -1)"
              >
                ↑
              </button>
              <button
                type="button"
                class="step-icon-btn"
                :title="$t('common.down')"
                :disabled="si >= instructionSteps.length - 1 || sectionQueueState.running"
                @click="moveInstructionStep(step.id, 1)"
              >
                ↓
              </button>
              <button
                type="button"
                class="step-icon-btn danger"
                :title="$t('common.delete')"
                :disabled="sectionQueueState.running"
                @click="removeInstructionStep(step.id)"
              >
                ×
              </button>
            </div>
            <textarea
              :ref="(el) => setStepEl(step.id, el)"
              v-model="step.text"
              rows="2"
              :placeholder="$t('ai.stepPh', { n: si + 1 })"
              :disabled="sectionQueueState.running"
              @focus="activeStepId = step.id"
              @select="rememberStepCaret(step, $event)"
              @click="rememberStepCaret(step, $event)"
              @keyup="rememberStepCaret(step, $event)"
            />
          </div>
          <button
            type="button"
            class="app-btn step-add-btn"
            :disabled="
              sectionQueueState.running || instructionSteps.length >= MAX_INSTRUCTION_STEPS
            "
            @click="addInstructionStep"
          >
            {{ $t("ai.addStep", { n: instructionSteps.length, max: MAX_INSTRUCTION_STEPS }) }}
          </button>
        </div>
        <template v-if="showPanelPreview">
          <div class="field preview-field">
            <label class="field-label">
              {{ $t("ai.preview") }}
              <CapsuleSwitch v-model="showDiff" label="Diff" class="diff-toggle" />
            </label>
            <p v-if="previewMeta" class="muted preview-meta">{{ previewMeta }}</p>
            <div v-if="diffRows.length" class="diff-box">
              <div
                v-for="(row, idx) in diffRows"
                :key="idx"
                class="diff-line"
                :class="row.type"
              >
                <span class="mark">{{
                  row.type === "add" ? "+" : row.type === "remove" ? "-" : " "
                }}</span>
                {{ row.text }}
              </div>
            </div>
            <textarea
              v-else
              class="preview"
              :value="appState.previewText"
              readonly
              rows="6"
            />
          </div>
          <div class="actions">
            <button
              v-if="task === 'story_sync'"
              type="button"
              class="app-btn app-btn-primary"
              :disabled="!syncPatch"
              @click="onApplySync"
            >
              {{ $t("ai.applyStoryPatch") }}
            </button>
            <button
              v-if="task === 'outline' && appState.previewText"
              type="button"
              class="app-btn app-btn-primary"
              @click="onWriteOutlineToChapter"
            >
              {{ $t("ai.writeChapterOutline") }}
            </button>
            <button
              v-if="task === 'outline' && appState.previewText"
              type="button"
              class="app-btn"
              :title="$t('ai.writeBookHint')"
              @click="onWriteOutlineToBook"
            >
              {{ $t("ai.writeBookOutline") }}
            </button>
            <button type="button" class="app-btn" @click="onDiscard">{{ $t("ai.discard") }}</button>
          </div>
        </template>
        <p v-if="syncMsg" class="muted float-sync-msg">{{ syncMsg }}</p>
      </div>

      <div class="ai-float-bar">
        <div class="ai-float-task-wrap">
          <select v-model="task" class="ai-float-task" :title="focusHint">
            <option v-for="t in tasks" :key="t.id" :value="t.id">{{ t.label }}</option>
          </select>
          <button
            type="button"
            class="link-btn ai-task-more"
            :title="showAdvancedTasks ? $t('ai.less') : $t('ai.more')"
            @click="showAdvancedTasks = !showAdvancedTasks"
          >
            {{ showAdvancedTasks ? $t("ai.less") : $t("ai.more") }}
          </button>
        </div>
        <textarea
          v-show="!(task === 'continue' && instructionQueue)"
          ref="instructionEl"
          v-model="floatPrompt"
          class="ai-float-input"
          rows="1"
          :placeholder="
            task === 'outline_run'
              ? $t('ai.promptEnterQueue')
              : $t('ai.instrEnterSend', { task: currentTaskLabel })
          "
          @select="rememberInstrCaret"
          @click="rememberInstrCaret"
          @keyup="rememberInstrCaret"
          @blur="rememberInstrCaret"
          @keydown="onFloatKeydown"
        />
        <div
          v-show="task === 'continue' && instructionQueue"
          class="ai-float-input queue-hint muted"
        >
          {{ $t("ai.queueOpenHint", { n: filledStepCount }) }}
        </div>
        <div class="ai-float-actions">
          <button
            type="button"
            class="ai-float-icon-btn"
            :title="floatExpanded ? $t('ai.collapseOpts') : $t('ai.expandOpts')"
            :disabled="floatBusy"
            @click="floatExpanded = !floatExpanded"
          >
            {{ floatExpanded && !floatBusy ? $t("ai.collapse") : $t("ai.more") }}
          </button>
          <button
            type="button"
            class="app-btn app-btn-primary ai-float-send"
            :disabled="!canSend || (instructionQueue && task === 'continue' && filledStepCount < 1)"
            @click="onRun"
          >
            {{ runButtonLabel() }}
          </button>
          <button
            type="button"
            class="app-btn"
            :disabled="!canCancel"
            :title="$t('ai.cancelAll')"
            @click="onCancelAll"
          >
            {{ $t("common.cancel") }}
          </button>
        </div>
      </div>

      <div class="ai-float-foot">
        <span class="muted tip" :title="floatFootStatus">{{ floatFootStatus }}</span>
        <span v-if="syncMsg && !floatExtraVisible" class="muted tip float-sync-inline" :title="syncMsg">{{
          syncMsg
        }}</span>
        <template v-if="task === 'outline_run'">
          <button
            type="button"
            class="link-btn"
            :disabled="!canSend"
            :title="$t('editor.continueSplitTitle')"
            @click="onContinueSplit"
          >
            {{ $t("ai.continueSplit") }}
          </button>
          <button
            type="button"
            class="link-btn"
            :disabled="!canSend || !hasPendingOutlineChapter"
            :title="$t('ai.writeAllHint')"
            @click="onWriteAllByOutline"
          >
            {{ $t("ai.writeAllShort") }}
          </button>
          <button
            type="button"
            class="link-btn"
            :disabled="!canSend"
            :title="$t('ai.savePrompt')"
            @click="onSaveBookOutline"
          >
            {{ $t("ai.savePromptShort") }}
          </button>
        </template>
        <CapsuleSwitch
          v-if="task === 'continue' && !floatExtraVisible"
          v-model="instructionQueue"
          :label="$t('ai.instructionQueue')"
          :disabled="sectionQueueState.running"
        />
        <GenProgressBar variant="compact" />
        <div class="ai-float-foot-actions">
          <button type="button" class="link-btn" @click="onUndoAi">{{ $t("ai.undo") }}</button>
          <button
            type="button"
            class="link-btn"
            :title="$t('ai.toDock')"
            @click="onToggleLayout"
          >
            {{ $t("ai.dock") }}
          </button>
        </div>
      </div>
    </div>

    <aside v-else class="ai-panel">
      <div class="dock-head">
        <h2 class="panel-heading">AI</h2>
        <button
          type="button"
          class="link-btn"
          :title="$t('ai.toFloat')"
          @click="onToggleLayout"
        >
          {{ $t("ai.floatMode") }}
        </button>
      </div>
      <p class="focus-hint muted">{{ focusHint }}</p>
      <div class="task-row">
        <button
          v-for="t in tasks"
          :key="t.id"
          type="button"
          class="chip"
          :class="task === t.id ? 'chip-active' : ''"
          @click="task = t.id"
        >
          {{ t.label }}
        </button>
        <button
          type="button"
          class="chip"
          :class="showAdvancedTasks ? 'chip-active' : ''"
          @click="showAdvancedTasks = !showAdvancedTasks"
        >
          {{ showAdvancedTasks ? $t("ai.less") : $t("ai.more") }}
        </button>
      </div>
      <div v-if="task === 'outline_run'" class="field outline-run-block">
        <div class="field-label-row">
          <label class="field-label">{{ $t("ai.creativePrompt") }}</label>
          <button
            type="button"
            class="clear-btn"
            :title="$t('ai.savePrompt')"
            :disabled="!canSend"
            @click="onSaveBookOutline"
          >
            {{ $t("ai.saveShort") }}
          </button>
        </div>
        <textarea
          v-model="bookOutline"
          rows="2"
          :placeholder="$t('ai.promptPh')"
          :disabled="outlineQueueState.running"
        />
        <div class="outline-run-actions">
          <button
            type="button"
            class="app-btn app-btn-primary"
            :disabled="!canSend || !outlineSeedReady"
            @click="onGenerateChapterQueue"
          >
            {{ $t("ai.genChapterQueue") }}
          </button>
          <button
            type="button"
            class="app-btn"
            :disabled="!canSend"
            @click="onContinueSplit"
          >
            {{ $t("editor.expandMore") }}
          </button>
          <button
            type="button"
            class="app-btn"
            :disabled="!canSend || !hasPendingOutlineChapter"
            :title="$t('ai.writeAllHint')"
            @click="onWriteAllByOutline"
          >
            {{ $t("editor.writeAll") }}
          </button>
        </div>
        <p
          v-if="outlineQueueStatusLine()"
          class="muted queue-status"
        >
          {{ outlineQueueStatusLine() }}
        </p>
      </div>
      <div v-if="task !== 'outline_run'" class="field">
        <div class="field-label-row">
          <label class="field-label">{{
            instructionQueue && task === 'continue'
              ? $t('ai.instructionQueue')
              : $t('ai.instruction')
          }}</label>
          <button
            type="button"
            class="clear-btn"
            :title="$t('ai.clearInstruction')"
            :disabled="instructionQueue ? filledStepCount < 1 : !instruction"
            @click="clearInstruction"
          >
            <svg viewBox="0 0 24 24" width="15" height="15" aria-hidden="true">
              <path
                fill="none"
                stroke="currentColor"
                stroke-width="2"
                stroke-linecap="round"
                stroke-linejoin="round"
                d="m13 11 9-9M14.6 12.6c1.1.9 1.4 2.4.8 3.6l-6.5 9.2c-.6.9-1.9 1.1-2.8.5l-4.2-3.1c-.9-.7-1.1-1.9-.5-2.8L8 14.1M5.4 15.4l4.2 3.1M11.8 12.4 8 8.6"
              />
            </svg>
          </button>
        </div>
        <div v-show="task === 'continue' && instructionQueue" class="instr-step-wrap">
          <div class="instr-step-list">
            <div
              v-for="(step, si) in instructionSteps"
              :key="step.id"
              class="instr-step"
              :class="{
                current:
                  sectionQueueState.mode === 'manual' &&
                  sectionQueueState.phase === 'writing' &&
                  si === sectionQueueState.index - 1,
                done:
                  sectionQueueState.mode === 'manual' &&
                  (sectionQueueState.phase === 'done' ||
                    (sectionQueueState.phase === 'writing' && si < sectionQueueState.index - 1)),
              }"
            >
              <div class="instr-step-head">
                <span class="instr-step-idx">{{ $t("ai.stepN", { n: si + 1 }) }}</span>
                <button
                  type="button"
                  class="step-icon-btn"
                  :title="$t('common.up')"
                  :disabled="si === 0 || sectionQueueState.running"
                  @click="moveInstructionStep(step.id, -1)"
                >
                  ↑
                </button>
                <button
                  type="button"
                  class="step-icon-btn"
                  :title="$t('common.down')"
                  :disabled="si >= instructionSteps.length - 1 || sectionQueueState.running"
                  @click="moveInstructionStep(step.id, 1)"
                >
                  ↓
                </button>
                <button
                  type="button"
                  class="step-icon-btn danger"
                  :title="$t('common.delete')"
                  :disabled="sectionQueueState.running"
                  @click="removeInstructionStep(step.id)"
                >
                  ×
                </button>
              </div>
              <textarea
                :ref="(el) => setStepEl(step.id, el)"
                v-model="step.text"
                rows="2"
                :placeholder="$t('ai.stepPhDock')"
                :disabled="sectionQueueState.running"
                @focus="activeStepId = step.id"
                @select="rememberStepCaret(step, $event)"
                @click="rememberStepCaret(step, $event)"
                @keyup="rememberStepCaret(step, $event)"
              />
            </div>
            <button
              type="button"
              class="app-btn step-add-btn"
              :disabled="
                sectionQueueState.running || instructionSteps.length >= MAX_INSTRUCTION_STEPS
              "
              @click="addInstructionStep"
            >
              {{ $t("ai.addStep", { n: instructionSteps.length, max: MAX_INSTRUCTION_STEPS }) }}
            </button>
          </div>
        </div>
        <textarea
          v-show="!(task === 'continue' && instructionQueue)"
          ref="instructionEl"
          v-model="instruction"
          rows="3"
          :placeholder="$t('ai.instrExample')"
          @select="rememberInstrCaret"
          @click="rememberInstrCaret"
          @keyup="rememberInstrCaret"
          @blur="rememberInstrCaret"
        />
        <div v-if="characterTags.length" class="char-tag-row" :aria-label="$t('ai.localCast')">
          <button
            v-for="c in characterTags"
            :key="c.id"
            type="button"
            class="char-tag"
            :title="$t('ai.insertChar', { title: c.title })"
            @click="insertCharacterName(c.title)"
          >
            {{ c.title }}
          </button>
        </div>
        <div v-if="showTropeRow" class="char-tag-row" :aria-label="$t('ai.localTropes')">
          <span class="muted trope-row-label">{{ $t("ai.localTropes") }}</span>
          <button
            v-for="c in selectedTropeChips"
            :key="c.id"
            type="button"
            class="char-tag is-on"
            :class="{ 'is-kink': c.kind === 'kink' }"
            :title="$t('trope.selectHint')"
            @click="toggleTrope(c.id)"
          >
            {{ c.title }}
          </button>
          <span v-if="!selectedTropeChips.length" class="muted">{{ $t("ai.localTropesHint") }}</span>
        </div>
      </div>
      <div v-if="task === 'continue'" class="field queue-field">
        <CapsuleSwitch
          v-model="instructionQueue"
          :label="$t('ai.instructionQueueLong')"
          :disabled="sectionQueueState.running"
        />
        <p
          v-if="
            sectionQueueState.running ||
            sectionQueueState.phase === 'done' ||
            outlineQueueState.running ||
            outlineQueueState.phase === 'done'
          "
          class="muted queue-status"
        >
          {{ outlineQueueStatusLine() || queueStatusLine() }}
        </p>
        <ol
          v-if="sectionQueueState.sections.length && sectionQueueState.mode === 'plan'"
          class="queue-list"
        >
          <li
            v-for="(sec, qi) in sectionQueueState.sections"
            :key="`${qi}-${sec.title}`"
            :class="{
              current: sectionQueueState.phase === 'writing' && qi === sectionQueueState.index - 1,
              done:
                sectionQueueState.phase === 'done' ||
                (sectionQueueState.phase === 'writing' && qi < sectionQueueState.index - 1),
            }"
          >
            {{ sec.title }}
          </li>
        </ol>
      </div>
      <div class="field">
        <div class="field-label-row">
          <label class="field-label">{{ $t("ai.selectionPolishLong") }}</label>
          <button
            type="button"
            class="clear-btn"
            :title="$t('ai.clearSelection')"
            :disabled="!selection"
            @click="clearSelection"
          >
            <svg viewBox="0 0 24 24" width="15" height="15" aria-hidden="true">
              <path
                fill="none"
                stroke="currentColor"
                stroke-width="2"
                stroke-linecap="round"
                stroke-linejoin="round"
                d="m13 11 9-9M14.6 12.6c1.1.9 1.4 2.4.8 3.6l-6.5 9.2c-.6.9-1.9 1.1-2.8.5l-4.2-3.1c-.9-.7-1.1-1.9-.5-2.8L8 14.1M5.4 15.4l4.2 3.1M11.8 12.4 8 8.6"
              />
            </svg>
          </button>
        </div>
        <textarea v-model="selection" rows="3" :placeholder="$t('ai.pastePolish')" />
      </div>
      <div class="actions">
        <button
          type="button"
          class="app-btn app-btn-primary"
          :disabled="!canSend || (instructionQueue && task === 'continue' && filledStepCount < 1)"
          @click="onRun"
        >
          {{ runButtonLabel() }}
        </button>
        <button
          type="button"
          class="app-btn"
          :disabled="!canCancel"
          :title="$t('ai.cancelAll')"
          @click="onCancelAll"
        >
          {{ $t("common.cancel") }}
        </button>
        <button type="button" class="app-btn" @click="onUndoAi">{{ $t("ai.undoLastAi") }}</button>
      </div>
      <div class="progress-slot">
        <GenProgressBar variant="panel" />
      </div>

      <div v-if="useEditorDraft" class="editor-draft-hint muted">
        <p>{{ $t("ai.draftHint1") }}</p>
        <p v-if="task === 'continue' && instructionQueue">
          {{ $t("ai.draftHint2") }}
        </p>
        <p v-else-if="task === 'continue'">
          {{ $t("ai.draftHint3") }}
        </p>
        <p>{{ $t("ai.draftHint4") }}</p>
        <p v-if="previewMeta" class="preview-meta">{{ previewMeta }}</p>
        <button
          v-if="canCancel && (appState.draftPlacement === 'editor' || sectionQueueState.running || outlineQueueState.running)"
          type="button"
          class="app-btn"
          style="margin-top: 8px"
          @click="onDiscard"
        >
          {{ $t("ai.cancelGen") }}
        </button>
      </div>

      <template v-if="!useEditorDraft && task !== 'outline_run'">
        <div class="field preview-field">
          <label class="field-label">
            {{ $t("ai.preview") }}
            <CapsuleSwitch v-model="showDiff" label="Diff" class="diff-toggle" />
          </label>
          <p v-if="previewMeta" class="muted preview-meta">{{ previewMeta }}</p>
          <div v-if="diffRows.length" class="diff-box">
            <div
              v-for="(row, idx) in diffRows"
              :key="idx"
              class="diff-line"
              :class="row.type"
            >
              <span class="mark">{{
                row.type === "add" ? "+" : row.type === "remove" ? "-" : " "
              }}</span>
              {{ row.text }}
            </div>
          </div>
          <textarea
            v-else
            class="preview"
            :value="appState.previewText"
            readonly
            rows="12"
          />
        </div>
        <div class="actions">
          <button
            v-if="task === 'story_sync'"
            type="button"
            class="app-btn app-btn-primary"
            :disabled="!syncPatch"
            @click="onApplySync"
          >
            {{ $t("ai.applyStoryPatch") }}
          </button>
          <button
            v-if="task === 'outline' && appState.previewText"
            type="button"
            class="app-btn app-btn-primary"
            @click="onWriteOutlineToChapter"
          >
            {{ $t("ai.writeChapterOutline") }}
          </button>
          <button
            v-if="task === 'outline' && appState.previewText"
            type="button"
            class="app-btn"
            :title="$t('ai.writeBookHint')"
            @click="onWriteOutlineToBook"
          >
            {{ $t("ai.writeBookOutline") }}
          </button>
          <button type="button" class="app-btn" @click="onDiscard">{{ $t("ai.discard") }}</button>
        </div>
      </template>

      <p v-if="syncMsg" class="muted">{{ syncMsg }}</p>
    </aside>
  </div>
</template>

<style scoped>
.ai-panel-root {
  display: contents;
}
.ai-panel-root[data-layout="float"] {
  display: flex;
  flex-direction: column;
  flex-shrink: 0;
  width: 100%;
  min-height: 0;
  /* 浮条最高不超过编辑器可用高度，超出部分由 ai-float-extra 内部滚动 */
  max-height: calc(100% - 10px);
  overflow: hidden;
  pointer-events: auto;
}
.ai-panel-root[data-layout="float"] > .ai-float {
  flex: 1 1 auto;
  min-height: 0;
}
.ai-panel-root[data-layout="dock"] {
  display: flex;
  flex-shrink: 0;
  align-self: stretch;
  min-height: 0;
}
.ai-panel {
  width: 320px;
  flex-shrink: 0;
  align-self: stretch;
  border-left: none;
  padding: 14px 16px;
  background: var(--panel);
  overflow: auto;
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow);
  display: flex;
  flex-direction: column;
  min-height: 0;
}
.dock-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 2px;
}
.dock-head .panel-heading {
  margin: 0;
}
.focus-hint {
  font-size: 11px;
  line-height: 1.4;
  margin: 0 0 6px;
  flex-shrink: 0;
}
.field-label-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.field-label-row .field-label {
  margin: 0;
}
.clear-btn {
  flex-shrink: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 28px;
  height: 28px;
  padding: 0 6px;
  border: none;
  border-radius: var(--radius-pill);
  background: transparent;
  color: var(--muted);
  cursor: pointer;
  font-size: 12px;
  font-weight: 600;
}
.clear-btn:hover:not(:disabled) {
  background: var(--accent-soft);
  color: var(--accent-hover);
}
.clear-btn:disabled {
  opacity: 0.35;
  cursor: default;
}
.char-tag-row {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 8px;
}
.trope-row-label {
  font-size: 11px;
  align-self: center;
}
.char-tag {
  border: none;
  background: var(--chip-bg);
  color: var(--text);
  border-radius: var(--radius-pill);
  padding: 3px 10px;
  cursor: pointer;
  font-size: 12px;
  font-weight: 600;
  line-height: 1.4;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.char-tag:hover {
  background: var(--accent-soft);
  color: var(--accent-hover);
}
.char-tag.is-on {
  background: var(--accent);
  color: #fff;
}
.char-tag.is-on:hover {
  background: var(--accent-hover);
  color: #fff;
}
.char-tag.is-kink:not(.is-on) {
  outline: 1px dashed color-mix(in srgb, var(--accent) 40%, transparent);
  outline-offset: -1px;
}
.queue-field {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.queue-status {
  font-size: 12px;
  margin: 0;
}
.queue-list {
  margin: 0;
  padding-left: 1.2em;
  font-size: 12px;
  line-height: 1.6;
}
.queue-list li.current {
  font-weight: 700;
  color: var(--accent-hover, var(--accent));
}
.queue-list li.done {
  opacity: 0.55;
}
.ai-float-queue {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px 12px;
  margin-top: 8px;
}
.instr-step-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin-top: 8px;
}
.instr-step-list.float-steps {
  max-height: 280px;
  overflow: auto;
  padding-right: 2px;
}
.instr-step {
  border: 1px solid color-mix(in srgb, var(--muted) 28%, transparent);
  border-radius: var(--radius-md);
  padding: 8px;
  background: var(--surface-solid, #fafafa);
}
.instr-step.current {
  border-color: var(--accent);
  box-shadow: 0 0 0 1px color-mix(in srgb, var(--accent) 35%, transparent);
}
.instr-step.done {
  opacity: 0.62;
}
.instr-step-head {
  display: flex;
  align-items: center;
  gap: 4px;
  margin-bottom: 6px;
}
.instr-step-idx {
  font-size: 12px;
  font-weight: 700;
  margin-right: auto;
  color: var(--accent-hover, var(--accent));
}
.instr-step textarea {
  width: 100%;
  box-sizing: border-box;
  resize: vertical;
  min-height: 48px;
}
.step-icon-btn {
  border: none;
  background: transparent;
  color: var(--muted);
  cursor: pointer;
  font-size: 13px;
  font-weight: 700;
  line-height: 1;
  padding: 2px 6px;
  border-radius: 4px;
}
.step-icon-btn:hover:not(:disabled) {
  background: var(--accent-soft);
  color: var(--accent-hover);
}
.step-icon-btn.danger:hover:not(:disabled) {
  color: #b33;
}
.step-icon-btn:disabled {
  opacity: 0.35;
  cursor: default;
}
.step-add-btn {
  align-self: flex-start;
}
.ai-float-input.queue-hint {
  display: flex;
  align-items: center;
  min-height: 36px;
  padding: 0 10px;
  font-size: 12px;
}
.task-row {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin: 10px 0;
  flex-shrink: 0;
}
.chip {
  border: none;
  background: var(--chip-bg);
  color: var(--muted);
  border-radius: var(--radius-pill);
  padding: 4px 10px;
  cursor: pointer;
  font-size: 12px;
  font-weight: 600;
}
.chip-active {
  background: var(--accent-soft);
  color: var(--accent-hover);
}
.actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 8px;
  flex-shrink: 0;
}
.progress-slot {
  flex: 0 0 auto;
  height: auto;
  max-height: 36px;
  margin: 8px 0 4px;
  overflow: hidden;
}
.editor-draft-hint {
  margin-top: 12px;
  font-size: 12px;
  line-height: 1.5;
}
.editor-draft-hint p {
  margin: 0 0 6px;
}
.outline-run-block {
  margin-top: 4px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.outline-run-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  align-items: center;
}
.outline-run-block .queue-status {
  font-size: 12px;
  margin: 0;
}
.preview-field {
  flex: 1 1 auto;
  min-height: 120px;
  margin-top: 8px;
}
.preview {
  font-family: var(--font-mono);
  font-size: 12px;
  min-height: 100px;
  resize: vertical;
}
.diff-toggle {
  margin-left: 8px;
  font-weight: 500;
  font-size: 12px;
  color: var(--muted);
}
.preview-meta {
  font-size: 11px;
  margin: 4px 0 6px;
}
.diff-box {
  max-height: 220px;
  overflow: auto;
  font-family: var(--font-mono);
  font-size: 11px;
  line-height: 1.45;
  background: var(--surface-solid);
  border-radius: var(--radius-md);
  padding: 8px;
  box-shadow: var(--shadow-sm);
}
.diff-line {
  white-space: pre-wrap;
  word-break: break-word;
}
.diff-line.add {
  background: rgba(46, 160, 67, 0.18);
  color: #1a7f37;
}
.diff-line.remove {
  background: rgba(248, 81, 73, 0.16);
  color: #cf222e;
}
.mark {
  display: inline-block;
  width: 1em;
  opacity: 0.7;
}
.error {
  color: var(--error);
  margin-top: 8px;
}
.link-btn {
  border: none;
  background: transparent;
  color: var(--muted);
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
  padding: 2px 6px;
  border-radius: var(--radius-pill);
}
.link-btn:hover {
  color: var(--accent-hover);
  background: var(--accent-soft);
}

/* —— 浮条 —— */
.ai-float {
  flex-shrink: 0;
  margin: 0 4px 4px;
  padding: 6px 10px 5px;
  background: var(--panel, #fff);
  border: 1px solid color-mix(in srgb, var(--accent) 18%, transparent);
  border-radius: 14px;
  box-shadow: 0 6px 20px rgba(0, 0, 0, 0.08), var(--shadow-sm, none);
  z-index: 12;
  /* 浮条展开后内容可能高于编辑器可用高度：限制总高，让中部滚动，底栏始终可见 */
  display: flex;
  flex-direction: column;
  min-height: 0;
  box-sizing: border-box;
  overflow: hidden;
}
.ai-float.is-busy {
  padding-top: 5px;
  padding-bottom: 4px;
}
.ai-float-extra {
  flex: 0 1 auto;
  min-height: 0;
  overflow-y: auto;
  margin-bottom: 6px;
  padding-bottom: 6px;
  border-bottom: 1px solid color-mix(in srgb, var(--muted) 25%, transparent);
}
.ai-float-tasks {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-bottom: 8px;
}
.ai-float-selection textarea {
  width: 100%;
  box-sizing: border-box;
  min-height: 48px;
  resize: vertical;
}
.float-char-tags {
  flex-wrap: nowrap;
  overflow-x: auto;
  margin-top: 4px;
  gap: 4px;
  padding-bottom: 2px;
  -webkit-overflow-scrolling: touch;
}
.float-char-tags .char-tag {
  flex: 0 0 auto;
  padding: 2px 8px;
  font-size: 11px;
}
.float-sync-msg {
  margin: 4px 0 0;
  font-size: 11px;
}
.float-sync-inline {
  flex: 0 1 160px;
  max-width: 220px;
}
.ai-float-bar {
  display: flex;
  align-items: flex-end;
  gap: 6px;
  flex-shrink: 0;
}
.ai-float-task-wrap {
  flex: 0 0 auto;
  display: inline-flex;
  align-items: center;
  gap: 4px;
}
.ai-task-more {
  font-size: 11px;
  white-space: nowrap;
}
.ai-float-task {
  height: 32px;
  border: 1px solid color-mix(in srgb, var(--muted) 35%, transparent);
  border-radius: var(--radius-pill);
  background: var(--surface-solid, #f7f7f7);
  color: var(--text);
  font-size: 12px;
  font-weight: 650;
  padding: 0 8px;
  cursor: pointer;
}
.ai-float-input {
  flex: 1 1 auto;
  min-width: 0;
  min-height: 32px;
  max-height: 72px;
  margin: 0;
  padding: 6px 10px;
  border: 1px solid color-mix(in srgb, var(--muted) 30%, transparent);
  border-radius: 10px;
  background: var(--surface-solid, #fafafa);
  color: var(--text);
  font-size: 13px;
  line-height: 1.4;
  resize: none;
  field-sizing: content;
}
.ai-float-input:focus {
  outline: 1px solid color-mix(in srgb, var(--accent) 55%, transparent);
  border-color: color-mix(in srgb, var(--accent) 45%, transparent);
}
.ai-float-actions {
  display: flex;
  flex-wrap: nowrap;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
}
.ai-float-send {
  min-width: 56px;
  padding-left: 10px;
  padding-right: 10px;
}
.ai-float-icon-btn {
  border: none;
  background: var(--chip-bg, #f0f0f0);
  color: var(--muted);
  border-radius: var(--radius-pill);
  padding: 5px 8px;
  font-size: 11px;
  font-weight: 600;
  cursor: pointer;
}
.ai-float-icon-btn:hover:not(:disabled) {
  background: var(--accent-soft);
  color: var(--accent-hover);
}
.ai-float-icon-btn:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
.ai-float-foot {
  display: flex;
  flex-wrap: nowrap;
  align-items: center;
  gap: 6px 8px;
  margin-top: 4px;
  min-height: 20px;
  flex-shrink: 0;
  overflow: hidden;
}
.ai-float-foot .tip {
  font-size: 11px;
  flex: 1 1 80px;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.ai-float-foot :deep(.gen-progress.compact) {
  flex: 0 0 140px;
  width: 140px;
  max-width: 140px;
  height: 18px;
  max-height: 20px;
}
.ai-float-foot-actions {
  display: flex;
  gap: 2px;
  margin-left: auto;
  flex-shrink: 0;
}
</style>
