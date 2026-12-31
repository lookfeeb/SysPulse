import { invoke } from "@tauri-apps/api/core";
import "./coding.css";
import "./taskMotion.css";
import { autoHideScrollbar, el } from "./toolElements";
import { enabled } from "@/utils/islandOptions";
import type { OverlayConfig } from "@/bindings";
import { dailyView, details, gitView, observedToday, projectName, type Insight } from "./insights";

// Codex and Gemini CLI already include a background in the app icon.
export const codingIcons = new Map([
  ["Codex", { src: "/brands/codex.svg", fullTile: true }],
  ["Claude Code", { src: "/brands/claude.svg", fullTile: false }],
  ["Gemini CLI", { src: "/brands/geminicli.svg", fullTile: true }],
  ["Antigravity", { src: "/brands/antigravity.svg", fullTile: false }],
]);

const phases = new Map([
  ["读取文件","read"], ["修改代码","edit"], ["运行命令","command"],
  ["执行测试","test"], ["正在构建","build"], ["分析中","analyze"],
  ["思考中","think"], ["推理中","reason"],
]);
export function taskPhase(detail?: string) {
  return phases.get(detail ?? "") ?? "";
}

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
  if (compact) {
    const orbit = el("span","task-orbit");
    orbit.append(icon);
    title.append(orbit, name);
  } else title.append(icon, name, el("span","task-project"));
  return title;
}

