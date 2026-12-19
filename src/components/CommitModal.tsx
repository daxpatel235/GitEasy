import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Button } from "./Button";
import { Modal } from "./ui/Modal";
import { Explain } from "./Explain";
import { ModelList } from "./ModelList";
import {
  CheckIcon,
  ChevronDownIcon,
  ChevronRightIcon,
  PencilIcon,
  RefreshIcon,
  SparkleIcon,
  WarningIcon,
} from "./Icons";
import { gitService } from "@/services";
import { toAppError } from "@/services/shared";
import { setLocalAiEnabled, useLocalAi } from "@/hooks/useLocalAi";
import {
  STATUS_LETTER,
  type ChangedFile,
  type DescribeEvent,
  type EngineState,
  type FileStatus,
  type Repository,
} from "@/types/git";

const STATUS_COLOR: Record<FileStatus, string> = {
  modified: "text-modified",
  added: "text-added",
  deleted: "text-deleted",
  renamed: "text-modified",
  untracked: "text-faint",
  conflicted: "text-deleted",
};

type RowState = "waiting" | "writing" | "done";
/** Who wrote the line: the model, the diff facts, or the person. */
type RowSource = "model" | "facts" | "you";

interface Row {
  text: string;
  /** The line from the diff facts — shown while waiting, used if needed. */
  draft: string;
  state: RowState;
  source: RowSource;
}

const EMPTY_ROW: Row = { text: "", draft: "", state: "waiting", source: "facts" };

/** What goes into the commit for one file. */
function finalLine(row: Row): string {
  if (row.source === "you") return row.text.trim();
  if (row.state === "done") return (row.text || row.draft).trim();
  // Still being written when Commit was pressed: the diff facts are complete
  // and true, a half-written sentence is not.
  return row.draft.trim();
}

/**
 * The message exactly as Git will store it and GitHub will show it: one
 * `path: description` line per file and nothing else. Git takes the first line
 * as the title, which is why the files are ordered biggest change first.
 */
function buildMessage(files: ChangedFile[], rows: Record<string, Row>): string {
  return files
    .map((file) => {
      const row = rows[file.path];
      const line = row ? finalLine(row) : "";
      return line ? `${file.path}: ${line}` : null;
    })
    .filter((line): line is string => line !== null)
    .join("\n");
}

/** Biggest change first, so the title GitHub shows is the change that matters. */
function byChurn(a: ChangedFile, b: ChangedFile): number {
  return b.additions + b.deletions - (a.additions + a.deletions) || a.path.localeCompare(b.path);
}

/** Rows a run left unfinished fall back to their diff-facts line. */
function settle(rows: Record<string, Row>): Record<string, Row> {
  let changed = false;
  const next: Record<string, Row> = {};
  for (const [path, row] of Object.entries(rows)) {
    if (row.state !== "done" && row.source !== "you") {
      next[path] = { ...row, state: "done", text: row.draft, source: "facts" };
      changed = true;
    } else {
      next[path] = row;
    }
  }
  return changed ? next : rows;
}

interface CommitModalProps {
  repo: Repository;
  /** The ticked files. */
  files: ChangedFile[];
  /**
   * Generate with the model as soon as the dialog opens. Off (the default):
   * the dialog opens with lines from the diff, and the model starts only when
   * Generate is clicked.
   */
  autoWrite: boolean;
  /** A commit is in progress. */
  busy: boolean;
  onCancel: () => void;
  onCommit: (message: string) => void;
}

/**
 * The commit dialog.
 *
 * It opens at once with a line for every ticked file taken from the diff —
 * no model involved. Generate starts the local model and streams a better
 * line into each row. The commit message is those lines and nothing else.
 * Every line can be edited or written again, and Commit is available at any
 * moment — a line still being written falls back to what the diff says.
 */
