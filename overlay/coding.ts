import { invoke } from "@tauri-apps/api/core";
import "./coding.css";

// Codex and Gemini CLI already include a background in the app icon.
export const codingIcons = new Map([
  ["Codex", { src: "/brands/codex.svg", fullTile: true }],
  ["Claude Code", { src: "/brands/claude.svg", fullTile: false }],
  ["Gemini CLI", { src: "/brands/geminicli.svg", fullTile: true }],
  ["Antigravity", { src: "/brands/antigravity.svg", fullTile: false }],
]);

function taskTitle(task: CodingTask) {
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
  title.append(icon, name, suffix);
  return title;
}

const labels = {
  running:"运行中", waiting:"等待确认", done:"已完成", failed:"失败", stopped:"已中止", unknown:"未知",
};
export interface CodingTask {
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
    state, label: labels[state],
    time: seconds == null ? "耗时未知" : Math.floor(seconds / 60) + "分 " + (seconds % 60) + "秒",
  };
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

export function codingView(body: HTMLElement, getTasks:()=>CodingTask[], refit:()=>void, close:()=>void) {
  const list = document.createElement("div");
  list.className = "coding-tasks";
  const blank = document.createElement("div");
  blank.className = "tool-note";
  blank.textContent = "等待新的编程事件。仅显示开启提醒后有更新的会话。";
  const nodes = new Map<string,HTMLElement>();
  body.append(list,blank);
  function refresh() {
    const now = Date.now();
    const tasks = getTasks().filter(t=>now-Math.max(t.updated,t.quotaAt)<86400000);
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
        row.append(taskTitle(task),badge,clock,open,quota);
        nodes.set(task.id,row);
      }
      row.dataset.state = state;
      row.children[1].textContent = label;
      row.children[2].textContent = time + (task.updated ? " · " + stamp(task.updated) + " 更新" : "");
      row.children[4].textContent = quotaText(task,now);
      if (list.children[index] !== row) list.insertBefore(row,list.children[index] ?? null);
    });
    list.scrollTop = offset;
    refit();
  }
  refresh();
  const timer = window.setInterval(refresh,1000);
  return () => window.clearInterval(timer);
}
