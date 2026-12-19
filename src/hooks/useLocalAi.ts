import { useEffect, useSyncExternalStore } from "react";
import { gitService } from "@/services";
import { toAppError } from "@/services/shared";
import type { DownloadProgress, LocalAiStatus } from "@/types/git";

/**
 * The local commit-message model: installed or not, switched on or not, and
 * any download in progress.
 *
 * Held outside React so the commit dialog and Settings share one download: one
 * started in the dialog keeps reporting its progress in Settings after the
 * dialog closes, and vice versa.
 */
interface LocalAiState {
  status: LocalAiStatus | null;
  downloading: boolean;
  /** The models this download was asked for (empty: the one Generate uses). */
  downloadingModels: string[];
  progress: DownloadProgress | null;
  /** The last download or removal problem, in plain words. */
  error: string | null;
}

let state: LocalAiState = {
  status: null,
  downloading: false,
  downloadingModels: [],
  progress: null,
  error: null,
};
const listeners = new Set<() => void>();

function update(patch: Partial<LocalAiState>) {
  state = { ...state, ...patch };
  listeners.forEach((listener) => listener());
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export async function refreshLocalAi(): Promise<LocalAiStatus | null> {
  try {
    const status = await gitService.getLocalAiStatus();
    update({ status });
    return status;
  } catch {
    return null;
  }
}

/**
 * Download the engine (if needed) and `models` by id — the model Generate
 * uses when none are given. Resolves true once they are installed.
 */
export async function downloadLocalAi(models?: string[]): Promise<boolean> {
  if (state.downloading) return false;
  update({ downloading: true, downloadingModels: models ?? [], error: null, progress: null });
  // Show which rows are downloading straight away, not on the next poll.
  void refreshLocalAi();

  try {
    await gitService.downloadLocalAi(models ?? null, (progress) => update({ progress }));
    update({ downloading: false, downloadingModels: [], progress: null });
    await refreshLocalAi();
    return true;
  } catch (error) {
    update({ downloading: false, downloadingModels: [], error: toAppError(error).message });
    await refreshLocalAi();
    return false;
  }
}

/** Use this downloaded model for Generate from now on. */
export async function setLocalAiModel(id: string) {
  try {
    await gitService.setLocalAiModel(id);
    update({ error: null });
  } catch (error) {
    update({ error: toAppError(error).message });
  }
  await refreshLocalAi();
}

/** Delete one downloaded model. */
export async function removeLocalAiModel(id: string): Promise<boolean> {
  try {
    await gitService.removeLocalAiModel(id);
    update({ error: null });
    await refreshLocalAi();
    return true;
  } catch (error) {
    update({ error: toAppError(error).message });
    return false;
  }
}

export async function pauseLocalAiDownload() {
  await gitService.cancelLocalAiDownload().catch(() => undefined);
}

export async function removeLocalAi(): Promise<boolean> {
  try {
    await gitService.removeLocalAi();
    update({ error: null });
    await refreshLocalAi();
    return true;
  } catch (error) {
    update({ error: toAppError(error).message });
    return false;
  }
}

export async function setLocalAiEnabled(enabled: boolean) {
  await gitService.setLocalAiEnabled(enabled).catch(() => undefined);
  await refreshLocalAi();
}

export async function setLocalAiIdle(seconds: number) {
  await gitService.setLocalAiIdle(seconds).catch(() => undefined);
  await refreshLocalAi();
}

export function useLocalAi(): LocalAiState {
  const snapshot = useSyncExternalStore(subscribe, () => state);

  useEffect(() => {
    void refreshLocalAi();
  }, []);

  return snapshot;
}