export function CommitModal({
  repo,
  files,
  autoWrite,
  busy,
  onCancel,
  onCommit,
}: CommitModalProps) {
  const ai = useLocalAi();

  // The files as they were when the dialog opened, biggest change first, so a
  // background refresh never reshuffles rows under the cursor.
  const [snapshot] = useState(() => [...files].sort(byChurn));

  const [rows, setRows] = useState<Record<string, Row>>(() =>
    Object.fromEntries(snapshot.map((f) => [f.path, { ...EMPTY_ROW }])),
  );
  const rowsRef = useRef(rows);
  rowsRef.current = rows;

  const [engine, setEngine] = useState<{ state: EngineState; message: string | null } | null>(
    null,
  );
  const [running, setRunning] = useState(false);
  const [regenerating, setRegenerating] = useState<string | null>(null);
  const [editing, setEditing] = useState<string | null>(null);
  const [setupDismissed, setSetupDismissed] = useState(false);
  const [showPreview, setShowPreview] = useState(false);
  /** Generate has run in this dialog (the button then says "Generate again"). */
  const [generated, setGenerated] = useState(false);
  /** Generate was clicked without the model downloaded: show how to get it. */
  const [wantSetup, setWantSetup] = useState(false);
  /** The model list, opened from the model button next to Generate. */
  const [showModels, setShowModels] = useState(false);

  /** Each run's number; events and endings from an older run are ignored. */
  const runId = useRef(0);
  const mounted = useRef(true);

  /* ---------------------------------------------------------------------- */
  /* Streaming                                                               */
  /* ---------------------------------------------------------------------- */

  const patchRow = useCallback((path: string, change: (row: Row) => Row) => {
    setRows((prev) => {
      const row = prev[path];
      // Once the person has typed in a row, nothing overwrites it.
      if (!row || row.source === "you") return prev;
      return { ...prev, [path]: change(row) };
    });
  }, []);

  const handle = useCallback(
    (event: DescribeEvent, id: number, draftsOnly = false) => {
      if (!mounted.current || id !== runId.current) return;
      // The instant diff-only lines report the engine "off" — true for that
      // run, but not something to show: the model has simply not been asked.
      if (draftsOnly && event.type === "engine") return;

      switch (event.type) {
        case "drafts":
          setRows((prev) => {
            const next = { ...prev };
            for (const file of event.files) {
              const row = next[file.path];
              if (!row || row.source === "you") continue;
              next[file.path] = { ...row, draft: file.description, state: "waiting", text: "" };
            }
            return next;
          });
          break;
        case "engine":
          setEngine({ state: event.state, message: event.message });
          break;
        case "fileStart":
          patchRow(event.path, (row) => ({ ...row, state: "writing", text: "" }));
          break;
        case "fileText":
          patchRow(event.path, (row) => ({ ...row, text: row.text + event.text }));
          break;
        case "fileDone":
          patchRow(event.path, (row) => ({
            ...row,
            state: "done",
            text: event.description,
            source: event.source,
          }));
          break;
        case "finished":
          break;
      }
    },
    [patchRow],
  );

  /** The lines the diff alone gives — instant, and the model is not started. */
  const writeDrafts = useCallback(async () => {
    const id = ++runId.current;
    try {
      await gitService.describeChanges(repo, snapshot, { useModel: false }, (event) =>
        handle(event, id, true),
      );
    } catch {
      // Rows stay empty; Generate or typing fills them.
    } finally {
      if (id === runId.current && mounted.current) setRows((prev) => settle(prev));
    }
  }, [repo, snapshot, handle]);

  /** Generate: write every line the person has not written themselves. */
  const writeAll = useCallback(
    async (fresh = false) => {
      const id = ++runId.current;
      setRunning(true);
      setGenerated(true);
      setEngine(null);

      try {
        await gitService.describeChanges(
          repo,
          snapshot,
          { fresh, useModel: true },
          (event) => handle(event, id),
        );
      } catch (error) {
        if (id === runId.current && mounted.current) {
          setEngine({ state: "failed", message: toAppError(error).message });
        }
      } finally {
        if (id === runId.current && mounted.current) {
          setRunning(false);
          setRows((prev) => settle(prev));
        }
      }
    },
    [repo, snapshot, handle],
  );

  /** Write one file's line again, different from what it says now. */
  const rewriteOne = useCallback(
    async (path: string) => {
      const file = snapshot.find((f) => f.path === path);
      if (!file) return;

      const id = ++runId.current;
      setRegenerating(path);
      setEditing(null);
      setRows((prev) => {
        const row = prev[path] ?? EMPTY_ROW;
        return { ...prev, [path]: { ...row, source: "model", state: "writing", text: "" } };
      });

      // Everything already written, this file's own current line included,
      // so the new one is neither a repeat nor a copy of a neighbour.
      const avoid = Object.values(rowsRef.current)
        .map((row) => row.text.trim())
        .filter((text) => text.length > 0);

      try {
        await gitService.describeChanges(
          repo,
          [file],
          { avoid, fresh: true, useModel: true },
          (event) => handle(event, id),
        );
      } catch {
        // The row falls back to its diff-facts line below.
      } finally {
        if (id === runId.current && mounted.current) {
          setRegenerating(null);
          setRows((prev) => settle(prev));
        }
      }
    },
    [repo, snapshot, handle],
  );

  // On opening: generate straight away if Settings asks for it, otherwise
  // fill every row from the diff and leave the model stopped. Either way,
  // stop if the dialog closes first.
  useEffect(() => {
    mounted.current = true;
    if (autoWrite && ai.status?.installed !== false) void writeAll();
    else void writeDrafts();

    return () => {
      mounted.current = false;
      runId.current += 1;
      void gitService.cancelDescribe().catch(() => undefined);
    };
    // Runs once per opening; the dialog is remounted for each commit.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // A download that finishes while the dialog is open — started here or in
  // Settings — generates the lines straight away if Generate was what asked
  // for it (or Settings says to generate on opening).
  const autoWriteRef = useRef(autoWrite);
  const wasInstalled = useRef<boolean | null>(null);
  useEffect(() => {
    const now = ai.status?.installed ?? null;
    if (wasInstalled.current === false && now === true && !running && autoWriteRef.current) {
      void writeAll();
    }
    wasInstalled.current = now;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ai.status?.installed]);

  /* ---------------------------------------------------------------------- */
  /* Committing                                                              */
  /* ---------------------------------------------------------------------- */

  const message = useMemo(() => buildMessage(snapshot, rows), [snapshot, rows]);
  const canCommit = message.trim().length > 0 && !busy;

  const commit = useCallback(() => {
    if (!canCommit) return;
    // Stop writing: what is on screen now is what gets committed.
    runId.current += 1;
    void gitService.cancelDescribe().catch(() => undefined);
    onCommit(message);
  }, [canCommit, message, onCommit]);

  // Ctrl + Enter commits from anywhere in the dialog.
  const commitRef = useRef(commit);
  commitRef.current = commit;
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
        e.preventDefault();
        commitRef.current();
      }
    }
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, []);

  /* ---------------------------------------------------------------------- */
  /* Editing                                                                 */
  /* ---------------------------------------------------------------------- */

  function editRow(path: string, text: string) {
    setRows((prev) => {
      const row = prev[path] ?? EMPTY_ROW;
      return { ...prev, [path]: { ...row, text, state: "done", source: "you" } };
    });
  }

  function startEditing(path: string) {
    // Take over the row with whatever it shows right now.
    setRows((prev) => {
      const row = prev[path] ?? EMPTY_ROW;
      const shown = row.source === "you" ? row.text : finalLine(row);
      return { ...prev, [path]: { ...row, text: shown, state: "done", source: "you" } };
    });
    setEditing(path);
  }

  /* ---------------------------------------------------------------------- */
  /* What the dialog shows                                                   */
  /* ---------------------------------------------------------------------- */

  const status = ai.status;
  const modelUsable = !!status && status.supported && status.installed && status.enabled !== false;
  const doneCount = Object.values(rows).filter((r) => r.state === "done").length;

  const showSetup =
    !setupDismissed &&
    !!status &&
    status.supported &&
    !status.installed &&
    status.enabled !== false &&
    (engine?.state === "missing" || ai.downloading || wantSetup);

  /** Generate: start the model, or say how to get it first. */
  function generate() {
    autoWriteRef.current = true;
    if (status && status.supported && status.enabled === false) {
      void setLocalAiEnabled(true).then(() => writeAll());
      return;
    }
    if (status && status.supported && !status.installed) {
      setSetupDismissed(false);
      setWantSetup(true);
      return;
    }
    void writeAll(generated);
  }

  return (
    <Modal
      title={`Commit ${snapshot.length} ${snapshot.length === 1 ? "file" : "files"}`}
      icon={<CheckIcon className="h-6 w-6" />}
      busy={busy}
      onClose={onCancel}
      width="lg"
      subtitle={
        // Plain inline text, so the `?` sits at the end of the sentence instead
        // of wrapping onto a line of its own.
        <span>
          On <span className="font-mono text-[13px] text-content">{repo.branch}</span>. One line
          per file, biggest change first; GitHub shows the first line as the title. Nothing
          leaves your computer until you push.
          <span className="ml-[6px] inline-flex align-[-2px]">
            <Explain term="commit" />
          </span>
        </span>
      }
      footer={
        <>
          <Button onClick={onCancel} disabled={busy} className="flex-1">
            Cancel
          </Button>
          <Button
            variant="primary"
            onClick={commit}
            disabled={!canCommit}
            data-autofocus
            className="flex-[1.6]"
          >
            <CheckIcon className="h-[16px] w-[16px]" />
            {busy
              ? "Committing…"
              : `Commit ${snapshot.length} ${snapshot.length === 1 ? "file" : "files"}`}
            <span className="ml-1 hidden text-[12px] font-normal opacity-70 sm:inline">
              Ctrl + Enter
            </span>
          </Button>
        </>
      }
    >
      {/* --- Where the lines come from ---------------------------------- */}
      {showSetup && status ? (
        <SetupCard
          onDismiss={() => setSetupDismissed(true)}
          onTurnOff={() => {
            setSetupDismissed(true);
            void setLocalAiEnabled(false);
          }}
        />
      ) : (
        <EngineLine
          engine={engine}
          running={running}
          modelName={status?.modelName ?? "the local model"}
          done={doneCount}
          total={snapshot.length}
          onWrite={generate}
          onRetry={() => void writeAll()}
          onTurnOn={() => {
            void setLocalAiEnabled(true).then(() => writeAll());
          }}
        />
      )}

      {/* --- One line per file -------------------------------------------- */}
      <section className="flex flex-col gap-2">
        <div className="flex items-center gap-2">
          <span className="text-2xs font-semibold uppercase tracking-[0.07em] text-faint">
            Description
          </span>
          <span className="text-2xs text-faint">— a line for each file</span>
          {/* Which model Generate uses; opens the list of both. */}
          {status?.supported && status.enabled !== false && (
            <button
              type="button"
              onClick={() => setShowModels((v) => !v)}
              aria-expanded={showModels}
              title="Choose the model Generate uses"
              className="ml-auto inline-flex items-center gap-[6px] rounded-md border border-line px-[9px] py-[4px] text-[12.5px] text-muted transition-colors hover:bg-surface-alt hover:text-content"
            >
              <span className={`h-[7px] w-[7px] rounded-full ${status.installed ? "bg-added" : "bg-line"}`} />
              {status.modelName}
              <ChevronDownIcon
                className={`h-[12px] w-[12px] transition-transform ${showModels ? "rotate-180" : ""}`}
              />
            </button>
          )}
          {/* Generate: the only thing that starts the model. */}
          <button
            type="button"
            onClick={generate}
            disabled={running || regenerating !== null || !status?.supported}
            title={
              !status?.supported
                ? "The local model needs a 64-bit Windows or Linux PC, or an Apple-silicon Mac"
                : modelUsable
                  ? generated
                    ? "Write every line again (lines you typed are kept)"
                    : `Start ${status.modelName} and write a line for each file`
                  : "Download the local model first"
            }
            className={`${status?.supported && status.enabled !== false ? "" : "ml-auto "}inline-flex items-center gap-[6px] rounded-md bg-accent px-[11px] py-[5px] text-[12.5px] font-semibold text-accent-ink shadow-sm transition-colors hover:bg-accent-hover disabled:opacity-40`}
          >
            {running ? (
              <RefreshIcon className="h-[13px] w-[13px] animate-spin" />
            ) : (
              <SparkleIcon className="h-[13px] w-[13px]" />
            )}
            {running ? "Generating…" : generated ? "Generate again" : "Generate"}
          </button>
        </div>

        {showModels && !showSetup && <ModelList compact />}

        <div className="max-h-[min(44vh,400px)] overflow-y-auto rounded-lg border border-line">
          {snapshot.map((file, index) => (
            <FileRow
              key={file.path}
              file={file}
              row={rows[file.path] ?? EMPTY_ROW}
              first={index === 0}
              editing={editing === file.path}
              regenerating={regenerating === file.path}
              canRegenerate={modelUsable && !running && regenerating === null}
              onEdit={() => startEditing(file.path)}
              onChange={(text) => editRow(file.path, text)}
              onDoneEditing={() => setEditing(null)}
              onRegenerate={() => void rewriteOne(file.path)}
            />
          ))}
        </div>
      </section>

      {/* --- Exactly what will be committed ------------------------------- */}
      <section className="flex flex-col gap-2">
        <button
          type="button"
          onClick={() => setShowPreview((v) => !v)}
          aria-expanded={showPreview}
          className="inline-flex w-fit items-center gap-[5px] text-xs text-muted transition-colors hover:text-content"
        >
          <ChevronRightIcon
            className={`h-[14px] w-[14px] transition-transform duration-150 ${showPreview ? "rotate-90" : ""}`}
          />
          Preview the message as GitHub will show it
        </button>
        {showPreview && (
          <pre className="max-h-[200px] overflow-auto whitespace-pre-wrap rounded-md border border-line-soft bg-surface-alt px-3 py-[10px] font-mono text-[12px] leading-relaxed text-content">
            {message || "(empty)"}
          </pre>
        )}
      </section>
    </Modal>
  );
}

