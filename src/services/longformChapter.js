/**
 * 章节写作流水线：合同 → 正文 → 质量闸门 →（通过后）提交 → 状态抽取
 * 代码路径: kk_novel_ai/src/services/longformChapter.js
 */
import { appState } from "../stores/appState.js";
import { invoke } from "./tauri.js";
import { runLongformTask } from "./longformRun.js";
import { parseLlmJson } from "../utils/llmJson.js";
import { updateChapterMeta } from "./projectClient.js";
import { t } from "../i18n/index.js";
import {
  getLongformContract,
  saveLongformContract,
  auditLongformText,
  auditLongformPacing,
  saveLongformQuality,
  getLongformConfig,
  getLongformVolumeCost,
  addLongformVolumeCost,
} from "./longformClient.js";
import { extractChapterState } from "./longformState.js";

function needRoot() {
  const root = appState.projectRoot;
  if (!root) throw new Error(t("longform.needProject"));
  return root;
}

function volumeIdForChapter(chapterId) {
  const vols = (appState.project && appState.project.volumes) || [];
  const hit = vols.find((v) => (v.chapter_ids || []).includes(chapterId));
  return hit ? hit.id : "";
}

function arr(value) {
  return Array.isArray(value) ? value : [];
}

function resultText(result) {
  return String((result && (result.raw_text || result.text)) || "").trim();
}

function costOf(result) {
  const n = Number(result && result.cost_cny);
  return Number.isFinite(n) && n > 0 ? n : 0;
}

function contractSummary(contract) {
  const parts = [
    contract.goal,
    contract.conflict,
    contract.turn,
    contract.result,
  ]
    .map((x) => String(x || "").trim())
    .filter(Boolean);
  return parts.length ? parts.join("；") : String(contract.title || "");
}

function joinList(value) {
  if (typeof value === "string") return value.trim();
  return arr(value)
    .map((x) => String(x || "").trim())
    .filter(Boolean)
    .join("；");
}

function coverageOf(audit) {
  const cc = audit && audit.contract_coverage;
  const total = Number(cc && cc.must_do_total);
  if (Number.isFinite(total) && total > 0) {
    return Math.max(0, Math.min(1, Number(cc.must_do_hit || 0) / total));
  }
  const metrics =
    (audit && audit.deterministic && audit.deterministic.metrics) || {};
  const detTotal = Number(metrics.must_do_total);
  if (Number.isFinite(detTotal) && detTotal > 0) {
    return Math.max(
      0,
      Math.min(1, Number(metrics.must_do_hit || 0) / detTotal)
    );
  }
  return 1;
}

/** 审计校准：合同覆盖/时间线/背景新角色是可修复项，不应直接阻断。 */
function normalizeAudit(audit) {
  if (!audit) return audit;
  const soft = new Set(["contract_missing", "timeline", "unknown_entity"]);
  const p0 = arr(audit.p0);
  const moved = p0.filter((i) => soft.has(i.code));
  if (!moved.length) return audit;
  return {
    ...audit,
    p0: p0.filter((i) => !soft.has(i.code)),
    p1: [
      ...arr(audit.p1),
      ...moved.map((i) => ({ ...i, severity: "p1", moved_from_p0: true })),
    ],
  };
}

/** 粗略判断修复是否“只改问题段”：返回被改写段落占比。 */
function paragraphChangeRatio(original, revised) {
  const before = String(original || "")
    .split(/\n{2,}/)
    .map((s) => s.trim())
    .filter(Boolean);
  const after = String(revised || "")
    .split(/\n{2,}/)
    .map((s) => s.trim())
    .filter(Boolean);
  if (!before.length || !after.length) return 1;
  const set = new Set(before);
  const changed = after.filter((p) => !set.has(p)).length;
  return changed / after.length;
}

export async function repairChapterText({ chapterId, text, issues } = {}) {
  const root = needRoot();
  const cid = chapterId || appState.chapterId;
  if (!cid) throw new Error(t("longform.needChapter"));
  const result = await runLongformTask(t("longform.repairing"), {
    project_root: root,
    chapter_id: cid,
    task: "quality_repair",
    instruction: JSON.stringify(arr(issues)),
    selection: "",
    branch_context_text: text,
  });
  return { text: resultText(result), cost: costOf(result) };
}

