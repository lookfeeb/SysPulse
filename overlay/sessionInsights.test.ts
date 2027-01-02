import { describe, expect, it } from "vitest";
import type { OverlayConfig } from "@/bindings";
import { attention, projectPalette, stageDuration, warning } from "./sessionInsights";
import { stripTask } from "./activity";
import { alerts } from "./insights";
import { codingGroups, type CodingTask } from "./coding";
import { quietDuringTask, type Notice } from "./noticePreferences";

const task: CodingTask = { id:"a", state:"running", updated:1000, source:"Codex", quotaAt:0, quota:[], elapsed:0 };
const retry = { ...task, id:"b", issue:{ status:429, retrying:true, attempt:1, limit:8 } };
const burst = { ...retry, id:"c", frequentFailures:true };
const wait = { ...task, id:"d", state:"waiting" as const };
const silent = { ...task, id:"e", idle:true };
const off = { islandOptions:{priority:"0", errors:"0", idleAlert:"0"} } as unknown as OverlayConfig;

describe("session insights", () => {
  it("keeps each project colour stable across updates and distinguishes same-name directories", () => {
    const assign = projectPalette();
    const tasks: CodingTask[] = ["app1","app2","app3","app4","app1"].map(projectKey=>({...task, project:"app", projectKey}));
    assign(tasks);
    const hues = tasks.map(t=>t.projectHue);
    expect(new Set(hues).size).toBe(4);
    expect(hues[0]).toBe(hues[4]);
    const reversed = tasks.map(t=>({...t,projectHue:undefined})).reverse();
    assign(reversed);
    expect(reversed.map(t=>t.projectHue)).toEqual(hues.reverse());
  });
  it("selects requests for input, frequent failures, retries and silent sessions in order", () => {
    const pick = (tasks:CodingTask[])=>stripTask(tasks,2000,0,undefined,task.id)?.id;
    expect(pick([task,silent,retry,burst,wait])).toBe(wait.id);
    expect(pick([task,silent,retry,burst])).toBe(burst.id);
    expect(pick([task,silent,retry])).toBe(retry.id);
    expect(pick([task,silent])).toBe(silent.id);
    expect(pick([task,{...wait,restored:true}])).toBe(task.id);
    expect(stripTask([burst,task],2000,0,off,task.id)?.id).toBe(task.id);
  });
  it("distinguishes prolonged retries and inactivity from a failed turn", () => {
    const repeated = {...retry,issue:{...retry.issue,attempt:3}};
    expect(warning(repeated)).toBe("连续重试");
    expect(attention(repeated)).toBeGreaterThan(attention(retry));
    expect(warning(retry)).toBe("");
    expect(warning(silent)).toContain("无新活动");
    expect(alerts(burst)).toEqual(["5 分钟内至少 3 次失败"]);
    expect(codingGroups([task,repeated,silent],2000)[3]).toEqual([repeated,silent]);
    expect(codingGroups([burst,silent],2000,off)[3]).toEqual([]);
    expect(codingGroups([burst,silent],901000)[3]).toEqual([]);
    expect(warning({...burst,restored:true})).toBe("");
    expect(warning({...burst,state:"waiting"})).toBe("");
    expect(warning({...burst,state:"stopped"})).toBe("");
  });
  it("protects urgent tasks from routine banners without blocking important sources", () => {
    const n: Notice = { source:"Mail", kind:"windows", at:0, title:"通知", body:"" };
    const cfg = {islandOptions:{"priority.windows:Mail":"2"}} as unknown as OverlayConfig;
    expect(quietDuringTask(n,{} as OverlayConfig,true)).toBe(true);
    expect(quietDuringTask(n,{} as OverlayConfig,false)).toBe(false);
    expect(quietDuringTask({...n,reminder:true},{} as OverlayConfig,true)).toBe(false);
    expect(quietDuringTask(n,cfg,true)).toBe(false);
    expect(quietDuringTask(n,off,true)).toBe(false);
  });
  it("formats observations without rounding a short phase up to a second", () => {
    expect([23,1100,66000].map(stageDuration)).toEqual(["<1秒","1秒","1分6秒"]);
  });
});
