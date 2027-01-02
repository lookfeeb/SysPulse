type Timed = { timestampMs: number };

export function historyTimeline(...sources: readonly Timed[][]): number[] {
  const timestamps = sources.flatMap((source) => source.map((s) => s.timestampMs)).filter(Number.isFinite);
  if (!timestamps.length) return [];
  const end = Math.max(...timestamps);
  // Only the open second may move. Re-aligning every past second to the
  // newest arrival makes old peaks jump when the two collectors interleave.
  const boundary = Math.ceil(end / 1000) * 1000;
  const first = Math.min(...timestamps);
  const start = Math.max(boundary - 59_000, Math.ceil(first / 1000) * 1000);
  const timeline: number[] = [];
  if (first < start && first < end && first > boundary - 59_000) timeline.push(first);
  for (let at = start; at < end; at += 1000) timeline.push(at);
  timeline.push(end);
  return timeline;
}

/** Hold only a recent preceding sample; never pull a future value into a gap. */
export function alignHistory<T extends Timed>(samples: readonly T[], timeline: readonly number[], maxAgeMs: number): Array<T | null> {
  const sorted = [...samples].sort((a, b) => a.timestampMs - b.timestampMs);
  let index = -1;
  return timeline.map((at) => {
    while (index + 1 < sorted.length && sorted[index + 1].timestampMs <= at) index++;
    const sample = sorted[index];
    return sample && at - sample.timestampMs <= maxAgeMs ? sample : null;
  });
}
