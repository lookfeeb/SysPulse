import { StripWidth } from "./stripLayout";
import { installIsland } from "./island";
import { appearance, compactMetrics, islandStyle } from "@/utils/islandAppearance";
import { installVolume } from "./volume";
import { invoke } from "@tauri-apps/api/core";
import { Threshold } from "./efficiencyState";
import { listen } from "@tauri-apps/api/event";
import { Menu } from "@tauri-apps/api/menu";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { fmtFreq, fmtPct, fmtRpm, fmtSpeed, fmtTemp, maxValid, sumValid } from "@/utils/format";
import { expandOrderedItems, overlayItemOptions, overlayPairFor } from "@/utils/overlayItems";
import type { OverlayConfig, OverlayItem, ResizeArgs } from "@/bindings";
import { sensorAge, storageFreshMs, visibleHardware, SENSOR_DISPLAY_MS, SENSOR_FRESH_MS } from "@/utils/hardwareFreshness";

interface InterfaceStats {
  bytesSentPerSec: number;
  bytesRecvPerSec: number;
}

interface Snapshot {
  cpu: { usagePercent: number };
  memory: { usedPercent: number };
  network: { total: InterfaceStats };
}

interface DiskHw {
  tempC: number | null;
  readBytesPerSec: number | null;
  writeBytesPerSec: number | null;
}

interface HwSnapshot {
  timestampMs?: number;
  storageIntervalMs?: number;
  sampleAgeMs?: number;
  storageAgeMs?: number;
  cpu?: { packageTempC: number | null; frequencyMhz: number | null } | null;
  gpus?: { tempC: number | null; usagePercent: number | null }[];
  disks?: DiskHw[];
  motherboard?: { temperaturesC: { value: number }[] } | null;
  fans?: { rpm: number | null }[];
}

interface AppInfo {
  configDir: string;
  logsDir: string;
}

function applyConfig(cfg: OverlayConfig, root: HTMLElement) {
  for (const [key, value] of Object.entries(appearance(cfg))) {
    if (cfg.desktop) root.style.setProperty(key, value);
    else root.style.removeProperty(key);
  }
  document.body.classList.toggle("island", cfg.desktop);
  const style = islandStyle(cfg);
  document.body.dataset.islandStyle = style;
  document.body.classList.toggle("compact", cfg.desktop);
  const edge = cfg.anchor?.edge ?? "top";
  document.body.dataset.edge = edge;
  document.body.classList.toggle("vertical", cfg.desktop && edge !== "top");
  const along = Math.min(10000, cfg.anchor?.offset ?? 5000) / 10000;
  root.style.setProperty("--anchor-x", String(edge === "top" ? along : edge === "right" ? 1 : 0));
  root.style.setProperty("--anchor-y", String(edge === "top" ? 0 : along));
  stripWidth = stripHeight = taskWidth = 0;
  lastFit = undefined;

  // Desktop metrics use the adaptive strip. Only the taskbar needs the readings grid.
  if (cfg.desktop) return;
  const orderedKeys = expandOrderedItems(cfg.items);
  const wanted = new Set<string>(orderedKeys);
  // Show/hide items based on config.items
  root.querySelectorAll<HTMLElement>(".ov-item").forEach((el) => {
    const key = el.dataset.key || "";
    if (wanted.has(key)) {
      el.classList.remove("hidden");
    } else {
      el.classList.add("hidden");
    }
  });
  layoutItems(root, orderedKeys);
}

const icons = {
  temperature: "M7 11V5a3 3 0 0 1 6 0v6a4.5 4.5 0 1 1-6 0Z M10 8v6m-1 0a1 1 0 1 0 2 0 1 1 0 1 0-2 0 M15.5 5H17m-1.5 3H17",
  frequency: "M2 11h4l3-8 3 14 2-6h4",
  cpu: compactMetrics[0].path,
  mem: compactMetrics[1].path,
  gpu: "M2 4h16v11H2z M6 17h7 M13 7v5m2-5v5 M10 9.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0",
  fan: "M10 8a2 2 0 1 1 0 4 2 2 0 1 1 0-4 M9 8C6 1 16 0 14 5Q13 7 11 8 M12 9C19 6 20 16 15 14Q13 13 12 11 M11 12C14 19 4 20 6 15Q7 13 9 12 M8 11C1 14 0 4 5 6Q7 7 8 9",
  disk: "M4 3h12l2 9v4H2v-4z M2 11h16 M5 13.5h1 M9 13.5h1",
  mb: "M3 2h14v16H3z M6 5h5v5H6z M14 5v5 M6 13h8 M6 15.5h4",
  up: "M10 17V3m-6 6 6-6 6 6",
  down: "M10 3v14m-6-6 6 6 6-6",
};

