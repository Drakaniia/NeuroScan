import { useSyncExternalStore } from "react";
import { checkUpdate } from "@tauri-apps/api/updater";
import { isTauriRuntime } from "@/lib/tauri";

export type UpdateStatus =
  | "idle"
  | "checking"
  | "available"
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
 * Checks silently on startup. Installing happens in Rust when the app closes
 * (quit_guard.rs): on Windows an install ends the running process.
 */
export function initBackgroundUpdater(): () => void {
  if (!isTauriRuntime() || backgroundStarted) return () => {};
  backgroundStarted = true;
  void checkForUpdate({ silent: true });
  return () => {};
}

export async function checkForUpdate(options?: { silent?: boolean }) {
  if (!isTauriRuntime()) {
    if (!options?.silent) {
      setState({
        status: "error",
        error: "Updates are only available in the desktop application.",
      });
    }
    return;
  }
  if (state.status === "checking") return;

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
      status: "available",
      version: manifest?.version ?? null,
      notes: manifest?.body ?? null,
    });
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
