import type { Notice } from "./noticePreferences";

export const HISTORY_LIMIT = 100;
export const UNDO_MS = 5000;
const COMPLETION_WINDOW_MS = 5000;

export function codexCompletion(n: Notice) {
  return !!n.paired || (n.kind === "coding" && n.source === "Codex" && n.title === "本轮回复已完成");
}

export function replyExcerpt(body: string) {
  if (!body || body === "可返回查看结果") return "";
  // Plain text only. Never load a remote image or turn a local file link into an action.
  return body.replace(/!?\[([^\]\n]*)\]\([^)\n]*(?:\)|$)/g, "$1")
    .replace(/^#{1,6}\s+/gm, "").replace(/\*\*|`/g, "").trim() || body;
}

export function completionExcerpt(n: Notice) {
  return replyExcerpt(n.reply ?? "") || (n.paired ? n.body : replyExcerpt(n.body));
}

function completionKind(n: Notice) {
  if (n.paired || n.reminder) return;
  if (codexCompletion(n)) return "coding";
  if (n.kind === "windows" && /^(ChatGPT|Codex)$/i.test(n.source) && n.title.trim() && n.body.trim()) return "windows";
}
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

  isDuplicate(n: Notice) {
    return n.kind === "windows" && this.items.some(item => {
      const toast = item.paired?.windows ?? item;
      if (n.toast && toast.toast && n.toast !== toast.toast) return false;
      return toast.kind === "windows" && Math.abs(n.at - toast.at) < 2000 &&
        toast.source === n.source && toast.title === n.title && toast.body === n.body;
    });
  }

  // Windows normally supplies no session ID. Only pair a unique counterpart
  // and keep its object identity for unread, active, queued and undo references.
  mergeCompletion(n: Notice, canPair: (item: Notice) => boolean = () => true) {
    const kind = completionKind(n);
    if (!kind || !canPair(n)) return;
    const candidates = this.items.filter(item =>
      Math.abs(n.at - item.at) <= COMPLETION_WINDOW_MS &&
      completionKind(item) === (kind === "coding" ? "windows" : "coding") &&
      (!n.session || !item.session || n.session === item.session) && canPair(item));
    if (candidates.length !== 1) return;
    const item = candidates[0];
    const coding = kind === "coding" ? n : { ...item };
    const windows = kind === "windows" ? n : { ...item };
    Object.assign(item, coding, {
      at: item.at, title: windows.title, body: replyExcerpt(coding.body) || windows.body,
      session: coding.session, paired: { coding, windows },
    });
    return item;
  }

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
    const keep = (n: Notice) => {
      if (n.paired) {
        const { coding, windows } = n.paired;
        if (!allowed(coding) || !allowed(windows)) {
          const remaining = allowed(coding) ? coding : windows;
          Object.assign(n, remaining, {
            session: remaining.session, reply: remaining.reply, paired: undefined, toast: remaining.toast, icon: remaining.icon,
          });
        }
      }
      return allowed(n);
    };
    this.items = this.items.filter(keep);
    if (!this.before) return;
    this.before = this.before.filter(keep);
    if (!this.before.some(n => !this.items.includes(n))) this.forget();
  }
}