type Icon = keyof typeof icons;
const metricIcon: Record<OverlayItem, Icon> = {
  cpu: "cpu", "cpu-temp": "temperature", "cpu-freq": "frequency", mem: "mem",
  gpu: "gpu", "gpu-usage": "gpu", "gpu-temp": "gpu", "mb-temp": "mb",
  "disk-temp": "disk", "disk-read": "disk", "disk-write": "disk",
  "fan-rpm": "fan", "net-up": "up", "net-down": "down",
};

function createIcon(name: Icon, label: string) {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", "0 0 20 20");
  svg.setAttribute("role", "img");
  svg.setAttribute("aria-label", label);
  svg.classList.add("metric-icon", "icon-" + name);
  const path = document.createElementNS(ns, "path");
  path.setAttribute("d", icons[name]);
  svg.append(path);
  return svg;
}

function layoutItems(root: HTMLElement, orderedKeys: OverlayItem[]) {
  const grid = root.querySelector<HTMLElement>(".ov-grid")!;
  const items = new Map<OverlayItem, HTMLElement>();
  for (const item of root.querySelectorAll<HTMLElement>(".ov-item")) {
    items.set(item.dataset.key as OverlayItem, item);
    root.append(item);
  }
  grid.replaceChildren();
  let column = 0;
  let half = false;
  for (let i = 0; i < orderedKeys.length; i++) {
    const key = orderedKeys[i];
    const icon = metricIcon[key];
    const pair = overlayPairFor(key);
    const network = key === "net-down";
    const keys: OverlayItem[] = network ? ["net-up", "net-down"] : pair ?? [key];
    const group = document.createElement("div");
    group.className = "metric-group";
    if (pair) group.classList.add("io-group");
    if (!pair) {
      const label = overlayItemOptions.find(option => option.value === key)?.label ?? key;
      group.append(createIcon(icon, label));
    }
    for (const k of keys) {
      const item = items.get(k)!;
      if (network && !item.querySelector(".metric-icon")) {
        item.prepend(createIcon(metricIcon[k], k === "net-up" ? "上传" : "下载"));
      }
      group.append(item);
    }
    if (half && keys.length === 2 && grid.lastElementChild instanceof HTMLElement) {
      grid.lastElementChild.style.gridRow = "1 / 3";
    }
    if (!half || keys.length === 2) column++;
    group.style.gridColumn = String(column);
    if (keys.length === 2) {
      group.style.gridRow = "1 / 3";
      half = false;
    } else {
      group.style.gridRow = half ? "2" : "1";
      half = !half;
    }
    grid.append(group);
    i += keys.length - 1;
  }
  if (half && grid.lastElementChild instanceof HTMLElement) grid.lastElementChild.style.gridRow = "1 / 3";
  grid.classList.toggle("hidden", !grid.childElementCount);
}

let stripWidth = 0;
let stripHeight = 0;
let lastFit: ResizeArgs | undefined;
let taskWidth = 0;
const stableWidth = new StripWidth();

// The row sizes independently of the previous strip. Include the space
// reserved by CSS for the icon halo and any unread button exactly once.
function activityWidth(strip: HTMLElement, state: string) {
  const activity = strip.querySelector<HTMLElement>(".strip-activity")!;
  const row = activity.querySelector<HTMLElement>(state === "coding" ? ".compiler" :
    state === "music" ? ".soundtrack" : ".system-activity")!;
  const insets = getComputedStyle(activity);
  const natural = state === "coding" ? row.getBoundingClientRect().width : Math.min(274, row.scrollWidth);
  return Math.ceil(natural + parseFloat(insets.left) + parseFloat(insets.right));
}

let fitFrame: number | null = null;

// Coalesce readings, but resize immediately for a click or a dismissal.
function autoFitWindow(root: HTMLElement) {
  fitFrame ??= requestAnimationFrame(() => {
    fitFrame = null;
    fitWindow(root);
  });
}