export async function writeChapterFromContract({
  chapterId,
  force = false,
  repair = true,
  onStep = () => {},
} = {}) {
  const root = needRoot();
  const cid = chapterId || appState.chapterId;
  if (!cid) throw new Error(t("longform.needChapter"));

  const record = await getLongformContract(root, cid);
  if (!record || !record.contract) {
    throw new Error(t("longform.needContract"));
  }
  const contract = record.contract;
  const cfg = await getLongformConfig(root).catch(() => null);
  const chapterCap = Number(cfg && cfg.chapter_budget_cny) || 0;
  const volumeCap = Number(cfg && cfg.volume_budget_cny) || 0;
  const volumeId = volumeIdForChapter(cid);
  const priorVolumeCost = volumeId
    ? await getLongformVolumeCost(root, volumeId).catch(() => 0)
    : 0;

  const read = await invoke("chapter_read", { root, chapterId: cid });
  const existing = String((read && read.content) || "").trim();
  if (existing && !force) {
    return { ok: false, needConfirm: true, existingChars: [...existing].length };
  }

  const markBlocked = async () => {
    try {
      await saveLongformContract(root, cid, "blocked", contract);
    } catch {
      /* 状态更新失败不阻塞回滚 */
    }
  };
  await saveLongformContract(root, cid, "drafted", contract);

  onStep(t("longform.stepApplyContract"));
  await updateChapterMeta(cid, {
    summary: contractSummary(contract),
    patch: {
      must_do: joinList(contract.must_do),
      must_not: joinList(contract.must_not),
    },
  });

  // 覆盖重写时先清空旧正文，确保“按合同写”不会接着旧结尾续写；
  // 失败/审计阻断时把旧正文写回去。
  const backup = force && existing ? existing : "";
  if (backup) {
    await invoke("chapter_write", {
      root,
      chapterId: cid,
      content: "",
      blocks: null,
    });
  }
  const restoreBackup = async () => {
    if (!backup) return;
    try {
      await invoke("chapter_write", {
        root,
        chapterId: cid,
        content: backup,
        blocks: null,
      });
    } catch {
      /* 恢复失败时至少不继续覆盖 */
    }
  };

  try {
    let totalCost = 0;
    onStep(t("longform.stepProse"));
    const proseResult = await runLongformTask(t("longform.generatingProse"), {
      project_root: root,
      chapter_id: cid,
      task: "continue",
      instruction: t("longform.contractInstruction", {
        json: JSON.stringify(contract, null, 2),
      }),
      selection: "",
      outline_run: true,
    });
    totalCost += costOf(proseResult);
    let text = resultText(proseResult);
    if (!text.trim()) throw new Error(t("longform.emptyProse"));

    onStep(t("longform.stepAudit"));
    const auditText = async (value) => {
      const det = await auditLongformText(root, cid, value);
      const pacing = await auditLongformPacing(root, cid, value);
      const auditResult = await runLongformTask(t("longform.auditing"), {
        project_root: root,
        chapter_id: cid,
        task: "quality_audit",
        instruction: "",
        selection: "",
        branch_context_text: value,
      });
      totalCost += costOf(auditResult);
      const llmAudit = parseLlmJson(resultText(auditResult));
      if (!llmAudit || typeof llmAudit !== "object") {
        throw new Error(t("longform.badAuditJson"));
      }
      let merged = {
        ...llmAudit,
        p0: [...arr(det && det.p0), ...arr(llmAudit.p0)],
        p1: [
          ...arr(det && det.p1),
          ...arr(pacing && pacing.issues),
          ...arr(llmAudit.p1),
        ],
        deterministic: det,
        pacing,
      };
      merged = normalizeAudit(merged);
      return { det, pacing, audit: merged };
    };

    let first = await auditText(text);
    let det = first.det;
    let pacing = first.pacing;
    let audit = first.audit;

    const p0Before = audit.p0.length;
    for (let attempt = 0; audit.p0.length > 0 && attempt < 2; attempt += 1) {
      onStep(
        attempt === 0
          ? t("longform.retryingP0")
          : t("longform.retryingP0Again")
      );
      try {
        const retry = await runLongformTask(
          attempt === 0
            ? t("longform.retryingP0")
            : t("longform.retryingP0Again"),
          {
            project_root: root,
            chapter_id: cid,
            task: "continue",
            instruction: t(
              attempt === 0
                ? "longform.p0RetryInstruction"
                : "longform.p0RetryInstruction2",
              {
                json: JSON.stringify(contract, null, 2),
                issues: JSON.stringify(audit.p0, null, 2),
              }
            ),
            selection: "",
            outline_run: true,
          }
        );
        totalCost += costOf(retry);
        const retryText = resultText(retry);
        if (!retryText || retryText === text) break;
        text = retryText;
        first = await auditText(text);
        det = first.det;
        pacing = first.pacing;
        audit = first.audit;
        audit = {
          ...audit,
          p0_retry: {
            attempted: true,
            attempts: attempt + 1,
            before: p0Before,
            after: audit.p0.length,
          },
        };
      } catch {
        break;
      }
    }

    if (audit.p0.length) {
      await markBlocked();
      await saveLongformQuality(root, cid, "blocked", audit);
      await restoreBackup();
      return { ok: false, audit, text, blocked: true, cost: totalCost };
    }

    let finalText = text;
    let finalAudit = audit;
    const coverageBefore = coverageOf(audit);
    if (repair && audit.p1.length) {
      onStep(t("longform.repairing"));
      try {
        const repairResult = await repairChapterText({
          chapterId: cid,
          text,
          issues: audit.p1,
        });
        totalCost += repairResult.cost;
        const revised = repairResult.text;
        if (revised && revised !== text) {
          const changedRatio = paragraphChangeRatio(text, revised);
          const tooMuchChanged =
            changedRatio > 0.5 ||
            revised.length < text.length * 0.5 ||
            revised.length > text.length * 1.5;
          if (tooMuchChanged) {
            finalAudit = {
              ...audit,
              repair: {
                attempted: true,
                rejected: "not_targeted",
                changed_ratio: Math.round(changedRatio * 1000) / 1000,
              },
            };
          } else {
            const reAudit = await auditText(revised);
            const coverageAfter = coverageOf(reAudit.audit);
            if (
              reAudit.audit.p0.length === 0 &&
              coverageAfter + 0.01 >= coverageBefore
            ) {
              finalText = revised;
              finalAudit = {
                ...reAudit.audit,
                repair: {
                  attempted: true,
                  before: audit.p1.length,
                  after: reAudit.audit.p1.length,
                  changed_ratio: Math.round(changedRatio * 1000) / 1000,
                  coverage_before: Math.round(coverageBefore * 1000) / 1000,
                  coverage_after: Math.round(coverageAfter * 1000) / 1000,
                },
              };
            } else {
              finalAudit = {
                ...audit,
                repair: {
                  attempted: true,
                  rejected:
                    reAudit.audit.p0.length > 0
                      ? "p0_after_repair"
                      : "coverage_drop",
                  changed_ratio: Math.round(changedRatio * 1000) / 1000,
                  coverage_before: Math.round(coverageBefore * 1000) / 1000,
                  coverage_after: Math.round(coverageAfter * 1000) / 1000,
                },
              };
            }
          }
        }
      } catch {
        /* 修复失败时保留原正文与审计结果 */
      }
    }

    // 覆盖率不足时只补 must_do，不整章重写。
    const coverageNow = coverageOf(finalAudit);
    if (coverageNow < 0.9) {
      onStep(t("longform.repairingCoverage"));
      try {
        const covRepair = await runLongformTask(
          t("longform.repairingCoverage"),
          {
            project_root: root,
            chapter_id: cid,
            task: "continue",
            instruction: t("longform.coverageRepairInstruction", {
              json: JSON.stringify(contract, null, 2),
              coverage: `${Math.round(coverageNow * 100)}%`,
            }),
            selection: "",
            outline_run: true,
            branch_context_text: finalText,
          }
        );
        totalCost += costOf(covRepair);
        const covText = resultText(covRepair);
        if (covText && covText !== finalText) {
          const reAudit = await auditText(covText);
          const coverageAfter = coverageOf(reAudit.audit);
          if (
            reAudit.audit.p0.length === 0 &&
            coverageAfter > coverageNow
          ) {
            finalText = covText;
            finalAudit = {
              ...reAudit.audit,
              coverage_repair: {
                attempted: true,
                before: Math.round(coverageNow * 1000) / 1000,
                after: Math.round(coverageAfter * 1000) / 1000,
              },
            };
          }
        }
      } catch {
        /* 补写失败时保留当前稿 */
      }
    }

    if (chapterCap > 0 && totalCost > chapterCap) {
      const report = {
        ...finalAudit,
        verdict: "blocked",
        budget: { scope: "chapter", cap: chapterCap, cost: totalCost },
      };
      await markBlocked();
      await saveLongformQuality(root, cid, "blocked", report);
      await restoreBackup();
      return {
        ok: false,
        audit: report,
        text: finalText,
        blocked: true,
        budget: true,
        cost: totalCost,
      };
    }
    if (
      volumeCap > 0 &&
      volumeId &&
      priorVolumeCost + totalCost > volumeCap
    ) {
      const report = {
        ...finalAudit,
        verdict: "blocked",
        budget: {
          scope: "volume",
          cap: volumeCap,
          cost: priorVolumeCost + totalCost,
        },
      };
      await markBlocked();
      await saveLongformQuality(root, cid, "blocked", report);
      await restoreBackup();
      return {
        ok: false,
        audit: report,
        text: finalText,
        blocked: true,
        budget: true,
        cost: totalCost,
      };
    }

    await saveLongformContract(root, cid, "validated", contract);
    onStep(t("longform.stepCommit"));
    await invoke("chapter_write", {
      root,
      chapterId: cid,
      content: finalText,
      blocks: null,
    });
    await updateChapterMeta(cid, { patch: { status: "outline_complete" } });
    await saveLongformContract(root, cid, "committed", contract);
    try {
      await saveLongformQuality(root, cid, "pass", finalAudit);
    } catch {
      /* 质检报告保存失败不影响正文提交 */
    }
    if (volumeId && totalCost > 0) {
      try {
        await addLongformVolumeCost(root, volumeId, totalCost);
      } catch {
        /* 卷成本累计失败不阻塞 */
      }
    }

    onStep(t("longform.stepExtract"));
    let state = null;
    try {
      state = await extractChapterState({ chapterId: cid });
    } catch {
      /* 状态抽取失败不撤销正文，留给用户手动重试 */
    }

    return { ok: true, text: finalText, audit: finalAudit, state, cost: totalCost };
  } catch (e) {
    await markBlocked();
    await restoreBackup();
    throw e;
  }
}
