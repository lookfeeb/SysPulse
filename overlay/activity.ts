import { invoke } from "@tauri-apps/api/core";
import type { IslandMedia } from "@/bindings";
import { mediaDelay, onMediaChange } from "./mediaEvents";
import { recordCover } from "./recordCover";
import { enabled } from "@/utils/islandOptions";
import type { OverlayConfig } from "@/bindings";
import { visibleTasks, taskPhase, timing, type CodingTask } from "./coding";
import { sessionIcons } from "./sessionIcons";
import { issueText } from "./insights";
import { attention } from "./sessionInsights";
import { clock } from "./tools";
import { el } from "./toolElements";
import { installStripMotion } from "./stripLayout";
import "./activity.css";

export function stripTask(tasks: CodingTask[], now: number, index: number, cfg?:OverlayConfig, selectedId?: string) {
  const active = visibleTasks(tasks, now, cfg);
  const live = active.filter(t => !t.restored);
  const highest = live.reduce((rank,t) => Math.max(rank,attention(t,cfg)),0);
  const group = live.length ? live.filter(t => attention(t,cfg) === highest) : active;
  if (!group.length) return;
  // Updates can reorder the list several times a second. Rotate relative to
  // the displayed task, with waiting tasks always taking priority.
  const current = selectedId ? group.findIndex(t => t.id === selectedId) : 0;
  const task = group[current < 0 ? 0 : (current + index) % group.length];
  const { seconds } = timing(task, now);
  const time = task.restored ? "等待更新" : task.state === "waiting" ? "待确认" : seconds == null ? "运行中" : clock(seconds);
  return { ...task, time, count: group.length, sessions: live.length ? live : [task] };
}

export function layout(music:boolean, coding:boolean, dual:boolean, system:string) {
  if (music && coding && dual) return "dual";
  return coding ? "coding" : music ? "music" : system ? "system" : "";
}

