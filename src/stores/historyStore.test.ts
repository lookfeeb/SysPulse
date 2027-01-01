import { beforeEach, describe, expect, it, vi } from "vitest";
import type { DailyTraffic, HistoryQuery } from "@/bindings";
import * as api from "@/ipc";
import { trafficTotals, useHistoryStore } from "./historyStore";

const query: HistoryQuery = { from: "2026-10-01", to: "2026-11-06", granularity: "day", iface: null };
const rows: DailyTraffic[] = Array.from({ length: 15 }, (_, i) => ({
  date: `2026-10-${String(i + 1).padStart(2, "0")}`, iface: null, bytesRecv: 100, bytesSent: 50,
}));

describe("live history", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    useHistoryStore.setState(useHistoryStore.getInitialState());
  });

  it("replaces the previous date filter with all history and keeps it during refresh", async () => {
    const read = vi.spyOn(api, "queryTrafficHistory").mockResolvedValue(rows);
    await useHistoryStore.getState().load(query);
    const all = { ...query, from: null, to: null };
    await useHistoryStore.getState().load(all);
    await useHistoryStore.getState().refresh();
    expect(useHistoryStore.getState().query).toEqual(all);
    expect(read.mock.calls.at(-1)?.[0]).toEqual(all);
  });

  it("totals all records across pages and replaces live results without accumulating twice", async () => {
    vi.spyOn(api, "queryTrafficHistory").mockResolvedValueOnce(rows).mockResolvedValue([...rows, {
      date: "2026-11-06", iface: null, bytesRecv: 1000, bytesSent: 500,
    }]);
    await useHistoryStore.getState().load(query);
    expect(trafficTotals(useHistoryStore.getState().rows)).toEqual({ recv: 1500, sent: 750, total: 2250 });
    await useHistoryStore.getState().refresh();
    await useHistoryStore.getState().refresh();
    expect(useHistoryStore.getState().rows[0].date).toBe("2026-11-06");
    expect(trafficTotals(useHistoryStore.getState().rows)).toEqual({ recv: 2500, sent: 1250, total: 3750 });
  });

  it("does not let a slow refresh overwrite a newer monthly query", async () => {
    useHistoryStore.setState({ query, rows });
    let resolve!: (value: DailyTraffic[]) => void;
    const read = vi.spyOn(api, "queryTrafficHistory")
      .mockReturnValueOnce(new Promise((done) => { resolve = done; }))
      .mockResolvedValueOnce([{ ...rows[0], date: "2026-10", bytesRecv: 1500, bytesSent: 750 }]);
    const refresh = useHistoryStore.getState().refresh();
    expect(useHistoryStore.getState()).toMatchObject({ loading: false, refreshing: true, rows });
    await useHistoryStore.getState().refresh();
    expect(read).toHaveBeenCalledTimes(1);
    const monthly = { ...query, granularity: "month" as const };
    await useHistoryStore.getState().load(monthly);
    resolve(rows);
    await refresh;
    expect(useHistoryStore.getState()).toMatchObject({ query: monthly, loading: false, refreshing: false });
    expect(useHistoryStore.getState().rows.map((row) => row.date)).toEqual(["2026-10"]);
  });

  it("merges updates that beat the snapshot, then replaces only the changed date without reads", async () => {
    const next = { ...rows[0], date: "2026-11-01", bytesRecv: 80 };
    const read = vi.spyOn(api, "queryTrafficHistory").mockImplementation(async (_, notify) => {
      notify({ event: "Row", row: next });
      notify({ event: "Row", row: { ...next, bytesRecv: 90 } });
      return rows;
    });
    await useHistoryStore.getState().load(query);
    const notify = read.mock.calls[0][1];
    expect(useHistoryStore.getState().rows[0].bytesRecv).toBe(90);
    const before = useHistoryStore.getState().rows;
    notify({ event: "Row", row: { ...next, bytesRecv: 90 } });
    expect(useHistoryStore.getState().rows).toBe(before);
    notify({ event: "Row", row: { ...next, bytesRecv: 110 } });
    expect(useHistoryStore.getState().rows[1]).toBe(before[1]);
    expect(trafficTotals(useHistoryStore.getState().rows).recv).toBe(1610);
    expect(read).toHaveBeenCalledTimes(1);
  });

  it("ignores a late event after switching views or pausing and resyncs once on pruning", async () => {
    const read = vi.spyOn(api, "queryTrafficHistory").mockResolvedValue(rows);
    await useHistoryStore.getState().load(query);
    await useHistoryStore.getState().refresh();
    const [, old, signal] = read.mock.calls[0];
    expect(signal.aborted).toBe(true);
    old({ event: "Row", row: { ...rows[0], bytesRecv: 999 } });
    expect(trafficTotals(useHistoryStore.getState().rows).recv).toBe(1500);
    read.mockResolvedValueOnce([]);
    read.mock.calls[1][1]({ event: "Pruned" });
    await Promise.resolve();
    expect(useHistoryStore.getState().rows).toEqual([]);
    useHistoryStore.getState().pause();
    expect(read.mock.calls[2][2].aborted).toBe(true);
    read.mock.calls[2][1]({ event: "Row", row: rows[0] });
    expect(useHistoryStore.getState().rows).toEqual([]);
    expect(read).toHaveBeenCalledTimes(3);
  });

  it("retains the last successful query and totals after failures", async () => {
    vi.spyOn(api, "queryTrafficHistory").mockResolvedValueOnce(rows).mockRejectedValueOnce(new Error("offline")).mockResolvedValue([]);
    await useHistoryStore.getState().load(query);
    const updatedAt = useHistoryStore.getState().updatedAt;
    await useHistoryStore.getState().load({ ...query, from: "2026-11-01" });
    expect(useHistoryStore.getState()).toMatchObject({ query, error: "offline", updatedAt, loading: false });
    expect(trafficTotals(useHistoryStore.getState().rows).total).toBe(2250);
    await useHistoryStore.getState().refresh();
    expect(useHistoryStore.getState()).toMatchObject({ query, rows: [], error: null });
    expect(trafficTotals([]).total).toBe(0);
  });
});

it("exposes the requested month while remounting during a slow load", async () => {
  useHistoryStore.setState({query, rows});
  const month = {...query, granularity:"month" as const};
  vi.spyOn(api,"queryTrafficHistory").mockResolvedValue([]);
  const load = useHistoryStore.getState().load(month);
  expect(useHistoryStore.getState()).toMatchObject({pendingQuery:month, query});
  await load;
  expect(useHistoryStore.getState()).toMatchObject({pendingQuery:null, query:month});
});
