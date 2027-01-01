import type { CodexReview, OverlayConfig } from "@/bindings";

export const clients = [
  ["Codex", "hookCodex"],
  ["Claude Code", "hookClaude"],
  ["Gemini CLI", "hookGemini"],
  ["Antigravity", "hookAgy"],
  ["VS Code Copilot", "hookCopilot"],
] as const;

export function clientEnabled(config: OverlayConfig, key: string) {
  const choice = config.islandOptions?.[key];
  return choice == null ? key !== "hookCopilot" : choice === "1";
}

export function pendingReview(review?: CodexReview | null) {
  return review ? Math.max(0, review.total - review.trusted - review.disabled) : 0;
}
export type Monitor = {
  ready: boolean;
  last: number[];
  date: number;
  failures: number;
  limits: number;
  retries: number;
};
export function totals(m: Monitor) {
  return "今日失败 " + m.failures + " · 限流 " + m.limits + " · 重试 " + m.retries;
}
export function clientStatus(m: Monitor | undefined, index: number, configured: boolean,
  review?: CodexReview | null) {
  if (!configured) return "未配置";
  if (!m && !review) return "等待接收端";
  const time = m?.last[index];
  const labels = [];
  if (index === 0 && review) {
    const pending = pendingReview(review);
    if (review.disabled === review.total) return "Codex 已禁用";
    if (pending) labels.push("等待授权 " + pending + " 项");
    else if (!time) labels.push("已信任");
    if (review.disabled) labels.push(review.disabled + " 项已禁用");
  }
  if (m && !m.ready) labels.push("连接异常，重试中");
  else if (time) labels.push("已连接 · 最近 " + new Date(time).toLocaleTimeString("zh-CN", { hour12: false }));
  else if (index === 0 && !review) labels.push("授权状态未知");
  else if (index !== 0 || !pendingReview(review)) labels.push("等待新事件");
  return labels.join(" · ");
}
