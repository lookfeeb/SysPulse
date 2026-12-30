import { invoke } from "@tauri-apps/api/core";

// Chromium can report one physical notch as 80 CSS pixels at 125% DPI.
// Normalize discrete 100/120 deltas without accumulating a phantom extra notch.
export function wheelDelta(deltaY: number, scale: number) {
  const pixels = Math.round(deltaY * scale);
  if (Math.abs(pixels) === 120 || Math.abs(deltaY) === 100 || Math.abs(deltaY) === 120) {
    return Math.sign(deltaY) * 100;
  }
  return pixels;
}

export class WheelSteps {
  private delta = 0;
  private last = -Infinity;

  take(delta: number, now: number) {
    if (now - this.last > 250 || delta * this.delta < 0) this.delta = 0;
    this.last = now;
    this.delta += delta;
    const steps = Math.trunc(this.delta / 100);
    this.delta %= 100;
    return Math.max(-5, Math.min(5, -steps));
  }
}

export function installVolume(strip: HTMLElement) {
  const status = document.createElement("span");
  status.className = "volume-feedback";
  status.setAttribute("role", "status");
  status.hidden = true;
  strip.append(status);
  let wheel = new WheelSteps();
  let timer = 0;
  let generation = 0;
  let active = false;
  let pending = Promise.resolve();
  function change(steps: number) {
    const current = generation;
    pending = pending.then(async () => {
      if (current !== generation) return;
      let text: string;
      try {
        const [percent, muted] = await invoke<[number, boolean]>("island_volume", { steps });
        text = muted ? "静音" : percent + "%";
      } catch {
        text = "失败";
      }
      if (current !== generation) return;
      status.textContent = text;
      status.hidden = false;
      window.clearTimeout(timer);
      timer = window.setTimeout(() => { status.hidden = true; }, 1100);
    });
  }
  strip.addEventListener("wheel", e => {
    if (!active || e.ctrlKey || e.altKey || e.shiftKey || e.metaKey || e.buttons || !e.deltaY) return;
    e.preventDefault();
    const delta = e.deltaMode === 0
      ? wheelDelta(e.deltaY, window.devicePixelRatio)
      : Math.sign(e.deltaY) * 100;
    const steps = wheel.take(delta, performance.now());
    if (steps) change(steps);
  }, {passive: false});
  strip.addEventListener("mousedown", e => {
    if (!active || e.button !== 1) return;
    e.preventDefault();
    change(0);
  });
  return (enabled: boolean) => {
    active = enabled;
    if (!enabled) {
      generation++;
      wheel = new WheelSteps();
      window.clearTimeout(timer);
      status.hidden = true;
    }
  };
}
