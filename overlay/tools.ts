import { enabled } from "@/utils/islandOptions";
import { mediaDelay, onMediaChange } from "./mediaEvents";
import { recordCover } from "./recordCover";
import { invoke } from "@tauri-apps/api/core";
import type { Monitor } from "@/utils/islandMonitor";
import { emit, listen } from "@tauri-apps/api/event";
import { installEfficiency } from "./efficiency";
import { button, el } from "./toolElements";
import type { OverlayConfig, IslandMedia } from "@/bindings";
import "./tools.css";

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

export type MusicHover = { track?: IslandMedia; onTrack: (data?: IslandMedia) => void };

function mediaView(body: HTMLElement, refit: () => void, config: () => OverlayConfig | undefined, initial: string,
  remember: (data: IslandMedia) => void, openMusic?: () => void,
  hover?: MusicHover) {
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
  const spectrum = el("span", "player-spectrum");
  spectrum.setAttribute("aria-hidden", "true");
  for (let i = 0; i < 8; i++) spectrum.append(el("i"));
  track.append(cover, text, spectrum);
  const timeline = el("div", "player-time");
  const start = el("span");
  const end = el("span");
  const progress = el("input");
  progress.type = "range";
  progress.min = "0";
  progress.step = "0.1";
  progress.disabled = true;
  let editing = false;
  let dragging = false;
  progress.onpointerdown = () => { dragging = true; };
  progress.onpointerup = () => { dragging = false; };
  progress.onlostpointercapture = () => { dragging = false; };
  function position(value: number) {
    const current = clock(value);
    if (start.textContent !== current) start.textContent = current;
    progress.valueAsNumber = value;
    progress.style.setProperty("--played", (100 * progress.valueAsNumber / Number(progress.max)) + "%");
    const label = current + " / " + end.textContent;
    if (progress.getAttribute("aria-valuetext") !== label) progress.setAttribute("aria-valuetext", label);
  }
  progress.oninput = () => {
    editing = true;
    position(progress.valueAsNumber);
  };
  progress.onchange = () => {
    if (!editing || progress.disabled) return;
    editing = false;
    void refresh("seek", undefined, progress.valueAsNumber);
  };
  progress.onpointercancel = progress.onblur = () => { editing = dragging = false; };
  progress.setAttribute("aria-label", "播放进度");
  timeline.append(start, progress, end);
  const transport = el("div", "transport");
  const prev = button("", () => void refresh("previous"));
  const toggle = button("", () => void refresh("toggle"), "player-toggle");
  const next = button("", () => void refresh("next"));
  setTransportIcon(prev, "previous");
  setTransportIcon(next, "next");
  transport.append(prev, toggle, next);
  if (hover) player.append(track, timeline, transport);
  else if (mini) player.append(track, transport);
  else player.append(source, track, timeline, transport);
  player.hidden = true;
  body.append(player, message);
  let stopped = false;
  let timer = 0;
  let selected = initial;
  let previous: string[] = [];
  let request = 0;
  let busy = false, pending = false, artwork = false;
  let clockTimer = 0;
  const unsubscribe = onMediaChange(changed => {
    artwork ||= changed;
    if (document.hidden) return;
    if (busy) pending = true;
    else void refresh();
  });
  function runClock(data: IslandMedia) {
    window.clearInterval(clockTimer);
    if (!timeline.isConnected || timeline.hidden || !data.playing || document.hidden) return;
    const anchor = performance.now();
    const rate = data.playbackRate ?? 1;
    if (!rate) return;
    clockTimer = window.setInterval(() => {
      if (editing || dragging || player.hidden) return;
      const elapsed = data.elapsed + (performance.now() - anchor) * rate / 1000;
      position(Math.max(0, Math.min(data.duration, elapsed)));
      if (elapsed >= data.duration || elapsed <= 0) window.clearInterval(clockTimer);
    }, 125);
  }
  source.onchange = () => {
    selected = source.value;
    player.hidden = true;
    message.textContent = "正在切换音源…";
    refit();
    void refresh();
  };
  async function refresh(action = "read", snapshot?: IslandMedia, target?: number) {
    const current = ++request;
    busy = true;
    pending = false;
    const key = action === "read" && artwork ? [] : previous;
    if (action === "read" && !snapshot) artwork = false;
    window.clearTimeout(timer);
    const controls = [progress, prev, toggle, next, source];
    const disabled = controls.map(control => control.disabled);
    if (action !== "read") {
      window.clearInterval(clockTimer);
      transport.setAttribute("aria-busy", "true");
      editing = false;
      for (const control of controls) control.disabled = true;
    }
    let delay = 1100;
    const hidden = player.hidden;
    const note = message.textContent;
    try {
      // Paint the strip's track synchronously, then verify it with the player.
      const data = snapshot ?? await invoke<IslandMedia>("island_media", {
        source: selected, action: mini && action === "read" ? "nowPlaying" : action, previous: key, position: target ?? null,
      });
      if (stopped || current !== request) return;
      if (action !== "read") {
        delay = 220;
        return;
      }
      transport.removeAttribute("aria-busy");
      window.clearInterval(clockTimer);
      selected = data.selected;
      spectrum.dataset.source = selected;
      delay = mediaDelay(data.subscribed, selected ? 1100 : mini ? 1500 : 3000, enabled(config(), "eco"));
      remember(data);
      player.hidden = !selected;
      player.dataset.playing = String(!!selected && data.playing);
      message.textContent = selected || mini ? "" : "暂无媒体会话，请先在播放器中播放。";
      if (!selected) {
        editing = false;
        if (hover) hover.track = undefined;
        if (previous.length) {
          recordCover(cover, player, null, false);
          title.textContent = title.title = artist.textContent = artist.title = "";
          track.removeAttribute("aria-label");
        }
        previous = [];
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
      // Retain the current cover and controls when moving to the inbox and back.
      if (hover) hover.track = !changed && data.cover == null && hover.track ? { ...data, cover: hover.track.cover } : data;
      if (changed) {
        // Invalidate a drag that began on the preceding track.
        if (dragging || editing) progress.disabled = true;
        editing = dragging = false;
        title.textContent = title.title = data.title || "未提供曲名";
        artist.textContent = artist.title = data.artist || "未知艺人";
        if (mini) track.setAttribute("aria-label", "打开音乐，" + title.title + "，" + artist.title);
      }
      if (data.cover != null || changed) recordCover(cover,player,data.cover,data.playing);
      else cover.dataset.spin=String(data.playing);
      previous = [selected, data.title, data.artist];
      timeline.hidden = !(data.duration > 0);
      progress.disabled = !data.canSeek || timeline.hidden;
      if (progress.disabled) editing = false;
      if (!timeline.hidden && !editing && !dragging) {
        end.textContent = clock(data.duration);
        progress.max = String(data.duration);
        position(data.elapsed);
        progress.title = data.canSeek ? "调整播放位置" : "播放器不支持调整进度";
      }
      runClock(data);
      setTransportIcon(toggle, data.playing ? "pause" : "play");
      toggle.disabled = !data.canToggle;
      prev.disabled = !data.canPrevious;
      next.disabled = !data.canNext;
    } catch {
      if (stopped || current !== request) return;
      transport.removeAttribute("aria-busy");
      if (action === "read") {
        window.clearInterval(clockTimer);
        if (hover) hover.track = undefined;
        player.hidden = true;
        message.textContent = mini ? "" : "读取媒体会话失败，稍后重试";
      } else {
        controls.forEach((control, i) => { control.disabled = disabled[i]; });
        message.textContent = "播放器未接受操作";
      }
      delay = 2300;
    } finally {
      if (!stopped && current === request) {
        busy = false;
        if (hover && !snapshot && action === "read") hover.onTrack(hover.track);
        if (!snapshot && (hover || !mini || player.hidden !== hidden || note !== message.textContent)) refit();
        if(!document.hidden) timer = window.setTimeout(() => void refresh(), snapshot || pending ? 0 : delay);
      }
    }
  }
  const visibility = () => {
    clearTimeout(timer);
    clearInterval(clockTimer);
    artwork = true;
    if (!document.hidden) {
      if (busy) pending = true;
      else void refresh();
    }
  };
  document.addEventListener("visibilitychange",visibility);
  void refresh("read", hover?.track);
  return () => {
    stopped = true;
    unsubscribe();
    window.clearInterval(clockTimer);
    window.clearTimeout(timer);
    document.removeEventListener("visibilitychange",visibility);
  };
}

export async function installTools(panel: HTMLElement, refit: () => void, hooks: {
  desktop: () => boolean;
  coding: () => boolean;
  onTasks: (tasks: CodingTask[]) => void;
  config: () => OverlayConfig | undefined;
  notify: (source:string,title:string,body:string) => void;
  enter: () => void; back: () => void; close: () => void;
}) {
  const efficiency = installEfficiency(hooks,refit);
  let active: Tool | undefined;
  let coding: ReturnType<typeof codingView> | undefined;
  let tasks: CodingTask[] = [];
  let monitor:Monitor|undefined;
  let subscribed=false;
  await listen<Monitor>("island:monitor",({payload})=>{monitor=payload;});
  await listen<CodingTask[]>("island:tasks", ({payload}) => {
    if (hooks.desktop() && hooks.coding()) {
      tasks = payload;
      hooks.onTasks(tasks);
      coding?.sync();
    }
  });
  let stop = () => {};
  let source = "";
  let playingSource = "";
  let preview: HTMLElement | undefined;
  const reset = () => {
    stop();
    coding = undefined;
    preview = undefined;
    stop = () => {};
    active = undefined;
  };
  function show(tool: Tool, session?: string, returnTo?: () => void) {
    if (!hooks.desktop()) return;
    reset();
    hooks.enter();
    active = tool;
    const card = el("section", "app-card tools-card");
    const head = el("header", "island-heading");
    const back = button("‹", returnTo ?? hooks.back, "island-control");
    back.setAttribute("aria-label", returnTo ? "返回通知中心" : "返回应用");
    const close = button("×", hooks.close, "island-control");
    close.setAttribute("aria-label", "收起");
    head.append(back, el("strong", "", labels[tool]), close);
    const body = el("div", "tool-body");
    card.append(head, body);
    panel.replaceChildren(card);
    if (tool === "music") stop = mediaView(body, refit, hooks.config, source, data => {
      source = data.selected;
      if (data.playing) playingSource = source;
    });
    if (tool === "coding") {
      coding = codingView(body, () => tasks, refit, hooks.close, hooks.config, session,()=>monitor);
      stop = coding.dispose;
    }
    if (tool === "efficiency") stop = efficiency.view(body);
    refit();
  }
  return {
    reset,
    showCoding: (session?: string, back?: () => void) => show("coding", session, back),
    configure() {
      const rebuild = efficiency.configure();
      const watch=hooks.desktop() && hooks.coding();
      if(watch && !subscribed)void emit("island:tasks-sync");
      subscribed=watch;
      if (!hooks.desktop() || !hooks.coding()) {
        tasks = [];
        hooks.onTasks(tasks);
        if (active === "coding") hooks.close();
      }
      if (!hooks.desktop()) {
        source = playingSource = "";
        reset();
      } else if (active === "coding") {
        coding?.sync();
      } else if (active === "efficiency") {
        if (rebuild) show(active);
        else refit();
      }
    },
    musicPreview(hover?: MusicHover) {
      // Notification updates rebuild the card. Move the same controls and keep one timer.
      if (!preview) {
        preview = el("div", "apps-music");
        stop = mediaView(preview, refit, hooks.config, hover ? hover.track?.selected ?? "" : playingSource, data => {
          playingSource = data.selected;
          if (playingSource) source = playingSource;
        }, () => show("music"), hover);
      }
      return preview;
    },
    nav() {
      const bar = el("nav", "island-tools");
      for (const tool of Object.keys(labels) as Tool[]) {
        if (tool === "coding" && !hooks.coding()) continue;
        const item = button("", () => show(tool), "tool-" + tool);
        item.title = item.ariaLabel = labels[tool];
        setButtonIcon(item, navIcons[tool]);
        item.append(el("span","",tool === "efficiency" ? "监控与效率" : labels[tool]));
        bar.append(item);
      }
      return bar;
    }
  };
}
