# 提示词审计（基线 v0.2.85）

> 审计对象：`src-tauri/prompts/` 下 32 个模板 × 3 语（zh-CN 默认 / en / ja），共 96 个文件。
> 方法：全文通读 + 变量与调用点核对（`prompt_i18n`、`render_template`、`.replace`）+ 运行时预算核对（`writing/mod.rs` 的 `max_tokens`）+ 三语结构对比脚本。
> 脚本：`outputs/prompt-audit/{inventory,markers,vars,renders}.mjs`（`outputs/` 已 gitignore）。
> 日期：2026-12-08。
>
> **0.2.86 架构变更**：内置模板改为只保留中文，英文 / 日文改为运行时即时翻译并缓存（`prompt_translate.rs`），提示词页不再切换语言。因此与“多语文件不一致 / en 长度单位 / 缺占位符”相关的 **P0-3、P0-4、P0-5 已由新架构消解**；P0-1、P0-2、P0-6 与 P1/P2 仍然适用。
>
> **0.2.86 优化进展**：P0-1（卷规划分批 + 独立预算）、P0-2（修复预算）、P0-6（删除死规则、verdict 对齐）、P1-2（JSON 纪律）、P1-3（摘要截断 / 250 上限）、P1-4（输出前自检）、P1-5（变量改名）、P1-7（提示词元数据按界面语言即时翻译）、P1-8 的变量填充检查已处理；P1-6 已完成 AI 助手两条内联提示词抽离（Rust 兜底 system 文案仍内联，影响小），P2 处理了绘图 / 修复 / 状态 / 标题 / 润色五项。剩余：P1-1 模板生成化、P1-6 剩余兜底文案、P1-9 词表决策，以及 P2 的模板版本 / 历史。

---

## 0. 结论摘要

基础是健康的：**32/32 三语齐全、全部被代码引用、变量填充基本完整**，JSON 模板都有 schema，`continue_chapter_cache` 已按“稳定区在前”排布，代码侧还有围栏剥离、婴儿词清洗、摘要 dump 守卫、修复改动比例守卫等兜底。

但仍有 6 个 P0 级问题会直接影响生成成功率或某语种体验：

| # | 问题 | 影响 |
|---|---|---|
| P0-1 | 卷规划要 50–150 章，但调用预算只有 ≤2048 tokens | 100 章 JSON 必截断，解析失败 |
| P0-2 | 章节修复同样吃 2048 上限，却要求输出完整正文 | 长章修复被比例守卫整段丢弃 |
| P0-3 | zh `rebuild_chapter_from_body.md` 缺 `{{title_rules}}` | 中文导入反推章标题时丢规则 |
| P0-4 | zh `block_digest` / `cast_extract` 各缺 1 条规则 | 三语行为不一致 |
| P0-5 | en 把中文“字”直译成 `characters` | 英文摘要/字段被压到 1/3 长度 |
| P0-6 | “最近 3 章钩子”规则无输入；`verdict` 枚举与引擎不一致 | 死规则 / 字段被覆盖 |

---

## 1. 已具备、不要推翻的部分

- 三语文件组织 + `prompt_store` 的覆盖/恢复默认/变量提取；`prompt_i18n` 编译期内置 + 运行时覆盖。
- 结构化输出：32 个模板里 19 个要求 JSON，且都有 schema 示例；`beats_to_storyboard` 甚至写了“无尾逗号”。
- 缓存友好：`continue_chapter_cache.md` 把易变块（当前节拍/锚点/禁止清单/素材/指令）放末尾。
- 代码侧兜底：`strip_json_fence`、`sanitize_block_digest`（婴儿词）、`chapter_summary_is_dump`、`paragraph_change_ratio`、P0 阻断。
- 本版新增单测：目录/注册表一致、三语齐全、`list` 全量、露骨词禁用。

---

## 2. P0：优先修

### P0-1 卷规划的输出预算与提示词互相矛盾

