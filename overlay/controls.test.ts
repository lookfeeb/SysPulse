import { describe, expect, it } from "vitest";
import { recent, speedPeak, trace } from "./trends";
import { wheelDelta, WheelSteps } from "./volume";
import { appearance } from "@/utils/islandAppearance";
import type { OverlayConfig } from "@/bindings";

const sample = (at: number) => ({at, cpu:50, mem:0, up:100, down:500});
describe("island controls", () => {
  it("keeps a bounded minute across sleep and clock adjustments", () => {
    expect(recent([sample(0), sample(1), sample(60001), sample(60002)],60001)).toEqual([sample(1),sample(60001)]);
    expect(recent(Array.from({length:400},(_,i)=>sample(i)), 400)).toHaveLength(256);
  });
  it("draws measured points on a fixed time axis with gaps", () => {
    expect(trace([], "mem", 60000)).toBe("");
    const points = [0,5000,60000].map(sample);
    expect(trace(points,"cpu",60000)).toBe("M0.00 19.00l0 0L10.00 19.00l0 0M120.00 19.00l0 0");
    expect(trace([{...sample(0),cpu:NaN}],"cpu",0)).toBe("");
    expect(trace([sample(1000)], "up",1000)).toContain("4.00");
  });
  it("compares both speeds on one scale only when sharing a chart", () => {
    const points = [sample(1000)];
    const peak = speedPeak(points);
    expect(trace(points, "up", 1000, peak)).toContain("120.00 28.00");
    expect(trace(points, "down", 1000, peak)).toContain("120.00 4.00");
    expect(trace(points, "up", 1000)).toContain("120.00 4.00");
    points.push({...sample(2000), up: 1000, down: NaN});
    expect(speedPeak(points)).toBe(1000);
    expect(speedPeak(points, "down")).toBe(500);
    expect(speedPeak([{...sample(0), up: 0, down: 0}])).toBe(1);
  });
  it("normalizes wheel notches at fractional and high display scales", () => {
    for (const scale of [1, 1.25, 1.5, 1.75, 2]) {
      expect(wheelDelta(-100 / scale, scale)).toBe(-100);
      expect(wheelDelta(120 / scale, scale)).toBe(100);
      expect(wheelDelta(100, scale)).toBe(100);
    }
    expect(wheelDelta(8, 1.25)).toBe(10);
  });
  it("accumulates small wheel deltas, cancels stale deltas and limits jumps", () => {
    const wheel = new WheelSteps();
    expect(wheel.take(40,0)).toBeFalsy();
    expect(wheel.take(60,10)).toBe(-1);
    expect(wheel.take(-90,20)).toBeFalsy();
    expect(wheel.take(-10,400)).toBeFalsy();
    expect(wheel.take(95,410)).toBeFalsy();
    expect(wheel.take(-1000,415)).toBe(5);
  });
  it("keeps the classic top radius while respecting custom corners and side defaults", () => {
    const radius = (cfg: Partial<OverlayConfig>) => appearance(cfg as OverlayConfig)["--island-radius"];
    expect(radius({})).toBe("21px");
    expect(radius({islandRadius:0})).toBe("0px");
    expect(radius({islandRadius:12})).toBe("12px");
    expect(radius({anchor:{edge:"left",offset:5000,monitorX:0,monitorY:0}})).toBe("23px");
  });
  it("keeps legacy defaults and applies translucent backgrounds independently", () => {
    expect(appearance({} as OverlayConfig)["--island-size"]).toBe("13px");
    const vars = appearance({islandFont:"mono", islandOpacity:60, islandPalette:"ocean"} as OverlayConfig);
    expect(vars["--island-bg"]).toContain("/ 0.6");
    expect(vars["--island-font"]).toContain("Consolas");
  });
});
