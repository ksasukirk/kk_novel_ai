# Changelog

本项目从 0.2.80 起记录变更；更早版本见 `docs/todo.md` 与 git history。

## 0.2.86（进行中）

### 提示词

- 内置提示词只保留中文：删除 `src-tauri/prompts/en`、`ja`（64 个文件），`prompt_i18n` 改为单语内置 + `zh-CN` 覆盖。
- 英文 / 日文改为**运行时即时翻译**（[`prompt_translate.rs`](src-tauri/src/prompt_translate.rs)）：写作语言非中文时，首次用到某模板才调用分析模型翻译，校验占位符 / JSON 键名 / 列表条数后缓存到 `%APPDATA%/kk_novel_ai/prompts/.i18n/<locale>/`；中文模板（含用户覆盖）改动后哈希失效自动重译，翻译失败回退中文并 5 分钟内不重试。
- 新增内置模板 `prompt_translate.md`（可在提示词页编辑），作为翻译指令。
- 提示词页去掉语言切换：只展示中文模板，新增「英文 / 日文首次使用自动翻译」说明；`check-prompts` 改为校验「仅中文 + 必须包含 prompt_translate.md + 不得残留 en/ja 目录」。
- `writing` / `import`（知识蒸馏、正文反推、标题翻译）/ 书库智能检索 / 生成书名的调用点在生成前确保对应模板已翻译。

### 长篇规划与质量

- 卷规划改为**分批生成**：每批 30 章、按 `chapter_start` / `batch_chapters` 续接，前端合并为整卷（含章号重排与实体去重），并给 PlanVolume/PlanArc 独立 token 预算（按本批章数 2048–8192），修复「100 章单次 JSON 必截断」。
- P1 章节修复按原文长度给预算（1.3× + 512，1536–16384），不再受分析任务 2048 上限影响；此前长章修复会被比例守卫判 `not_targeted` 整段丢弃。
- 块摘要按 400 字句末截断；章摘要上限由 400 调到 250，与提示词「禁止超过 250 字」一致。
- 删除两条无法执行的「最近 3 章钩子」规则；`quality_audit.verdict` 统一为 `pass|blocked` 并注明引擎会重算；P2 评分补 1/3/5 分锚点。
- 9 个 JSON 模板补齐「JSON 纪律 + 输出前自检」。

### 检查

- `check-prompts` 新增 `{{变量}}` 填充点校验（防止模板有变量、代码没填）；新增续写两份模板规则一致性单测。

### 提示词维护

- 变量改名消除歧义：`lore_extract` 的 `{{outline}}` → `{{chapter_title}}`；`same_slot_variant` 的 `{{selection}}` → `{{prev_section_summary}}`。
- AI 大纲 / 设定助手的内联 system prompt 抽成模板 [`ai_outline_patch.md`](src-tauri/prompts/ai_outline_patch.md)、[`ai_lore_patch.md`](src-tauri/prompts/ai_lore_patch.md)（提示词页可编辑）；新增 `prompt_effective(name)` 命令按写作语言取生效文本，非中文时先确保已翻译。
- P2 提示词打磨：绘图补 `negative` 与 `caption` 约束；章节修复补改动幅度/长度上限；状态抽取 `evidence` 限 30 字；章节标题禁例去掉作者作品特定词；润色补长度与 Markdown 结构约束。

### 后端文案

- Rust 文案目录只保留中文（删除 `src-tauri/locales/en.json`、`ja.json`）：错误提示按界面语言、长篇指令按写作语言，首次使用时翻译并缓存到 `%APPDATA%/kk_novel_ai/i18n/`。
- 新增通用 JSON 文案翻译（[`i18n_translate.rs`](src-tauri/src/i18n_translate.rs) + 可编辑模板 [`json_translate.md`](src-tauri/prompts/json_translate.md)）：按条目分块、校验键集合与 `{name}` 占位符、失败回退中文并退避 5 分钟。
- 提示词页的分组 / 标题 / 说明按界面语言即时翻译（`prompt_meta` 缓存）；启动与设置保存时后台预热。
- 情节库标签 / 文风表保留「中文规范名 + 英文匹配别名」：英文别名只用于跨语言检索与卡片合并，不是显示副本；界面显示仍走现有界面语言。

### 文档

- 新增 [`docs/prompt-audit.md`](docs/prompt-audit.md)：32 个提示词模板 × 3 语全量审计，含 6 个 P0（卷规划/修复的 token 预算、zh 缺占位符与规则、en 长度单位、死规则）、9 个 P1、8 个 P2 与实施顺序。

### 修复

- `same_slot_variant` 三语移除上轮清理残留的「解剖归属 / anatomy ownership」措辞。

## 0.2.84（进行中）

### 修复

