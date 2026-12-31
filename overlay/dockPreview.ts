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
  // Serialize registration and disposal even if the pointer changes pins mid-lookup.
  function clear() {
    clearTimeout(leave);
    window.clearTimeout(timer);
    target = undefined;
    card.remove();
    if (!requested) return;
    requested = false;
    pending = pending.then(async () => {
      await invoke("island_dock_preview", { id:"", bounds:null }).catch(() => {});
    });
  }
  function show(pin: HTMLElement,page=0) {
    if (!pin.isConnected || !panel.contains(pin)) return clear();
    const rect = pin.getBoundingClientRect();
    const area = panel.getBoundingClientRect();
    const above = rect.top - area.top;
    const below = area.bottom - rect.bottom;
    const up = above >= below;
    const available = Math.max(above,below) - 16;
    if (available < 24) return;
    const height = allowed() && available >= 60 ? Math.min(96, available-26) : 0;
    card.style.width=(height?area.width-12:146)+"px";
    image.replaceChildren();
    image.style.height = height + "px";
    image.hidden = !height;
    label.textContent = pin.ariaLabel;
    card.style.left = height ? "50%" : Math.min(area.width - 80,Math.max(80,rect.left - area.left + rect.width/2)) + "px";
    card.style.top = up ? "auto" : (rect.bottom - area.top + 6) + "px";
    card.style.bottom = up ? (area.bottom - rect.top + 6) + "px" : "auto";
    panel.append(card);
    if (!height) return;
    requested = true;
    pending = pending.then(async () => {
      if (target !== pin || !allowed() || !pin.isConnected) return;
      const r = image.getBoundingClientRect();
      const bounds = [r.left,r.top,r.right,r.bottom].map(x => Math.round(x*devicePixelRatio));
      const list = await invoke<[number,string,boolean][]>("island_dock_preview", {id:pin.dataset.pin,bounds,page}).catch(()=>[]);
      if(target!==pin || !allowed())return;
      if(!Array.isArray(list)||!list.length){image.hidden=true;return;}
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
  card.onpointerleave=e=>{if(!target?.contains(e.relatedTarget as Node))clear();};
  panel.addEventListener("pointerover", e => {
    const pin = (e.target as Element).closest<HTMLElement>(".app-pin");
    if (e.buttons || e.pointerType === "touch" || !pin || pin === target) return;
    clear();
    target = pin;
    timer = window.setTimeout(() => show(pin),420);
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
