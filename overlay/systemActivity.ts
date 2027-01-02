import { invoke } from "@tauri-apps/api/core";
import type { OverlayConfig } from "@/bindings";
import { enabled } from "@/utils/islandOptions";
import { el,button } from "./toolElements";
type Volume={letter:string;size:number|null;free:number|null};
type Disk={key:string;name:string;volumes:Volume[]};
type Op={id:number|string;percent:number|null;extra:string[]};
type Reading={transparency?:boolean|null;pending?:boolean;color:string|null;usb:Disk[]|null;operations:Op[]|null};
const size=(n:number|null)=>n==null?"未知":(n/2**30).toFixed(1)+" GiB";
const title=(disk:Disk)=>disk.name+" · "+disk.volumes.map(v=>v.letter+":").join(" ");
// Hysteresis prevents alternating bright and dark bands near the threshold
// (e.g. an editor title bar above a gray work area) from flashing the UI.
export function ambientTone(light:number, previous?:string) {
  return light < (previous === "dark" ? 150 : previous === "light" ? 106 : 128) ? "dark" : "light";
}

export function systemActivity(root:HTMLElement, refit:()=>void, text:(s:string)=>void,
  notify:(source:string,title:string,body:string)=>void) {
  const box=el("div","system-list");
  const transfers=el("div"),devices=el("div");
  let inventory="";
  const rows=new Map<string,HTMLElement>();
  let previousDisks:Disk[]|undefined;
  let timer=0, generation=0, cfg:OverlayConfig|undefined, last="", ops:Op[]=[];
  const scheme=matchMedia("(prefers-color-scheme: dark)");
  const opaque = matchMedia("(prefers-reduced-transparency: reduce)");
  const highContrast = matchMedia("(forced-colors: active)");
  let transparency = true;
  let light: number | undefined;
  function material() {
    root.toggleAttribute("data-glass", !!cfg?.desktop && enabled(cfg,"glass")
      && transparency && !opaque.matches && !highContrast.matches);
  }
  opaque.addEventListener("change",material);
  highContrast.addEventListener("change",material);
  function theme(){
    material();
    const auto = root.dataset.theme === "auto";
    if (light != null && cfg?.desktop && enabled(cfg,"adaptive")) {
      const ambient = ambientTone(light, root.dataset.ambient);
      root.dataset.ambient = ambient;
      const tone = auto ? ambient : root.dataset.theme;
      const contrast = tone === "dark" ? light : 255-light;
      root.style.setProperty("--surface-alpha", Math.round(83 + contrast/255*15)+"%");
    } else {
      delete root.dataset.ambient;
      root.style.removeProperty("--surface-alpha");
    }
    root.dataset.tone = auto ? root.dataset.ambient ?? (scheme.matches?"dark":"light") : root.dataset.theme;
  }
  scheme.addEventListener("change",theme);
  function deviceRow(disk:Disk) {
    const row=el("section"), status=el("small");
    const act=async(letter:string)=>{
      if(row.hasAttribute("aria-busy"))return;
      row.setAttribute("aria-busy","true");
      status.textContent="正在检查设备…";refit();
      try{
        await invoke("island_usb_action",{key:disk.key,letter});
        status.textContent=letter?"已请求打开":"已请求安全弹出";
      }catch(e){status.textContent=typeof e==="string"?e:"设备不可用";}
      finally{row.removeAttribute("aria-busy");if(row.isConnected)refit();}
    };
    row.append(el("strong"));
    for(const {letter} of disk.volumes)row.append(button("",()=>void act(letter)));
    row.append(button("安全弹出",()=>void act("")),status);
    return row;
  }
  function render(data:Reading) {
    if (typeof data.transparency === "boolean") {
      transparency = data.transparency;
      material();
    }
    if(data.color)root.style.setProperty("--system-accent",data.color);
    const disks=enabled(cfg,"usb") ? data.usb??undefined : undefined;
    // A failed scan must hide unavailable actions without forgetting the last good inventory.
    if(disks && previousDisks){
      for(const d of disks) if(!previousDisks.some(o=>o.key===d.key))
        notify("USB 存储","已接入 "+title(d),d.volumes.map(v=>v.letter+": 可用 "+size(v.free)+" / "+size(v.size)).join(" · "));
      for(const d of previousDisks) if(!disks.some(o=>o.key===d.key))notify("USB 存储","已移除 "+title(d),"");
    }
    if(disks)previousDisks=disks;
    for(const op of data.operations??[]) if(op.percent===100 && ops.find(p=>p.id===op.id)?.percent!==100)
      notify("资源管理器","文件操作达到 100%","");
    ops=enabled(cfg,"copy") ? data.operations??[] : [];
    const progress=(op:Op)=>op.percent==null?"进度不可用":op.percent+"%";
    text(ops.length?ops.length+" 项文件操作 · "+progress(ops[0]):"");
    const signature=JSON.stringify([disks,ops,data.pending]);
    if(signature===last)return;
    last=signature;
    transfers.replaceChildren();
    for(const [index,op] of ops.entries()) transfers.append(el("p","","文件操作 "+(index+1)+" · "+progress(op)+(op.extra.length?"\n"+op.extra.join(" · "):"")));
    if(ops.length){if(!transfers.parentNode)box.prepend(transfers);}else transfers.remove();
    // Progress updates must not replace a pending eject button or its result.
    const key=JSON.stringify([disks,!!data.pending&&!disks]);
    if(inventory===key){if(box.isConnected)refit();return;}
    inventory=key;
    const visible=new Set<string>();
    devices.querySelector("p")?.remove();
    if(enabled(cfg,"usb") && !disks)devices.append(el("p","",data.pending?"正在读取 USB 存储…":"USB 信息不可用"));
    for(const [i,disk] of (disks??[]).entries()){
      const id=JSON.stringify([disk.key,disk.volumes.map(v=>v.letter)]);
      visible.add(id);
      const row=rows.get(id)??deviceRow(disk);
      rows.set(id,row);
      row.firstElementChild!.textContent=disk.name;
      disk.volumes.forEach((v,index)=>{
        row.children[index+1].textContent=v.letter+": 可用 "+size(v.free)+" / "+size(v.size);
      });
      if(devices.children[i]!==row)devices.insertBefore(row,devices.children[i]??null);
    }
    for(const [id,row] of rows)if(!visible.has(id)){row.remove();rows.delete(id);}
    if(devices.childElementCount)box.append(devices);else devices.remove();
    if(box.isConnected)refit();
  }
  async function poll(id:number) {
    try{
      const data=await invoke<Reading|null>("island_system_activity");
      if(id===generation && data)render(data);
    }catch{ /* Keep the last successful inventory through transient IPC failures. */ }
    finally{
      if(id===generation) {
        const active=enabled(cfg,"copy")||enabled(cfg,"usb");
        timer=window.setTimeout(()=>void poll(id),active?(enabled(cfg,"eco")?6000:2400):60000);
      }
    }
  }
  function sync(){
    clearTimeout(timer);
    generation++;
    theme();
    if(!cfg?.desktop||!enabled(cfg,"usb")){
      previousDisks=undefined;
      rows.clear();
      devices.replaceChildren();
    }
    if(!cfg?.desktop||!enabled(cfg,"copy")){ops=[];text("");}
    if(!cfg?.desktop){box.replaceChildren();last="";}
    if(cfg?.desktop && !document.hidden)void poll(generation);
  }
  document.addEventListener("visibilitychange",sync);
  let signature="";
  return {box,ambient(value:number|null) {
    if (!cfg?.desktop || !enabled(cfg,"adaptive")) return;
    light = value != null && value>=0 && value<=255 ? value : undefined;
    theme();
  },configure(value:OverlayConfig){
    cfg=value;
    if (!cfg.desktop || !enabled(cfg,"adaptive")) light=undefined;
    theme();
    const next=[cfg.desktop,enabled(cfg,"copy"),enabled(cfg,"usb"),enabled(cfg,"eco")].join();
    if(next!==signature){signature=next;last=inventory="";box.replaceChildren();sync();}
  }};
}
