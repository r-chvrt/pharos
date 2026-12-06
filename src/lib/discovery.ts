import type { DiscoveredNode, NodeDisplayConfig } from "./types";

export function mergeDiscoveredNodes(
  current: NodeDisplayConfig[],
  discovered: DiscoveredNode[],
): NodeDisplayConfig[] {
  const remaining = new Map(current.map((node) => [node.instance, node]));
  const merged = discovered.map((node) => {
    const existing = remaining.get(node.instance);
    remaining.delete(node.instance);
    return existing ?? {
      instance: node.instance,
      alias: node.hostname !== node.instance ? node.hostname : null,
      hidden: false,
    };
  });
  return [...merged, ...remaining.values()];
}
