import {
  downloadLocalAi,
  pauseLocalAiDownload,
  removeLocalAiModel,
  setLocalAiModel,
  useLocalAi,
} from "@/hooks/useLocalAi";
import { formatSize } from "@/lib/size";
import type { LocalAiModel } from "@/types/git";
import { CheckIcon, DownloadIcon } from "./Icons";

/**
 * The models GitEasy offers, one row each: the name, what it is best for in
 * smaller type under it, its download size and memory, and one action — Use,
 * Download, or a progress bar while it downloads. Shared by Settings → Commit
 * messages and the commit dialog's model picker, so both always agree.
 */
export function ModelList({ compact = false }: { compact?: boolean }) {
  const ai = useLocalAi();
  const status = ai.status;
  if (!status || !status.supported) return null;

  const fraction =
    ai.progress && ai.progress.total > 0 ? ai.progress.received / ai.progress.total : 0;

  const isDownloading = (model: LocalAiModel) =>
    model.downloading ||
    (ai.downloading &&
      (ai.downloadingModels.length > 0 ? ai.downloadingModels.includes(model.id) : model.active));

  return (
    <div className="flex flex-col gap-2">
      <div role="radiogroup" aria-label="Commit-message model" className="flex flex-col gap-2">
        {status.models.map((model) => (
          <ModelRow
            key={model.id}
            model={model}
            compact={compact}
            downloading={isDownloading(model)}
            anotherDownloading={ai.downloading && !isDownloading(model)}
            fraction={fraction}
            phase={ai.progress?.phase ?? null}
          />
        ))}
      </div>

      {status.engineBytes > 0 && (
        <p className="px-1 text-[12.5px] text-faint">
          The first download also fetches the engine that runs the models (
          {formatSize(status.engineBytes)}, once).
        </p>
      )}
      {ai.error && !ai.downloading && (
        <p className="px-1 text-[13px] leading-relaxed text-modified">{ai.error}</p>
      )}
    </div>
  );
}

function ModelRow({
  model,
  compact,
  downloading,
  anotherDownloading,
  fraction,
  phase,
}: {
  model: LocalAiModel;
  compact: boolean;
  downloading: boolean;
  anotherDownloading: boolean;
  fraction: number;
  phase: string | null;
}) {
  const inUse = model.installed && model.active;

  return (
    <div
      role="radio"
      aria-checked={inUse}
      aria-label={model.name}
      className={`flex items-center gap-4 rounded-card border transition-colors ${
        compact ? "px-3 py-[10px]" : "px-4 py-3"
      } ${inUse ? "border-accent/60 bg-accent/[0.06]" : "border-line/70 bg-surface-raised/60"}`}
    >
      {/* The radio mark: filled for the model Generate uses. */}
      <span
        className={`grid h-[18px] w-[18px] flex-none place-items-center rounded-full border-2 ${
          inUse ? "border-accent bg-accent text-accent-ink" : "border-line"
        }`}
      >
        {inUse && <CheckIcon className="h-[10px] w-[10px]" />}
      </span>

      <span className="min-w-0 flex-1">
        <span className="flex flex-wrap items-center gap-2">
          <span className={`font-semibold text-content ${compact ? "text-[14.5px]" : "text-[15.5px]"}`}>
            {model.name}
          </span>
          {inUse && (
            <span className="rounded-full bg-accent/15 px-[7px] py-[1px] text-[11px] font-semibold text-accent">
              In use
            </span>
          )}
        </span>
        <span className={`mt-[2px] block leading-snug text-muted ${compact ? "text-[12.5px]" : "text-[13.5px]"}`}>
          {model.summary}
        </span>
        <span className="mt-[3px] block text-[12px] text-faint">
          {formatSize(model.sizeBytes)} download · {formatSize(model.memoryBytes)} of memory while it runs
        </span>

        {downloading && (
          <span className="mt-2 flex items-center gap-3">
            <span className="h-[6px] flex-1 overflow-hidden rounded-full bg-line">
              <span
                className="block h-full rounded-full bg-accent transition-[width] duration-300"
                style={{ width: `${Math.round(fraction * 100)}%` }}
              />
            </span>
            <span className="flex-none text-[12px] tabular-nums text-muted">
              {phase === "verifying"
                ? "Checking…"
                : phase === "unpacking"
                  ? "Unpacking…"
                  : `${Math.round(fraction * 100)}%`}
            </span>
          </span>
        )}
      </span>

      <span className="flex flex-none items-center gap-2">
        {downloading ? (
          <button
            type="button"
            onClick={() => void pauseLocalAiDownload()}
            className="rounded-md border border-line px-[10px] py-[5px] text-xs text-muted transition-colors hover:bg-surface-alt hover:text-content"
          >
            Pause
          </button>
        ) : model.installed ? (
          <>
            {!model.active && (
              <button
                type="button"
                onClick={() => void setLocalAiModel(model.id)}
                className="rounded-md bg-accent px-[12px] py-[5px] text-xs font-semibold text-accent-ink transition-colors hover:bg-accent-hover"
              >
                Use
              </button>
            )}
            <button
              type="button"
              onClick={() => void removeLocalAiModel(model.id)}
              title={`Delete ${model.name} from this computer`}
              className="rounded-md border border-line-soft px-[10px] py-[5px] text-xs text-muted transition-colors hover:border-deleted/50 hover:bg-deleted/10 hover:text-deleted"
            >
              Remove
            </button>
          </>
        ) : (
          <button
            type="button"
            onClick={() => void downloadLocalAi([model.id])}
            disabled={anotherDownloading}
            title={anotherDownloading ? "Another model is downloading" : undefined}
            className="inline-flex items-center gap-[6px] rounded-md border border-accent/60 px-[11px] py-[5px] text-xs font-semibold text-accent transition-colors hover:bg-accent/10 disabled:opacity-40 disabled:hover:bg-transparent"
          >
            <DownloadIcon className="h-[13px] w-[13px]" />
            Download {formatSize(model.remainingBytes || model.sizeBytes)}
          </button>
        )}
      </span>
    </div>
  );
}
