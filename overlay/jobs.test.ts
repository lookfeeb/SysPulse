import { describe, expect, it } from "vitest";
import { mergeJob, present, type Job } from "./jobs";
import { clientStatus, totals } from "@/utils/islandMonitor";
import { issueText } from "./insights";

const job: Job = {
  kind: "clean",
  state: "active",
  phase: "",
  id: 1,
  seq: 2,
  at: 123,
  count: 25,
  total: 50,
  bytes: 1024,
  speed: 0,
};

describe("island job snapshots", () => {
  it("keeps concurrent update and cleanup slots and rejects late replays", () => {
    const slots = new Map<boolean, Job>();
    expect(mergeJob(slots, job)).toBe(true);
    expect(mergeJob(slots, { ...job, kind: "update", seq: 4, id: 4 })).toBe(true);
    expect(mergeJob(slots, { ...job, kind: "scan", seq: 1 })).toBe(false);
    expect(mergeJob(slots, { ...job, seq: 3, state: "cancelled" })).toBe(true);
    expect(mergeJob(slots, job)).toBe(false);
    expect(slots.get(false)?.state).toBe("cancelled");
    expect(slots.get(true)?.id).toBe(4);
  });
  it("uses counts for cleanup, bytes for updates and no estimated progress for scans", () => {
    expect(present(job).percent).toBe(50);
    expect(present({ ...job, count: 50 }).percent).toBe(99);
    expect(present({ ...job, kind: "update", total: 4096 }).percent).toBe(25);
    expect(present({ ...job, kind: "update", phase: "正在校验" }).percent).toBeNull();
    for (const kind of ["scan", "large", "update", "clean"] as const) {
      expect(present({ ...job, kind, total: 0 }).percent).toBeNull();
    }
  });
  it("distinguishes cancellation requested, confirmation and partial success", () => {
    expect(present({ ...job, state: "stopping" }).title).toContain("正在停止");
    expect(present({ ...job, state: "cancelled" }).title).toContain("已停止");
    expect(present({ ...job, state: "partial" }).title).toContain("部分跳过");
  });
});
describe("client diagnostics", () => {
  it("only reports receipt after observing a callback", () => {
    const m = { ready: true, last: [1000, 0, 0, 0], date: 1, failures: 1, limits: 2, retries: 3 };
    expect(clientStatus(m, 0, false)).toBe("未配置");
    expect(clientStatus(undefined, 0, true)).toBe("等待接收端");
    expect(clientStatus(m, 1, true)).toBe("等待新事件");
    expect(clientStatus(m, 0, true)).toContain("最近");
    expect(totals(m)).toContain("失败 1 · 限流 2 · 重试 3");
  });
  it("shows categories without inventing an HTTP status", () => {
    const issue = { category: "Server" as const, status: null, retrying: false, attempt: null, limit: null };
    expect(
      issueText({
        id: "1",
        source: "Claude Code",
        updated: 0,
        elapsed: 0,
        quota: [],
        quotaAt: 0,
        state: "failed",
        issue,
      })?.reason,
    ).toBe("服务异常");
  });
});
