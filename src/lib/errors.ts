// Backend errors arrive as `code`, `code: detail`, or a view object
// `{ code, detail?, fingerprint?, expected? }`. The code is translated with
// `errors.<code>`; the detail is a raw value (name, path, library message).
import type { MessageKey } from "./i18n";
import { hasMessage, t } from "./locale";

const CODED = /^([a-z][a-z0-9_]*)(?::\s([\s\S]*))?$/;
const LABELLED = /^(.+): ([a-z][a-z0-9_]*)$/;

interface ErrorView {
  code: string;
  detail?: string | null;
  fingerprint?: string | null;
  expected?: string | null;
}

function isView(err: unknown): err is ErrorView {
  return typeof err === "object" && err !== null && typeof (err as ErrorView).code === "string";
}

/** True when `errors.<path>` exists in the dictionary. */
function hasErrorMessage(path: string): boolean {
  return hasMessage(`errors.${path}`);
}

function describe(path: string, detail?: string, extra: Record<string, string> = {}): string {
  const shownDetail = detail ? errorText(detail) : "";
  const key = `errors.${path}` as MessageKey;
  const raw = t(key, { ...extra });
  if (raw.includes("{detail}")) return t(key, { ...extra, detail: shownDetail });
  return shownDetail ? `${raw} (${shownDetail})` : raw;
}

/** One readable sentence for any backend error, in the interface language. */
export function errorText(err: unknown): string {
  if (isView(err)) {
    const extra = { fingerprint: err.fingerprint ?? "", expected: err.expected ?? "" };
    // `unknown` (from toCodedError) carries the raw message as detail, not a code.
    if (err.code === "unknown") return err.detail ? errorText(err.detail) : t("errors.unknown", { code: "?" });
    if (hasErrorMessage(err.code)) return describe(err.code, err.detail ?? undefined, extra);
    return err.detail ? errorText(err.detail) : t("errors.unknown", { code: err.code });
  }
  const text = (err instanceof Error ? err.message : String(err)).trim();
  const coded = CODED.exec(text);
  if (coded && hasErrorMessage(coded[1])) return describe(coded[1], coded[2]);
  // `label: code`, as in import errors for one server or source.
  const labelled = LABELLED.exec(text);
  if (labelled && hasErrorMessage(labelled[2])) {
    return t("errors.labelled", { label: labelled[1], message: describe(labelled[2]) });
  }
  return text;
}

/** Message for a code of one area (`alias`, `multiExec`, `docker`), else the generic text. */
export function areaErrorText(area: "alias" | "multiExec" | "docker", err: unknown, params?: Record<string, string | number>): string {
  const text = isView(err) ? err.code : (err instanceof Error ? err.message : String(err)).trim();
  const code = CODED.exec(text)?.[1];
  if (code && hasErrorMessage(`${area}.${code}`)) return t(`errors.${area}.${code}` as MessageKey, params);
  return errorText(err);
}

/** `{ code, detail }` from any backend error, for views that keep a structured error. */
export function toCodedError(err: unknown): { code: string; detail: string | null } {
  if (isView(err)) return { code: err.code, detail: err.detail ?? null };
  const text = (err instanceof Error ? err.message : String(err)).trim();
  const coded = CODED.exec(text);
  // A bare word that is no known code stays a raw message.
  return coded && hasErrorMessage(coded[1])
    ? { code: coded[1], detail: coded[2] ?? null }
    : { code: "unknown", detail: text };
}
