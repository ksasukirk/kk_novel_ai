# Kk Novel Ai 项目分析（v0.2.78 · 2026-12-07）

> 代码路径：`kk_novel_ai/docs/project-analysis-0.2.78.md`
> 分析对象：`D:\KKFiles\KKProjects\Kinit\kk_novel_ai`（`main`，HEAD `8ed2ee2 Release v0.2.78`）
> 说明：这是**当前代码**的快照分析。旧的 [`project-analysis.md`](project-analysis.md) 写于 `0.1.2`，已标注为过时。
> 文中所有数字均来自本仓库实测（命令见第 11 节），不是估计。

---

## 0. 结论速览

| 维度 | 结论 |
|---|---|
| 它是什么 | 本地优先的**长篇网文创作台 + 自动生成引擎**：作品目录/库在本地，GUI 写改，CLI/RPC 也能驱动同一套流水线 |
| 版本节奏 | 2026-08-30 首次提交，74 个提交、其中 **64 个是 Release 提交**（`v0.2.11` → `v0.2.78`，约 3 个月）；`v0.2.77`（22:34）落地长篇引擎，`v0.2.78`（23:06）立刻补基准与覆盖率修复 |
| 代码规模 | Rust 59 文件 / 29,877 行；前端 37 个 `.vue` / 22,315 行 + 79 个 `.js` / 14,486 行 |
| 工程健康 | 前端可构建（3.4s）、Rust 可编译（`cargo check --release --tests` 通过）；但 `cargo test --release --lib` 为 **131 通过 / 3 失败 / 1 忽略** |
| 最大亮点 | 长篇的「规划 → 合同 → 写作 → 双审计 → 修复 → 提交 → 状态抽取 → 回滚」链路已用真实模型跑通 10/10 |
| 最大风险 | ① 长篇编排只活在前端 JS，Rust 基准另写一套，**生产实现与验收实现不一致**；② 文档系统性滞后（README 还写 0.2.46）；③ `gen_log` 无保留策略，`activity.sqlite` 已 **328 MB** |

一句话：**功能迭代速度远超工程化速度**。产品面已经很完整，短板集中在「单一实现来源、自动化验收、数据生命周期、文档同步」四件事上。

---

## 1. 产品定位与功能版图

**定位**：给长篇连载作者的本地工作台——大纲、章节、设定、记忆、情节库都落在自己的磁盘上，不绑云端作品库；默认面向 **1000 章 / 300 万字级** 的自动生成。

侧栏现有 **14 个入口**（[`src/App.vue`](../src/App.vue)）：

| 分组 | 页面 | 职责 |
|---|---|---|
| 作品 | 作品、知识库 | 新建/打开/导入、仪表盘、智能搜；一书一库与通用聚合库 |
| 设定 | 角色定义、总谱、大纲、情节库 | 全局角色仓；故事线/时间线/关系/Canon/分镜；章纲与导图；trope/kink 卡片库 |
| 写作 | 写作、**长篇**、对话 | 块编辑 + AI 面板 + 按纲队列；长篇规划/合同/审计/生产队列/看板；独立对话 |
| 工具 | 分析、日志、设置、提示词 | 用量与余额；生成履历与导出；模型/语言/文生图；内置 Prompt 在线编辑 |

输出能力：TXT / EPUB / PDF（可嵌插图）、ZIP 备份、TXT 导入（`===` / 「第N章」/ 无标题按约 3500–4500 字段落切）、标题翻译、正文按段/整章翻译（中/英/日）。

**三种使用形态**（同一套 Rust 业务层；长篇引擎目前不在 CLI/RPC 覆盖范围内，见第 3、5.2 节）：

```text
GUI（Tauri 2 + Vue 3）──invoke──> commands.rs ──> api.rs ──> writing / project / longform / import / kb / story / llm
CLI（kk_novel_cli）──默认 IPC──> 运行中的 GUI（ipc/mod.rs + guiBridge.js）
CLI `--offline` / `rpc` ────────> 同一套 api.rs（不驱动界面）
```

---

