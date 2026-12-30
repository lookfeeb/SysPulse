import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { installEfficiency } from "./efficiency";
import { button, el } from "./toolElements";
import type { OverlayConfig, IslandMedia } from "@/bindings";
import "./tools.css";
import { islandStyle } from "@/utils/islandAppearance";
import { codingView, type CodingTask } from "./coding";

const labels = { music: "音乐", coding:"编程任务", efficiency:"监控与效率" };
type Tool = keyof typeof labels;
const navIcons: Record<Tool, string> = {
  music: "M9 17V5l11-2v12M9 8l11-2M9 17a3 3 0 1 1-6 0 3 3 0 1 1 6 0M20 15a3 3 0 1 1-6 0 3 3 0 1 1 6 0",
  coding: "M7 7l-5 5 5 5M17 7l5 5-5 5M14 4l-4 16",
  efficiency: "M3 12a9 9 0 1 1 18 0 9 9 0 1 1-18 0M8 12h.1M12 12h.1M16 12h.1",
};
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
  node.title = label;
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

function mediaView(body: HTMLElement, refit: () => void, initial: string,
  remember: (data: IslandMedia) => void, openMusic?: () => void) {
  const mini = !!openMusic;
  const message = el("div", "tool-note", mini ? "" : "正在读取播放器…");
  const player = el("div", mini ? "mini-player" : "island-player");
  const source = el("select", "player-source");
  source.setAttribute("aria-label", "音源");
  const track = openMusic ? button("", openMusic, "player-track") : el("div", "player-track");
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
  if (mini) player.append(track, transport);
  else player.append(source, track, timeline, transport);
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
      transport.setAttribute("aria-busy", "true");
      prev.disabled = toggle.disabled = next.disabled = source.disabled = true;
    }
    let delay = 1100;
    const hidden = player.hidden;
    const note = message.textContent;
    try {
      const data = await invoke<IslandMedia>("island_media", {
        source: selected, action: mini && action === "read" ? "nowPlaying" : action, previous,
      });
      if (stopped || current !== request) return;
      if (action !== "read") {
        delay = 220;
        return;
      }
      transport.removeAttribute("aria-busy");
      selected = data.selected;
      remember(data);
      player.hidden = !selected;
      message.textContent = selected || mini ? "" : "暂无媒体会话，请先在播放器中播放。";
      if (!selected) {
        if (previous.length) {
          cover.textContent = "♫";
          title.textContent = title.title = artist.textContent = artist.title = "";
          track.removeAttribute("aria-label");
        }
        previous = [];
        delay = mini ? 1500 : 3000;
        return;
      }
      if (!mini) {
        if (JSON.stringify([...source.options].map(o => o.value)) !== JSON.stringify(data.sources)) {
          source.replaceChildren(...data.sources.map(id => new Option(id, id)));
        }
        source.value = source.title = selected;
        source.disabled = data.sources.length < 2;
      }
      const changed = selected !== previous[0] || data.title !== previous[1] || data.artist !== previous[2];
      if (changed) {
        title.textContent = title.title = data.title || "未提供曲名";
        artist.textContent = artist.title = data.artist || "未知艺人";
        if (mini) track.setAttribute("aria-label", "打开音乐，" + title.title + "，" + artist.title);
      }
      if (data.cover != null || changed) {
        cover.textContent = "♫";
        if (data.cover) {
          const image = el("img");
          image.alt = "";
          image.draggable = false;
          image.onerror = () => { if (cover.contains(image)) cover.textContent = "♫"; };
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
      transport.removeAttribute("aria-busy");
      if (action === "read") {
        player.hidden = true;
        message.textContent = mini ? "" : "读取媒体会话失败，稍后重试";
      } else {
        message.textContent = "播放器未接受操作";
      }
      delay = 2300;
    } finally {
      if (!stopped && current === request) {
        if (!mini || player.hidden !== hidden || note !== message.textContent) refit();
        timer = window.setTimeout(() => void refresh(), delay);
      }
    }
  }
  void refresh();
  return () => { stopped = true; window.clearTimeout(timer); };
}

export async function installTools(panel: HTMLElement, refit: () => void, hooks: {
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
  let playingSource = "";
  let preview: HTMLElement | undefined;
  const reset = () => {
    stop();
    preview = undefined;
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
    if (tool === "music") stop = mediaView(body, refit, source, data => {
      source = data.selected;
      if (data.playing) playingSource = source;
    });
    if (tool === "coding") stop = codingView(body, () => tasks, refit, hooks.close);
    if (tool === "efficiency") stop = efficiency.view(body);
    refit();
  }
  return {
    reset,
    configure() {
      const rebuild = efficiency.configure();
      if (!hooks.desktop() || !hooks.coding()) {
        tasks = [];
        if (active === "coding") hooks.close();
      }
      if (!hooks.desktop()) {
        source = playingSource = "";
        reset();
      } else if (active === "efficiency") {
        if (rebuild) show(active);
        else refit();
      }
    },
    musicPreview() {
      // Notification updates rebuild the card. Move the same controls and keep one timer.
      if (!preview) {
        preview = el("div", "apps-music");
        stop = mediaView(preview, refit, playingSource, data => {
          playingSource = data.selected;
          if (playingSource) source = playingSource;
        }, () => show("music"));
      }
      return preview;
    },
    nav() {
      const bar = el("nav", "island-tools");
      const compact = islandStyle(hooks.config()) !== "classic";
      for (const tool of Object.keys(labels) as Tool[]) {
        if (tool === "coding" && !hooks.coding()) continue;
        const label = { music:"音乐",coding:"编程",efficiency:"更多" }[tool];
        const item = button(label, () => show(tool), "tool-" + tool);
        item.title = item.ariaLabel = labels[tool];
        if (compact) setButtonIcon(item, navIcons[tool]);
        bar.append(item);
      }
      return bar;
    }
  };
}
