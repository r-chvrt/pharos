import { writable } from "svelte/store";

interface Toast {
  id: number;
  kind: "success" | "error";
  text: string;
}

export const toasts = writable<Toast[]>([]);
let nextId = 0;

export function notify(kind: Toast["kind"], text: string) {
  toasts.update((items) => [
    ...items.filter((item) => item.text !== text || item.kind !== kind).slice(-2),
    { id: ++nextId, kind, text },
  ]);
}

export function dismiss(id: number) {
  toasts.update((items) => items.filter((item) => item.id !== id));
}
