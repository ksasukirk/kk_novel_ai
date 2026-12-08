#!/usr/bin/env node
/**
 * 检查三份 locale 的键集合是否一致。
 * 用法: node scripts/check-i18n.mjs
 * 代码路径: kk_novel_ai/scripts/check-i18n.mjs
 */
import fs from "node:fs";
import path from "node:path";

const dir = path.join(process.cwd(), "src", "i18n", "locales");
const locales = ["zh-CN", "en", "ja"];

function flatten(value, prefix = "", out = new Map()) {
  for (const [key, val] of Object.entries(value)) {
    const full = prefix ? `${prefix}.${key}` : key;
    if (val && typeof val === "object" && !Array.isArray(val)) {
      flatten(val, full, out);
    } else {
      out.set(full, val);
    }
  }
  return out;
}

const data = new Map();
for (const name of locales) {
  const file = path.join(dir, `${name}.json`);
  data.set(name, flatten(JSON.parse(fs.readFileSync(file, "utf8"))));
}

const allKeys = new Set();
for (const map of data.values()) {
  for (const key of map.keys()) allKeys.add(key);
}

let failed = false;
for (const name of locales) {
  const map = data.get(name);
  const missing = [...allKeys].filter((key) => !map.has(key));
  const empty = [...map.entries()]
    .filter(([, value]) => value === "" || value === null || value === undefined)
    .map(([key]) => key);

  console.log(`${name}: ${map.size} keys`);
  if (missing.length) {
    failed = true;
    console.error(`  缺少 ${missing.length} 个键:`);
    for (const key of missing.slice(0, 40)) console.error(`    - ${key}`);
    if (missing.length > 40) console.error(`    ... 其余 ${missing.length - 40} 个`);
  }
  if (empty.length) {
    failed = true;
    console.error(`  空值 ${empty.length} 个:`);
    for (const key of empty.slice(0, 20)) console.error(`    - ${key}`);
  }
  // vue-i18n 不支持嵌套占位符：消息里出现 {{ }} 会在生产构建渲染时直接抛错（整页空白）。
  const nested = [...map.entries()]
    .filter(([, value]) => typeof value === "string" && value.includes("{{"))
    .map(([key]) => key);
  if (nested.length) {
    failed = true;
    console.error(`  嵌套占位符 {{ }} ${nested.length} 个（改为单花括号 {name} 或用文字描述）:`);
    for (const key of nested.slice(0, 20)) console.error(`    - ${key}`);
  }
}

if (failed) {
  console.error("i18n 检查失败");
  process.exit(1);
}
console.log("i18n ok");
