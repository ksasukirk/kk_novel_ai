/**
 * 长篇规划生成：卷 / 弧 / 章合同
 * 代码路径: kk_novel_ai/src/services/longformPlan.js
 */
import { appState } from "../stores/appState.js";
import { runLongformTask } from "./longformRun.js";
import { parseLlmJson } from "../utils/llmJson.js";
import {
  saveLongformPlan,
  saveLongformContract,
  listLongformPlans,
} from "./longformClient.js";
import { t } from "../i18n/index.js";

function needRoot() {
  const root = appState.projectRoot;
  if (!root) throw new Error(t("longform.needProject"));
  return root;
}

function needChapter() {
  if (!appState.chapterId) throw new Error(t("longform.needChapter"));
  return appState.chapterId;
}

function resultText(result) {
  return String((result && (result.raw_text || result.text)) || "").trim();
}

function parsePlan(text) {
  const data = parseLlmJson(text);
  if (!data || typeof data !== "object") {
    throw new Error(t("longform.badJson"));
  }
  return data;
}

function volumeIndex() {
  const vols = (appState.project && appState.project.volumes) || [];
  return vols.length + 1;
}

const VOLUME_TARGET_CHAPTERS = 100;
const VOLUME_BATCH_CHAPTERS = 30;

export async function generateVolumePlan({ instruction = "" } = {}) {
  const root = needRoot();
  const chapterId = needChapter();
  const index = volumeIndex();
  const total = VOLUME_TARGET_CHAPTERS;
  const batches = Math.ceil(total / VOLUME_BATCH_CHAPTERS);
  const chapters = [];
  const entities = [];
  let volume = null;
  let nextStart = 1;

  // 卷计划分批生成：一次 30 章，避免单次 JSON 超出输出上限被截断。
  for (let b = 0; nextStart <= total && b < batches + 2; b += 1) {
    const count = Math.min(VOLUME_BATCH_CHAPTERS, total - nextStart + 1);
    const label = `${t("longform.generatingVolume")} ${b + 1}/${batches}`;
    const result = await runLongformTask(label, {
      project_root: root,
      chapter_id: chapterId,
      task: "plan_volume",
      instruction,
      selection: "",
      volume_index: index,
      target_chapters: total,
      batch_chapters: count,
      chapter_start: nextStart,
      existing_chapter_titles: chapters
        .map((c) => String(c.title || "").trim())
        .filter(Boolean)
        .join("\n"),
    });
    const data = parsePlan(resultText(result));
    if (!Array.isArray(data.chapters) || !data.chapters.length) {
      throw new Error(t("longform.badVolumePlan"));
    }
    if (nextStart === 1) {
      if (!data.volume) throw new Error(t("longform.badVolumePlan"));
      volume = data.volume;
    }
    if (Array.isArray(data.entities)) {
      for (const e of data.entities) {
        if (!e || !e.name) continue;
        if (!entities.some((x) => x.name === e.name && x.kind === e.kind)) {
          entities.push(e);
        }
      }
    }
    const batch = data.chapters.slice(0, count);
    batch.forEach((ch, i) => {
      chapters.push({ ...ch, index: nextStart + i });
    });
    nextStart += batch.length;
  }

  if (!volume || !chapters.length) {
    throw new Error(t("longform.badVolumePlan"));
  }
  const data = { volume, entities, chapters };
  const title = String(data.volume.title || `第${index}卷`);
  const saved = await saveLongformPlan(
    root,
    `volume:${index}`,
    "volume",
    title,
    "planned",
    data
  );
  return saved;
}

export async function generateArcPlan({ volumePlan, instruction = "" } = {}) {
  const root = needRoot();
  const chapterId = needChapter();
  if (!volumePlan) throw new Error(t("longform.needVolumePlan"));
  const plans = await listLongformPlans(root, "arc");
  const idx = plans.length + 1;
  const result = await runLongformTask(t("longform.generatingArc"), {
    project_root: root,
    chapter_id: chapterId,
    task: "plan_arc",
    instruction,
    selection: "",
    volume_index: volumeIndex(),
    target_chapters: 12,
    plan_json: JSON.stringify(volumePlan.plan || volumePlan),
  });
  const data = parsePlan(resultText(result));
  if (!Array.isArray(data.arcs) || !data.arcs.length) {
    throw new Error(t("longform.badArcPlan"));
  }
  const title = String(data.arcs[0].title || `第${idx}弧`);
  const saved = await saveLongformPlan(
    root,
    `arc:${volumeIndex()}:${idx}`,
    "arc",
    title,
    "planned",
    data
  );
  return saved;
}

export async function generateChapterContract({
  chapterId,
  chapterIndex,
  arcPlan,
  instruction = "",
} = {}) {
  const root = needRoot();
  const cid = chapterId || needChapter();
  const result = await runLongformTask(t("longform.generatingContract"), {
    project_root: root,
    chapter_id: cid,
    task: "chapter_contract",
    instruction,
    selection: "",
    volume_index: volumeIndex(),
    target_chapters: 1,
    plan_json: arcPlan ? JSON.stringify(arcPlan.plan || arcPlan) : undefined,
  });
  const data = parsePlan(resultText(result));
  if (!data.must_do && !data.goal) {
    throw new Error(t("longform.badContract"));
  }
  const contract = {
    ...data,
    must_do: Array.isArray(data.must_do) ? data.must_do.slice(0, 2) : [],
    must_not: Array.isArray(data.must_not) ? data.must_not : [],
    intended_state_delta: Array.isArray(data.intended_state_delta)
      ? data.intended_state_delta
      : [],
    thread_ops: Array.isArray(data.thread_ops) ? data.thread_ops : [],
    new_entities: Array.isArray(data.new_entities) ? data.new_entities : [],
    hook: String(data.hook || ""),
    hook_type: String(data.hook_type || ""),
  };
  const saved = await saveLongformContract(root, cid, "planned", contract);
  return { ...saved, cost: Number(result && result.cost_cny) || 0 };
}

/**
 * 生成开局链：卷 → 弧 → 指定章合同。返回每一步的结果。
 * @param {{ count?: number, instruction?: string, onStep?: (msg:string)=>void }} opts
 */
export async function generateOpening({
  count = 5,
  instruction = "",
  onStep = () => {},
} = {}) {
  const root = needRoot();
  const plans = await listLongformPlans(root, "");
  let volume = plans.find((p) => p.kind === "volume") || null;
  if (!volume) {
    onStep(t("longform.stepVolume"));
    volume = await generateVolumePlan({ instruction });
  }
  let arc = plans.find((p) => p.kind === "arc") || null;
  if (!arc) {
    onStep(t("longform.stepArc"));
    arc = await generateArcPlan({ volumePlan: volume, instruction });
  }
  const chapters = ((appState.project && appState.project.chapters) || []).slice(
    0,
    count
  );
  const out = [];
  for (let i = 0; i < chapters.length; i += 1) {
    const ch = chapters[i];
    onStep(t("longform.stepContract", { n: i + 1, total: chapters.length }));
    const row = await generateChapterContract({
      chapterId: ch.id,
      chapterIndex: i + 1,
      arcPlan: arc,
      instruction,
    });
    out.push(row);
  }
  return { volume, arc, contracts: out };
}

