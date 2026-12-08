/**
 * 长篇批量生产队列：按合同顺序逐章跑流水线，支持暂停/继续/停止。
 * 代码路径: kk_novel_ai/src/services/longformQueue.js
 *
 * 断点续跑依赖已落库的合同状态：status=committed 的章会被跳过。
 */
import { reactive } from "vue";
import { appState } from "../stores/appState.js";
import { listLongformContracts, getLongformConfig } from "./longformClient.js";
import { writeChapterFromContract } from "./longformChapter.js";
import { t } from "../i18n/index.js";

const QUEUE_STORAGE_KEY = "kk_longform_queue_v1";

/** 上次被中断的队列（刷新/崩溃后恢复入口） */
export const longformQueueRestore = reactive({
  available: false,
  chapterIds: [],
});

let queueChapterIds = [];

export const longformQueueState = reactive({
  running: false,
  paused: false,
  cancelled: false,
  currentChapterId: "",
  currentTitle: "",
  index: 0,
  total: 0,
  done: 0,
  failed: 0,
  skipped: 0,
  costCny: 0,
  budgetCny: 0,
  message: "",
  log: [],
});

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function resetQueue() {
  longformQueueState.running = false;
  longformQueueState.paused = false;
  longformQueueState.cancelled = false;
  longformQueueState.currentChapterId = "";
  longformQueueState.currentTitle = "";
  longformQueueState.index = 0;
  longformQueueState.total = 0;
  longformQueueState.done = 0;
  longformQueueState.failed = 0;
  longformQueueState.skipped = 0;
  longformQueueState.costCny = 0;
  longformQueueState.budgetCny = 0;
  longformQueueState.message = "";
  longformQueueState.log = [];
}

function pushLog(row) {
  longformQueueState.log.unshift(row);
  if (longformQueueState.log.length > 200) longformQueueState.log.pop();
}

function persistQueue() {
  try {
    if (!longformQueueState.running && !longformQueueState.paused) return;
    localStorage.setItem(
      QUEUE_STORAGE_KEY,
      JSON.stringify({
        running: longformQueueState.running,
        paused: longformQueueState.paused,
        chapterIds: queueChapterIds,
        total: longformQueueState.total,
        done: longformQueueState.done,
        failed: longformQueueState.failed,
        skipped: longformQueueState.skipped,
        costCny: longformQueueState.costCny,
        budgetCny: longformQueueState.budgetCny,
        updatedAt: Date.now(),
      })
    );
  } catch {
    /* ignore */
  }
}

function clearPersistedQueue() {
  try {
    localStorage.removeItem(QUEUE_STORAGE_KEY);
  } catch {
    /* ignore */
  }
}

function loadPersistedQueue() {
  try {
    const raw = localStorage.getItem(QUEUE_STORAGE_KEY);
    if (!raw) return;
    const saved = JSON.parse(raw);
    if (!saved || !Array.isArray(saved.chapterIds) || !saved.chapterIds.length) return;
    if (!saved.running && !saved.paused) return;
    longformQueueRestore.available = true;
    longformQueueRestore.chapterIds = saved.chapterIds;
    longformQueueState.total = Number(saved.total) || saved.chapterIds.length;
    longformQueueState.done = Number(saved.done) || 0;
    longformQueueState.failed = Number(saved.failed) || 0;
    longformQueueState.skipped = Number(saved.skipped) || 0;
    longformQueueState.costCny = Number(saved.costCny) || 0;
    longformQueueState.budgetCny = Number(saved.budgetCny) || 0;
    longformQueueState.message = t("longform.queueInterrupted");
  } catch {
    /* ignore */
  }
}

loadPersistedQueue();

function titleOf(chapterId) {
  const ch = ((appState.project && appState.project.chapters) || []).find(
    (c) => c.id === chapterId
  );
  return (ch && ch.title) || chapterId;
}

async function waitWhilePaused() {
  while (longformQueueState.paused && !longformQueueState.cancelled) {
    await sleep(300);
  }
}

export function pauseLongformQueue() {
  if (longformQueueState.running) {
    longformQueueState.paused = true;
    persistQueue();
  }
}

export function resumeLongformQueue() {
  longformQueueState.paused = false;
  persistQueue();
}

export function cancelLongformQueue() {
  longformQueueState.cancelled = true;
  persistQueue();
}

/**
 * @param {{ limit?: number, continueOnError?: boolean, chapterIds?: string[] }} opts
 */