## 2. 技术栈

| 层 | 选型 | 证据 |
|---|---|---|
| 桌面壳 | Tauri 2.11.4，无系统边框，单窗口 1200×800 | [`tauri.conf.json`](../src-tauri/tauri.conf.json) |
| 前端 | Vue 3.5 + Vite 5（无 TypeScript） | [`package.json`](../package.json)、[`vite.config.js`](../vite.config.js) |
| 界面 i18n | vue-i18n 9，`zh-CN` / `en` / `ja` | [`src/i18n/`](../src/i18n/) |
| 后端 | Rust 2021，单 crate 双二进制 | [`src-tauri/Cargo.toml`](../src-tauri/Cargo.toml) |
| HTTP/流式 | reqwest + rustls + futures | [`llm/mod.rs`](../src-tauri/src/llm/mod.rs) |
| 存储 | rusqlite（bundled），分域多 SQLite + WAL | [`storage/`](../src-tauri/src/storage/) |
| 导出 | zip + krilla（EPUB/PDF） | [`export/mod.rs`](../src-tauri/src/export/mod.rs) |
| CLI | clap 4 + NDJSON RPC | [`cli.rs`](../src-tauri/src/cli.rs) |
| 图可视化 | d3-force（关系图） | [`package.json`](../package.json) |
| 更新 | GitHub Release 检查 + 下载便携 exe | [`update.rs`](../src-tauri/src/update.rs) |

依赖面很克制：前端仅 2 个运行时依赖（`d3-force`、`vue-i18n`），没有 UI 框架、没有状态管理库（用 `reactive`）、没有 HTTP 客户端（全走 Tauri invoke）。

---

## 3. 架构

```mermaid
flowchart TB
  subgraph FE[Vue 前端]
    Views[14 个视图]
    Svc[services: llm/project/longform/trope/...]
    State[stores: appState / genJobs / aiPanel]
  end
  subgraph RS[Tauri Rust]
    Cmd[commands.rs · 143 个命令]
    API[api.rs · GUI/CLI/RPC 共享]
    W[writing · 23 类任务]
    LF[longform · 规划/合同/状态/审计]
    P[project / story / kb / import]
    L[llm · 流式/取消/用量]
    ST[storage · 7 个库]
  end
  Ext[DeepSeek / OpenAI 兼容端点]
  Views --> Svc
  Svc -->|invoke| Cmd
  Cmd --> API
  API --> W & LF & P
  W --> L --> Ext
  LF --> ST
  P --> ST
  ST --> Disk[(app / characters / kb / activity / library / work.sqlite)]
```

分层很清晰：`commands.rs` 只做薄封装，`api.rs` 承担跨端业务编排，领域模块彼此独立。**唯一的架构裂缝**是长篇流水线：32 个 `longform_*` 命令直接调 [`longform`](../src-tauri/src/longform/mod.rs) 而**绕过了 `api.rs`**（`api.rs`、`cli.rs` 中 `longform` 引用数均为 0），所以 CLI / RPC 完全没有长篇能力；把合同、审计、状态串成完整流水线的是前端 [`longformChapter.js`](../src/services/longformChapter.js)。

规模指标：**143 个 Tauri 命令**（[`lib.rs`](../src-tauri/src/lib.rs)）、**23 类写作任务**（[`writing/mod.rs`](../src-tauri/src/writing/mod.rs)）、**32 个中文 Prompt 模板**。

---

## 4. 代码规模与模块地图

| 区域 | 文件数 | 行数 | 说明 |
|---|---|---|---|
| `src-tauri/src` | 59 `.rs` | 29,877 | 后端全部 |
| `src`（Vue） | 37 `.vue` | 22,315 | 视图与组件 |
| `src`（JS） | 79 `.js` | 14,486 | services / utils / stores / i18n |
| `src/i18n/locales` | 3 `.json` | 每份 1,685 键 | 三语完全对齐 |
| `src-tauri/prompts` | 32 + 26 + 26 | — | 中文 / 英文 / 日文 |

后端最大的 12 个文件（行数）：

