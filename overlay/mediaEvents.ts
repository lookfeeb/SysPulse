import { listen } from "@tauri-apps/api/event";

const observers = new Set<(artwork: boolean) => void>();
let listening = false;
let starting = false;

// One listener per overlay window, shared by the strip and player views.
export function onMediaChange(observer: (artwork: boolean) => void) {
  observers.add(observer);
  if (!starting && !listening) {
    starting = true;
    void listen<boolean>("island:media-changed", ({payload}) => {
      for (const notify of observers) notify(payload);
    }).then(() => { listening = true; }, () => { listening = false; })
      .finally(() => { starting = false; });
  }
  return () => observers.delete(observer);
}

export function mediaDelay(subscribed: boolean, fallback: number, eco = false) {
  return subscribed && listening ? (eco ? 45000 : 25000) : fallback * (eco ? 2 : 1);
}
