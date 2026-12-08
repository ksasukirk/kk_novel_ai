# Kk Novel Ai 0.2.80 TODO

> 代码路径：`kk_novel_ai/docs/todo-0.2.80.md`
> 基线：`v0.2.79` + 工作区未提交改动（新导航 / 规划·设定·更多三中心 / AI 助手 / GUI 自动化 / 写作页合同流）
> 用法：完成一项勾一项；每项都要写清验收命令或可复现结果，不写“应该可以”。

---

## 0. 现状基线（2026-12-08 实测）

| 项 | 结果 |
|---|---|
| Rust | 60 个 `.rs` / 30,125 行；144 个 Tauri 命令 |
| 前端 | 41 个 `.vue` / 23,433 行；81 个 `.js` / 14,887 行；三语各 1,746 键，零缺失（清理文案后） |
| 构建 | `npm run build` 通过，2.9s；`index.js` 925 kB（gzip 316 kB），无路由级分割 |
| Rust 检查 | `cargo check --release --tests` 通过；14 条 warning |
| Rust 测试 | `cargo test --release --lib` = 131 通过 / 3 失败 / 1 忽略 |
| 格式 | `cargo fmt --check` 有 314 处 diff（历史遗留，未作为本次门禁） |
| 数据 | `activity.sqlite` 328 MB；`gen_log` 含全文，无保留策略 |
| 文档 | README 仍写 0.2.46；`docs/todo.md` 停在 M72；无 CHANGELOG / LICENSE |

---

## 1. P0：本迭代必须完成

### P0-1 测试隔离：去掉全局迁移状态耦合

失败用例：

- `project::tests::tropes_store_as_json_list`
- `project::tests::tropes_kind_switch_moves_list`
- `project::tests::tropes_similar_upsert_merges_without_replacing_title`

根因：测试临时目录没有 `work.sqlite`，但 `upsert_lore()` 通过进程级 `is_storage_migrated()` 判断走 SQLite，导致同一份代码在“跑过 App 的机器”上失败。

- [x] 增加仅测试可见的线程级 legacy 存储开关（`storage::force_legacy_storage_for_test()`）
- [x] 三个用例显式声明 legacy 模式；生产路由不变
- [x] `cargo test --release --lib` 全绿

验收：

```powershell
cd src-tauri
cargo test --release --lib
# test result: ok. 137 passed; 0 failed; 1 ignored
```

### P0-2 `gen_log` 生命周期

问题：`activity.sqlite` 328 MB；`gen_log` 保存 `raw_text` / `final_text`，无保留 / 轮转 / 压缩入口。

- [x] `activity_store` 增加计数 / 按条数裁剪 SQL 与单测
- [x] `genlog::prune(keep, vacuum)`：SQLite 裁剪 + 可选 `VACUUM`；兼容未迁移的 `gen_log.jsonl`
- [x] 启动后自动裁剪（后台、默认保留 3,000 条，不自动 VACUUM）
- [x] Tauri 命令 `genlog_prune` + RPC `genlog_prune` + `tools` 说明
- [x] 日志页增加「清理生成履历」入口（确认框 + 三语 i18n）
- [x] 裁剪单测：内存 SQLite 建 5 条留 3 条

验收：

```powershell
cd src-tauri
cargo test --release --lib activity_store
# 日志页点「清理生成履历」后：activity.sqlite 体积下降、历史仅剩最近 3000 条
```

### P0-3 CI 与仓库检查脚本

- [x] `scripts/check-i18n.mjs`：三份 locale 键集合一致
- [x] `scripts/check-version.mjs`：`package.json` / `Cargo.toml` / `tauri.conf.json` 版本一致
- [x] `scripts/check-prompts.mjs`：三语 Prompt 覆盖（当前 en / ja 缺 6 个长篇模板，先 warn）
- [x] `package.json` 增加 `check` / `check:i18n` / `check:version` / `check:prompts`
- [x] `.github/workflows/ci.yml`：前端构建 + 检查脚本 + Windows Rust `cargo test`
- [x] `cargo fmt --check` / clippy 暂不设为硬门禁（全仓格式修复单独一次机械提交）