```text
writing/mod.rs        3239   任务调度、上下文装配、预算裁剪
longform/mod.rs       2640   长篇配置/合同/计划/状态/审计/回滚/指标
project/mod.rs        2329   章/lore/memory/stats，FS 与 SQLite 双路
import/mod.rs         2300   TXT 切章、蒸馏、情节扫描、结构重建
api.rs                1938   GUI/CLI/RPC 共享业务
cli.rs                1365   clap 子命令 + RPC
commands.rs           1116   Tauri 命令薄封装
export/mod.rs          881   TXT/EPUB/PDF
rebuild_structure.rs   759   从正文重建大纲
llm/mod.rs             720   OpenAI 兼容流式
work_catalog.rs        711   作品目录卡与智能搜
settings.rs            702   设置与定价
```

前端最大的组件：`EditorView.vue` 2,863 行、`ProjectHome.vue` 1,884、`AiPanel.vue` 1,867、`ChapterBlockEditor.vue` 1,661、`StoryView.vue` 1,391、`TropeLibraryView.vue` 1,378、`LongformView.vue` 1,236。

**判断**：`writing` / `longform` / `project` / `import` 四个模块都在 2,300 行以上，且各自混合了「数据访问 + 业务规则 + Prompt 拼装 + 测试」。这已经是单人维护的上限边缘——不是不能继续加功能，而是每次改动的回归半径越来越大。

---

## 5. 核心链路

### 5.1 单章写作（成熟）

`WritingRequest` 带 `task / instruction / selection / 模型参数 / 章节上下文`，23 类任务覆盖：续写、同槽重写、润色、拆章、摘要、故事同步、块摘要、角色/情节抽取、分镜、插图提示词，以及长篇的规划/合同/状态/审计/修复。

关键机制：

- **上下文预算编译器**：`trim_user_prompt_to_budget()` 按区块裁剪，Tier 0/1（章纲、必做、禁止、POV、Canon、指令）永不截断，超预算只记录（`context_sources.kind=budget`）。有单测覆盖「只留硬约束」「缓存友好模板顺序」两种情况。
- **复读抑制 / 半句收束 / 方向锚点**：`dedupe.rs`、`continuity.rs`、`advance.rs` 分别处理 n-gram 复读、章末半句、按纲「写完即停」。
- **Prompt 可覆盖**：运行时优先读 `{app_data}/prompts/{locale}/{name}.md`，按 mtime 缓存，设置页/提示词页可编辑、可恢复默认。
- **用量闭环**：每次调用记 `gen_log.jsonl` / `gen_log` 表与 `usage_ledger`，分析页可看余额、KPI、趋势。

### 5.2 长篇生成引擎（最新、也最需要关注）

设计文档：[`longform-todo.md`](longform-todo.md)（M1–M10）。实现分三块：

| 层 | 位置 | 内容 |
|---|---|---|
| 数据 | `work.sqlite` 11 张表 | `longform_config` / `contracts` / `plans` / `entities` / `events` / `threads` / `knowledge` / `snapshots` / `quality` / `state_backups` / `volume_costs` |
| 能力 | [`longform/mod.rs`](../src-tauri/src/longform/mod.rs) + [`pacing.rs`](../src-tauri/src/longform/pacing.rs) | 配置、合同校验、状态 CRUD、确定性审计、节奏审计、指标、长程探针、按章回滚 |
| 编排 | [`longformChapter.js`](../src/services/longformChapter.js) + [`longformQueue.js`](../src/services/longformQueue.js) + [`LongformView.vue`](../src/views/LongformView.vue) | 合同→正文→审计→P0 重写→P1 修复→覆盖率补写→提交→状态抽取；批量队列、预算、暂停/停止 |

**质量闸门**是双层的：

- 确定性审计（Rust）：`must_not` 用**子串包含**判定 P0、POV 用 `text.contains(pov)`、`must_do` 用 `phrase_coverage >= 0.5` 判 P1、字数不足、半句、重复段落。
- LLM 审计：`quality_audit` 返回 P0/P1/P2 与 `contract_coverage`。

