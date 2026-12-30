import { describe, expect, it } from "vitest";
import { matchesFeed, NoticeHistory, UNDO_MS } from "./noticeHistory";
import type { Notice } from "./noticePreferences";

const message = (title: string, kind: Notice["kind"] = "windows"): Notice =>
  ({ title, kind, source: "Codex", body: "", at: 1700000000000 });

describe("Codex completion", () => {
  const coding = () => ({ ...message("本轮回复已完成", "coding"), session: "a" });
  const toast = () => ({ ...message("会话标题"), source: "ChatGPT", body: "正文" });

  it.each([true, false])("keeps one unread reference in either order (coding first: %s)", first => {
    const h = new NoticeHistory();
    const [a, b] = first ? [coding(), toast()] : [toast(), coding()];
    h.push(message("old"));
    h.clear(() => true);
    h.push(a);
    const merged = h.mergeCompletion({ ...b, at: b.at + 3200 });
    expect(merged).toBe(a);
    expect(merged).toMatchObject({ kind: "coding", source: "Codex", title: "会话标题", body: "正文", session: "a" });
    expect(h.isDuplicate({ ...toast(), at: toast().at + (first ? 3300 : 100) })).toBe(true);
    expect(h.mergeCompletion(toast())).toBeUndefined();
    h.undo();
    expect(h.items).toEqual([merged, message("old")]);
  });

  it("does not conflate unrelated, muted, ambiguous or stale events", () => {
    const h = new NoticeHistory();
    h.push(coding());
    expect(h.mergeCompletion(coding())).toBeUndefined();
    expect(h.mergeCompletion({ ...toast(), source: "Mail" })).toBeUndefined();
    expect(h.mergeCompletion({ ...toast(), session: "b" })).toBeUndefined();
    expect(h.mergeCompletion({ ...toast(), at: toast().at + 5100 })).toBeUndefined();
    expect(h.mergeCompletion(toast(), n => n.kind !== "windows")).toBeUndefined();
    h.push({ ...coding(), session: "b" });
    expect(h.mergeCompletion(toast())).toBeUndefined();
  });

  it.each(["windows", "coding"])("strips disabled content from undo when only %s is enabled", kind => {
    const h = new NoticeHistory();
    h.push(toast());
    h.mergeCompletion(coding());
    h.clear(() => true);
    h.retain(n => n.kind === kind);
    h.undo();
    expect(h.items).toEqual([kind === "windows" ? toast() : coding()]);
  });
});

describe("notice history", () => {
  it("separates names shared by system and coding sources", () => {
    const app = message("a");
    expect(matchesFeed(app, "all", message("b", "coding"))).toBe(false);
    expect(matchesFeed(app, "windows")).toBe(true);
    expect(matchesFeed(message("preview", "preview"), "coding")).toBe(false);
  });

  it("merges new messages in arrival order even with identical timestamps", () => {
    const h = new NoticeHistory();
    h.push(message("1"));
    h.push(message("2", "coding"));
    h.push(message("3"));
    h.clear(n => n.kind === "windows", 10);
    h.push(message("4"));
    h.undo(11);
    expect(h.items.map(n => n.title)).toEqual(["4", "3", "2", "1"]);
    expect(h.canUndo).toBe(false);
  });

  it("never restores a disabled feed", () => {
    const h = new NoticeHistory();
    h.push(message("private"));
    h.push(message("ok", "coding"));
    h.clear(() => true);
    h.retain(n => n.kind === "coding");
    h.undo();
    expect(h.items.map(n => n.title)).toEqual(["ok"]);
    h.clear(() => true);
    h.retain(() => false);
    expect(h.canUndo).toBe(false);
  });

  it("caps the undo snapshot and forgets fully evicted records", () => {
    const h = new NoticeHistory();
    for (let i = 0; i < 100; i++) h.push(message(String(i)));
    h.clear(() => true);
    h.push(message("100"));
    h.undo();
    expect(h.items.length).toBe(100);
    expect(h.items.at(-1)?.title).toBe("1");
    h.clear(n => n.title === "1");
    h.push(message("101"));
    expect(h.canUndo).toBe(false);
  });

  it("only reverses the last removal and rejects late undo", () => {
    const h = new NoticeHistory();
    h.push(message("first"));
    h.push(message("second"));
    h.clear(n => n.title === "first", 0);
    h.clear(() => true, 1);
    h.undo(2);
    expect(h.items.map(n => n.title)).toEqual(["second"]);
    h.clear(() => true, 5);
    h.undo(5 + UNDO_MS);
    expect(h.items).toHaveLength(0);
  });
});
