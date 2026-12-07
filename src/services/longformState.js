/**
 * 长篇故事状态：从正文抽取并写入实体/事件/伏笔/知识/快照
 * 代码路径: kk_novel_ai/src/services/longformState.js
 */
import { appState } from "../stores/appState.js";
import { runLongformTask } from "./longformRun.js";
import { parseLlmJson } from "../utils/llmJson.js";
import { t } from "../i18n/index.js";
import {
  getLongformStateSummary,
  clearLongformChapterState,
  listLongformEntities,
  upsertLongformEntity,
  appendLongformEvent,
  upsertLongformThread,
  upsertLongformKnowledge,
  saveLongformSnapshot,
  saveLongformStateBackup,
} from "./longformClient.js";

function needRoot() {
  const root = appState.projectRoot;
  if (!root) throw new Error(t("longform.needProject"));
  return root;
}

function resultText(result) {
  return String((result && (result.raw_text || result.text)) || "").trim();
}

function arr(value) {
  return Array.isArray(value) ? value : [];
}

export async function loadStateSummary() {
  const root = needRoot();
  return await getLongformStateSummary(root);
}

export async function extractChapterState({
  chapterId,
  instruction = "",
} = {}) {
  const root = needRoot();
  const cid = chapterId || appState.chapterId;
  if (!cid) throw new Error(t("longform.needChapter"));

  const result = await runLongformTask(t("longform.extractingState"), {
    project_root: root,
    chapter_id: cid,
    task: "state_extract",
    instruction,
    selection: "",
  });
  const text = resultText(result);
  const data = parseLlmJson(text);
  if (!data || typeof data !== "object") {
    throw new Error(t("longform.badStateJson"));
  }

  const entities = arr(data.new_entities);
  const events = arr(data.events);
  const threads = arr(data.threads);
  const knowledge = arr(data.knowledge);

  // 同一章重复抽取时先清掉本章事件/知识差，避免事件翻倍；实体/伏笔/快照是 upsert。
  await clearLongformChapterState(root, cid);

  const knownEntities = await listLongformEntities(root, "", 200);
  const entityByName = new Map(knownEntities.map((row) => [row.name, row]));

  for (const item of entities) {
    const name = String(item.name || "").trim();
    if (!name) continue;
    const saved = await upsertLongformEntity(root, {
      id: String(item.id || ""),
      kind: String(item.kind || "entity"),
      name,
      value: item,
    });
    if (saved) entityByName.set(saved.name, saved);
  }

  for (const item of events) {
    await appendLongformEvent(root, cid, item);
    // 事件里的 changes 同步到实体当前状态（例如 林凡.境界→炼气七层）
    for (const change of arr(item.changes)) {
      const name = String(change.entity || "").trim();
      const field = String(change.field || "").trim();
      if (!name || !field) continue;
      const existing = entityByName.get(name);
      const base =
        existing && existing.value && typeof existing.value === "object"
          ? existing.value
          : {};
      const value = {
        ...base,
        name,
        state: {
          ...(base.state && typeof base.state === "object" ? base.state : {}),
          [field]: change.to,
        },
      };
      const saved = await upsertLongformEntity(root, {
        id: existing ? existing.id : "",
        kind: existing ? existing.kind : "entity",
        name,
        value,
      });
      if (saved) entityByName.set(saved.name, saved);
    }
  }

  for (const item of threads) {
    const op = String(item.op || "").toLowerCase();
    const status = op === "payoff" || op === "close" ? "closed" : "open";
    await upsertLongformThread(root, {
      id: String(item.id || ""),
      status,
      value: item,
    });
  }

  for (const item of knowledge) {
    const character = String(item.character || "").trim();
    const fact = String(item.knows || item.fact || "").trim();
    if (!character || !fact) continue;
    await upsertLongformKnowledge(root, {
      id: String(item.id || ""),
      character,
      fact,
      chapterId: cid,
      value: item,
    });
  }

  const chapterNo = Number(data.chapter_no || 0) || null;
  await saveLongformSnapshot(root, cid, {
    chapter_no: chapterNo,
    extracted_at: new Date().toISOString(),
    counts: {
      entities: entities.length,
      events: events.length,
      threads: threads.length,
      knowledge: knowledge.length,
      uncertain: arr(data.uncertain).length,
    },
    events,
    threads,
    knowledge,
    uncertain: arr(data.uncertain),
  });
  // 保存“本章结束后”的完整状态，供按章回滚使用。
  await saveLongformStateBackup(root, cid);

  return {
    counts: {
      entities: entities.length,
      events: events.length,
      threads: threads.length,
      knowledge: knowledge.length,
      uncertain: arr(data.uncertain).length,
    },
    snapshot: data,
  };
}
