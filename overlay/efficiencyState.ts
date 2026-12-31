import type { BandwidthProcess } from "@/bindings";

export class Threshold {
  active = false;
  private hits = 0;
  private last = 0;
  private limit = 0;
  private armed = true;

  configure(limit: number) {
    if (this.limit !== limit) {
      this.limit = limit;
      this.clear();
    }
  }

  clear() {
    this.active = false;
    this.armed = true;
    this.hits = this.last = 0;
  }

  expire(now: number) {
    if (now - this.last > 6500) this.clear();
  }

  sample(value: number | null | undefined, now: number) {
    this.expire(now);
    if (!this.limit || value == null || !Number.isFinite(value)) {
      this.clear();
      return false;
    }
    this.last = now;
    if (value < this.limit) {
      this.hits = 0;
      this.active = false;
      if (value <= this.limit - 2) this.armed = true;
      return false;
    }
    this.active = ++this.hits >= 3;
    if (!this.active || !this.armed) return false;
    this.armed = false;
    return true;
  }
}

export class Countdown {
  duration = 25 * 60000;
  private remaining = this.duration;
  private deadline = 0;
  get running() { return this.deadline !== 0; }
  started = false;
  get done() { return this.remaining === 0; }

  reset(minutes: number) {
    this.started = false;
    this.duration = this.remaining = minutes * 60000;
    this.deadline = 0;
  }

  start(now: number) {
    if (this.running) return;
    this.started = true;
    if (this.done) this.remaining = this.duration;
    this.deadline = now + this.remaining;
  }

  left(now: number) {
    return this.running ? Math.min(this.duration, Math.max(0, this.deadline - now)) : this.remaining;
  }

  pause(now: number) {
    this.remaining = this.left(now);
    this.deadline = 0;
  }

  finish(now: number) {
    if (!this.running || this.left(now) > 0) return false;
    this.pause(now);
    return true;
  }
}

export type Direction = "uploadBytesPerSec" | "downloadBytesPerSec";
export function leaders(rows: BandwidthProcess[], key: Direction) {
  return rows.filter(row => row[key] > 0).sort((a,b) => b[key] - a[key] || a.pid - b.pid).slice(0,5);
}

export function bandwidthFailure(error: unknown, attempts: number) {
  const { code, message } = (error ?? {}) as { code?: unknown; message?: unknown };
  if (typeof code !== "string" || !code.startsWith("ETW_") || typeof message !== "string") {
    return { message: "无法采集进程流量，请检查管理员权限和系统跟踪服务。", delay: 0 };
  }
  const transient = code === "ETW_RESOURCES" || code === "ETW_UNAVAILABLE";
  const delay = transient ? [5000, 15000, 30000][attempts] ?? 0 : 0;
  return { message: delay ? message + " " + delay / 1000 + " 秒后重试。" : message, delay };
}
