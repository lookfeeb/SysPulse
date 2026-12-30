import { compactMetrics } from "@/utils/islandAppearance";
import { fmtPct, fmtSpeed } from "@/utils/format";

export type Reading = { at: number; cpu: number; mem: number; up: number; down: number };
const windowMs = 60_000;
const metrics = [
  ["cpu", "CPU", "#83b9ff"], ["mem", "内存", "#c7abff"],
  ["up", "上传", "#ffbb87"], ["down", "下载", "#62e6cc"],
] as const;

export function recent(samples: Reading[], now: number) {
  return samples.filter(s => s.at >= now - windowMs && s.at <= now).slice(-256);
}

export function speedPeak(samples: Reading[], direction?: "up" | "down") {
  let peak = 1;
  for (const {up, down} of samples) {
    if (direction !== "down" && Number.isFinite(up)) peak = Math.max(peak, up);
    if (direction !== "up" && Number.isFinite(down)) peak = Math.max(peak, down);
  }
  return peak;
}

export function trace(samples: Reading[], key: typeof metrics[number][0], now: number, sharedPeak?: number) {
  const peak = key === "cpu" || key === "mem" ? 100 : sharedPeak ?? speedPeak(samples, key);
  let last = -Infinity;
  let path = "";
  for (const s of samples) {
    const v = s[key];
    if (!Number.isFinite(v) || v < 0) {
      last = -Infinity;
      continue;
    }
    const x = 120 * (1 - (now - s.at) / windowMs);
    const y = 34 - Math.min(v / peak, 1) * 30;
    path += (s.at - last > 6500 ? "M" : "L") + x.toFixed(2) + " " + y.toFixed(2) + "l0 0";
    last = s.at;
  }
  return path;
}

export function createMetricStrip(card: HTMLElement) {
  const strip = document.createElement("div");
  strip.className = "compact-strip";
  for (const {key, label, path} of compactMetrics) {
    const tile = document.createElement("span");
    tile.dataset.metric = key;
    tile.setAttribute("role", "img");
    tile.setAttribute("aria-label", label);
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20" fill="none" stroke="black" stroke-width="1.6" stroke-linejoin="round" stroke-linecap="round"><path d="${path}"/></svg>`;
    const mask = 'url("data:image/svg+xml,' + encodeURIComponent(svg) + '")';
    tile.style.setProperty("--glyph", mask);
    const row = card.querySelector<HTMLElement>(`[data-metric="${key}"]`)!;
    row.style.setProperty("--glyph", mask);
    tile.addEventListener("pointerenter", () => {
      for (const item of card.querySelectorAll("[data-metric]")) item.classList.toggle("active", item === row);
    });
    strip.append(tile);
  }
  strip.addEventListener("pointerleave", () => card.querySelector(".active")?.classList.remove("active"));
  return strip;
}

export function createTrends() {
  const card = document.createElement("section");
  card.className = "trend-card";
  const heading = document.createElement("header");
  heading.textContent = "性能趋势";
  const range = document.createElement("span");
  range.textContent = "最近 60 秒";
  heading.append(range);
  card.append(heading);
  let samples: Reading[] = [];
  let combined = false;
  const rows = metrics.map(([key, title, color]) => {
    const node = document.createElement("div");
    node.dataset.metric = key;
    node.style.setProperty("--series", color);
    const label = document.createElement("span");
    label.textContent = title;
    const value = document.createElement("strong");
    const ns = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(ns, "svg");
    svg.setAttribute("viewBox", "0 0 120 38");
    svg.setAttribute("preserveAspectRatio", "none");
    svg.setAttribute("aria-hidden", "true");
    const line = document.createElementNS(ns, "path");
    line.setAttribute("vector-effect", "non-scaling-stroke");
    if (key === "up" || key === "down") {
      value.dataset.direction = line.dataset.direction = key;
    }
    svg.append(line);
    node.append(label, value, svg);
    card.append(node);
    return {key, title, node, label, value, svg, line};
  });
  const up = rows.find(row => row.key === "up")!;
  const down = rows.find(row => row.key === "down")!;
  function paint() {
    const now = Date.now();
    samples = recent(samples, now);
    const last = samples.at(-1);
    const sharedPeak = combined ? speedPeak(samples) : undefined;
    for (const {key, title, value, line} of rows) {
      const v = last && now - last.at < 6500 ? last[key] : undefined;
      const reading = key === "up" || key === "down" ? fmtSpeed(v) : fmtPct(v);
      if (value.textContent !== reading) {
        if (value.dataset.direction) value.setAttribute("aria-label", title + " " + reading);
        const split = reading.indexOf(" ");
        if (split === -1) value.textContent = reading;
        else {
          const unit = document.createElement("small");
          unit.textContent = reading.slice(split);
          value.replaceChildren(reading.slice(0, split), unit);
        }
      }
      line.setAttribute("d", trace(samples, key, now, sharedPeak));
    }
  }
  return {
    card, paint,
    setCompact(compact: boolean, close: HTMLButtonElement) {
      heading.firstChild!.textContent = compact ? "系统概览" : "性能趋势";
      if (compact) heading.append(close);
      else close.remove();
      if (compact === combined) return;
      combined = compact;
      // Reuse the live upload reading and trace when switching layouts.
      const target = compact ? down : up;
      target.node.insertBefore(up.value, target.svg);
      target.svg.append(up.line);
      down.label.textContent = compact ? "网速" : "下载";
      if (card.isConnected) paint();
    },
    clear() { samples = []; },
    push(s: Reading) {
      samples = recent([...samples, s], s.at);
      if (card.isConnected) paint();
    },
  };
}
