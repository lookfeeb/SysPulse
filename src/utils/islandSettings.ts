import type { IslandRule, OverlayConfig } from "@/bindings";

export const durations = [3000, 4800, 8000, 15000];

export function changeDuration(rules: IslandRule[], source: string, durationMs: number) {
  const rest = rules.filter(rule => rule.source !== source);
  return durationMs ? [...rest, { source, durationMs }] : rest;
}

export function sceneSuppresses(cfg: OverlayConfig | undefined, smartQuiet: boolean,
  notice: { kind: string; source: string }) {
  if (notice.kind === "preview" || (!smartQuiet && cfg?.scene !== "game")) return false;
  const exceptions = cfg?.islandOptions?.exceptions ?? "";
  return !exceptions.split(/[,，]/).some(s => s.trim().toLowerCase() === notice.source.toLowerCase());
}
