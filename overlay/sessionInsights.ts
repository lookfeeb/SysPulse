import type { OverlayConfig } from "@/bindings";
import { enabled } from "@/utils/islandOptions";
import type { CodingTask } from "./coding";
import { el } from "./toolElements";
import "./sessionInsights.css";

// Keep existing colours through reorderings. Separate near-identical hues
// for newly seen projects, and discard keys that leave the task snapshot.
export function projectPalette() {
  const hues = new Map<string,number>();
  return (tasks: CodingTask[]) => {
    const keys = tasks.map(t => t.projectKey || t.project?.trim().toLowerCase());
    const present = new Set(keys);
    for (const key of hues.keys()) if (!present.has(key)) hues.delete(key);
    for (const [i,key] of keys.entries()) {
      if (!key) {
        delete tasks[i].projectHue;
        continue;
      }
      let hue = hues.get(key);
      if (hue == null) {
        let hash = 0;
        for (const c of key) hash = Math.imul(hash,31) + c.charCodeAt(0) | 0;
        hue = (hash >>> 0) % 360;
        const used = [...hues.values()];
        const gap = Math.min(45, Math.floor(165 / Math.max(1,used.length)));
        for (let n=0; n<36; n++) {
          const next = (hue + 137*n) % 360;
          if (used.every(h => Math.abs(h-next) >= gap && Math.abs(h-next) <= 360-gap)) {
            hue = next;
            break;
          }
        }
        hues.set(key,hue);
      }
      tasks[i].projectHue = hue;
    }
  };
}

export function markProject(node: HTMLElement, task: CodingTask, cfg?: OverlayConfig) {
  const color = cfg?.privatePreviews || task.projectHue == null ? "" : "hsl(" + task.projectHue + " 79% 59%)";
  if (node.style.getPropertyValue("--project-color") !== color) node.style.setProperty("--project-color", color);
  node.toggleAttribute("data-project", !!color);
}

export function warning(task: CodingTask, cfg?: OverlayConfig) {
  if (task.restored || !["running","failed"].includes(task.state)) return "";
  if (enabled(cfg,"errors")) {
    if (task.frequentFailures) return "5 分钟内至少 3 次失败";
    if (task.issue?.retrying && (task.issue.attempt ?? 0) >= 3) return "连续重试";
  }
  if (task.idle && enabled(cfg,"idleAlert")) return "3 分钟无新活动";
  return "";
}

// Within a rank rotation still follows the selected session instead of
// restarting every time a different client publishes a new timestamp.
export function attention(task: CodingTask, cfg?: OverlayConfig) {
  if (task.restored) return 0;
  if (task.state === "waiting") return 5;
  if (!enabled(cfg,"priority")) return 1;
  if (enabled(cfg,"errors")) {
    if (task.frequentFailures || task.state === "failed" || (task.detail === "请求异常" && !task.issue?.retrying)) return 4;
    if (task.issue?.retrying && (task.issue.attempt ?? 0) >= 3) return 4;
    if (task.issue?.retrying) return 3;
  }
  return task.idle && enabled(cfg,"idleAlert") ? 2 : 1;
}

export function stageDuration(ms: number) {
  if (ms < 1000) return "<1秒";
  const seconds = Math.floor(ms / 1000);
  return seconds < 60 ? seconds + "秒" : Math.floor(seconds / 60) + "分" + seconds % 60 + "秒";
}

const time = new Intl.DateTimeFormat("zh-CN", { hour:"2-digit", minute:"2-digit", second:"2-digit", hour12:false });
const signatures = new WeakMap<HTMLElement, string>();

export function renderTimeline(node: HTMLElement, task: CodingTask, now: number, cfg?: OverlayConfig, compact = false) {
  const stages = enabled(cfg,"phase") && !task.restored ? task.timeline : undefined;
  const active = task.state === "running" || task.state === "waiting";
  const stale = active && now - task.updated >= 900000;
  const message = stale ? "" : warning(task,cfg);
  const rows = stages?.slice(compact ? -3 : -24) ?? [];
  const key = JSON.stringify([rows, message, active, stale, active ? null : task.updated]);
  if (signatures.get(node) !== key) {
    signatures.set(node, key);
    const old = node.querySelector("ol");
    const offset = old && old.scrollTop + old.clientHeight < old.scrollHeight - 1 ? old.scrollTop : undefined;
    node.replaceChildren();
    node.hidden = !rows.length && !message;
    if (message) node.append(el("div","session-warning",message));
    if (rows.length) {
      const list = el("ol","phase-list");
      const title = el("div","phase-heading",compact ? "最近阶段" : "本轮时间线");
      title.append(el("span","", "阶段用时"));
      node.append(title,list);
      for (const [i,[label,start]] of rows.entries()) {
        const item = el("li");
        const last = i === rows.length - 1;
        const duration = el("time");
        if (last && active) {
          if (stale) duration.textContent = "未知";
          else item.className = "current";
        } else duration.textContent = stageDuration((rows[i+1]?.[1] ?? task.updated) - start);
        item.append(el("small","",time.format(start)),el("span","",label),duration);
        list.append(item);
      }
      if (!compact) requestAnimationFrame(() => {
        if (list.isConnected) list.scrollTop = offset ?? list.scrollHeight;
      });
    }
  }
  if (active && !stale && rows.length) {
    const duration = node.querySelector("li.current time")!;
    const text = stageDuration(now - rows[rows.length-1][1]);
    if (duration.textContent !== text) duration.textContent = text;
  }
}
