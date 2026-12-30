import { invoke } from "@tauri-apps/api/core";
import { listen, TauriEvent } from "@tauri-apps/api/event";
import { installEfficiency } from "./efficiency";
import { button, el } from "./toolElements";
import type { OverlayConfig, IslandMedia } from "@/bindings";
import "./tools.css";
import { islandStyle } from "@/utils/islandAppearance";
import { codingView, type CodingTask } from "./coding";

const labels = { music: "音乐", files: "文件中转", coding:"编程任务", efficiency:"监控与效率" };
type Tool = keyof typeof labels;
const navIcons: Record<Tool, string> = {
  music: "M9 17V5l11-2v12M9 8l11-2M9 17a3 3 0 1 1-6 0 3 3 0 1 1 6 0M20 15a3 3 0 1 1-6 0 3 3 0 1 1 6 0",
  files: "M2 8V6a2 2 0 0 1 2-2h5l3 3h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V8Zm0 2h20",
  coding: "M7 7l-5 5 5 5M17 7l5 5-5 5M14 4l-4 16",
  efficiency: "M3 12a9 9 0 1 1 18 0 9 9 0 1 1-18 0M8 12h.1M12 12h.1M16 12h.1",
};
const limit = 32;

export function mergeFiles(current: string[], incoming: string[]) {
  const unique = new Map<string, string>();
  for (const path of [...current, ...incoming]) {
    const key = path.toLowerCase();
    if (path && !unique.has(key)) unique.set(key, path);
  }
  return { paths: [...unique.values()].slice(0, limit), overflow: unique.size > limit };
}

export function clock(seconds: number) {
  const total = Math.max(0, Math.floor(seconds));
  return Math.floor(total / 60) + ":" + String(total % 60).padStart(2, "0");
}

const transportIcons = {
  previous: ["上一曲", "M4 4h3v16H4zm16 0L8 12l12 8z"],
  next: ["下一曲", "M17 4h3v16h-3zM4 4l12 8-12 8z"],
  play: ["播放", "M6 3.5v17l14-8.5z"],
  pause: ["暂停", "M5 4h5v16H5zm9 0h5v16h-5z"],
} as const;

function setTransportIcon(node: HTMLButtonElement, key: keyof typeof transportIcons) {
  if (node.dataset.icon === key) return;
  const [label, d] = transportIcons[key];
  node.dataset.icon = key;
  node.setAttribute("aria-label", label);
  setButtonIcon(node, d);
}

function setButtonIcon(node: HTMLButtonElement, d: string) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  const path = document.createElementNS(svg.namespaceURI, "path");
  path.setAttribute("d", d);
  svg.append(path);
  node.replaceChildren(svg);
}

export function fileLabel(path: string) {
  const pos = path.lastIndexOf("\\");
  return {
    name: path.slice(pos + 1) || path,
    folder: pos < 0 ? "" : path.slice(0, pos === 2 && path[1] === ":" ? 3 : pos),
  };
}

