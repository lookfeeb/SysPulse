import { el } from "./toolElements";
import type { CodingTask } from "./coding";
import { enabled } from "@/utils/islandOptions";
import type { OverlayConfig } from "@/bindings";
import { invoke } from "@tauri-apps/api/core";

type Usage=[number,number,number];
export interface Insight {
  issue?: {category?:"Limit"|"Auth"|"Server"|"Other";status:number|null;retrying:boolean;attempt:number|null;limit:number|null};
  session?: Usage; round?:Usage; roundRequests?:number; day?:Usage; date?:number;
  context?:[number,number]; changes?:[number,number,number];
  build?:{name:string;server:boolean;start:number;end:number|null;success:boolean|null};
}
const httpLabels:Record<number,string> = {
  400:"请求无效", 401:"认证失败", 402:"需要付费", 403:"权限不足", 404:"资源未找到",
  408:"请求超时", 413:"请求过大", 429:"请求限流", 500:"服务异常", 502:"网关异常",
  503:"服务不可用", 504:"网关超时", 529:"服务过载",
};

export function issueText(task:CodingTask, cfg?:OverlayConfig) {
  if (!task.issue || !enabled(cfg,"errors")) return;
  const {status,retrying,attempt,limit} = task.issue;
  const reason = status ? (httpLabels[status] ?? "HTTP") + " " + status :
    ({Limit:"请求限流",Auth:"认证失败",Server:"服务异常",Other:""}[task.issue.category??"Other"]);
  if (task.state==="failed") return {reason:reason || "任务异常", retry:"", phase:"failure"};
  if (task.state!=="running")return;
  if(!retrying && task.detail==="请求异常")return {reason:reason||"请求异常",retry:"",phase:"failure"};
  if(!retrying)return;
  const retry = attempt ? "重试 " + attempt + (limit ? "/" + limit : "") : "正在重试";
  return {reason, retry, phase:"retry"};
}