**最新基准**（[`longform-benchmark.md`](longform-benchmark.md)，真实模型 `deepseek-v4-flash`，玄幻，10 章）：

| 项 | 结果 |
|---|---|
| 通过 / 提交 | **10 / 10**，P0 = 0 |
| 耗时 / tokens | 543.8s，398,467 tokens |
| 单章字数 / 耗时 | 2,634–3,508 字；39.2–106.1s |
| 修复触发 | P1 修复 6 章；P0 重写 3 章（其中 2 章重写两次） |
| 合同覆盖率 | **15 / 20 = 75%**（验收线 90%，未达标） |
| 信息密度 / 复读率 | 0.973 / 0.048 |

演进过程本身很有价值：第一轮 2/10（闸门过严，大量误杀）→ 校准后 2 章→ 加 P0 重写 9/10 → 两次重写 + P1 修复 10/10。但结论页也诚实记录了「覆盖率只有 75%，P1 修复会改写 must_do」。

**尚未闭环**（对照 [`longform-todo.md`](longform-todo.md) 的未勾选项）：

- 合同覆盖率 ≥90%、50 章弧、300 章卷、1000 章真实压力测试。
- 队列状态持久化（崩溃后续跑）、并发 2 路、模型路由（规划用便宜模型）。
- 段落级定向修复（当前整章修复 + 改动比例守卫）。
- 硬约束超预算 fail-fast、每层独立 token 配额。
- 长程查询 API（`where_is` / `who_knows` / `power_level`）仍以列表接口替代。

### 5.3 导入 / 知识库 / 情节库

- **导入**：TXT 切章（三种策略）→ `project.json`/库 → 可选蒸馏（`lore_extract`）→ 可选情节扫描（`trope_extract`）。大语料验收脚本 [`scripts/test_import_wendao.ps1`](../scripts/test_import_wendao.ps1)（《问道红尘》约 1181 章）。
- **知识库**：一书一库 + 通用聚合库（`kb_registry`），可跨书同步；`kb.sqlite` 聚合。
- **情节库**：全局 `novels/_library/library.sqlite`，卡片网格、规范标签、近义合并、中英双语字段、单卡 AI 优化、全书扫描与总结三态。
- **扫描降本**：冻结全局名单 + 规则进 system + 正文单独 user + 约 7000–8000 字切块，配合 DeepSeek 前缀缓存。

### 5.4 多端与多语言

- CLI 覆盖面很广（`tools / settings / llm / project / chapter / lore / writing / import / kb / tropes / export / gen-log`），默认走 IPC 驱动在线 GUI，`--offline` 旁路。
- 前端 1,685 个 i18n 键三语**零缺失**；后端 170 个文案键三语零缺失。
- **但 Prompt 三语不齐**：`en/`、`ja/` 各缺 6 个长篇模板（`plan_volume`、`plan_arc`、`chapter_contract`、`state_extract`、`quality_audit`、`repair_chapter`），英文/日文写作时这 6 个任务回退中文提示词。

---

## 6. 数据与存储

v0.2.50+ 起运行时真相源从 JSON/Markdown 切到**分域多 SQLite（WAL）**，旧数据在启动时备份后迁移，完成后归档到 `.legacy/`。详见 [`sqlite-storage.md`](sqlite-storage.md)。

| 库 | 位置 | 关键表 |
|---|---|---|
| `app.sqlite` | 应用数据 | `kv_settings`、`recent_projects`、`work_catalog`、`kb_registry`、`usage_ledger`、`migration_state` |
| `activity.sqlite` | 应用数据 | `gen_log`、`chat_free`、`usage_detail` |
| `characters.sqlite` | 应用数据 | 全局角色仓 `lore` |
| `kb.sqlite` | 应用数据 | 通用知识库 `lore`、`story_docs` |
| `library.sqlite` | `novels/_library/` | `tropes`、`kinks`、`styles` |
| `work.sqlite` | 每作品 | `chapters`、`lore`、`genblocks`、`memory`、`story_docs`、11 张 `longform_*` |
| `embeddings.sqlite` | 每作品 | 向量 |

