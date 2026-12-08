#!/usr/bin/env node
/**
 * 检查提示词：内置模板只保留中文；英文 / 日文在运行时即时翻译（prompt_translate）。
 * 用法: node scripts/check-prompts.mjs [--strict]
 * 代码路径: kk_novel_ai/scripts/check-prompts.mjs
 */
import fs from "node:fs";
import path from "node:path";

const dir = path.join(process.cwd(), "src-tauri", "prompts");
const files = fs
  .readdirSync(dir)
  .filter((name) => name.endsWith(".md"))
  .sort();

let failed = false;
console.log(`zh-CN: ${files.length} prompts`);

const required = ["prompt_translate.md"];
for (const name of required) {
  if (!files.includes(name)) {
    failed = true;
    console.error(`  缺少必需模板: ${name}`);
  }
}

for (const name of files) {
  const text = fs.readFileSync(path.join(dir, name), "utf8");
  if (!text.trim()) {
    failed = true;
    console.error(`  空模板: ${name}`);
  }
}

for (const loc of ["en", "ja"]) {
  if (fs.existsSync(path.join(dir, loc))) {
    failed = true;
    console.error(`  不应保留 ${loc}/ 目录：英文 / 日文改为运行时翻译并缓存`);
  }
}

// 每个 {{变量}} 都要能在 Rust 里找到填充点（map key 或 .replace("{{var}}")）。
function walk(dir, out = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, entry.name);
    if (entry.isDirectory()) walk(p, out);
    else if (entry.name.endsWith(".rs")) out.push(p);
  }
  return out;
}
const rust = walk(path.join(process.cwd(), "src-tauri", "src"))
  .map((file) => fs.readFileSync(file, "utf8"))
  .join("\n");

for (const name of files) {
  const text = fs.readFileSync(path.join(dir, name), "utf8");
  const vars = new Set();
  for (const match of text.matchAll(/\{\{\s*([^{}\s]+)\s*\}\}/g)) {
    vars.add(match[1]);
  }
  for (const v of vars) {
    const filled = rust.includes(`{{${v}}}`) || rust.includes(`("${v}",`);
    if (!filled) {
      failed = true;
      console.error(`  ${name}: 变量 {{${v}}} 在 Rust 里找不到填充点`);
    }
  }
}

if (failed) {
  console.error("Prompt 检查失败");
  process.exit(1);
}
console.log("prompts ok（仅中文内置；其余语言运行时翻译）");
