import type { OverlayConfig } from "@/bindings";

export interface Notice {
  reminder?: boolean;
  session?: string;
  /** Live Codex Stop excerpt. Never copy into the persisted reminder body. */
  reply?: string;
  toast?:string;
  icon?:string;
  paired?: { coding: Notice; windows: Notice };
  kind: "windows" | "coding" | "preview" | "local";
  source: string;
  title: string;
  body: string;
  at: number;
}

export function isWechat(n: Notice) {
  return n.kind === "windows" && /^(微信|微信电脑版|wechat|weixin|(?:wechat|weixin) for windows)$/i.test(n.source.trim());
}

export function noticeDuration(n: Notice, cfg?: OverlayConfig) {
  return cfg?.noticeRules?.find(r => r.source === sourceKey(n))?.durationMs ?? cfg?.noticeDurationMs ?? 4800;
}

export function sourceKey(n: Notice) {
  return n.kind + ":" + n.source;
}

export function showBanner(n: Notice, cfg: OverlayConfig) {
  return n.kind === "preview" || !(cfg.mutedSources?.includes(sourceKey(n))
    || (n.paired && cfg.mutedSources?.includes(sourceKey(n.paired.windows))));
}

// Only offer a shortcut to a unique, already pinned application. Never
// interpret the contents of a notification as a path or a launch command.
export function noticePin(n: Notice, pins: readonly string[]) {
  if (n.kind === "preview" || n.kind === "local") return;
  const source = n.source.trim().toLowerCase();
  if (!source || source === "windows") return;
  const names = isWechat(n) ? ["wechat", "weixin"]
    : source === "microsoft onedrive" ? ["onedrive"]
    : source === "claude code" ? ["claude", "claude code"] : [source];
  const matches = pins.filter(id => id.endsWith(".exe") && names.includes(id.slice(0, -4).toLowerCase()));
  return matches.length === 1 ? matches[0] : undefined;
}

export const levels=["低","普通","重要","紧急"];
export function priority(n:Notice,cfg?:OverlayConfig) {
  if(cfg?.islandOptions?.priority==="0")return 1;
  const custom=cfg?.islandOptions?.["priority."+sourceKey(n)];
  if(custom && /^[0-3]$/.test(custom))return Number(custom);
  if(n.kind==="coding" && /等待确认|失败|异常/.test(n.title))return 3;
  if(n.kind==="local" || n.kind==="coding" && /不足|耗尽/.test(n.title))return 2;
  return 1;
}
// Routine messages still enter the inbox during a blocking coding event.
// Explicit user priorities, reminders and system warnings retain their rules.
export function quietDuringTask(n: Notice, cfg: OverlayConfig, blocked: boolean) {
  return blocked && n.kind === "windows" && !n.reminder &&
    cfg.islandOptions?.priority !== "0" && priority(n,cfg) < 2;
}
export function enqueue(queue:Notice[],n:Notice,cfg?:OverlayConfig) {
  const old=queue.findIndex(item=>sourceKey(item)===sourceKey(n) && priority(item,cfg)===priority(n,cfg));
  if(old>=0)queue[old]=n;
  else queue.push(n);
  return queue.sort((a,b)=>priority(b,cfg)-priority(a,cfg)).slice(0,16);
}
