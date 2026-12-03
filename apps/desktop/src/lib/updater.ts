import { useSyncExternalStore } from "react";
import { relaunch } from "@tauri-apps/api/process";
import {
  checkUpdate,
  installUpdate,
  onUpdaterEvent,
} from "@tauri-apps/api/updater";
import { isTauriRuntime } from "@/lib/tauri";

export type UpdateStatus =
  | "idle"
  | "checking"
  | "available"
  | "downloading"
  | "ready"
  | "up_to_date"
  | "error";

export interface UpdateState {
  status: UpdateStatus;
  version: string | null;
  notes: string | null;
  error: string | null;
}

let state: UpdateState = {
  status: "idle",
  version: null,
  notes: null,
  error: null,
};

const listeners = new Set<() => void>();
let backgroundStarted = false;

function setState(patch: Partial<UpdateState>) {
  state = { ...state, ...patch };
  for (const listener of listeners) listener();
}

export function useUpdaterState(): UpdateState {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => state,
  );
}

/**
 * VS Code-style background check: silently checks on startup and downloads/stages
 * any available update so the next restart opens the new version.
 */
export function initBackgroundUpdater(): () => void {
  if (!isTauriRuntime() || backgroundStarted) return () => {};
  backgroundStarted = true;
  let unlisten: (() => void) | undefined;

  void onUpdaterEvent(({ error, status }) => {
    if (status === "ERROR") {
      setState({ status: "error", error: error ?? "Update failed." });
    } else if (status === "PENDING") {
      setState({ status: "downloading", error: null });
    } else if (status === "DONE") {
      setState({ status: "ready", error: null });
    }
  }).then((fn) => {
    unlisten = fn;
  });

  void checkAndInstall({ silent: true });

  return () => {
    unlisten?.();
  };
}

export async function checkAndInstall(options?: { silent?: boolean }) {
  if (!isTauriRuntime()) {
    if (!options?.silent) {
      setState({
        status: "error",
        error: "Updates are only available in the desktop application.",
      });
    }
    return;
  }
  if (state.status === "checking" || state.status === "downloading") return;

  setState({ status: "checking", error: null });
  try {
    const { shouldUpdate, manifest } = await checkUpdate();
    if (!shouldUpdate) {
      setState({
        status: options?.silent ? "idle" : "up_to_date",
        version: null,
        notes: null,
      });
      return;
    }

    setState({
      status: "downloading",
      version: manifest?.version ?? null,
      notes: manifest?.body ?? null,
    });
    await installUpdate();
    setState({ status: "ready" });
  } catch (err) {
    setState({
      status: options?.silent ? "idle" : "error",
      error: options?.silent
        ? null
        : err instanceof Error
          ? err.message
          : String(err),
    });
  }
}

export async function restartToUpdate() {
  if (isTauriRuntime()) {
    await relaunch();
  }
}
