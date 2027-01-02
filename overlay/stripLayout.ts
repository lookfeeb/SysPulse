import "./islandEffects.css";

const easing = "cubic-bezier(.22,.78,.24,1)";

function inset(distance: number, along: number, vertical = false) {
  const a = distance * along, b = distance - a;
  return vertical ? `inset(${a}px 0 ${b}px 0 round 23px)`
    : `inset(0 ${b}px 0 ${a}px round 0 0 19px 19px)`;
}

// Grow immediately. Hold the high-water mark through short phases, without
// extending the deadline for repeated samples of the same text.
export class StripWidth {
  private group = "";
  private width = 0;
  private pending = 0;
  private timer?: ReturnType<typeof setTimeout>;
  private shrinking: Animation[] = [];

  fit(group: string, width: number, refit: () => void, strip: HTMLElement) {
    if (!group || group !== this.group || width >= this.width) {
      this.reset(group, width);
    } else if (width !== this.pending) {
      this.reset(group, this.width);
      this.pending = width;
      this.timer = setTimeout(() => {
        const finish = () => {
          this.reset(group, width);
          refit();
        };
        const delta = this.width - width;
        if ((group === "coding" && !strip.closest("[data-task-motion]")) ||
            document.hidden || matchMedia("(prefers-reduced-motion: reduce)").matches ||
            strip.matches(":hover, :active") || delta < 2) return finish();
        const along = Number(strip.parentElement?.style.getPropertyValue("--anchor-x") || .5);
        const options = {duration:200, easing, fill:"forwards" as const};
        // Contract inside the old native bounds and commit exactly one resize.
        const mask = strip.animate([{clipPath:inset(0, along)}, {clipPath:inset(delta, along)}], options);
        mask.onfinish = finish;
        this.shrinking.push(mask);
        for (const node of strip.querySelectorAll<HTMLElement>(".strip-activity,.unread-inbox")) {
          const dx = delta * (along - (node.matches(".unread-inbox") ? 1 : .5));
          if (dx) this.shrinking.push(node.animate([{translate:"0px"}, {translate:dx+"px"}], options));
        }
      }, 1600);
    }
    return this.width;
  }

  private reset(group: string, width: number) {
    clearTimeout(this.timer);
    for (const animation of this.shrinking) {
      animation.onfinish = null;
      animation.cancel();
    }
    this.shrinking.length = 0;
    this.timer = undefined;
    this.pending = 0;
    this.group = group;
    this.width = width;
  }
}

