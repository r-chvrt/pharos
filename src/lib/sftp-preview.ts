// Enriched SFTP text preview helpers: size cap check, JSON pretty-printing,
// and line-numbered search for long text files.
import { dateLocale } from "./locale";
import type { RemoteEntry } from "./files";

/** Maximum file size accepted by the inline preview (1 MiB, matches backend cap). */
export const MAX_PREVIEW_BYTES = 1024 * 1024;

export interface PreviewLine {
  lineNumber: number;
  text: string;
}

export interface PreviewSearchResult {
  lines: PreviewLine[];
  totalLines: number;
  matchedLines: number;
}

export function isJsonPath(path: string): boolean {
  return path.toLowerCase().endsWith(".json");
}

/** True when the remote file size is known and exceeds the 1 MiB preview limit. */
export function isTooLargeForPreview(entry: Pick<RemoteEntry, "size">): boolean {
  return entry.size !== null && entry.size > MAX_PREVIEW_BYTES;
}

/**
 * Formats valid JSON with 2-space indentation. Returns `{ formatted: text, valid: false }`
 * when the text is truncated or not valid JSON.
 */
export function formatJsonPreview(text: string, truncated = false): { formatted: string; valid: boolean } {
  if (truncated) return { formatted: text, valid: false };
  try {
    return { formatted: JSON.stringify(JSON.parse(text), null, 2), valid: true };
  } catch {
    return { formatted: text, valid: false };
  }
}

/** Splits text into 1-based numbered lines and filters by locale-aware substring match. */
export function searchPreviewLines(text: string, query: string): PreviewSearchResult {
  const raw = text.replace(/\r\n/g, "\n").replace(/\n$/, "").split("\n");
  const all: PreviewLine[] = raw.map((line, idx) => ({ lineNumber: idx + 1, text: line }));
  const loc = dateLocale();
  const needle = query.trim().toLocaleLowerCase(loc);
  if (!needle) {
    return { lines: all, totalLines: all.length, matchedLines: all.length };
  }
  const filtered = all.filter((line) => line.text.toLocaleLowerCase(loc).includes(needle));
  return { lines: filtered, totalLines: all.length, matchedLines: filtered.length };
}

/** Formats numbered lines into a single plain-text block for fast rendering in one `<pre>`. */
export function formatNumberedLines(lines: PreviewLine[]): string {
  if (lines.length === 0) return "";
  const width = String(lines[lines.length - 1].lineNumber).length;
  return lines
    .map((line) => `${String(line.lineNumber).padStart(width, " ")} │ ${line.text}`)
    .join("\n");
}
