import { springEffect } from "./spring";

// A mask changes pixels only. clip-path also rejects pointer hits on the
// shrinking part, making a fast return to the open panel miss pointerenter.
const revealMask = 'url("data:image/svg+xml,' + encodeURIComponent(
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" preserveAspectRatio="none"><rect width="100" height="100" rx="5" fill="white"/></svg>'
) + '")';

// Only animate paint. The native region and all hit targets keep their final bounds.
export function installMotion(panel: HTMLElement) {
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  const root = panel.parentElement!;
  let lastView = "";
  let leaving = false;
  let delay = 0;
  let content: Animation[] = [];

  const reveal = springEffect(panel, progress => {
    const edge = document.body.dataset.edge;
    const hidden = Math.max(0, Math.min(1, 1 - progress));
    const side = edge === "left" || edge === "right";
    const depth = 100 - hidden * 91;
    const span = 100 - hidden * 58 - Math.max(0, progress - 1) * 65;
    return {
      maskImage: revealMask,
      maskPosition: side ? edge + " center" : "center top",
      maskRepeat: "no-repeat",
      maskSize: side ? depth + "% " + span + "%" : span + "% " + depth + "%",
      opacity: Math.min(1, (1 - hidden) * 1.6),
    };
  });
  function stay() {
    clearTimeout(delay);
    if (leaving && lastView && !reduced.matches) reveal.move(1, 340);
    leaving = false;
  }
  function reset() {
    clearTimeout(delay);
    clearGlint();
    leaving = false;
    reveal.reset();
    content.forEach(a => a.cancel());
    content = [];
  }
  function sync() {
    const view = document.body.classList.contains("expanded") ? panel.dataset.view ?? "" : "";
    if (view === lastView) return;
    const switched = !!lastView;
    lastView = view;
    reset();
    // The strip stays anchored while the panel closes, including its painted edges.
    if (!view || reduced.matches || document.hidden || !document.body.classList.contains("island")) return;
    if (view !== "notice") {
      if (switched) reveal.reset(.68);
      reveal.move(1, switched ? 240 : 390);
      // Moving children would change scrollWidth and thumbnail coordinates.
      for (const child of panel.children) {
        if (child.matches("[hidden],.dock-peek")) continue;
        content.push(child.animate([{opacity:.4},{opacity:1}],
          {duration:switched ? 150 : 225, easing:"cubic-bezier(.2,.7,.2,1)"}));
      }
      if (root.hasAttribute("data-glass") && ["tools","inbox","overview"].includes(view)) {
        content.push(panel.animate([
          {boxShadow:"inset 0 1px 1px #ffffff65,inset 0 -10px 20px #0c1a352b"},
          {boxShadow:getComputedStyle(panel).boxShadow},
        ], 340));
      }
    }
  }
  const observer = new MutationObserver(sync);
  observer.observe(document.body, {attributes:true,attributeFilter:["class"]});
  observer.observe(panel, {attributes:true,attributeFilter:["data-view"]});
  function interrupt() {
    reset();
    if (lastView) reveal.reset(1);
    panel.querySelector(".app-grid")?.dispatchEvent(new Event("dock-reset"));
  }
  reduced.addEventListener("change", interrupt);
  document.addEventListener("visibilitychange", interrupt);

  // Quantize the highlight to avoid repainting the entire glass on every mouse pixel.
  let frame = 0, x = 0, y = 0;
  panel.addEventListener("pointermove", event => {
    if (event.buttons || reduced.matches || !root.hasAttribute("data-glass")) return;
    x = event.clientX;
    y = event.clientY;
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      if (!lastView || reduced.matches || !root.hasAttribute("data-glass")) return;
      const r = panel.getBoundingClientRect();
      panel.style.setProperty("--glint-x", Math.round((x - r.left) / 8) * 8 + "px");
      panel.style.setProperty("--glint-y", Math.round((y - r.top) / 8) * 8 + "px");
    });
  });
  function clearGlint() {
    cancelAnimationFrame(frame);
    frame = 0;
    panel.style.removeProperty("--glint-x");
    panel.style.removeProperty("--glint-y");
  }
  panel.addEventListener("pointerleave", clearGlint);
  return {
    stay,
    leave() {
      stay();
      if (reduced.matches || document.hidden) return;
      delay = window.setTimeout(() => {
        leaving = true;
        reveal.move(0, 200);
      }, 150);
    },
  };
}

