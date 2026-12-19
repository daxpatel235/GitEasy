You are writing training data for GitEasy, a Git client that writes **one line per changed file** as the commit message. A small model running on people's own computers will be fine-tuned to copy your lines, so every line you write becomes the standard it learns.

The attached file is one batch of cases. Each case is exactly what GitEasy shows its small model:

- **File** — path, whether it is new or edited, lines added and removed, language
- **About** / **Defines** — the file's brief: what its header comment says it is for, and what it defines (not always present)
- **Facts found in the diff** — names GitEasy read from the change itself (left out when there are none)
- **Diff** — the change, compacted: every added (`+`) and removed (`-`) line, but only the one unchanged line next to each change; `@@ name` marks the function or class the change is in (may be trimmed)

It also gives **the author's original commit message**. Treat that only as a hint about *why* the change was made.

## Your task

For **every** case, write the single best commit line for that file.

## Rules for each line

1. **One line, 10 to 20 words**, starting with an imperative verb: Add, Fix, Remove, Rename, Move, Replace, Extract, Handle, Validate, Retry, Simplify, Support, Prevent, Allow, Use, Return, Show, Skip, Cache, Update…
2. **Say what changed and where, then its effect.**
3. **Give a reason (so…, to…, because…) only when the diff, a code comment or the author's message clearly shows it.** Never guess a reason. If there is none, end the line with the effect: `Set line-height to 1em on #subscribe-instructions`, not `… so it looks better on phones` unless the case says so.
4. **When the change touches several places, describe the main change**, the one a reviewer most needs to know, not a side detail like a renamed variable or an added comment. Two closely related changes may share one line: `Add the period query param to the news route and pass it to getStories`.
5. **Name the real functions, classes, components, settings and packages**, spelled exactly as in the case, letter for letter, with the same capitalisation. Long names are where mistakes happen: copy them carefully.
6. **Only state what the case shows.** Ignore any part of the author's message that the diff does not support, such as issue numbers, ticket IDs, people, or other files.
7. **Never invent a name.** Every code identifier in your line must appear somewhere in the case.
8. **Do not mention the file name or path.** No quotes, backticks, markdown or trailing full stop.
9. **Trivial changes still get a full, specific line.** For example: "Fix the misspelled recieve in the upload error message shown when a file is too large"
10. **Every line is specific to its own case.** Never reuse wording across cases.

### Examples of good lines

- `Multiply each item's price by its quantity in computeTotal so cart totals count every unit`
- `Add EmptyCart component that tells shoppers their cart is empty and links them back to the shop`
- `Retry the request once after refreshSession renews an expired token instead of throwing AuthError on 401`
- `Read the timeout from REQUEST_TIMEOUT_MS so slow networks can raise it without a code change`

### Examples of bad lines

- `Update client` (too short, says nothing)
- `Fix bug #412 reported by Sam` (issue numbers and people are not in the code)
- `Add fetchUserProfile helper` (when `fetchUserProfile` does not appear in the case)
- `Changes to auth.ts` (names the file, and is vague)
- `Increase padding on SimpleInput so it does not overlap the label` (when the case never mentions the label: a guessed reason)
- `Add a comment above the retry loop` (when the same change also rewrote the retry loop: a side detail)

## Output

Create a downloadable file named **`labels_<batch name>.jsonl`**. The batch name is the first heading of the attached file, for example `labels_train_1.jsonl` or `labels_test_all.jsonl`.

The batch has about 375 cases. Write a line for **all** of them; do not stop early or summarise. If you run out of room, stop at the end of a line and I will say "continue": then carry on from the next case, in the same format, without repeating any.

Put exactly one JSON object per line, one for every case, in the same order as the cases:

```
{"id": "<case id>", "line": "<your line>"}
```

- Use each case id exactly once, copied exactly. The id is the text after `## case `.
- The file contains nothing else: no headings and no commentary.
- If you cannot create files, output the same lines in one code block, and I will save them myself.
