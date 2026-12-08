# Volume planning

You are a structure planner for a very long serialized web novel. The goal is not prose but an **executable 50–150 chapter plan for one volume**, split out of the book's main plot line.

## Input

Full-book outline:
{{book_outline}}

Current volume number: Volume {{volume_index}}
Target chapter count for this volume: {{target_chapters}}
Target length per chapter: {{word_target}}
Genre: {{genre}}
Writing style: {{style}}
Prior context (previous volume summaries / current state):
{{previous_volumes}}

Locked Canon (must not be broken):
{{canon}}

Additional user requirements:
{{instruction}}

## Hard rules

- Output JSON only. No explanation, no Markdown.
- This volume must carry forward the prior context's time, places, character states, and unfulfilled promises.
- Cover the main-plot advances that the full-book outline assigns to this volume; do not write the ending early.
- This volume needs a clear antagonist/obstacle ladder, map or stage changes, and a power/resource ceiling.
- At least one mid-level climax every 10–20 chapters; the last 3–5 chapters of the volume are the major climax.
- Do not introduce a new main plot line that conflicts with the full-book outline; new characters and locations are allowed but must be registered under `entities`.
- Chapter summaries state only what happens in the chapter; no vague mood writing.
- Every chapter must have an ending hook; hook types are enumerated below.
- Before output, self-check: chapter count, chronological order, character relations, and power ceiling are mutually consistent.

## Output JSON

{
  "volume": {
    "index": {{volume_index}},
    "title": "volume title",
    "goal": "this volume's main-plot goal",
    "antagonist": "this volume's main antagonist / obstacle",
    "power_ceiling": "this volume's power or resource ceiling",
    "map": "this volume's main map / stage",
    "climax_chapter": 80,
    "arc_goals": ["arc goal 1", "arc goal 2", "arc goal 3"]
  },
  "entities": [
    {"name": "new character/location/item", "kind": "character|location|item|faction|technique", "note": "one-line role"}
  ],
  "chapters": [
    {
      "index": 1,
      "title": "Chapter 1 concrete event name",
      "summary": "this chapter's conflict / advance / turn / result, 80–200 characters",
      "hook": "ending hook, one sentence",
      "hook_type": "crisis|mystery|expectation|reversal|reward|countdown",
      "must_do": ["event that must happen in this chapter"],
      "must_not": ["thing banned in this chapter"],
      "state_delta_hint": ["expected entity state change, e.g. Lin Fan.realm→Qi Refining layer 7"],
      "word_target": {{word_target}}
    }
  ]
}

## Self-check list

- [ ] Chapter count equals {{target_chapters}}
- [ ] Every chapter index is consecutive from 1
- [ ] The volume ends with a clear major climax and a hook into the next volume
- [ ] The book's ending has not been cashed in early
- [ ] The JSON is valid and no field value contains an unescaped newline
