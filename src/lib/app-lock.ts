// Optional password lock of the console window. The backend keeps only an Argon2id hash in
// the system vault and refuses console commands while locked; this module is the interface
// side: status, unlock, password changes, and the inactivity timer of the auto-lock.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { isTauriRuntime } from "./backend";
import type { MessageKey } from "./i18n";

export interface LockStatus {
  /** A password is set. */
  enabled: boolean;
  locked: boolean;
}

export const LOCK_EVENT = "pharos://lock";
/** Minutes of inactivity; 0 = never. Mirrors `pharos_core::app_lock::AUTO_LOCK_CHOICES`. */
export const AUTO_LOCK_CHOICES = [0, 1, 5, 15, 30, 60] as const;
export const MIN_PASSWORD_CHARS = 8;
const AUTO_LOCK_KEY = "pharos.lock.autoMinutes";

/** Remembered per machine; never by default. */
export function readAutoLockMinutes(storage: Pick<Storage, "getItem"> = localStorage): number {
  const minutes = Number(storage.getItem(AUTO_LOCK_KEY));
  return (AUTO_LOCK_CHOICES as readonly number[]).includes(minutes) ? minutes : 0;
}

export function writeAutoLockMinutes(minutes: number, storage: Pick<Storage, "setItem"> = localStorage): void {
  storage.setItem(AUTO_LOCK_KEY, String(minutes));
}

export function shouldAutoLock(lastActivityMs: number, nowMs: number, minutes: number): boolean {
  return minutes > 0 && nowMs - lastActivityMs >= minutes * 60_000;
}

/** Checked before sending; the backend checks the length again. */
export function newPasswordProblem(next: string, confirm: string): MessageKey | null {
  if (Array.from(next).length < MIN_PASSWORD_CHARS) return "settings.security.minLength";
  if (next !== confirm) return "settings.security.mismatch";
  return null;
}

// Browser preview only: a labeled demo lock, kept in memory, never stored.
const preview = { password: null as string | null, locked: false, listeners: new Set<(s: LockStatus) => void>() };
function previewStatus(): LockStatus {
  const status = { enabled: preview.password !== null, locked: preview.locked };
  for (const listener of preview.listeners) listener(status);
  return status;
}

export const appLockApi = {
  status(): Promise<LockStatus> {
    if (!isTauriRuntime()) return Promise.resolve({ enabled: preview.password !== null, locked: preview.locked });
    return invoke<LockStatus>("app_lock_status");
  },
  lockNow(): Promise<LockStatus> {
    if (!isTauriRuntime()) {
      if (preview.password === null) return Promise.reject(new Error("lock_not_set"));
      preview.locked = true;
      return Promise.resolve(previewStatus());
    }
    return invoke<LockStatus>("app_lock_now");
  },
  unlock(password: string): Promise<LockStatus> {
    if (!isTauriRuntime()) {
      if (password !== preview.password) return Promise.reject(new Error("lock_wrong_password"));
      preview.locked = false;
      return Promise.resolve(previewStatus());
    }
    return invoke<LockStatus>("app_unlock", { password });
  },
  /** Sets or changes the password (`current` when one is set), or removes it (`next` = null). */
  set(current: string | null, next: string | null): Promise<LockStatus> {
    if (!isTauriRuntime()) {
      if (preview.password !== null && current !== preview.password) return Promise.reject(new Error("lock_wrong_password"));
      preview.password = next;
      if (next === null) preview.locked = false;
      return Promise.resolve(previewStatus());
    }
    return invoke<LockStatus>("app_lock_set", { current, newPassword: next });
  },
  async onChange(callback: (status: LockStatus) => void): Promise<() => void> {
    if (!isTauriRuntime()) {
      preview.listeners.add(callback);
      return () => preview.listeners.delete(callback);
    }
    return listen<LockStatus>(LOCK_EVENT, (event) => callback(event.payload));
  },
};
