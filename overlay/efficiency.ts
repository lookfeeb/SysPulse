import { getCurrentWindow } from "@tauri-apps/api/window";
import { invoke } from "@tauri-apps/api/core";
import type { BandwidthProcess, ClipboardPage, OverlayConfig } from "@/bindings";
import { fmtSpeed } from "@/utils/format";
import { autoHideScrollbar, button, el } from "./toolElements";
import { bandwidthFailure, Countdown, leaders, type Direction } from "./efficiencyState";

const tabs = { timer:"计时器", bandwidth:"带宽", clipboard:"剪贴板" };
type Tab = keyof typeof tabs;
type Options = {
  config: () => OverlayConfig | undefined;
  notify: (source:string, title:string, body:string) => void;
  close: () => void;
};

function disabledPane(body: HTMLElement, name: string, close: () => void) {
  body.append(el("div", "tool-note", "在「通用 → 灵动岛」中开启" + name + "。"),
    button("打开设置", () => { close(); void invoke("show_config_window"); }, "tool-link"));
}

function bandwidthView(body: HTMLElement, refit: () => void) {
  let rows: BandwidthProcess[] | null = null;
  let direction: Direction = "downloadBytesPerSec";
  let stopped = false, timeout = 0, attempts = 0;
  const list = el("div","traffic-list");
  const note = el("div","tool-note");
  const menu = el("div","traffic-switch");
  const down = button("↓ 下载", () => { direction = "downloadBytesPerSec"; render(); });
  const up = button("↑ 上传", () => { direction = "uploadBytesPerSec"; render(); });
  const retry = button("重试", () => { retry.hidden = true; attempts = 0; void sample(); }, "tool-link");
  retry.hidden = true;
  menu.append(down, up);
  body.append(menu, list, note, retry);
  function render() {
    up.setAttribute("aria-pressed", String(direction === "uploadBytesPerSec"));
    down.setAttribute("aria-pressed", String(direction === "downloadBytesPerSec"));
    list.replaceChildren();
    if (rows) {
      const top = leaders(rows,direction);
      for (const [index,row] of top.entries()) {
        const item = el("div","bandwidth-row");
        const name = el("span","",row.name);
        name.title = row.name + " · PID " + row.pid;
        item.append(el("small","",String(index+1)),name,el("strong","",fmtSpeed(row[direction])));
        item.style.setProperty("--share", (row[direction]/top[0][direction]*100) + "%");
        list.append(item);
      }
      note.textContent = top.length ? "每秒更新 · 按进程统计" : "当前方向暂无流量";
    }
    refit();
  }
  async function sample() {
    try {
      const latest = await invoke<BandwidthProcess[] | null>("island_bandwidth");
      if (stopped) return;
      rows = latest;
      if (rows) attempts = 0;
      if (!rows) note.textContent = "正在获取首秒流量…";
      render();
      timeout = window.setTimeout(sample, rows ? 1000 : 200);
    } catch (error) {
      if (stopped) return;
      rows = null;
      const { message, delay } = bandwidthFailure(error, attempts);
      note.textContent = message;
      retry.hidden = delay > 0;
      if (delay) {
        attempts++;
        timeout = window.setTimeout(sample, delay);
      }
      render();
    }
  }
  render();
  void sample();
  return () => { stopped = true; window.clearTimeout(timeout); };
}

const clipboard = (action:string, id?:number) =>
  invoke<ClipboardPage>("island_clipboard_history",{action,id:id ?? null});

