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

### 6. Slogan label that the sentence then repeats
A bold tag like "**Held, not lost.**" makes a little slogan, and the sentence after it says the
same thing again ("instead of disappearing"). Name the thing plainly and keep the claim once.
- Before: `` **Held, not lost.** Anything that fails lands in `held` with a reason (...) instead of disappearing. ``
- After: `` **Held facts.** Anything that fails goes to `held` with a reason (...), so nothing is dropped silently. ``

### 7. Passive voice when a component is the one acting
"are read by Rust", "is projected into" put the actor at the end or hide it. When a named
component does the work, make it the subject.
- Before: `CSV, TSV, JSON, JSONL, YAML and Markdown tables are read by Rust.`
- After: `Rust parses CSV, TSV, JSON, JSONL, YAML and Markdown tables.`
- Before: `` then the unified `OntologyIR` is projected into the requested output format. ``
- After: `` then the merged `OntologyIR` is written out in the output format you asked for. ``

### 8. Vague movement verbs and symbol shorthand for data
"lands in", "becomes", "flows into", and "+" between nouns sound like a slide deck. Say what
actually happens, and write "and" in a sentence.
- Before: `then one IR becomes the format you asked for.`
- After: `then writes the IR in the format you asked for.`
- Before: `Same bytes + options + strategy return the stored answer`
- After: `Same bytes, options and strategy return the stored answer`

### 9. Bold rhetorical question as a lead-in
"**No API key yet?**" is pattern 1 dressed as a question. State the condition in the sentence.
- Before: `**No API key yet?** From a clone, run it offline. Rust parses ... tables with zero model calls:`
- After: `You can try it without an API key. From a clone, run it offline and Rust parses ... tables with zero model calls:`

### 10. One verb stretched over two objects
"See A to help and B for what changed" makes one "see" do two jobs with mismatched
complements. Give each link its own verb.
- Before: `See [CONTRIBUTING.md](CONTRIBUTING.md) to help and [CHANGELOG.md](CHANGELOG.md) for what changed.`
- After: `[CONTRIBUTING.md](CONTRIBUTING.md) explains how to help, and [CHANGELOG.md](CHANGELOG.md) lists what changed.`

### 11. Three-beat slogans and stock taglines
"Use it, ship it, sell it." and "does one job well" are rhythm, not information. Say the fact.
- Before: `Released under the [Apache License 2.0](LICENSE). Use it, ship it, sell it.`
- After: `Released under the [Apache License 2.0](LICENSE). Commercial use is allowed.`
- Before: `v1 does one job well: stateless, high-throughput extraction.`
- After: `v1 does extraction and nothing else, statelessly and at high throughput.`

### 12. "must be fixed", "is found", "are parsed" in instructions
Docs written for an agent or user should tell them what to do, or name who acts.
- Before: `` A `✗` line must be fixed; a `!` line only disables part of the engine ``
- After: `` Fix every `✗` line. A `!` line only turns off part of the engine ``
- Before: `a fact is kept only when its evidence is found in the source.`
- After: `the engine keeps a fact only when it finds the evidence in the source.`

### 13. Empty quality adjectives on errors and results
"a clear error", "a helpful message", "a clean output" promise a quality without saying what
the reader gets. Say what the message tells them.
- Before: `Steps that need a model fail with a clear error.`
- After: `Anything that needs a model fails with an error that says so.`

### 14. Vague umbrella verbs in CLI help
"Manage", "Handle", "Process" hide what a command does. List the actions it really has.
- Before: `/// Manage the agent skill for Claude Code and other agents`
- After: `/// Install or print the agent skill for Claude Code and other agents`
- Before: `/// Never call a model: only deterministic table parsing runs`
- After: `/// Parse tables only and never call a model`

### 15. Noun-pile CI step names and names that hide a condition
A step name is read in a log list, so start with a verb, and put an `if:` condition in the
name when it decides where the step runs.
- Before: `name: Accuracy and efficiency gates (offline replay)`
- After: `name: Check accuracy and efficiency against recorded model answers`
- Before: `name: Test CLI` (runs only on Windows)
- After: `name: Test CLI only (Windows)`

### 16. Something that cannot do the verb
"a table and a YAML schema that run with --offline": a schema does not run. Pick a verb that
fits every subject, or rephrase around the purpose.
- Before: `# Table and YAML schema that run with --offline`
- After: `# Sample table and YAML schema to try --offline`

Diagram captions (HTML figures rendered to PNG) count as prose too. After changing one,
re-run its render script so the image matches the source.

## Also watch for
"stay tuned", "robust", "seamless", "cutting-edge", "leverage", "in order to",
"it's worth noting that", "out of the box", "under the hood", three-item lists added for rhythm,
and bullet lists of one idea.
