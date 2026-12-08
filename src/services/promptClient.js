/**
 * 提示词覆盖管理客户端
 * 代码路径: kk_novel_ai/src/services/promptClient.js
 *
 * 内置模板只保留中文；英文 / 日文由后端按需即时翻译并缓存，前端不再切换语言。
 */
import { invoke } from "./tauri.js";

const PROMPT_LOCALE = "zh-CN";

export async function listPrompts() {
  const r = await invoke("prompts_list", { locale: PROMPT_LOCALE });
  return (r && r.prompts) || [];
}

export async function getPrompt(name) {
  const r = await invoke("prompt_get", { name, locale: PROMPT_LOCALE });
  return (r && r.prompt) || null;
}

export async function savePrompt(name, text) {
  const r = await invoke("prompt_save", { name, locale: PROMPT_LOCALE, text });
  return (r && r.prompt) || null;
}

export async function resetPrompt(name) {
  const r = await invoke("prompt_reset", { name, locale: PROMPT_LOCALE });
  return (r && r.prompt) || null;
}

/** 取提示词当前生效文本（按写作语言；英文 / 日文时后端会先确保已翻译）。 */
export async function getPromptText(name) {
  const r = await invoke("prompt_effective", { name });
  return (r && r.text) || "";
}
