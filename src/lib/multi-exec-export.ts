// Formats multi-server command outcomes into a single plain-text report for
// clipboard copy or .txt file export. Kept separate from MultiExecView so
// export changes stay isolated from other multi-exec features.
import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./backend";
import { errorText } from "./errors";
import { dateLocale, t, tn } from "./locale";
import { formatDuration, outcomeStatusLabel, summarize, type ServerOutcome } from "./multi-exec";
import type { SshServerConfig } from "./types";

export interface MultiExecExportInput {
  command: string;
  outcomes: readonly ServerOutcome[];
  servers: readonly SshServerConfig[];
  generatedAt?: Date;
}

/** Formats all server outcomes into a single plain-text document with clear failure markers. */
export function formatMultiExecExport({
  command,
  outcomes,
  servers,
  generatedAt = new Date(),
}: MultiExecExportInput): string {
  const labelOf = (id: string) => servers.find((s) => s.id === id)?.label ?? id;
  const failedCount = outcomes.filter((o) => o.status !== "ok").length;
  const summaryBase = summarize([...outcomes]);
  const summary =
    failedCount > 0 ? `${summaryBase} (${tn("multiExec.exportFailures", failedCount)})` : summaryBase;
  const dateText = generatedAt.toLocaleString(dateLocale());

  const lines: string[] = [
    t("multiExec.exportHeaderCommand", { command }),
    t("multiExec.exportHeaderDate", { date: dateText }),
    t("multiExec.exportHeaderSummary", { summary }),
    t("multiExec.exportReviewNotice"),
  ];

  for (const outcome of outcomes) {
    const label = labelOf(outcome.serverId);
    const statusText = outcomeStatusLabel(outcome.status);
    const parts: string[] = [label];
    if (outcome.status !== "ok") parts.push(`[${t("multiExec.exportFailedTag")}]`);
    parts.push(statusText);
    if (outcome.exitStatus !== null) parts.push(t("multiExec.exitCode", { code: outcome.exitStatus }));
    parts.push(formatDuration(outcome.durationMs));

    lines.push("", `=== ${parts.join(" — ")} ===`);
    if (outcome.truncated) lines.push(`[${t("multiExec.outputTruncated")}]`);
    if (outcome.output) {
      const body = outcome.status === "unavailable" ? errorText(outcome.output) : outcome.output;
      lines.push(body.replace(/\r\n/g, "\n").trimEnd());
    } else {
      lines.push(t("multiExec.noOutput"));
    }
  }

  return `${lines.join("\n")}\n`;
}

/** Local date and time for a file name: YYYYMMDD-HHMMSS. */
export function fileStamp(date: Date): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return [
    date.getFullYear(),
    pad(date.getMonth() + 1),
    pad(date.getDate()),
    "-",
    pad(date.getHours()),
    pad(date.getMinutes()),
    pad(date.getSeconds()),
  ].join("");
}

/** Safe default filename independent of the command text (which may contain sensitive arguments). */
export function defaultMultiExecExportFilename(generatedAt: Date = new Date()): string {
  return `pharos-command-${fileStamp(generatedAt)}.txt`;
}

/** Copies the formatted report to the clipboard. Returns true on success. */
export async function copyMultiExecExport(content: string): Promise<boolean> {
  if (!navigator.clipboard?.writeText) return false;
  try {
    await navigator.clipboard.writeText(content);
    return true;
  } catch {
    return false;
  }
}

/** Saves the report to a .txt file via native dialog in Tauri, or browser download in preview. */
export async function saveMultiExecExport(
  content: string,
  suggestedName: string = defaultMultiExecExportFilename(),
): Promise<string | null> {
  if (!isTauriRuntime()) {
    if (typeof document === "undefined" || typeof URL === "undefined" || !URL.createObjectURL) {
      return suggestedName;
    }
    const blob = new Blob([content], { type: "text/plain;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    try {
      const link = document.createElement("a");
      link.href = url;
      link.download = suggestedName;
      document.body.appendChild(link);
      link.click();
      link.remove();
    } finally {
      URL.revokeObjectURL(url);
    }
    return suggestedName;
  }
  return invoke<string | null>("export_multi_exec_results", { content, suggestedName });
}
