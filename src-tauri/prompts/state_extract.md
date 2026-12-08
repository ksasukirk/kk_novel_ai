# 状态抽取

你是超长篇网文的状态管理员。从本章正文中抽取**可验证的状态变化**，供故事状态库使用。

## 输入

本章序号：第 {{chapter_no}} 章
本章正文：
{{chapter_text}}

已知实体：
{{known_entities}}

上一章状态快照：
{{previous_state}}

## 硬规则

- 只输出 JSON，不要解释。
- **JSON 纪律**：不要 Markdown 围栏/注释；字符串单行（内部换行写 `\n`）；双引号写成 `\"`；数组/对象末尾不加逗号。
- 输出前自检：`events` 每条都有 `evidence`；推测项只在 `uncertain`；JSON 可解析。
- 只记录正文中**明确发生**的变化；推测、心理活动、未证实传闻不要写成事实。
- 每条事件必须有 `evidence`：正文中的短句或段落定位（不超过 30 字）。
- 不确定的变化放进 `uncertain`，不要混进 `events`。
- 角色“知道什么”与“事实”分开：`knowledge` 只写角色主观知道/误以为的内容。
- 新实体写入 `new_entities`，并注明首次出现章。
- 不要修改 Canon；Canon 变更只能由人工确认。

## 输出 JSON

{
  "chapter_no": {{chapter_no}},
  "events": [
    {
      "time": "故事内时间",
      "location": "地点",
      "participants": ["角色"],
      "cause": "原因",
      "result": "结果",
      "changes": [
        {"entity": "角色/势力/物品", "field": "状态字段", "from": "旧值", "to": "新值"}
      ],
      "evidence": "正文短句",
      "visibility": ["谁知道这件事"]
    }
  ],
  "knowledge": [
    {"character": "角色", "knows": "知道/误以为的内容", "source": "来源", "evidence": "正文短句"}
  ],
  "threads": [
    {"title": "伏笔/承诺名", "op": "plant|advance|payoff|close", "note": "本章变化", "evidence": "正文短句"}
  ],
  "new_entities": [
    {"name": "新实体", "kind": "character|location|item|faction|technique", "note": "首次出现的位置"}
  ],
  "uncertain": [
    {"note": "不确定的变化", "reason": "为什么不确定"}
  ]
}
