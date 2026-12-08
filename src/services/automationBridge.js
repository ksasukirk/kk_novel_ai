/**
 * 本机 UI 自动化桥：接收 Rust IPC 发来的 automation-cmd，执行 DOM 操作后回传结果。
 * 代码路径: kk_novel_ai/src/services/automationBridge.js
 *
 * 只能通过本机 IPC（ipc.json 里的 token）触发；用于测试/脚本驱动界面。
 */
import { nextTick } from "vue";
import { invoke, listen } from "./tauri.js";
import { appState } from "../stores/appState.js";

let started = false;
if (typeof window !== "undefined") {
  window.__kkPerf = window.__kkPerf || [];
}
function perfMark(label, ms) {
  try {
    window.__kkPerf.push({ label, ms: Math.round(ms) });
    if (window.__kkPerf.length > 80) window.__kkPerf.shift();
  } catch {
    /* ignore */
  }
}

/** 便于自动化排查白屏：收集最近的前端错误 */
const runtimeErrors = [];
if (typeof window !== "undefined") {
  window.addEventListener("error", (e) => {
    runtimeErrors.push(`error: ${e.message || e.error || ""}`);
  });
  window.addEventListener("unhandledrejection", (e) => {
    runtimeErrors.push(`rejection: ${String(e.reason || "")}`);
  });
  const origError = console.error.bind(console);
  console.error = (...args) => {
    try {
      runtimeErrors.push(
        args
          .map((a) => (typeof a === "string" ? a : (a && a.message) || String(a)))
          .join(" ")
          .slice(0, 500)
      );
      if (runtimeErrors.length > 20) runtimeErrors.shift();
    } catch {
      /* ignore */
    }
    origError(...args);
  };
}

function isVisible(el) {
  if (!el || !el.getBoundingClientRect) return false;
  const r = el.getBoundingClientRect();
  if (r.width <= 0 || r.height <= 0) return false;
  const s = getComputedStyle(el);
  return s.display !== "none" && s.visibility !== "hidden" && Number(s.opacity || 1) > 0;
}

function labelOf(el) {
  const raw =
    el.innerText ||
    (el.tagName === "INPUT" || el.tagName === "TEXTAREA" ? el.value : "") ||
    el.getAttribute("aria-label") ||
    el.getAttribute("title") ||
    "";
  return String(raw).replace(/\s+/g, " ").trim().slice(0, 120);
}

function rectOf(el) {
  const r = el.getBoundingClientRect();
  return {
    x: Math.round(r.x),
    y: Math.round(r.y),
    w: Math.round(r.width),
    h: Math.round(r.height),
  };
}

function cssPath(el) {
  if (el.id) return `#${CSS.escape(el.id)}`;
  const parts = [];
  let cur = el;
  while (cur && cur.nodeType === 1 && parts.length < 6) {
    let sel = cur.tagName.toLowerCase();
    if (cur.classList && cur.classList.length) {
      sel += `.${[...cur.classList].slice(0, 2).map((c) => CSS.escape(c)).join(".")}`;
    }
    const parent = cur.parentElement;
    if (parent) {
      const siblings = [...parent.children].filter((x) => x.tagName === cur.tagName);
      if (siblings.length > 1) sel += `:nth-of-type(${siblings.indexOf(cur) + 1})`;
    }
    parts.unshift(sel);
    cur = cur.parentElement;
  }
  return parts.join(" > ");
}

function findTarget(args = {}) {
  if (args.selector) {
    const el = document.querySelector(String(args.selector));
    if (el) return el;
  }
  const text = String(args.text || "").trim();
  if (!text) return null;
  const nodes = [
    ...document.querySelectorAll(
      'button, a, [role="button"], .chip, .nav-pill, .app-btn, .link-btn, .flow-btn, .card-ai-title, input, textarea, select'
    ),
  ].filter(isVisible);
  return (
    nodes.find((el) => labelOf(el) === text) ||
    nodes.find((el) => labelOf(el).includes(text)) ||
    null
  );
}

function status() {
  const heading = document.querySelector(".panel-heading, .page-header h1");
  return {
    nav: appState.activeNav,
    heading: heading ? heading.innerText.trim() : "",
    project: appState.project
      ? { title: appState.project.title, kind: appState.project.kind }
      : null,
    chapterId: appState.chapterId || "",
    generating: !!appState.generating,
    sidebar: [...document.querySelectorAll(".nav-pill .nav-label")]
      .filter(isVisible)
      .map((e) => e.innerText.trim()),
    tabs: [...document.querySelectorAll(".tabs .chip")]
      .filter(isVisible)
      .map((e) => e.innerText.trim()),
    hasModal: !!document.querySelector(
      ".create-mask, .conflict-mask, .confirm-mask, .trope-drawer-mask, .illustration-mask"
    ),
    tropeCount: (appState.tropeList || []).length,
    characterCount: (appState.characterList || []).length,
    errors: runtimeErrors.slice(-10),
  };
}