验收：

```powershell
npm run check
# i18n ok / version ok / prompts warn(12)（en / ja 各缺 6 个长篇模板）
```

### P0-4 长篇 pipeline 下沉 Rust（单一实现）

现状：`src/services/longformChapter.js`（约 483 行）负责“合同 → 正文 → 审计 → P0 重写 → P1 修复 → 覆盖率补写 → 提交 → 状态抽取”；Rust 只有原子能力；32 个 `longform_*` 命令绕过 `api.rs`，CLI / RPC 无长篇能力；基准测试另写一套逻辑。

- [x] 定义 `longform::pipeline::ChapterRunOptions`（chapter_id、force、预算、重试上限、dry_run）
- [x] `pipeline::run_chapter()` 串起合同校验 → 写作 → 确定性 + LLM 审计 → P0 重写 ≤2 次 → P1 修复 → 覆盖率守卫 → 提交 → 状态抽取
- [x] 把 LLM 调用抽象成可注入的 `TaskRunner`，测试用 `MockRunner` 验证成功 / P0 阻断 / dry-run / 正文确认四个分支
- [x] 新增 `longform_run_chapter` 命令 + `api::dispatch_rpc("longform_run_chapter")` + CLI `longform run-chapter`
- [x] `longformChapter.js` 改为调用新命令，只保留进度监听；批量队列复用同一入口
- [x] `real_model_benchmark_10_chapters` 改为直接调用 `pipeline::run_chapter`；`docs/longform-benchmark.md` 标注共用实现
- [x] 回归：`force` 覆盖前备份、失败恢复旧正文、`dry_run` 不写库

验收：

```powershell
# GUI 长篇页 / 写作页合同流 / CLI 三条路径都调用同一个命令
kk_novel_ai longform run-chapter --root <book> --chapter <id> --dry-run
```

### P0-5 当前工作区收尾

- [ ] 未提交改动按逻辑拆 commit（导航 / AI 助手 / 自动化 / 合同流；需维护者确认后再提交）
- [x] 补 `docs/automation.md` 的已知限制（`press` 不触发默认行为、12s 超时）
- [x] 三个 hub 的导航兜底：切模式后旧页面（`story` / `longform`）落到对应 tab
- [x] `LoreHubView` 子 tab 使用 KeepAlive，与 `PlanningView` 一致
- [x] `planTab` / `loreTab` 持久化（localStorage）

---

## 2. P1：随后 2–4 周

### P1-1 长篇验收

- [ ] 50 章真实模型基准：P0 ≤ 1/50、复读/注水 ≤ 2%
- [ ] 300 章卷：合同覆盖率 ≥ 95%、人工修改比例 ≤ 30%
- [ ] 1000 章规划/合同/审计压力测试
- [x] 队列状态持久化：localStorage 记录未完成章节，刷新/崩溃后可「继续上次队列」，已提交章自动跳过
- [ ] 并发 2 路
- [x] 累计成本看板：`longform::metrics.cost_cny` + 长篇看板展示
- [ ] 人工修改比例 / 钩子命中率看板
- [ ] 段落级 P1 修复；P0 定位到句
- [ ] 反派阶梯 / 地图切换 / 战力上限状态化与越界检测
- [x] SQLite 路径近义合并：`compact_similar_tropes` 改为 `list_lore` → 合并 → `upsert_lore` → 删除被并项，补 SQLite 单测

### P1-2 写作体验

- [x] AI 大纲 / 设定助手：应用后可撤销（大纲恢复章纲并删除新增章；设定恢复条目与删除项）
- [x] AI 助手：显示本次调用费用（¥）
- [x] 设定助手：逐条勾选要新增/修改/删除的条目，只应用勾选项
- [x] 大纲助手：逐条勾选章纲更新/新增章节，只应用勾选项
- [ ] AI 助手：流式或进度、取消
- [x] 标题匹配改为 id 优先，避免重名错改
- [x] 大纲补丁支持 1,000 章：前 300 章带摘要，全部章节附 id+标题索引；按 id 匹配修改
- [x] 章节历史查看 / 恢复：`chapter_history_list/read/restore` + 写作页「章节历史」弹窗（恢复前自动备份当前正文）
- [x] 写作页「无合同时生成合同」入口 + 生成费用提示（无弧计划时引导去长篇引擎）

