import { expect, test } from "bun:test";
import { get } from "svelte/store";
import { dismiss, notify, toasts } from "./toasts";

test("notices are bounded, deduplicated and dismissed by identity", () => {
  notify("success", "saved");
  const first = get(toasts)[0];
  notify("success", "saved");
  dismiss(first.id);
  expect(get(toasts)).toHaveLength(1);
  notify("error", "saved");
  expect(get(toasts)).toHaveLength(2);
  notify("error", "denied");
  notify("success", "copied");
  expect(get(toasts).map((toast) => toast.kind)).toEqual(["error", "error", "success"]);
  for (const { id } of get(toasts)) dismiss(id);
  expect(get(toasts)).toEqual([]);
});
