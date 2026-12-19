import { SettingsRow } from "./SettingsRow";
import { Button } from "../Button";
import { Badge } from "../ui/Badge";
import { Avatar } from "@/views/HistoryView";
import { ModelList } from "../ModelList";
import {
  ArchiveIcon,
  ArrowDownIcon,
  BranchIcon,
  FolderIcon,
  ForkIcon,
  GitEasyLogo,
  GitHubIcon,
  KeyboardIcon,
  PlusIcon,
  RepoIcon,
  ShieldIcon,
  SparkleIcon,
  SyncIcon,
  TrashIcon,
  UserIcon,
} from "../Icons";
import { RELEASE_NOTES } from "@/data/releaseNotes";
import { setLocalAiEnabled, setLocalAiIdle, useLocalAi } from "@/hooks/useLocalAi";
import type { GitIdentity, Remote, Repository } from "@/types/git";
import type { GitHubAccount } from "@/types/github";

/** Injected by Vite from package.json — see vite.config.ts. */
const APP_VERSION = __APP_VERSION__;

interface RepositorySectionProps {
  repo: Repository | null;
  onChangeRepository: () => void;
  onOpenFolder: () => void;
}

export function RepositorySection({
  repo,
  onChangeRepository,
  onOpenFolder,
}: RepositorySectionProps) {
  if (!repo) {
    return (
      <EmptyNote>
        No project open yet. Choose one from the Overview screen to see its details here.
      </EmptyNote>
    );
  }

  return (
    <div className="flex flex-col gap-[6px]">
      <SettingsRow
        leading={<RowIcon><RepoIcon className="h-[15px] w-[15px]" /></RowIcon>}
        title={repo.name}
        subtitle="Project name, taken from the folder"
        interactive={false}
      />
      <SettingsRow
        leading={<RowIcon><FolderIcon className="h-[15px] w-[15px]" /></RowIcon>}
        title="Location on this computer"
        subtitle={repo.path}
        onClick={onOpenFolder}
        trailing={<TrailingHint>Open folder</TrailingHint>}
      />
      <SettingsRow
        leading={<RowIcon><BranchIcon className="h-[15px] w-[15px]" /></RowIcon>}
        title="Current branch"
        subtitle={`${repo.branch} — the main branch of this project is ${repo.defaultBranch}`}
        interactive={false}
      />
      <SettingsRow
        leading={<RowIcon><GitHubIcon className="h-[15px] w-[15px]" /></RowIcon>}
        title="GitHub"
        subtitle={repo.githubUrl ?? "No remote configured — you can still commit locally"}
        interactive={false}
        trailing={
          <Badge tone={repo.githubUrl ? "success" : "neutral"}>
            {repo.githubUrl ? "Connected" : "Local only"}
          </Badge>
        }
      />
      {repo.upstream && (
        <SettingsRow
          leading={<RowIcon><ForkIcon className="h-[15px] w-[15px]" /></RowIcon>}
          title="Forked from"
          subtitle={repo.upstream.url}
          interactive={false}
          trailing={<Badge tone="accent">Upstream</Badge>}
        />
      )}

      <SettingsRow
        leading={<RowIcon><FolderIcon className="h-[15px] w-[15px]" /></RowIcon>}
        title="Open a different project"
        subtitle="Pick another folder. This one stays exactly as it is."
        onClick={onChangeRepository}
        trailing={<TrailingHint>Change</TrailingHint>}
      />
    </div>
  );
}