export function alerts(task:CodingTask,cfg?:OverlayConfig) {
  const out:string[]=[];
  if(task.restored || !enabled(cfg,"errors")) return out;
  if(task.state==="waiting") out.push("等待确认");
  if(task.frequentFailures && (task.state==="running" || task.state==="failed")) out.push("5 分钟内至少 3 次失败");
  if(task.state==="failed") {
    const issue = issueText(task,cfg);
    out.push(issue && issue.reason!=="任务异常" ? "请求失败 · " + issue.reason : "任务异常");
  }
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
const number = new Intl.NumberFormat("zh-CN");
const format = (n:number) => number.format(n);
const sum = (usage:Usage) => usage.reduce((a,b) => a+b, 0);
const kinds = ["新输入", "输出", "缓存"];

export function dailyView(node:HTMLElement, usage?:Usage) {
  const key = usage?.join() ?? "";
  if (node.dataset.usage === key) return;
  node.dataset.usage = key;
  node.hidden = !usage;
  node.replaceChildren();
  if (!usage) return;
  const total = sum(usage);
  const head = el("header", "", "今日累计 Token");
  head.append(el("span", "", "已观测请求 · 含缓存"));
  const bar = el("div", "usage-bar");
  bar.ariaHidden = "true";
  const legend = el("div", "usage-legend");
  usage.forEach((value, i) => {
    const segment = el("i");
    segment.style.flexGrow = String(value);
    bar.append(segment);
    const item = el("span", "", kinds[i]);
    item.append(el("b", "", format(value)));
    legend.append(item);
  });
  node.append(head, el("b", "usage-total", format(total)), bar, legend);
}

function usageTable(rows:[string,Usage|undefined][]) {
  const table = el("table", "usage-table");
  table.ariaLabel = "当前会话 Token 用量";
  const header = table.createTHead().insertRow();
  for (const title of ["Token", "合计（含缓存）", ...kinds]) header.append(el("th", "", title));
  const body = table.createTBody();
  for (const [label, usage] of rows) {
    const row = body.insertRow();
    row.append(el("th", "", label));
    if (usage) {
      for (const count of [sum(usage), ...usage]) {
        const cell = row.insertCell();
        cell.textContent = format(count);
        if (count >= 1e8) table.classList.add("wide-counts");
      }
    } else {
      const cell = row.insertCell();
      cell.colSpan = 4;
      cell.textContent = "不可用";
    }
  }
  return table;
}

// The elapsed clock ticks every second. Keep the usage table and ring stable.
const signatures = new WeakMap<HTMLElement,string>();
export function details(node:HTMLElement,t:CodingTask,cfg:OverlayConfig|undefined,now:number,today:number,quota:string) {
  const c = enabled(cfg,"changes") && t.changes;
  const b = enabled(cfg,"builds") && t.build;
  const context = enabled(cfg,"context") && t.context;
  const tokens = enabled(cfg,"tokens");
  const day = today===t.date ? t.day : undefined;
  const buildState = b && (b.end==null ? (now-t.updated>900000 ? "状态未知" : "运行中")
    : b.success==null ? "结果未知" : b.success ? "成功" : "失败");
  const key = JSON.stringify([quota,c,b,buildState,context,tokens,t.round,t.roundRequests,t.session,day,t.source]);
  const duration = b ? Math.max(0,Math.round(((b.end??now)-b.start)/1000))+"s" : "";
  if (b) {
    const clock = node.querySelector("time");
    if (clock && clock.textContent !== duration) clock.textContent = duration;
  }
  if (signatures.get(node) === key) return;
  signatures.set(node,key);
  node.replaceChildren();
  if (t.quotaAt && t.quota.length) node.append(el("div","task-quota",quota));
  if (c) {
    const line = el("div","task-patch","本轮补丁");
    line.append(el("b","",format(c[0])+" 文件"),el("span","", "+"+format(c[1])),el("span","","−"+format(c[2])));
    node.append(line);
  }
  if (b) {
    const line = el("div","task-build",b.name+(b.server ? " 开发服务" : ""));
    line.append(el("b","",buildState || ""),el("time","",duration));
    node.append(line);
  }
  if (tokens && (t.round || t.session || day)) {
    const scope = el("div","usage-scope");
    const requests = t.roundRequests ? "本轮 " + format(t.roundRequests) + " 次请求" : "仅统计已观测请求";
    scope.append(el("span","usage-note",requests));
    scope.title = requests + "。仅统计本会话已观测的请求，合计含缓存。";
    if (t.session) {
      const net = el("span","usage-net","会话不含缓存 ");
      net.append(el("b","",format(t.session[0] + t.session[1])), " Token");
      scope.append(net);
    }
    node.append(usageTable([["本轮",t.round],["会话",t.session],["今日",day]]),scope);
  }
  if (context && context[1]>0) {
    const [used,cap]=context;
    const percent=Math.min(100,Math.max(0,Math.round(used/cap*100)));
    const ring=el("div","has-ring");
    ring.style.setProperty("--used",percent+"%");
    ring.style.setProperty("--tint",percent>=90?"#ef6246":percent>=75?"#d99615":"#13b49a");
    const label=el("span","","上下文");
    label.append(el("b","",percent+"%"));
    ring.append(label,el("span","","剩余 "+format(Math.max(0,cap-used))+" / "+format(cap)));
    node.append(ring);
  }
  node.hidden=!node.childElementCount;
}

export function projectName(task: CodingTask, cfg?: OverlayConfig) {
  return cfg?.privatePreviews ? "已隐藏项目" : task.project?.trim() || "未识别项目";
}

export function gitView(body:HTMLElement,tasks:()=>CodingTask[],refit:()=>void,
  cfg:()=>OverlayConfig|undefined, preferred?:string) {
  const box=document.createElement("details"), summary=document.createElement("summary");
  const select=document.createElement("select"), info=document.createElement("p");
  box.className="git-view";
  const icon = document.createElementNS("http://www.w3.org/2000/svg","svg");
  icon.setAttribute("viewBox","0 0 24 24");
  icon.setAttribute("aria-hidden","true");
  const path = document.createElementNS(icon.namespaceURI,"path");
  path.setAttribute("d","M6 3v12m0 0a3 3 0 1 0 0 6 3 3 0 1 0 0-6Zm0 0c8 0 12-2 12-6m0 0a3 3 0 1 0 0-6 3 3 0 1 0 0 6Z");
  icon.append(path);
  summary.append(icon,"Git",el("span","","项目会话"));
  select.ariaLabel="项目会话";
  const picker = el("div","git-picker");
  picker.append(select);
  box.append(summary,picker,info);body.prepend(box);
  let timer=0, seq=0, key="", disposed=false;
  type GitResult = [string,string,number,number,number,number|null];
  let result: GitResult | null | undefined;
  function paint() {
    let text = !select.value ? "暂无项目会话" : result === null ? "仓库或 Git 不可用" : "读取中…";
    if(result){
      const [name,branch,count,staged,changes,ahead]=result;
      const heading=cfg()?.privatePreviews ? "已隐藏仓库与分支" : name+" · "+branch;
      text=heading+"\n待提交 "+count+" 文件 · 暂存 "+staged+" · 未暂存 "+changes+"\n待推送 "+(ahead??"不可用");
    }
    if(info.textContent!==text) info.textContent=text;
  }
  function updateOptions() {
    const list=tasks();
    const labels=list.map(t=>t.source+" · "+projectName(t,cfg()));
    const next=JSON.stringify(list.map((t,i)=>[t.id,labels[i]]));
    if(next===key) return;
    key=next;
    const old=select.value || preferred;
    select.replaceChildren(...list.map((t,i)=>new Option(labels[i] +
      (labels.indexOf(labels[i])!==labels.lastIndexOf(labels[i]) ? " · "+t.id.slice(-6) : ""),t.id)));
    if(old && list.some(t=>t.id===old))select.value=old;
  }
  async function refresh() {
    clearTimeout(timer);
    const session=++seq;
    if(disposed||!box.open||!box.isConnected||document.hidden) return;
    updateOptions();
    const id=select.value;
    select.disabled=!id;
    const next=id ? await invoke<GitResult|null>("island_git",{id}).catch(()=>null) : undefined;
    if(session!==seq || !box.open || !box.isConnected || document.hidden)return;
    result=next;
    paint();
    timer=window.setTimeout(refresh,10000);
  }
  function changed() {
    result=undefined;
    void refresh();
    paint();
  }
  select.onchange=changed;
  summary.addEventListener("click",()=>{
    const list=body.querySelector<HTMLElement>(".coding-tasks");
    if (!box.open && list?.offsetHeight) body.style.setProperty("--closed-list",list.offsetHeight+"px");
  });
  // Reserve the result lines up front. Reading Git must not resize the host
  // again or move the controls beneath the pointer when the response arrives.
  box.ontoggle=()=>{
    if (disposed) return;
    if(box.open) changed();
    else {
      result=undefined;
      info.textContent="";
      void refresh();
    }
    refit();
  };
  document.addEventListener("visibilitychange",refresh);
  return {
    sync() {
      const previous=select.value;
      if (!box.open && !key) return;
      updateOptions();
      if (!box.open) return;
      if (previous!==select.value) changed();
      else paint();
    },
    dispose() {
      disposed=true;
      seq++;
      clearTimeout(timer);
      document.removeEventListener("visibilitychange",refresh);
      body.style.removeProperty("--closed-list");
      box.remove();
    }
  };
}
