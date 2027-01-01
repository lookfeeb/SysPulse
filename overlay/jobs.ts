import { emit, emitTo, listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { fmtBytesCompact as bytes, fmtSpeed } from "@/utils/format";
import { el } from "./toolElements";
import "./jobs.css";

export type Job = {
  kind: "scan" | "clean" | "large" | "update";
  id: number;
  seq: number;
  at: number;
  phase: string;
  count: number;
  total: number;
  bytes: number;
  speed: number;
  state: "active" | "stopping" | "done" | "partial" | "cancelled" | "incomplete" | "failed";
};
const labels = { scan: "垃圾扫描", clean: "清理", large: "大文件扫描", update: "下载更新" };
const ends = { done: "完成", partial: "部分跳过", cancelled: "已停止", incomplete: "未完整扫描", failed: "失败" };
export const activeJob = (j: Job) => j.state === "active" || j.state === "stopping";
export function present(j: Job) {
  const label = labels[j.kind];
  const count = j.count.toLocaleString("zh-CN");
  if (!activeJob(j)) {
    const end = ends[j.state as keyof typeof ends];
    const text =
      j.state === "failed"
        ? "点击查看详情"
        : j.kind === "clean"
          ? "已释放 " + bytes(j.bytes)
          : j.kind === "large"
            ? "已检查 " + count + " 个文件"
            : j.kind === "scan"
              ? "已发现 " + bytes(j.bytes)
              : "更新已就绪";
    return { title: label + end, detail: text, percent: null };
  }
  if (j.state === "stopping") return { title: "正在停止" + label, detail: "等待当前操作结束", percent: null };
  if (j.kind === "scan" || j.kind === "large")
    return {
      title: label + " · " + count + " 项",
      detail: j.phase || "正在检查文件",
      percent: null,
    };
  if (j.kind === "update" && j.phase) return { title: j.phase, detail: "更新包 " + bytes(j.bytes), percent: null };
  const clean = j.kind === "clean";
  const percent = j.total ? Math.min(99, Math.floor((100 * (clean ? j.count : j.bytes)) / j.total)) : null;
  const progress = percent === null ? "中" : " " + percent + "%";
  return clean
    ? {
        title: label + progress + " · 已释放 " + bytes(j.bytes),
        detail: "已处理 " + count + (j.total ? " / " + j.total.toLocaleString() : "") + " 项",
        percent,
      }
    : {
        title: label + progress + " · " + bytes(j.bytes),
        detail: j.speed ? fmtSpeed(j.speed) : "正在连接",
        percent,
      };
}

export function mergeJob(slots: Map<boolean, Job>, j: Job) {
  const slot = j.kind === "update";
  if ((slots.get(slot)?.seq ?? 0) >= j.seq) return false;
  slots.set(slot, j);
  return true;
}
export async function installJobs(
  strip: HTMLElement,
  refit: () => void,
  change: (text: string) => void,
  close: () => void,
) {
  const card = el("section", "job-list");
  const rail = el("div", "job-rail");
  rail.append(el("i"));
  strip.append(rail);
  const slots = new Map<boolean, Job>();
  const rows = new Map<number, HTMLElement>();
  let enabled = false,
    timer = 0,
    current: Job | undefined;
  function meter(node: HTMLElement, j: Job) {
    const { percent } = present(j);
    node.hidden = !activeJob(j);
    node.classList.toggle("indefinite", percent === null);
    node.style.setProperty("--done", (percent ?? 32) + "%");
  }
  async function open(j = current) {
    if (!j) return;
    close();
    await invoke("show_config_window");
    await emitTo("config", "island:open-job", j.kind);
  }
  function render() {
    clearTimeout(timer);
    const now = Date.now();
    const jobs = enabled
      ? [...slots.values()]
          .filter((j) => activeJob(j) || now - j.at < 4500)
          .sort(
            (a, b) =>
              Number(activeJob(b)) - Number(activeJob(a)) ||
              Number(a.kind === "update") - Number(b.kind === "update"),
          )
      : [];
    const had = rows.size;
    current = jobs[0];
    for (const [id, row] of rows)
      if (!jobs.some((j) => j.id === id)) {
        row.remove();
        rows.delete(id);
      }
    for (const j of jobs) {
      let row = rows.get(j.id);
      if (!row) {
        row = el("article");
        const go = el("button", "job-open"),
          stop = el("button", "job-stop", "停止");
        go.onclick = () => void open(j);
        stop.onclick = async () => {
          stop.disabled = true;
          try {
            if (await invoke<boolean>("cancel_island_job", { id: j.id })) return;
          } catch {}
          stop.disabled = false;
          stop.textContent = "重试停止";
        };
        const meter = el("div", "job-meter");
        meter.append(el("i"));
        go.append(el("strong"), el("small"), meter);
        row.append(go, stop);
        rows.set(j.id, row);
        card.append(row);
      }
      const { title, detail } = present(j);
      row.querySelector("strong")!.textContent = title;
      row.querySelector("small")!.textContent = detail;
      row.querySelector<HTMLElement>(".job-stop")!.hidden = j.kind === "update" || j.state !== "active";
      meter(row.querySelector<HTMLElement>(".job-meter")!, j);
    }
    card.hidden = !jobs.length;
    rail.hidden = true;
    if (current) meter(rail, current);
    change(current ? present(current).title : "");
    if (had !== jobs.length && card.isConnected) refit();
    const remaining = jobs.filter((j) => !activeJob(j)).map((j) => j.at + 4500 - now);
    if (remaining.length) timer = window.setTimeout(render, Math.min(...remaining) + 1);
  }
  await listen<Job>("island:job", ({ payload }) => {
    if (payload && mergeJob(slots, payload)) render();
  });
  await emit("island:jobs-sync");
  render();
  return {
    card,
    open,
    configure(value: boolean) {
      enabled = value;
      render();
    },
  };
}
