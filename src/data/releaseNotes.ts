/**
 * What changed in each release, shown once after an update.
 *
 * Kept beside the app rather than fetched, so the notes appear instantly, work
 * offline, and cannot be changed underneath a version that has already shipped.
 * The newest entry comes first; only entries newer than the version the user
 * last ran are shown.
 */

export interface ReleaseNote {
  /** Must match the version in package.json exactly. */
  version: string;
  /** ISO date, used for the "released on" line. */
  date: string;
  /** One line under the heading. Sets the tone for the whole release. */
  headline: string;
  highlights: Highlight[];
}

export interface Highlight {
  /** A short noun phrase — what this is, not a sentence. */
  title: string;
  /** Two sentences at most, in the same plain voice as the rest of the app. */
  body: string;
  /** Which of the small illustrative glyphs to show beside it. */
  icon: "sparkle" | "bolt" | "shield" | "brush" | "repo";
}

export const RELEASE_NOTES: ReleaseNote[] = [
  {
    version: "1.2.0",
    date: "2026-12-23",
    headline: "Downloaded a project as a ZIP? Now you can send your changes back.",
    highlights: [
      {
        icon: "repo",
        title: "ZIP downloads connect to GitHub",
        body: "Choose a folder you downloaded from GitHub as a ZIP and GitEasy finds the project it came from and the version it matches. No file is changed: whatever you edited shows up as your changes.",
      },
      {
        icon: "sparkle",
        title: "Send my changes",
        body: "On the Sync screen, send your commits to the project as a pull request. If you cannot change the project yourself, GitEasy makes your own copy (a fork) first and sends them from there.",
      },
      {
        icon: "bolt",
        title: "Much faster model downloads",
        body: "The commit-message models now download from GitHub over several connections at once, with Hugging Face as the backup. The small model takes about half a minute on a good connection instead of many minutes.",
      },
    ],
  },
  {
    version: "1.1.0",
    date: "2026-12-19",
    headline: "Commit messages written on your computer, one line for every file.",
    highlights: [
      {
        icon: "sparkle",
        title: "A line for every file",
        body: "Commit now opens a dialog with a line for each file you ticked. Press Generate and a small AI model writes a fuller description of each change, which you can edit or have written again.",
      },
      {
        icon: "shield",
        title: "It runs on your computer",
        body: "The model works offline on your CPU, so your code never leaves the machine. Pick GitEasy Commit 1.5B for the most accurate lines or 0.5B for speed, under Settings → Commit messages.",
      },
      {
        icon: "bolt",
        title: "Only while it is needed",
        body: "The model starts when you press Generate and stops when it has been idle for the time you choose, when GitEasy is minimised, and when it closes, so the memory comes back.",
      },
      {
        icon: "brush",
        title: "Easier to read",
        body: "Slightly larger text, bigger tick boxes, a sidebar you can drag wider or narrower, and a clearer start-up guide.",
      },
    ],
  },
  {
    version: "1.0.2",
    date: "2026-09-01",
    headline: "Better commit messages, and GitEasy remembers where you were.",
    highlights: [
      {
        icon: "sparkle",
        title: "Commit messages worth keeping",
        body: "GitEasy now reads what actually changed — what was added, removed or renamed, and whether the new lines look like a repair — and drafts several genuinely different messages from it. \"Suggest another\" steps through them instantly instead of handing back the same sentence.",
      },
      {
        icon: "repo",
        title: "Picks up where you left off",
        body: "Closing GitEasy, or shutting the machine down, no longer means finding your project again. It reopens on the same project and the same screen. You can switch this off under Settings → Git.",
      },
      {
        icon: "bolt",
        title: "Updates install themselves",
        body: "New versions are downloaded in the background and applied when you next restart — no more going back to the releases page. An indicator appears in the top bar, Settings gets a dot, and the command palette can check on demand. Every update is signed and verified before installing, and automatic downloading can be switched off under Settings → About.",
      },
      {
        icon: "brush",
        title: "This window",
        body: "Every update now says what changed, so a new version is never a mystery.",
      },
    ],
  },
  {
    version: "1.0.1",
    date: "2026-09-01",
    headline: "The window no longer stops answering while it works.",
    highlights: [
      {
        icon: "bolt",
        title: "No more freezing",
        body: "Every Git and GitHub operation now runs off the thread that draws the window, so GitEasy keeps responding no matter what is happening underneath.",
      },
      {
        icon: "bolt",
        title: "Projects open immediately",
        body: "The connection dialog appears the moment you pick a folder, and the rest fills in behind it. GitHub screens each load on their own, so one slow request no longer holds up the others.",
      },
      {
        icon: "brush",
        title: "Two smaller fixes",
        body: "\"Location on this computer\" opens the right folder on Windows, and choosing a custom accent colour stays inside the settings page instead of opening a separate window.",
      },
    ],
  },
];
