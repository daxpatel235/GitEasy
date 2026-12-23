import { useEffect, useState, type ReactNode } from "react";
import { Button } from "./Button";
import { Modal } from "./ui/Modal";
import { Badge } from "./ui/Badge";
import { TextField } from "./ui/Field";
import { Explain } from "./Explain";
import { CheckIcon, FolderIcon, GitHubIcon } from "./Icons";
import { toAppError } from "@/services";
import type { ConnectResult, OriginGuess } from "@/types/git";

interface ConnectDownloadModalProps {
  /** The folder that turned out not to be a Git project. */
  path: string;
  signedIn: boolean;
  /** Which GitHub project the folder probably came from. Changes nothing. */
  guess: () => Promise<OriginGuess[]>;
  /** Link the folder to `project`, keeping every file as it is. */
  connect: (project: string, version: string | null) => Promise<ConnectResult>;
  onConnected: (result: ConnectResult) => void;
  onNewProject: () => void;
  onCancel: () => void;
}

/** `owner/name` from a GitHub link or a bare `owner/name`, or null. */
function projectFromInput(input: string): string | null {
  const text = input.trim().replace(/\.git$/, "").replace(/\/+$/, "");
  const link = /^(?:https?:\/\/)?(?:www\.)?github\.com[/:]([\w.-]+)\/([\w.-]+)/i.exec(text);
  if (link) return `${link[1]}/${link[2]}`;
  const ssh = /^git@github\.com:([\w.-]+)\/([\w.-]+)$/i.exec(text);
  if (ssh) return `${ssh[1]}/${ssh[2]}`;
  const bare = /^([\w.-]+)\/([\w.-]+)$/.exec(text);
  return bare ? `${bare[1]}/${bare[2]}` : null;
}

const PASTE = "__paste__";

/**
 * For a folder that came from GitHub as a ZIP rather than a clone.
 *
 * A downloaded ZIP has the files but none of the history, so there is nothing
 * to push and no way to send changes back. This finds the project it came
 * from, links the folder to it, and works out which version it is — so the
 * person's own edits show up as changes, ready to commit and send. No file in
 * the folder is touched.
 */
