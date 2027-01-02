import { describe, expect, it } from "vitest";
import { completionExcerpt, matchesFeed, NoticeHistory, replyExcerpt, UNDO_MS } from "./noticeHistory";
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

  it.each([true, false])("prefers the live hook excerpt without writing it into the toast body (%s)", first => {
    const h = new NoticeHistory();
    const direct = { ...coding(), body: "可返回查看结果", reply: "**会话 A** 已完成" };
    expect(completionExcerpt(direct)).toBe("会话 A 已完成");
    const [a, b] = first ? [direct, toast()] : [toast(), direct];
    h.push(a);
    const merged = h.mergeCompletion(b)!;
    expect(merged.session).toBe("a");
    expect(completionExcerpt(merged)).toBe("会话 A 已完成");
    expect(merged.body).toBe("正文");
    h.retain(n => n.kind === "windows");
    expect(h.items[0].reply).toBeUndefined();
    expect(completionExcerpt(h.items[0])).toBe("正文");
  });

  it("uses the local answer when a paired system message has only a generic body", () => {
    const h = new NoticeHistory();
    const local = { ...coding(), body: "**修复了** [通知列表](C:/demo/project) 和历史。" };
    h.push(local);
    expect(h.mergeCompletion(toast())).toMatchObject({ title: "会话标题", body: "修复了 通知列表 和历史。" });
    h.retain(n => n.kind === "windows");
    expect(h.items).toEqual([toast()]);
    expect(replyExcerpt("可返回查看结果")).toBe("");
  });

  it("preserves consecutive answers even for the same session and time", () => {
    const h = new NoticeHistory();
    h.push({ ...coding(), body: "上一轮" });
    h.push({ ...coding(), body: "下一轮" });
    expect(h.items.map(item => item.body)).toEqual(["下一轮", "上一轮"]);
    expect(h.mergeCompletion(toast())).toBeUndefined();
  });

  it("drops the toast key and logo when a paired Windows source is disabled", () => {
    const h = new NoticeHistory();
    h.push({ ...toast(), toast: "1-100", icon: "data:image/png;base64,AA==" });
    h.mergeCompletion(coding());
    h.retain(n => n.kind === "coding");
    expect(h.items).toEqual([coding()]);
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
  it("preserves distinct Windows notification IDs with identical text", () => {
    const h = new NoticeHistory();
    h.push({...message("同一内容"),toast:"1-10"});
    expect(h.isDuplicate({...message("同一内容"),toast:"2-10"})).toBe(false);
    expect(h.isDuplicate({...message("同一内容"),toast:"1-10"})).toBe(true);
  });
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