export function RemotesSection({
  remotes,
  onAdd,
  onRemove,
}: {
  remotes: Remote[];
  onAdd: () => void;
  onRemove: (name: string) => void;
}) {
  return (
    <div className="flex flex-col gap-[6px]">
      <div className="settings-row">
        <p className="max-w-[62ch] text-[13.5px] leading-relaxed text-muted">
          A remote is a nickname for a server holding a copy of this project.{" "}
          <span className="font-mono text-[12.5px] text-content">origin</span> is yours — the one
          you push to. A fork usually has a second one called{" "}
          <span className="font-mono text-[12.5px] text-content">upstream</span>, pointing at the
          original project, which is what makes the Sync screen able to pull their changes in.
        </p>
      </div>

      {remotes.map((remote) => (
        <SettingsRow
          key={remote.name}
          leading={
            <RowIcon>
              {remote.role === "upstream" ? (
                <ForkIcon className="h-[15px] w-[15px]" />
              ) : (
                <GitHubIcon className="h-[15px] w-[15px]" />
              )}
            </RowIcon>
          }
          title={remote.name}
          subtitle={remote.url}
          interactive={false}
          trailing={
            <span className="flex items-center gap-2">
              <Badge tone={remote.role === "origin" ? "accent" : "neutral"}>
                {remote.role === "origin"
                  ? "Your copy"
                  : remote.role === "upstream"
                    ? "The original"
                    : "Other"}
              </Badge>
              {remote.role !== "origin" && (
                <button
                  type="button"
                  onClick={() => onRemove(remote.name)}
                  aria-label={`Remove ${remote.name}`}
                  className="rounded-md border border-line-soft p-[6px] text-muted transition-colors hover:border-deleted/50 hover:bg-deleted/10 hover:text-deleted"
                >
                  <TrashIcon className="h-[13px] w-[13px]" />
                </button>
              )}
            </span>
          }
        />
      ))}

      <SettingsRow
        leading={<RowIcon><PlusIcon className="h-[15px] w-[15px]" /></RowIcon>}
        title="Add a remote"
        subtitle="Point at another copy of this project — usually the one you forked from"
        onClick={onAdd}
        trailing={<TrailingHint>Add</TrailingHint>}
      />
    </div>
  );
}

export interface Behaviour {
  restoreSession: boolean;
  autoFetch: boolean;
  autoSuggest: boolean;
  confirmPush: boolean;
  pullBeforePush: boolean;
  conventionalCommits: boolean;
  warnOnMainBranch: boolean;
  warnOnLargeFiles: boolean;
  warnOnSecrets: boolean;
}

export const DEFAULT_BEHAVIOUR: Behaviour = {
  restoreSession: true,
  autoFetch: true,
  // Off: the model starts only when Generate is clicked.
  autoSuggest: false,
  confirmPush: true,
  pullBeforePush: true,
  conventionalCommits: true,
  warnOnMainBranch: true,
  warnOnLargeFiles: true,
  warnOnSecrets: true,
};

/**
 * Behaviour that would otherwise force the user to learn Git.
 *
 * Every toggle describes an outcome, never a command — and every one of them
 * is a guard rail somebody wished they had had.
 */
