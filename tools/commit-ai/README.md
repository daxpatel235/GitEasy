# GitEasy commit-line model: data, fine-tuning, accuracy test

GitEasy writes **one line per changed file** as the commit message, with a small model that runs on the user's CPU. This folder builds and measures that model.

```
CommitPackFT ──prepare_data.py──▶ cases_{train,val,test}.jsonl
                                       │
                commit_eval batches ───┤──▶ teacher/batches/*.md ──(you, in claude.ai)──▶ teacher/labels/*.jsonl
                                       │
             commit_eval train-data ───┴──▶ prompts_train.jsonl ──finetune.py──▶ adapter ──export.py──▶ model-q4_k_m.gguf
                                                                                                           │
                       commit_eval run (cases_test + labels) ──▶ results/*.jsonl ──score.py──▶ report.md ◀──┘
```

Everything that touches a prompt or a line runs GitEasy's own Rust code (`src-tauri/examples/commit_eval.rs` → `local_ai`). That way the model is trained on, and tested with, exactly what the app ships:

- the file brief
- the facts read from the diff
- the prompt
- the cleaning and the checks

## Setup (once)

```powershell
cd tools/commit-ai
py -3.12 -m venv .venv
.\.venv\Scripts\python -m pip install huggingface_hub
.\.venv\Scripts\python -m pip install torch --index-url https://download.pytorch.org/whl/cu128
.\.venv\Scripts\python -m pip install transformers peft accelerate bitsandbytes safetensors numpy sentencepiece protobuf
```

You also need Rust (for `cargo run --example commit_eval`) and GitEasy's engine in `%APPDATA%\GitEasy\local-ai\engine`. The app downloads the engine, or you can run the setup page.

Below, `eval` means:

```powershell
cargo run --manifest-path ../../src-tauri/Cargo.toml --example commit_eval --
```

## 1. Build the cases

```powershell
.\.venv\Scripts\python prepare_data.py --out work/data
```

This writes about 3,200 training cases, 160 validation cases and 320 test cases across 27 languages. The split is by repository, so no test project is ever seen in training.

The script drops the following:

- merges, reverts, version bumps and releases
- bot commits
- non-English messages
- patches larger than what GitEasy shows its model

## 2. Labels from claude.ai

Make the batch files. Each case is exactly what GitEasy's model sees, plus the author's message as a hint:

```powershell
eval batches work/data/cases_train.jsonl teacher/batches --prefix train --size 100
eval batches work/data/cases_val.jsonl   teacher/batches --prefix val   --size 100
eval batches work/data/cases_test.jsonl  teacher/batches --prefix test  --size 100
```

Then, for **each** file in `teacher/batches/`:

1. Open a **new** chat in claude.ai.
2. Paste the whole of [`teacher/PROMPT.md`](teacher/PROMPT.md) and attach the batch file (for example `train_001.md`).
3. Download the file Claude creates, `labels_train_001.jsonl`, into `teacher/labels/`.

Do the `test_*` and `val_*` batches as well. The test labels are the reference that accuracy is measured against.

A batch with a few missing or malformed lines is fine; those cases are skipped. Every line is checked again with GitEasy's own checker, so a line that is vague, too short, or names something not in the file never reaches training.

## 3. Fine-tune (NVIDIA GPU)

```powershell
eval train-data work/data/cases_train.jsonl teacher/labels work/prompts_train.jsonl
eval train-data work/data/cases_val.jsonl   teacher/labels work/prompts_val.jsonl

.\.venv\Scripts\python finetune.py --base Qwen/Qwen2.5-Coder-1.5B-Instruct --out work/adapters/coder-1.5b
.\.venv\Scripts\python finetune.py --base Qwen/Qwen2.5-Coder-0.5B-Instruct --out work/adapters/coder-0.5b
```

QLoRA, 4-bit, batch 1, sized for a 4 GB laptop GPU. Only the answer is trained; the prompt tokens are masked out.

## 4. Export: merge, trim the vocabulary, GGUF, quantize

```powershell
.\.venv\Scripts\python export.py --base Qwen/Qwen2.5-Coder-1.5B-Instruct --adapter work/adapters/coder-1.5b --out work/export/coder-1.5b --corpus work/prompts_train.jsonl work/prompts_val.jsonl
```

The vocabulary trim removes the tokens GitEasy never uses, mostly CJK text, which is about a third of Qwen's vocabulary. Before anything is written, it proves that every corpus text still tokenizes identically.

## 5. Accuracy test

```powershell
eval run work/data/cases_test.jsonl work/results/facts-only.jsonl  --labels teacher/labels --facts-only
eval run work/data/cases_test.jsonl work/results/stock-1.5b.jsonl  --labels teacher/labels --style examples
eval run work/data/cases_test.jsonl work/results/tuned-1.5b.jsonl  --labels teacher/labels --style tuned --model work/export/coder-1.5b/model-q4_k_m.gguf
eval run work/data/cases_test.jsonl work/results/tuned-0.5b.jsonl  --labels teacher/labels --style tuned --model work/export/coder-0.5b/model-q4_k_m.gguf

.\.venv\Scripts\python score.py work/results/*.jsonl --out work/report.md
```

The report compares the variants on these measures:

- **Accepted**: share of lines that passed GitEasy's checks
- **First try**: accepted with no rejected draft
- **Invented**: lines naming code that isn't in the file
- **10–20 words**: share of lines at full length
- **Grounded**: lines naming something GitEasy found in the change
- **ROUGE-L and name recall**: how close each line is to Claude's line
- **Speed**: seconds per file on this CPU

## 6. Ship it

Upload the winning `model-q4_k_m.gguf` somewhere GitEasy can download it; Hugging Face works on networks where GitHub's download server is slow. Then update `MODEL` (URL, file name, SHA-256, size) and set `MODEL_IS_TUNED = true` in `src-tauri/src/local_ai/install.rs`.
