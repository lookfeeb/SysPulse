import type { IslandRule } from "@/bindings";

export const durations = [3000, 4800, 8000, 15000];

export function changeDuration(rules: IslandRule[], source: string, durationMs: number) {
  const rest = rules.filter(rule => rule.source !== source);
  return durationMs ? [...rest, { source, durationMs }] : rest;
}
