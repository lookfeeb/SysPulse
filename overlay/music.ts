import { invoke } from "@tauri-apps/api/core";

// Prefer saturated pixels, then constrain the resulting tint for readable controls.
export function coverColor(pixels: Uint8ClampedArray) {
  let r = 0, g = 0, b = 0, total = 0;
  for (let i = 0; i < pixels.length; i += 4) {
    const [red, green, blue, alpha] = pixels.subarray(i, i + 4);
    const chroma = Math.max(red, green, blue) - Math.min(red, green, blue);
    const weight = alpha * chroma ** 2;
    total += weight;
    r += red * weight;
    g += green * weight;
    b += blue * weight;
  }
  if (!total) return;
  const low = Math.min(r,g,b);
  const span = Math.max(r,g,b) - low;
  if (span / total < 14) return;
  return "rgb(" + [r,g,b].map(x => Math.round(49 + 164 * (x - low) / span)).join(" ") + ")";
}

export function tint(image: HTMLImageElement, container: HTMLElement) {
  if (!container.contains(image)) return;
  try {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 12;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.drawImage(image, 0, 0, 12, 12);
    const color = coverColor(ctx.getImageData(0, 0, 12, 12).data);
    if (color) container.style.setProperty("--art-color", color);
  } catch { /* A non-readable cover keeps the system accent. */ }
}

// Fast attack and slower release. Apply once per IPC frame, not per player.
export function smoothSpectrum(previous: readonly number[], bands: readonly number[]) {
  return bands.map((value, index) => {
    const level = Number.isFinite(value) ? Math.max(0, Math.min(100, value)) : 0;
    const last = previous[index] ?? level;
    return last + (level - last) * (level > last ? .8 : .32);
  });
}

export function installSpectrum(root: HTMLElement) {
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  let enabled = false, player = false;
  let current: HTMLElement[] = [];
  let source: string | null = null;
  let generation = 0;
  let timer = 0;
  let levels: number[] = [];
  function clear(wave: HTMLElement) {
    wave.classList.remove("live", "unavailable");
    wave.removeAttribute("data-sampling");
    wave.removeAttribute("title");
    wave.querySelectorAll("i").forEach(bar => bar.style.removeProperty("transform"));
  }
  async function poll(token: number) {
    const bands = await invoke<number[] | null>("island_spectrum", {source}).catch(() => []);
    if (token !== generation) return;
    levels = smoothSpectrum(levels, bands ?? []);
    for (const wave of current) {
      wave.classList.toggle("live", !!bands?.length);
      wave.classList.toggle("unavailable", bands?.length === 0);
      if (bands?.length === 0) wave.title = player ? "当前播放器无法单独采集频谱" : "系统混音不可用";
      else wave.removeAttribute("title");
      const bars = wave.querySelectorAll("i");
      bars.forEach((bar, i) => {
        const value = levels[Math.round(i * (levels.length - 1) / Math.max(1, bars.length - 1))];
        bar.style.transform = value == null ? "" : "scaleY(" + Math.max(.12, value / 100) + ")";
      });
    }
    timer = window.setTimeout(() => void poll(token), bands?.length ? 75 : bands ? 1500 : 240);
  }
  function sync() {
    const candidates = enabled && !document.hidden && !reduced.matches && !root.classList.contains("retracted")
      ? Array.from(root.querySelectorAll<HTMLElement>(
        ':is(.hover-player,.tool-body) [data-playing=true]:not([hidden]) .player-spectrum,' +
        ':is([data-activity=music],[data-activity=dual]) .activity-wave')) : [];
    const active = candidates.find(wave => wave.matches(".player-spectrum")) ?? candidates[0];
    const id = player && active ? active.dataset.source ?? "" : null;
    const next = candidates.filter(wave => id === null || wave.dataset.source === id);
    if (source === id && current.length === next.length && current.every((wave,i) => wave === next[i])) return;
    window.clearTimeout(timer);
    generation++;
    if (!next.length || source !== id) levels = [];
    for (const wave of current) if (!next.includes(wave) || source !== id) clear(wave);
    current = next;
    source = id;
    for (const wave of current) wave.toggleAttribute("data-sampling", true);
    if (next.length) void poll(generation);
  }
  const observer = new MutationObserver(() => { if (enabled) sync(); });
  observer.observe(root, { subtree: true, childList: true, attributes: true,
    attributeFilter: ["data-playing", "data-activity", "data-source", "hidden"] });
  new MutationObserver(sync).observe(root, {attributes:true,attributeFilter:["class"]});
  observer.observe(document.body, { attributes: true, attributeFilter: ["class"] });
  reduced.addEventListener("change", sync);
  document.addEventListener("visibilitychange", sync);
  return (on: boolean, isolated: boolean) => { enabled = on; player = isolated; sync(); };
}
