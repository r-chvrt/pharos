// Safety net for errors nobody handled: a rejected `void promise` or an exception
// thrown from an event handler. They are logged once with a readable message and
// kept in a short in-memory list, instead of vanishing (rejections) or being
// reported twice. Nothing leaves the machine and nothing is stored on disk.
import { errorText } from "./errors";

export const MAX_RECENT_ERRORS = 20;

export interface CaughtError {
  kind: "rejection" | "exception";
  message: string;
  at: number;
}

interface ErrorLog {
  error: (...data: unknown[]) => void;
}

const recent: CaughtError[] = [];

/** Errors caught by the net, oldest first (at most MAX_RECENT_ERRORS). */
export function recentErrors(): readonly CaughtError[] {
  return recent;
}

function messageOf(reason: unknown): string {
  try {
    return errorText(reason) || String(reason);
  } catch {
    return String(reason);
  }
}

function remember(entry: CaughtError) {
  recent.push(entry);
  if (recent.length > MAX_RECENT_ERRORS) recent.splice(0, recent.length - MAX_RECENT_ERRORS);
}

/**
 * Installs the listeners on `target` (the window). Returns a function that removes them.
 * Installing twice on the same target is a no-op.
 */
export function installGlobalErrorNet(
  target: EventTarget = window,
  log: ErrorLog = console,
  now: () => number = Date.now,
): () => void {
  const marked = target as EventTarget & { __pharosErrorNet?: () => void };
  if (marked.__pharosErrorNet) return marked.__pharosErrorNet;

  const onRejection = (event: Event) => {
    const reason = (event as PromiseRejectionEvent).reason;
    const entry: CaughtError = { kind: "rejection", message: messageOf(reason), at: now() };
    remember(entry);
    // Our own log replaces the browser's generic "Uncaught (in promise)" line.
    event.preventDefault();
    log.error("[pharos] unhandled rejection:", entry.message, reason);
  };
  const onError = (event: Event) => {
    const error = event as ErrorEvent;
    // Resource load failures (img, script) are not ErrorEvents with a message.
    if (!("message" in error) || !error.message) return;
    const entry: CaughtError = { kind: "exception", message: messageOf(error.error ?? error.message), at: now() };
    remember(entry);
    log.error("[pharos] uncaught exception:", entry.message, error.error ?? "");
  };

  target.addEventListener("unhandledrejection", onRejection);
  target.addEventListener("error", onError);
  const remove = () => {
    target.removeEventListener("unhandledrejection", onRejection);
    target.removeEventListener("error", onError);
    delete marked.__pharosErrorNet;
  };
  marked.__pharosErrorNet = remove;
  return remove;
}
