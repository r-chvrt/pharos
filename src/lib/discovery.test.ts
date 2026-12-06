import { expect, test } from "bun:test";
import { mergeDiscoveredNodes } from "./discovery";
import type { DiscoveredNode } from "./types";

const discovered: DiscoveredNode[] = [
  { instance: "arcturus", hostname: "arcturus", job: "node", up: true },
  { instance: "srv-alpha", hostname: "srv-alpha", job: "node", up: true },
  { instance: "10.0.0.3:9100", hostname: "srv-beta", job: "node", up: false },
];

test("the hostname becomes the alias when it differs from the instance; offline exporters are kept", () => {
  expect(mergeDiscoveredNodes([], discovered)).toEqual([
    { instance: "arcturus", alias: null, hidden: false },
    { instance: "srv-alpha", alias: null, hidden: false },
    { instance: "10.0.0.3:9100", alias: "srv-beta", hidden: false },
  ]);
});
test("discovery preserves custom aliases, hidden nodes and missing nodes", () => {
  const existing = [
    { instance: "srv-alpha", alias: "My server", hidden: true },
    { instance: "missing", alias: "Keep", hidden: false },
  ];
  const merged = mergeDiscoveredNodes(existing, discovered);
  expect(merged[1]).toEqual(existing[0]);
  expect(merged[3]).toEqual(existing[1]);
});