- 提示词：`plan_volume.md:3` 要求“50–150 章”；前端固定 `target_chapters: 100`（`src/services/longformPlan.js:54`），引擎默认 100（`writing/mod.rs:2021`）。
- 预算：`WritingTask::PlanVolume` 属于 `is_analysis()`（`writing/mod.rs:150-173`），走 `settings.max_tokens.min(2048).max(512)`（`writing/mod.rs:1074-1076`）；前端 `runLongformTask` 未覆盖 `max_tokens`。
- 100 章 × 每章 80–200 字 + 卷字段，最少约 8k–15k 字 ≈ 5k–9k tokens，**必然被截断**；截断后 JSON 解析失败或只落一半章节，而提示词里的“自检：章数等于 100”永远无法满足。
- 建议（择一）：
  1. 分批：卷规划只出 20–30 章/批（卷骨架 + 批次续写），`target_chapters` 改为“本批章数”；
  2. 或给 `PlanVolume` 单独预算（≥8192）并实现“截断续写/续拼”；
  3. 若保留 100 章，schema 必须压缩（去掉 `must_do`/`state_delta_hint` 等逐章长字段，改为二层表）。

### P0-2 章节修复被 2048 上限卡死

- `repair_chapter.md:19` 要求“只输出修复后的完整正文”。
- `longform/pipeline.rs:434-441` 构造 `quality_repair` 请求时没有设置 `max_tokens`；`QualityRepair` 也在 `is_analysis()` 里 → 同样 ≤2048。
- 4,000 字以上的章节，修复稿会在 2,048 tokens 处截断；随后 `pipeline.rs:450-452` 的比例守卫（<50% 原文）判为 `not_targeted`，直接回退原文 —— P1 修复等于没修。
- 建议：`try_repair` / `try_coverage_repair` 显式传写作预算（`settings.resolve_writing_max_tokens()`），或改成分段修复（按段修、再合并）。

### P0-3 zh 导入反推模板缺 `{{title_rules}}`（0.2.86 已消解：只剩中文模板，翻译按结构保留占位符）

- 代码必替换：`src-tauri/src/import/rebuild_structure.rs:492` → `{{title_rules}}`，内容决定 `chapter_title` 必填还是留空（同文件 158-164）。
- zh `rebuild_chapter_from_body.md` 没有这个占位符（en/ja 都在第 11 行）→ **中文导入反推时标题规则整段丢失**，只能靠模型猜。
- 同时 zh 还缺 en/ja 的“不贴长对白 / 避免婴儿词”（en 第 12 行）。
- 建议：zh 补占位符 + 两条规则；并把 `title_rules` 的文案（Rust 硬编码中文）也纳入 i18n / 模板。

### P0-4 zh 缺规则：block_digest / cast_extract（0.2.86 已消解：以中文为唯一基准）

| 模板 | zh 条数 | en/ja 条数 | 缺失内容 |
|---|---|---|---|
| `block_digest.md` | 5 | 6 | 婴儿相关词禁用（en/ja 有；代码 `digest_sanitize` 会兜底清洗，但提示词应一致） |
| `cast_extract.md` | 10 | 11 | “不要用婴儿相关称呼当角色名” |

建议：以 en 为基准补齐 zh；并把“bullet 数一致”加入检查脚本。

### P0-5 英文长度单位错误（影响所有 en 输出）（0.2.86 已消解：英文改为运行时翻译时由 `prompt_translate.md` 统一处理）

中文 `字` 被直译成 `characters`，但英文同数字符数只有中文容量的 1/2～1/3：

| 模板 | 位置 | 现值 | 建议 |
|---|---|---|---|
| `en/block_digest.md` | :7 | 200–400 characters | 200–400 字 → 80–160 words（或 400–800 chars） |
| `en/chapter_summary.md` | :7 | 120–250 characters | 60–120 words |
| `en/lore_extract.md` | :11,14 | 40 / 20 characters | 40 字 → 25–30 words；evidence ≤ 10 words |
| `en/outline_to_chapters.md` | :33 | 80–220 characters | 60–110 words |
| `en/plan_volume.md` | :56 | 80–200 characters | 60–100 words |
| `en/plan_arc.md` | :49 | 80–200 characters | 60–100 words |
| `en/rebuild_chapter_from_body.md` | :8-10 | 150–500 / 40–180 / 200–450 chars | 用 words 或 ×2.2 |

ja 继续用 `字` 没问题（日文字符密度接近中文）。建议在模板里写成“中文 80–220 字 / English 60–110 words”这种双单位，或让脚本按 locale 注入。

