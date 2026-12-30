import { describe, expect, it } from "vitest";
import { noticePin, showBanner, type Notice } from "./noticePreferences";
import { isQuiet, timedQuiet } from "../src/utils/islandTiming";
import type { OverlayConfig } from "@/bindings";

const notice: Notice = {kind:"windows", source:"微信", title:"Notion", body:"QQ", at:0};
describe("notification shortcuts", () => {
  it("only targets an unambiguous pinned source", () => {
    expect(noticePin(notice, ["wechat.exe"])).toBe("wechat.exe");
    expect(noticePin(notice, ["weixin.exe", "wechat.exe"])).toBeUndefined();
    expect(noticePin(notice, ["notion.exe", "qq.exe"])).toBeUndefined();
    expect(noticePin({...notice, source:"Notion"}, ["notion-helper.exe"])).toBeUndefined();
    expect(noticePin({...notice, source:"Notion"}, ["notion.exe"])).toBe("notion.exe");
    expect(noticePin({...notice, source:"Microsoft OneDrive"}, ["onedrive.exe"])).toBe("onedrive.exe");
    expect(noticePin({...notice, kind:"preview"}, ["wechat.exe"])).toBeUndefined();
  });

  it("isolates feeds and allows explicit previews in quiet mode", () => {
    const cfg = { mutedSources:["windows:Codex"], quietIsland:false } as OverlayConfig;
    expect(showBanner({...notice, source:"Codex"}, cfg)).toBe(false);
    expect(showBanner({...notice, source:"Codex", kind:"coding"}, cfg)).toBe(true);
    expect(showBanner(notice, cfg)).toBe(true);
    cfg.quietIsland = true;
    expect(showBanner(notice, cfg)).toBe(false);
    expect(showBanner({...notice, kind:"preview"}, cfg)).toBe(true);
  });
});

describe("timed quiet mode", () => {
  it("uses a fixed deadline that survives a restart", () => {
    const start = 1800000000000;
    const cfg = timedQuiet(15, start);
    expect(cfg.quietUntil).toBe(1800000900);
    expect(isQuiet(cfg, start + 899999)).toBe(true);
    expect(isQuiet(structuredClone(cfg), start + 900000)).toBe(false);
    expect(isQuiet({quietIsland:true, quietUntil:0}, start)).toBe(true);
  });

  it("keeps manual previews available and preserves source mutes on expiry", () => {
    const cfg = { ...timedQuiet(60), mutedSources: ["windows:微信"] } as OverlayConfig;
    expect(showBanner({...notice, source:"Mail"}, cfg)).toBe(false);
    expect(showBanner({...notice, kind:"preview"}, cfg)).toBe(true);
    cfg.quietUntil = 1;
    expect(showBanner({...notice, source:"Mail"}, cfg)).toBe(true);
    expect(showBanner(notice, cfg)).toBe(false);
  });
});