function fitWindow(root: HTMLElement) {
  if (fitFrame != null) cancelAnimationFrame(fitFrame);
  fitFrame = null;
  const expanded = document.body.classList.contains("expanded");
  const desktop = document.body.classList.contains("island");
  const vertical = document.body.classList.contains("vertical");
  if (desktop) {
    // Ignore the visual enlargement on hover when sizing the native hit region.
    const icons = root.querySelector<HTMLElement>(".compact-strip")!;
    stripWidth = icons.offsetWidth;
    stripHeight = icons.offsetHeight;
  } else {
    const grid = root.querySelector<HTMLElement>(".ov-grid")!;
    const rect = grid.getBoundingClientRect();
    // Keep the largest taskbar readings to avoid resizing on every digit change.
    stripWidth = Math.max(stripWidth, 40, Math.ceil(Math.max(rect.width, grid.scrollWidth)) + 2);
    stripHeight = Math.max(stripHeight, 24, Math.ceil(Math.max(rect.height, grid.scrollHeight)) + 4);
  }
  const compact = desktop && !expanded && root.classList.contains("retracted");
  let width = compact ? (vertical ? 6 : 72) : stripWidth;
  let height = compact ? (vertical ? 72 : 6) : stripHeight;
  const strip = root.querySelector<HTMLElement>(".ov-strip")!;
  const state = strip.dataset.shape;
  if (state !== "coding") taskWidth = 0;
  let family = "";
  if (desktop && root.hasAttribute("data-strip-drag")) {
    // Collapse the panel without remeasuring its handle under the pointer.
    width = strip.offsetWidth;
    height = strip.offsetHeight;
  } else if (desktop && !compact && state && root.dataset.dynamic !== "off") {
    const extra = Number(strip.dataset.extraIcons ?? 0);
    if (vertical) {
      const clearance = extra && strip.querySelector(".unread-inbox") ? 48 : 0;
      // Keep the old handle under the pointer when its last session ends.
      height = expanded && state !== strip.dataset.activity && root.querySelector(".island-panel[data-focus]")
        ? strip.offsetHeight
        : Math.max(height, (state === "dual" ? 312 : 164) + extra * 30 + clearance);
    } else if (state === "coding") {
      // Fit live text changes while the preview is open so dismissal itself
      // never needs to correct a stale width from a longer task.
      if (strip.dataset.activity === "coding" && !root.matches(".tray-hover, .menu-open")) {
        taskWidth = activityWidth(strip, state);
        family = state;
        width = taskWidth;
      } else if (taskWidth && expanded && root.querySelector(".island-panel[data-focus]")) {
        // The activity may change before the hover shape unlocks. Avoid an
        // intermediate resize to the metrics width under the pointer.
        width = taskWidth;
      }
    } else if (state === "dual") {
      width = Math.max(width, 396);
    } else if (strip.dataset.activity === state) {
      width = Math.max(width, 218, activityWidth(strip, state));
      family = state;
    } else if (expanded) {
      width = Math.max(width, 218);
    }
  }
  width = stableWidth.fit(expanded ? "" : family, width, () => fitWindow(root), strip);
  // The top panel wraps its text to the current strip width. Measure after updating it.
  if (desktop) {
    root.style.setProperty("--strip-width", width + "px");
    root.style.setProperty("--strip-height", height + "px");
  }
  let side: ResizeArgs["side"] = null;
  if (expanded) {
    const panel = root.querySelector<HTMLElement>(".island-panel")!;
    const gap = document.body.dataset.islandStyle === "notch" && panel.dataset.view === "overview" ? 6 : 12;
    root.style.setProperty("--panel-gap", gap + "px");
    side = [width, height, panel.offsetHeight, gap];
    if (vertical) {
      width += panel.offsetWidth + gap;
      height = Math.max(height, panel.offsetHeight);
    } else {
      width = Math.max(width, panel.offsetWidth);
      height += panel.offsetHeight + gap;
    }
  }
  if (desktop) {
    root.style.setProperty("--island-width", width + "px");
    root.style.setProperty("--island-height", height + "px");
  }
  if (lastFit?.width === width && lastFit.height === height && lastFit.expanded === expanded &&
      lastFit.side?.join() === side?.join()) return;
  const args = { width, height, expanded, side };
  lastFit = args;
  void invoke("resize_overlay", { args }).catch(() => {
    if (lastFit === args) lastFit = undefined;
  });
}

