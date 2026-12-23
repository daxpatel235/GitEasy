# GitEasy: how the software is built

This document is a record of how GitEasy works: its architecture, every feature, the files that matter, the tech stack, and the full story of the on-device commit-message model, including how it was fine-tuned, on what data, when, and with what results.

It is a living document. **Every new feature, important file or fine-tuning round is added here as it lands.** The development timeline at the end records when each step happened.

> Last updated: 2026-12-19, during fine-tuning round 2.

---

## Contents

1. [What GitEasy is](#1-what-giteasy-is)
2. [Tech stack](#2-tech-stack)
3. [Architecture](#3-architecture)
4. [Repository map: the files that matter](#4-repository-map-the-files-that-matter)
5. [Features and how each one works](#5-features-and-how-each-one-works)
6. [Security and privacy by design](#6-security-and-privacy-by-design)
7. [Auto commit messages: the on-device engine](#7-auto-commit-messages-the-on-device-engine)
8. [Fine-tuning the model](#8-fine-tuning-the-model)
9. [Building, testing and releasing](#9-building-testing-and-releasing)
10. [Development timeline](#10-development-timeline)
11. [What is left](#11-what-is-left)
12. [Keeping this document current](#12-keeping-this-document-current)

---

## 1. What GitEasy is

GitEasy is a desktop Git client for Windows, macOS and Linux. It is built for people who have not learned Git yet, and it stays fast for people who have.

Most beginner Git tools hide Git behind invented words such as "sync", "save to cloud" and "backup". GitEasy does the opposite. It uses Git's real vocabulary (commit, push, pull, branch, merge, rebase, upstream, remote) and explains every term wherever it appears, including the exact command it runs. What a user learns in GitEasy transfers to the terminal, to their team and to every tutorial.

Three principles run through the code:

- **Git stays the source of truth.** GitEasy runs the real `git` and `gh` command-line tools. It does not reimplement Git, and it never caches repository state that could disagree with `git status`.
- **Local first.** Every local operation works offline. Only GitHub features and the one-time model download use the network.
- **Accuracy over cleverness.** For example, the commit-message model may only name things that really appear in the change, and its lines are checked before the user sees them.

---

## 2. Tech stack

| Layer | Technology | Why |
|---|---|---|
| Desktop shell | **Tauri 2** (Rust) | Small native app with a system webview; far lighter than Electron. The JS packages (`@tauri-apps/api` 2.13, `plugin-dialog` 2.9, `plugin-updater` 2.14, `plugin-process` 2.4) must match the Rust crates' minor versions, or `tauri build` refuses to start. |
| Backend language | **Rust** (edition 2021) | Safe process handling, speed, a single binary |
| Interface | **React 18 + TypeScript 5.7** | Typed UI; every Rust data type is mirrored by a TypeScript interface |
| Build tool | **Vite 6** | Fast dev server and production build |
| Styling | **Tailwind CSS 3.4** + CSS variables | 14 theme palettes × light/dark from one token set |
| App data | **SQLite** via `rusqlite` (bundled) | Project list and preferences only; nothing to install |
| File watching | `notify` 6 | Native OS events (ReadDirectoryChangesW / FSEvents / inotify), no polling |
| HTTP | `ureq` 2 with rustls | Model download and talking to the local engine; no OpenSSL |
| Integrity | `sha2` | SHA-256 check of the downloaded model and engine before they run |
| Git | the user's own **`git`** CLI | Real Git behaviour, never a reimplementation |
| GitHub | the official **`gh`** CLI | Sign-in in the real browser; the token stays in the OS keychain |
| Updates | `tauri-plugin-updater` | Signed in-place updates; unsigned updates are refused |
| On-device AI engine | **llama.cpp** `llama-server`, build b13418, CPU | Runs a quantized model on any modern CPU |
| On-device models | **GitEasy Commit 1.5B and 0.5B**: Qwen2.5-Coder fine-tuned, GGUF Q4_K_M, downloaded from the GitHub pre-release `models-v1`, with `huggingface.co/daxpatel235/GitEasy-Commit` as the fallback | Two small code models, fine-tuned for one task; the user picks one or both |
| Fine-tuning | Python 3.12, PyTorch 2.11 (CUDA 12.8), transformers 5.27, PEFT 0.22, bitsandbytes 0.51 | QLoRA on a 4 GB laptop GPU |
| Installer | NSIS (Windows, with custom hooks), MSI, DMG, AppImage/deb/rpm | Native installers per platform |
| CI / releases | GitHub Actions | Builds and signs all four platforms |

---

## 3. Architecture

```
┌──────────────────────────────── GitEasy window (system webview) ────────────────────────────────┐
│  React + TypeScript                                                                              │
│  views/ (screens) · components/ (dialogs, lists) · hooks/ (state) · theme/                       │
│                    │                                                                             │
│                    ▼                                                                             │
│  services/  ── one interface (GitService, GitHubService), two implementations:                   │
│     • tauri*Service  → the real app (Tauri IPC)                                                  │
│     • fixtures       → a browser-only mock, so the UI can be built without Rust                  │
└────────────────────┬─────────────────────────────────────────────────────────────────────────────┘
                     │ Tauri IPC: about 100 named commands; streaming over tauri::ipc::Channel
┌────────────────────▼──────────────────────── Rust backend (src-tauri) ──────────────────────────┐
│ commands.rs ── typed entry points; no "run any command" command exists                          │
│   ├── git/       status, commits, branches, remote, history, stash, tags, conflicts, repo        │
│   ├── github/    auth, pulls, issues, releases, runs (Actions), contribute                      │
│   ├── local_ai/  facts → describe → server (engine) · install (download, verify)                 │
│   ├── store.rs   SQLite: project list, preferences                                              │
│   ├── watcher.rs native file events, debounced                                                  │
│   └── exec.rs    the ONLY place a process starts: git or gh, argument vectors, no shell          │
└───────┬───────────────────────┬───────────────────────────────┬─────────────────────────────────┘
        ▼                       ▼                               ▼
     git CLI                 gh CLI                    llama-server (127.0.0.1 only)
  (your repository)    (GitHub, token in keychain)    + fine-tuned model (CPU, offline)
```

**How a typical action flows** (for example, clicking Commit):

1. A React component calls a method on `gitService`.
2. `tauriGitService` invokes a named Tauri command with typed arguments.
3. `commands.rs` validates the repository path and calls the right module.
4. The module builds an argument vector and asks `exec.rs` to run `git`. No shell is involved, so a branch name with a `;` in it is just an odd branch name.
5. The result is returned as a struct from `models.rs`, serialised as camelCase, which matches the TypeScript interface exactly.
6. For long jobs such as writing commit lines, the backend streams events over a `Channel`, and the UI updates as each piece arrives.

---

## 4. Repository map: the files that matter

### Backend: `src-tauri/`

| File | What it does |
|---|---|
| `src/main.rs` | Entry point. Also handles `--download-model <status-file> [model ids…]`, the headless mode the Windows installer uses to download the models ticked on its page. |
| `src/lib.rs` | Builds the Tauri app and registers every command. Stops the engine when the window is minimised while idle, and on exit. |
| `src/commands.rs` | Every command the UI can call. The boundary between the webview and the system. |
| `src/exec.rs` | Safe process execution: only `git` and `gh`, argument vectors, no shell, no console window on Windows. |
| `src/error.rs` | One error type, with messages written for people who don't know Git, and a `kind` the UI can react to. |
| `src/models.rs` | Every data type sent to the UI, mirroring `src/types/*.ts` field for field. |
| `src/store.rs` | SQLite for app data only: project list and behaviour toggles. No credentials, no Git state. |
| `src/watcher.rs` | Native file-system watching, debounced, plus a slow heartbeat that re-reads Git refs. |
| `src/git/status.rs` | Working tree status (`--porcelain=v2`), diffs, staging, discarding. |
| `src/git/commits.rs` | Committing, amending, reverting, cherry-picking. |
| `src/git/branches.rs` | Create, switch, rename, merge, delete, counting unpushed work first. |
| `src/git/remote.rs` | Remotes, fetch, pull (merge or rebase), push, ahead/behind. |
| `src/git/conflicts.rs` | Conflicts, read from Git's index stages (ancestor / ours / theirs), not from parsing `<<<<<<<` markers. |
| `src/git/history.rs`, `stash.rs`, `tags.rs`, `repo.rs` | History, the "Shelf" (stash), tags, and opening, cloning and initialising repositories. |
| `src/github/*.rs` | Sign-in through `gh auth login --web`, pull requests, issues, releases, Actions runs. |
| `src/github/contribute.rs` | Downloaded folders and sending changes: guesses which GitHub project a ZIP download came from, links the folder to it without touching a file, and sends a branch as a pull request, through a fork when the account cannot push. |
| `src/ai.rs` | An older, optional cloud helper. It only works if an `ANTHROPIC_API_KEY` is set in the environment, and it is used for optional explanations. Commit messages no longer use it. |
| **`src/local_ai/facts.rs`** | Reads a diff for facts that are certainly true: functions added, removed or changed, imports, dependencies, settings, headings, tests, comments, the file's brief, and the compact diff the model is shown. |
| **`src/local_ai/describe.rs`** | Writes one line per file: builds the prompt, streams the model's answer, cleans it, corrects misspelt names, checks it, retries or falls back. |
| **`src/local_ai/server.rs`** | Runs `llama-server` hidden, at low priority, bound to 127.0.0.1. Starts it on Generate and stops it when idle (the chosen time), when the window is minimised (`stop_if_idle`) and on exit. Streams chat over HTTP. |
| `examples/engine_lifecycle.rs` | Checks the engine's lifecycle against the installed model: not running until asked, stops by itself after the idle time, stops when minimised while idle, keeps running while in use. |
| **`src/local_ai/install.rs`** | The two models (`MODELS`: id, name, use case, memory, pinned GitHub URL and Hugging Face fallback, size, SHA-256) and the engine. Which model is in use (the `active-model` file), resumable download of one or several models (parallel byte ranges for large files, a source that fails part-way continued on the next), SHA-256 check, removing one model, the idle-time setting, and the status protocol the installer page reads. After a download it deletes model files that are no longer offered, such as the old stock model. |
| `installer/hooks.nsh` | The Windows setup's *Auto commit messages* page: a tick-box for each model with its size and use case (a model already downloaded is greyed out), the setup's green progress bar, Retry, Download later, and an uninstall prompt to delete the models. |
| `installer/installer.nsi` | GitEasy's copy of Tauri 2.11.4's own installer template, with one added block that shows the model page between the Install and Finish pages. Tauri's template calls only the pre/post install and uninstall hooks, so without this copy the page is compiled in but never shown. **When Tauri is upgraded**, take its new template and add the block marked `GITEASY` again. |
| `examples/model_download.rs` | Checks the two-model download against a local copy of the release files: download one, add the other without switching, switch, remove the one in use (it falls back to the other), remove the last (the engine goes too). The address is overridden with `GITEASY_MODEL_URL_BASE`, honoured in debug builds only. |
| `examples/commit_eval.rs` | The accuracy test and data builder. It writes the batch files for labelling, turns labels into training data, and runs the 200-case benchmark through the app's own code. |
| `tauri.conf.json` | Window, security policy, updater endpoint and public key, installer settings. |

### Frontend: `src/`

| File | What it does |
|---|---|
| `App.tsx` | The app shell: current repository, screens, shortcuts, commit and push flows, and the dialogs they open. |
| `services/index.ts` | Picks the real Tauri services or the browser fixtures. |
| `services/tauriGitService.ts`, `tauriGitHubService.ts` | The real implementations, calling Tauri commands. |
| `services/gitService.ts`, `githubService.ts` | The interfaces, and the fixture (mock) implementations for browser-only development. |
| `types/git.ts`, `types/github.ts` | Shared data types, matching `models.rs`. |
| **`components/CommitModal.tsx`** | The commit dialog: per-file lines streaming in, Edit and Write-again on each, a model setup card, engine status, and a preview of the message. |
| `components/ConflictModal.tsx` | The conflict resolver: both sides, labelled by author, a button per side. |
| `components/PushModal.tsx` | Shows exactly what is about to become public before a push. |
| `components/RepoConnectedModal.tsx` | The *Git is connected* dialog: what was found, and which branch to work on. |
| `components/ConnectDownloadModal.tsx` | Shown when a chosen folder is not a Git project: the guessed GitHub projects to pick from, a box for a pasted link, and *Start a new project instead*. |
| `components/ContributeModal.tsx` | *Send my changes*: says whether the commits go straight to the project or through a fork, warns about uncommitted files, asks for a branch name, title and description, then links to the pull request. |
| `components/CommandPalette.tsx` | Ctrl + K; every entry says in plain English what it does. |
| `components/settings/InfoSections.tsx` | Settings, including the *Commit messages* section: the on/off switch, *Generate as soon as the commit dialog opens*, the model list and the idle-time timeline. |
| **`components/ModelList.tsx`** | One list of both models, used in Settings and in the commit dialog's model picker: name, use case in smaller text, download size and memory, *In use* badge, and Download (with progress and Pause), Use or Remove. |
| `components/Sidebar.tsx` | The navigation. Its width can be dragged between 188 and 340 px (double-click the edge to reset; arrow keys work too) and is remembered; text and icons scale with the width through CSS variables. |
| `hooks/useLocalAi.ts` | A shared store for the model's status and download progress. |
| `hooks/useRepositoryWatcher.ts`, `useAppUpdate.ts`, `useSessionRestore.ts` | Live repository refresh, in-app updates, and reopening the last session. |
| `views/*.tsx` | The screens: Home, Changes, History, Branches, Shelf, Sync, Pull requests, Issues, Checks, Releases, Learn, Settings, Connect, onboarding. |
| `copy/terms.ts` | The glossary: every Git term with its plain-English line and full definition. |
| `theme/palettes.ts`, `ThemeProvider.tsx` | 14 palettes × light/dark, accent colours, font pairings. |

### Fine-tuning tools: `tools/commit-ai/`

| File | What it does |
|---|---|
| `prepare_data.py` | Downloads CommitPackFT, cleans it, builds real `git diff` patches, and splits by project into train / validation / test. |
| `more_data.py` | Picks the round-2 extra cases aimed at the model's weak spots: weak languages and changes in several places. |
| `teacher/PROMPT.md` | The labelling instructions pasted into claude.ai. |
| `teacher/batches/*.md` | The case files uploaded to claude.ai (`test_all`, `train_1..10`, `more_1..8`). |
| `teacher/labels/*.jsonl` | The lines Claude wrote: one `{"id","line"}` per case. |
| `finetune.py` | QLoRA fine-tuning on the GPU, with early stopping and resume from checkpoint. |
| `export.py` | Merges the adapter, trims the vocabulary, converts to GGUF, quantizes to Q4_K_M, and prints size and SHA-256. |
| `score.py` | Turns test results into the benchmark report. |
| `pipeline.ps1` | The whole round, unattended: checks, data, train, export, test and report, for each model size. |
| `release/README.md`, `release/upload.py` | The Hugging Face release, `daxpatel235/GitEasy-Commit`: the model card (results, per-language table, examples including a failure, exact prompt format, llama.cpp and transformers usage, training details, limitations, licence) and the upload. The upload verifies both GGUFs against their benchmarked SHA-256 and publishes the files, adapters and card in one commit, private by default. |
| `colab/import_adapter.ps1` | Picks up `adapter-<size>.zip` from Downloads or `colab/`, unpacks it, then runs the pipeline's export, benchmark and report for that size. |
| `colab/train_on_colab.ipynb`, `colab/colab_bundle.zip` | Training on Google Colab's T4 GPU (16 GB), several times faster than the laptop. The bundle holds `finetune.py` and the training data. Fast mode on a 16 GB T4: `--batch 2 --accumulate 8 --no-4bit` for the 0.5B (`--batch 1 --accumulate 16 --no-4bit` for the 1.5B), the same 16 examples per step. Batch 4 without recompute ran out of memory: the 151k-word output layer dominates memory. The notebook's training cell now steps down to smaller settings by itself if memory runs short. Every cell was tested end to end on the PC, with Colab's upload and download simulated and the T4's fp16 forced (`--fp16`), before it was handed over. The adapter comes back to the PC for export and the benchmark. |

---

## 5. Features and how each one works

### On your computer

- **Changes.** Every edited, added, deleted and renamed file. Tick boxes stage files, so one commit holds one idea. Read the changed lines in place, or discard one file. *Files:* `git/status.rs`, `views/ChangesView.tsx`, `components/FileList.tsx`.
- **Commit.** Pressing Commit (or Ctrl + Enter) opens a dialog at once, with a line for every file taken from the diff, biggest change first. **Generate** starts the local model and streams a fuller line into each row; after that the button reads **Generate again**. Each line has **Edit** and **Write again**. *Settings → Commit messages → Generate as soon as the commit dialog opens* (off by default) generates without the click. The message is stored the way GitHub shows it, as `path: description` per file. *Files:* `components/CommitModal.tsx`, `local_ai/*`; details in [section 7](#7-auto-commit-messages-the-on-device-engine).
- **History.** Searchable, filterable commit list. Revert a commit, copy one onto your branch, or open it on GitHub. *Files:* `git/history.rs`, `views/HistoryView.tsx`.
- **Branches.** Create, switch, rename, merge, delete. Before deleting, GitEasy counts the unpushed commits and says exactly what would be lost. *Files:* `git/branches.rs`, `views/BranchesView.tsx`.
- **Shelf.** Git's stash, named after what it does: put work aside and bring it back later. *Files:* `git/stash.rs`, `views/ShelfView.tsx`.
- **Conflict resolver.** Both versions side by side, read from Git's index stages, with one button per side. *Files:* `git/conflicts.rs`, `components/ConflictModal.tsx`.
- **Guard rails, which can be switched off.** Warnings before committing to the main branch, before committing very large files, and before committing anything that looks like a password.

### On GitHub

- **Sync.** Ahead/behind at a glance; pull by merge or rebase, push, fetch, several remotes. **Sync fork** pulls the original project's new work into your copy.
- **Downloaded folders.** A project downloaded from GitHub as a ZIP has the files but no Git history. Choosing such a folder opens *Connect this folder to GitHub* instead of an error. GitEasy guesses the project from GitHub links in the README and package files (matched against the folder name, such as `GitEasy-1.1.0` → `daxpatel235/GitEasy`, version 1.1.0) and from the signed-in account's own projects; the person confirms or pastes a link. It then runs `git init`, adds the project as `origin`, fetches it, and compares the folder's files (`git write-tree`) with every tag, every branch and up to 400 recent commits to find the version with the fewest differences. `git reset --mixed` points the branch there, so no file in the folder is changed: whatever differs shows up in Changes as the person's own edits. The only files written are ones GitHub leaves out of every ZIP (marked `export-ignore` in `.gitattributes`, such as tests); they are put back so they don't look like deletions. Up to 150 newest tags and 50 branches are compared. If anything fails, the new `.git` folder is removed and the folder is as it was. *Files:* `github/contribute.rs`, `components/ConnectDownloadModal.tsx`.
- **Send my changes** (Sync screen and Ctrl + K). Sends the current branch's commits to the project as a pull request. If the account can push to the project, the branch goes there. If not, GitEasy makes the account's fork (`origin` becomes the fork and the original becomes `upstream`, as *Sync fork* expects), pushes there and opens the pull request against the original. On the main branch, the commits first move to a new branch, and the main branch goes back to the project's own version. Uncommitted files are not sent; the dialog says so. *Files:* `github/contribute.rs`, `components/ContributeModal.tsx`.
- **Pull requests, Issues, Checks** (Actions runs, with re-run) and **Releases** (tags, with a semver-aware suggestion for the next version).
- **Sign-in** opens GitHub in the real browser through the official `gh` CLI. GitEasy never sees a password or a token.

### Throughout

- **Ctrl + K command palette**, Learn Git (glossary, diagram, habits), keyboard shortcuts for every main action.
- **Resizable sidebar** whose text and icons grow and shrink with its width. The whole interface is drawn 7% larger than the browser default (`zoom` on `html` in `styles.css`), with larger tick boxes and bold green/red line counts in the file lists.
- **Themes:** 14 palettes (including faithful ports of Nord, Catppuccin, Dracula, Gruvbox, Tokyo Night and Solarized) × light/dark, 12 accent presets plus a free colour picker with a readability warning, and 7 font pairings.
- **In-place signed updates**, and session restore.

---

## 6. Security and privacy by design

- **Only two programs can ever be started by the Git features: `git` and `gh`** (`exec.rs`). Arguments go to the OS as a vector, never through a shell, so there is no injection surface. The UI cannot ask for an arbitrary command, because no such command exists. The local AI engine is started separately by `local_ai/server.rs`, from a pinned and SHA-256-verified download.
- **No credentials stored.** GitHub tokens live in the OS keychain, owned by `gh`. SQLite holds only the project list and preferences.
- **The model runs offline.** The engine listens only on 127.0.0.1, on a free port. Code never leaves the machine for commit messages.
- **Verified downloads.** The model and the engine are pinned by URL, size and SHA-256. A file that doesn't match is never run.
- **Signed updates.** The updater refuses any release whose signature does not verify against the public key in `tauri.conf.json`.
- **No telemetry**, no analytics.
- **No console windows.** Every process starts with `CREATE_NO_WINDOW` on Windows, and the engine also runs at below-normal priority so it never slows the user's work.

---

## 7. Auto commit messages: the on-device engine

### What the user sees

They tick files and press Commit. A dialog opens, and one line per file streams in, biggest change first:

```
src/api/client.ts: Retry the request once after refreshSession renews an expired token instead of throwing AuthError on 401
src/auth/session.ts: Add refreshSession that exchanges the refresh token for a new access token
```

Every line can be edited or written again before committing.

### How a line is written

```
diff + whole file ─► facts.rs ─► describe.rs prompt ─► llama-server (fine-tuned model) ─► clean ─► correct names ─► check ─► line
                        │                                                                                 │ fails
                        └──────────────────────────────── facts-only sentence ◄──────── retry once ◄─────┘
```

1. **Facts** (`facts.rs`). Each file's diff is read for what is certainly true: functions and classes defined, deleted or edited; imports added or removed; dependency and version changes; settings keys; document headings; test names; and comments the change added (often the reason for it).
2. **The file's brief.** From the whole file: its header comment or docstring (*About*) and the top-level names it defines (*Defines*). This gives the model context a diff alone lacks.
3. **The compact diff.** Every added and removed line, with only one unchanged line on each side of a change, and hunk headers without line numbers (`@@ fn parse_config(...)`). It is limited to 2.4 KB. This made prompts 21% shorter and lets changes spread over several places fit whole.
4. **The model writes one line** of 10 to 20 words, at temperature 0.2, streamed to the dialog token by token.
5. **Cleaning.** It strips an echoed file name, quotes and bullets, and turns "Added" or "Adds" into "Add".
6. **Name correction.** A name that is not in the change but is within a few letters of exactly one real name gets that name's real spelling (`is_ee_inf` → `is_ieee_inf`).
7. **Checks.** The line is rejected and written again once, with a hint, if it is:
   - too short (under 6 words) or too long (over 24);
   - vague ("update code");
   - naming an identifier that appears nowhere in the change or the file;
   - nearly the same as another file's line.

   A line that only fails the "not grounded" check, meaning it shares no keyword with the facts, is kept. The accuracy test showed retrying for that alone made lines worse 25 times out of 30.
8. **Fallback.** If both attempts fail, the line is built from the facts alone. Lockfiles, images, deletions, pure renames and manifests skip the model, because their facts already tell the whole story.

### The engine (`server.rs`)

- `llama-server -m model.gguf --host 127.0.0.1 --port <free> -c 4096 -np 1 -ngl 0 -tb <all threads>`
- **Prompt reading uses every hardware thread** (`-tb`), while writing uses the physical cores. That measured 9–12% faster per file.
- **Never starts with GitEasy.** It starts when the person clicks **Generate**, or **Write again** on one line.
  - **Ready in:** 0.6 s (0.5B), 1.4 s (1.5B), 2.1 s (stock model).
  - **Memory while running:** about 430 MB (0.5B), 1.6 GB (1.5B), 1.7 GB (stock).
- **Stops to give the memory back:**
  - after it has been idle for the time chosen in **Settings → Commit messages**, on a timeline of 15 s, 30 s (default), 1, 2, 5 or 10 min, or Never. The idle timer checks every 2 s;
  - when GitEasy is minimised and nothing is being written (a `WindowEvent::Resized` with `is_minimized`);
  - when GitEasy quits.

  `examples/engine_lifecycle.rs` checks each of these against the real engine.
- Hidden (`CREATE_NO_WINDOW`), below-normal priority, stderr written to `engine.log`.

### Download and setup (`install.rs`, `installer/hooks.nsh`)

- **Two models are offered**, and the person can have either or both:

  | Model | Use case | Download | Memory while running | Per file |
  |---|---|---|---|---|
  | GitEasy Commit 1.5B (default) | Most accurate; bigger or more complex changes | 843 MB | about 1.6 GB | about 1.5 s |
  | GitEasy Commit 0.5B | Fastest and smallest; everyday changes, older PCs | 305 MB | about 430 MB | about 0.7 s |

- **The models are not in the installer.** Each downloads once, resumable, and is checked against a pinned SHA-256 before it is ever run. The engine (18–28 MB depending on the platform) comes with the first model. The app and the installer page share this one downloader.
- **Where the models come from.** First the GitHub pre-release [`models-v1`](https://github.com/daxpatel235/GitEasy/releases/tag/models-v1) of this repository, then, if that fails, the Hugging Face repository `daxpatel235/GitEasy-Commit`, which holds the same files. A download that fails part-way on GitHub continues from the same byte on Hugging Face. `models-v1` is a pre-release so it never becomes *Latest*, which the updater reads.
- **Why it is fast.** Hugging Face's CDN caps each connection (measured 0.06–0.15 MB/s from India on a 100 Mbps line), so files of 64 MB or more come down as 2 MB byte ranges over 16 connections, appended to the `.part` file strictly in order so it is always a resumable prefix. A connection with nothing left to do fetches the oldest chunk still coming again, after 3 s, so one throttled connection cannot hold up the rest. Connections are kept for reuse (ureq keeps one per host by default), and each host's addresses are probed together and the reachable ones tried first: one of GitHub's release-asset addresses is unreachable from some ISPs and cost 10 s per connection. Measured for a new user on a 11–18 MB/s line: 0.5B 31 s, 1.5B 1.6 min from GitHub.
- **One model is in use at a time**, stored in `local-ai/active-model`. If it is missing, the first downloaded model is used. Downloading a second model doesn't switch to it; switching stops the engine so the next Generate loads the new one. Removing the model in use falls back to the other; removing the last one also removes the engine.
- **The Windows setup has an *Auto commit messages* page:**
  - a tick-box for each model, with its size and a line on its use case (1.5B ticked by default); a model already downloaded is greyed out, and the page is skipped when both are;
  - the setup's own green progress bar, **Retry** and **Download later**;
  - it runs `GitEasy.exe --download-model <status file> 1.5b 0.5b` as the user and talks to it through small status, heartbeat and cancel files.
- **In the app:** **Settings → Commit messages** lists both models with Download, Use and Remove. In the commit dialog, the model's name next to Generate opens the same list. Generate without a model shows *Choose a model to download*.
- **Stored in** `%APPDATA%\GitEasy\local-ai\` (Windows), `~/Library/Application Support/GitEasy/local-ai/` (macOS) and `~/.local/share/GitEasy/local-ai/` (Linux).
- **Intel Macs** have no llama.cpp CPU build, so they always get the facts-only lines.

---

## 8. Fine-tuning the model

### Why fine-tune

The stock Qwen2.5-Coder 1.5B wrote acceptable lines only about half the time at the right length. It often described the file instead of the change, and sometimes named things that don't exist. A small model running on a CPU can't be made smarter by prompting alone, but it can be taught one narrow job very well.

### The method: teacher → student (distillation) with QLoRA

1. **Real changes.** Single-file commits from [CommitPackFT](https://huggingface.co/datasets/bigcode/commitpackft): permissively licensed open-source code, 27 languages. Each case is rebuilt with real `git diff`, exactly as GitEasy reads changes.
   - **Kept:** diffs under 2.4 KB; English commit messages that are not merges, reverts, version bumps or bot commits.
   - **Split by project** (90 / 5 / 5), so no project in the test set is ever seen in training.
2. **Teacher labels.** For each case, a large model (Claude, in claude.ai) wrote the ideal line by hand, following `teacher/PROMPT.md`:
   - 10–20 words, starting with an imperative verb;
   - real names spelled exactly, nothing invented, no file names;
   - a reason only when the change shows one;
   - the main change, not a side detail.
3. **Quality gate.** Every label passes through GitEasy's own line checks (`commit_eval train-data`). Labels with invented names are dropped.
4. **Student training.** QLoRA: the base model is loaded in 4-bit, and only a small LoRA adapter is trained.
   - The adapter is about 18.5 million parameters, roughly 1.2% of the 1.5B model.
   - Only the answer is learnt; prompt tokens are masked out.
5. **Export.**
   - Merge the adapter into the model.
   - Trim the vocabulary, keeping every token that real code in 27 languages uses.
   - Convert to GGUF and quantize to Q4_K_M with the same llama.cpp build the app ships.
6. **The benchmark.** 200 held-out cases from unseen projects, run through the app's real code path (prompt, model, cleaning, checks, retry, fallback). Each result is scored against Claude's line for that case.

### The training machine

| Part | Spec |
|---|---|
| CPU | AMD Ryzen 5 5600H (6 cores / 12 threads) |
| GPU | NVIDIA RTX 2050, **4 GB** (training only; the app itself never uses a GPU) |
| RAM | 15.4 GB |
| Training settings | batch 1 × 16 gradient accumulation, LoRA rank 16 on all attention and MLP layers, learning rate 2e-4 cosine, paged 8-bit AdamW, gradient checkpointing, bf16 |

### What the benchmark measures

| Metric | Meaning |
|---|---|
| Accepted | Share of files where the model's line passed the checks (the rest fall back to the facts line) |
| First try | Share that passed without a retry |
| Invented (final) | Lines that still name something not in the change |
| 10–20 words | Share of full-length lines |
| ROUGE-L | Word-sequence overlap with Claude's line (0–1); two good but differently worded lines typically score 0.4–0.5 |
| Name recall | Share of the real names from the change that the line mentions |
| s/file | Time per file on the laptop CPU |

### Round 0: the baseline (2026-12-18)

The stock model and the facts-only fallback, on the 200 test cases:

| Variant | Accepted | Invented | 10–20 words | ROUGE-L | Name recall | Median s/file |
|---|---|---|---|---|---|---|
| Facts only (no model) | n/a | 0% | 3.0% | 0.104 | 0.280 | instant |
| Stock Qwen2.5-Coder 1.5B | 88.5% | 2.0% | 54.5% | 0.242 | 0.416 | 2.1 s |

### Round 1: first fine-tune (2026-12-18)

- **Data:** 1,000 Claude labels (`train_1..5`). After the quality gate: **904 training examples** and 89 for validation.
- **Prompt:** the original format (full 3-line diff context).
- **1.5B:** 2 epochs, 114 optimizer steps, **56 minutes**, trained 11:22–12:18. The best checkpoint came at step 50 (validation loss 1.702); later steps overfitted slightly.
- **0.5B:** 32.5 minutes, trained 12:21–12:54 (validation loss 2.051).

| Variant | Accepted | First try | Invented | 10–20 words | ROUGE-L | Name recall | Median / p90 s | Download |
|---|---|---|---|---|---|---|---|---|
| Stock 1.5B | 88.5% | 86.0% | 2.0% | 54.5% | 0.242 | 0.416 | 2.1 / 3.8 | 1.04 GiB |
| **Round-1 1.5B** | **95.0%** | 78.0% | **0.5%** | **89.0%** | **0.283** | **0.433** | 2.2 / 3.7 | **0.76 GiB** |
| **Round-1 0.5B** | 93.0% | 76.5% | 0.5% | 85.5% | 0.266 | 0.411 | **1.0 / 1.7** | **0.25 GiB** |

**What round 1 taught us.** The test pointed straight at the weaknesses, and they were fixed before round 2:

| Found | Fix |
|---|---|
| Retrying lines for "not grounded" made 25 of 30 of them worse (lines that needed a retry scored 0.127 against 0.308 for first-try lines) | Keep the first draft in that case |
| Long names were misspelt (`RepeatingMigrationInterface` for `RepeatableMigrationInterface`) | Correct to the closest real name |
| It made up reasons after "so…" | New rule, for the model and the labels: a reason only when the change shows one |
| It described side details of multi-part changes | Rule plus training data: half of the new cases change several places |
| Weak languages: C, C#, Go, TypeScript, JavaScript | 2–3× more examples for them in round 2 |
| The facts reader got 28% of "deletes" wrong (it read `'home': function` as a function named `function`, and `const x = list.map(c => …)` as a function) | Object methods, arrow values and moved names fixed; wrong "deletes" went from 102 to 0 |
| The vocabulary trim kept only 21,549 tokens from the training prompts, so all 200 unseen test diffs tokenized differently (+7.5% tokens) | Keep the tokens real code uses (about 70k, covering 99.5% of the test diffs) |
| Most time per file goes to reading the prompt | The compact diff (−21% prompt tokens) and all threads for prompt reading (−9–12% time) |

### Round 2: the big fine-tune (2026-12-18 to 2026-12-19)

- **Labels:**
  - 2,000 from the first files (`train_1..10`);
  - **3,000 new** (`more_1..8`, 8 files of 375), aimed at the weaknesses above;
  - **5,000 in total**.
  - The new labels were written with the updated rules. Lines with a reason fell from 35% to 10–16%.
- **Quality gate:** 43 labels dropped for invented names, leaving **4,770 training examples** and 187 held back for validation. Those 187 are whole projects the model never trains on; 150 of them are used for the checks.
- **Prompt:** the new compact format. Median example 393 tokens, longest 1,227.
- **Training:**
  - 1.5B, 2 epochs, up to 598 optimizer steps, with early stopping (it stops after 3 checks without improvement);
  - started 2026-12-18 16:11;
  - interrupted at step 303 when the session ended;
  - resumed from the step-300 checkpoint on 2026-12-19 10:54.
- **Validation loss so far** (lower is better; round 1's best was 1.702):

| Epoch | 0.17 | 0.34 | 0.50 | 0.67 | 0.84 |
|---|---|---|---|---|---|
| Loss | 1.660 | 1.593 | 1.557 | 1.523 | 1.499 |

- **Finished 2026-12-19 12:02.** Early stopping ended training at step 450 after three checks without improvement (1.524, 1.531, then step 450). The final model is the best checkpoint, **step 300**: the end of the first pass, validation loss **1.476**. Training took 67.7 minutes after the resume, plus about 2 h 50 min before the interruption.
- **Export** 2.2 min; **benchmark** 5.4 min.
- **Model file:** `work/export/r2-coder-1.5b/model-q4_k_m.gguf`, 883,968,896 bytes (0.82 GiB). SHA-256 `eb6e815076e18fed52e904e0b7214f6744e3608b201034f785291b5387676b25`.

**Round-2 1.5B benchmark (200 test cases):**

| Variant | Accepted | First try | Invented (final) | 10–20 words | Avg words | ROUGE-L | Name recall | Median / p90 s | Download |
|---|---|---|---|---|---|---|---|---|---|
| Stock 1.5B | 88.5% | 86.0% | 2.0% | 54.5% | 13.4 | 0.242 | 0.416 | 2.1 / 3.8 | 1.04 GiB |
| Round-1 1.5B | 95.0% | 78.0% | 0.5% | 89.0% | 14.7 | 0.283 | 0.433 | 2.2 / 3.7 | 0.76 GiB |
| **Round-2 1.5B** | **100%** | **100%** | **0.5%** | **96.5%** | 15.5 | **0.354** | **0.505** | **1.5 / 2.5** | 0.82 GiB |

ROUGE-L for the weakest languages, round 1 → round 2: C 0.195 → 0.299, C# 0.203 → 0.311, Go 0.203 → 0.315, TypeScript 0.204 → 0.288, JavaScript 0.208 → 0.252, PHP 0.228 → 0.326, Rust 0.232 → 0.396, Python 0.283 → 0.368.

**Round-2 0.5B** (2026-12-19): trained on Google Colab's T4 with the same data and settings (16 examples per step; 2 × 8 in 16-bit). It took 96 minutes and stopped early at step 450.
- **Best checkpoint:** step 300, the end of the first pass, validation loss 1.768. Round 1's 0.5B best was 2.051.
- **Export and benchmark:** run on the PC.
- **Model file:** `work/export/r2-coder-0.5b/model-q4_k_m.gguf`, 319,857,024 bytes (0.30 GiB). SHA-256 `44a21a460f01aec406f2049d9c5b48d10b19d8c278a984f578bee335fbeacb14`.

**Round 2, both sizes:**

| Variant | Accepted | First try | Invented (final) | 10–20 words | ROUGE-L | Name recall | Median / p90 s | Download |
|---|---|---|---|---|---|---|---|---|
| Round-2 0.5B | 100% | 100% | 0.5% | **97.5%** | 0.333 | 0.460 | **0.7 / 1.4** | **0.30 GiB** |
| Round-2 1.5B | 100% | 100% | 0.5% | 96.5% | **0.354** | **0.505** | 1.5 / 2.5 | 0.82 GiB |

The round-2 0.5B beats the round-1 1.5B on every quality measure. It has about 94% of the round-2 1.5B's similarity and 91% of its name recall, at about twice the speed and a third of the download.

### Planned round 3 (optional): big changes

The training data only has diffs under 2.4 KB, and so does the test. Real commits are often bigger, and the app then shows the model the first 2.4 KB and a "more changes not shown" marker. The plan:
- about 1,000 labelled big changes;
- continued fine-tuning from the round-2 model, with about 30% of the old examples mixed in to prevent forgetting, at half the learning rate;
- a new big-change benchmark alongside the existing one.

### Where things are

| What | Where |
|---|---|
| Test cases (200, with labels) | `tools/commit-ai/work/data/cases_test_labeled.jsonl`, `teacher/labels/labels_test_all.jsonl` |
| Training data, round 2 | `work/data/cases_all_train.jsonl` → `work/prompts_r2_train.jsonl` / `_val.jsonl` |
| Adapters and exported models | `work/adapters/<round>-coder-<size>/`, `work/export/<round>-coder-<size>/model-q4_k_m.gguf` (round 1 under the original names) |
| Benchmark results and report | `work/results/*.jsonl`, `work/report.md` |
| Logs | `work/logs/` (`pipeline.log` and one log per step) |

`work/` and `.venv/` are git-ignored: large generated files.

---

## 9. Building, testing and releasing

```bash
npm install
npm run dev            # UI only, in a browser, with fixture data (no Rust needed)
npm run tauri:dev      # the full desktop app
npm run typecheck      # TypeScript
npm run build          # production frontend build

cd src-tauri
cargo test --lib local_ai             # the commit-message engine's unit tests (27)
cargo build --example commit_eval     # the accuracy test tool
cargo run --example engine_lifecycle  # engine start / idle stop / minimise, against the installed model
cargo run --example model_download    # two-model download, switch and remove, against a local mirror
```

Fine-tuning (needs an NVIDIA GPU and the Python venv in `tools/commit-ai/.venv`):

```powershell
cd tools/commit-ai
.\pipeline.ps1                     # round 2: 1.5B then 0.5B, unattended, resumable
.\pipeline.ps1 -Sizes 0.5B         # one size
```

**CI.** `.github/workflows/ci.yml` runs on every push to `main` and every pull request, and publishes nothing: typecheck and frontend build, then `cargo check --all-targets` and the unit tests on every release platform, all at the same time. Windows on ARM and Apple silicon are compiled but not tested there, because they are cross-compiled: Apple silicon on an Intel Mac (`macos-26-intel`), as the release builds it. Intel macOS is tested on a real Intel Mac.

**Apple silicon tests.** `.github/workflows/apple-silicon.yml` runs the unit tests on a real Apple silicon Mac (`macos-15`) after every push to `main`. It is a separate workflow because GitHub's Apple silicon runners (`macos-latest`, `macos-15` and `macos-14` share one pool) have often never started a job since November 2026; GitHub cancels a job after 15 minutes without a machine ("The job was not acquired by Runner"). In CI that would block every release; on its own it only means "not run yet", and it is re-run from the Actions tab. A test that ran and failed is a real failure.

**Before tagging,** run `python .github/scripts/check_release.py --tag vX.Y.Z`. It is the same check the release starts with, and it reads only the working folder. Then wait for CI to pass on `main`.

**Releases.** Pushing a `v*` tag runs `.github/workflows/release.yml` in three stages. A mistake stops the release at the stage that finds it, and the release page is only touched once everything has passed, so a release is either complete or not there at all. Nothing reaches users until the draft is published by hand.
1. **verify** runs `.github/scripts/check_release.py`. It checks that the tag is `vMAJOR.MINOR.PATCH` and matches the version in all six places it is written (`tauri.conf.json`, `package.json`, both versions in `package-lock.json`, `Cargo.toml`, `Cargo.lock`), that `CHANGELOG.md` and `src/data/releaseNotes.ts` have an entry for it, that no temporary test code (`TEMP-TEST`, `TEMP: delete`) is left, that the tagged commit is on `main`, and that the version is not already published.
2. **build** builds all six platforms **at the same time**:
   - macOS Apple silicon and Intel, both on Intel Macs (`macos-26-intel`). Apple silicon is built for arm64 with Apple's toolchain (`--target aarch64-apple-darwin`), so it is the native M-series app; which llama.cpp engine it uses is chosen by that target, not by the machine. On 2026-12-23 a build waiting for an Apple silicon runner never started in over two hours, while the Intel pool starts within seconds.
   - Linux x64 and Linux ARM (on GitHub's ARM runner);
   - Windows x64 and Windows ARM (cross-compiled, NSIS only).

   Each one that can run its own code (Intel macOS, Linux x64 and ARM, Windows x64) runs the unit tests with `--locked` first, so a failing test makes no installer. Each then builds and signs, checks with `check_release.py --bundle` that it made exactly its own files (24 across the six platforms: 11 installers, 2 macOS update bundles, 11 signatures), and keeps them as a private workflow artifact. Nothing is uploaded to the release during the build.
3. **publish** runs only when all six builds passed. It gathers the six artifacts and checks that exactly the 24 files are there. It writes `SHA256SUMS` for the installers and a GitHub build attestation for every file (`gh attestation verify <file> -R daxpatel235/GitEasy`). It writes `latest.json` with `.github/scripts/latest_json.py` from the signatures, with the same entries as 1.0.2's (`<os>-<arch>-<kind>` plus a default per platform); the script stops if any platform has no signed update. It puts the macOS `.app.tar.gz` update bundles on the standing `updates` pre-release and checks they download. Then it creates the draft with the 11 installers, `latest.json` and `SHA256SUMS` in one go, replacing any draft an earlier failed attempt left, and reads it back to check it holds exactly those files. The release notes are the download table plus the version's `CHANGELOG.md` entry.

A platform that failed can be re-run on its own (*Re-run failed jobs*); publish then runs with all six. Every third-party action is pinned to a full commit, so a moved tag cannot change what runs with the signing key. The workflows are checked with `actionlint`.

Before parallel builds, each platform's job added its own entry to `latest.json` in turn, so builds had to run one at a time or one platform's entry could be lost. `latest.json` must stay on the newest release, because installed copies look for it at `releases/latest/download/latest.json`.

The AI engine has a pinned llama.cpp build for Windows x64 and ARM, Linux x64 and ARM, and Apple silicon. Intel Macs have none, so they always use the facts-only lines.

---

## 10. Development timeline

| Date | What happened |
|---|---|
| 2026-09-01 | **1.0.2** released (see `CHANGELOG.md`): the core Git client and GitHub features. |
| 2026-12-18 | **Auto commit messages, rebuilt.** Commit dialog with per-file streamed lines and Edit / Write-again; commit box removed from Changes; local llama.cpp engine (hidden, low priority, warm-up at start); resumable verified model download; Windows setup page for the model; Settings rows. |
| 2026-12-18 | Accuracy test (`commit_eval`) and baseline benchmark. CommitPackFT dataset prepared (3,151 train / 157 val / 313 test cases). |
| 2026-12-18 | Labels from claude.ai: `test_all` and `train_1..5` (1,200 lines). |
| 2026-12-18 | **Fine-tuning round 1:** 1.5B and 0.5B on 904 examples. Export pipeline fixes (converter, quantize paths). Round-1 benchmark. |
| 2026-12-18 | Engine speed-up: all threads for prompt reading. Labels `train_6..10`. |
| 2026-12-18 | **Round-1 fixes:** keep "not grounded" first drafts, name correction, reason rule, compact diff, facts reader fixes, vocabulary from real code; 3,000 new weakness-targeted cases (`more_1..8`) labelled. |
| 2026-12-18 | Training and pipeline hardened: validation by project, early stopping, resume from checkpoint, keep-awake, pre-flight checks. **Round 2 started** (16:11). |
| 2026-12-19 | Round 2 resumed from the step-300 checkpoint (10:54). This document written. |
| 2026-12-19 | 1.5B round 2 reached its best at step 300 (end of epoch 1, validation loss 1.476). Colab training added (`finetune.py` fast mode and notebook) to train the 0.5B on a 16 GB GPU. |
| 2026-12-19 | **UI review** of every screen and dialog, light and dark, at the default and the smallest window, from screenshots taken with Edge (`playwright-core`) against the browser preview. Fixed: dialogs opened with a `?` definition covering their content (`Modal` focused the explainer; `Explain` now opens on focus only for keyboard focus); Settings explanations were cut off with "…" (`SettingsRow` subtitles wrap); the Settings heading was 44 px against 26 px elsewhere (now matches `PageHeader`); a misaligned focus box in the command palette; the commit dialog's `?` wrapped onto its own line; the "1.3 GB of memory" note was hard-coded (now derived from the model's size). |
| 2026-12-19 | **Hugging Face release (private):** `daxpatel235/GitEasy-Commit`, holding both GGUFs (SHA-256 confirmed by Hugging Face), both LoRA adapters and the model card. |
| 2026-12-19 | **Generate on demand.** The engine no longer loads at launch. The commit dialog opens with lines from the diff, and **Generate** starts the model. It stops when idle for a chosen time (default 30 s), when minimised and on exit. New **Settings → Commit messages** section with a timeline for the idle time; the "Load the model when GitEasy starts" setting is removed. Memory per model is measured and shown. |
| 2026-12-19 | **Onboarding redesign.** *Your work lives in three places* is now one left-to-right diagram (Your folder → Commit → This computer → Push → GitHub, with Pull below) that fits without scrolling; before, it was taller than the window and needed a scroll bar. *Make it yours* has three sections laid out the same way: Light/Dark as preview cards, Colour, Text style. Before, the "Light or dark" label sat squashed on the same line as its switch. A `short:` breakpoint (max-height 680 px) in `tailwind.config.js` compacts onboarding so it fits the 560 px minimum window. |
| 2026-12-19 | **Two models everywhere.** `install.rs` now serves both fine-tuned models from Hugging Face (`MODELS`, `MODEL_IS_TUNED = true`), with a model in use, per-model download and removal, and the old stock model cleaned up. New commands `local_ai_set_model` and `local_ai_remove_model`. The installer page has a tick-box and use-case line per model. The shared `ModelList` appears in Settings and the commit dialog's model picker. Checked with `examples/model_download.rs`. |
| 2026-12-19 | **Settings and look.** Removed the *Runs only while it is needed* row. The *Generate as soon as the commit dialog opens* explanation now follows the switch (it said "Off" while on). Gear icon for Settings. Resizable sidebar with text and icons that scale with it. Interface drawn 7% larger; bigger tick boxes and bold green/red counts. Tauri JS packages bumped to match the Rust crates. |
| 2026-12-19 | **Installer model page fixed.** The page had never appeared: it was declared in an `NSIS_HOOK_PREFINISHPAGE` macro that Tauri's template doesn't call. Added `installer/installer.nsi` (Tauri's template plus a call to the page before Finish) and `bundle > windows > nsis > template` in `tauri.conf.json`. The release installer now builds with the page between Install and Finish. NSIS 3.11 and `nsis_tauri_utils` 0.5.3 were installed by hand into `%LOCALAPPDATA%\tauri\NSIS` (both SHA-1s checked against Tauri's pins) after Tauri's own download from GitHub timed out. |
| 2026-12-19 | **Into version control.** The folder (a ZIP of 1.0.2) was connected to `github.com/daxpatel235/GitEasy` without touching files. The work was committed straight onto `main` one file at a time (59 commits, each with its own message, two minutes apart), each pushed as it was made. `README.md` and `CHANGELOG.md` brought up to date (two models, Generate, no title line). `.gitignore` now leaves out Python bytecode and the Colab ZIPs. |
| 2026-12-19 | **1.1.0 prepared.** Version bumped, in-app notes and changelog written, Tauri CLI pinned to 2.11.4, tag `v1.1.0`. Added a check-only CI workflow, ARM builds for Windows and Linux (with the matching llama.cpp engines), and the release *tidy* job so the release page lists only installers and `latest.json`. |
| 2026-12-19 | **1.1.0 built.** Releases now build all six platforms in parallel (8 minutes for the whole run), with `latest.json` written once at the end from every build's signatures (17 entries, all checked). The Linux ARM AppImage needed `xdg-utils` on the ARM runner. **The Hugging Face repository `daxpatel235/GitEasy-Commit` was made public**; both GGUFs download without signing in, at their pinned sizes. The 1.1.0 release waits as a draft. |
| 2026-12-22 | **Fast model downloads.** Models now download from the GitHub pre-release `models-v1` (both GGUFs, SHA-256 checked), with Hugging Face as the fallback, in the app and the installer alike. Parallel range requests, slow-chunk re-fetching, connection reuse and reachable-address-first lookup took a new user's 0.5B download from about 35–90 minutes (one connection to Hugging Face) to 31 s. |
| 2026-12-23 | **Downloaded folders and Send my changes.** A ZIP download can be linked back to its GitHub project without touching a file (guess from README links and the account's projects, then match the version by file differences); the current branch can be sent as a pull request, through an automatic fork when the account cannot push. Checked on a 1.1.0 ZIP (matched `v1.1.0`, 1 changed file), an untagged `main` ZIP (matched `main at 8e0b08a`, 0 changed), a renamed folder (guessed from the README link) and a wrong project (clean failure, no `.git` left). |
| 2026-12-23 | **1.2.0 prepared.** Version bumped in `package.json`, `package-lock.json`, `Cargo.toml`, `Cargo.lock` and `tauri.conf.json`; in-app notes, changelog and README written; tag `v1.2.0`. The working folder (a ZIP of 1.1.0) was connected to the repository the same way the new feature does it, and the work committed one file at a time. |
| 2026-12-23 | **Release pipeline rebuilt.** The first 1.2.0 run left an uneven draft: five platforms uploaded as they finished, while the Apple silicon build never got a GitHub runner in over two hours (a known shortage of GitHub's Apple silicon runners since November 2026). That draft and tag were deleted. Now: strict checks first (`check_release.py`), all six platforms built in parallel into private artifacts, each checked for exactly its files, then one publish job that checks all 24 files, writes `SHA256SUMS` and build attestations, and creates the complete draft at once. Both Macs build on Intel runners (Apple silicon cross-compiled for arm64); real Apple silicon tests run in their own workflow. Actions pinned to commits; workflows checked with `actionlint`. |

---

## 11. What is left

1. ~~**Publish the 1.1.0 draft release.**~~ Done. The Hugging Face repository is public too, and is now the fallback: the models download from the GitHub release `models-v1` first.
2. **Optional round 3** (big changes).
3. **Optional:** mirror the engine on Hugging Face, because GitHub's download server proved unreliable on some networks. Partly addressed: the downloader now skips GitHub addresses that do not answer, but the engine still has no second source.
4. **End-to-end test** of the real installer and app: the two-model page, Retry, Download later, uninstall prompt, real commits, speed on a weaker CPU.
5. **Licences and terms:**
   - **Qwen2.5-Coder** (Apache 2.0): credit Qwen.
   - **CommitPackFT:** permissive licences.
   - **Training labels:** written by Claude. Review Anthropic's terms on using its output to train a model before publishing the model.
6. **Training data in the repository:** the labelling batches and Claude's labels (`tools/commit-ai/teacher/batches`, `labels`, 5.2 MB) are ignored while the repository is public, and exist only on the development PC. Decide whether to publish them, and back them up either way.

---

## 12. Keeping this document current

This file is updated whenever code changes:

- **A new feature:** add it to section 5, with its files.
- **A new important file:** add it to section 4.
- **A new dependency:** add it to section 2.
- **A fine-tuning round:** add its data, dates, settings and benchmark to section 8.
- **Every change:** add a line to the timeline in section 10, and update section 11.
