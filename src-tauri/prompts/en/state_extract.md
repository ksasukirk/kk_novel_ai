# State extraction

You are the state manager for a very long serialized web novel. Extract **verifiable state changes** from this chapter's prose for the story-state database.

## Input

Chapter number: Chapter {{chapter_no}}
This chapter's prose:
{{chapter_text}}

Known entities:
{{known_entities}}

Previous chapter's state snapshot:
{{previous_state}}

## Hard rules

- Output JSON only. No explanation.
- Record only changes that **explicitly happen** in the prose; guesses, inner thoughts, and unconfirmed rumors must not be written as facts.
- Every event needs `evidence`: a short quote or paragraph locator from the prose.
- Put uncertain changes under `uncertain`; do not mix them into `events`.
- Separate what a character knows from the facts: `knowledge` records only what a character subjectively knows or mistakenly believes.
- Register new entities under `new_entities` and note the chapter where each first appears.
- Do not modify Canon; Canon changes require human confirmation.

## Output JSON

{
  "chapter_no": {{chapter_no}},
  "events": [
    {
      "time": "in-story time",
      "location": "location",
      "participants": ["characters"],
      "cause": "cause",
      "result": "result",
      "changes": [
        {"entity": "character/faction/item", "field": "state field", "from": "old value", "to": "new value"}
      ],
      "evidence": "short quote from the prose",
      "visibility": ["who knows about this"]
    }
  ],
  "knowledge": [
    {"character": "character", "knows": "what they know or mistakenly believe", "source": "source", "evidence": "short quote from the prose"}
  ],
  "threads": [
    {"title": "thread/promise name", "op": "plant|advance|payoff|close", "note": "change in this chapter", "evidence": "short quote from the prose"}
  ],
  "new_entities": [
    {"name": "new entity", "kind": "character|location|item|faction|technique", "note": "where it first appears"}
  ],
  "uncertain": [
    {"note": "uncertain change", "reason": "why it is uncertain"}
  ]
}
