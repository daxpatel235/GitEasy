# Changelog

All notable changes to GitEasy are recorded here. Versions follow
[semantic versioning](https://semver.org).

---

## 1.2.0 — 2026-12-23

### Added

**Projects downloaded as a ZIP can be connected to GitHub.**

A project downloaded with GitHub's *Download ZIP* button has every file but no
Git history, so it could not be opened, and nothing could be sent back. Choosing
such a folder now opens *Connect this folder to GitHub* instead of an error.
GitEasy guesses the project from GitHub links in the README and package files,
matched against the folder's name (`GitEasy-1.1.0` is `daxpatel235/GitEasy`,
version 1.1.0), and from the signed-in account's own projects; a link can be
pasted instead. It then downloads the project's history and finds the version
whose files match the folder best, checking tags, branches and recent commits.
No file in the folder is changed: whatever differs from that version shows up
in Changes as the person's own edits. Files GitHub leaves out of every ZIP
(marked `export-ignore`) are put back so they do not look like deletions. If
anything fails, the folder is left exactly as it was.

**Send my changes.**

A new section on the Sync screen, also in the Ctrl + K palette, sends the
current branch's commits to the project as a pull request. If the signed-in
account can push to the project, the branch goes there. If not, GitEasy makes
the account's own copy (a fork), sends the branch there and opens the pull
request against the original; the original becomes the `upstream` remote, so
*Sync fork* works straight away. On the main branch, the commits first move to
a new branch. The dialog says which of these will happen before anything is
sent, and warns about files that are changed but not committed.

### Changed

- **Model downloads are much faster.** The models now download from GitHub
  (the `models-v1` pre-release), with Hugging Face as the fallback, in the app
  and in the Windows installer alike. Large files download over 16 connections
  at once, slow pieces are fetched again, connections are reused, and addresses
  that do not answer are skipped. The 0.5B model now takes about 30 seconds on a
  good connection, where a single connection to Hugging Face took over half an
  hour. Downloads still resume and are still checked against their SHA-256.
- The *Open a project* screen and the start-up guide say that ZIP downloads
  work too.

---

## 1.1.0 — 2026-12-19

### Added

**A line for every file, written on your computer.**

Pressing Commit now opens a dialog instead of committing from a box on the
Changes screen. It shows a line for every ticked file, taken from its changes;
**Generate** has an on-device model write a fuller line for each, streamed in
as it is written. Each line can be edited or written again, and the message is
stored as GitHub shows it: `path: description` for every file.

There are two models, both Qwen2.5-Coder fine-tuned for this job and run on the
CPU through llama.cpp: **GitEasy Commit 1.5B** (843 MB, the most accurate) and
**GitEasy Commit 0.5B** (305 MB, the fastest). On a 200-commit test, lines of
the right length went from 54.5% with the stock model to 96.5% and 97.5%.
Neither is in the installer. The Windows setup has a new *Auto commit
messages* page with a tick-box for each, a progress bar, a SHA-256 check, Retry
and Download later; they can also be downloaded, switched and removed in the
new **Settings → Commit messages** section and from the commit dialog.
Downloads resume where they stopped.

The model starts only when Generate is clicked, and stops when it has been idle
for the time chosen in Settings (30 seconds by default), when GitEasy is
minimised, and when it closes.

Accuracy comes first. Each diff is read for facts that are certainly true —
functions, imports, dependency versions, settings, headings — the model writes
from those, and any line that is vague, repeats another file's line or names
something not in the diff is rejected and rewritten. Without the model every
line is still written, from the facts alone.

### Changed

- The sidebar can be dragged wider or narrower; its text and icons scale with it.
- Larger text throughout, larger tick boxes, and bold green and red line counts.
- A gear icon for Settings.
- Onboarding: *Your work lives in three places* is one diagram that fits
  without scrolling, and *Make it yours* has Light and Dark preview cards.
- Dialogs no longer open with a definition pop-up covering them, and long
  Settings explanations wrap instead of being cut off.

### Removed

The commit message box on the Changes screen, and "Suggest another". Both are
replaced by the commit dialog.

---

## 1.0.2 — 2026-09-01

### Added

**Commit messages that are actually worth keeping.**

The commit box has always had a "Suggest another" button, but the offline
generator was fully deterministic — pressing it re-ran the same function and
produced the same sentence. Every message also came out shaped as
`<type>: update <file>`, which makes a log of them unreadable.