### P1-3 文档与发版

- [x] README 同步到当前版本与功能（顶部版本 / 0.2.80 状态 / CHANGELOG 链接）
- [x] 新增 `CHANGELOG.md`（0.2.79 / 0.2.80）
- [x] `docs/project-analysis-0.2.80.md`（记录当前结构、数据与剩余缺口）
- [x] 补 en / ja 各 6 个长篇 Prompt，`check-prompts` 改为 `--strict` 硬门禁
- [ ] 补 `LICENSE` 与 `package.json` 的 `license` / `repository`（需作者确认许可证类型）

### P1-4 安全 / 数据

- [ ] API Key 接系统凭据（Windows DPAPI）；`ipc.json` token 权限收紧
- [x] 更新包 sha256：`build.py` 为 exe/apk 生成 `.sha256`，应用下载后强制校验并删除不匹配文件
- [ ] Tauri updater 签名（需签名密钥）
- [ ] `csp` 收紧；评估 `withGlobalTauri`
- [x] 章节历史清理入口：历史弹窗可一键清空本章快照（正文不受影响）
- [ ] 自动备份

---

## 3. P2：后续

- [x] 路由级代码分割：主包 921 kB → 358 kB，vendor 单独 161 kB
- [x] 跨章全文搜索：`chapters_search`（标题 / 章纲 / 正文）+ 写作页搜索弹窗
- [ ] 查找替换
- [x] 导出 Markdown（TXT / EPUB / PDF 之外的第四种格式）
- [x] 导出 DOCX（最小 OOXML 包，无新依赖）
- [x] 导入 EPUB：按 HTML 文件拆章、提取标题/正文，复用 TXT 导入落盘与标题翻译；GUI / RPC / CLI 均支持
- [ ] 移动端 14 项验收（`docs/mobile-qa-checklist.md`）
- [x] 全仓 `cargo fmt`（机械格式化，`cargo fmt --check` 通过）
- [ ] `clippy -D warnings`
- [ ] 巨型文件拆分（`writing/mod.rs` 3.2k、`longform/mod.rs` 2.6k、`EditorView.vue` 2.9k）
- [ ] 自动化接口：截图、`press` 默认行为、移动端、冒烟测试

---

## 4. 一键验收

```powershell
# 前端
npm run build
npm run check

# Rust
cd src-tauri
cargo check --release --tests
cargo test --release --lib

# 冒烟
cd ..
node scripts/check-llm-json.mjs
node scripts/check-outline-snapshot.mjs
node scripts/story_sync_sanitize_smoke.mjs
```

---

## 5. 进度日志

