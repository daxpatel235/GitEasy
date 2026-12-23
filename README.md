<div align="center">
  <img src="assets/brand/wordmark.png" alt="GitEasy" width="128" />
  <p><strong>A Git client for people who haven't learned Git yet —<br />and a fast one for people who have.</strong></p>
</div>

---

Most beginner-friendly Git tools hide Git behind invented words. "Save to cloud." "Sync." "Backup." They get you through today and leave you stranded the first time a colleague asks whether you pushed.

GitEasy does the opposite. It uses the real vocabulary — commit, push, pull, branch, merge, rebase, upstream, remote — and then never leaves one of them unexplained. Every term carries a plain-English line underneath it and a `?` that opens the full definition, including the exact command GitEasy runs on your behalf.

Everything you learn here transfers. To the terminal, to your team, to every tutorial on the internet.

---

## Download

Grab the installer for your platform from the [**Releases**](https://github.com/daxpatel235/GitEasy/releases/latest) page.

| Platform | Intel / AMD (x64) | ARM |
| -------- | ----------------- | --- |
| Windows  | `x64-setup.exe`, or `.msi` for managed deployments | `arm64-setup.exe` (Snapdragon and other Windows on ARM PCs) |
| macOS    | `x64.dmg` (Intel Macs) | `aarch64.dmg` (Apple silicon: M1 and later) |
| Linux    | `amd64.AppImage`, `.deb`, or `x86_64.rpm` | `aarch64.AppImage`, `arm64.deb`, or `aarch64.rpm` |

No account required. No sign-up wall. GitEasy is free, and it stays free.

What changed in each version is in the [changelog](CHANGELOG.md).

---

## What it does

### On your computer

**Changes** — See every edited, added, deleted and renamed file at a glance. Tick the ones that belong together and commit just those, so one commit means one idea. Read the changed lines in place, and discard a single file when an experiment didn't work out.

**Commit** — Pressing Commit opens a dialog with a line for every ticked file, taken from its changes. Press **Generate** and an on-device model writes a fuller line for each, streamed in as it is written. Every line has **Edit** and **Write again**. The message is stored the way GitHub shows it, one `path: description` line per file:

```text
src/api/client.ts: Retry the request once after refreshSession renews an expired token instead of throwing AuthError on 401
src/auth/session.ts: Add refreshSession that exchanges the refresh token for a new access token
```

**History** — Every commit on the branch, searchable and filterable. Revert a commit, copy one onto your branch, or open it on GitHub.

**Branches** — Create, switch, rename, merge and delete. Deleting counts your unpushed work first and tells you exactly what would be lost, because that's the mistake nobody recovers from on their own.

**Shelf** — Git's stash, named after what it actually does. Put unfinished work aside, get a clean project, and put it back whenever.

**Conflict resolver** — The two versions side by side, labelled by who wrote them, with a button per side. A raw conflict full of `<<<<<<<` markers is where most people give up and re-clone the repository. This is the screen that decides whether someone keeps using Git.

### On GitHub

**Sync** — Ahead and behind at a glance. Pull by merge or rebase, push, fetch, and manage multiple remotes.

**Sync fork** — Pull the original project's newest work into your copy. Forks don't update themselves, and this is the step people miss.

**Send my changes** — Send your commits to the project as a pull request. If you can't change the project yourself, GitEasy makes your own copy (a fork) first and sends them from there, and says which will happen before anything is sent.

**Downloaded a ZIP?** — Choose the unzipped folder and GitEasy links it back to the GitHub project it came from, at the version it matches, without changing a file. Your edits show up as changes, ready to commit and send.

**Pull requests** — List, filter, open as draft or ready, and merge.

**Issues**, **Checks** (Actions runs, with re-run), and **Releases** (tags and published versions, with a semver-aware suggestion for the next one).

### Throughout

- **Ctrl + K** command palette, where every entry says in plain English what it will do — fast for experts, browsable for beginners.
- **Learn Git** — the whole glossary, a diagram of where your work lives, and six habits worth having.
- **Guard rails you can switch off** — warn before committing to the main branch, before committing very large files, and before committing anything that looks like a password.

---

## The two dialogs that matter

**Connecting.** Choosing a folder opens one dialog: *Git is connected*. It shows what was found — the folder, the remote, the original project if this is a fork — then asks the only question that matters: which branch do you want to work on? An existing one, or a new one and what it starts from.

One confirmation, at the moment it means something. No separate "you're all set" screen.

**Pushing.** The one step that leaves your machine always shows exactly what is about to become public, every changed line readable in place, before it goes.

---

## Auto commit messages

The per-file lines are written by a small model that runs on your computer's **CPU** — no GPU, no account, no API key, and your code never leaves the machine. There are two, both Qwen2.5-Coder fine-tuned for this one job ([GitEasy-Commit on Hugging Face](https://huggingface.co/daxpatel235/GitEasy-Commit)), run by the llama.cpp engine. Have either or both, and switch any time:

| Model | Best for | Download | Memory while writing | Per file |
| ----- | -------- | -------- | -------------------- | -------- |
| **GitEasy Commit 1.5B** | The most accurate lines; bigger or more complex changes | 843 MB, once | about 1.6 GB | about 1.5 s |
| **GitEasy Commit 0.5B** | The fastest and smallest; everyday changes and older PCs | 305 MB, once | about 430 MB | about 0.7 s |

On a 200-commit test, fine-tuning took the share of lines of the right length (10–20 words) from 54.5% for the stock 1.5B model to 96.5% (1.5B) and 97.5% (0.5B), and every line passed the checks below.

- **The models are not in the installer**, so the installer stays small and updates do not re-download them.
- **Setup offers them.** After the files are installed, the Windows setup shows an *Auto commit messages* page with a tick-box for each model and a line on what it is for (1.5B is ticked by default). The same page shows the download's progress, checks it, and offers **Retry** if anything goes wrong — or press **Download later**. Updates never show this page.
- **Or download them in the app**: from **Settings → Commit messages**, or from the model picker in the commit dialog. Every download resumes if interrupted — one paused in setup carries on in the app — and is checked against a SHA-256 before it is ever run.
- **Fast downloads.** The models come from this repository's [`models-v1`](https://github.com/daxpatel235/GitEasy/releases/tag/models-v1) release over several connections at once, with Hugging Face as the backup: the 0.5B model takes about half a minute on a good connection.
- **The model only runs when you click Generate.** It stops when it has been idle for the time you choose in Settings (30 seconds by default), when GitEasy is minimised and nothing is being written, and when GitEasy closes, so it holds no memory the rest of the time.
- **Accuracy over fluency.** Every file's diff is read first for facts that are certainly true — functions added or removed, imports, dependency versions, settings, headings. The model is given those facts and writes one line; a line is thrown away if it is vague, repeats another file's line, or names anything that is not in the diff. Lockfiles, images, deletions, renames and dependency bumps are described from the facts alone, because there the facts are the whole story.
- **Without the model** — not downloaded yet, switched off, or on an Intel Mac, where llama.cpp has no CPU build — every line is still written, from the facts.

| Where | What |
| ----- | ---- |
| Windows | `%APPDATA%\GitEasy\local-ai\` |
| macOS | `~/Library/Application Support/GitEasy/local-ai/` |
| Linux | `~/.local/share/GitEasy/local-ai/` |

Remove a model from **Settings → Commit messages**. Uninstalling on Windows asks whether to delete the models too.

---

## Keyboard shortcuts

| Shortcut | Action |
| -------- | ------ |
| `Ctrl + K` | Command palette |
| `Ctrl + Enter` | Commit — opens the commit dialog; again to commit |
| `Ctrl + Shift + P` | Push |
| `Ctrl + Shift + L` | Pull |
| `Ctrl + B` | New branch |
| `Ctrl + R` | Refresh from disk |
| `Ctrl + 1…9` | Jump to a screen |
| `Esc` | Close a dialog — never loses what you typed |

---

## Themes

Two independent axes, both in **Settings → Theme**:

- **Appearance** — Light or Dark.
- **Theme** — 14 palettes, including faithful ports of Nord, Catppuccin, Dracula, Gruvbox, Tokyo Night and Solarized, with hex values taken from each project's own reference.

Beyond the presets there's an **accent colour** (12 presets plus a free picker, which derives the hover shade and label colour from whatever you choose and warns if a colour would leave labels hard to read) and a **font** setting (7 pairings, each a UI face plus a matching monospace face).

That's 14 palettes × 2 modes × 7 fonts before custom accents, and every palette declares a complete token set for both modes independently — so no combination can render one theme's text on another theme's background.

---

## Privacy

GitEasy is local-first and quiet by design.

- Every local Git operation works with **no internet connection**. Committing, branching, history, the shelf — all of it.
- Only GitHub operations need the network — and the one-time download of a commit-message model, if you choose one. The models themselves run offline.
- **Your password is never asked for or stored.** Signing in opens GitHub in your real browser through the official GitHub CLI, which keeps the token in your operating system's keychain. GitEasy only ever asks it who you are.
- No telemetry, no analytics, no phoning home.
- Git stays the source of truth for your repository. GitEasy's own database holds nothing but your project list and preferences.

---

## Built with

React, TypeScript and Vite for the interface. Rust and Tauri for the desktop shell. The real Git CLI underneath — GitEasy runs Git, it doesn't reimplement it.

## Building from source

```bash
npm install
npm run dev          # the interface in a browser
npm run tauri:dev    # the full desktop app (needs Rust)
```

Rust is required for the desktop build — install it from [rustup.rs](https://rustup.rs).

## Licence

[MIT](LICENSE) © Dax Patel