迁移链路：备份 → app → characters → kb → library → works → activity → 校验 → 归档，带进度事件与 [`MigrationGate.vue`](../src/views/MigrationGate.vue) 闸门，失败不移动 `.legacy/`，可重试。设计是稳的。

**实测数据生命周期问题**（本机 `%APPDATA%\kk_novel_ai`）：

| 文件 | 大小 | 行数 |
|---|---|---|
| `activity.sqlite` | **328.0 MB** | `gen_log` 10,053 条 |
| `app.sqlite` | 1.0 MB | `recent_projects` 184 条 |
| `characters.sqlite` | 0.2 MB | `project_meta` 189 条 |

`gen_log` 保存生成全文，且**没有任何保留/轮转/裁剪策略**（[`activity_store.rs`](../src-tauri/src/storage/activity_store.rs) 只有全量 `DELETE FROM gen_log`，仅迁移时调用）。按当前使用强度线性增长，一年后会到 GB 级，直接抬高备份、迁移、同步成本。这是最容易被忽视、但一定会痛的问题。

其余数据层的观察：

- `usage_detail` 表为 0 行，疑似未启用的预留。
- 示例作品 `outputs/*` 仍是旧 JSON 目录（未迁移），说明「导出物化 / 旧格式」路径仍需长期维护。
- 测试里的 `is_storage_migrated()` 读全局状态，导致**单测结果依赖开发机是否跑过迁移**（见第 8 节）。

---

## 7. 前端

- **结构**：`views`（15 个 `.vue`，含迁移闸门；侧栏 14 页）+ `components`（21 个，含 shell/analytics）+ `services`（41 个，按领域拆）+ `utils`（32 个纯函数）+ `stores`（4 个 reactive store）。37 个 `.vue` 中 36 个用 `<script setup>`，无 TypeScript。
- **状态跨页同步**：`castRevision` / `tropeRevision` / `storyRevision` 计数器 + `onActivated` 重载；`KeepAlive` 保草稿。
- **流式体验**：`guiBridge.js` 监听 `llm-chunk/done/error`，`genJobs.js` 统一任务进度，`GenProgressBar` 跟页眉联动；AI 草稿写入有「滚动冻结 / 空闲再写」保护（`draftAccept.js`，1,000+ 行）。
- **构建产物**（实测）：`index.js` 895 kB（gzip 305 kB）、`index.css` 127 kB（gzip 22 kB）、构建 3.43s。**没有路由级代码分割**，Vite 也对 `editorTypography.js` 动态/静态混用给出警告。
- **质量工具缺失**：无 ESLint / Prettier / TypeScript / 前端单测。UI 正确性完全依赖手测。
- `v-html` 仅 2 处，内容均来自本地生成，XSS 风险低。

---

## 8. 工程化与交付

### 8.1 构建与发版

- 前端：`npm run build` → `frontend-dist/`。
- 打包：`python build.py`（默认升 patch 版本 → `tauri build` → 拷贝 `dist/kk_novel_ai_{ver}.exe` → 可选 GitHub Release 上传）。
- Android：`build_android.py` 引导工具链后出 APK。
- **实测**：`npx vite build` 3.43s 通过；`cargo check --release --tests` 通过（冷 1m52s / 增量 13s）。
- **无 CI**（无 `.github/`），无 `cargo fmt --check` 门禁（实测 `cargo fmt --check` 有 diff），无 clippy 门禁。

### 8.2 发版自动化是「半自动」

`build.py` 设计上会在发版成功后调用 Cursor 重写 README、提交、推送、上传 Release。但仓库现状表明这一步长期没生效：

