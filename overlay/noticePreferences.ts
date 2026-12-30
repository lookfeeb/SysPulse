import { isQuiet } from "../src/utils/islandTiming";
import type { OverlayConfig } from "@/bindings";

export interface Notice {
  kind: "windows" | "coding" | "preview";
  source: string;
  title: string;
  body: string;
  at: number;
}

export function sourceKey(n: Notice) {
  return n.kind + ":" + n.source;
}

export function showBanner(n: Notice, cfg: OverlayConfig) {
  return n.kind === "preview" || !(isQuiet(cfg) || cfg.mutedSources?.includes(sourceKey(n)));
}

// Only offer a shortcut to a unique, already pinned application. Never
// interpret the contents of a notification as a path or a launch command.
export function noticePin(n: Notice, pins: readonly string[]) {
  if (n.kind === "preview") return;
  const source = n.source.trim().toLowerCase();
  if (!source || source === "windows") return;
  const names = ["微信", "wechat", "weixin"].includes(source) ? ["wechat", "weixin"]
    : source === "microsoft onedrive" ? ["onedrive"]
    : source === "claude code" ? ["claude", "claude code"] : [source];
  const matches = pins.filter(id => id.endsWith(".exe") && names.includes(id.slice(0, -4).toLowerCase()));
  return matches.length === 1 ? matches[0] : undefined;
}
