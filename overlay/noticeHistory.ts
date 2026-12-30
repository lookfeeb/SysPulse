import type { Notice } from "./noticePreferences";

export const HISTORY_LIMIT = 100;
export const UNDO_MS = 5000;
export type Feed = "all" | "windows" | "coding";

export function matchesFeed(n: Notice, feed: Feed, group?: Notice) {
  if (group) return n.kind === group.kind && n.source === group.source;
  return feed === "all" || n.kind === feed;
}

// Preserve arrival order even if multiple messages share the same timestamp.
// Only one removal is reversible. A later removal replaces the previous one.
export class NoticeHistory {
  items: Notice[] = [];
  private before?: Notice[];
  private deadline = 0;

  push(n: Notice) {
    this.items.unshift(n);
    if (this.before) {
      this.before.unshift(n);
      if (this.before.length > HISTORY_LIMIT) {
        this.before.pop();
        if (!this.before.some(item => !this.items.includes(item))) this.forget();
      }
    }
    return this.items.length > HISTORY_LIMIT ? this.items.pop() : undefined;
  }

  clear(matches: (n: Notice) => boolean, now = Date.now()) {
    const kept = this.items.filter(n => !matches(n));
    if (kept.length === this.items.length) return;
    this.before = this.items;
    this.deadline = now + UNDO_MS;
    this.items = kept;
  }

  get canUndo() {
    return !!this.before;
  }

  undo(now = Date.now()) {
    if (this.before && now < this.deadline) this.items = this.before;
    this.forget();
  }

  forget() {
    this.before = undefined;
    this.deadline = 0;
  }

  retain(allowed: (n: Notice) => boolean) {
    this.items = this.items.filter(allowed);
    if (!this.before) return;
    this.before = this.before.filter(allowed);
    if (!this.before.some(n => !this.items.includes(n))) this.forget();
  }
}
