import { describe, it, expect } from "vitest";
import { clock, fileLabel, mergeFiles } from "./tools";

describe("island tools", () => {
  it("shows Windows directory names in drive order and preserves the root slash", () => {
    expect(fileLabel("C:\\a\\合同.pdf")).toEqual({name:"合同.pdf",folder:"C:\\a"});
    expect(fileLabel("D:\\合同.pdf").folder).toBe("D:\\");
  });
  it("preserves same names in different folders and merges repeated Windows paths", () => {
    expect(mergeFiles(["C:\\a\\one.txt"], ["C:\\A\\ONE.txt","C:\\b\\one.txt"])).toEqual({
      paths:["C:\\a\\one.txt","C:\\b\\one.txt"], overflow:false,
    });
  });
  it("keeps the earliest files and reports overflow", () => {
    const paths = Array.from({length:34}, (_,i) => String(i));
    expect(mergeFiles([],paths)).toEqual({paths:paths.slice(0,32),overflow:true});
  });
  it("formats media time including long sessions", () => {
    expect(clock(0)).toBe("0:00");
    expect(clock(3612.75)).toBe("60:12");
  });
});
