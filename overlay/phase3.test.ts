import {it,expect} from "vitest";
import {layout} from "./activity";
import {enqueue,priority,type Notice} from "./noticePreferences";
import {enabled} from "@/utils/islandOptions";
import type {OverlayConfig} from "@/bindings";
import {alerts} from "./insights";

it("双区恢复与独立禁用",()=>{
 expect(layout(true,true,true,"复制")).toBe("dual");
 expect(layout(true,true,false,"复制")).toBe("coding");
 expect(layout(false,false,true,"复制")).toBe("system");
 expect(layout(false,false,true,"")).toBe("");
 expect(enabled(undefined,"usb")).toBe(false);
 expect(enabled(undefined,"spin")).toBe(true);
});
it("来源优先级、不同级别不互相覆盖",()=>{
 const a:Notice={kind:"coding",title:"等待确认",source:"Codex",at:1,body:""};
 const b={...a,title:"完成"};
 const c={...b,at:3};
 expect(enqueue(enqueue([b],a),c)).toEqual([a,c]);
 expect(priority(a,{islandOptions:{"priority.coding:Codex":"0"}} as unknown as OverlayConfig)).toBe(0);
});
it("上下文、授权、失败提醒独立",()=>{
 const task={id:"a",state:"waiting" as const,source:"Codex",elapsed:100,updated:1,quotaAt:0,quota:[]};
 expect(alerts({...task,context:[91,100]})).toEqual(["等待确认","上下文即将耗尽"]);
 expect(alerts({...task,state:"failed"})).toEqual(["任务异常"]);
});

import {observedToday} from "./insights";
it("今日只相加不同会话的有效分类值",()=>{
 const a={id:"a",state:"done" as const,source:"Codex",elapsed:100,updated:1,quotaAt:0,quota:[],day:[10,2,4] as [number,number,number],date:7};
 expect(observedToday([a,a,{...a,id:"b"},{...a,id:"c",date:6}],7)).toEqual([20,4,8]);
 expect(observedToday([a],8)).toBeUndefined();
});