export function GitSection({
  behaviour,
  onChange,
}: {
  behaviour: Behaviour;
  onChange: (next: Behaviour) => void;
}) {
  const set = <K extends keyof Behaviour>(key: K, value: Behaviour[K]) =>
    onChange({ ...behaviour, [key]: value });

  return (
    <div className="flex flex-col gap-[6px]">
      <GroupLabel>Starting up</GroupLabel>
      <ToggleRow
        icon={<RepoIcon className="h-[15px] w-[15px]" />}
        title="Reopen my last project"
        subtitle="Opens GitEasy where you left off, with the same project and screen. Nothing is committed, pushed or pulled on the way in."
        checked={behaviour.restoreSession}
        onChange={(v) => set("restoreSession", v)}
      />

      <GroupLabel>Keeping up to date</GroupLabel>
      <ToggleRow
        icon={<SyncIcon className="h-[15px] w-[15px]" />}
        title="Check GitHub automatically"
        subtitle="Looks for new work when you open a project and every few minutes after. Nothing is changed without asking."
        checked={behaviour.autoFetch}
        onChange={(v) => set("autoFetch", v)}
      />
      <ToggleRow
        icon={<ArchiveIcon className="h-[15px] w-[15px]" />}
        title="Pull before pushing"
        subtitle="Gets other people's work first, so your push is never rejected for being out of date."
        checked={behaviour.pullBeforePush}
        onChange={(v) => set("pullBeforePush", v)}
      />

      <GroupLabel>Guard rails</GroupLabel>
      <ToggleRow
        icon={<ShieldIcon className="h-[15px] w-[15px]" />}
        title="Confirm before pushing"
        subtitle="Shows exactly what is about to become public, with the changed lines, before it goes."
        checked={behaviour.confirmPush}
        onChange={(v) => set("confirmPush", v)}
      />
      <ToggleRow
        icon={<BranchIcon className="h-[15px] w-[15px]" />}
        title="Warn when committing to the main branch"
        subtitle="Most teams expect work to happen on a branch and arrive through a pull request."
        checked={behaviour.warnOnMainBranch}
        onChange={(v) => set("warnOnMainBranch", v)}
      />
      <ToggleRow
        icon={<ArchiveIcon className="h-[15px] w-[15px]" />}
        title="Warn about very large files"
        subtitle="Files over 50 MB bloat a project's history forever and GitHub will reject files over 100 MB."
        checked={behaviour.warnOnLargeFiles}
        onChange={(v) => set("warnOnLargeFiles", v)}
      />
      <ToggleRow
        icon={<ShieldIcon className="h-[15px] w-[15px]" />}
        title="Warn about passwords and keys"
        subtitle="Scans what you are committing for things that look like credentials. Secrets stay in history forever, even if you delete the file later."
        checked={behaviour.warnOnSecrets}
        onChange={(v) => set("warnOnSecrets", v)}
      />
    </div>
  );
}

/**
 * Settings → Commit messages: how the per-file lines are written, the local
 * model, and when it runs.
 */
export function CommitMessagesSection({
  behaviour,
  onChange,
}: {
  behaviour: Behaviour;
  onChange: (next: Behaviour) => void;
}) {
  const ai = useLocalAi();
  const status = ai.status;

  return (
    <div className="flex flex-col gap-[6px]">
      <GroupLabel>Writing the lines</GroupLabel>
      <ToggleRow
        icon={<SparkleIcon className="h-[15px] w-[15px]" />}
        title="Generate as soon as the commit dialog opens"
        subtitle={
          behaviour.autoSuggest
            ? "On: opening the commit dialog starts the model and writes every line straight away."
            : "Off: the dialog opens at once with lines from the diff, and the model starts only when you click Generate."
        }
        checked={behaviour.autoSuggest}
        onChange={(v) => onChange({ ...behaviour, autoSuggest: v })}
      />

      <LocalAiRows />

      {status?.supported && status.enabled !== false && (
        <>
          <GroupLabel>Models</GroupLabel>
          <ModelList />

          <GroupLabel>Memory</GroupLabel>
          <IdleTimeline
            value={status.idleSeconds}
            onChange={(seconds) => void setLocalAiIdle(seconds)}
          />
        </>
      )}
    </div>
  );
}

/** The idle times on offer; 0 = only when GitEasy closes. Matches install.rs. */
const IDLE_STOPS: { seconds: number; label: string }[] = [
  { seconds: 15, label: "15 s" },
  { seconds: 30, label: "30 s" },
  { seconds: 60, label: "1 min" },
  { seconds: 120, label: "2 min" },
  { seconds: 300, label: "5 min" },
  { seconds: 600, label: "10 min" },
  { seconds: 0, label: "Never" },
];

const IDLE_LONG: Record<number, string> = {
  15: "15 seconds",
  30: "30 seconds",
  60: "1 minute",
  120: "2 minutes",
  300: "5 minutes",
  600: "10 minutes",
};

function idleSentence(seconds: number): string {
  if (seconds === 0) return "Kept loaded until you minimise or close GitEasy";
  return `Stops after ${IDLE_LONG[seconds] ?? `${seconds} seconds`} without use`;
}

