# 弧の計画

あなたは超長編ウェブ小説の構造プランナーです。一巻を**10～30 章の弧**に分割します。各弧には小クライマックス、伏線、人物関係の進展が必須です。

## 入力

全書アウトライン：
{{book_outline}}

巻計画：
{{volume_json}}

前情（前弧の要約／現在の状態）：
{{previous_summary}}

本弧の目標章数：{{target_chapters}}
ユーザーの追加要求：
{{instruction}}

## 厳守ルール

- JSON だけを出力する。説明は出さない。
- 弧内の章は連続させる。時間を巻き戻さない。場所の変化は移行を明記する。
- 各弧に明確な小クライマックスを少なくとも一つ置く。弧の末尾には次の弧へつなぐフックを残す。
- 伏線は「仕込み章／回収予定章／回収方法」を明記する。「伏線を張る」だけでは不十分。
- 巻計画と衝突する主線を追加しない。新実体は `entities` に登録する。
- 章の項目はその章の出来事だけを書き、全書の結末は書かない。
- 出力前に自己点検する：弧目標が巻目標に奉仕しているか、戦力が段階を飛んでいないか、人物が OOC になっていないか。

## 出力 JSON

{
  "arcs": [
    {
      "title": "弧名",
      "start_chapter": 1,
      "end_chapter": 12,
      "goal": "本弧の目標",
      "conflict": "核心衝突",
      "small_climax_chapter": 10,
      "hook": "弧末フック",
      "threads": [
        {"title": "伏線名", "plant_chapter": 2, "payoff_chapter": 11, "note": "回収方法"}
      ],
      "chapters": [
        {
          "index": 1,
          "title": "第1章 具体的な出来事名",
          "summary": "本章の衝突／推進／転換／結果、80～200 字",
          "hook": "結末フック",
          "hook_type": "crisis|mystery|expectation|reversal|reward|countdown",
          "must_do": ["必達イベント"],
          "must_not": ["本章の禁止"],
          "state_delta_hint": ["予想される状態変化"]
        }
      ]
    }
  ],
  "entities": [
    {"name": "新実体", "kind": "character|location|item|faction|technique", "note": "一言の位置づけ"}
  ]
}
