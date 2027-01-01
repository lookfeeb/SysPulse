import { describe, expect, it } from "vitest";
import { clientStatus, pendingReview, clientEnabled } from "./islandMonitor";
import type { OverlayConfig } from "@/bindings";

const monitor = { ready: true, last: [0, 1, 0, 0, 0], date: 0, failures: 0, limits: 0, retries: 0 };
describe("island callback status", () => {
  it("keeps authorization separate from receipt and honors disabled callbacks", () => {
    const review = { total: 14, trusted: 12, disabled: 1 };
    expect(pendingReview(review)).toBe(1);
    expect(clientStatus(monitor, 0, true, review)).toBe("等待授权 1 项 · 1 项已禁用");
    expect(clientStatus(monitor, 0, true, { ...review, trusted: 13 })).toBe("已信任 · 1 项已禁用 · 等待新事件");
    expect(clientStatus(monitor, 1, true)).toContain("已连接");
    expect(clientStatus({ ...monitor, ready: false }, 1, true)).toContain("连接异常");
    expect(clientStatus(monitor, 1, false)).toBe("未配置");
  });
  it("requires explicit Copilot opt-in for existing installations", () => {
    const cfg = { islandOptions: {} } as OverlayConfig;
    expect(clientEnabled(cfg,"hookCopilot")).toBe(false);
    expect(clientEnabled(cfg,"hookClaude")).toBe(true);
    cfg.islandOptions = { hookCopilot: "1" };
    expect(clientEnabled(cfg,"hookCopilot")).toBe(true);
  });
});