/**
 * "Stop the model when it has been idle for …": a horizontal line with a dot
 * at every choice. Click a dot, or use the arrow keys.
 */
function IdleTimeline({ value, onChange }: { value: number; onChange: (seconds: number) => void }) {
  const index = Math.max(
    0,
    IDLE_STOPS.findIndex((s) => s.seconds === value),
  );
  const last = IDLE_STOPS.length - 1;
  const percent = (index / last) * 100;

  function move(step: number) {
    const next = IDLE_STOPS[Math.min(last, Math.max(0, index + step))];
    if (next && next.seconds !== value) onChange(next.seconds);
  }

  return (
    <div className="settings-row flex-col !items-stretch gap-4 !py-4">
      <div className="flex items-start gap-4">
        <RowIcon>
          <ClockIcon />
        </RowIcon>
        <span className="min-w-0 flex-1">
          <span className="block text-[16px] font-medium text-content">
            Stop the model when it has been idle for
          </span>
          <span className="mt-[2px] block text-[14px] leading-snug text-muted">
            {idleSentence(value)}. Short is best for memory; it loads again in a second or two.
          </span>
        </span>
        <span className="flex-none rounded-md bg-accent/15 px-[9px] py-[3px] text-[13px] font-semibold text-accent">
          {IDLE_STOPS[index]?.label}
        </span>
      </div>

      <div
        role="radiogroup"
        aria-label="Stop the model when it has been idle for"
        tabIndex={0}
        onKeyDown={(e) => {
          if (e.key === "ArrowRight" || e.key === "ArrowUp") {
            e.preventDefault();
            move(1);
          } else if (e.key === "ArrowLeft" || e.key === "ArrowDown") {
            e.preventDefault();
            move(-1);
          }
        }}
        className="rounded-md px-[14px] pb-1 pt-2"
      >
        <div className="relative h-[18px]">
          {/* The line, and the part of it up to the chosen time. */}
          <span className="absolute left-0 right-0 top-1/2 h-[3px] -translate-y-1/2 rounded-full bg-line" />
          <span
            className="absolute left-0 top-1/2 h-[3px] -translate-y-1/2 rounded-full bg-accent transition-[width] duration-200"
            style={{ width: `${percent}%` }}
          />
          {IDLE_STOPS.map((stop, i) => {
            const chosen = i === index;
            const passed = i <= index;
            return (
              <button
                key={stop.seconds}
                type="button"
                role="radio"
                aria-checked={chosen}
                aria-label={stop.label}
                tabIndex={-1}
                onClick={() => onChange(stop.seconds)}
                className="absolute top-1/2 grid h-[18px] w-[18px] -translate-x-1/2 -translate-y-1/2 place-items-center rounded-full focus-visible:ring-0 focus-visible:ring-offset-0"
                style={{ left: `${(i / last) * 100}%` }}
              >
                <span
                  className={`block rounded-full border-2 transition-all duration-200 ${
                    chosen
                      ? "h-[16px] w-[16px] border-accent bg-accent shadow-[0_0_0_4px_rgb(var(--accent)/0.18)]"
                      : passed
                        ? "h-[10px] w-[10px] border-accent bg-accent"
                        : "h-[10px] w-[10px] border-line bg-surface hover:border-accent"
                  }`}
                />
              </button>
            );
          })}
        </div>
        <div className="relative mt-[10px] h-[16px]">
          {IDLE_STOPS.map((stop, i) => (
            <button
              key={stop.seconds}
              type="button"
              tabIndex={-1}
              onClick={() => onChange(stop.seconds)}
              className={`absolute -translate-x-1/2 whitespace-nowrap text-[12px] transition-colors ${
                i === index ? "font-semibold text-content" : "text-faint hover:text-content"
              }`}
              style={{ left: `${(i / last) * 100}%` }}
            >
              {stop.label}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}

function ClockIcon() {
  return (
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={2} strokeLinecap="round" strokeLinejoin="round" className="h-[15px] w-[15px]" aria-hidden>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 7v5l3 2" />
    </svg>
  );
}

/**
 * The local models on or off. Which models are downloaded, and which one is
 * used, is the model list below it.
 */
function LocalAiRows() {
  const ai = useLocalAi();
  const status = ai.status;
  if (!status) return null;

  if (!status.supported) {
    return (
      <SettingsRow
        leading={<RowIcon><SparkleIcon className="h-[15px] w-[15px]" /></RowIcon>}
        title="Auto commit messages"
        subtitle="Needs a 64-bit Windows or Linux PC, or an Apple-silicon Mac. Lines are still written from the diff."
        interactive={false}
      />
    );
  }

  return (
    <ToggleRow
      icon={<SparkleIcon className="h-[15px] w-[15px]" />}
      title="Auto commit messages"
      subtitle="A small model on your CPU writes each file's line. Offline: your code never leaves this computer."
      checked={status.enabled !== false}
      onChange={(v) => void setLocalAiEnabled(v)}
    />
  );
}

export function AccountSection({
  account,
  busy,
  onSignIn,
  onSignOut,
  identity,
  identityWarning,
  onEditIdentity,
}: {
  account: GitHubAccount | null;
  busy: boolean;
  onSignIn: () => void;
  onSignOut: () => void;
  identity?: GitIdentity | null;
  identityWarning?: string | null;
  onEditIdentity?: () => void;
}) {
  return (
    <div className="flex flex-col gap-[6px]">
      {/*
        The Git identity comes first, because it is the one that decides whose
        name ends up on the work — and the one people are surprised by. It is
        deliberately shown as a separate thing from the GitHub sign-in below.
      */}
      {identity && (
        <>
          <GroupLabel>How your commits are signed</GroupLabel>

          <SettingsRow
            leading={<RowIcon><UserIcon className="h-[15px] w-[15px]" /></RowIcon>}
            title={identity.configured ? `${identity.name}` : "Not set yet"}
            subtitle={
              identity.configured
                ? identity.email ?? ""
                : "Git will not let you commit until it has a name and an email."
            }
            onClick={onEditIdentity}
            trailing={
              <span className="flex items-center gap-2">
                {!identity.configured && <Badge tone="warn">Needed</Badge>}
                <TrailingHint>{identity.configured ? "Change" : "Set up"}</TrailingHint>
              </span>
            }
          />

          {identityWarning && (
            <div className="settings-row">
              <p className="max-w-[62ch] text-[13px] leading-relaxed text-modified">
                {identityWarning}
              </p>
            </div>
          )}

          <div className="settings-row">
            <p className="max-w-[62ch] text-[13.5px] leading-relaxed text-muted">
              This is what Git writes into every commit you make. It is separate from signing in
              to GitHub below — that decides what GitEasy may do over the network, this decides
              whose name is on the work itself.
            </p>
          </div>

          <GroupLabel>GitHub account</GroupLabel>
        </>
      )}

      {account ? (
        <>
          <div className="settings-row">
            <Avatar name={account.name} size={38} />
            <span className="min-w-0 flex-1">
              <span className="block text-[14px] font-medium">{account.name}</span>
              <span className="mt-[1px] block font-mono text-[12.5px] text-muted">
                @{account.login}
              </span>
            </span>
            <Button onClick={onSignOut} disabled={busy} className="flex-none">
              Sign out
            </Button>
          </div>

          <div className="settings-row">
            <p className="max-w-[62ch] text-[13.5px] leading-relaxed text-muted">
              Signing in lets GitEasy read pull requests, issues and check results, and push
              without asking for a password each time. Committing and browsing history work
              without an account — those happen entirely on this computer.
            </p>
          </div>
        </>
      ) : (
        <>
          <SettingsRow
            leading={<RowIcon><GitHubIcon className="h-[15px] w-[15px]" /></RowIcon>}
            title="Sign in to GitHub"
            subtitle="Needed for pull requests, issues, checks and pushing without a password prompt"
            onClick={onSignIn}
            trailing={<TrailingHint>{busy ? "Signing in…" : "Sign in"}</TrailingHint>}
          />
          <div className="settings-row">
            <p className="max-w-[62ch] text-[13.5px] leading-relaxed text-muted">
              You do not have to. Everything that happens on this computer — committing,
              branching, history, the shelf — works with no account at all.
            </p>
          </div>
        </>
      )}
    </div>
  );
}

const SHORTCUTS: { keys: string[]; action: string; note: string }[] = [
  { keys: ["Ctrl", "K"], action: "Open the command palette", note: "Everything the app can do" },
  { keys: ["Ctrl", "Enter"], action: "Commit", note: "Opens the commit dialog; press again to commit" },
  { keys: ["Ctrl", "Shift", "P"], action: "Push", note: "Opens the confirmation first" },
  { keys: ["Ctrl", "Shift", "L"], action: "Pull", note: "Get other people's work" },
  { keys: ["Ctrl", "B"], action: "Switch branch", note: "Opens the branch picker" },
  { keys: ["Ctrl", "1…9"], action: "Jump to a screen", note: "In sidebar order" },
  { keys: ["Ctrl", "R"], action: "Refresh", note: "Re-read the project from disk" },
  { keys: ["Esc"], action: "Close a dialog", note: "Never loses what you typed" },
];

export function ShortcutsSection() {
  return (
    <div className="flex flex-col gap-[6px]">
      {SHORTCUTS.map((shortcut) => (
        <div key={shortcut.action} className="settings-row">
          <RowIcon>
            <KeyboardIcon className="h-[15px] w-[15px]" />
          </RowIcon>
          <span className="min-w-0 flex-1">
            <span className="block text-[13.5px] font-medium">{shortcut.action}</span>
            <span className="mt-[1px] block text-[12.5px] text-muted">{shortcut.note}</span>
          </span>
          <span className="flex flex-none gap-1">
            {shortcut.keys.map((key) => (
              <kbd
                key={key}
                className="rounded border border-line-soft bg-surface-alt px-[7px] py-[2px] font-mono text-[11.5px] text-muted"
              >
                {key}
              </kbd>
            ))}
          </span>
        </div>
      ))}
    </div>
  );
}

export function AboutSection({
  onReplayIntro,
  update,
}: {
  onReplayIntro?: () => void;
  /** Update controls, when the app is running as a desktop build. */
  update?: {
    supported: boolean;
    phase: string;
    version: string | null;
    automatic: boolean;
    onSetAutomatic: (next: boolean) => void;
    onCheck: () => void;
  };
}) {
  return (
    <div className="flex flex-col gap-[6px]">
      <SettingsRow
        leading={<RowIcon><GitEasyLogo className="h-[15px] w-[15px]" /></RowIcon>}
        title="GitEasy"
        subtitle={`Version ${APP_VERSION} — free, and always will be`}
        interactive={false}
      />

      {update?.supported && (
        <>
          <GroupLabel>Updates</GroupLabel>
          <ToggleRow
            icon={<ArrowDownIcon className="h-[15px] w-[15px]" />}
            title="Download updates automatically"
            subtitle="Fetches new versions in the background so they are ready when you are. Nothing is ever installed until you restart, so an update cannot interrupt what you are doing."
            checked={update.automatic}
            onChange={update.onSetAutomatic}
          />
          <SettingsRow
            leading={<RowIcon><SyncIcon className="h-[15px] w-[15px]" /></RowIcon>}
            title="Check for updates now"
            subtitle={
              update.phase === "checking"
                ? "Looking…"
                : update.phase === "available" || update.phase === "downloading"
                  ? `GitEasy ${update.version} is available`
                  : update.phase === "ready"
                    ? "Ready — restart to finish updating"
                    : "GitEasy is up to date"
            }
            onClick={update.onCheck}
            trailing={<TrailingHint>Check</TrailingHint>}
          />
        </>
      )}

      {onReplayIntro && (
        <SettingsRow
          leading={<RowIcon><SparkleIcon className="h-[15px] w-[15px]" /></RowIcon>}
          title="Show the introduction again"
          subtitle="Walk through the welcome screens from the start"
          onClick={onReplayIntro}
        />
      )}

      <div className="settings-row">
        <p className="max-w-[62ch] text-[14px] leading-relaxed text-muted">
          GitEasy is a Git client for people who have not learned Git yet — and a fast one for
          people who have. It uses the same words as every tutorial and every colleague, and
          explains each of them wherever it says them, so nothing you pick up here is wasted
          when you move to the terminal.
        </p>
      </div>

      <GroupLabel>What changed</GroupLabel>
      {RELEASE_NOTES.map((note) => (
        <div key={note.version} className="settings-row flex-col items-start gap-[6px]">
          <div className="flex items-baseline gap-2">
            <span className="font-mono text-[13px] font-semibold text-accent">{note.version}</span>
            <span className="text-2xs text-faint">
              {new Date(note.date).toLocaleDateString(undefined, {
                day: "numeric",
                month: "long",
                year: "numeric",
              })}
            </span>
          </div>
          <p className="max-w-[62ch] text-[13px] leading-relaxed text-muted">{note.headline}</p>
          <ul className="flex list-disc flex-col gap-[3px] pl-4">
            {note.highlights.map((highlight) => (
              <li key={highlight.title} className="text-[12.5px] leading-relaxed text-muted">
                <span className="text-content">{highlight.title}</span> — {highlight.body}
              </li>
            ))}
          </ul>
        </div>
      ))}
    </div>
  );
}

function GroupLabel({ children }: { children: React.ReactNode }) {
  return (
    <div className="px-1 pb-[2px] pt-3 text-2xs font-semibold uppercase tracking-[0.08em] text-faint">
      {children}
    </div>
  );
}

function RowIcon({ children }: { children: React.ReactNode }) {
  return (
    <span className="grid h-[30px] w-[30px] place-items-center rounded-lg border border-line-soft bg-surface-alt text-muted">
      {children}
    </span>
  );
}

function TrailingHint({ children }: { children: React.ReactNode }) {
  return <span className="flex-none text-xs text-muted">{children}</span>;
}

function EmptyNote({ children }: { children: React.ReactNode }) {
  return (
    <div className="settings-row">
      <p className="max-w-[58ch] text-[13px] text-muted">{children}</p>
    </div>
  );
}

function ToggleRow({
  icon,
  title,
  subtitle,
  checked,
  onChange,
}: {
  icon: React.ReactNode;
  title: string;
  subtitle: string;
  checked: boolean;
  onChange: (value: boolean) => void;
}) {
  return (
    <SettingsRow
      leading={<RowIcon>{icon}</RowIcon>}
      title={title}
      subtitle={subtitle}
      interactive={false}
      onClick={() => onChange(!checked)}
      selected={checked}
      trailing={<Switch checked={checked} />}
    />
  );
}

/** Presentational only — the parent row owns the click target. */
function Switch({ checked }: { checked: boolean }) {
  return (
    <span
      role="switch"
      aria-checked={checked}
      className={`relative inline-block h-[20px] w-[36px] flex-none rounded-full transition-colors duration-150 ${
        checked ? "bg-accent" : "bg-line"
      }`}
    >
      <span
        className={`absolute top-[3px] h-[14px] w-[14px] rounded-full transition-all duration-150 ${
          checked ? "left-[19px] bg-accent-ink" : "left-[3px] bg-faint"
        }`}
      />
    </span>
  );
}

/** Kept for callers that want the shared toggle. */
export { Switch };
