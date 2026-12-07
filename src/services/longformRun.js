/**
 * 长篇分析/规划任务通用执行器：临时 job，结果返回后丢弃，不阻塞正文队列。
 * 代码路径: kk_novel_ai/src/services/longformRun.js
 */
import { runWriting } from "./llmClient.js";
import {
  createGenJob,
  discardJob,
  refreshLegacyFromJobs,
} from "../stores/genJobs.js";

export async function runLongformTask(label, request) {
  const job = createGenJob({ label });
  try {
    return await runWriting(request, { job, label });
  } finally {
    discardJob(job);
    refreshLegacyFromJobs();
  }
}
