import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./backend";

// Opt-in update indicator: off by default, at most one check a day, nothing downloaded.

export const UPDATE_CHECK_EVENT = "pharos:update-check";
const ENABLED_KEY = "pharos.updateCheck.enabled";
const LAST_KEY = "pharos.updateCheck.last";
export const CHECK_INTERVAL_MS = 24 * 60 * 60 * 1000;

export interface UpdateStatus {
  current: string;
  latest: string;
  updateAvailable: boolean;
}

export interface LastCheck {
  checkedAt: number;
  status: UpdateStatus;
}

export function readUpdateCheckEnabled(storage: Pick<Storage, "getItem"> = localStorage): boolean {
  return storage.getItem(ENABLED_KEY) === "1";
}

export function writeUpdateCheckEnabled(enabled: boolean, storage: Pick<Storage, "setItem" | "removeItem"> = localStorage) {
  if (enabled) storage.setItem(ENABLED_KEY, "1");
  else {
    storage.removeItem(ENABLED_KEY);
    storage.removeItem(LAST_KEY);
  }
  if (typeof window !== "undefined") window.dispatchEvent(new Event(UPDATE_CHECK_EVENT));
}

export function readLastCheck(storage: Pick<Storage, "getItem"> = localStorage): LastCheck | null {
  try {
    const value = JSON.parse(storage.getItem(LAST_KEY) ?? "null") as LastCheck | null;
    const status = value?.status;
    if (
      typeof value?.checkedAt !== "number" ||
      typeof status?.current !== "string" ||
      typeof status.latest !== "string" ||
      typeof status.updateAvailable !== "boolean"
    ) {
      return null;
    }
    return value;
  } catch {
    return null;
  }
}

export function writeLastCheck(check: LastCheck, storage: Pick<Storage, "setItem"> = localStorage) {
  storage.setItem(LAST_KEY, JSON.stringify(check));
}

/** A new check is due after a day, or when the clock went backwards. */
export function isCheckDue(last: LastCheck | null, now: number): boolean {
  if (!last) return true;
  return now - last.checkedAt >= CHECK_INTERVAL_MS || now < last.checkedAt;
}

/**
 * Badge to show from the last check. A stored result from an older Pharos
 * (the app was updated since) is ignored until the next check.
 */
export function pendingUpdate(last: LastCheck | null, runningVersion: string | null): UpdateStatus | null {
  if (!last?.status.updateAvailable) return null;
  if (runningVersion && last.status.current !== runningVersion) return null;
  return last.status;
}

export const updateApi = {
  async check(): Promise<UpdateStatus> {
    if (!isTauriRuntime()) return { current: "0.0.0", latest: "0.0.0", updateAvailable: false };
    return invoke<UpdateStatus>("check_for_update");
  },
  async openReleasePage(): Promise<void> {
    if (!isTauriRuntime()) {
      window.open("https://github.com/r-chvrt/pharos/releases/latest", "_blank", "noopener");
      return;
    }
    await invoke("open_release_page");
  },
};

export interface CheckDeps {
  check: () => Promise<UpdateStatus>;
  storage: Pick<Storage, "getItem" | "setItem">;
  now: () => number;
  notify: () => void;
}

const defaultDeps = (): CheckDeps => ({
  check: () => updateApi.check(),
  storage: localStorage,
  now: () => Date.now(),
  notify: () => window.dispatchEvent(new Event(UPDATE_CHECK_EVENT)),
});

let inFlight: Promise<LastCheck> | null = null;

/**
 * Runs a check now and stores it. Concurrent calls (settings toggle and console
 * timer) share one request; a result arriving after the option was turned off
 * is not stored.
 */
export function checkNow(deps: CheckDeps = defaultDeps()): Promise<LastCheck> {
  if (inFlight) return inFlight;
  inFlight = (async () => {
    try {
      const status = await deps.check();
      const check = { checkedAt: deps.now(), status };
      if (readUpdateCheckEnabled(deps.storage)) {
        writeLastCheck(check, deps.storage);
        deps.notify();
      }
      return check;
    } finally {
      inFlight = null;
    }
  })();
  return inFlight;
}