### P0-6 不可执行规则与字段语义冲突

- `chapter_contract.md:50`：“`hook_type` 不能与最近 3 章完全重复”——但输入变量里没有“最近 3 章钩子”；`quality_audit.md:49` 的 P2 也要“与最近 3 章钩子重复度”。两处都是死规则。
  → 建议补 `recent_hook_types` 变量（代码已经能读历史 quality/contract），或删规则。
- `quality_audit.md:83` 的 `verdict` 枚举是 `pass|repair|rewrite|human_review`，引擎实际按 `pass` / `blocked` 写库与统计（`longform/pipeline.rs:292,305`；`longform/mod.rs:1443-1444`），模型自己的 verdict 多数会被覆盖。
  → 建议：要么把枚举改成 `pass|blocked`，要么在提示词里写明“verdict 仅供建议，最终由引擎重算”，避免模型为了 `rewrite` 而反复改写。

---

## 3. P1：一致性与可维护性

### P1-1 `continue_chapter` 与 `continue_chapter_cache` 规则完全重复
两份文件 21 条规则**逐字相同**（仅区块顺序不同）。今天改一份忘另一份，就会出现“缓存友好模式漏规则”。
建议：拆出共享规则片段（构建期拼接/生成两份），或加单测断言两份的规则行集合一致。

### P1-2 JSON 纪律不统一
有 9 个 JSON 模板没有明确写“不要 Markdown 围栏/代码块”：`chapter_contract`、`outline_to_beats`、`outline_to_chapters`、`outline_to_mindmap`、`plan_arc`、`plan_volume`、`quality_audit`、`section_plan`、`state_extract`（多数只写“不要解释/不要 Markdown 标题”）。
只有 `outline_to_chapters`（字符串单行、转义）、`beats_to_storyboard`（无尾逗号）写了格式细节。
代码侧也各自为战：至少 6 处 fence 剥离（Rust `import/mod.rs:716`、`work_catalog.rs:591`；前端 `castExtract.js:63`、`storySync.js:36`、`tropeExtract.js:24`、`tropeRefine.js:16`，`sectionQueue.js:109` 还有内联正则）。
建议：统一一段“JSON 输出纪律”（无围栏 / 无注释 / 无尾逗号 / 字符串单行 / 转义引号），由 Rust 在拼装时统一附加；前端合并为一个 `parseLlmJson`。

### P1-3 长度约束与后处理不一致
- `block_digest` 提示 200–400 字，`digest_sanitize.rs:49-71` 只清婴儿词，**没有长度截断**。
- `chapter_summary` 提示“禁止超过 250 字”，但常量 `CHAPTER_SUMMARY_MAX_CHARS = 400`（`continuity.rs:7`），超过 250 不报警、超过 400 才走 dump 兜底。
建议：长度常量与提示词同源（或提示词引用常量生成的数字），并统一“按句末截断”函数；block_digest 也加守卫。

### P1-4 自检清单覆盖不均
有自检的只有 `plan_volume`、`plan_arc`、`repair_chapter`、`consistency_check`。JSON 类模板（`outline_to_chapters`、`outline_to_beats`、`section_plan`、`state_extract`、`quality_audit`）建议统一加：
“输出前自检：数量正确 / index 连续 / 字段齐全 / JSON 合法（无尾逗号、无围栏）”。

### P1-5 变量命名与文案错位
- `lore_extract.md:60-61`：`{{outline}}` 实际传的是“本章标题”（`import/mod.rs:812` 的参数 `outline` 来自标题），标签也是“本章标题”。
- `same_slot_variant.md:49-50`：`{{selection}}` 实际是“上一节总结”。
建议：改名为 `chapter_title` / `prev_section_summary`；页面变量区显示“名称 + 含义 + 来源”，否则用户改模板时只能猜。

### P1-6 提示词页没有覆盖全部提示词
- AI 大纲 / 设定助手的 system prompt 写死在 `src/services/aiAssist.js:55-112`（纯中文、无 i18n、不在提示词页）。
- 另有内联 system 文案：`writing/mod.rs:1945-1947`（默认/一致性）、`writing/mod.rs:2880`（续写备用）、`import/mod.rs:875`（知识库）。
建议：抽成 `ai_outline_patch.md` / `ai_lore_patch.md` 等模板，接入 `prompt_store`；页面才真正“全部内置 Prompt 可编辑”。

