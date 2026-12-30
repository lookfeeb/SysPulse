import { describe, it, expect } from "vitest";
import { clock } from "./tools";

describe("island tools", () => {
  it("formats media time including long sessions", () => {
    expect(clock(0)).toBe("0:00");
    expect(clock(3612.75)).toBe("60:12");
  });
});