function snapshot() {
  const nodes = [
    ...document.querySelectorAll(
      'button, a, input, textarea, select, [role="button"], [contenteditable="true"]'
    ),
  ]
    .filter(isVisible)
    .slice(0, 320)
    .map((el, i) => ({
      i,
      tag: el.tagName.toLowerCase(),
      type: el.getAttribute("type") || "",
      text: labelOf(el),
      placeholder: el.getAttribute("placeholder") || "",
      disabled: !!el.disabled,
      checked: !!el.checked,
      rect: rectOf(el),
      selector: cssPath(el),
    }));
  const main = document.querySelector(".main-scroll");
  return {
    ...status(),
    bodyText: (main ? main.innerText : document.body.innerText).slice(0, 6000),
    nodes,
  };
}

async function run(op, args) {
  switch (op) {
    case "status":
      return status();
    case "snapshot":
      return snapshot();
    case "navigate": {
      const nav = String(args.nav || "").trim();
      if (!nav) throw new Error("navigate 需要 args.nav");
      const t0 = performance.now();
      appState.activeNav = nav;
      await nextTick();
      const ms = performance.now() - t0;
      window.__kkPerf.push({ label: `navigate:${nav}`, ms: Math.round(ms) });
      return { nav: appState.activeNav, ms: Math.round(ms) };
    }
    case "perf":
      return { marks: (window.__kkPerf || []).slice(-40) };
    case "click": {
      const el = findTarget(args);
      if (!el) throw new Error(`找不到点击目标: ${args.text || args.selector || ""}`);
      el.scrollIntoView({ block: "center", inline: "center" });
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
      el.click();
      await nextTick();
      return { clicked: labelOf(el), selector: cssPath(el) };
    }
    case "set": {
      const el = findTarget(args);
      if (!el) throw new Error(`找不到输入目标: ${args.text || args.selector || ""}`);
      const value = String(args.value ?? "");
      const tag = el.tagName.toLowerCase();
      if (tag === "select") {
        el.value = value;
        el.dispatchEvent(new Event("change", { bubbles: true }));
      } else if (el.isContentEditable) {
        el.innerText = value;
        el.dispatchEvent(new InputEvent("input", { bubbles: true, data: value }));
      } else {
        const proto =
          tag === "textarea"
            ? HTMLTextAreaElement.prototype
            : tag === "input"
              ? HTMLInputElement.prototype
              : null;
        const setter = proto && Object.getOwnPropertyDescriptor(proto, "value")?.set;
        if (setter) setter.call(el, value);
        else el.value = value;
        el.dispatchEvent(new Event("input", { bubbles: true }));
        el.dispatchEvent(new Event("change", { bubbles: true }));
      }
      await nextTick();
      return { value: el.value ?? value };
    }
    case "press": {
      const el = findTarget(args) || document.activeElement || document.body;
      const key = String(args.key || "Enter");
      for (const type of ["keydown", "keyup"]) {
        el.dispatchEvent(
          new KeyboardEvent(type, { key, bubbles: true, cancelable: true })
        );
      }
      await nextTick();
      return { key, target: labelOf(el) };
    }
    case "text": {
      const el = args.selector ? document.querySelector(String(args.selector)) : null;
      if (!el) throw new Error(`找不到元素: ${args.selector || ""}`);
      return { text: (el.innerText || el.textContent || "").slice(0, 8000) };
    }
    case "html": {
      const el = args.selector ? document.querySelector(String(args.selector)) : document.body;
      if (!el) throw new Error(`找不到元素: ${args.selector || ""}`);
      return { html: (el.outerHTML || "").slice(0, 20000) };
    }
    case "wait": {
      const ms = Math.min(5000, Math.max(0, Number(args.ms) || 200));
      await new Promise((r) => setTimeout(r, ms));
      return { waited: ms };
    }
    default:
      throw new Error(`未知自动化 op: ${op}`);
  }
}

export async function startAutomationBridge() {
  if (started) return;
  started = true;
  await listen("automation-cmd", async (event) => {
    const payload = event.payload || {};
    const id = payload.id;
    if (!id) return;
    let result;
    try {
      result = { ok: true, ...(await run(payload.op, payload.args || {})) };
    } catch (e) {
      result = { ok: false, error: String((e && e.message) || e) };
    }
    try {
      await invoke("automation_reply", { id, result });
    } catch {
      /* 回传失败时由 Rust 侧超时 */
    }
  });
}
