import { describe, expect, it } from "vitest";
import { isWechat, noticePin, showBanner, type Notice } from "./noticePreferences";
import type { OverlayConfig } from "@/bindings";

const notice: Notice = {kind:"windows", source:"微信", title:"Notion", body:"QQ", at:0};
describe("notification shortcuts", () => {
  it("matches the WeChat source, never a sender or message mentioning it", () => {
    for (const source of ["微信", "WeChat", "Weixin", "WeChat for Windows"]) {
      expect(isWechat({...notice, source})).toBe(true);
    }
    expect(isWechat({...notice, source:"企业微信", title:"微信"})).toBe(false);
    expect(isWechat({...notice, kind:"local"})).toBe(false);
  });
  it("only targets an unambiguous pinned source", () => {
    expect(noticePin(notice, ["wechat.exe"])).toBe("wechat.exe");
    expect(noticePin(notice, ["weixin.exe", "wechat.exe"])).toBeUndefined();
    expect(noticePin(notice, ["notion.exe", "qq.exe"])).toBeUndefined();
    expect(noticePin({...notice, source:"Notion"}, ["notion-helper.exe"])).toBeUndefined();
    expect(noticePin({...notice, source:"Notion"}, ["notion.exe"])).toBe("notion.exe");
    expect(noticePin({...notice, source:"Microsoft OneDrive"}, ["onedrive.exe"])).toBe("onedrive.exe");
    expect(noticePin({...notice, kind:"preview"}, ["wechat.exe"])).toBeUndefined();
  });

  it("isolates feeds and allows explicit previews", () => {
    const cfg = { mutedSources:["windows:Codex"] } as OverlayConfig;
    const windows = {...notice, source:"Codex"};
    const coding: Notice = {...windows, kind:"coding"};
    expect(showBanner(windows, cfg)).toBe(false);
    expect(showBanner(coding, cfg)).toBe(true);
    expect(showBanner({...coding, paired:{coding,windows}}, cfg)).toBe(false);
    expect(showBanner({...windows, kind:"preview"}, cfg)).toBe(true);
  });

  it("ignores obsolete settings without losing source mutes", () => {
    const cfg = {quietIsland:true, quietUntil:4294967295, mutedSources:["windows:微信"]} as unknown as OverlayConfig;
    expect(showBanner({...notice, source:"Mail"}, cfg)).toBe(true);
    expect(showBanner(notice, cfg)).toBe(false);
  });
});
