import { create } from "zustand";
import type { Snapshot } from "@/bindings";
import { subscribeStats, getRealtimeStats } from "@/ipc";
import { createEventBinder } from "@/utils/bindOnce";

const WINDOW_MS = 60_000;

interface LiveState {
  current: Snapshot | null;
  history: Snapshot[];
  push: (s: Snapshot) => void;
  prime: () => Promise<void>;
}

export const useLiveStore = create<LiveState>((set, get) => ({
  current: null,
  history: [],
  push: (s) => {
    if (!Number.isFinite(s.timestampMs)) return;
    const next = get().history.filter((v) =>
      v.timestampMs < s.timestampMs && s.timestampMs - v.timestampMs <= WINDOW_MS);
    next.push(s);
    set({ current: s, history: next });
  },
  prime: async () => {
    try {
      const last = await getRealtimeStats();
      if (last && (!get().current || last.timestampMs > get().current!.timestampMs)) get().push(last);
    } catch {
      /* ignore */
    }
  },
}));

export const bindLiveEvents = createEventBinder(() =>
  subscribeStats((s) => useLiveStore.getState().push(s)),
);
