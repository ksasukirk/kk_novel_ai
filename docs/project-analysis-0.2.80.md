# Kk Novel Ai 项目分析（v0.2.80 收尾中）

> 代码路径：`kk_novel_ai/docs/project-analysis-0.2.80.md`
> 基线：`v0.2.79` + 0.2.80 收尾改动（三中心导航、AI 助手、GUI 自动化、Rust 长篇流水线、页面级分包）
> 更细的历史分析见 [`project-analysis-0.2.78.md`](project-analysis-0.2.78.md)；本文只记录当前状态与剩余缺口。

---

## 0. 结论速览

| 维度 | 当前状态 |
|---|---|
| 产品形态 | 本地优先的长篇网文创作台：作品 / 规划 / 写作 / 设定 + 侧栏工具组，完整模式保留全部旧页面 |
| 长篇链路 | 合同 → 正文 → 双审计 → P0 重写 → P1 修复 → 覆盖率补写 → 预算 → 提交 → 状态抽取，已下沉 `longform/pipeline.rs` |
| 多端 | GUI（Tauri 2 + Vue 3）、CLI（clap + NDJSON RPC）、本机 GUI 自动化（DOM 级） |
| 规模 | Rust 约 30k 行 / 60 文件；Vue 约 23k 行 / 42 文件；JS 约 15k 行 / 81 文件；144+ Tauri 命令 |
| 工程健康 | `cargo test --lib` 148 通过 / 0 失败 / 1 忽略；前端可构建；新增 CI 与三语检查 |
| 最大剩余风险 | 真实模型 50/300/1000 章未验收；安全加固与移动端真机验收未做；`cargo fmt` 全仓仍有 diff |

---

## 1. 0.2.80 的主要结构变化

### 1.1 长篇流水线成为单一实现

- 新增 `src-tauri/src/longform/pipeline.rs`：
  - `ChapterRunOptions` / `ChapterRunOutcome`
  - `TaskRunner` 抽象 + `WritingTaskRunner` / `MockRunner`
  - `run_chapter()` 串起合同、写作、确定性 + LLM 审计、P0 重写、P1 修复、覆盖率补写、预算检查、提交、状态抽取
- 入口统一：
  - GUI：`commands::longform_run_chapter`
  - RPC：`api::dispatch_rpc("longform_run_chapter")`
  - CLI：`kk_novel_ai longform run-chapter`
  - 前端：`longformChapter.js` 只监听 `longform-run-progress`，不再自己编排
- 进度事件：`longform-run-progress`，payload `{ chapter_id, step }`
- 5 个流水线单测覆盖成功、P0 阻断恢复、dry-run、正文确认、审计辅助函数

### 1.2 界面

- 侧栏两种模式：`longform`（作品 / 规划 / 写作 / 设定 + 知识库 / 提示词 / 对话 / 分析 / 日志 工具组）与 `full`（全部旧页面），设置页切换。0.2.83 起取消「更多」中转页，工具直接进侧栏。
- 规划页 = 大纲 + 长篇引擎；设定页 = 角色 / 设定 / 总谱 / 情节库；设置固定侧栏底部。
- 写作页顶部合同流：合同 / 审计状态 + 「按合同写本章」。
- AI 大纲 / 设定助手：一句指令 → JSON 补丁 → 预览 → 应用。
- 章节历史弹窗：列出 `chapters/.history` 最近 20 份快照，可预览与恢复，恢复前自动备份当前正文。
- 全书搜索：标题 / 章纲 / 正文，写作页弹窗跳转。
- 批量队列状态持久化：刷新/崩溃后可继续上次未提交章节。
- 导出新增 Markdown（TXT / EPUB / PDF 之外）。
- 页面级按需加载：主包从约 921 kB 降到 359 kB，vendor 161 kB，EditorView 单独 119 kB。

### 1.3 数据与工程

- `gen_log` 保留策略：
  - 启动后 8 秒后台裁剪到最近 3,000 条（不自动 VACUUM）
  - 日志页「清理生成履历」可手动裁剪 + `VACUUM`
