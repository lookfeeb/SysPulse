import type { OverlayConfig } from "@/bindings";

export const defaultAppearance = {
  islandFont: "system", islandFontSize: 13, islandIconSize: 13,
  islandOpacity: 100, islandRadius: 21, islandPalette: "midnight",
} satisfies Partial<OverlayConfig>;

export const islandFonts = {
  system: '"Segoe UI Variable Text", "Segoe UI", sans-serif',
  mono: 'Consolas, "Cascadia Mono", monospace',
  yahei: '"Microsoft YaHei UI", sans-serif',
};

export const islandPalettes = {
  midnight: ["32 36 46", "9 11 16", "#8bbcff", "#62e6cc"],
  ocean: ["21 61 82", "5 31 52", "#8adbff", "#80f0ca"],
  plum: ["68 39 89", "28 16 49", "#c8b2ff", "#ffb2cd"],
};

export function appearance(cfg: OverlayConfig) {
  const o = { ...defaultAppearance, ...cfg };
  const side = o.anchor?.edge === "left" || o.anchor?.edge === "right";
  const [a, b, up, down] = islandPalettes[o.islandPalette as keyof typeof islandPalettes] ?? islandPalettes.midnight;
  const alpha = o.islandOpacity / 100;
  return {
    "--island-font": islandFonts[o.islandFont as keyof typeof islandFonts] ?? islandFonts.system,
    "--island-size": o.islandFontSize + "px",
    "--island-icon": o.islandIconSize + "px",
    // The top edge keeps the original lower-corner shape. Side edges retain
    // their slightly larger radius for the dock silhouette.
    "--island-radius": o.islandRadius === defaultAppearance.islandRadius
      ? (side ? "23px" : "21px") : o.islandRadius + "px",
    "--island-bg": side && o.islandPalette === "midnight"
      ? `linear-gradient(165deg, rgb(25 33 46 / ${alpha}), rgb(12 16 25 / ${alpha}) 58%, rgb(16 22 34 / ${alpha}))`
      : `linear-gradient(155deg, rgb(${a} / ${alpha}), rgb(${b} / ${alpha}) 72%)`,
    "--up-color": up, "--down-color": down,
  };
}

// The anchor is the single source of truth, including after a native drag.
export function islandStyle(cfg?: OverlayConfig) {
  if (!cfg?.desktop || cfg.islandStyle !== "adaptive") return "classic";
  return (cfg.anchor?.edge ?? "top") === "top" ? "notch" : "dock";
}

export const compactMetrics = [
  { key: "cpu", label: "CPU", path: "M4 4h12v12H4z M7 7h6v6H7z M7 2v2m6-2v2M7 16v2m6-2v2M2 7h2m-2 6h2m12-6h2m-2 6h2" },
  { key: "mem", label: "内存", path: "M2 5h16v10H2z M5 8v3m3-3v3m4-3v3m3-3v3 M5 15v2m5-2v2m5-2v2" },
  { key: "down", label: "下载和上传速度", path: "M6 16V4M2 8l4-4 4 4m4-4v12m-4-4 4 4 4-4" },
] as const;
