/**
 * 章节写作流水线：前端只负责调用与进度展示，实际编排在 Rust
 * （src-tauri/src/longform/pipeline.rs，GUI / CLI / 基准共用）。
 * 代码路径: kk_novel_ai/src/services/longformChapter.js
 */
import { appState } from "../stores/appState.js";
import { invoke, listen } from "./tauri.js";
import { t } from "../i18n/index.js";

/**
 * @param {{ chapterId?: string, force?: boolean, repair?: boolean, onStep?: (msg: string) => void }} [opts]
 * @returns {Promise<{ok:boolean, committed:boolean, blocked:boolean, needConfirm:boolean,
 *   budget:boolean, dryRun:boolean, text:string, audit:any, state:any,
 *   cost:number, costCny:number, existingChars:number}>}
 */
export async function writeChapterFromContract({
  chapterId,
  force = false,
  repair = true,
  onStep = () => {},
} = {}) {
  const root = appState.projectRoot;
  if (!root) throw new Error(t("longform.needProject"));
  const cid = chapterId || appState.chapterId;
  if (!cid) throw new Error(t("longform.needChapter"));

  let unlisten = null;
  try {
    unlisten = await listen("longform-run-progress", (event) => {
      const payload = (event && event.payload) || {};
      if (String(payload.chapter_id || "") === String(cid)) {
        onStep(String(payload.step || ""));
      }
    });
  } catch {
    /* 浏览器预览没有 Tauri 事件，忽略 */
  }

  try {
    return await invoke("longform_run_chapter", {
      root,
      chapterId: cid,
      force: !!force,
      repair: repair !== false,
      dryRun: false,
      maxP0Retries: 2,
    });
  } finally {
    if (unlisten) unlisten();
  }
}
