import { tint } from "./music";
import "./recordCover.css";

export function recordCover(node:HTMLElement, scope:HTMLElement, url:string|null|undefined, playing:boolean) {
  node.classList.add("record");
  node.dataset.spin=String(playing);
  const current=node.querySelector("img:last-of-type");
  if(!url) {
    scope.style.removeProperty("--art-color");
    node.textContent="♫";
    return;
  }
  if(current?.getAttribute("src")===url) return;
  const image=new Image();
  image.alt="";
  image.draggable=false;
  image.onload=()=>{
    if(node.lastChild!==image) return;
    scope.style.removeProperty("--art-color");
    tint(image,scope);
    const old=image.previousElementSibling;
    if(old && !matchMedia("(prefers-reduced-motion: reduce)").matches) {
      image.animate([{opacity:0},{opacity:1}],380).finished.then(()=>old.remove(),()=>old.remove());
    } else old?.remove();
  };
  image.onerror=()=>{if(node.lastChild===image){scope.style.removeProperty("--art-color");node.textContent="♫";}};
  for(const child of [...node.childNodes])if(child!==current)child.remove();
  node.append(image);
  image.src=url;
}
