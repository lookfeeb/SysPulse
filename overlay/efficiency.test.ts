import { describe, it, expect } from "vitest";
import { bandwidthFailure, Countdown, Threshold, leaders } from "./efficiencyState";

describe("硬件告警", () => {
  it("只在连续三次超限后提醒，恢复后清色，临界波动不重复打扰", () => {
    const alarm = new Threshold();
    alarm.configure(85);
    expect([90,82,85,90,89,90].map((v,i)=>alarm.sample(v,i*1000))).toEqual([false,false,false,false,true,false]);
    expect(alarm.active).toBe(true);
    alarm.sample(84,6000);
    expect(alarm.active).toBe(false);
    expect([85,85,85].map((v,i)=>alarm.sample(v,7000+i*1000))).toEqual([false,false,false]);
    alarm.sample(83,10000);
    expect([85,85,85].map((v,i)=>alarm.sample(v,11000+i*1000))).toEqual([false,false,true]);
  });
  it("读数过期、无效或关停即重置", () => {
    const alarm = new Threshold();
    alarm.configure(90);
    for (const v of [95,95,null,95,95,NaN,95,95]) expect(alarm.sample(v,5000)).toBe(false);
    expect(alarm.sample(99,13000)).toBe(false);
    alarm.sample(99,14000);
    expect(alarm.sample(99,15000)).toBe(true);
    alarm.configure(0);
    expect(alarm.active).toBe(false);
    expect(alarm.sample(99,16000)).toBe(false);
  });
});

describe("计时器", () => {
  it("按绝对截止时间计时，休眠唤醒后只提醒一次", () => {
    const timer = new Countdown();
    timer.start(5000);
    expect(timer.left(5500)).toBe(1499500);
    expect(timer.finish(6000)).toBe(false);
    expect(timer.finish(9e6)).toBe(true);
    expect(timer.left(9e6)).toBe(0);
    expect(timer.finish(9e6+1)).toBe(false);
    timer.start(1e7);
    expect(timer.left(1e7)).toBe(1500000);
  });
  it("暂停期间保持剩余时间，取消后不再提醒", () => {
    const timer = new Countdown();
    timer.reset(1);
    timer.start(0);
    timer.pause(0);
    expect(timer.started).toBe(true);
    timer.start(0);
    timer.pause(5000);
    expect(timer.left(80000)).toBe(55000);
    timer.start(80000);
    expect(timer.left(90000)).toBe(45000);
    timer.reset(1);
    expect(timer.finish(1e6)).toBe(false);
    expect(timer.started).toBe(false);
  });
});
it("按方向独立排序，忽略零流量并限制前五名", () => {
  const rows = Array.from({length:8},(_,pid)=>({pid,name:"app",uploadBytesPerSec:pid,downloadBytesPerSec:pid===2?10:0}));
  expect(leaders(rows,"uploadBytesPerSec").map(r=>r.pid)).toEqual([7,6,5,4,3]);
  expect(leaders(rows,"downloadBytesPerSec").map(r=>r.pid)).toEqual([2]);
  expect(rows[0].pid).toBe(0);
});

it("带宽资源不足限次退避，权限或会话冲突仅手动重试", () => {
  const error = {code:"ETW_RESOURCES", message:"Windows 跟踪资源不足。"};
  expect([0,1,2,3].map(i=>bandwidthFailure(error,i).delay)).toEqual([5000,15000,30000,0]);
  expect(bandwidthFailure(error,0).message).toContain("5 秒后重试");
  for (const code of ["ETW_ACCESS","ETW_CONFLICT"]) {
    expect(bandwidthFailure({...error,code},0).delay).toBe(0);
  }
  expect(bandwidthFailure(null,0).delay).toBe(0);
});
