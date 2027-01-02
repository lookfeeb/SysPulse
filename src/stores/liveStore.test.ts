import { expect, it } from "vitest";
import { useLiveStore } from "./liveStore";
import { historyPoints } from "@/routes/dashboard/historyTimeline";
import type { Snapshot } from "@/bindings";

it("rejects a missing timestamp without clearing the current readings or chart", () => {
  useLiveStore.getState().push({ timestampMs: 1000 } as Snapshot);
  const before = useLiveStore.getState();
  before.push({} as Snapshot);
  before.push({ timestampMs: NaN } as Snapshot);
  expect(useLiveStore.getState()).toBe(before);
});

it("retains a full minute of half-second samples and bounds the history by time", () => {
  for (let timestampMs = 0; timestampMs <= 120_000; timestampMs += 500) {
    useLiveStore.getState().push({timestampMs} as Snapshot);
  }
  const { history } = useLiveStore.getState();
  expect(history).toHaveLength(121);
  const points = historyPoints(history, 120_000, s => s.timestampMs);
  expect(points.map(p => p.value)).toEqual(history.map(s => s.timestampMs));
});