function setText(el: HTMLElement | null, value: string): boolean {
  if (!el || el.textContent === value) return false;
  el.textContent = value;
  return true;
}

let tooltipRegionFrame: number | null = null;
let hoverSuppressed = false;

function syncTooltipRegions(root: HTMLElement) {
  if (getCurrentWindow().label.startsWith("overlay-screen-")) return;
  if (tooltipRegionFrame != null) cancelAnimationFrame(tooltipRegionFrame);
  tooltipRegionFrame = requestAnimationFrame(() => {
    tooltipRegionFrame = null;
    // An empty list also clears the previous taskbar hit target on mode change.
    const rect = !hoverSuppressed && !document.body.classList.contains("island")
      ? (root.querySelector<HTMLElement>(".ov-grid") ?? root).getBoundingClientRect()
      : null;
    const regions = !rect ? [] : [
      { key: "__all__", left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom },
    ];
    void invoke("register_overlay_tooltip_regions", { args: { regions } }).catch((e) =>
      console.warn("register overlay tooltip regions failed", e),
    );
  });
}

async function runMenuAction(action: string) {
  try {
    if (action === "desktop") await invoke("set_config", { args: { patch: { overlay: { desktop: true } } } });
    if (action === "settings") await invoke("show_config_window");
    if (action === "redock") await invoke("dock_overlay_to_taskbar");
    if (action === "quit") await invoke("quit_app");
    if (action === "logs" || action === "config") {
      const info = await invoke<AppInfo>("get_app_info");
      await invoke("open_path", {
        args: { path: action === "logs" ? info.logsDir : info.configDir },
      });
    }
  } catch (e) {
    console.warn("overlay action failed", e);
  }
}

async function createContextMenu(root: HTMLElement) {
  const menu = await Menu.new({
    items: [
      { id: "settings", text: "设置", action: (id) => void runMenuAction(id) },
      { id: "desktop", text: "桌面灵动岛", action: (id) => void runMenuAction(id) },
      { id: "redock", text: "贴合任务栏", action: (id) => void runMenuAction(id) },
      { item: "Separator" },
      { id: "logs", text: "打开日志目录", action: (id) => void runMenuAction(id) },
      { id: "config", text: "打开配置目录", action: (id) => void runMenuAction(id) },
      { item: "Separator" },
      { id: "quit", text: "退出", action: (id) => void runMenuAction(id) },
    ],
  });

  document.addEventListener("contextmenu", (ev) => {
    ev.preventDefault();
    if (document.body.classList.contains("island")) return;
    root.classList.add("menu-open");
    void menu.popup(undefined, getCurrentWindow()).finally(() => root.classList.remove("menu-open"));
  });
}

