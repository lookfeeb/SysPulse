import { describe, expect, it } from "vitest";
import { historyPoints, readingAt, tracePath, type ChartPoint } from "./historyTimeline";

const samples = (...times: number[]) => times.map((timestampMs, value) => ({ timestampMs, value }));
const windowAt = (rows: ChartPoint[], end: number) => historyPoints(rows, end, point => point.value);
const path = (rows: ChartPoint[]) => tracePath(rows, 5000, .01, value => value);

describe("dashboard history", () => {
  it("uses only real readings within the last minute, including the left edge", () => {
    const rows = samples(0, 59999, 60000, 110123, 120000, 120001);
    expect(windowAt(rows, 120000)).toEqual(rows.slice(2, 5));
  });

  it("does not stretch a stalled source or pull a future value into a gap", () => {
    const rows = samples(2000, 4000, 12000);
    expect([1000, 2000, 3000, 4000, 10000].map(t => readingAt(rows, t, 5000)))
      .toEqual([null, 0, 0, 1, null]);
    expect(path(rows)).toBe("M-100.0,0.0l0,0 L-80.0,1.0 M0.0,2.0l0,0");
  });

  it("keeps a series intact when staggered samples arrive from another collector", () => {
    const live = samples(110, 1015, 2011, 3007);
    expect(path(windowAt(live, 3007))).toEqual(path(windowAt(live, 3430)));
  });

  it("preserves a peak between integer seconds across subsequent updates", () => {
    const rows = samples(110, 610, 1110, 1610, 2110);
    rows[2].value = 9000;
    for (const end of [1110, 1610, 2110]) {
      expect(path(windowAt(rows, end))).toContain(",9000.0");
    }
  });

  it("breaks a line when a sensor returns no data", () => {
    const rows = samples(0, 500, 1000);
    rows[1].value = NaN;
    const points = windowAt(rows, 1000);
    expect(readingAt(points, 600, 5000)).toBeNull();
    expect(path(points)).toBe("M-10.0,0.0l0,0 M0.0,2.0l0,0");
  });

  it("shows an isolated sample without filling the rest of the chart", () => {
    expect(path([])).toBe("");
    expect(path(samples(42))).toBe("M0.0,0.0l0,0");
  });
});
