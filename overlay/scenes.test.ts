import { describe, expect, it } from "vitest";
import type { OverlayConfig } from "@/bindings";
import { changeDuration, switchScene } from "../src/utils/islandScenes";
import { defaultAppearance } from "../src/utils/islandAppearance";
import { noticeDuration, type Notice } from "./noticePreferences";

const cfg = { ...defaultAppearance, items:["cpu"], scene:"custom", scenes:[],
  mutedSources:["coding:Codex"], noticeRules:[], noticeDurationMs:8000,
  privatePreviews:true, quietIsland:false, quietUntil:0, hideFullscreen:false,
  clipboardHistory:true, windowsNotifications:false, trayPins:["dark.exe"] } as unknown as OverlayConfig;
const change = (c: OverlayConfig, scene: string) => ({...c, ...switchScene(c,scene)});

describe("island scenes", () => {
  it("restores the original configuration and keeps permissions global", () => {
    const game = change(cfg,"game");
    expect(game.quietIsland && game.hideFullscreen).toBe(true);
    const restored = change({...game, clipboardHistory:false, trayPins:[]},"custom");
    expect(restored).toMatchObject({...cfg, scenes:expect.any(Array), clipboardHistory:false, trayPins:[]});
    expect(restored.scenes[0]).not.toHaveProperty("clipboardHistory");
    expect(restored.scenes[0]).not.toHaveProperty("windowsNotifications");
  });
  it("keeps customizations per scene without inheriting game defaults", () => {
    const office = change(change(cfg,"game"),"office");
    expect(office.quietIsland).toBe(false);
    expect(office.islandPalette).toBe("ocean");
    const coding = change({...office, islandFontSize:17, mutedSources:[], noticeDurationMs:3000},"coding");
    expect(coding).toMatchObject({islandPalette:"plum", mutedSources:["coding:Codex"], noticeDurationMs:8000});
    const next = change(change(change(coding,"office"),"coding"),"office");
    expect(next).toMatchObject({islandFontSize:17, mutedSources:[], noticeDurationMs:3000});
    expect(next.scenes).toHaveLength(4);
    expect(switchScene(next,"office")).toEqual({});
  });
  it("replaces and clears a single duration without leaking between feeds", () => {
    const source = "windows:Codex";
    const n: Notice = {kind:"windows",source:"Codex",title:"",body:"",at:0};
    const rules = changeDuration(changeDuration([],source,3000), source,15000);
    expect(rules).toHaveLength(1);
    expect(noticeDuration(n,{...cfg,noticeRules:rules})).toBe(15000);
    expect(noticeDuration({...n,kind:"coding"},{...cfg,noticeRules:rules})).toBe(8000);
    expect(noticeDuration(n,{...cfg,noticeRules:changeDuration(rules,source,0)})).toBe(8000);
  });
});
