import type { CodingTask } from "./coding";
import { enabled } from "@/utils/islandOptions";
import type { OverlayConfig } from "@/bindings";
import { invoke } from "@tauri-apps/api/core";

type Usage=[number,number,number];
export interface Insight {
  session?: Usage; round?:Usage; day?:Usage; date?:number;
  context?:[number,number]; changes?:[number,number,number];
  build?:{name:string;server:boolean;start:number;end:number|null;success:boolean|null};
}
function total(t:Usage|undefined) {
  return t ? t.reduce((a,b)=>a+b,0).toLocaleString()+"  ("+t.join(" / ")+")" : "不可用";
}
export function alerts(task:CodingTask,cfg?:OverlayConfig) {
  const out:string[]=[];
  if(!enabled(cfg,"errors")) return out;
  if(task.state==="waiting") out.push("等待确认");
  if(task.state==="failed") out.push("任务异常");
  if(task.build?.success===false && enabled(cfg,"builds")) out.push(task.build.name+" 执行失败");
  if(task.context && enabled(cfg,"context") && task.context[0]>=task.context[1]*.9) out.push("上下文即将耗尽");
  if(task.quota.some(q=>q.used>=95 && (!q.reset||q.reset>Date.now()))) out.push("可用额度不足");
  return out;
}
export function observedToday(tasks:CodingTask[],today:number):Usage|undefined {
  let sum:Usage|undefined;
  const seen=new Set<string>();
  for(const t of tasks){
    if(seen.has(t.id)||!t.day||t.date!==today)continue;
    seen.add(t.id);
    sum??=[0,0,0];
    for(let i=0;i<3;i++)sum[i]+=t.day[i];
  }
  return sum;
}
export function details(node:HTMLElement,t:CodingTask,cfg:OverlayConfig|undefined,now:number) {
  const lines:string[]=[];
  const date=new Date(now);
  const today=Math.floor(Date.UTC(date.getFullYear(),date.getMonth(),date.getDate())/86400000)+719163;
  const c=t.changes;
  if(enabled(cfg,"changes")) lines.push("本轮补丁  "+(c?c[0]+" 文件  +"+c[1]+"  −"+c[2]:"不可用"));
  if(enabled(cfg,"tokens")) lines.push("Token · 输入 / 输出 / 缓存","本轮  "+total(t.round),(t.source==="Codex"?"会话  ":"会话已观测  ")+total(t.session),"今日已观测（此会话）  "+total(today===t.date?t.day:undefined));
  const b=t.build;
  if(enabled(cfg,"builds")) lines.push(b?b.name+(b.server?" 开发服务":"")+" · "+(b.end==null?(now-t.updated>900000?"状态未知":"运行中"):b.success==null?"结果未知":b.success?"成功":"失败")+" · "+Math.max(0,Math.round(((b.end??now)-b.start)/1000))+"s":"构建状态不可用");
  let percent=0;
  if(enabled(cfg,"context")) {
    if(t.context) {
      const [used,cap]=t.context;
      percent=Math.min(100,Math.round(used/cap*100));
      lines.push("上下文 "+percent+"% · 剩余 "+Math.max(0,cap-used)+" / "+cap);
    } else lines.push("上下文不可用");
  }
  const text=lines.join("\n");
  node.hidden=!text;
  if(node.textContent!==text) node.textContent=text;
  node.classList.toggle("has-ring",!!t.context && enabled(cfg,"context"));
  node.style.setProperty("--used",percent+"%");
  node.style.setProperty("--tint",percent>=90?"#ed6149":percent>=75?"#d49315":"#22ac98");
}

export function gitView(body:HTMLElement,tasks:()=>CodingTask[],refit:()=>void) {
  const box=document.createElement("details"), summary=document.createElement("summary");
  const select=document.createElement("select"), info=document.createElement("p");
  box.className="git-view";summary.textContent="Git · 选择项目会话";
  select.ariaLabel="项目会话";
  box.append(summary,select,info);body.prepend(box);
  let timer=0, seq=0, key="", disposed=false;
  async function refresh() {
    clearTimeout(timer);
    const session=++seq;
    if(disposed||!box.open||!box.isConnected||document.hidden) return;
    const list=tasks();
    if(list.map(t=>t.id).join()!==key) {
      key=list.map(t=>t.id).join();
      const old=select.value;
      select.replaceChildren(...list.map(t=>new Option(t.source+" · "+t.id.slice(-6),t.id)));
      if(list.some(t=>t.id===old))select.value=old;
    }
    const id=select.value;
    if(!id){info.textContent="项目不可用";refit();timer=window.setTimeout(refresh,10000);return;}
    const result=await invoke<[string,string,number,number,number,number|null]|null>("island_git",{id}).catch(()=>null);
    if(session!==seq || !box.isConnected)return;
    if(result){
      const [name,branch,count,staged,changes,ahead]=result;
      info.textContent=name+" · "+branch+"\n待提交 "+count+" 文件 · 暂存 "+staged+" · 未暂存 "+changes+"\n待推送 "+(ahead??"不可用");
    }else info.textContent="仓库或 Git 不可用";
    refit();
    timer=window.setTimeout(refresh,10000);
  }
  select.onchange=()=>{info.textContent="读取中…";void refresh();};
  box.ontoggle=()=>{refit();void refresh();};
  document.addEventListener("visibilitychange",refresh);
  return ()=>{disposed=true;seq++;clearTimeout(timer);document.removeEventListener("visibilitychange",refresh);};
}
