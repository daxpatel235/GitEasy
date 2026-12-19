---
license: apache-2.0
language:
  - en
base_model:
  - Qwen/Qwen2.5-Coder-1.5B-Instruct
  - Qwen/Qwen2.5-Coder-0.5B-Instruct
base_model_relation: finetune
pipeline_tag: text-generation
datasets:
  - bigcode/commitpackft
tags:
  - git
  - commit-message
  - code
  - gguf
  - llama.cpp
  - qwen2.5
  - lora
  - qlora
  - distillation
  - on-device
---

# GitEasy Commit

**Small, fully local models that write one accurate commit line per changed file**, by reading the diff. They run on any modern CPU, offline, at 0.7–1.5 seconds per file. Fine-tuned from Qwen2.5-Coder for [GitEasy](https://github.com/daxpatel235/GitEasy), a beginner-friendly desktop Git client.

```text
src/api/client.ts: Retry the request once after refreshSession renews an expired token instead of throwing AuthError on 401
src/auth/session.ts: Add refreshSession that exchanges the refresh token for a new access token
```

| Model | File | Download | Speed per file\* | Best for |
|---|---|---|---|---|
| **GitEasy Commit 1.5B** | `GitEasy-Commit-1.5B-Q4_K_M.gguf` | 0.82 GiB | 1.5 s | The most accurate lines; bigger or more complex changes |
| **GitEasy Commit 0.5B** | `GitEasy-Commit-0.5B-Q4_K_M.gguf` | 0.30 GiB | 0.7 s | Near-instant lines and a small download; everyday changes, older PCs |

\* Median on a laptop CPU (AMD Ryzen 5 5600H, 6 cores), llama.cpp, no GPU.

---

## Results

Both models were tested on **200 held-out changes from 27 languages**. They come from open-source projects that no training example was taken from. Every case runs through GitEasy's real pipeline: prompt, model, cleaning, checks, retry and fallback. Each line is scored against a reference line written to the same rules as the training labels.

| | Stock Qwen2.5-Coder 1.5B | **GitEasy Commit 0.5B** | **GitEasy Commit 1.5B** |
|---|---|---|---|
| Lines accepted by the app's checks | 88.5% | **100%** | **100%** |
| Accepted on the first try | 86.0% | **100%** | **100%** |
| Names not in the change (final line) | 2.0% | 0.5% | 0.5% |
| Full-length lines (10–20 words) | 54.5% | **97.5%** | 96.5% |
| ROUGE-L against the reference | 0.242 | 0.333 | **0.354** |
| Name recall (real identifiers mentioned) | 0.416 | 0.460 | **0.505** |
| Median / p90 seconds per file (CPU) | 2.1 / 3.8 | **0.7 / 1.4** | 1.5 / 2.5 |
| Download (Q4_K_M) | 1.04 GiB | **0.30 GiB** | 0.82 GiB |

How to read these numbers:
- **ROUGE-L** measures word-sequence overlap with one reference line. Two good but differently worded lines usually score only 0.4–0.5 against each other, so 0.35 means the lines are close in substance, not word for word.
- **Name recall** is the share of the change's real functions, settings and packages that the line mentions.
- **Accepted** means the line passed GitEasy's checks: 6–24 words, not vague, not a near-copy of another file's line, and no identifier that is absent from the change and the file.

<details>
<summary>ROUGE-L by language (about 7 cases per language, so read these as indicative)</summary>

| Language | Stock 1.5B | 0.5B | 1.5B |
|---|---|---|---|
| C | 0.205 | 0.241 | 0.299 |
| C# | 0.216 | 0.295 | 0.311 |
| C++ | 0.215 | 0.296 | 0.258 |
| CSS | 0.252 | 0.374 | 0.379 |
| Dart | 0.226 | 0.266 | 0.301 |
| Dockerfile | 0.182 | 0.500 | 0.533 |
| Go | 0.199 | 0.287 | 0.315 |
| HTML | 0.224 | 0.382 | 0.437 |
| Java | 0.280 | 0.375 | 0.377 |
| JavaScript | 0.197 | 0.265 | 0.252 |
| JSON | 0.108 | 0.454 | 0.463 |
| JSX | 0.246 | 0.443 | 0.398 |
| Kotlin | 0.299 | 0.269 | 0.336 |
| Markdown | 0.232 | 0.473 | 0.480 |
| PHP | 0.166 | 0.314 | 0.326 |
| PowerShell | 0.325 | 0.288 | 0.350 |
| Python | 0.155 | 0.295 | 0.368 |
| Ruby | 0.270 | 0.268 | 0.258 |
| Rust | 0.207 | 0.309 | 0.396 |
| SCSS | 0.290 | 0.366 | 0.329 |
| Shell | 0.289 | 0.324 | 0.351 |
| SQL | 0.226 | 0.290 | 0.426 |
| Swift | 0.299 | 0.379 | 0.373 |
| TOML | 0.181 | 0.351 | 0.386 |
| TypeScript | 0.221 | 0.254 | 0.288 |
| Vue | 0.352 | 0.415 | 0.473 |
| YAML | 0.322 | 0.454 | 0.341 |

</details>

### Examples from the test set

**Python**, `extensions/ExtGameController.py` (+1 −1)
- Reference: Pass game=None to the parent constructor in ExtGameController so it always starts without an existing game
- **1.5B:** Pass game=None to the superclass constructor in ExtGameController so it can be used without a game
- **0.5B:** Pass game as None to the super call in ExtGameController so the controller is created without a game
- Stock 1.5B: Add additional modes to ExtGameController in \_\_init\_\_

**SQL**, `schema.sql` (+2)
- Reference: Add a types test table with a timestamp_no_tz column to cover timestamps without a time zone
- **1.5B:** Add a types table with a timestamp_no_tz column that stores timestamps without time zone
- **0.5B:** Add a types table with a timestamp_no_tz column that stores the timezone of each type
- Stock 1.5B: Create tables artist and types in schema.sql

**CSS**, `stylesheets/default.css` (+29)
- Reference: Add a 900px max-device-width media query that enlarges text and hides .horizon and website images on mobile
- **1.5B:** Add a media query that sets the font size to 4em on screens smaller than 900px and hides the horizon and website image
- **0.5B:** Set the default font size of the website to 4em on screens up to 900px wide
- Stock 1.5B: Restyle html

**Java**, `items/craftingItems/ItemSubCrafting.java` (+1 −1)
- Reference: Remove blueprints from the ItemSubCrafting names so the no-longer-present sub item is not registered
- **1.5B:** Remove the blueprints name from the sub crafting item so it no longer appears in its list
- **0.5B:** Remove the unused blueprints name from the crafting sub items list
- Stock 1.5B: Edit ItemSubCrafting (+1 −1)

**Where it goes wrong.** Go, `librariesio/projects.go` (+1 −1)
- Reference: Remove omitempty from the Project Name JSON tag so empty names are still serialized
- 1.5B: Remove the optional name field from Project so it is no longer sent over the wire
- 0.5B: Remove the missing comma after Name in the Project struct so the JSON output is valid

Both models misread a one-token struct-tag change. Small edits whose meaning depends on language semantics are the hardest cases.

---

## How to use

The models are trained on one exact prompt format, shown below. Use the same system prompt, and build the user message the same way: file header, optional brief, optional facts, then the compact diff. They answer with **one line**.

### With llama.cpp

```bash
llama-server -m GitEasy-Commit-1.5B-Q4_K_M.gguf -c 4096 -ngl 0 --host 127.0.0.1 --port 8080
```

```bash
curl http://127.0.0.1:8080/v1/chat/completions -H "Content-Type: application/json" -d @request.json
```

`request.json` (temperature 0.2, at most 64 tokens, stop at a newline):

```json
{
  "messages": [
    { "role": "system", "content": "<system prompt below>" },
    { "role": "user", "content": "<user message below>" }
  ],
  "temperature": 0.2,
  "max_tokens": 64,
  "stop": ["\n"]
}
```

### The prompt

**System:**

```text
You write the per-file lines of a git commit message.
For the one file you are shown, reply with exactly one line saying what changed in that file.
Rules:
- Start with an imperative verb: Add, Fix, Remove, Rename, Move, Replace, Extract, Handle, Validate, Retry, Simplify, Update.
- One full line of 10 to 20 words: what changed and where, then its effect.
- Give a reason (so…, to…, because…) only when the diff, a comment or the brief shows it. Never guess one.
- When the change touches several places, describe the main change, not a side detail.
- Name the real functions, components, settings or packages involved, spelled exactly as in the code.
- Use the file's brief to understand what the code is, but describe only what this diff changes.
- Never mention anything that is not in the file. Do not mention the file name.
- No quotes, no markdown, no trailing period.
```

**User** (a real example from the validation set):

```text
File: app/client/admin/compass/sass/publish.scss (edited, +3, CSS)
About: List of videos and custom properties
Defines: .pu-videos, .pu-detail, ul
Facts found in the diff:
- defines new: .pu-videos
Diff:
@@
 /* List of videos and custom properties */
+.pu-videos{
+    padding-bottom: 70px;
+}
```

**Model:**

```text
Add 70px of bottom padding to the pu-videos list in the publish styles
```

The parts of the user message:

| Part | What goes in it |
|---|---|
| `File:` | Path, then `new file`, `edited` or `moved from …`, the `+added −removed` counts, and the language |
| `About:` | The file's header comment or docstring. Leave the line out if there is none |
| `Defines:` | Up to 12 top-level names the file defines. Leave the line out if there are none |
| `Facts found in the diff:` | Names read from the change: `defines new`, `deletes`, `edits inside`, `new imports`, `settings`, `comment added`, and so on. Leave the section out if there are none |
| `Diff:` | Every `+` and `−` line, only the one unchanged line next to each change, hunk headers reduced to `@@ <enclosing function>`, at most 2.4 KB |

GitEasy builds exactly this, in Rust, in [`facts.rs` and `describe.rs`](https://github.com/daxpatel235/GitEasy/tree/main/src-tauri/src/local_ai). That code also cleans the answer and checks it before using it.

### With transformers and PEFT

The `adapters/` folder holds the LoRA adapters, to apply to the original Qwen models:

```python
from transformers import AutoModelForCausalLM, AutoTokenizer
from peft import PeftModel

base = "Qwen/Qwen2.5-Coder-1.5B-Instruct"
model = AutoModelForCausalLM.from_pretrained(base, dtype="auto")
model = PeftModel.from_pretrained(model, "daxpatel235/GitEasy-Commit", subfolder="adapters/1.5b")
tokenizer = AutoTokenizer.from_pretrained(base)

messages = [{"role": "system", "content": SYSTEM}, {"role": "user", "content": user_message}]
inputs = tokenizer.apply_chat_template(
    messages, add_generation_prompt=True, return_tensors="pt", return_dict=True
)
out = model.generate(**inputs, max_new_tokens=64, do_sample=False)
answer = tokenizer.decode(out[0][inputs["input_ids"].shape[1]:], skip_special_tokens=True)
print(answer.strip().split("\n")[0])
```

---

## Training

| | |
|---|---|
| Base models | Qwen2.5-Coder-1.5B-Instruct and Qwen2.5-Coder-0.5B-Instruct (Apache-2.0) |
| Changes | [CommitPackFT](https://huggingface.co/datasets/bigcode/commitpackft): single-file commits from permissively licensed projects, 27 languages, rebuilt with real `git diff` |
| Split | By repository, 90 / 5 / 5, so no test project is ever seen in training |
| Labels | 5,000 lines written by a large teacher model (Claude, by Anthropic) to [written rules](#the-prompt) (10–20 words, imperative, real names spelled exactly, nothing invented, a reason only when the change shows one, the main change first) |
| Quality gate | Every label passed GitEasy's own line checks; 43 with an identifier not present in the change were dropped |
| Data | **4,770** training examples and **187** validation examples (whole projects held out) |
| Targeting | 3,000 of the labels were picked after a first round to cover measured weak spots: C, C#, Go, TypeScript and JavaScript got 2–3× more examples, and half the new cases change several places in a file |
| Method | QLoRA: rank 16, alpha 32, dropout 0.05, on all attention and MLP projections. Learning rate 2e-4, cosine schedule, 16 examples per step, paged 8-bit AdamW. Loss on the answer only |
| Stopping | Up to 2 epochs with early stopping on validation loss. Both sizes were best at the end of epoch 1 (step 300): validation loss 1.476 (1.5B) and 1.768 (0.5B) |
| Hardware | 1.5B: NVIDIA RTX 2050 laptop GPU (4 GB), about 4 hours. 0.5B: Google Colab T4, 96 minutes |
| Export | Adapter merged in fp16, vocabulary trimmed, converted with llama.cpp b13418, quantized to Q4_K_M |

**Vocabulary trimming.** Qwen's vocabulary has 151,665 tokens, many of them for languages GitEasy never sees. The GGUF files keep **73,593**: every token in the training prompts and in a sample of real code in all 27 languages, plus every byte token and merge parent, so any text still tokenizes. Text made of kept tokens tokenizes exactly as with the original vocabulary (verified on 14,871 texts), and the kept set covers 99.5% of the tokens in the unseen test diffs. This makes the files smaller and generation faster on a CPU. The adapters in `adapters/` use the original, untrimmed vocabulary.

---

## Intended use and limitations

**Intended use:** suggesting one descriptive line per changed file in a Git client or editor, for a person to review before committing. In GitEasy, every line is checked, can be edited, and can be written again.

**Limitations**
- **Diff size.** Trained and tested on diffs up to 2.4 KB. Bigger changes are shown in part, and the line may miss what lies outside that part.
- **Language.** English only.
- **Per-file lines only.** They don't write a commit summary, Conventional Commit types or a body.
- **Meaning of tiny edits.** A one-token change whose meaning comes from language semantics, such as a struct tag or an operator, can be misread. See the Go example above.
- **Names and reasons.** Names are almost always taken from the change: 0.5% of final lines had one that wasn't, after GitEasy's checks. Reasons ("so …") are given less often than before training, but can still be inferred wrongly. Always read the line before committing.
- **Scoring.** ROUGE-L against a single reference under-rates correct lines worded differently. Treat the numbers as a comparison between models, not as absolute accuracy.

**Out of scope:** generating code, reviewing code for correctness or security, and any use where a wrong description could cause harm without a person checking it.

---

## License and attribution

- **Weights:** Apache-2.0, the same as the Qwen2.5-Coder 0.5B and 1.5B base models. Built on [Qwen2.5-Coder](https://huggingface.co/Qwen) by the Qwen team, Alibaba Cloud.
- **Training changes:** from [CommitPackFT](https://huggingface.co/datasets/bigcode/commitpackft) by BigCode, which contains code under permissive licenses.
- **Labels:** written with Claude (Anthropic) as the teacher model.
- **Engine:** [llama.cpp](https://github.com/ggml-org/llama.cpp) (MIT).

```bibtex
@misc{giteasy_commit_2026,
  title  = {GitEasy Commit: small on-device models for per-file commit messages},
  author = {Patel, Dax},
  year   = {2026},
  url    = {https://huggingface.co/daxpatel235/GitEasy-Commit}
}
```

**Version 1.0** (2026-12-19).