function mediaView(body: HTMLElement, refit: () => void, initial: string, remember: (id: string) => void) {
  const message = el("div", "tool-note", "正在读取播放器…");
  const player = el("div", "island-player");
  const source = el("select", "player-source");
  source.setAttribute("aria-label", "音源");
  const track = el("div", "player-track");
  const cover = el("div", "player-cover", "♫");
  const text = el("div", "player-text");
  const title = el("strong");
  const artist = el("span");
  text.append(title, artist);
  track.append(cover, text);
  const timeline = el("div", "player-time");
  const start = el("span");
  const end = el("span");
  const progress = el("progress");
  progress.setAttribute("aria-label", "播放进度");
  timeline.append(start, progress, end);
  const transport = el("div", "transport");
  const prev = button("", () => void refresh("previous"));
  const toggle = button("", () => void refresh("toggle"), "player-toggle");
  const next = button("", () => void refresh("next"));
  setTransportIcon(prev, "previous");
  setTransportIcon(next, "next");
  transport.append(prev, toggle, next);
  player.append(source, track, timeline, transport);
  player.hidden = true;
  body.append(player, message);
  let stopped = false;
  let timer = 0;
  let selected = initial;
  let previous: string[] = [];
  let request = 0;
  source.onchange = () => {
    selected = source.value;
    player.hidden = true;
    message.textContent = "正在切换音源…";
    void refresh();
  };
  async function refresh(action = "read") {
    const current = ++request;
    window.clearTimeout(timer);
    if (action !== "read") {
      prev.disabled = toggle.disabled = next.disabled = source.disabled = true;
    }
    let delay = 1100;
    try {
      const data = await invoke<IslandMedia>("island_media", { source: selected, action, previous });
      if (stopped || current !== request) return;
      if (action !== "read") {
        delay = 220;
        return;
      }
      selected = data.selected;
      remember(selected);
      player.hidden = !selected;
      message.textContent = selected ? "" : "暂无媒体会话，请先在播放器中播放。";
      if (!selected) {
        previous = [];
        delay = 3000;
        return;
      }
      if (JSON.stringify([...source.options].map(o => o.value)) !== JSON.stringify(data.sources)) {
        source.replaceChildren(...data.sources.map(id => new Option(id, id)));
      }
      source.value = selected;
      source.title = selected;
      source.disabled = data.sources.length < 2;
      title.textContent = title.title = data.title || "未提供曲名";
      artist.textContent = artist.title = data.artist || "未知艺人";
      if (data.cover != null || !data.title || data.title !== previous[1] || selected !== previous[0]) {
        cover.textContent = "♫";
        if (data.cover) {
          const image = el("img");
          image.alt = "";
          image.onerror = () => { cover.textContent = "♫"; };
          image.src = data.cover;
          cover.replaceChildren(image);
        }
      }
      previous = [selected, data.title, data.artist];
      timeline.hidden = !(data.duration > 0);
      if (!timeline.hidden) {
        start.textContent = clock(data.elapsed);
        end.textContent = clock(data.duration);
        progress.max = data.duration;
        progress.value = data.elapsed;
      }
      setTransportIcon(toggle, data.playing ? "pause" : "play");
      toggle.disabled = !data.canToggle;
      prev.disabled = !data.canPrevious;
      next.disabled = !data.canNext;
    } catch {
      if (stopped || current !== request) return;
      message.textContent = action === "read" ? "读取媒体会话失败，稍后重试" : "播放器未接受操作";
      if (action === "read") player.hidden = true;
      delay = 2300;
    } finally {
      if (!stopped && current === request) {
        refit();
        timer = window.setTimeout(() => void refresh(), delay);
      }
    }
  }
  void refresh();
  return () => { stopped = true; window.clearTimeout(timer); };
}