| 文档 | 文中版本 | 最后一次被改 |
|---|---|---|
| [`README.md`](../README.md) | `0.2.46` | 2026-09-28（`Release v0.2.52`） |
| [`docs/project-analysis.md`](project-analysis.md) | `0.1.2` | 2026-08-30（初始提交；2026-12-07 仅加过时提示） |
| [`docs/todo.md`](todo.md) | 覆盖到 M72 | 2026-09-21（`v0.2.46`） |
| [`docs/lmstudio.md`](lmstudio.md) | 当前 | 2026-12-07（`v0.2.77`） |
| [`docs/sqlite-storage.md`](sqlite-storage.md) | 当前 | 2026-09-28 |
| `docs/longform-*` | 当前 | 2026-12-07（`v0.2.78`） |

结果：README 落后 **32 个 patch 版本**（0.2.46 → 0.2.78），长篇引擎、提示词管理页、情节库新细节都没有进入 README；最近的 Release commit message 只有 `Release v0.2.78`，没有变更说明。发版记录因此不可读。

### 8.3 测试现状

| 类型 | 现状 |
|---|---|
| Rust 单测 | 134 个测试函数，集中在 writing（15）、import（14）、continuity（12）、longform（12）、project（11） |
| 实测结果 | `cargo test --release --lib` → **131 passed / 3 failed / 1 ignored**（0.57s） |
| 失败项 | `project::tests::tropes_store_as_json_list`、`tropes_kind_switch_moves_list`、`tropes_similar_upsert_merges_without_replacing_title` |
| 失败原因 | 三条都在断言旧 JSON 列表路径（`lore/tropes.json` 等）；SQLite 已迁移后写入走 `work_store`，这些断言自然不成立 |
| 隐藏问题 | 测试通过 `is_storage_migrated()`（全局 appdata 状态）决定读写路径 → **同一份代码在没跑过 App 的机器上会通过，在本机会失败**；测试隔离不完整 |
| 真实模型基准 | `#[ignore]`，只能手动跑；一次约 40 万 tokens |
| 前端测试 | **0**；仅有 3 个 Node 冒烟脚本（`check-llm-json`、`check-outline-snapshot`、`story_sync_sanitize`，实测均通过） |

这 3 个失败**大概率是测试过时而非线上故障**，但它说明：SQLite 迁移完成后没有同步更新测试，也没有 CI 阻止这种漂移。其中「近义合并」那条值得人工确认——`work_store::upsert_lore` 与 `library_store::upsert_entry` 都是纯 upsert，没有 M58 的近义合并逻辑，合并可能只在旧 JSON 路径和 `kb::ensure_trope_library` 的 compact 里存在。

### 8.4 编译告警

`cargo check --release` 有 **14 条 warning**，全部是重构后遗留：`assemble_messages`、`retrieve_lore`、`is_chapter_outline_done`、`md_to_xhtml_body`、`infer_tags`、`invalidate_migrated_cache`、`count_all` 等死代码，以及 1 条未使用 import、1 条私有接口暴露。另有一处 `_ai_styles_snip.txt`（6.5 KB）留在仓库根且已入库。

---

## 9. 质量评估

### 9.1 做得好的地方

1. **领域建模完整**：作品/章/块/设定/记忆/总谱/情节/知识库/长篇状态，名词与数据结构基本对齐，没有明显的「补丁式」字段。
2. **上下文预算克制**：硬约束永不截断，裁剪可回溯（`context_sources`），这在同类工具里很少见。
3. **双审计 + 可回滚**：确定性规则廉价兜底，LLM 审计做语义；状态支持按章快照与完整回滚。
4. **迁移设计稳**：先备份、再迁移、再校验、失败不归档，有进度条与重试。
5. **i18n 完成度高**：前端 1,685 键 ×3 零缺失，后端文案、Prompt 分语言目录。
6. **依赖少、构建快**：无重型框架，Vite 3 秒出包，Rust 增量检查 13 秒，反馈循环很短。

### 9.2 风险清单