- 三语 Prompt 补齐：32 / 32 / 32；`check-prompts --strict` 进入 `npm run check`
- CI：前端构建 + `npm run check` + Windows `cargo test` + advisory `cargo fmt --check`
- 新增 `CHANGELOG.md` 与 `docs/todo-0.2.80.md`

---

## 2. 当前数据与安全

| 项 | 状态 |
|---|---|
| 存储 | 分域 SQLite（app / characters / kb / library / work / activity / embeddings），启动迁移闸门 |
| `activity.sqlite` | 仍可能较大（本机曾 328 MB）；新策略会裁剪行数，磁盘空间需手动压缩 |
| API Key | 明文存设置；未接系统凭据 |
| IPC / 自动化 | 回环 TCP + 随机 token；token 存 `ipc.json` 明文 |
| CSP | `csp: null`，`withGlobalTauri: true` |
| 更新 | 下载 exe 无签名 / 校验和 |

---

## 3. 剩余缺口（按优先级）

### P0 / P1

1. **真实模型验收**：50 章、300 章、1000 章基准尚未跑；10 章切片已 10/10、P0=0、覆盖率 100%。
2. **基准复用**：`longform/mod.rs` 里的 `real_model_benchmark_10_chapters` 仍有一份内联流水线，未改为调用 `run_chapter`。
3. **队列**：仍是串行、内存态；崩溃后靠 `committed` 跳过，不是真正恢复队列；无并发 2 路。
4. **质量闸门语义化**：`must_not` 子串、POV `contains`、`must_do` 短语覆盖；P1 仍整章修复。
5. **AI 助手**：无流式 / 取消 / 逐条 diff / undo / 成本提示；标题匹配可能被重名影响；千章只取前 300 章。
6. **文档**：`docs/todo.md` 仍停在 M72；`README.md` 仅顶部同步，正文仍有大量 0.2.46 历史内容。
7. **License**：仓库仍无 `LICENSE`，`package.json` 无 `license` / `repository`（需作者确认许可证类型）。

### P2

- 全仓 `cargo fmt` 与 `clippy -D warnings`（当前 14 条 warning）。
- 移动端 14 项真机验收。
- 跨章全文搜索 / 查找替换；EPUB 导入；DOCX / Markdown 导出。
- 更新包签名、API Key 系统凭据、CSP 收紧。
- 巨型文件拆分（`writing/mod.rs` 3.2k、`longform/mod.rs` 2.7k、`EditorView.vue` 3.0k）。

---

## 4. 验证命令

```powershell
npm run build
npm run check

cd src-tauri
cargo test --release --lib
cargo check --release --tests

cd ..
node scripts/check-llm-json.mjs
node scripts/check-outline-snapshot.mjs
node scripts/story_sync_sanitize_smoke.mjs
```

当前结果：

- `cargo test --release --lib` → 148 passed / 0 failed / 1 ignored
- `npm run build` → 通过；主包 359 kB（gzip 145 kB）
- `npm run check` → i18n / version / prompts 全通过

---

## 5. 关键路径

| 主题 | 路径 |
|---|---|
| 本轮 TODO | [`todo-0.2.80.md`](todo-0.2.80.md) |
| 变更记录 | [`../CHANGELOG.md`](../CHANGELOG.md) |
| 长篇流水线 | [`../src-tauri/src/longform/pipeline.rs`](../src-tauri/src/longform/pipeline.rs) |
| 长篇原子能力 | [`../src-tauri/src/longform/mod.rs`](../src-tauri/src/longform/mod.rs) |
| 前端长篇入口 | [`../src/services/longformChapter.js`](../src/services/longformChapter.js) |
| 共享 API | [`../src-tauri/src/api.rs`](../src-tauri/src/api.rs) |
| 导航与模式 | [`../src/App.vue`](../src/App.vue) |
| 章节历史 | [`../src/components/ChapterHistoryDialog.vue`](../src/components/ChapterHistoryDialog.vue) |
| CI | [`../.github/workflows/ci.yml`](../.github/workflows/ci.yml) |
