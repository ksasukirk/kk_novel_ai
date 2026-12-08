/**
 * 设定 / 大纲的提示词式 AI 助手：调用本机 LLM，返回可应用的 JSON 补丁。
 * 代码路径: kk_novel_ai/src/services/aiAssist.js
 */
import { invoke } from "./tauri.js";
import { appState } from "../stores/appState.js";
import { parseLlmJson } from "../utils/llmJson.js";
import { t } from "../i18n/index.js";
import { getPromptText } from "./promptClient.js";

function clip(text, n) {
  const s = String(text || "").replace(/\s+/g, " ").trim();
  return s.length <= n ? s : s.slice(0, n) + "…";
}

/** 系统提示词来自后端模板（中文单语，英文/日文写作时后端会先翻译）。 */
async function systemPrompt(name, fallback) {
  try {
    const text = await getPromptText(name);
    return String(text || "").trim() || fallback;
  } catch {
    return fallback;
  }
}

async function chatJson(system, user, maxTokens) {
  const r = await invoke("llm_chat", {
    messages: [
      { role: "system", content: system },
      { role: "user", content: user },
    ],
    options: { temperature: 0.65, max_tokens: maxTokens },
  });
  const text = String((r && r.text) || "").trim();
  if (!text) throw new Error(t("aiAssist.empty"));
  const json = parseLlmJson(text);
  if (!json || typeof json !== "object" || json.shots) {
    throw new Error(t("aiAssist.badJson"));
  }
  return {
    json,
    text,
    usage: (r && r.usage) || null,
    cost: Number((r && r.cost_cny) || 0) || 0,
  };
}

/** 大纲：返回 {book_outline, chapter_updates[], new_chapters[]} */
export async function generateOutlinePatch(instruction) {
  const p = appState.project;
  if (!p || !appState.projectRoot) throw new Error(t("outline.needProject"));
  const volumes = (p.volumes || [])
    .map((v) => `- ${v.title || ""}｜目标：${clip(v.arc_goal, 80)}｜${clip(v.arc_summary, 120)}`)
    .join("\n");
  const chapters = (p.chapters || [])
    .slice(0, 300)
    .map((c, i) => `${i + 1}. [id=${c.id || ""}] ${c.title || ""}｜${clip(c.summary, 120)}`)
    .join("\n");
  // 千章书：前 300 章带摘要，其余只给标题 + id，仍可用 id 定位修改。
  const titleIndex =
    (p.chapters || []).length > 300
      ? (p.chapters || [])
          .map((c, i) => `${i + 1}. [id=${c.id || ""}] ${c.title || ""}`)
          .join("\n")
      : "";
  const system = await systemPrompt(
    "ai_outline_patch.md",
    "你是中文网文大纲编辑。根据用户指令修改全书大纲与章纲。只输出一个 JSON 对象，不要解释、不要 Markdown 代码块。"
  );
  const user = [
    `【书名】${p.title || ""}`,
    `【类型】${p.genre || ""}`,
    `【风格】${p.style || ""}`,
    "【当前全书大纲】",
    clip(p.book_outline, 6000) || "（空）",
    "【卷】",
    volumes || "（无）",
    "【现有章节（前 300 章带摘要）】",
    chapters || "（无）",
    titleIndex ? "【全部章节标题（仅标题，可用 id 定位）】" : "",
    titleIndex,
    "【用户指令】",
    String(instruction || "").trim(),
  ].join("\n");
  return await chatJson(system, user, 4000);
}

/** 设定：返回 {entries[], delete_titles[]} */
export async function generateLorePatch(instruction, items, scopeLabel) {
  const list = (items || [])
    .filter((it) => it && it.kind !== "trope" && it.kind !== "kink" && it.kind !== "style")
    .slice(0, 200)
    .map((it) => `- ${it.kind}｜${it.title || ""}｜${clip(it.content, 120)}`)
    .join("\n");
  const system = await systemPrompt(
    "ai_lore_patch.md",
    "你是中文网文设定编辑。根据用户指令新增或修改角色/世界观设定。只输出一个 JSON 对象，不要解释、不要 Markdown 代码块。"
  );
  const user = [
    `【当前范围】${scopeLabel || ""}`,
    "【现有设定】",
    list || "（空）",
    "【用户指令】",
    String(instruction || "").trim(),
  ].join("\n");
  return await chatJson(system, user, 3000);
}