The generator now reads what actually happened: what was added, removed or
renamed, whether the added lines mention a repair, and whether the insertions
and deletions balance the way moved code does. From that it builds a ranked list
of genuinely different messages — a different scope, a different framing, a
defensible second commit type, and a plain unprefixed sentence for projects that
do not use Conventional Commits. The verb comes from the change too, so it reads
`add`, `remove`, `rename` or `fix` rather than `update` every time.

The whole list is returned at once, so "Suggest another" steps through it with
no round trip and shows its position. With an API key configured the model is
asked for four options rather than one, and the local candidates stay available
behind them.

**GitEasy reopens where you left off.**

Closing GitEasy — or shutting the machine down — is not a decision to abandon
what you were working on. It now reopens on the same project and the same
screen, the way an editor does. Nothing is committed, pushed, pulled or fetched
on the way in, and the working tree is always read fresh from Git, so a restored
session can never show a stale view. On by default; switch it off under
**Settings → Git → Reopen my last project**.

**GitEasy updates itself.**

New versions are found a few seconds after launch and every six hours after
that, downloaded in the background, and applied the next time you restart.

It shows up in three places, and nowhere at all when there is nothing to say: a
pill in the top bar, a dot on Settings in the sidebar, and a "Check for GitEasy
updates" entry in the command palette.

Two things this deliberately does not do. It never installs over the running
application — replacing GitEasy underneath somebody mid-commit is not an
acceptable thing to do, so the restart is always the user's decision. And it
never trusts a download: every update is signed with a key held only in
repository secrets, and the app refuses anything whose signature does not
verify, so even a compromised release page cannot push code onto a machine.

Automatic downloading can be turned off under **Settings → About**, and any
single version can be skipped from the indicator itself.

**Every update says what changed.**

After installing a new version, GitEasy shows a short summary of what is new,
once. Skipping a release shows both sets of notes rather than only the latest,
and a fresh install never sees it — there is nothing to catch up on. The full
list also lives under **Settings → About**.

### Changed

Drafting a commit message now reads the changed files' diffs in one batched call
rather than spawning a Git process per file.

---

## 1.0.1 — 2026-09-01

A responsiveness release. Nothing about how GitEasy works changed; what changed
is that the window no longer stops answering while it works.

### Fixed

**The window no longer greys out during Git or GitHub operations.**

Every one of GitEasy's 95 backend commands ran on the same thread that draws the
window. Git is a real program and GitHub is a real network round trip, so while
either was running the interface could not repaint — Windows would grey the title
bar and offer to close the app. All 95 commands now run on a background thread
pool, so the window keeps drawing and keeps accepting clicks no matter what is
happening underneath.

**Opening a repository shows the connection dialog immediately.**

GitEasy used to read the full repository state, the pending-commit list and the
AI suggestion *before* it drew the "Git is connected" dialog. On a large
repository, or the first time a repository was opened, that was a visible stall
with nothing on screen. The dialog now appears the moment a folder is chosen, and
each piece of state fills in behind it as it arrives.

**Syncing with GitHub no longer blocks the rest of the app.**

The GitHub screens — account, remote, ahead/behind counts — were fetched as one
all-or-nothing batch, so the slowest request held up every other screen and a
single failure emptied all of them. Each request is now independent: screens fill
in as their answers arrive, and one failing request no longer blanks the others.

**Settings → "Location on this computer" opens the right folder.**

GitEasy resolves repository paths to their canonical form, which on Windows means
the `\\?\C:\…` extended-length prefix. File Explorer cannot parse that prefix and
silently fell back to Documents. The path is still validated canonically; the
plain path is now what gets handed to the file manager.

**Choosing a custom accent colour stays inside the window.**

Settings → Theme → *choose your own colour* opened the operating system's colour
dialog in a separate window. It is now an inline picker in the settings page
itself, with explicit **Save** and **Cancel** buttons — Cancel restores the colour
you had before you started.

### Notes

No settings, repositories or preferences change format in this release. Installing
1.0.1 over 1.0.0 keeps everything as it was.

---

## 1.0.0 — 2026-08-27

First public release.

- Open, clone, initialise and switch between repositories
- Live changes with per-file and per-hunk diffs, staging, unstaging and discard
- Commit, amend, revert and reset, with optional AI-written commit messages
- Branches: create, switch, rename, delete, merge, rebase and compare
- Remotes: push, pull, fetch, add, change and remove, with ahead/behind counts
- History with a commit graph, file history, blame and commit comparison
- Conflict resolution: ours/theirs/base, manual editing, continue or abort
- GitHub sign-in through the official browser flow via the GitHub CLI — GitEasy
  never sees or stores your password or token
- Native filesystem watching, so the Changes screen updates without polling
- Installers for Windows, macOS (Intel and Apple silicon) and Linux
