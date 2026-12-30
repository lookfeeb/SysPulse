import { describe, it, expect } from "vitest";
import { timing, quotaText, type CodingTask } from "./coding";
const task: CodingTask = { id:"abc", source:"Codex", state:"running", elapsed:60000,
  updated:5000,quotaAt:0,quota:[] };
describe("coding tasks", () => {
  it("only advances active clocks with known starts", () => {
    expect(timing(task,8000).time).toBe("1分 3秒");
    for (const state of ["waiting","done","failed","stopped"] as const)
      expect(timing({...task,state},8000).time).toBe("1分 0秒");
    expect(timing({...task,elapsed:null},8000).time).toBe("耗时未知");
    expect(timing(task,905000).state).toBe("unknown");
    expect(timing({...task,state:"done"},905000).state).toBe("done");
  });
  it("does not infer available quota or carry usage past a reset",()=>{
    expect(quotaText(task,8000)).toBe("额度不可用");
    const sample = {...task,quotaAt:7000,quota:[{minutes:300, reset:9000, used:12.5}]};
    expect(quotaText(sample,8000)).toContain("5小时 · 已用 12.5%");
    expect(quotaText(sample,9000)).not.toContain("12.5%");
  });
});
