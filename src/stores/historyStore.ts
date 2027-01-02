import { create } from "zustand";
import type { DailyTraffic, HistoryQuery } from "@/bindings";
import { queryTrafficHistory } from "@/ipc";
import { errorMessage } from "@/utils/errorMessage";

interface HistoryState {
  automatic: boolean;
  query: HistoryQuery | null;
  pendingQuery: HistoryQuery | null;
  rows: DailyTraffic[];
  loading: boolean;
  refreshing: boolean;
  error: string | null;
  updatedAt: number | null;
  load: (query: HistoryQuery, silent?: boolean, automatic?: boolean) => Promise<boolean>;
  refresh: () => Promise<boolean>;
  pause: () => void;
}

let subscription: AbortController | undefined;

function replaceRow(rows: DailyTraffic[], row: DailyTraffic): DailyTraffic[] {
  const index = rows.findIndex((item) => item.date <= row.date);
  if (index < 0) return [...rows, row];
  const previous = rows[index];
  const sameDate = previous.date === row.date;
  if (sameDate && previous.bytesRecv === row.bytesRecv && previous.bytesSent === row.bytesSent) return rows;
  const next = rows.slice();
  next.splice(index, sameDate ? 1 : 0, row);
  return next;
}

export const useHistoryStore = create<HistoryState>((set, get) => ({
  query: null, pendingQuery: null, rows: [], loading: false, refreshing: false, error: null, updatedAt: null,
  automatic: true,
  load: async (query, silent = false, automatic = false) => {
    if (silent && (get().loading || get().refreshing)) return false;
    subscription?.abort();
    subscription = new AbortController();
    const { signal } = subscription;
    set({ automatic, pendingQuery: silent ? null : query, loading: !silent, refreshing: silent, error: silent ? get().error : null });
    // Channel messages can reach the WebView before the command result.
    // Only keep the last absolute value for each date during that interval.
    const early = new Map<string, DailyTraffic>();
    let ready = false;
    let pruned = false;
    try {
      const snapshot = await queryTrafficHistory(query, (change) => {
        if (signal.aborted) return;
        if (change.event === "Pruned") {
          if (ready) void get().refresh();
          else pruned = true;
        } else if (!ready) {
          early.set(change.row.date, change.row);
        } else {
          const current = get().rows;
          const rows = replaceRow(current, change.row);
          if (rows !== current) set({ rows, updatedAt: Date.now() });
        }
      }, signal);
      if (signal.aborted) return false;
      let rows = [...snapshot].sort((a, b) => b.date.localeCompare(a.date));
      for (const row of early.values()) rows = replaceRow(rows, row);
      early.clear();
      ready = true;
      set({ query, rows, updatedAt: Date.now(), error: null });
      return true;
    } catch (e: unknown) {
      if (!signal.aborted) set({ error: errorMessage(e) });
      return false;
    } finally {
      if (!signal.aborted) {
        set({ pendingQuery: null, loading: false, refreshing: false });
        if (pruned && ready) void get().refresh();
      }
    }
  },
  pause: () => {
    subscription?.abort();
    subscription = undefined;
    set({ loading: false, refreshing: false });
  },
  refresh: () => {
    const query = get().query;
    return query ? get().load(query, true, get().automatic) : Promise.resolve(false);
  },
}));

export function trafficTotals(rows: DailyTraffic[]) {
  const totals = rows.reduce((sum, row) => ({
    recv: sum.recv + row.bytesRecv,
    sent: sum.sent + row.bytesSent,
  }), { recv: 0, sent: 0 });
  return { ...totals, total: totals.recv + totals.sent };
}