- 提示词页在生产构建下整页空白：`prompts.intro` 文案含 `{{name}}`，vue-i18n 会把它当嵌套占位符并在渲染时抛错（开发模式只报 warning）。文案改为文字描述，三语同步。
- 提示词页加载失败不再静默空白：显示错误与「重试」；列表显示总数与已修改数量；未选中时给出引导；编辑区按钮不再被挤出可视区。
- `npm run check` 的 i18n 检查新增 `{{ }}` 硬门禁，防止同类文案再次导致白屏。

### 提示词

- 提示词页列出 `src-tauri/prompts/` 下全部 32 个内置模板（zh-CN / en / ja 各一份），可编辑、保存覆盖到 `%APPDATA%/kk_novel_ai/prompts/<locale>/`、按「恢复默认」删除覆盖。
- 新增 Rust 单测：目录内每个 md 都必须在注册表里、三语文件齐全、`list` 返回全部条目且默认文本非空。
- 删除内置续写模板（zh-CN / en / ja 各 2 份）里的性行为与解剖硬规则，改为通用的「动作主体清晰」要求；不再向提示词注入解剖类硬禁（`writing/advance.rs`），性别锁兜底文案与默认系统提示同步中性化。
- 新增单测：内置提示词不得包含露骨解剖 / 性行为用语。

## 0.2.83（进行中）

### 界面

- 取消「更多」中转页：知识库 / 提示词 / 对话 / 分析 / 日志直接进左侧导航，长篇模式侧栏用分隔线区分「写作流程」与「工具」两组。
- 移动端底栏最后一个入口改名「菜单」（原「更多」），抽屉里就是全部入口。
- 设置页「界面模式」说明同步新导航；移除 `nav.more` 与 `more.*` 三语文案。

## 0.2.80（进行中）

### 长篇

- 章节流水线下沉到 Rust：`src-tauri/src/longform/pipeline.rs`，GUI / RPC / CLI 共用 `longform_run_chapter`。
- 流水线覆盖：合同校验 → 正文 → 确定性 + LLM 审计 → P0 定向重写 ≤2 次 → P1 修复（改动比例守卫）→ 覆盖率补写 → 预算检查 → 提交 → 状态抽取。
- 新增 `dry_run`（只校验合同不写库）与备用正文恢复；批量队列复用同一入口。
- CLI：`kk_novel_ai longform run-chapter --root <book> --chapter <id> [--force] [--dry-run]`。

### 界面

- 侧栏新增「长篇模式」：作品 / 规划 / 写作 / 设定 / 更多；设置页可随时切回完整模式。
- 「设置」从更多页移到侧栏底部固定入口，两种界面模式下都可直接打开。
- 规划页合并大纲与长篇引擎；设定页合并角色 / 设定 / 总谱 / 情节库；更多页收纳低频入口。
- 写作页新增合同流：显示合同 / 审计状态，一键按合同写本章；无合同时可直接生成合同。
- AI 大纲 / 设定助手：一句指令 → 预览 → 逐条勾选应用；支持整批撤销与本次费用提示。
- 写作页新增章节历史弹窗（预览 / 恢复 / 清空）与全书搜索（标题 / 章纲 / 正文）。
- 批量队列状态持久化：刷新或崩溃后可继续上次未提交章节。
- 页面级按需加载：首屏主包从约 921 kB 降到约 358 kB（vendor 单独 161 kB）。

### 导入导出

- 新增 EPUB 导入（HTML 拆章），接入 GUI 导入/拖放、RPC、CLI。
- 新增 Markdown / DOCX 导出；导出格式现为 TXT / EPUB / PDF / Markdown / DOCX。

### 数据与工程

- `gen_log` 保留策略：启动后自动保留最近 3,000 条；日志页可手动清理并 `VACUUM`。
- 三语 i18n 1,781 键对齐；新增版本 / i18n / Prompt 覆盖检查脚本与 GitHub Actions。
- `compact_similar_tropes` 支持 SQLite 路径，修复迁移后近义卡不合并的问题。
- 更新包新增 SHA-256 资产与下载后强制校验。
- 全仓 `cargo fmt`；148 个 Rust 测试通过（0 失败 / 1 忽略）。
- 修复 3 个依赖全局迁移状态的测试。

## 0.2.79

- 长篇生成引擎：分层规划、章节合同、状态库、质量审计、P1 修复、按章回滚、生产队列、千章看板。
- 提示词管理页：全部内置 Prompt 可在设置 / 提示词页编辑、保存、恢复默认。
- 长篇基准：10 章真实模型 10/10 提交、P0=0、合同覆盖率 100%（见 `docs/longform-benchmark.md`）。
- SQLite 分域存储与迁移闸门；三语界面与写作 Prompt。