### P1-7 提示词元数据未 i18n
`PromptInfo` 的 `group` / `label` / `description` 是中文常量（`prompt_store.rs:22-215`），en/ja 界面仍显示中文分组与标题。
建议：元数据改用 i18n key，或按 locale 提供三份 label/description。

### P1-8 检查脚本太弱
`scripts/check-prompts.mjs` 只比对文件是否存在（44 行）。本次发现的缺占位符、缺规则、单位错误都查不出。
建议增加：
1. 三语 `{{var}}` 集合一致；
2. 每个 `{{var}}` 在 Rust 里有对应替换（map key 或 `.replace("{{var}}")`）；
3. heading / bullet 数量三语一致（容忍白名单）；
4. 禁用词表（沿用 `builtin_prompts_stay_clean`）；
5. 长度单位检查（en 模板里不允许 `N characters` 用于摘要类）。

### P1-9 上轮“去色情规则”清理的残留
- 已顺手修掉：`same_slot_variant.md` 三语的“解剖归属 / anatomy ownership”措辞。
- 仍在的：en 15 个模板大量使用 `kink(s)`（与中文“情节/喜好”及上轮清理方向不一致）；`trope_extract` / `trope_refine` 的标签词表仍有 `口交 / 性交 / 淫秽 / 露骨`；`lore_extract` 的 `kind=kink`。
- 这些属于**分类词表**而非写作规则，需要产品决策：保留（用于给已有内容的书打标）还是下架（连同 `trope_tags.rs` / `tropeStyles.js` / 界面词表）。

---

## 4. P2：内容与体验打磨

1. `continue_chapter*` 21 条规则是扁平列表，建议分 6 组（输出 / 结构 / 连续性 / 文体 / 篇幅 / 素材），并去掉重复表述（“禁止复读”类出现 3 次）。
2. `outline_to_chapters` 的标题禁例（“看见电脑里的视频”“欲望的深渊”）来自作者某本书，建议改成通用禁例，或明确标注“示例”。
3. `plan_volume.md:46` 示例 `"climax_chapter": 80` 与小卷无关，建议用 `{{target_chapters}}` 的相对值（如 80%）或省略。
4. `content_to_image_prompt` 没要求 `negative` 内容（lowres / watermark / extra fingers），`caption` 没限语言与长度。
5. `repair_chapter` 没写“改动比例上限 / 目标字数”，与引擎 0.5 比例守卫不一致，模型容易大改被退。
6. `quality_audit` P2 五个 1–5 分没有锚点，建议给每条一句“1 分/3 分/5 分长什么样”。
7. `state_extract` 的 `evidence` 没限长度，长章容易膨胀，建议 ≤30 字。
8. 模板无版本 / 更新时间 / 适用模型提示；页面可加“内置版本”“最近修改”和 diff/历史，方便回滚。

---

## 5. 建议实施顺序

1. **P0-1 / P0-2 预算**（收益最大：卷规划、P1 修复直接可用）
2. **P0-3 / P0-4 / P0-5 三语修正**（一次小改，补齐 zh 与 en 单位）
3. **P0-6 死规则 / verdict 对齐**
4. **P1-2 / P1-3 / P1-8 统一 JSON 附言 + 长度守卫 + 检查脚本**
5. **P1-1 / P1-6 / P1-7 维护性（共享片段、抽离内联提示词、元数据 i18n）**
6. P2 打磨

---

## 附：审计产物

- `outputs/prompt-audit/inventory.mjs`：32 模板 × 3 语的字数、heading/bullet 数、变量集合差异。
- `outputs/prompt-audit/markers.mjs`：JSON / 围栏 / schema / 自检标记对照。
- `outputs/prompt-audit/vars.mjs`：`{{var}}` 与代码引用、模板引用位置。
- `outputs/prompt-audit/renders.mjs`：`render_template` 调用点与 map key 覆盖检查。

> 说明：`outputs/` 已在 `.gitignore`，脚本仅作审计留档；如需长期保留可移入 `scripts/`。
