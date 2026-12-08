#!/usr/bin/env node
/**
 * 检查 package.json / Cargo.toml / tauri.conf.json 的版本号是否一致。
 * 用法: node scripts/check-version.mjs
 * 代码路径: kk_novel_ai/scripts/check-version.mjs
 */
import fs from "node:fs";
import path from "node:path";

const root = process.cwd();

function readJson(rel) {
  return JSON.parse(fs.readFileSync(path.join(root, rel), "utf8"));
}

const pkg = readJson("package.json");
const tauri = readJson("src-tauri/tauri.conf.json");
const cargo = fs.readFileSync(path.join(root, "src-tauri", "Cargo.toml"), "utf8");
const packageSection = cargo.split(/^\[/m).find((part) => part.startsWith("package]"));
const cargoVersion = packageSection?.match(/^version\s*=\s*"([^"]+)"/m)?.[1];

const found = {
  "package.json": pkg.version,
  "src-tauri/Cargo.toml": cargoVersion,
  "src-tauri/tauri.conf.json": tauri.version,
};

let failed = false;
for (const [file, version] of Object.entries(found)) {
  console.log(`${file}: ${version ?? "(缺少 version)"}`);
  if (!version) failed = true;
}
const versions = new Set(Object.values(found).filter(Boolean));
if (versions.size > 1) failed = true;

if (failed) {
  console.error("版本号检查失败：三处必须一致");
  process.exit(1);
}
console.log(`version ok: ${[...versions][0]}`);