export async function startLongformQueue({
  limit = 5,
  continueOnError = true,
  chapterIds = null,
} = {}) {
  if (longformQueueState.running) {
    throw new Error(t("longform.queueRunning"));
  }
  const root = appState.projectRoot;
  if (!root) throw new Error(t("longform.needProject"));

  const contracts = await listLongformContracts(root);
  const config = await getLongformConfig(root).catch(() => null);
  const budget = Number(config && config.budget_cny) || 0;
  let selected;
  if (Array.isArray(chapterIds) && chapterIds.length) {
    const byId = new Map(contracts.map((row) => [row.chapter_id, row]));
    selected = chapterIds
      .map((id) => byId.get(id))
      .filter(Boolean)
      .filter((row) => row.status !== "committed");
  } else {
    const pending = contracts.filter((row) => row.status !== "committed");
    selected = pending.slice(0, Math.max(1, Number(limit) || 1));
  }
  if (!selected.length) {
    clearPersistedQueue();
    longformQueueRestore.available = false;
    longformQueueRestore.chapterIds = [];
    throw new Error(t("longform.queueEmpty"));
  }

  resetQueue();
  queueChapterIds = selected.map((row) => row.chapter_id);
  longformQueueRestore.available = false;
  longformQueueRestore.chapterIds = [];
  longformQueueState.running = true;
  longformQueueState.total = selected.length;
  longformQueueState.budgetCny = budget;
  persistQueue();

  try {
    let budgetStopped = false;
    let blockedStopped = false;
    for (let i = 0; i < selected.length; i += 1) {
      if (longformQueueState.cancelled) break;
      await waitWhilePaused();
      if (longformQueueState.cancelled) break;
      if (budget > 0 && longformQueueState.costCny >= budget) {
        budgetStopped = true;
        pushLog({
          chapterId: "",
          title: t("longform.queueBudgetStop", { budget }),
          ok: false,
          message: t("longform.queueBudgetStop", { budget }),
        });
        break;
      }

      const row = selected[i];
      longformQueueState.index = i + 1;
      longformQueueState.currentChapterId = row.chapter_id;
      longformQueueState.currentTitle =
        row.title || titleOf(row.chapter_id);
      longformQueueState.message = t("longform.queueWriting", {
        n: i + 1,
        total: selected.length,
        title: longformQueueState.currentTitle,
      });

      try {
        const r = await writeChapterFromContract({
          chapterId: row.chapter_id,
          force: false,
        });
        longformQueueState.costCny += Number(r && r.cost) || 0;
        if (r && r.blocked) {
          longformQueueState.failed += 1;
          pushLog({
            chapterId: row.chapter_id,
            title: row.title,
            ok: false,
            message: t("longform.queueBlockedStop", { chapter: i + 1 }),
          });
          blockedStopped = true;
          break;
        }
        if (r.ok) {
          longformQueueState.done += 1;
          pushLog({
            chapterId: row.chapter_id,
            title: longformQueueState.currentTitle,
            ok: true,
            message: r.audit && r.audit.verdict ? r.audit.verdict : "pass",
          });
        } else if (r.needConfirm) {
          longformQueueState.skipped += 1;
          pushLog({
            chapterId: row.chapter_id,
            title: longformQueueState.currentTitle,
            ok: false,
            message: t("longform.queueHasBody"),
          });
        } else if (r.blocked) {
          longformQueueState.failed += 1;
          const first = (r.audit && r.audit.p0 && r.audit.p0[0]) || null;
          pushLog({
            chapterId: row.chapter_id,
            title: longformQueueState.currentTitle,
            ok: false,
            message: first ? first.message : t("longform.queueBlocked"),
          });
          if (!continueOnError) break;
        }
      } catch (e) {
        longformQueueState.failed += 1;
        pushLog({
          chapterId: row.chapter_id,
          title: longformQueueState.currentTitle,
          ok: false,
          message: String(e.message || e),
        });
        if (!continueOnError) break;
      }
      persistQueue();
      await sleep(200);
    }
    longformQueueState.message = longformQueueState.cancelled
      ? t("longform.queueCancelled")
      : blockedStopped
        ? t("longform.queueBlockedStop", { chapter: longformQueueState.done + longformQueueState.failed })
        : budgetStopped
          ? t("longform.queueBudgetStop", { budget })
          : t("longform.queueDone", {
              ok: longformQueueState.done,
              failed: longformQueueState.failed,
              skipped: longformQueueState.skipped,
            });
  } finally {
    longformQueueState.running = false;
    longformQueueState.paused = false;
    longformQueueState.currentChapterId = "";
    longformQueueState.currentTitle = "";
    queueChapterIds = [];
    clearPersistedQueue();
  }
}
