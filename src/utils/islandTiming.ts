import type { OverlayConfig } from "@/bindings";

type Quiet = Pick<OverlayConfig, "quietIsland" | "quietUntil">;

export const quietOptions = [
  { minutes: 15, label: "15 分钟" },
  { minutes: 60, label: "1 小时" },
  { minutes: 120, label: "2 小时" },
];

export function timedQuiet(minutes: number, now = Date.now()): Quiet {
  return { quietIsland: false, quietUntil: Math.ceil(now / 1000) + minutes * 60 };
}

export function isQuiet(cfg: Quiet, now = Date.now()) {
  return cfg.quietIsland || cfg.quietUntil * 1000 > now;
}

export function quietEnd(seconds: number) {
  return new Date(seconds * 1000).toLocaleTimeString("zh-CN", {
    hour: "2-digit", minute: "2-digit", hourCycle: "h23",
  });
}

// A sleeping PC may resume after the deadline. Check the wall clock again
// on focus and visibility changes, without writing stale preferences back.
export function watchQuietEnd(seconds: number, onEnd: () => void) {
  let timer = 0;
  function stop() {
    window.clearTimeout(timer);
    window.removeEventListener("focus", check);
    document.removeEventListener("visibilitychange", check);
  }
  function check() {
    window.clearTimeout(timer);
    const left = seconds * 1000 - Date.now();
    if (left > 0) timer = window.setTimeout(check, Math.min(left, 60000));
    else {
      stop();
      onEnd();
    }
  }
  if (seconds) {
    window.addEventListener("focus", check);
    document.addEventListener("visibilitychange", check);
    check();
  }
  return stop;
}