export function installEfficiency(hooks: Options, refit: () => void) {
  const secondary = getCurrentWindow().label.startsWith("overlay-screen-");
  let tab: Tab = "timer";
  let bandwidthEnabled = false;
  const timer = new Countdown();
  let tick = 0;
  let mode = "专注";
  let minutes = 25;
  let paintTimer: (() => void) | undefined;
  let enabled = false, paused = false, polling = 0, generation = 0;
  let showClipboard: (() => void) | undefined;

  function updateTimer() {
    if (timer.finish(Date.now())) {
      window.clearInterval(tick);
      hooks.notify("计时器", mode + "结束", minutes + " 分钟已到" + (mode === "专注" ? "，休息一下吧" : ""));
    }
    paintTimer?.();
  }

  function timerView(body: HTMLElement) {
    const card = el("div","timer-panel");
    const preset = el("select","timer-preset");
    preset.setAttribute("aria-label","计时模式");
    for (const [name,duration] of [["专注",25],["短休",5],["长休",15]] as const) {
      preset.add(new Option(name + " · " + duration + " 分钟", name));
    }
    const group = el("optgroup");
    group.label = "倒计时";
    for (let i=1;i<=120;i++) group.append(new Option("倒计时 · " + i + " 分钟",String(i)));
    preset.append(group);
    preset.value = mode === "倒计时" ? String(minutes) : mode;
    preset.onchange = () => {
      const n = Number(preset.value);
      mode = n ? "倒计时" : preset.value;
      minutes = n || (mode === "专注" ? 25 : mode === "短休" ? 5 : 15);
      timer.reset(minutes);
      paint();
    };
    const readout = el("strong","timer-readout");
    const progress = el("progress","timer-progress");
    progress.setAttribute("aria-label","计时进度");
    const status = el("div","timer-status");
    status.setAttribute("role","status");
    const actions = el("div","timer-actions");
    const start = button("", () => {
      const now = Date.now();
      if (timer.running) {
        if (timer.left(now) === 0) { updateTimer(); return; }
        timer.pause(now);
        window.clearInterval(tick);
      } else {
        timer.start(now);
        tick = window.setInterval(updateTimer,500);
      }
      paint();
    }, "timer-start");
    const cancel = button("取消", () => {
      window.clearInterval(tick);
      timer.reset(minutes);
      paint();
    }, "timer-cancel");
    function paint() {
      const left = timer.left(Date.now());
      const sec = Math.ceil(left / 1000);
      readout.textContent = String(Math.floor(sec / 60)).padStart(2,"0") + ":" + String(sec % 60).padStart(2,"0");
      progress.max = timer.duration;
      progress.value = timer.duration - left;
      const active = timer.started && !timer.done;
      preset.disabled = active;
      cancel.disabled = !active;
      start.textContent = timer.running ? "暂停" : timer.done ? "再来一次" : active ? "继续" : "开始";
      const text = timer.done ? mode + "结束" : timer.running ? mode + "中" : active ? "已暂停" : "准备开始";
      if (status.textContent !== text) status.textContent = text;
    }
    actions.append(start,cancel);
    card.append(preset,readout,progress,status,actions);
    body.append(card);
    paintTimer = paint;
    updateTimer();
    return () => { paintTimer = undefined; };
  }

  // Only broadcast invalidation. The shared native history remains the source of truth.
  const changes = new BroadcastChannel("island.clipboard.change");
  let invalidated = false;
  function setPaused(value: boolean) {
    paused = value;
    invalidated = false;
  }
  function invalidateClipboard() {
    if (!enabled) return;
    generation++;
    invalidated = true;
    schedule();
  }
  changes.onmessage = invalidateClipboard;
  // Skip clipboard IPC while paused. Ignore late replies after changing settings.
  function schedule() {
    window.clearTimeout(polling);
    if (!enabled || (paused && !invalidated) || (secondary && !showClipboard)) return;
    const request = generation;
    polling = window.setTimeout(async () => {
      if (request !== generation) return;
      if (showClipboard) { showClipboard(); return; }
      try {
        const page = await clipboard("poll");
        if (request === generation) setPaused(page.paused);
      } catch { /* Windows may have the clipboard locked momentarily. */ }
      if (request === generation) schedule();
    },750);
  }

  function clipboardView(body: HTMLElement) {
    const bar = el("div","clip-bar");
    const list = el("div","tool-list clip-list");
    const stopScrollbar = autoHideScrollbar(list);
    const note = el("div","tool-note");
    note.setAttribute("role","status");
    const pause = button(paused ? "恢复记录" : "暂停记录", () => void request(paused ? "resume" : "pause"), "tool-link");
    const clear = button("清空", () => void request("clear"), "tool-link");
    bar.append(pause,clear);
    const pane = el("div","clipboard-pane");
    pane.append(bar,list,note);
    body.append(pane);
    let last = "", busy = false, stopped = false, reading=false, seq=0;
    async function request(action = "list", id?:number) {
      if (busy || stopped || (reading && action==="list")) return;
      const current=++seq;
      const version=generation;
      busy=action!=="list";
      reading=!busy;
      window.clearTimeout(polling);
      try {
        const page = await clipboard(action,id);
        if (["pause","resume","clear","delete"].includes(action)) {
          changes.postMessage("changed");
          // Only the pane is gone. The primary window still owns background polling.
          if (stopped && generation===version) {
            if (showClipboard) invalidateClipboard();
            else {
              generation++;
              setPaused(page.paused);
              schedule();
            }
          }
        }
        if (stopped || current!==seq || generation!==version) return;
        setPaused(page.paused);
        pause.textContent = paused ? "恢复记录" : "暂停记录";
        clear.disabled = !page.items.length;
        const signature = page.items.map(i => i.id).join(",");
        const message = action === "copy" ? "已复制" : paused ? "已暂停记录" :
          page.items.length ? "点击记录即可复制" : "暂无记录，仅记录新复制的内容";
        if (last !== signature) {
          last = signature;
          const scroll = list.scrollTop;
          list.replaceChildren();
          for (const item of page.items) {
            const row = el("div","clip-row");
            const copy = button("", () => void request("copy",item.id),"clip-copy");
            const time = new Date(item.at).toLocaleTimeString([], {hour:"2-digit",minute:"2-digit"});
            copy.append(el("small","",time),el("span","",item.preview));
            const remove = button("×", () => void request("delete",item.id),"island-control");
            remove.setAttribute("aria-label","删除记录");
            row.append(copy,remove);
            list.append(row);
          }
          list.scrollTop = scroll;
        }
        if (note.textContent !== message) note.textContent = message;
      } catch {
        if (!stopped && current===seq && generation===version) note.textContent = "剪贴板暂不可用，请重试";
      } finally {
        if(current!==seq)return;
        reading=busy=false;
        if (!stopped) { refit(); schedule(); }
      }
    }
    showClipboard = () => void request();
    showClipboard();
    return () => {
      stopped = true;
      stopScrollbar();
      showClipboard = undefined;
      schedule();
    };
  }

  function configure() {
    const cfg = hooks.config();
    const next = !!(cfg?.desktop && cfg.clipboardHistory);
    const nextBandwidth = !!(cfg?.desktop && cfg.bandwidthMonitor);
    const rebuild = (tab === "bandwidth" && bandwidthEnabled !== nextBandwidth)
      || (tab === "clipboard" && enabled !== next);
    bandwidthEnabled = nextBandwidth;
    if (enabled !== next) {
      enabled = next;
      setPaused(false);
      generation++;
      schedule();
      if (next && !secondary) void clipboard("poll").catch(() => {});
    }
    if (!cfg?.desktop) {
      window.clearInterval(tick);
      timer.reset(minutes);
      tab = "timer";
    }
    return rebuild;
  }

  function view(body: HTMLElement) {
    const menu = el("nav","efficiency-tabs");
    const content = el("div","efficiency-content");
    let stop = () => {};
    function select(next:Tab) {
      stop();
      stop = () => {};
      tab = next;
      for (const node of menu.querySelectorAll("button")) node.setAttribute("aria-pressed",String(node.dataset.tab === next));
      content.replaceChildren();
      if (tab === "timer") stop = timerView(content);
      else if (tab === "bandwidth" && bandwidthEnabled) stop = bandwidthView(content,refit);
      else if (tab === "clipboard" && enabled) stop = clipboardView(content);
      else disabledPane(content,tab === "clipboard" ? "剪贴板历史" : "进程带宽排行",hooks.close);
      refit();
    }
    for (const key of Object.keys(tabs) as Tab[]) {
      const node = button(tabs[key], () => { if (key !== tab) select(key); });
      node.dataset.tab = key;
      menu.append(node);
    }
    body.append(menu,content);
    select(tab);
    return () => stop();
  }
  return { view, configure };
}
