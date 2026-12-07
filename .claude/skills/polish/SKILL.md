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

### 17. Data "goes through" or "is stored on" something
A doc that explains a pipeline slides into "X goes through Y" and "the locator is stored on
Z and shows up in W". Name the component that does the work and give it a verb.
- Before: ``Documents go through the [`oa-convert`](crates/oa-convert) crate, which is pure Rust and needs no system libraries.``
- After: ``The [`oa-convert`](crates/oa-convert) crate reads the documents. It is pure Rust and needs no system libraries.``
- Before: `The locator is stored on each provenance (...) and shows up in every output format`
- After: `Each provenance records where the fact came from (...), and every output format includes it`

### 18. A paragraph of agentless passives describing a command
"A folder is read recursively", "are skipped with a log line", "no file could be extracted",
"is capped at": every clause hides that the CLI is the one acting. Make the command the subject
once and let the rest of the paragraph follow it.
- Before: `A folder is read recursively in path order. ... Hidden files and unknown extensions are skipped with a log line, and the command fails only when no file could be extracted. A URL download is capped at 512 MB; ...`
- After: `For a folder, the CLI walks every subfolder in path order ... It skips hidden files and unknown extensions, logging each one, and the command fails only when it could not extract any file. For a URL, it downloads at most 512 MB and ...`

### 19. Insider jargon and math symbols in reader-facing prose
"sniff" (for detecting a type), "`section` = the heading", "runs anywhere Rust does" are
shorthand an engineer writes in a hurry. Use the plain word, and keep `=` for code.
- Before: `# downloads, then sniffs the format`
- After: `# downloads it, then detects the format`
- Before: ``| DOCX | `paragraph`, and `section` = the heading above it |``
- After: ``| DOCX | `paragraph`, with the heading above it as `section` |``
- Before: `so it needs no system libraries and runs anywhere Rust does.`
- After: `so it needs no system libraries and builds wherever Rust does.`

### 20. Error messages: doublets, passive tails, and one failure said two ways
"unsupported or unrecognized" says the same thing twice and still does not tell the user what
would work. "...; it was skipped" tacks a passive onto the end. Two errors for the same failure
("cannot download X" and "download of X failed") look like two different problems. Lead with
what happened, name what is accepted, and reuse the wording that already exists.
- Before: `unsupported or unrecognized document format`
- After: `not a PDF, DOCX, PPTX, XLSX, EPUB or EML file`
- Before: `page {n} has no extractable text and no decodable image; it was skipped`
- After: `page {n} skipped: no text and no image that could be decoded` (matches `slide {n} skipped: ...`)
- Before: `download of {url} failed: {e}`
- After: `cannot download {url}: {e}` (the other download errors already say this)
- Before: `no file in {dir} could be extracted (2 failed, 1 skipped)`
- After: `could not extract any file in {dir} (2 failed, 1 skipped)`

### 21. Sweeping claims in feature labels
A highlight title like "**One endpoint, every common format**" promises more than the row lists.
Name what the row actually covers.
- Before: `| **One endpoint, every common format** | Upload text, PDF, Word, ... |`
- After: `| **One endpoint for documents and media** | Upload text, PDF, Word, ... |`

### 22. A sentence fragment that is only a list
"...plus where it came from. A PDF page number, a DOCX paragraph, a PPTX slide." leaves the
examples hanging with no verb. Attach them to the sentence they explain.
- Before: `text (or a page image) plus where it came from. A PDF page number, a DOCX paragraph, a PPTX slide, ...`
- After: `text (or a page image) plus where it came from, such as a PDF page number, a DOCX paragraph, a PPTX slide, ...`

### 23. One thing named two ways in the same entry
"OGG audio ... detects Ogg files" makes the reader wonder whether OGG and Ogg differ. Pick one
spelling per text (the container is "Ogg"; uppercase only in an extension list) and keep it.
- Before: `OGG audio was rejected as a corrupted header. The engine now detects Ogg files ...`
- After: `Ogg audio failed with a corrupted-header error. The engine now detects Ogg files ...`