// Use the native anchor, including off-centre positions. The native region
// already has its final bounds, so never animate CSS layout or resize per frame.
export function installStripMotion(root: HTMLElement, strip: HTMLElement, view: HTMLElement) {
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  let reveal: Animation | undefined;
  let enter: Animation | undefined;
  const svg = "http://www.w3.org/2000/svg";
  const fusion = document.createElementNS(svg,"svg");
  fusion.setAttribute("class","strip-fusion");
  fusion.setAttribute("preserveAspectRatio","none");
  const liquid = document.createElementNS(svg,"path");
  fusion.append(liquid);
  const light = document.createElement("span");
  light.className = "edge-light";
  light.ariaHidden = fusion.ariaHidden = "true";
  strip.append(fusion,light);
  const effects: Animation[] = [];
  function cancel() {
    reveal?.cancel();
    enter?.cancel();
    reveal = enter = undefined;
    for (const effect of effects) effect.cancel();
    effects.length = 0;
  }
  // Read positions only on a change of composition. Carry surviving icons
  // from their last painted coordinates, including halfway through a merge.
  const painted = ".zone:not([hidden]) > :is(strong,time,.activity-wave,.activity-art), .session-icon .task-orbit, .system-activity:not([hidden])";
  function positions() {
    const origins = new Map<Element,number>();
    if (!root.hasAttribute("data-fusion") || reduced.matches || !strip.dataset.activity) return origins;
    const vertical = document.body.matches(".vertical");
    for (const node of strip.querySelectorAll(painted)) {
      const r = node.getBoundingClientRect();
      if (r.width && r.height) origins.set(node,vertical ? r.top : r.left);
    }
    return origins;
  }
  function merge(vertical:boolean, joining:boolean, before?:Map<Element,number>) {
    fusion.setAttribute("viewBox",vertical ? "0 0 36 200" : "0 0 200 36");
    liquid.setAttribute("transform",vertical ? "matrix(0 1 1 0 0 0)" : "matrix(1 0 0 1 0 0)");
    // Two mirrored droplets share a neck until it pinches off. Keeping
    // identical cubic segments lets WebView interpolate the contour itself.
    function contour(outer:number,inner:number,depth:number,neck:number) {
      const lobe = (side:number) => {
        const x = (n:number) => 100+side*n;
        const mid = (outer+inner)/2;
        const end = outer-depth*.6;
        const waist = inner+(mid-inner)*.45;
        return `M ${x(inner)} ${18-neck}
          C ${x(waist)} ${18-neck} ${x(waist)} ${18-depth} ${x(mid)} ${18-depth}
          C ${x(end)} ${18-depth} ${x(outer)} ${18-depth} ${x(outer)} 18
          C ${x(outer)} ${18+depth} ${x(end)} ${18+depth} ${x(mid)} ${18+depth}
          C ${x(waist)} ${18+depth} ${x(waist)} ${18+neck} ${x(inner)} ${18+neck} Z`;
      };
      return 'path("' + (lobe(-1)+lobe(1)).replace(/\s+/g," ") + '")';
    }
    const duration = 480;
    effects.push(fusion.animate([{opacity:0},{opacity:.32,offset:.34},{opacity:.22,offset:.66},{opacity:0}],
      {duration,id:"island-fusion"}));
    effects.push(liquid.animate([
      {d:contour(22,0,11,11)}, {d:contour(50,0,17,13),offset:.26},
      {d:contour(78,0,16,3),offset:.53}, {d:contour(88,0,15,0),offset:.6},
      {d:contour(98,19,14,0),offset:.82}, {d:contour(100,37,9,0)}
    ], {id:"island-contour",duration, direction:joining ? "normal" : "reverse", easing:"ease-in-out"}));
    // Move the painted content, never the zone boundaries used by hit testing.
    for (const [target,origin] of positions()) {
      const previous = before?.get(target);
      const offset = previous == null ? (target.closest(".soundtrack") ? 9 : -9) : previous - origin;
      effects.push(target.animate([
        {translate:vertical ? "0 "+offset+"px" : offset+"px 0", opacity:previous == null ? 0 : .88},
        {translate:"0 0",opacity:1}
      ],{duration:280, delay:previous == null && before?.size ? 95 : 0, fill:"backwards", easing,id:"island-settle"}));
    }
  }
  reduced.addEventListener("change", cancel);
  function play(delta: number, changed: boolean, countDelta: number, before?:Map<Element,number>) {
    if (reduced.matches || document.hidden ||
        root.matches(".retracted,.tray-hover,.menu-open,[data-strip-drag]")) return;
    const vertical = document.body.matches(".vertical");
    if (delta > 1 && root.dataset.dynamic !== "off") {
      const along = Number(root.style.getPropertyValue(vertical ? "--anchor-y" : "--anchor-x") || .5);
      const mask = (d: number) => inset(d, along, vertical);
      reveal = strip.animate([{clipPath:mask(delta)}, {clipPath:mask(0)}],
        {id:"strip-reveal",duration:280,easing});
    }
    if (root.hasAttribute("data-fusion") && countDelta && !strip.matches(":hover,:active")) {
      merge(vertical,countDelta > 0,before);
    } else if (changed && strip.dataset.activity && root.dataset.dynamic !== "off") {
      const shift = vertical ? "translateY(3px)" : "translateX(3px)";
      enter = view.animate([{opacity:.45,transform:shift},{opacity:1,transform:"none"}],
        {id:"strip-enter",duration:220,easing});
    }
  }
  return {cancel, play, positions};
}
