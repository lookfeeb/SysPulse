import { invoke } from "@tauri-apps/api/core";
import { el } from "./toolElements";

export function installDockPreview(panel: HTMLElement, allowed: () => boolean, close:()=>void) {
  const card = el("aside", "dock-peek");
  const label = el("span");
  const image = el("div");
  card.ariaLabel="切换窗口";
  card.append(image, label);
  let target: HTMLElement | undefined;
  let timer = 0;
  let pending = Promise.resolve();
  let requested = false;
  let generation = 0;
  // Serialize registration and disposal even if the pointer changes pins mid-lookup.
  function clear() {
    clearTimeout(leave);
    window.clearTimeout(timer);
    generation++;
    target = undefined;
    card.remove();
    image.replaceChildren();
    label.replaceChildren();
    if (!requested) return;
    requested = false;
    pending = pending.then(async () => {
      await invoke("island_dock_preview", { id:"", bounds:null }).catch(() => {});
    });
  }
  function show(pin: HTMLElement,page=0) {
    if (!pin.isConnected || !panel.contains(pin)) return clear();
    const session = ++generation;
    const rect = pin.getBoundingClientRect();
    const area = panel.getBoundingClientRect();
    const above = rect.top - area.top;
    const below = area.bottom - rect.bottom;
    const up = above >= below;
    // 9px for the enlarged artwork and another 6px for the dot below.
    const gap = up ? 12 : 18;
    const available = Math.max(above,below) - gap - 5;
    if (available < 24) return clear();
    const height = allowed() && available >= 60 ? Math.min(96, available-29) : 0;
    card.classList.toggle("label-only", !height);
    card.dataset.side = up ? "above" : "below";
    card.style.width = height ? area.width-12+"px" : "max-content";
    image.replaceChildren();
    image.style.height = height + "px";
    image.hidden = !height;
    label.textContent = pin.ariaLabel;
    card.style.left = height ? "50%" : Math.min(area.width - 80,Math.max(80,rect.left - area.left + rect.width/2)) + "px";
    card.style.top = up ? "auto" : (rect.bottom - area.top + gap) + "px";
    card.style.bottom = up ? (area.bottom - rect.top + gap) + "px" : "auto";
    panel.append(card);
    if (!height) return;
    requested = true;
    pending = pending.then(async () => {
      if (generation !== session || target !== pin || !allowed() || !pin.isConnected) return;
      const r = image.getBoundingClientRect();
      const bounds = [r.left,r.top,r.right,r.bottom].map(x => Math.round(x*devicePixelRatio));
      const list = await invoke<[number,string,boolean][]>("island_dock_preview", {id:pin.dataset.pin,bounds,page}).catch(()=>[]);
      if(generation !== session || target!==pin || !allowed())return;
      if (page && Array.isArray(list) && list.length && page * 3 >= list.length) return show(pin);
      if(!Array.isArray(list)||!list.length){
        image.hidden=true;
        card.classList.add("label-only");
        card.style.width="max-content";
        return;
      }
      label.textContent="";
      for(const [activate,title,live] of list.slice(page*3,page*3+3)){
        const button=el("button");
        button.title=title;
        button.ariaLabel=title;
        if(!live)button.textContent="无预览";
        button.onclick=async()=>{
          if(!allowed()||button.disabled)return;
          button.disabled=true;
          const opened=await invoke<unknown[]>("island_dock_preview",{id:pin.dataset.pin,bounds:null,activate}).catch(()=>[]);
          if (generation !== session || target !== pin) return;
          if(opened.length) {clear();close();}
          else {button.disabled=false;button.textContent="无法激活";}
        };
        image.append(button);
        label.append(el("span","peek-name",title));
      }
      if(list.length>3) {
        const more=el("button","peek-next","›");
        more.ariaLabel="下一组窗口";
        more.onclick=()=>show(pin,(page+1)%Math.ceil(list.length/3));
        label.append(more);
      }
    });
  }
  let leave=0;
  card.onpointerenter=()=>clearTimeout(leave);
  card.onpointerleave=e=>{
    if (!(e.relatedTarget instanceof Node)) clear();
    else if (!target?.contains(e.relatedTarget)) leave=window.setTimeout(clear,220);
  };
  panel.addEventListener("pointerover", e => {
    const pin = (e.target as Element).closest<HTMLElement>(".app-pin");
    if (e.buttons || e.pointerType === "touch" || !pin) return;
    if (pin === target) return clearTimeout(leave);
    clear();
    target = pin;
    timer = window.setTimeout(() => show(pin),allowed() ? 420 : 270);
  });
  panel.addEventListener("pointerout", e => {
    if (!target || card.contains(e.target as Node) || (e.relatedTarget instanceof Node && (target.contains(e.relatedTarget)||card.contains(e.relatedTarget)))) return;
    if(!card.isConnected || !e.relatedTarget)clear();
    else {clearTimeout(leave);leave=window.setTimeout(clear,220);}
  });
  panel.addEventListener("pointerdown",e=>{if(!card.contains(e.target as Node))clear();});
  for (const event of ["pointerleave","contextmenu","scroll","pointercancel"]) panel.addEventListener(event,clear,event==="scroll");
  window.addEventListener("pagehide",clear);
  window.addEventListener("resize",clear);
  new ResizeObserver(() => { if (card.isConnected) clear(); }).observe(panel);
  new MutationObserver(() => { if (target && !target.isConnected) clear(); })
    .observe(panel,{childList:true,subtree:true});
  document.addEventListener("visibilitychange", clear);
  return clear;
}
