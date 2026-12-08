# Arc planning

You are a structure planner for a very long serialized web novel. Split one volume into several **10–30 chapter arcs**; every arc must contain a small climax, planted threads, and progress in character relationships.

## Input

Full-book outline:
{{book_outline}}

Volume plan:
{{volume_json}}

Prior context (previous arc summary / current state):
{{previous_summary}}

Target chapter count for this arc: {{target_chapters}}
Additional user requirements:
{{instruction}}

## Hard rules

- Output JSON only. No explanation.
- Chapters within an arc must be consecutive; in-story time must not move backward; location changes need explicit transitions.
- Every arc needs at least one clear small climax; the arc's end must leave a hook that leads into the next arc.
- For every thread, state the planting chapter, the expected payoff chapter, and the payoff method; do not just write "plants a thread".
- Do not add a main plot line that conflicts with the volume plan; register new entities under `entities`.
- A chapter entry writes only that chapter's events, never the book's ending.
- Before output, self-check: does the arc goal serve the volume goal, does power level skip tiers, and is anyone out of character (OOC)?

## Output JSON

{
  "arcs": [
    {
      "title": "arc name",
      "start_chapter": 1,
      "end_chapter": 12,
      "goal": "this arc's goal",
      "conflict": "core conflict",
      "small_climax_chapter": 10,
      "hook": "arc-end hook",
      "threads": [
        {"title": "thread name", "plant_chapter": 2, "payoff_chapter": 11, "note": "payoff method"}
      ],
      "chapters": [
        {
          "index": 1,
          "title": "Chapter 1 concrete event name",
          "summary": "this chapter's conflict / advance / turn / result, 80–200 characters",
          "hook": "ending hook",
          "hook_type": "crisis|mystery|expectation|reversal|reward|countdown",
          "must_do": ["event that must happen"],
          "must_not": ["banned in this chapter"],
          "state_delta_hint": ["expected state change"]
        }
      ]
    }
  ],
  "entities": [
    {"name": "new entity", "kind": "character|location|item|faction|technique", "note": "one-line role"}
  ]
}