/* -------------------------------------------------------------------------- */
/* Pieces                                                                      */
/* -------------------------------------------------------------------------- */

function FileRow({
  file,
  row,
  first,
  editing,
  regenerating,
  canRegenerate,
  onEdit,
  onChange,
  onDoneEditing,
  onRegenerate,
}: {
  file: ChangedFile;
  row: Row;
  first: boolean;
  editing: boolean;
  regenerating: boolean;
  canRegenerate: boolean;
  onEdit: () => void;
  onChange: (text: string) => void;
  onDoneEditing: () => void;
  onRegenerate: () => void;
}) {
  const sourceLabel =
    row.source === "you"
      ? "Written by you"
      : row.source === "model"
        ? "Written by the local model, checked against this file's diff"
        : "Written from what the diff shows";

  return (
    <div className={`px-4 py-[10px] ${first ? "" : "border-t border-line-soft"}`}>
      <div className="flex items-center gap-3">
        <span
          className={`w-[15px] flex-none text-center font-mono text-[13.5px] font-bold ${STATUS_COLOR[file.status]}`}
        >
          {STATUS_LETTER[file.status]}
        </span>
        <span className="min-w-0 flex-1 truncate font-mono text-[13.5px]" title={file.path}>
          {file.path}
        </span>
        <span className="flex-none font-mono text-[13px] font-semibold tabular-nums text-faint">
          {file.additions > 0 && <span className="text-added">+{file.additions}</span>}
          {file.deletions > 0 && <span className="text-deleted"> −{file.deletions}</span>}
        </span>
        <RowButton label={editing ? "Done" : "Edit this line"} onClick={editing ? onDoneEditing : onEdit}>
          {editing ? <CheckIcon className="h-3 w-3" /> : <PencilIcon className="h-3 w-3" />}
        </RowButton>
        <RowButton
          label={canRegenerate ? "Write this line again" : "Needs the local model"}
          onClick={onRegenerate}
          disabled={!canRegenerate}
        >
          <RefreshIcon className={`h-3 w-3 ${regenerating ? "animate-spin" : ""}`} />
        </RowButton>
      </div>

      <div className="mt-[5px] pl-[26px]" title={editing ? undefined : sourceLabel}>
        {editing ? (
          <LineEditor value={row.text} onChange={onChange} onDone={onDoneEditing} />
        ) : row.state === "writing" ? (
          <p className="text-[13px] leading-relaxed text-content">
            {row.text.trimStart()}
            <span className="ml-[1px] inline-block h-[13px] w-[2px] translate-y-[2px] animate-caret bg-accent" />
          </p>
        ) : row.state === "waiting" ? (
          <p className="text-[13px] leading-relaxed text-faint">
            {row.draft || "Waiting…"}
          </p>
        ) : row.text.trim() ? (
          <p className="text-[13px] leading-relaxed text-content">
            {row.text}
            {row.source === "you" && (
              <span className="ml-2 text-2xs text-faint">edited</span>
            )}
          </p>
        ) : (
          <p className="text-[13px] italic text-faint">No description — listed without one</p>
        )}
      </div>
    </div>
  );
}

