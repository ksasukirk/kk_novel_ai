/**
 * 提示词覆盖管理客户端
 * 代码路径: kk_novel_ai/src/services/promptClient.js
 */
import { invoke } from "./tauri.js";

export async function listPrompts(locale) {
  const r = await invoke("prompts_list", { locale });
  return (r && r.prompts) || [];
}

export async function getPrompt(name, locale) {
  const r = await invoke("prompt_get", { name, locale });
  return (r && r.prompt) || null;
}

export async function savePrompt(name, locale, text) {
  const r = await invoke("prompt_save", { name, locale, text });
  return (r && r.prompt) || null;
}

export async function resetPrompt(name, locale) {
  const r = await invoke("prompt_reset", { name, locale });
  return (r && r.prompt) || null;
}