| 日期 | 项 | 结果 |
|---|---|---|
| 2026-12-08 | P0-1 测试隔离 | 3 个用例改为显式 legacy；`cargo test --release --lib` → 137 passed / 0 failed / 1 ignored |
| 2026-12-08 | P0-2 gen_log 保留 | 后端裁剪 + 启动后自动裁剪 + 日志页手动清理（含 VACUUM） |
| 2026-12-08 | P0-3 CI 检查 | 三个 Node 检查脚本 + GitHub Actions；`npm run check` 通过 |
| 2026-12-08 | P0-4 流水线下沉 | 新增 `longform/pipeline.rs`（TaskRunner + MockRunner）；GUI/RPC/CLI 共用 `longform_run_chapter`；5 个流水线单测 |
| 2026-12-08 | P0-5 收尾 | `planTab` / `loreTab` 持久化；切模式导航兜底；LoreHub KeepAlive；自动化文档补 `press` 限制 |
| 2026-12-08 | 验证 | `cargo test --release --lib` → 143 passed / 0 failed / 1 ignored；`npm run build` 与 `npm run check` 通过 |
| 2026-12-08 | P1 提示词 | en / ja 各补 6 个长篇模板，`check-prompts --strict` 32/32/32 |
| 2026-12-08 | P1 章节历史 | 新增 list/read/restore 接口与写作页弹窗；恢复前自动备份 |
| 2026-12-08 | P1 看板 | `longform::metrics` 增加累计成本，长篇看板展示 |
| 2026-12-08 | P2 分包 | Vite manualChunks + 页面级异步加载；主包 921 kB → 359 kB |
| 2026-12-08 | P1 文档 | README 顶部同步、`CHANGELOG.md`、`project-analysis-0.2.80.md`、`docs/todo.md` 过时提示 |
| 2026-12-08 | P1 大纲 | AI 大纲补丁按章节 id 优先匹配，标题匹配仅作兼容 |
| 2026-12-08 | P2 搜索 | 新增全书章节搜索（标题/章纲/正文，LIKE 转义 + 片段）与写作页搜索弹窗；144 tests 全绿 |
| 2026-12-08 | P1 队列 | 队列状态持久化 + 「继续上次队列」入口；未提交章节恢复，已提交自动跳过 |
| 2026-12-08 | P2 导出 | 新增 Markdown 导出（GUI 日志页 / RPC / CLI），144 tests 全绿 |
| 2026-12-08 | P0-4 基准 | 10 章真实模型基准改为调用 `pipeline::run_chapter`，不再维护第二套编排 |
| 2026-12-08 | P2 DOCX | 新增 DOCX 导出（ZIP + OOXML），单测校验包内 `document.xml` |
| 2026-12-08 | P2 EPUB | 新增 EPUB 导入（HTML 拆章 + 实体解码 + 标题回退），GUI 导入/拖放/RPC/CLI；147 tests 全绿 |
| 2026-12-08 | P1 AI 撤销 | 大纲 / 设定助手均支持应用后一键撤销；切换作品或范围自动清空快照 |
| 2026-12-08 | P1 AI 成本 | 大纲 / 设定助手显示本次调用费用（来自 `llm_chat.cost_cny`） |
| 2026-12-08 | P1 更新校验 | Release 自动生成 `.sha256`；下载后 SHA-256 校验失败即删除文件并报错 |
| 2026-12-08 | P1 AI 勾选 | 设定助手支持逐条勾选新增/修改/删除，只应用勾选项 |
| 2026-12-08 | P1 合同入口 | 写作页无合同时可直接生成章节合同，并提示本次费用 |
| 2026-12-08 | P1 大纲勾选 | 大纲助手支持逐条勾选章纲更新/新增章节 |
| 2026-12-08 | P1 千章大纲 | 大纲请求附全量章节 id+标题索引（前 300 章带摘要），支持按 id 定位千章 |
| 2026-12-08 | P2 格式 | 全仓 `cargo fmt`；`cargo fmt --check` 通过，148 tests 全绿 |
| 2026-12-08 | P1 近义合并 | `compact_similar_tropes` 支持 SQLite 路径，补单测；避免迁移后重复卡 |
| 2026-12-08 | P1 历史清理 | 章节历史弹窗支持清空本章快照；正文不受影响 |
| 2026-12-08 | 最终验证 | 148 passed / 0 failed / 1 ignored；`npm run build`、`npm run check`、`git diff --check` 通过 |

---

## 6. 阻塞 / 需外部条件

| 项 | 原因 |
|---|---|
| 50 / 300 / 1000 章真实模型基准 | 需要真实 API 费用与数小时到数天的连续运行；入口已就绪（`real_model_benchmark_10_chapters` / `longform run-chapter`） |
| 移动端 14 项验收 | 需要 Android 真机与签名 APK |
| 更新包 sha256 / updater 签名 | 需要发布签名密钥与 Release 资产流程 |
| `LICENSE` | 需作者确认许可证类型（MIT / Apache-2.0 / 私有等） |
| 队列并发 2 路 | 需要先定义并发下的 SQLite 写锁、成本累计与 UI 冲突策略 |
| API Key 系统凭据 | 需要确定跨平台方案（Windows DPAPI / macOS Keychain / Linux Secret Service） |