function RowButton({
  label,
  onClick,
  disabled,
  children,
}: {
  label: string;
  onClick: () => void;
  disabled?: boolean;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      title={label}
      aria-label={label}
      className="grid h-[24px] w-[24px] flex-none place-items-center rounded-[5px] border border-line-soft text-muted transition-colors hover:border-line hover:bg-surface-alt hover:text-content disabled:opacity-35 disabled:hover:bg-transparent"
    >
      {children}
    </button>
  );
}

/** A one-line editor that grows instead of scrolling. */
function LineEditor({
  value,
  onChange,
  onDone,
}: {
  value: string;
  onChange: (text: string) => void;
  onDone: () => void;
}) {
  const ref = useRef<HTMLTextAreaElement>(null);

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
  }, [value]);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.focus();
    el.setSelectionRange(el.value.length, el.value.length);
  }, []);

  return (
    <textarea
      ref={ref}
      value={value}
      rows={1}
      onChange={(e) => onChange(e.target.value.replace(/\n/g, " "))}
      onBlur={onDone}
      onKeyDown={(e) => {
        // Enter finishes the line; Escape too, without closing the dialog.
        if ((e.key === "Enter" && !e.ctrlKey && !e.metaKey) || e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          onDone();
        }
      }}
      placeholder="Describe what changed in this file"
      aria-label="File description"
      className="w-full resize-none overflow-hidden rounded border border-accent bg-ground px-[7px] py-[4px] text-[13px] leading-relaxed placeholder:text-faint focus:outline-none"
    />
  );
}

