import { describe, expect, it } from "vitest";
import { stripTask } from "./activity";
import { iconSlots } from "./sessionIcons";
import { dockWeight } from "./motion";
import type { CodingTask } from "./coding";
import { alerts, issueText } from "./insights";
import type { OverlayConfig } from "@/bindings";

const task: CodingTask = {
  source: "Codex", id: "one", state: "running", updated: 5000,
  elapsed: 59000, quotaAt: 0, quota: [],
};

describe("island activity", () => {
  it("shows retries without repeated notices and clears after progress", () => {
    const retry = {...task, issue:{status:429,retrying:true,attempt:2,limit:9}};
    expect(issueText(retry)).toEqual({reason:"请求限流 429",retry:"重试 2/9",phase:"retry"});
    expect(alerts(retry)).toEqual([]);
    expect(issueText(task)).toBeUndefined();
    expect(issueText({...retry,issue:{...retry.issue,limit:null}})?.retry).toBe("重试 2");
    expect(issueText({...retry,state:"done"})).toBeUndefined();
  });
  it("shows a short failure after live work and respects disabled alerts", () => {
    const off = {islandOptions:{errors:"0"}} as unknown as OverlayConfig;
    for (const [code,label] of [[403,"权限不足"],[404,"资源未找到"],[429,"请求限流"],[503,"服务不可用"]] as const) {
      const failure = {...task, id:"error", state:"failed" as const,
        issue:{status:code,retrying:false,attempt:null,limit:null}};
      expect(alerts(failure)).toEqual(["请求失败 · "+label+" "+code]);
      expect(stripTask([failure],5100,0)?.id).toBe("error");
      expect(stripTask([failure,task],5100,0)?.id).toBe("one");
      expect(stripTask([failure],17000,0)).toBeUndefined();
      expect(stripTask([failure],5100,0,off)).toBeUndefined();
      expect(alerts(failure,off)).toEqual([]);
    }
  });
  it("never lets a restored confirmation hide a live task", () => {
    const previous = { ...task, id: "old", restored: true, state: "waiting" as const, elapsed: null };
    expect(stripTask([previous], 6000, 0)?.time).toBe("等待更新");
    expect(alerts(previous)).toEqual([]);
    expect(stripTask([previous, task], 6000, 0, undefined, previous.id)?.id).toBe(task.id);
    expect(stripTask([previous], 905000, 0)).toBeUndefined();
  });
  it("prioritizes confirmation and cycles active tasks", () => {
    const current = { ...task, id: "two", updated: 6300 };
    expect(stripTask([current, task, { ...task, state: "waiting", updated: 6400 }], 8300, 0)?.time).toBe("待确认");
    expect(stripTask([current, task], 8300, 1)?.id).toBe("one");
    const selection = stripTask([current, task], 8300, 0);
    expect(selection?.id).toBe("two");
    expect(selection?.time).toBe("1:01");
  });
  it("keeps the current task through reordering until rotation or confirmation", () => {
    const latest = { ...task, id:"two", updated:6500 };
    expect(stripTask([task, latest], 8000, 0, undefined, task.id)?.id).toBe(task.id);
    expect(stripTask([task, latest], 8000, 1, undefined, task.id)?.id).toBe(latest.id);
    expect(stripTask([task, {...latest, state:"waiting"}], 8000, 0, undefined, task.id)?.id).toBe(latest.id);
    expect(stripTask([latest], 8000, 1, undefined, task.id)?.id).toBe(latest.id);
  });
  it("shows each live session once, including other clients while waiting", () => {
    const other = { ...task, id:"two", source:"Claude Code", state:"waiting" as const };
    const same = { ...task, id:"three" };
    const active = stripTask([task, other, same, { ...other }, { ...task, id:"old", restored:true },
      { ...task, id:"done", state:"done" }, { ...task, id:"stale", updated:0 }], 901000, 0);
    expect(active?.id).toBe("two");
    expect(active?.count).toBe(1);
    expect(active?.sessions.map(t => t.id)).toEqual(["two", "one", "three"]);
    expect(stripTask([task, {...task, state:"done", updated:6000}], 6100, 0)).toBeUndefined();
  });
  it("keeps icons stationary on reordering and makes room for the current session", () => {
    const tasks = ["a","b","c","d"].map(id => ({ ...task, id }));
    const ids = (previous: string[], selected: string) =>
      iconSlots(tasks,selected,previous,3).map(t => t.id);
    expect(ids(["b","a","c"], "a")).toEqual(["b","a","c"]);
    expect(ids(["b","a","c"], "d")).toEqual(["b","a","d"]);
    expect(ids(["gone","b","a"], "c")).toEqual(["b","a","c"]);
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