export function installActivity(root:HTMLElement, strip:HTMLElement, panel:HTMLElement, refit:()=>void) {
  const view = el("div","strip-activity");
  view.setAttribute("role","img");
  const music = el("div","zone soundtrack"), code = el("div","zone compiler");
  const art = el("span","activity-art"), title = el("strong"), wave = el("span","activity-wave");
  const icons = sessionIcons(), name = el("strong"), time = el("time");
  const source = el("span","phase-source");
  const projectName = el("span","phase-project");
  const phaseText = el("span","phase-text");
  const system = el("strong","system-activity");
  wave.append(...Array.from({length:5},()=>el("i")));
  music.append(art,title,wave);
  code.append(icons.group,name,time);
  view.append(music,code,system);
  strip.append(view);
  let tasks:CodingTask[] = [], cfg:OverlayConfig|undefined;
  let track:IslandMedia|undefined, previous:string[] = [];
  let generation=0, poll=0, tick=0, switchAt=0, collecting=false;
  let systemText="",jobText="";
  let measuredTask = "", labelKey = "", selectedId = "";
  const motion = installStripMotion(root, strip, view);
  let activityCount = 0, previousSessions = 0;
  // Keep the strip live above hover previews. Click-open panels and notices
  // still take over, and the existing shape stays locked until collapse.
  const hovering = () => panel.matches('[data-view="overview"],[data-view="inbox"]');
  const visible = () => !!cfg?.desktop && !document.hidden && !root.classList.contains("retracted")
    && document.body.matches(".island") && (!document.body.matches(".expanded") || hovering());
  function render() {
    clearTimeout(tick);
    // The native window keeps the grabbed strip's clip until release.
    // Keep accepting task and job updates, but paint the latest only once.
    if (root.hasAttribute("data-strip-drag")) return;
    const now=Date.now();
    // Include the dwell delay before the preview opens, and its exit animation.
    // Real task updates (including waiting requests) still render immediately.
    if (switchAt && (strip.matches(":hover") || (document.body.matches(".expanded") && hovering()))) {
      switchAt = now + 4500;
    }
    const advance = switchAt > 0 && now >= switchAt;
    const showing = visible();
    const candidate = showing ? stripTask(tasks,now,advance ? 1 : 0,cfg,selectedId) : undefined;
    // A checkpoint is not live work. Do not cover a real job or playback with it.
    const running = candidate?.restored && (jobText || track?.playing || systemText) ? undefined : candidate;
    if (!running || running.count < 2) switchAt = 0;
    else if (!switchAt || advance || selectedId !== running.id) switchAt = now + 4500;
    selectedId = running?.id ?? "";
    let sizeKey = "";
    const state=showing ? layout(!!track?.playing && (!jobText || !!running),!!running,enabled(cfg,"dual"),jobText||systemText) : "";
    const dynamic = enabled(cfg,"dynamic");
    const limit = dynamic ? 5 : state === "dual" ? 2 : 3;
    const oldState = strip.dataset.activity ?? "";
    const sessions = running?.sessions.length ?? 0;
    const positions = oldState !== state || previousSessions !== sessions ? motion.positions() : undefined;
    previousSessions = sessions;
    const { slots, descriptions } = icons.update(running?.sessions ?? [], selectedId, limit, cfg);
    const count = slots + Number(state==="dual" || state==="music" || state==="system");
    const countDelta = count - activityCount || Number(state === "dual") - Number(oldState === "dual");
    activityCount = count;
    const extra = String(Math.max(0, slots - 1));
    const slotsChanged = strip.dataset.extraIcons !== extra;
    if (slotsChanged) {
      strip.dataset.extraIcons = extra;
      strip.style.setProperty("--extra-icons", extra);
      code.toggleAttribute("data-parallel", slots > 1);
    }
    if(running) {
      const issue = issueText(running,cfg);
      const vertical = document.body.matches(".vertical");
      let detail = enabled(cfg,"phase") && running.state==="running" ? running.detail || "运行中" : "";
      let clockText = running.time;
      if (running.restored) {
        detail = "";
      } else if (running.idle && enabled(cfg,"idleAlert") && !issue) {
        detail = "暂无更新";
      } else if (issue) {
        detail = issue.reason || issue.retry;
        clockText = issue.reason ? issue.retry : "";
        if (vertical && running.issue?.status) {
          detail = String(running.issue.status);
          if (running.issue.limit) clockText = issue.retry.replace(/^重试 /,"");
        }
      }
      const project = !cfg?.privatePreviews && running.project?.trim();
      const showProject = !issue && project && state === "coding" && enabled(cfg,"dynamic") && !vertical;
      // Keep source, project and timer mounted across tool events. Only an
      // actual change of label structure needs to rebuild the separators.
      const nextKey = [running.source, showProject ? project : "", !!detail].join("\n");
      if (labelKey !== nextKey) {
        labelKey = nextKey;
        source.textContent = running.source;
        projectName.textContent = showProject ? project : "";
        name.replaceChildren(source);
        if (showProject) name.append(el("span","phase-separator"," · "),projectName);
        if (detail) name.append(el("span","phase-separator"," · "),phaseText);
      }
      if (phaseText.textContent !== detail) phaseText.textContent = detail;
      const regular = !running.restored && !issue && running.state === "running";
      code.toggleAttribute("data-running", regular);
      code.toggleAttribute("data-restored", !!running.restored);
      const phase = issue?.phase ?? (detail === "暂无更新" ? "idle" : taskPhase(detail));
      if (code.dataset.phase !== phase) code.dataset.phase = phase;
      time.hidden = !clockText || detail === clockText;
      if (time.textContent !== clockText) time.textContent = clockText;
      // Corresponds to the reserved slots in activity.css. Exceptional labels
      // (e.g. a retry reason) and long sessions can still expand the strip.
      const normalPhase = regular && detail.length <= 4;
      const normalClock = regular && clockText.length <= 6;
      sizeKey = [labelKey, normalPhase ? "phase" : detail,
        time.hidden ? "" : normalClock ? "time" : clockText.replace(/\d/g,"0")].join("/");
      tick=window.setTimeout(render,1000);
    } else {
      labelKey = "";
      name.textContent=time.textContent="";
    }
    let signal: string = state;
    if (running?.restored) signal = "";
    else if (running?.state === "waiting") signal = "wait";
    else if (running && (running.state==="failed" || code.dataset.phase === "failure")) signal = "error";
    else if (running && ["retry","idle"].includes(code.dataset.phase ?? "")) signal = "wait";
    else if (running && state!=="dual") signal = code.dataset.phase || "coding";
    if ((strip.dataset.signal ?? "") !== signal) {
      if (signal) strip.dataset.signal = signal;
      else delete strip.dataset.signal;
    }
    view.toggleAttribute("data-waiting",!running?.restored && running?.state==="waiting");
    music.hidden=state!=="dual" && state!=="music";
    code.hidden=!running;
    system.hidden=state!=="system";
    const jobLabel = document.body.matches(".vertical") ? jobText.replace(" · 已释放 ", " · ").replace("大文件扫描 · ", "大文件 · ") : jobText;
    system.textContent=system.hidden ? "" : jobLabel || systemText;
    view.ariaLabel=[!music.hidden && title.textContent,name.textContent,!time.hidden && time.textContent,...descriptions,system.textContent].filter(Boolean).join("，");
    const shapeChanged=strip.dataset.shape!==state && (!document.body.matches(".expanded")||!cfg?.desktop);
    if(shapeChanged)strip.dataset.shape=state;
    // Only remeasure when the label structure or digit count changes.
    const key = state === "coding" ? sizeKey : state === "music" ? title.textContent
      : state === "system" ? system.textContent.replace(/\d/g, "0") : "";
    const measure = state && enabled(cfg,"dynamic") && !document.body.matches(".vertical")
      && !root.matches(".tray-hover, .menu-open") ? state + "/" + key : "";
    const resized = measuredTask !== measure;
    measuredTask = measure;
    const changed = oldState !== state;
    if (shapeChanged || resized || changed || slotsChanged) {
      if (changed || shapeChanged || countDelta) motion.cancel();
      if(state) strip.dataset.activity=state;
      else delete strip.dataset.activity;
      if (document.body.matches(".expanded")) {
        if ((resized || slotsChanged) && strip.dataset.shape) refit();
      } else {
        const vertical = document.body.matches(".vertical");
        const span = () => vertical ? strip.offsetHeight : strip.offsetWidth;
        const before = span();
        refit();
        const delta = span() - before;
        if (delta && !changed) motion.cancel();
        if ((!running || enabled(cfg,"taskMotion")) && visible()) motion.play(delta, changed, countDelta, positions);
      }
    }
  }
  function updateTrack(data?: IslandMedia) {
    const changed = data?.selected !== previous[0] || data?.title !== previous[1] || data?.artist !== previous[2];
    track = data?.selected ? {...data, cover: data.cover ?? (changed ? null : track?.cover ?? null)} : undefined;
    previous = track ? [track.selected, track.title, track.artist] : [];
    wave.dataset.source = track?.selected ?? "";
    if (changed) title.textContent = track ? track.title || track.artist || "正在播放" : "";
    recordCover(art,view,track?.cover,!!track?.playing);
  }
  let reading = false, pending = false, artwork = true;
  onMediaChange(changed => {
    artwork ||= changed;
    if (!collecting) return;
    if (reading) pending = true;
    else void read(generation);
  });
  async function read(session:number) {
    clearTimeout(poll);
    reading = true;
    pending = false;
    const key = artwork ? [] : previous;
    artwork = false;
    let delay=2500;
    try {
      const data=await invoke<IslandMedia>("island_media",{source:previous[0]??"",action:"nowPlaying",previous:key});
      if(session!==generation) return;
      updateTrack(data);
      delay=mediaDelay(data.subscribed,track?.playing ? 1400 : 2500, enabled(cfg,"eco"));
    } catch {
      if(session!==generation) return;
      updateTrack();
      delay=6000;
    } finally {
      if(session===generation) {
        render();
        reading=false;
        poll=window.setTimeout(()=>void read(session), pending ? 0 : delay);
      }
    }
  }
  function sync() {
    root.toggleAttribute("data-task-motion",!!cfg?.desktop && enabled(cfg,"taskMotion") && !document.hidden);
    const playerOwnsPoll = document.body.matches(".expanded") && !!panel.querySelector(".hover-player");
    const next = visible() && !root.hasAttribute("data-strip-drag") && enabled(cfg,"music") && !playerOwnsPoll;
    if(!cfg?.desktop || !enabled(cfg,"music")) {
      track=undefined;previous=[];art.replaceChildren();title.textContent="";
    }
    if(collecting!==next) {
      collecting=next;
      clearTimeout(poll);
      generation++;
      if(next) void read(generation);
      else artwork=true;
    }
    render();
  }
  const observer=new MutationObserver(sync);
  for(const target of [root,document.body]) observer.observe(target,{attributes:true,attributeFilter:["class"]});
  observer.observe(panel,{attributes:true,attributeFilter:["data-view"]});
  document.addEventListener("visibilitychange",sync);
  return {
    configure(value:OverlayConfig) {
      if (!value.desktop || !enabled(value,"fusion") || !enabled(value,"dynamic") ||
          value.anchor?.edge !== cfg?.anchor?.edge) motion.cancel();
      cfg=value;sync();
    },
    dragging(active: boolean) {
      root.toggleAttribute("data-strip-drag", active);
      // A click-open panel may still remember the previous activity shape.
      if (active) {
        motion.cancel();
        if (!strip.dataset.activity) strip.dataset.shape = "";
      }
      sync();
    },
    job(text:string) { if(jobText!==text){jobText=text;render();} },
    showingJob:()=>!!jobText && strip.dataset.activity==="system",
    system(text:string) { if(systemText!==text){systemText=text;render();} },
    fromPlayer(data?: IslandMedia) {
      if (!visible() || !enabled(cfg,"music")) return;
      updateTrack(data);
      artwork = false;
      render();
    },
    sessionAt: icons.point,
    clearPoint: icons.clearPoint,
    zoneAt(event: PointerEvent) {
      if (strip.dataset.activity !== "dual" || (!event.pointerType && !event.clientX && !event.clientY)) return;
      const divider = code.getBoundingClientRect();
      return (document.body.matches(".vertical") ? event.clientY < divider.top : event.clientX < divider.left)
        ? "music" : "coding";
    },
    nowPlaying:()=>track?.playing ? track : undefined,
    setTasks(value:CodingTask[]) {
      tasks=value;sync();
    }
  };
}