/**
 * Shown when Generate is clicked before any model is downloaded: both models,
 * each with what it is for, its size and a Download button. Downloading one
 * from here generates as soon as it arrives.
 */
function SetupCard({ onDismiss, onTurnOff }: { onDismiss: () => void; onTurnOff: () => void }) {
  return (
    <div className="flex flex-col gap-3 rounded-card border border-accent/40 bg-accent/[0.07] px-4 py-[13px]">
      <div className="flex items-start gap-3">
        <span className="grid h-8 w-8 flex-none place-items-center rounded-full bg-accent/20 text-accent">
          <SparkleIcon className="h-4 w-4" />
        </span>
        <div className="min-w-0 flex-1">
          <div className="text-[14.5px] font-semibold">Choose a model to download</div>
          <p className="mt-[2px] text-[13px] leading-relaxed text-muted">
            It writes the line for each file on your CPU: offline, and your code never leaves this
            computer. Until then, the lines below come from the diff.
          </p>
        </div>
      </div>

      <ModelList compact />

      <div className="flex items-center gap-2">
        <Button onClick={onDismiss} className="!px-3 !py-[6px] !text-[13px]">
          Not now
        </Button>
        <button
          type="button"
          onClick={onTurnOff}
          className="ml-auto text-xs text-faint underline-offset-2 hover:text-muted hover:underline"
        >
          Don&rsquo;t ask again
        </button>
      </div>
    </div>
  );
}