### 24. Changelog fixes that switch to the passive after the problem
A Fixed entry states the old failure, then drifts into "X is decoded, as is Y" or "it is now
read as". Name the component once ("The engine now ...") and give each change its own verb.
- Before: `UTF-16 with a byte-order mark is decoded, as is legacy text such as CP949 ..., picked from the charset ...`
- After: `The engine now decodes UTF-16 with a byte-order mark and legacy text such as CP949 .... It uses the charset ...`
- Before: `It is now read as Markdown text, and its tables are parsed offline like Markdown tables.`
- After: `The engine now converts it to Markdown text and parses its tables offline like Markdown tables.`

### 25. Manner adverbs that stand in for a condition
"reads the file cleanly", "handles it gracefully", "works correctly" sound precise but hide the
test. Say what has to be true.
- Before: `the first encoding that reads the whole file cleanly`
- After: `the first encoding that reads the whole file without an invalid byte`

### 26. Extra sentences crammed into a table cell
A cell that lists formats and then adds "UTF-8, UTF-16 and legacy encodings such as ..." as a
verbless second sentence reads like notes. Join the fragment to the list, and repeat the noun
instead of "ones".
- Before: `| Text | TXT, ..., HTML, XHTML. UTF-8, UTF-16 and legacy encodings such as CP949 and Shift_JIS. HTML tables parse like Markdown ones. |`
- After: `| Text | TXT, ..., HTML, XHTML, in UTF-8, UTF-16 or a legacy encoding such as CP949 or Shift_JIS. HTML tables parse like Markdown tables. |`

The next patterns come from open-source guides (see Sources) rather than from this repo, so the
examples are written in its style.

### 27. "serves as", "acts as", "stands as" instead of "is"
Wikipedia's "Signs of AI writing" calls this copula avoidance: models dodge a plain "is" or
"has" with a grander verb. Use "is", "has", or the verb that says what it does.
- Before: `The oa-convert crate serves as the document layer and boasts a pure-Rust PDF reader.`
- After: `The oa-convert crate is the document layer and has a pure-Rust PDF reader.`

### 28. "Not just X, it's Y" and "not only ... but also"
A negative parallelism sets up a contrast nobody raised. State the positive claim.
- Before: `It's not just a parser, it's a full ontology engine.`
- After: `It parses the input and builds an ontology from it.`
- Before: `It not only reads HWP but also keeps paragraph locators.`
- After: `It reads HWP and keeps paragraph locators.`

### 29. A trailing "-ing" clause that comments on the sentence
", ensuring ...", ", highlighting ...", ", making it ideal for ..." tacks an opinion or a vague
benefit onto a fact. Drop it, or say the concrete result in its own clause.
- Before: `Every extension runs on a real sample, ensuring robust and reliable format support.`
- After: `Every extension runs on a real sample, so a format with no sample fails the test.`

### 30. "There is" / "there are" openers
write-good flags these: the sentence spends its start on nothing. Make the real subject lead.
- Before: `There are five legacy encodings that the engine tries in order.`
- After: `The engine tries five legacy encodings in order.`

### 31. Weasel quantifiers and "simply", "just", "easily"
"various formats", "many options", "a number of fixes" (write-good's weasel words) hide a count
you usually know. "Simply run", "just add", "easily" (the Google developer style guide's words
to avoid) tell a stuck reader the task should have been easy. Give the number or the list, and
drop the minimizer.
- Before: `It supports various audio formats; simply pass the file.`
- After: `It reads WAV, MP3, M4A, Ogg, Opus and FLAC; pass the file.`

When you change an error or log string, grep the tests for the old wording and update them
in the same commit.

Diagram captions (HTML figures rendered to PNG) count as prose too. After changing one,
re-run its render script so the image matches the source.

## Also watch for
"stay tuned", "robust", "seamless", "cutting-edge", "leverage", "in order to",
"it's worth noting that", "out of the box", "under the hood", three-item lists added for rhythm,
bullet lists of one idea, em dashes where a comma, colon or period would do, and "delve",
"testament", "pivotal", "crucial", "vibrant", which Wikipedia lists as words models overuse.

## Sources
Patterns 1 to 26 come from reviewing this repo's merged text. Patterns 27 to 31 and the last
words above come from these open-source guides; check them again for new patterns:
- Wikipedia, "Wikipedia:Signs of AI writing" (WikiProject AI Cleanup)
- write-good, https://github.com/btford/write-good (passive, "there is", weasel words, adverbs)
- Google developer documentation style guide, https://developers.google.com/style (word list: "easy", "simply", "just")