| 级别 | 问题 | 证据 | 影响 |
|---|---|---|---|
| **P0** | 长篇流水线编排只在前端 JS；Rust 基准另写一套 | [`longformChapter.js`](../src/services/longformChapter.js) 513 行；[`longform/mod.rs`](../src-tauri/src/longform/mod.rs) 测试里复刻 `audit_generated`/`coverage_of`/重写循环；32 个 `longform_*` 命令绕过 `api.rs`，`api.rs`/`cli.rs` 无 `longform` 引用 | 基准 10/10 证明的不是线上那条代码；CLI/RPC 完全用不上长篇；前端改动无自动回归 |
| **P0** | 质量闸门判定偏字面 | `must_not` 用 `text.contains(phrase)`；POV 用 `text.contains(pov)`；`must_do` 用 `phrase_coverage >= 0.5` | 误杀（第一轮 8/10 阻断）与漏检（语义反讽/改写）都会发生，只能靠真实模型反复校准 |
| **P0** | `gen_log` 无保留策略 | 实测 10,053 条 / 328 MB，含全文；无轮转代码 | 磁盘与备份持续膨胀，迁移/导出变慢 |
| **P1** | 文档系统性滞后 | README 0.2.46；analysis 0.1.2；todo 停在 M72；Release 无变更说明 | 新人/未来的自己会被误导；发版不可追溯 |
| **P1** | 测试环境耦合 + 3 个失败 | `is_storage_migrated()` 全局状态；131/134 | 测试失去「随时可信」的属性，等于没有回归门禁 |
| **P1** | 无 CI / lint / fmt / 前端测试 | 无 `.github`；`cargo fmt --check` 有 diff；0 个前端测试 | 每次发版靠手工验证，质量随版本波动 |
| **P1** | 长篇验收未闭环 | 覆盖率 75% < 90%；50/300/1000 章未跑；队列不持久化、无并发、无模型路由 | 「1000 章生成器」的承诺尚未被数据证明 |
| **P1** | 巨型文件 | `writing/mod.rs` 3.2k、`longform` 2.6k、`EditorView` 2.9k | 改动冲突面大，review 成本高 |
| **P1** | 英文/日文长篇 Prompt 缺失 | `en/`、`ja/` 各缺 6 个模板 | 非中文写作时长篇任务用中文提示词，输出语言不稳 |
| **P2** | 单包 895 kB、无代码分割 | Vite 警告 | 首屏加载与移动端体验 |
| **P2** | 更新包无校验和/签名 | [`update.rs`](../src-tauri/src/update.rs) 直接下载 exe 启动 | 供应链风险（GitHub 账号被盗即受影响） |
| **P2** | `withGlobalTauri: true` + `csp: null` | [`tauri.conf.json`](../src-tauri/tauri.conf.json) | 插件/注入面变大；本地应用风险有限但非最佳实践 |
| **P2** | API Key 明文存库 / IPC token 明文件 | `settings.rs`、`ipc.json` | 同用户其他进程可读；桌面应用常见折中 |
| **P2** | 死代码与临时文件入库 | 14 条 warning、`_ai_styles_snip.txt` | 认知负担，暗示重构未收尾 |

---

## 10. 建议路线图

### 短期（1–2 周，性价比最高）

1. **把长篇编排下沉到 Rust**：新增 `longform_run_chapter(root, chapter_id, opts)`，把「合同→写作→审计→P0 重写×2→P1 修复→覆盖率守卫→提交→状态抽取」放进 `longform::pipeline`，并挂到 `api.rs`（让 CLI/RPC 也能跑）；前端只负责调用与展示；基准测试直接调这个函数。这样 CLI/RPC、GUI、基准**共用一份实现**，也是解决 P0 风险 ① 的唯一根治办法。
2. **修 3 个失败测试 + 去掉全局状态依赖**：给存储层注入「是否已迁移」的参数（测试用显式开关），或把测试数据放进带 `work.sqlite` 的临时工程。
3. **`gen_log` 保留策略**：按条数/体积轮转（例如保留最近 2,000 条全文 + 更早只留元数据），并对 `activity.sqlite` 做一次 `VACUUM`；README 里写清保留规则。
4. **恢复发版文档链路**：要么修好 Cursor 步骤，要么在 `build.py` 里用确定性模板更新 README 的版本行 + 从 `git log` 生成变更摘要；至少保证「版本号三处一致 + Release 有正文」。