const labels = {
  running:"运行中", waiting:"等待确认", done:"已完成", failed:"失败", stopped:"已中止", unknown:"未知",
};
export interface CodingTask extends Insight {
  project?: string;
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

function updateProject(row: HTMLElement, task: CodingTask, config?: OverlayConfig) {
  const project = projectName(task, config);
  const name = row.querySelector<HTMLElement>(".task-project")!;
  if (name.textContent !== project) name.textContent = project;
  const title = task.source + " · " + project + " · " + task.id.slice(-6);
  if (row.title !== title) row.title = title;
}

export function taskSummary(getTasks: () => CodingTask[], close: () => void,
  refit: () => void, showAll: () => void, cfg: () => OverlayConfig | undefined) {
  const card = el("section", "task-summary");
  const header = el("header", "summary-header");
  const count = el("strong");
  const all = el("button", "summary-all", "全部任务 ›");
  all.ariaLabel = "全部编程任务";
  all.onclick = showAll;
  header.append(count, all);
  const list = el("div", "summary-list");
  autoHideScrollbar(list);
  card.append(header, list);
  const rows = new Map<string, HTMLButtonElement>();
  function refresh() {
    const now = Date.now();
    const tasks = activeTasks(getTasks(), now);
    // Keep live rows in place as timestamps change. New waiting tasks go first.
    const active = new Set(tasks.map(t => t.id));
    let changed = false;
    for (const [id, row] of rows) {
      if (active.has(id)) continue;
      row.remove();
      rows.delete(id);
      changed = true;
    }
    for (const task of tasks) {
      let row = rows.get(task.id);
      if (!row) {
        const {id, source} = task;
        const open = el("button", "summary-open");
        open.onclick = () => void openCoding(open, source, id, close, refit);
        open.append(taskTitle(task,true), el("span","task-project"),
          el("span","summary-status"), el("time"));
        rows.set(id, open);
        row = open;
        changed = true;
      }
      if (row.dataset.state !== task.state) {
        row.dataset.state = task.state;
        list.insertBefore(row, task.state === "waiting" ? list.querySelector('[data-state="running"]') : null);
      }
      updateProject(row, task, cfg());
      const text = task.state === "running" && enabled(cfg(),"phase") && task.detail || labels[task.state];
      const phase = taskPhase(text);
      if (row.dataset.phase !== phase) row.dataset.phase = phase;
      const status = row.querySelector(".summary-status")!;
      if (status.textContent !== text) status.textContent = text;
      const {seconds} = timing(task, now);
      const elapsed = seconds == null ? "—" : Math.floor(seconds / 60) + ":" + String(seconds % 60).padStart(2,"0");
      const time = row.querySelector("time")!;
      if (time.textContent !== elapsed) time.textContent = elapsed;
    }
    const first = list.firstElementChild as HTMLElement | null;
    const state = first?.dataset.state ?? "";
    const phase = first?.dataset.phase ?? "";
    if (card.dataset.state !== state) card.dataset.state = state;
    if (card.dataset.phase !== phase) card.dataset.phase = phase;
    card.hidden = !first;
    if (changed) {
      count.textContent = "编程任务 · " + tasks.length;
      if (card.isConnected) refit();
    }
  }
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
  const feedback = (message: string) => {
    if (!node.classList.contains("summary-open")) {
      node.textContent = message;
      return;
    }
    const hint = el("span","summary-feedback",message);
    node.append(hint);
    window.setTimeout(() => hint.remove(), 2400);
  };
  try {
    const result = await invoke<string>("island_open_coding", {source, id:id ?? "", onlyTool:false});
    if (!node.isConnected) return;
    if (result !== "tool") { close(); return; }
    feedback("已打开工具，未定位会话");
  } catch {
    if (node.isConnected) feedback("未找到会话或工具窗口");
  } finally {
    node.disabled = false;
    if (node.isConnected) refit();
  }
}

export function codingView(body: HTMLElement, getTasks:()=>CodingTask[], refit:()=>void, close:()=>void, cfg:()=>OverlayConfig|undefined, session?: string) {
  const list = document.createElement("div");
  list.className = "coding-tasks";
  const stopScrollbar = autoHideScrollbar(list);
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
  daily.className="coding-daily";
  body.append(daily,tabs,list,blank);
  let git: ReturnType<typeof gitView> | undefined;
  function syncGit() {
    if (!enabled(cfg(),"git")) {
      git?.dispose();
      git = undefined;
    } else if (git) git.sync();
    else git = gitView(body,getTasks,refit,cfg,session);
  }
  syncGit();
  function refresh() {
    const now = Date.now();
    const recent = getTasks().filter(t=>now-Math.max(t.updated,t.quotaAt)<86400000);
    if (session) recent.sort((a,b) => Number(b.id === session) - Number(a.id === session));
    const date=new Date(now);
    const today=Math.floor(Date.UTC(date.getFullYear(),date.getMonth(),date.getDate())/86400000)+719163;
    const usage=enabled(cfg(),"tokens")?observedToday(recent,today):undefined;
    dailyView(daily,usage);
    const groups = [recent, ...[["waiting"],["running"],["failed","stopped"]].map(states =>
      recent.filter(task => states.includes(timing(task,now).state)))];
    const tasks = groups[filter];
    tabs.hidden = !recent.length;
    [...tabs.children].forEach((tab,i) => {
      tab.setAttribute("aria-pressed", String(i === filter));
      const count = groups[i].length;
      const title = filters[i] + (count ? " " + count : "");
      if (tab.textContent !== title) {
        tab.textContent = filters[i];
        if (count) tab.append(el("span",""," " + count));
      }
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
        row.classList.toggle("from-notice", task.id === session);
        const badge = document.createElement("span");
        const clock = document.createElement("small");
        const insights = el("div","task-insights");
        const open = document.createElement("button");
        open.textContent = "查看会话";
        open.onclick = () => void openCoding(open,task.source,task.id,close,refit);
        row.append(taskTitle(task),badge,clock,open,insights);
        nodes.set(task.id,row);
      }
      if (row.dataset.state !== state) row.dataset.state = state;
      updateProject(row.children[0] as HTMLElement, task, cfg());
      const status = state==="running" && enabled(cfg(),"phase") && task.detail ? task.detail : label;
      if (row.children[1].textContent !== status) row.children[1].textContent = status;
      const phase = taskPhase(status);
      if (row.dataset.phase !== phase) row.dataset.phase = phase;
      details(row.children[4] as HTMLElement,task,cfg(),now,today,quotaText(task,now));
      const clock = time + (task.updated ? " · " + stamp(task.updated) + " 更新" : "");
      if (row.children[2].textContent !== clock) row.children[2].textContent = clock;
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
  return {
    sync() { syncGit(); refresh(); },
    dispose() {
      stopScrollbar();
      git?.dispose();
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange",visibility);
    }
  };
}
