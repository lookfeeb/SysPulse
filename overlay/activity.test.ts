import { describe, expect, it } from "vitest";
import { stripTask } from "./activity";
import { dockWeight } from "./motion";
import type { CodingTask } from "./coding";

const task: CodingTask = {
  source: "Codex", id: "one", state: "running", updated: 5000,
  elapsed: 59000, quotaAt: 0, quota: [],
};

describe("island activity", () => {
  it("prioritizes confirmation and cycles active tasks", () => {
    const current = { ...task, id: "two", updated: 6300 };
    expect(stripTask([current, task, { ...task, state: "waiting", updated: 6400 }], 8300, 0)?.time).toBe("待确认");
    expect(stripTask([current, task], 8300, 1)?.id).toBe("one");
    const selection = stripTask([current, task], 8300, 0);
    expect(selection?.id).toBe("two");
    expect(selection?.time).toBe("1:01");
  });
  it("keeps an unknown start explicit and expires stale tasks", () => {
    expect(stripTask([{ ...task, elapsed: null }], 7000, 0)?.time).toBe("运行中");
    expect(stripTask([task], 905000, 0)).toBeUndefined();
    for (const state of ["unknown", "done", "stopped", "failed"] as const) {
      expect(stripTask([{ ...task, state }], 7000, 0)).toBeUndefined();
    }
  });
  it("tapers the Dock zoom from the center to the second neighbor", () => {
    expect(dockWeight(0)).toBe(1);
    expect(dockWeight(43)).toBeCloseTo(.5);
    expect(dockWeight(86)).toBe(0);
    expect(dockWeight(150)).toBe(0);
    for (let d = 1; d <= 86; d++) expect(dockWeight(d)).toBeLessThan(dockWeight(d - 1));
  });
});
