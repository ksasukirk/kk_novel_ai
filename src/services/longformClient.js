/**
 * 长篇生成配置 / 合同 / 进度客户端
 * 代码路径: kk_novel_ai/src/services/longformClient.js
 */
import { invoke } from "./tauri.js";

export async function getLongformConfig(root) {
  const r = await invoke("longform_config_get", { root });
  return (r && r.config) || null;
}

export async function saveLongformConfig(root, config) {
  const r = await invoke("longform_config_save", { root, config });
  return (r && r.config) || null;
}

export async function getLongformProgress(root) {
  const r = await invoke("longform_progress", { root });
  return (r && r.progress) || null;
}

export async function getLongformContract(root, chapterId) {
  const r = await invoke("longform_contract_get", { root, chapterId });
  return (r && r.contract) || null;
}

export async function saveLongformContract(root, chapterId, status, contract) {
  const r = await invoke("longform_contract_save", {
    root,
    chapterId,
    status,
    contract,
  });
  return (r && r.contract) || null;
}

export async function listLongformContracts(root) {
  const r = await invoke("longform_contract_list", { root });
  return (r && r.contracts) || [];
}

export async function saveLongformPlan(root, id, kind, title, status, plan) {
  const r = await invoke("longform_plan_save", {
    root,
    id,
    kind,
    title,
    status,
    plan,
  });
  return (r && r.plan) || null;
}

export async function getLongformPlan(root, id) {
  const r = await invoke("longform_plan_get", { root, id });
  return (r && r.plan) || null;
}

export async function listLongformPlans(root, kind = "") {
  const r = await invoke("longform_plan_list", { root, kind });
  return (r && r.plans) || [];
}

export async function getLongformStateSummary(root) {
  const r = await invoke("longform_state_summary", { root });
  return (r && r.summary) || null;
}

export async function clearLongformChapterState(root, chapterId) {
  const r = await invoke("longform_chapter_state_clear", { root, chapterId });
  return !!(r && r.ok);
}

export async function saveLongformStateBackup(root, chapterId) {
  const r = await invoke("longform_state_backup_save", { root, chapterId });
  return (r && r.backup) || null;
}

export async function getLongformStateBackup(root, chapterId) {
  const r = await invoke("longform_state_backup_get", { root, chapterId });
  return (r && r.backup) || null;
}

export async function rollbackLongformTo(root, chapterId) {
  const r = await invoke("longform_rollback_to", { root, chapterId });
  return (r && r.result) || null;
}

export async function getLongformVolumeCost(root, volumeId) {
  const r = await invoke("longform_volume_cost_get", { root, volumeId });
  return Number((r && r.cost) || 0);
}

export async function addLongformVolumeCost(root, volumeId, cost) {
  const r = await invoke("longform_volume_cost_add", { root, volumeId, cost });
  return Number((r && r.cost) || 0);
}

export async function listLongformEntities(root, kind = "", limit = 200) {
  const r = await invoke("longform_entity_list", { root, kind, limit });
  return (r && r.entities) || [];
}

export async function upsertLongformEntity(root, { id = "", kind = "", name = "", value }) {
  const r = await invoke("longform_entity_upsert", {
    root,
    id,
    kind,
    name,
    value,
  });
  return (r && r.entity) || null;
}

export async function appendLongformEvent(root, chapterId, value) {
  const r = await invoke("longform_event_append", {
    root,
    chapterId,
    value,
  });
  return (r && r.event) || null;
}

export async function listLongformEvents(root, chapterId = "", limit = 200) {
  const r = await invoke("longform_event_list", { root, chapterId, limit });
  return (r && r.events) || [];
}

export async function upsertLongformThread(root, { id = "", status = "open", value }) {
  const r = await invoke("longform_thread_upsert", {
    root,
    id,
    status,
    value,
  });
  return (r && r.thread) || null;
}

export async function listLongformThreads(root, status = "", limit = 200) {
  const r = await invoke("longform_thread_list", { root, status, limit });
  return (r && r.threads) || [];
}

export async function upsertLongformKnowledge(
  root,
  { id = "", character = "", fact = "", chapterId = "", value }
) {
  const r = await invoke("longform_knowledge_upsert", {
    root,
    id,
    character,
    fact,
    chapterId,
    value,
  });
  return (r && r.knowledge) || null;
}

export async function listLongformKnowledge(root, character = "", limit = 200) {
  const r = await invoke("longform_knowledge_list", {
    root,
    character,
    limit,
  });
  return (r && r.knowledge) || [];
}

export async function saveLongformSnapshot(root, chapterId, value) {
  const r = await invoke("longform_snapshot_save", {
    root,
    chapterId,
    value,
  });
  return (r && r.snapshot) || null;
}

export async function getLongformSnapshot(root, chapterId) {
  const r = await invoke("longform_snapshot_get", { root, chapterId });
  return (r && r.snapshot) || null;
}

export async function auditLongformText(root, chapterId, text) {
  const r = await invoke("longform_audit_text", { root, chapterId, text });
  return (r && r.audit) || null;
}

export async function saveLongformQuality(root, chapterId, verdict, report) {
  const r = await invoke("longform_quality_save", {
    root,
    chapterId,
    verdict,
    report,
  });
  return (r && r.quality) || null;
}

export async function getLongformQuality(root, chapterId) {
  const r = await invoke("longform_quality_get", { root, chapterId });
  return (r && r.quality) || null;
}

export async function auditLongformPacing(root, chapterId, text, genrePack = "") {
  const r = await invoke("longform_pacing_audit", {
    root,
    chapterId,
    text,
    genrePack,
  });
  return (r && r.audit) || null;
}

export async function getLongformMetrics(root) {
  const r = await invoke("longform_metrics", { root });
  return (r && r.metrics) || null;
}

export async function probeLongform(root, kind, query) {
  const r = await invoke("longform_probe", { root, kind, query });
  return (r && r.result) || null;
}
