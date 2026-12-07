/**
 * 拆章/按纲写：时间线与亲属连续约束
 * 代码路径: kk_novel_ai/src/utils/outlineContinuity.js
 */
import { appState } from "../stores/appState.js";
import { tLocale } from "../i18n/index.js";

const WRITING_LOCALES = ["zh-CN", "en", "ja"];

/** 通用连续规则（时间 / 亲属 / 一句话大纲）只在系统层注入一次，不再写进每章 must_not */
function genericContinuityTexts() {
  const out = [];
  for (const loc of WRITING_LOCALES) {
    for (const key of ["continuity.mustNot", "continuity.oneLineHint"]) {
      const text = String(tLocale(loc, key) || "").trim();
      if (text) out.push(text);
    }
  }
  return out;
}

/**
 * 去掉模型或旧数据塞进本章 must_not 的通用连续规则。
 * 这些规则已由 character_lock / 按纲指令统一注入，逐章重复只会稀释真正的本章约束。
 * @param {string} text
 */
export function stripGlobalContinuityMustNot(text) {
  let out = String(text || "");
  for (const generic of genericContinuityTexts()) {
    out = out.split(generic).join(" ");
  }
  return out.replace(/[ \t]+/g, " ").trim();
}

function writingT(key, values) {
  return tLocale(appState.settings?.writing_locale || "zh-CN", key, values);
}

export function continuityMustNot() {
  return writingT("continuity.mustNot");
}

export function continuityWriteHint() {
  return writingT("continuity.writeHint");
}

/** @deprecated 请用 continuityMustNot()；保留名称以免旧引用炸 */
export function CONTINUITY_MUST_NOT() {
  return continuityMustNot();
}

/** @deprecated 请用 continuityWriteHint() */
export function CONTINUITY_WRITE_HINT() {
  return continuityWriteHint();
}

export function isPlaceholderBookTitle(title) {
  const s = String(title || "").trim();
  if (!s) return true;
  for (const loc of WRITING_LOCALES) {
    const untitled = tLocale(loc, "project.untitled");
    if (untitled && (s === untitled || s.startsWith(untitled))) return true;
  }
  return /^未命名小说/.test(s);
}

export function seedTitleFromOutline(outline) {
  const line = String(outline || "")
    .trim()
    .split(/\r?\n/)[0]
    .trim()
    .replace(/[\\/:*?"<>|]/g, "")
    .replace(/\s+/g, "");
  if (!line) return "";
  if ([...line].length <= 28) return line;
  return [...line].slice(0, 24).join("");
}

export function composeMustNot(row, _bookOutline) {
  return stripGlobalContinuityMustNot(
    (row && (row.must_not || row.mustNot)) || ""
  );
}