async function main() {
  const root = document.getElementById("root") as HTMLElement;
  // Reject external drops so WebView2 never navigates away from the overlay.
  window.addEventListener("dragover", event => {
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = "none";
  });
  window.addEventListener("drop", event => event.preventDefault());
  root.addEventListener("pointerdown", () => {
    hoverSuppressed = true;
    syncTooltipRegions(root);
  });
  root.addEventListener("pointerup", () => {
    hoverSuppressed = false;
    syncTooltipRegions(root);
  });
  root.addEventListener("pointerleave", () => {
    hoverSuppressed = false;
    syncTooltipRegions(root);
  });
  // Double-clicks are handled by the native overlay input hook.
  await createContextMenu(root);
  let ratio = window.devicePixelRatio;
  window.addEventListener("resize", () => {
    if (ratio === window.devicePixelRatio) return;
    ratio = window.devicePixelRatio;
    lastFit = undefined;
    autoFitWindow(root);
  });

  const island = await installIsland(root, () => fitWindow(root));
  const configureVolume = installVolume(root.querySelector<HTMLElement>(".ov-strip")!);
  // Update on stats events
  const valDown = root.querySelector<HTMLElement>('[data-key="net-down"] .val')!;
  const valUp = root.querySelector<HTMLElement>('[data-key="net-up"] .val')!;
  const valCpu = root.querySelector<HTMLElement>('[data-key="cpu"] .val')!;
  const valCpuFreq = root.querySelector<HTMLElement>('[data-key="cpu-freq"] .val');
  const valMem = root.querySelector<HTMLElement>('[data-key="mem"] .val')!;
  const valDiskR = root.querySelector<HTMLElement>('[data-key="disk-read"] .val');
  const valDiskW = root.querySelector<HTMLElement>('[data-key="disk-write"] .val');
  const valCpuTemp = root.querySelector<HTMLElement>('[data-key="cpu-temp"] .val');
  const valGpuTemp = root.querySelector<HTMLElement>('[data-key="gpu-temp"] .val');
  const valGpuUsage = root.querySelector<HTMLElement>('[data-key="gpu-usage"] .val');
  const valDiskTemp = root.querySelector<HTMLElement>('[data-key="disk-temp"] .val');
  const valFanRpm = root.querySelector<HTMLElement>('[data-key="fan-rpm"] .val');
  const valMbTemp = root.querySelector<HTMLElement>('[data-key="mb-temp"] .val');

  let lastStats: Snapshot | undefined;
  let desktop = false;
  function renderStats(s: Snapshot) {
    const changed = [
      setText(valDown, fmtSpeed(s.network.total.bytesRecvPerSec)),
      setText(valUp, fmtSpeed(s.network.total.bytesSentPerSec)),
      setText(valCpu, `${Math.round(s.cpu.usagePercent)}%`),
      setText(valMem, `${Math.round(s.memory.usedPercent)}%`),
    ].some(Boolean);
    if (changed) autoFitWindow(root);
  }

  let lastHardwareAt: number | null = null;
  let lastHardware: HwSnapshot = {};
  let lastFreshness = 0;
  const freshness = (h: HwSnapshot, elapsed: number) => {
    const fast = sensorAge(h.sampleAgeMs, elapsed);
    const disk = sensorAge(h.storageAgeMs, elapsed);
    return (fast > SENSOR_FRESH_MS ? 1 : 0) | (disk > storageFreshMs(h.storageIntervalMs) ? 2 : 0)
      | (fast > SENSOR_DISPLAY_MS ? 4 : 0) | (disk > SENSOR_DISPLAY_MS ? 8 : 0);
  };
  const renderHardware = (h: HwSnapshot) => {
    if (desktop) return;
    const elapsed = lastHardwareAt == null ? 0 : performance.now() - lastHardwareAt;
    lastFreshness = freshness(h, elapsed);
    const delayed = !!(lastFreshness & 1);
    const diskDelayed = !!(lastFreshness & 2);
    h = visibleHardware(h, elapsed);
    for (const element of [valCpuTemp, valCpuFreq, valGpuTemp, valGpuUsage, valFanRpm, valMbTemp]) {
      if (element) { element.classList.toggle("sensor-delayed", delayed); element.setAttribute("aria-label", delayed ? "采集延迟，最近读数" : "实时读数"); }
    }
    for (const element of [valDiskR, valDiskW, valDiskTemp]) element?.classList.toggle("sensor-delayed", diskDelayed);
    const changed = [
      setText(valCpuTemp, fmtTemp(h.cpu?.packageTempC)),
      setText(valCpuFreq, fmtFreq(h.cpu?.frequencyMhz)),
    ];
    const gpuUsage = maxValid((h.gpus ?? []).map((g) => g.usagePercent));
    changed.push(
      setText(valGpuTemp, fmtTemp(maxValid((h.gpus ?? []).map((g) => g.tempC)))),
      setText(valGpuUsage, fmtPct(gpuUsage)),
      setText(valDiskR, fmtSpeed(sumValid((h.disks ?? []).map((d) => d.readBytesPerSec)))),
      setText(valDiskW, fmtSpeed(sumValid((h.disks ?? []).map((d) => d.writeBytesPerSec)))),
      setText(valDiskTemp, fmtTemp(maxValid((h.disks ?? []).map((d) => d.tempC)))),
      setText(valFanRpm, fmtRpm(maxValid((h.fans ?? []).map((f) => f.rpm)))),
    );
    if (valMbTemp) {
      const mbTemps = (h.motherboard?.temperaturesC ?? []).map((t) => t.value);
      changed.push(setText(valMbTemp, fmtTemp(maxValid(mbTemps))));
    }
    if (changed.some(Boolean)) autoFitWindow(root);
  };

  let revision = 0;
  const cpuAlarm = new Threshold(), memoryAlarm = new Threshold();
  const cpuIndicator = root.querySelector<HTMLElement>(".compact-strip [data-metric=cpu]")!;
  const memoryIndicator = root.querySelector<HTMLElement>(".compact-strip [data-metric=mem]")!;
  function paintAlerts() {
    cpuIndicator.classList.toggle("alert-value", cpuAlarm.active);
    memoryIndicator.classList.toggle("alert-value", memoryAlarm.active);
  }
  const renderConfig = (cfg: OverlayConfig) => {
    const alerts = cfg.desktop && cfg.hardwareAlerts;
    cpuAlarm.configure(alerts ? cfg.cpuAlertC : 0);
    memoryAlarm.configure(alerts ? cfg.memoryAlertPct : 0);
    paintAlerts();
    const switching = desktop !== cfg.desktop;
    desktop = cfg.desktop;
    if (switching) hoverSuppressed = false;
    applyConfig(cfg, root);
    if (switching && !desktop) {
      if (lastStats) renderStats(lastStats);
      renderHardware(lastHardware);
    }
    configureVolume(cfg.desktop && !!cfg.wheelVolume);
    island.configure(cfg);
    syncTooltipRegions(root);
    autoFitWindow(root);
  };
  const overlayWindow = getCurrentWindow();
  await overlayWindow.listen<OverlayConfig>("overlay:config-changed", (e) => {
    revision++;
    renderConfig(e.payload);
  });
  try {
    const initial = await invoke<OverlayConfig>("get_overlay_config");
    if (initial && !revision) renderConfig(initial);
  } catch (e) {
    console.error("get_overlay_config failed", e);
  }


  const resizeObserver = new ResizeObserver(() => {
    // 窗口或内容尺寸变动时同步提示命中区，确保右对齐后的坐标始终准确，且不反向触发 resize_overlay
    syncTooltipRegions(root);
  });
  resizeObserver.observe(root);
  resizeObserver.observe(document.body);

  await overlayWindow.listen<Snapshot>("overlay:stats", (e) => {
    const s = e.payload;
    lastStats = s;
    island.sample({ at: Date.now(), cpu: s.cpu.usagePercent, mem: s.memory.usedPercent,
      up: s.network.total.bytesSentPerSec, down: s.network.total.bytesRecvPerSec });
    if (memoryAlarm.sample(s.memory.usedPercent, Date.now())) {
      island.notify("内存监控", "内存占用过高", "当前占用 " + Math.round(s.memory.usedPercent) + "%");
    }
    memoryIndicator.classList.toggle("alert-value", memoryAlarm.active);
    if (!desktop) renderStats(s);
  });

  await overlayWindow.listen<HwSnapshot>("overlay:hardware", (e) => {
    const repeated = e.payload.timestampMs != null && e.payload.timestampMs === lastHardware.timestampMs;
    lastHardwareAt = performance.now();
    lastHardware = e.payload;
    renderHardware(e.payload);
    const temp = sensorAge(e.payload.sampleAgeMs) <= 5000 ? e.payload.cpu?.packageTempC : null;
    if ((!repeated || temp == null) && cpuAlarm.sample(temp, Date.now())) {
      island.notify("温度监控", "CPU 温度过高", "当前温度 " + fmtTemp(temp));
    }
    cpuIndicator.classList.toggle("alert-value", cpuAlarm.active);
  });
  await listen<{ status: string }>("hw:helper-status", (e) => {
    if (e.payload.status !== "running") {
      cpuAlarm.clear();
      paintAlerts();
      lastHardwareAt = null;
      lastHardware = {};
      renderHardware({});
    }
  });
  const freshnessTimer = setInterval(() => {
    if (lastHardwareAt != null && sensorAge(lastHardware.sampleAgeMs, performance.now() - lastHardwareAt) > 5000) {
      cpuAlarm.clear();
    }
    memoryAlarm.expire(Date.now());
    paintAlerts();
    // A stalled disk and a stalled CPU cross their thresholds independently.
    if (!desktop && lastHardwareAt != null && freshness(lastHardware, performance.now() - lastHardwareAt) !== lastFreshness) {
      renderHardware(lastHardware);
    }
  }, 1000);
  window.addEventListener("beforeunload", () => clearInterval(freshnessTimer), { once: true });
}

void main();
