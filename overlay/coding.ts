import { totals,type Monitor } from "@/utils/islandMonitor";
import { invoke } from "@tauri-apps/api/core";
import "./coding.css";
import { markProject, renderTimeline, warning } from "./sessionInsights";
import "./taskMotion.css";
import { autoHideScrollbar, el } from "./toolElements";
import { enabled } from "@/utils/islandOptions";
import type { OverlayConfig } from "@/bindings";
import { dailyView, details, gitView, issueText, observedToday, projectName, type Insight } from "./insights";

// Codex and Gemini CLI already include a background in the app icon.
export const codingIcons = new Map([
  ["Codex", { src: "/brands/codex.svg", fullTile: true }],
  ["Claude Code", { src: "/brands/claude.svg", fullTile: false }],
  ["Gemini CLI", { src: "/brands/geminicli.svg", fullTile: true }],
  ["Antigravity", { src: "/brands/antigravity.svg", fullTile: false }],
  ["VS Code Copilot", { src: "/brands/githubcopilot.svg", fullTile: false }],
]);

const phases = new Map([
  ["请求模型","model"], ["编辑代码","edit"], ["分析代码","analyze"], ["压缩","compact"],
  ["读取文件","read"], ["修改代码","edit"], ["运行命令","command"],
  ["执行测试","test"], ["正在构建","build"], ["分析中","analyze"],
  ["思考中","think"], ["推理中","reason"], ["压缩中","compact"],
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
  projectKey?: string;
  projectHue?: number;
  detail?: string;
  id: string;
  source: string;
  restored?: boolean;
  timeline?: [string, number][];
  frequentFailures?: boolean;
  idle?: boolean;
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

export function visibleTasks(tasks: CodingTask[], now: number, cfg?:OverlayConfig) {
  const unique = new Map<string, CodingTask>();
  for (const task of tasks) {
    const old = unique.get(task.id);
    if (!old || task.updated > old.updated || (task.updated === old.updated && old.restored && !task.restored)) {
      unique.set(task.id, task);
    }
  }
  const recent = [...unique.values()];
  const active = recent.filter(task => {
    const {state} = timing(task,now);
    return state === "running" || state === "waiting";
  });
  // A failure gets a short slot after the banner, never ahead of live work.
  if (!active.length && enabled(cfg,"errors")) {
    return recent.filter(t=>t.state==="failed" && t.issue && now-t.updated<12000)
      .sort((a,b)=>b.updated-a.updated).slice(0,1);
  }
  return active.sort((a,b) => Number(b.state === "waiting") - Number(a.state === "waiting") ||
    b.updated - a.updated || a.id.localeCompare(b.id));
}

export function taskStatus(task:CodingTask, state:CodingTask["state"], cfg?:OverlayConfig) {
  if (task.restored && state !== "unknown") return { text: "重启前活动 · 等待更新", phase: taskPhase("") };
  const issue = state === task.state && issueText(task,cfg);
  if (issue) return {text:[issue.reason,issue.retry].filter(Boolean).join(" · "),phase:issue.phase};
  if (state === "running" && task.idle && enabled(cfg,"idleAlert")) return { text:"暂无更新", phase:"idle" };
  const text = state === "running" && enabled(cfg,"phase") && task.detail || labels[state];
  return {text,phase:taskPhase(text)};
}

function updateProject(row: HTMLElement, task: CodingTask, config?: OverlayConfig) {
  markProject(row, task, config);
  const project = projectName(task, config);
  const name = row.querySelector<HTMLElement>(".task-project")!;
  if (name.textContent !== project) name.textContent = project;
  const title = task.source + " · " + project + " · " + task.id.slice(-6);
  if (row.title !== title) row.title = title;
}

export function sessionPreview(task: CodingTask, close: () => void, refit: () => void, show: () => void) {
  const card = el("section","session-preview");
  const head = taskTitle(task);
  const status = el("div","preview-status");
  const label = el("span"), clock = el("time");
  status.append(label,clock);
  const trace = el("div","session-timeline");
  const footer = el("footer");
  const all = el("button","","任务详情");
  all.onclick = show;
  const open = el("button","","查看会话 ↗");
  open.onclick = () => void openCoding(open,task.source,task.id,close,refit);
  footer.append(all,open);
  card.append(head,status,trace,footer);
  function refresh(next: CodingTask | undefined, cfg?: OverlayConfig) {
    if (!next) {
      updateProject(head,task,cfg);
      label.textContent = "会话已退出";
      clock.textContent = "";
      trace.hidden = true;
      return;
    }
    const now = Date.now();
    const { state, seconds } = timing(next,now);
    const { text, phase } = taskStatus(next,state,cfg);
    updateProject(head,next,cfg);
    if (label.textContent !== text) label.textContent = text;
    if (status.dataset.phase !== phase) status.dataset.phase = phase;
    status.toggleAttribute("data-waiting",state === "waiting");
    const duration = seconds == null ? "耗时未知" : "本轮 " + Math.floor(seconds/60) + ":" + String(seconds%60).padStart(2,"0");
    if (clock.textContent !== duration) clock.textContent = duration;
    renderTimeline(trace,next,now,cfg,true);
  }
  return { card, refresh, id:task.id };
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
    const tasks = visibleTasks(getTasks(), now, cfg());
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
      row.toggleAttribute("data-restored", !!task.restored);
      const {text,phase} = taskStatus(task,task.state,cfg());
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
    card.toggleAttribute("data-restored", !!first?.hasAttribute("data-restored"));
    card.hidden = !first;
    const waiting=tasks.filter(t=>!t.restored && t.state==="waiting").length;
    const running=tasks.filter(t=>!t.restored && t.state==="running").length;
    const restored=tasks.filter(t=>t.restored).length;
    const label=[running && "运行 "+running,waiting && "待确认 "+waiting,restored && "等待更新 "+restored].filter(Boolean).join(" · ") || "任务异常";
    if(count.textContent!==label)count.textContent=label;
    if (changed) {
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

// The live counter and the recent activity list intentionally have different scopes.
export function codingGroups(tasks: CodingTask[], now: number, cfg?: OverlayConfig) {
  const unique = new Map<string, CodingTask>();
  for (const t of tasks) {
    if (now - Math.max(t.updated, t.quotaAt) >= 86_400_000) continue;
    const previous = unique.get(t.id);
    if (!previous || previous.updated < t.updated) unique.set(t.id, t);
  }
  const recent = [...unique.values()];
  const active = recent.filter(t => !t.restored && ["running", "waiting"].includes(timing(t, now).state));
  return [
    active,
    active.filter(t => t.state === "waiting"),
    active.filter(t => t.state === "running"),
    recent.filter(t => t.state === "failed" || (active.includes(t) && !!warning(t,cfg))),
    recent,
  ];
}

export function codingView(body: HTMLElement, getTasks:()=>CodingTask[], refit:()=>void, close:()=>void, cfg:()=>OverlayConfig|undefined, session?: string, monitor?:()=>Monitor|undefined) {
  const list = document.createElement("div");
  list.className = "coding-tasks";
  const stopScrollbar = autoHideScrollbar(list);
  const blank = document.createElement("div");
  blank.className = "tool-note";
  const nodes = new Map<string,HTMLElement>();
  const tabs = document.createElement("div");
  tabs.className = "coding-tabs";
  const filters = ["当前","待确认","运行中","异常","近24h"];
  const historyIndex = filters.length - 1;
  let filter: number | undefined = session ? historyIndex : undefined;
  let pendingHighlight = session;
  filters.forEach((label,index) => {
    const tab = document.createElement("button");
    tab.textContent = label;
    tab.onclick = () => { filter = index; list.scrollTop = 0; refresh(); };
    tabs.append(tab);
  });
  const daily=document.createElement("div");
  daily.className="coding-daily";
  const stats=el("div","tool-note");
  body.append(daily,stats,tabs,list,blank);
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
    const groups = codingGroups(getTasks(), now, cfg());
    const recent = groups[historyIndex];
    if (session) recent.sort((a,b) => Number(b.id === session) - Number(a.id === session));
    const date=new Date(now);
    const today=Math.floor(Date.UTC(date.getFullYear(),date.getMonth(),date.getDate())/86400000)+719163;
    const usage=enabled(cfg(),"tokens")?observedToday(recent,today):undefined;
    dailyView(daily,usage);
    const info=monitor?.();
    stats.hidden=!info?.ready || !enabled(cfg(),"errors");
    if(info)stats.textContent=totals(info);
    const selected = filter ?? (groups[0].length ? 0 : historyIndex);
    const tasks = groups[selected];
    tabs.hidden = !recent.length;
    [...tabs.children].forEach((tab,i) => {
      tab.setAttribute("aria-pressed", String(i === selected));
      const count = groups[i].length;
      const showCount = i !== historyIndex && (i === 0 || count > 0);
      const title = filters[i] + (showCount ? " " + count : "");
      if (tab.textContent !== title) {
        tab.textContent = filters[i];
        if (showCount) tab.append(el("span",""," " + count));
      }
    });
    blank.textContent = !recent.length ? "等待客户端发送新事件。" :
      selected === 0 ? "当前没有活跃会话，近期记录见「近24h」。" : "暂无匹配的任务";
    const offset = list.scrollTop;
    const visible = new Set(tasks.map(t=>t.id));
    for (const [key,node] of nodes) if (!visible.has(key)) {
      nodes.delete(key);
      node.remove();
    }
    blank.hidden = !!tasks.length;
    list.hidden = !tasks.length;
    tasks.forEach((task,index)=>{
      const {state,time} = timing(task,now);
      let row = nodes.get(task.id);
      if (!row) {
        row = document.createElement("article");
        row.className = "coding-task";
        row.classList.toggle("from-notice", task.id === session);
        // Consume the cue once per notification, even if a filter recreates the row.
        if (task.id === pendingHighlight) {
          pendingHighlight = undefined;
          if (enabled(cfg(), "taskMotion") && !matchMedia("(prefers-reduced-motion: reduce)").matches) {
            row.animate([
              { backgroundColor: "#3980f52b" },
              { backgroundColor: "#3980f52b", offset: .2 },
              { backgroundColor: "var(--tile)" },
            ], { id: "coding-arrival", duration: 1500, easing: "ease-out" });
          }
        }
        const badge = document.createElement("span");
        const clock = document.createElement("small");
        const insights = el("div","task-insights");
        const open = document.createElement("button");
        open.textContent = "查看会话";
        open.onclick = () => void openCoding(open,task.source,task.id,close,refit);
        row.append(taskTitle(task),badge,clock,open,insights,el("div","session-timeline"));
        nodes.set(task.id,row);
      }
      if (row.dataset.state !== state) row.dataset.state = state;
      updateProject(row.children[0] as HTMLElement, task, cfg());
      const {text:status,phase} = taskStatus(task,state,cfg());
      if (row.children[1].textContent !== status) row.children[1].textContent = status;
      if (row.dataset.phase !== phase) row.dataset.phase = phase;
      details(row.children[4] as HTMLElement,task,cfg(),now,today,quotaText(task,now));
      renderTimeline(row.children[5] as HTMLElement,task,now,cfg());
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
