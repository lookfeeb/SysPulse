import { describe, expect, it } from "vitest";
import { dockRow } from "./motion";
import { spring } from "./spring";
import { smoothSpectrum } from "./music";
import { taskPhase } from "./coding";

describe("island motion", () => {
  it("inherits both position and velocity when the pointer returns", () => {
    const returning = spring({position:1, velocity:0}, 0, .047, 2);
    expect(returning.velocity).toBeLessThan(0);
    const reversed = spring(returning, 1, 0);
    expect(reversed.position).toBeCloseTo(returning.position, 8);
    expect(reversed.velocity).toBeCloseTo(returning.velocity, 8);
    expect(spring(returning, 1, .4).position).toBeCloseTo(1, 2);
  });
  it("moves neighbors symmetrically without moving the focus", () => {
    const row = dockRow([36,36,36],[.45,1,.45],50,50);
    expect(row[0].shift).toBeLessThan(0);
    expect(row[0].shift).toBeCloseTo(-row[2].shift);
    expect(row[1].shift).toBeCloseTo(0);
    expect(row[1].scale).toBeCloseTo(1.45);
  });
  it("keeps hidden artwork at unit scale without poisoning adjacent pins", () => {
    const row = dockRow([36,0,36],[1,1,1],50,50);
    expect(row[1]).toEqual({shift:0,scale:1});
    expect(row[2].scale).toBeCloseTo(1.45);
  });
  it("preserves gaps and avoids clipping with asymmetric margins", () => {
    for (const space of [[0,0],[2,7],[6,6],[0,40],[30,0]]) {
      const row = dockRow([38,38,38],[1,.5,0],space[0],space[1]);
      let end = -space[0];
      row.forEach(({scale,shift},i) => {
        const left = i * 46 + shift - (scale - 1) * 19;
        expect(left).toBeGreaterThanOrEqual(end - 1e-5);
        end = left + scale * 38;
      });
      expect(end).toBeLessThanOrEqual(130 + space[1] + 1e-5);
    }
  });
  it("decays from the last real audio sample and clears unavailable audio", () => {
    expect(smoothSpectrum([0,100],[100,0])).toEqual([80,68]);
    expect(smoothSpectrum([],[-1,150,NaN])).toEqual([0,100,0]);
    expect(smoothSpectrum([88],[])).toEqual([]);
  });
  it("maps only known phases to glyphs", () => {
    expect(taskPhase("请求模型")).toBe("model");
    expect(taskPhase("分析代码")).toBe("analyze");
    expect(taskPhase("编辑代码")).toBe("edit");
    expect(taskPhase("读取文件")).toBe("read");
    expect(taskPhase("修改代码")).toBe("edit");
    expect(taskPhase("正在构建")).toBe("build");
    expect(taskPhase("思考中")).toBe("think");
    expect(taskPhase("推理中")).toBe("reason");
    expect(taskPhase("分析中")).toBe("analyze");
    expect(taskPhase("压缩中")).toBe("compact");
    expect(taskPhase("未知")).toBe("");
  });
});
