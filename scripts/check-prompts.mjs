#!/usr/bin/env node
/**
 * 检查 Prompt 三语覆盖：根目录是 zh-CN 默认，en / ja 各自覆盖一份。
 * 用法: node scripts/check-prompts.mjs [--strict]
 * 默认缺少时只警告（当前 en / ja 还缺 6 个长篇模板）；加 --strict 后失败。
 * 代码路径: kk_novel_ai/scripts/check-prompts.mjs
 */
import fs from "node:fs";
import path from "node:path";

const strict = process.argv.includes("--strict");
const dir = path.join(process.cwd(), "src-tauri", "prompts");

function mdNames(sub) {
  const target = sub ? path.join(dir, sub) : dir;
  return fs
    .readdirSync(target)
    .filter((name) => name.endsWith(".md"))
    .sort();
}

const base = mdNames("");
const locales = { en: mdNames("en"), ja: mdNames("ja") };

console.log(`zh-CN(default): ${base.length} prompts`);
let missingTotal = 0;
for (const [name, list] of Object.entries(locales)) {
  const missing = base.filter((file) => !list.includes(file));
  const extra = list.filter((file) => !base.includes(file));
  console.log(`${name}: ${list.length} prompts`);
  if (missing.length) {
    missingTotal += missing.length;
    console.warn(`  缺少 ${missing.length} 个: ${missing.join(", ")}`);
  }
  if (extra.length) {
    console.warn(`  多出 ${extra.length} 个: ${extra.join(", ")}`);
  }
}

if (missingTotal && strict) {
  console.error("Prompt 覆盖检查失败（--strict）");
  process.exit(1);
}
console.log(missingTotal ? `prompts warn: 共缺 ${missingTotal} 个` : "prompts ok");