export function ConnectDownloadModal({
  path,
  signedIn,
  guess,
  connect,
  onConnected,
  onNewProject,
  onCancel,
}: ConnectDownloadModalProps) {
  const [guesses, setGuesses] = useState<OriginGuess[] | null>(null);
  const [choice, setChoice] = useState<string>(PASTE);
  const [pasted, setPasted] = useState("");
  const [connecting, setConnecting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const folderName = path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;

  useEffect(() => {
    let live = true;
    guess()
      .then((found) => {
        if (!live) return;
        setGuesses(found);
        const best = found.at(0);
        if (best) setChoice(best.slug);
      })
      .catch(() => {
        // Guessing is only a convenience: the link box below still works.
        if (live) setGuesses([]);
      });
    return () => {
      live = false;
    };
  }, [guess]);

  const chosen = guesses?.find((g) => g.slug === choice) ?? null;
  const project = choice === PASTE ? projectFromInput(pasted) : choice;

  async function run() {
    if (!project) return;
    setConnecting(true);
    setError(null);
    try {
      onConnected(await connect(project, chosen?.version ?? null));
    } catch (failure) {
      setError(toAppError(failure).message);
    } finally {
      setConnecting(false);
    }
  }

  return (
    <Modal
      title="Connect this folder to GitHub"
      icon={<FolderIcon className="h-6 w-6" />}
      busy={connecting}
      onClose={onCancel}
      width="md"
      subtitle={
        <>
          <span className="font-mono text-[13px] text-content">{folderName}</span> is not a Git
          project yet. If you downloaded it from GitHub as a ZIP, GitEasy can link it back to the
          project it came from. Every file stays exactly as it is: whatever you changed shows up as
          your changes, ready to send. <Explain term="clone" />
        </>
      }
      footer={
        <>
          <Button onClick={onCancel} disabled={connecting} className="flex-1">
            Cancel
          </Button>
          <Button
            variant="primary"
            className="flex-1"
            disabled={!project || connecting}
            onClick={() => void run()}
          >
            {connecting ? "Connecting…" : "Connect"}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <div className="flex flex-col gap-2">
          <span className="text-[13px] font-medium text-content">Where did it come from?</span>

          {guesses === null ? (
            <p className="rounded-lg border border-line px-3 py-4 text-[13px] text-muted">
              Looking for the project in the folder{signedIn ? " and in your GitHub account" : ""}…
            </p>
          ) : (
            <div className="overflow-hidden rounded-lg border border-line">
              {guesses.map((g) => (
                <Choice
                  key={g.slug}
                  selected={choice === g.slug}
                  onSelect={() => setChoice(g.slug)}
                  disabled={connecting}
                >
                  <span className="flex flex-wrap items-center gap-2">
                    <GitHubIcon className="h-[13px] w-[13px] flex-none text-muted" />
                    <span className="truncate font-mono text-[13px] font-medium">{g.slug}</span>
                    {g.version && <Badge tone="accent">Version {g.version}</Badge>}
                  </span>
                  <span className="mt-[2px] block text-[12px] text-faint">{g.reason}</span>
                </Choice>
              ))}

              <Choice
                selected={choice === PASTE}
                onSelect={() => setChoice(PASTE)}
                disabled={connecting}
              >
                <span className="text-[13px] font-medium">
                  {guesses.length === 0 ? "Paste the project's link" : "Somewhere else"}
                </span>
                <span className="mt-[2px] block text-[12px] text-faint">
                  {guesses.length === 0
                    ? "Nothing in the folder says where it came from."
                    : "Paste the link of the GitHub page you downloaded it from."}
                </span>
              </Choice>
            </div>
          )}
        </div>

        {choice === PASTE && guesses !== null && (
          <TextField
            label="Project link"
            value={pasted}
            onChange={setPasted}
            mono
            autoFocus
            disabled={connecting}
            placeholder="https://github.com/owner/project"
            hint={
              pasted.trim().length > 0 && !projectFromInput(pasted)
                ? "That does not look like a GitHub project link. Copy it from the browser's address bar on the project's page."
                : "The page you clicked Download ZIP on."
            }
          />
        )}

        {connecting && (
          <p className="text-[12.5px] leading-relaxed text-muted">
            Downloading the project&rsquo;s history and finding the version that matches your
            files. A big project can take a minute.
          </p>
        )}

        {error && (
          <p className="rounded-lg border border-deleted/40 bg-deleted/10 px-3 py-[10px] text-[13px] leading-relaxed text-deleted">
            {error} Nothing in the folder was changed.
          </p>
        )}

        <p className="text-[12.5px] leading-relaxed text-muted">
          Is this your own new work, not a download?{" "}
          <button
            type="button"
            onClick={onNewProject}
            disabled={connecting}
            className="font-medium text-accent hover:underline disabled:opacity-50"
          >
            Start a new project instead
          </button>
        </p>
      </div>
    </Modal>
  );
}

function Choice({
  selected,
  onSelect,
  disabled,
  children,
}: {
  selected: boolean;
  onSelect: () => void;
  disabled: boolean;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      role="radio"
      aria-checked={selected}
      onClick={onSelect}
      disabled={disabled}
      className={`flex w-full items-start gap-3 px-3 py-[10px] text-left transition-colors hover:bg-surface-alt disabled:opacity-60 [&:not(:first-child)]:border-t [&:not(:first-child)]:border-line-soft ${selected ? "bg-accent/10" : ""}`}
    >
      <span
        className={`mt-[2px] grid h-[16px] w-[16px] flex-none place-items-center rounded-full border ${
          selected ? "border-accent bg-accent text-accent-ink" : "border-line"
        }`}
      >
        {selected && <CheckIcon className="h-[10px] w-[10px]" />}
      </span>
      <span className="min-w-0 flex-1">{children}</span>
    </button>
  );
}