export function dockWeight(distance: number) {
  return distance >= 86 ? 0 : (1 + Math.cos(Math.PI * distance / 86)) / 2;
}

// Distribute the extra artwork width over the free space on each side.
// Grid buttons remain stationary, including during a drag or a scroll.
export function dockRow(widths: number[], weights: number[], left: number, right: number) {
  const extra = widths.map((width, i) => width * weights[i] * .45);
  const total = extra.reduce((a,b) => a + b, 0);
  const fit = total > 0 ? Math.min(1, (left + right) / total) : 1;
  let cursor = -Math.min(left, Math.max(total * fit / 2, total * fit - right));
  return extra.map((value, i) => {
    const added = value * fit;
    const shift = cursor + added / 2;
    cursor += added;
    return {shift, scale: widths[i] > 0 ? 1 + added / widths[i] : 1};
  });
}

export function installDock(grid: HTMLElement) {
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  let frame = 0;
  let x = 0, y = 0;
  function reset() {
    cancelAnimationFrame(frame);
    frame = 0;
    for (const pin of grid.querySelectorAll<HTMLElement>(".app-pin")) {
      for (const name of ["--zoom", "--shift", "--drop"]) pin.style.removeProperty(name);
    }
  }
  function paint() {
    frame = 0;
    if (!grid.isConnected || reduced.matches) return reset();
    const area = grid.getBoundingClientRect();
    // The panel can be hidden between pointermove and the animation frame.
    if (!area.width || !area.height) return reset();
    const pins = [...grid.querySelectorAll<HTMLElement>(".app-pin")].map(pin =>
      ({pin, r: pin.getBoundingClientRect(), low: pin.classList.contains("small-snapshot")}));
    const rows = new Map<number, typeof pins>();
    for (const item of pins) {
      const row = rows.get(item.r.top) ?? [];
      row.push(item);
      rows.set(item.r.top, row);
    }
    const pitch = [...rows.keys()];
    const gap = pitch.length > 1 ? pitch[1] - pitch[0] - pins[0].r.height : Infinity;
    const artInset = pins.length ? (pins[0].r.height -
      (pins[0].pin.querySelector<HTMLElement>(".pin-art")?.offsetHeight ?? pins[0].r.height)) / 2 : 0;
    for (const row of rows.values()) {
      const first = row[0].r, last = row[row.length-1].r;
      // Keep a 2px gap and 4px indicator below the art, also between rows.
      const pad = Math.max(0, Math.min(first.top - area.top, area.bottom - first.bottom - 6, (gap - 6) / 2) + artInset);
      const weights = row.map(({r,low}) => {
        const weight = dockWeight(Math.hypot(x - r.x - r.width / 2, y - r.y - r.height / 2));
        return low || !r.height || !r.width ? 0 : weight * Math.min(1, pad * 2 / (.45 * r.height));
      });
      const offsets = dockRow(row.map(item => item.r.width), weights,
        Math.max(0,first.left - area.left - 4), Math.max(0,area.right - last.right - 4));
      row.forEach(({pin,r}, i) => {
        const {shift,scale} = offsets[i];
        pin.style.setProperty("--zoom", scale.toFixed(4));
        pin.style.setProperty("--shift", shift.toFixed(2) + "px");
        pin.style.setProperty("--drop", ((scale - 1) * r.height / 2 - artInset).toFixed(2) + "px");
      });
    }
  }
  grid.addEventListener("pointermove", e => {
    if (e.buttons || e.pointerType === "touch" || reduced.matches) return;
    x = e.clientX;
    y = e.clientY;
    if (!frame) frame = requestAnimationFrame(paint);
  });
  for (const event of ["pointerleave", "pointerdown", "pointercancel", "scroll", "contextmenu", "dock-reset"]) {
    grid.addEventListener(event, reset);
  }
}
