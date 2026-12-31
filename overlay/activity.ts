import { invoke } from "@tauri-apps/api/core";
import type { IslandMedia } from "@/bindings";
import { recordCover } from "./recordCover";
import { enabled } from "@/utils/islandOptions";
import type { OverlayConfig } from "@/bindings";
import { activeTasks, codingIcons, taskPhase, timing, type CodingTask } from "./coding";
import { clock } from "./tools";
import { el } from "./toolElements";
import "./activity.css";

export function stripTask(tasks: CodingTask[], now: number, index: number) {
  const active = activeTasks(tasks, now);
  const waiting = active.filter(t => t.state === "waiting");
  const group = waiting.length ? waiting : active;
  if (!group.length) return;
  const task = group[index % group.length];
  const { seconds } = timing(task, now);
  const time = task.state === "waiting" ? "待确认" : seconds == null ? "运行中" : clock(seconds);
  return { ...task, time, count: group.length };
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
  const badge = el("span","activity-art"), name = el("strong"), time = el("time");
  const system = el("strong","system-activity");
  wave.append(...Array.from({length:5},()=>el("i")));
  music.append(art,title,wave);
  const orbit = el("span","task-orbit");
  orbit.append(badge);
  code.append(orbit,name,time);
  view.append(music,code,system);
  strip.append(view);
  let tasks:CodingTask[] = [], cfg:OverlayConfig|undefined;
  let track:IslandMedia|undefined, previous:string[] = [];
  let generation=0, poll=0, tick=0, slot=0, switchAt=0, collecting=false;
  let systemText="";
  let measuredTask = "";
  // Keep the strip live above hover previews. Click-open panels and notices
  // still take over, and the existing shape stays locked until collapse.
  const hovering = () => panel.matches('[data-view="overview"],[data-view="inbox"]');
  const visible = () => !!cfg?.desktop && !document.hidden && !root.classList.contains("retracted")
    && document.body.matches(".island") && (!document.body.matches(".expanded") || hovering());
  function render() {
    clearTimeout(tick);
    const now=Date.now();
    // Include the dwell delay before the preview opens, and its exit animation.
    // Real task updates (including waiting requests) still render immediately.
    if (switchAt && (strip.matches(":hover") || (document.body.matches(".expanded") && hovering()))) {
      switchAt = now + 4500;
    }
    if (switchAt && now >= switchAt) {
      slot++;
      switchAt = now + 4500;
    }
    const running=visible() ? stripTask(tasks,now,slot) : undefined;
    const state=visible() ? layout(!!track?.playing,!!running,enabled(cfg,"dual"),systemText) : "";
    if(running) {

      if(badge.dataset.source!==running.source) {
        badge.dataset.source=running.source;
        const icon=codingIcons.get(running.source);
        badge.textContent="›_";
        if(icon) { const img=el("img"); img.src=icon.src; img.alt=""; badge.append(img); }
      }
      const detail = enabled(cfg,"phase") && running.state==="running" ? running.detail || "运行中" : "";
      const project = !cfg?.privatePreviews && running.project?.trim();
      const showProject = project && state === "coding" && enabled(cfg,"dynamic") && !document.body.matches(".vertical");
      const label = [running.source, showProject && project, detail].filter(Boolean).join(" · ");
      if (name.textContent !== label) {
        name.replaceChildren(el("span","phase-source",running.source));
        if (showProject) name.append(el("span","phase-separator"," · "),el("span","phase-project",project));
        if (detail) name.append(el("span","phase-separator"," · "),el("span","phase-text",detail));
      }
      const phase = taskPhase(detail);
      if (code.dataset.phase !== phase) code.dataset.phase = phase;
      time.hidden = detail === running.time;
      if (time.textContent !== running.time) time.textContent = running.time;
      tick=window.setTimeout(render,1000);
    } else {
      name.textContent=time.textContent="";
      if(!cfg?.desktop){ badge.replaceChildren();delete badge.dataset.source; }
    }
    view.toggleAttribute("data-waiting",running?.state==="waiting");
    music.hidden=state!=="dual" && state!=="music";
    code.hidden=!running;
    system.hidden=state!=="system";
    system.textContent=system.hidden ? "" : systemText;
    view.ariaLabel=[!music.hidden && title.textContent,name.textContent,!time.hidden && time.textContent,system.textContent].filter(Boolean).join("，");
    const shapeChanged=strip.dataset.shape!==state && (!document.body.matches(".expanded")||!cfg?.desktop);
    if(shapeChanged)strip.dataset.shape=state;
    // Tabular digits keep seconds from triggering resize requests.
    const measure = state === "coding" && enabled(cfg,"dynamic") && !document.body.matches(".vertical")
      && !root.matches(".tray-hover, .menu-open")
      ? name.textContent + "/" + (time.hidden ? "" : running?.time.replace(/\d/g, "0")) : "";
    const resized = measuredTask !== measure;
    measuredTask = measure;
    if(shapeChanged || resized || (strip.dataset.activity??"")!==state) {
      if(state) strip.dataset.activity=state;
      else delete strip.dataset.activity;
      if (document.body.matches(".expanded")) {
        if (resized && strip.dataset.shape === "coding") refit();
      } else {
        const old=strip.getBoundingClientRect();
        refit();
        const rect=strip.getBoundingClientRect();
        const vertical=document.body.matches(".vertical");
        const delta=vertical ? rect.height-old.height : rect.width-old.width;
        if(enabled(cfg,"dynamic") && visible() && Math.abs(delta)>1 && !matchMedia("(prefers-reduced-motion: reduce)").matches) {
          const axis=vertical?"block":"inline";
          const clip=(v:number)=>vertical?"inset("+v+"px 0 round 22px)":"inset(0 "+v+"px round 0 0 18px 18px)";
          if(delta>0) strip.animate([{clipPath:clip(delta/2)},{clipPath:clip(0)}],{duration:380,easing:"cubic-bezier(.18,.88,.25,1.16)"});
          view.animate([{opacity:.3,transform:axis==="block"?"translateY(5px)":"translateX(5px)"},{opacity:1,transform:"none"}],300);
        }
      }
    }
  }
  function updateTrack(data?: IslandMedia) {
    const changed = data?.selected !== previous[0] || data?.title !== previous[1] || data?.artist !== previous[2];
    track = data?.selected ? {...data, cover: data.cover ?? (changed ? null : track?.cover ?? null)} : undefined;
    previous = track ? [track.selected, track.title, track.artist] : [];
    if (changed) title.textContent = track ? track.title || track.artist || "正在播放" : "";
    recordCover(art,view,track?.cover,!!track?.playing);
  }
  async function read(session:number) {
    let delay=2500;
    try {
      const data=await invoke<IslandMedia>("island_media",{source:previous[0]??"",action:"nowPlaying",previous});
      if(session!==generation) return;
      updateTrack(data);
      if(track?.playing) delay=1400;
    } catch {
      if(session!==generation) return;
      updateTrack();
      delay=6000;
    } finally {
      if(session===generation) {
        render();
        poll=window.setTimeout(()=>void read(session),delay*(enabled(cfg,"eco")?2:1));
      }
    }
  }
  function sync() {
    root.toggleAttribute("data-task-motion",!!cfg?.desktop && enabled(cfg,"taskMotion") && !document.hidden);
    const playerOwnsPoll = document.body.matches(".expanded") && !!panel.querySelector(".hover-player");
    const next = visible() && enabled(cfg,"music") && !playerOwnsPoll;
    if(!cfg?.desktop || !enabled(cfg,"music")) {
      track=undefined;previous=[];art.replaceChildren();title.textContent="";
    }
    if(collecting!==next) {
      collecting=next;
      clearTimeout(poll);
      generation++;
      if(next) void read(generation);

    }
    render();
  }
  const observer=new MutationObserver(sync);
  for(const target of [root,document.body]) observer.observe(target,{attributes:true,attributeFilter:["class"]});
  observer.observe(panel,{attributes:true,attributeFilter:["data-view"]});
  document.addEventListener("visibilitychange",sync);
  return {
    configure(value:OverlayConfig) { cfg=value;sync(); },
    system(text:string) { if(systemText!==text){systemText=text;render();} },
    fromPlayer(data?: IslandMedia) {
      if (!visible() || !enabled(cfg,"music")) return;
      updateTrack(data);
      render();
    },
    zoneAt(event: PointerEvent) {
      if (strip.dataset.activity !== "dual" || (!event.pointerType && !event.clientX && !event.clientY)) return;
      const divider = code.getBoundingClientRect();
      return (document.body.matches(".vertical") ? event.clientY < divider.top : event.clientX < divider.left)
        ? "music" : "coding";
    },
    nowPlaying:()=>track?.playing ? track : undefined,
    setTasks(value:CodingTask[]) {
      if(tasks.map(t=>t.id+t.state).join()!==value.map(t=>t.id+t.state).join()) {slot=0;switchAt=Date.now()+4500;}
      tasks=value;sync();
    }
  };
}
