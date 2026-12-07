---
name: polish
description: Rewrite agent-written prose (README, docs, issues, commit bodies, UI copy) so it reads like a person wrote it. Use before committing any new English text. Keeps meaning and facts unchanged.
---

# Polish

Agent-written text drifts toward stock phrases, filler modifiers, and lists nobody needed.
Scan new prose for the patterns below and rewrite only what matches. Never add, drop, or
soften a fact, number, link, or promise. If nothing matches, leave the text alone.

## Patterns

### 1. Buzzword label in front of a plain sentence
A bold tag like "**Living benchmark.**" names a concept instead of saying something.
The callout box (`> [!NOTE]`) already marks the text as a note; the sentence carries the meaning.
- Before: `> **Living benchmark.** We're actively improving the extraction algorithms, ...`
- After: `> We're still improving the extraction algorithms, ...`

### 2. Filler intensifier adverbs
"actively", "continuously", "seamlessly", "robustly" add tone, not information.
Drop them, or use a plain word that says what is true ("still").
- Before: `We're actively improving the extraction algorithms`
- After: `We're still improving the extraction algorithms`

### 3. Agentless passive for things we do
"are updated" hides who acts. Say "we" when we are the ones doing it.
- Before: `the scores below are updated with every release that moves the numbers`
- After: `we update the scores below whenever a release moves them`

### 4. Standalone hype teaser
A short punchy sentence like "Expect them to keep climbing." or "Stay tuned." reads like
marketing. Keep the claim, but fold it into the sentence it follows.
- Before: `... with every release that moves the numbers. Expect them to keep climbing.`
- After: `... whenever a release moves them, so expect them to keep going up.`

### 5. Decorative verbs for plain locations
"live in", "reside in", "can be found in" for a link. Use "are in" or "see".
- Before: `Full results and methodology live in [docs/benchmark-results.md](...)`
- After: `Full results and methodology are in [docs/benchmark-results.md](...)`

## Also watch for
"stay tuned", "robust", "seamless", "cutting-edge", "leverage", "in order to",
"it's worth noting that", three-item lists added for rhythm, and bullet lists of one idea.
