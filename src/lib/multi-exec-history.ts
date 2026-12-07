import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./backend";
import { dateLocale, t, tn } from "./locale";
import type { OutcomeStatus } from "./multi-exec";

export const HISTORY_RETENTION_CHOICES = [0, 1, 7, 30, 90] as const;

export interface HistoryOutcome {
  serverId: string;
  serverLabel: string;
  status: OutcomeStatus;
  exitStatus: number | null;
  output: string;
  truncated: boolean;
  durationMs: number;
}

export interface HistoryEntry {
  id: string;
  timestampUnix: number;
  command: string;
  loadShellConfig: boolean;
  outcomes: HistoryOutcome[];
}

export interface HistorySnapshot {
  entries: HistoryEntry[];
  retentionDays: number;
  lastSkippedSecret: boolean;
}

export function retentionLabel(days: number): string {
  if (days === 0) return t("multiExecHistory.retentionOff");
  return tn("multiExecHistory.retentionDays", days);
}

export function formatHistoryDate(timestampUnix: number): string {
  return new Date(timestampUnix * 1000).toLocaleString(dateLocale(), {
    dateStyle: "short",
    timeStyle: "short",
  });
}

// Browser preview state (never persisted; mirrors the backend contract).
let previewState: HistorySnapshot = {
  entries: [
    {
      id: "preview-1",
      timestampUnix: Math.floor(Date.now() / 1000) - 3600,
      command: "uptime",
      loadShellConfig: false,
      outcomes: [
        {
          serverId: "demo-1",
          serverLabel: "arcturus",
          status: "ok",
          exitStatus: 0,
          output: "18:04:12 up 14 days, 2 users, load average: 0.12, 0.10, 0.08\n",
          truncated: false,
          durationMs: 41,
        },
      ],
    },
  ],
  retentionDays: 30,
  lastSkippedSecret: false,
};

export function resetPreviewHistory(next?: Partial<HistorySnapshot>): void {
  previewState = {
    entries: next?.entries ?? [],
    retentionDays: next?.retentionDays ?? 30,
    lastSkippedSecret: next?.lastSkippedSecret ?? false,
  };
}

export const historyApi = {
  async list(): Promise<HistorySnapshot> {
    if (!isTauriRuntime()) return { ...previewState, entries: [...previewState.entries] };
    return invoke<HistorySnapshot>("multi_exec_history_list");
  },

  async setRetention(days: number): Promise<HistorySnapshot> {
    if (!isTauriRuntime()) {
      const clamped = Math.max(0, Math.min(90, Math.trunc(days)));
      const cutoff = Math.floor(Date.now() / 1000) - clamped * 86_400;
      previewState = {
        retentionDays: clamped,
        entries: clamped === 0 ? [] : previewState.entries.filter((e) => e.timestampUnix >= cutoff),
        lastSkippedSecret: clamped === 0 ? false : previewState.lastSkippedSecret,
      };
      return { ...previewState, entries: [...previewState.entries] };
    }
    return invoke<HistorySnapshot>("multi_exec_history_set_retention", { days });
  },

  async deleteEntry(entryId: string): Promise<HistorySnapshot> {
    if (!isTauriRuntime()) {
      previewState = {
        ...previewState,
        entries: previewState.entries.filter((e) => e.id !== entryId),
      };
      return { ...previewState, entries: [...previewState.entries] };
    }
    return invoke<HistorySnapshot>("multi_exec_history_delete", { entryId });
  },

  async clear(): Promise<HistorySnapshot> {
    if (!isTauriRuntime()) {
      previewState = { ...previewState, entries: [], lastSkippedSecret: false };
      return { ...previewState, entries: [] };
    }
    return invoke<HistorySnapshot>("multi_exec_history_clear");
  },
};
