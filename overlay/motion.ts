// Keep layout and native hit regions fixed while the visible surface springs open.
export function installMotion(panel: HTMLElement, strip: HTMLElement) {
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  let reveal: Animation | undefined;
  let settle: Animation | undefined;
  let leaving: Animation | undefined;
  let lastView = "";

  function shape(depth: number) {
    const inset = depth / 4;
    const edge = document.body.dataset.edge;
    const sides = edge === "left" ? [inset, depth, inset, 0] :
      edge === "right" ? [inset, 0, inset, depth] : [0, inset, depth, inset];
    return "inset(" + sides.join("% ") + "% round " + Math.min(depth, 20) + "px)";
  }
  function stay() {
    leaving?.cancel();
    leaving = undefined;
  }
  function sync() {
    const view = document.body.classList.contains("expanded") ? panel.dataset.view : "";
    if (view === lastView) return;
    const switching = !!lastView;
    lastView = view ?? "";
    stay();
    reveal?.cancel();
    settle?.cancel();
    if (reduced.matches || !document.body.classList.contains("island")) return;
    if (!view) {
      // Return the desktop area immediately, then settle inside the remaining strip.
      const inset = (amount: number) => document.body.classList.contains("vertical")
        ? "inset(" + amount + "% 0 round 20px)" : "inset(0 " + amount + "% round 16px)";
      settle = strip.animate([
        { clipPath: inset(4), opacity: .8 },
        { clipPath: inset(0), opacity: 1, offset: .48 },
        { clipPath: inset(1), offset: .7 },
        { clipPath: inset(0) },
      ], {duration: 300, easing: "ease-out"});
    } else if (view !== "notice") {
      reveal = panel.animate([
        { clipPath: shape(switching ? 20 : 74), opacity: .12 },
        { clipPath: shape(0), opacity: 1, offset: .55 },
        { clipPath: shape(1.7), offset: .74 },
        { clipPath: shape(0) },
      ], { duration: switching ? 220 : 360, easing: "cubic-bezier(.22,.67,.36,1)" });
    }
  }
  const observer = new MutationObserver(sync);
  observer.observe(document.body, { attributes: true, attributeFilter: ["class"] });
  observer.observe(panel, { attributes: true, attributeFilter: ["data-view"] });
  reduced.addEventListener("change", () => { stay(); reveal?.cancel(); settle?.cancel(); });
  return {
    stay,
    leave() {
      if (reduced.matches) return;
      stay();
      leaving = panel.animate([
        { clipPath: shape(0), opacity: 1 },
        { clipPath: shape(68), opacity: 0 },
      ], { delay: 220, duration: 130, easing: "ease-in" });
    },
  };
}

export function dockWeight(distance: number) {
  return distance >= 86 ? 0 : (1 + Math.cos(Math.PI * distance / 86)) / 2;
}

export function installDock(grid: HTMLElement) {
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  let frame = 0;
  let x = 0, y = 0;
  function reset() {
    cancelAnimationFrame(frame);
    frame = 0;
    for (const pin of grid.querySelectorAll<HTMLElement>(".app-pin")) {
      pin.style.removeProperty("--proximity");
    }
  }
  function paint() {
    frame = 0;
    if (!grid.isConnected || reduced.matches) return;
    // Read all stationary button centers before changing any artwork.
    const weights = [...grid.querySelectorAll<HTMLElement>(".app-pin")].map(pin => {
      const r = pin.getBoundingClientRect();
      return { pin, weight: dockWeight(Math.hypot(x - r.x - r.width / 2, y - r.y - r.height / 2)) };
    });
    for (const { pin, weight } of weights) {
      pin.style.setProperty("--proximity", weight.toFixed(3));
    }
  }
  grid.addEventListener("pointermove", e => {
    if (e.buttons || e.pointerType === "touch" || reduced.matches) return;
    x = e.clientX;
    y = e.clientY;
    if (!frame) frame = requestAnimationFrame(paint);
  });
  for (const event of ["pointerleave", "pointerdown", "pointercancel", "scroll", "contextmenu"]) {
    grid.addEventListener(event, reset);
  }
}
