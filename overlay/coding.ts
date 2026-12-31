import { invoke } from "@tauri-apps/api/core";
import "./coding.css";
import "./taskMotion.css";
import { el } from "./toolElements";
import { enabled } from "@/utils/islandOptions";
import type { OverlayConfig } from "@/bindings";
import { details, gitView, observedToday, type Insight } from "./insights";

// Codex and Gemini CLI already include a background in the app icon.
export const codingIcons = new Map([
  ["Codex", { src: "/brands/codex.svg", fullTile: true }],
  ["Claude Code", { src: "/brands/claude.svg", fullTile: false }],
  ["Gemini CLI", { src: "/brands/geminicli.svg", fullTile: true }],
  ["Antigravity", { src: "/brands/antigravity.svg", fullTile: false }],
]);

function taskTitle(task: CodingTask, compact = false) {
  const title = document.createElement("strong");
  const icon = document.createElement("span");
  icon.className = "coding-icon";
  icon.setAttribute("aria-hidden", "true");
  const brand = codingIcons.get(task.source);
  if (brand) {
    icon.classList.toggle("full-tile", brand.fullTile);
    const image = document.createElement("img");
    image.alt = "";
    image.draggable = false;
    image.onerror = () => image.remove();
    image.src = brand.src;
    icon.append(image);
  }
  const name = document.createElement("span");
  name.textContent = task.source;
  const suffix = " · " + task.id.slice(-6);
  title.title = task.source + suffix;
  if (compact) {
    const orbit = el("span","task-orbit");
    orbit.append(icon);
    title.append(orbit, name);
  } else title.append(icon, name);
  if (!compact) title.append(suffix);
  return title;
}

const labels = {
  running:"运行中", waiting:"等待确认", done:"已完成", failed:"失败", stopped:"已中止", unknown:"未知",
};
export interface CodingTask extends Insight {
  detail?: string;
  id: string;
  source: string;
  updated: number;
  elapsed: number | null;
  state: keyof typeof labels;
  quotaAt: number;
  quota: Array<{used:number; reset:number | null; minutes:number | null}>;
}

export function timing(task: CodingTask, now: number) {
  const age = Math.max(0, now - task.updated);
  const stale = (task.state === "running" || task.state === "waiting") && age >= 900_000;
  const state = stale ? "unknown" : task.state;
  const elapsed = task.elapsed == null || state === "unknown" ? null :
    task.elapsed + (state === "running" ? age : 0);
  const seconds = elapsed == null ? null : Math.max(0, Math.floor(elapsed / 1000));
  return {
    state, label: labels[state], seconds,
    time: seconds == null ? "耗时未知" : Math.floor(seconds / 60) + "分 " + (seconds % 60) + "秒",
  };
}

export function activeTasks(tasks: CodingTask[], now: number) {
  const active = tasks.filter(task => {
    const {state} = timing(task,now);
    return state === "running" || state === "waiting";
  });
  return active.sort((a,b) => Number(b.state === "waiting") - Number(a.state === "waiting") ||
    b.updated - a.updated || a.id.localeCompare(b.id));
}

export function taskSummary(getTasks: () => CodingTask[], close: () => void,
  refit: () => void, showAll: () => void, showPhase: () => boolean) {
  const card = document.createElement("section");
  card.className = "task-summary";
  const open = document.createElement("button");
  open.className = "summary-open";
  const next = document.createElement("button");
  next.className = "summary-next";
  next.ariaLabel = next.title = "下一个任务";
  const all = document.createElement("button");
  all.className = "summary-all";
  all.ariaLabel = all.title = "全部编程任务";
  all.onclick = showAll;
  card.append(open,next,all);
  let selected = "";
  let firstWaiting = "";
  let signature = "";
  let current: CodingTask | undefined;
  open.onclick = () => {
    if (current) void openCoding(open,current.source,current.id,close,refit);
  };
  function refresh(advance = false) {
    const now = Date.now();
    const tasks = activeTasks(getTasks(),now);
    const waiting = tasks.find(t => t.state === "waiting")?.id ?? "";
    if (waiting && waiting !== firstWaiting) selected = waiting;
    firstWaiting = waiting;
    let index = Math.max(0,tasks.findIndex(t => t.id === selected));
    if (advance && tasks.length) index = (index + 1) % tasks.length;
    const task = tasks[index];
    current = task;
    selected = task?.id ?? "";
    const text = task && (task.state === "running" && showPhase() && task.detail || labels[task.state]);
    const key = JSON.stringify([selected,task?.state,index,tasks.length]);
    const status = open.querySelector(".summary-status");
    if (status && text && status.textContent !== text) status.textContent = text;
    if (signature === key) return;
    signature = key;
    card.hidden = !task;
    if (task) {
      card.dataset.state = task.state;
      open.title = "查看会话 · " + task.id.slice(-6);
      const label = el("span","summary-status",text);
      open.replaceChildren(taskTitle(task,true), label);
      next.hidden = tasks.length < 2;
      next.textContent = (index+1) + "/" + tasks.length + " ›";
      all.textContent = "全部";
    }
    if (card.isConnected) refit();
  }
  next.onclick = () => refresh(true);
  refresh();
  return {card, refresh};
}

