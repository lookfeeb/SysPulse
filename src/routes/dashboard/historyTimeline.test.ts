import { describe, expect, it } from "vitest";
import { alignHistory, historyTimeline } from "./historyTimeline";

describe("hardware history time alignment", () => {
  it("uses actual elapsed time and bounds the chart window", () => {
    const timeline = historyTimeline([{ timestampMs: 0 }, { timestampMs: 120_000 }]);
    expect(timeline).toHaveLength(60);
    expect(timeline[0]).toBe(61_000);
    expect(timeline[59]).toBe(120_000);
  });
  it("does not stretch a slow or stalled source across the full chart", () => {
    const samples = [{ timestampMs: 2000, value: 10 }, { timestampMs: 4000, value: 20 }];
    expect(alignHistory(samples, [1000, 2000, 3000, 4000, 10000], 5000).map((s) => s?.value ?? null))
      .toEqual([null, 10, 10, 20, null]);
  });
  it("keeps completed seconds fixed when staggered hardware samples arrive", () => {
    const live = [110, 1015, 2011, 3007].map(timestampMs => ({timestampMs}));
    const before = historyTimeline(live);
    const after = historyTimeline(live, [{ timestampMs: 3430 }]);
    expect(before).toEqual([110, 1000, 2000, 3000, 3007]);
    expect(after).toEqual([110, 1000, 2000, 3000, 3430]);
    expect(alignHistory(live, before, 6000)).toEqual(alignHistory(live, after, 6000));
  });

  it("preserves the first subsecond pair and keeps a bounded rolling window", () => {
    expect(historyTimeline([{timestampMs: 202}, {timestampMs: 750}])).toEqual([202, 750]);
    for (const end of [59000, 59001, 60500, 60999, 61000]) {
      const timeline = historyTimeline([{timestampMs: 111}, {timestampMs: end}]);
      expect(timeline.length).toBeLessThanOrEqual(60);
      expect(timeline.at(-1)).toBe(end);
      expect(timeline.every((t, i) => !i || t > timeline[i-1])).toBe(true);
    }
  });

  it("handles empty and single-point startup history", () => {
    expect(historyTimeline([])).toEqual([]);
    expect(historyTimeline([{ timestampMs: 42 }])).toEqual([42]);
  });
});
