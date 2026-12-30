import type { IslandRule, IslandScene, OverlayConfig } from "@/bindings";

export const durations = [3000, 4800, 8000, 15000];

export function changeDuration(rules: IslandRule[], source: string, durationMs: number) {
  const rest = rules.filter(r => r.source !== source);
  return durationMs ? [...rest, { source, durationMs }] : rest;
}

// Explicitly scope snapshots so switching scenes never changes permissions,
// tray ownership or the physical monitor anchor.
function snapshot(c: OverlayConfig | IslandScene, name: string): IslandScene {
  const { items, islandFont, islandFontSize, islandIconSize, islandOpacity, islandRadius,
    islandPalette, hideFullscreen, quietIsland, quietUntil, noticeDurationMs,
    privatePreviews, mutedSources, noticeRules } = c;
  return { name, items, islandFont, islandFontSize, islandIconSize, islandOpacity, islandRadius,
    islandPalette, hideFullscreen, quietIsland, quietUntil, noticeDurationMs,
    privatePreviews, mutedSources, noticeRules };
}

export function switchScene(cfg: OverlayConfig, target: string): Partial<OverlayConfig> {
  if (target === cfg.scene) return {};
  const scenes = [...cfg.scenes.filter(s => s.name !== cfg.scene), snapshot(cfg, cfg.scene)];
  const saved = scenes.find(s => s.name === target);
  const base = saved ?? scenes.find(s => s.name === "custom") ?? cfg;
  const { name: scene, ...settings } = snapshot(base, target);
  if (!saved) {
    if (scene === "office") {
      settings.items = ["net-up", "net-down", "mem"];
      settings.islandPalette = "ocean";
    } else if (scene === "game") {
      settings.items = ["cpu", "gpu-usage", "mem"];
      settings.islandPalette = "midnight";
      settings.quietIsland = settings.hideFullscreen = true;
      settings.quietUntil = 0;
    } else if (scene === "coding") {
      settings.items = ["cpu", "mem", "net-up", "net-down"];
      settings.islandPalette = "plum";
    }
  }
  return { ...settings, scenes, scene };
}