function stamp(time:number, date = false) {
  const d = new Date(time);
  return (date ? (d.getMonth()+1) + "/" + d.getDate() + " " : "") +
    d.toLocaleTimeString("zh-CN",{hour:"2-digit",minute:"2-digit",hour12:false});
}
export function quotaText(task: CodingTask, now: number) {
  if (!task.quotaAt || !task.quota.length) return "额度不可用";
  const rows = task.quota.map(q => {
    const period = q.minutes == null ? "额度" : q.minutes % 1440 === 0 ? q.minutes / 1440 + "天" :
      q.minutes % 60 === 0 ? q.minutes / 60 + "小时" : q.minutes + "分钟";
    const reset = q.reset && q.reset > now ? " · " + stamp(q.reset,true) + " 重置" : "";
    if (q.reset && q.reset <= now) return period + " · 已过重置时间，待更新";
    return period + " · 已用 " + Number(q.used.toFixed(1)) + "%" + reset;
  });
  return rows.join("\n") + "\n额度更新于 " + stamp(task.quotaAt,true);
}

export async function openCoding(node:HTMLButtonElement, source:string, id:string | undefined,
  close:()=>void, refit:()=>void) {
  if (node.disabled) return;
  node.disabled = true;
  try {
    const result = await invoke<string>("island_open_coding", {source, id:id ?? "", onlyTool:false});
    if (!node.isConnected) return;
    if (result !== "tool") { close(); return; }
    node.textContent = "已打开工具，未定位会话";
  } catch {
    if (node.isConnected) node.textContent = "未找到会话或工具窗口";
  } finally {
    node.disabled = false;
    if (node.isConnected) refit();
  }
}

export function codingView(body: HTMLElement, getTasks:()=>CodingTask[], refit:()=>void, close:()=>void, cfg:()=>OverlayConfig|undefined) {
  const list = document.createElement("div");
  list.className = "coding-tasks";
  const blank = document.createElement("div");
  blank.className = "tool-note";
  const nodes = new Map<string,HTMLElement>();
  const tabs = document.createElement("div");
  tabs.className = "coding-tabs";
  const filters = ["全部","待确认","运行中","异常"];
  let filter = 0;
  filters.forEach((label,index) => {
    const tab = document.createElement("button");
    tab.textContent = label;
    tab.onclick = () => { filter = index; list.scrollTop = 0; refresh(); };
    tabs.append(tab);
  });
  const daily=document.createElement("div");
  daily.className="tool-note";
  body.append(daily,tabs,list,blank);
  const cleanup=enabled(cfg(),"git") ? gitView(body,getTasks,refit) : undefined;
  function refresh() {
    const now = Date.now();
    const recent = getTasks().filter(t=>now-Math.max(t.updated,t.quotaAt)<86400000);
    const date=new Date(now);
    const today=Math.floor(Date.UTC(date.getFullYear(),date.getMonth(),date.getDate())/86400000)+719163;
    const usage=enabled(cfg(),"tokens")?observedToday(recent,today):undefined;
    daily.hidden=!usage;
    if(usage)daily.textContent="今日已观测 · 各会话合计 "+usage.reduce((a,b)=>a+b,0).toLocaleString()+" Token\n输入 / 输出 / 缓存  "+usage.join(" / ");
    const groups = [recent, ...[["waiting"],["running"],["failed","stopped"]].map(states =>
      recent.filter(task => states.includes(timing(task,now).state)))];
    const tasks = groups[filter];
    tabs.hidden = !recent.length;
    [...tabs.children].forEach((tab,i) => {
      tab.setAttribute("aria-pressed", String(i === filter));
      tab.textContent = filters[i] + (groups[i].length ? " " + groups[i].length : "");
    });
    blank.textContent = recent.length ? "暂无匹配的任务" : "等待新的编程事件。仅显示开启提醒后有更新的会话。";
    const offset = list.scrollTop;
    const visible = new Set(tasks.map(t=>t.id));
    for (const [key,node] of nodes) if (!visible.has(key)) {
      nodes.delete(key);
      node.remove();
    }
    blank.hidden = !!tasks.length;
    list.hidden = !tasks.length;
    tasks.forEach((task,index)=>{
      const {state,label,time} = timing(task,now);
      let row = nodes.get(task.id);
      if (!row) {
        row = document.createElement("article");
        row.className = "coding-task";
        const badge = document.createElement("span");
        const clock = document.createElement("small");
        const quota = document.createElement("div");
        const open = document.createElement("button");
        open.textContent = "查看会话";
        open.onclick = () => void openCoding(open,task.source,task.id,close,refit);
        row.append(taskTitle(task),badge,clock,open,quota,document.createElement("div"));
        nodes.set(task.id,row);
      }
      row.dataset.state = state;
      row.children[1].textContent = state==="running" && enabled(cfg(),"phase") && task.detail ? task.detail : label;
      details(row.children[5] as HTMLElement,task,cfg(),now);
      row.children[2].textContent = time + (task.updated ? " · " + stamp(task.updated) + " 更新" : "");
      row.children[4].textContent = quotaText(task,now);
      if (list.children[index] !== row) list.insertBefore(row,list.children[index] ?? null);
    });
    list.scrollTop = offset;
    refit();
  }
  let timer=0;
  function visibility(){
    window.clearInterval(timer);
    if(!document.hidden){
      refresh();
      timer=window.setInterval(refresh,1000);
    }
  }
  document.addEventListener("visibilitychange",visibility);
  visibility();
  return () => {cleanup?.(); window.clearInterval(timer);document.removeEventListener("visibilitychange",visibility);};
}
