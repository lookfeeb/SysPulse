import { describe, expect, it } from "vitest";
import { totals } from "./islandMonitor";

describe("island activity totals", () => {
  it("shows daily totals in the task panel without manual client setup", () => {
    const m = { ready: true, last: [0, 0, 0, 0, 0], date: 1, failures: 1, limits: 2, retries: 3 };
    expect(totals(m)).toBe("今日失败 1 · 限流 2 · 重试 3");
  });
});
