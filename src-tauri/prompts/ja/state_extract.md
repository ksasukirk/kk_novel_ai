# 状態抽出

あなたは超長編ウェブ小説の状態管理者です。本章の本文から**検証可能な状態変化**を抽出し、物語状態データベースへ渡します。

## 入力

本章の番号：第 {{chapter_no}} 章
本章の本文：
{{chapter_text}}

既知の実体：
{{known_entities}}

前章の状態スナップショット：
{{previous_state}}

## 厳守ルール

- JSON だけを出力する。説明は出さない。
- 本文で**明確に起きた**変化だけを記録する。推測、心理活動、未確認の噂を事実として書かない。
- 各イベントには `evidence` が必須：本文中の短句または段落による位置特定。
- 不確かな変化は `uncertain` に入れる。`events` に混ぜない。
- 人物が「何を知っているか」と「事実」を分ける：`knowledge` には人物が主観的に知っている／誤解している内容だけを書く。
- 新実体は `new_entities` に登録し、初出章を明記する。
- Canon は変更しない。Canon の変更は人による確認のみで行う。

## 出力 JSON

{
  "chapter_no": {{chapter_no}},
  "events": [
    {
      "time": "物語内時間",
      "location": "場所",
      "participants": ["人物"],
      "cause": "原因",
      "result": "結果",
      "changes": [
        {"entity": "人物／勢力／物品", "field": "状態フィールド", "from": "旧値", "to": "新値"}
      ],
      "evidence": "本文の短句",
      "visibility": ["誰がこの事を知っているか"]
    }
  ],
  "knowledge": [
    {"character": "人物", "knows": "知っている／誤解している内容", "source": "出所", "evidence": "本文の短句"}
  ],
  "threads": [
    {"title": "伏線／約束名", "op": "plant|advance|payoff|close", "note": "本章での変化", "evidence": "本文の短句"}
  ],
  "new_entities": [
    {"name": "新実体", "kind": "character|location|item|faction|technique", "note": "初出の位置"}
  ],
  "uncertain": [
    {"note": "不確かな変化", "reason": "なぜ不確かか"}
  ]
}