export async function installTools(root: HTMLElement, panel: HTMLElement, refit: () => void, hooks: {
  desktop: () => boolean;
  coding: () => boolean;
  config: () => OverlayConfig | undefined;
  notify: (source:string,title:string,body:string) => void;
  enter: () => void; back: () => void; close: () => void;
}) {
  const efficiency = installEfficiency(hooks,refit);
  let active: Tool | undefined;
  let tasks: CodingTask[] = [];
  await listen<CodingTask[]>("island:tasks", ({payload}) => {
    if (hooks.desktop() && hooks.coding()) tasks = payload;
  });
  let stop = () => {};
  let source = "";
  let files: string[] = [];
  let dragging = false;
  let overflow = false;
  const reset = () => {
    stop();
    stop = () => {};
    active = undefined;
  };
  function show(tool: Tool) {
    if (!hooks.desktop()) return;
    reset();
    hooks.enter();
    active = tool;
    const card = el("section", "app-card tools-card");
    const head = el("header", "island-heading");
    const back = button("‹", hooks.back, "island-control");
    back.setAttribute("aria-label", "返回应用");
    const close = button("×", hooks.close, "island-control");
    close.setAttribute("aria-label", "收起");
    head.append(back, el("strong", "", labels[tool]), close);
    const body = el("div", "tool-body");
    card.append(head, body);
    panel.replaceChildren(card);
    if (tool === "music") stop = mediaView(body, refit, source, id => { source = id; });
    if (tool === "files") fileView(body);
    if (tool === "coding") stop = codingView(body, () => tasks, refit, hooks.close);
    if (tool === "efficiency") stop = efficiency.view(body);
    refit();
  }
  function fileView(body: HTMLElement) {
    const message = el("div", "tool-note", overflow ? "最多暂存 32 项，超出部分未添加" : "");
    const list = el("div", "tool-list file-list");
    const bar = el("div", "file-bar");
    const missing = new Set<string>();
    function render() {
      const scroll = list.scrollTop;
      list.replaceChildren();
      bar.replaceChildren();
      if (!files.length) {
        list.append(el("div", "file-empty", "将文件拖到灵动岛，或点下方选择文件"));
      }
      for (const path of files) {
        const row = el("div", "file-row");
        const label = el("div", "file-name");
        const { name, folder } = fileLabel(path);
        label.append(el("strong", "", name), el("small", "", folder));
        label.title = path;
        if (missing.has(path)) {
          row.classList.add("missing");
          label.prepend(el("span", "", "失效 · "));
        } else draggable(label, [path]);
        const remove = button("×", () => {
          files = files.filter(f => f !== path);
          missing.delete(path);
          overflow = false;
          if (!missing.size) message.textContent = "";
          render();
        }, "island-control");
        remove.setAttribute("aria-label", "移除 " + path);
        row.append(label, remove);
        list.append(row);
      }
      list.scrollTop = scroll;
      const pick = button("选择文件", async () => {
        try {
          const { open } = await import("@tauri-apps/plugin-dialog");
          const picked = await open({ multiple:true, title:"选择要暂存的文件" });
          if (picked?.length && hooks.desktop()) add(picked);
        } catch {
          message.textContent = "文件选择失败";
          if (body.isConnected) refit();
        }
      }, "tool-link");
      bar.append(pick);
      if (files.length) {
        const all = el("span", "drag-all", "拖出全部 (" + files.length + ")");
        draggable(all, files);
        bar.append(all, button("清空", () => {
          files = [];
          overflow = false;
          message.textContent = "";
          render();
        }, "tool-link"));
      }
      if (body.isConnected) refit();
    }
    function draggable(node: HTMLElement, paths: string[]) {
      node.classList.add("file-grip");
      node.onpointerdown = e => {
        if (e.button !== 0 || dragging) return;
        const x = e.clientX, y = e.clientY;
        if (e.isTrusted) node.setPointerCapture(e.pointerId);
        node.onpointermove = m => {
          if (!(m.buttons & 1) || dragging || Math.hypot(x - m.clientX, y - m.clientY) < 5) return;
          node.onpointermove = null;
          if (node.hasPointerCapture(e.pointerId)) node.releasePointerCapture(e.pointerId);
          dragging = true;
          void check(paths, true).finally(() => { dragging = false; });
        };
        node.onpointerup = node.onpointercancel = () => { node.onpointermove = null; };
      };
    }
    async function check(paths: string[], drag: boolean) {
      try {
        const ok = await invoke<boolean[]>("island_files", { paths, drag });
        if (!body.isConnected) return;
        paths.forEach((p, i) => { if (ok[i]) missing.delete(p); else missing.add(p); });
        if (missing.size) {
          message.textContent = "有文件已失效或非本地路径，请移除后重试";
          render();
        }
      } catch {
        if (!body.isConnected) return;
        message.textContent = drag ? "拖出失败，请检查文件和目标窗口" : "暂时无法检查文件";
        refit();
      }
    }
    body.append(list, bar, message);
    render();
    if (files.length) void check(files, false);
  }
  function add(incoming: string[]) {
    ({ paths:files, overflow } = mergeFiles(files, incoming));
    show("files");
  }
  await listen(TauriEvent.DRAG_ENTER, () => {
    if (hooks.desktop() && !dragging) root.classList.add("files-over");
  });
  await listen(TauriEvent.DRAG_LEAVE, () => root.classList.remove("files-over"));
  await listen<{paths:string[]}>(TauriEvent.DRAG_DROP, ({payload}) => {
    root.classList.remove("files-over");
    if (hooks.desktop() && !dragging && payload.paths?.length) add(payload.paths);
  });
  return {
    reset,
    configure() {
      efficiency.configure();
      if (!hooks.desktop() || !hooks.coding()) {
        tasks = [];
        if (active === "coding") hooks.close();
      }
      if (!hooks.desktop()) {
        files = [];
        overflow = false;
        source = "";
        root.classList.remove("files-over");
        reset();
      } else if (active === "efficiency") show(active);
    },
    nav() {
      const bar = el("nav", "island-tools");
      const compact = islandStyle(hooks.config()) !== "classic";
      for (const tool of Object.keys(labels) as Tool[]) {
        if (tool === "coding" && !hooks.coding()) continue;
        const label = { files:"文件",music:"音乐",coding:"编程",efficiency:"更多" }[tool];
        const item = button(label, () => show(tool), "tool-" + tool);
        item.title = item.ariaLabel = labels[tool];
        if (compact) setButtonIcon(item, navIcons[tool]);
        if (tool === "files" && files.length) item.append(el("sup", "", String(files.length)));
        bar.append(item);
      }
      return bar;
    }
  };
}
