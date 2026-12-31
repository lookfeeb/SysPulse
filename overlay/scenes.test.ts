import { describe, expect, it } from "vitest";
import type { OverlayConfig } from "@/bindings";
import { changeDuration } from "../src/utils/islandSettings";
import { noticeDuration, showBanner, type Notice } from "./noticePreferences";

const cfg = { desktop:true, scene:"custom", noticeDurationMs:8000, mutedSources:[] } as unknown as OverlayConfig;
const notice: Notice = {kind:"windows", source:"邮件", title:"", body:"", at:0};

describe("automatic island scenes", () => {
  it.each(["game","coding","office","custom"])("only mutes selected sources in %s", scene => {
    expect(showBanner(notice,{...cfg,scene})).toBe(true);
    expect(showBanner(notice,{...cfg,scene,mutedSources:["windows:邮件"]})).toBe(false);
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
