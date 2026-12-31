import { describe, expect, it } from "vitest";
import { coverColor } from "./music";
import { defaultSections, overviewSections } from "../src/utils/islandSections";

describe("island enhancements", () => {
  it("ignores transparent and neutral colors", () => {
    expect(coverColor(new Uint8ClampedArray([255,0,0,0, 90,90,90,255]))).toBeUndefined();
    expect(coverColor(new Uint8ClampedArray([255,0,0,255, 90,90,90,255]))).toBe("rgb(213 49 49)");
  });
  it("preserves section order and hidden sections across older configs", () => {
    expect(overviewSections()).toEqual(defaultSections);
    expect(overviewSections(["apps","coding","apps","bad"])).toEqual(["apps","coding"]);
  });
});