### 中期（1–2 月）

5. **上 CI**：`cargo fmt --check`、`clippy -D warnings`（先清 14 条 warning）、`cargo test`、`npm run build`、i18n 键对齐脚本、Prompt 三语覆盖检查、版本号一致性检查。
6. **质量闸门语义化**：`must_not` 改为「否定窗口 + LLM 复核」，POV 改为段落级视角分类；把 `contract_coverage ≥ 0.9` 写成提交硬条件（前端已有 `coverageAfter + 0.01 >= coverageBefore` 的雏形，随流水线下沉）。
7. **补 6 个英文/日文长篇 Prompt**，并把 Prompt 覆盖率纳入 CI。
8. **前端拆分**：`EditorView` / `ProjectHome` / `AiPanel` 按功能区拆组件；路由级 `defineAsyncComponent` 或 manualChunks，把首包压到 400 kB 以下。
9. **长篇验收推进**：先用同一大纲跑 50 章，记录覆盖率/成本/断点续跑；再考虑并发与模型路由。

### 长期（1 季度+）

10. **数据生命周期**：genlog 归档表、作品级履历裁剪、备份增量；给用户一个「清理历史」入口。
11. **安全加固**：Release 资产 sha256 + Tauri updater 签名；CSP 收紧；API Key 接系统凭据库（Windows DPAPI）。
12. **多端一致性**：移动端更新体验、离线队列；CLI 与 GUI 的能力矩阵文档化。

---

## 11. 本次分析所用验证

在仓库根目录/`src-tauri` 实际执行：

```powershell
git log --oneline -20            # 74 commits，最新 8ed2ee2 Release v0.2.78
git status --short               # clean
npx vite build --outDir .tmp-verify-dist   # 3.43s，895.32 kB js / 127.06 kB css
cargo check --release --tests    # 通过；14 warnings
cargo test --release --lib       # 131 passed / 3 failed / 1 ignored
cargo fmt --check                # 有 diff（未格式化文件）
node scripts/check-llm-json.mjs          # ok
node scripts/check-outline-snapshot.mjs  # ok
node scripts/story_sync_sanitize_smoke.mjs  # ok
```

数据库统计（只读连接 `%APPDATA%\kk_novel_ai\*.sqlite`）：`activity.sqlite` 328.0 MB / `gen_log` 10,053 条；`app.sqlite` 1.0 MB / `recent_projects` 184 条；`characters.sqlite` 189 条 `project_meta`；`kb.sqlite` 8 条 lore。

i18n 对齐检查（Node 遍历三份 locale）：前端 1,685 / 1,685 / 1,685，零缺失；后端 170 / 170 / 170，零缺失；Prompt 32 / 26 / 26，缺 6 个长篇模板。

---

## 12. 关键路径速查

| 主题 | 路径 |
|---|---|
| 产品说明（滞后） | [`README.md`](../README.md) |
| 里程碑 M1–M72 | [`docs/todo.md`](todo.md) |
| 长篇实施清单 | [`docs/longform-todo.md`](longform-todo.md) |
| 长篇基准报告 | [`docs/longform-benchmark.md`](longform-benchmark.md) |
| SQLite 存储与迁移 | [`docs/sqlite-storage.md`](sqlite-storage.md) |
| 写作引擎 | [`src-tauri/src/writing/mod.rs`](../src-tauri/src/writing/mod.rs) |
| 长篇引擎 | [`src-tauri/src/longform/mod.rs`](../src-tauri/src/longform/mod.rs) |
| 长篇前端编排 | [`src/services/longformChapter.js`](../src/services/longformChapter.js) |
| 共享 API | [`src-tauri/src/api.rs`](../src-tauri/src/api.rs) |
| 命令注册 | [`src-tauri/src/lib.rs`](../src-tauri/src/lib.rs) |
| 存储层 | [`src-tauri/src/storage/`](../src-tauri/src/storage/) |
| 发版脚本 | [`build.py`](../build.py) |
| 前端壳 | [`src/App.vue`](../src/App.vue) |