function EngineLine({
  engine,
  running,
  modelName,
  done,
  total,
  onWrite,
  onRetry,
  onTurnOn,
}: {
  engine: { state: EngineState; message: string | null } | null;
  running: boolean;
  modelName: string;
  done: number;
  total: number;
  onWrite: () => void;
  onRetry: () => void;
  onTurnOn: () => void;
}) {
  const base = "flex items-center gap-[9px] text-[13px] leading-relaxed";

  if (!engine && !running) {
    return (
      <div className={`${base} text-muted`}>
        <PencilIcon className="h-[14px] w-[14px] flex-none text-faint" />
        <span className="min-w-0 flex-1">
          These lines come from the diff. Edit them, or{" "}
          <button
            type="button"
            onClick={onWrite}
            className="font-medium text-accent underline-offset-2 hover:underline"
          >
            Generate
          </button>{" "}
          fuller ones with {modelName} on your CPU. It starts now and stops again when idle.
        </span>
      </div>
    );
  }

  if (engine?.state === "failed") {
    return (
      <div className={`${base} text-modified`}>
        <WarningIcon className="h-[14px] w-[14px] flex-none" />
        <span className="min-w-0 flex-1">
          The local model could not run{engine.message ? `: ${engine.message}` : ""}. The lines
          were written from the diff instead.
        </span>
        <button
          type="button"
          onClick={onRetry}
          className="flex-none text-xs font-medium text-accent underline-offset-2 hover:underline"
        >
          Try again
        </button>
      </div>
    );
  }

  if (engine?.state === "off") {
    return (
      <div className={`${base} text-muted`}>
        <SparkleIcon className="h-[14px] w-[14px] flex-none text-faint" />
        <span className="min-w-0 flex-1">
          Written from the diff. Auto commit messages are switched off.
        </span>
        <button
          type="button"
          onClick={onTurnOn}
          className="flex-none text-xs font-medium text-accent underline-offset-2 hover:underline"
        >
          Turn on
        </button>
      </div>
    );
  }

  if (engine?.state === "unsupported") {
    return (
      <div className={`${base} text-muted`}>
        <SparkleIcon className="h-[14px] w-[14px] flex-none text-faint" />
        Written from the diff. The local model needs a 64-bit Windows or Linux PC, or an
        Apple-silicon Mac.
      </div>
    );
  }

  if (engine?.state === "missing") {
    return (
      <div className={`${base} text-muted`}>
        <SparkleIcon className="h-[14px] w-[14px] flex-none text-faint" />
        Written from the diff. Download the local model in Settings for fuller descriptions.
      </div>
    );
  }

  if (running && (!engine || engine.state === "starting")) {
    return (
      <div className={`${base} text-muted`}>
        <RefreshIcon className="h-[14px] w-[14px] flex-none animate-spin text-accent" />
        Starting {modelName} on your CPU…
      </div>
    );
  }

  if (running) {
    return (
      <div className={`${base} text-muted`}>
        <SparkleIcon className="h-[14px] w-[14px] flex-none animate-pulse text-accent" />
        <span>
          {modelName} is writing on your CPU — {done} of {total}
        </span>
      </div>
    );
  }

  return (
    <div className={`${base} text-muted`}>
      <SparkleIcon className="h-[14px] w-[14px] flex-none text-accent" />
      {engine?.state === "ready"
        ? `Written by ${modelName} and checked against each file's diff. Edit anything before you commit.`
        : "Written from the diff. Edit anything before you commit."}
    </div>
  );
}
