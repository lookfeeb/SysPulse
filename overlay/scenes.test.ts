import { describe, expect, it } from "vitest";
import type { OverlayConfig } from "@/bindings";
import { changeDuration, sceneSuppresses } from "../src/utils/islandSettings";
import { noticeDuration, showBanner, type Notice } from "./noticePreferences";

const cfg = { desktop:true, scene:"custom", noticeDurationMs:8000, quietIsland:false,
  quietUntil:0, mutedSources:[], islandOptions:{ exceptions:"日历，Teams" } } as unknown as OverlayConfig;
const notice: Notice = {kind:"windows", source:"邮件", title:"", body:"", at:0};

describe("automatic island scenes", () => {
  it("suppresses only during games or system quiet and allows previews", () => {
    const game = {...cfg, scene:"game"};
    expect(sceneSuppresses(game,false,notice)).toBe(true);
    expect(sceneSuppresses(game,false,{...notice,kind:"preview"})).toBe(false);
    for (const scene of ["coding","office","custom"]) {
      expect(sceneSuppresses({...cfg,scene},false,notice)).toBe(false);
      expect(sceneSuppresses({...cfg,scene},true,notice)).toBe(true);
    }
  });
  it("respects exceptions while manual quiet remains authoritative", () => {
    const game = {...cfg,scene:"game",quietIsland:true};
    const excepted = {...notice,source:"teams"};
    expect(sceneSuppresses(game,false,excepted)).toBe(false);
    expect(showBanner(excepted,game)).toBe(false);
    expect(showBanner(excepted,{...game,quietIsland:false})).toBe(true);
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
