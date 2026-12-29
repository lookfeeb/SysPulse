import { expect, it } from "vitest";
import { useLiveStore } from "./liveStore";
import { alignHistory, historyTimeline } from "@/routes/dashboard/historyTimeline";
import type { Snapshot } from "@/bindings";

it("retains a full minute of half-second samples and bounds the history by time", () => {
  for (let timestampMs = 0; timestampMs <= 120_000; timestampMs += 500) {
    useLiveStore.getState().push({timestampMs} as Snapshot);
  }
  const { history } = useLiveStore.getState();
  expect(history).toHaveLength(121);
  const timeline = historyTimeline(history);
  expect(timeline).toHaveLength(60);
  expect(alignHistory(history, timeline, 6000)).not.toContain(null);
});
