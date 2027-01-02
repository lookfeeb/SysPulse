type Timed = { timestampMs: number };
export type ChartPoint = Timed & { value: number | null };
export const WINDOW_MS = 60_000;

// Preserve actual sample times. Rounding to seconds discarded alternate
// half-second samples, including peaks that had just set the Y-axis scale.
export function historyPoints<T extends Timed>(samples: readonly T[], end: number,
  read: (sample: T) => number | null | undefined): ChartPoint[] {
  const points: ChartPoint[] = [];
  for (const sample of samples) {
    const time = sample.timestampMs;
    if (!Number.isFinite(time) || time < end - WINDOW_MS || time > end) continue;
    const value = read(sample);
    points.push({ timestampMs: time, value: value != null && Number.isFinite(value) ? value : null });
  }
  return points;
}

// Only the tooltip/legend may hold a recent preceding sample. A gap in the
// actual trace must stay empty, even if another collector is still running.
export function readingAt(points: readonly ChartPoint[], time: number, maxAgeMs: number) {
  for (let i = points.length - 1; i >= 0; i--) {
    const point = points[i];
    if (point.timestampMs <= time) return time - point.timestampMs <= maxAgeMs ? point.value : null;
  }
  return null;
}

export function tracePath(points: readonly ChartPoint[], maxGap: number, pixelsPerMs: number,
  toY: (value: number) => number) {
  const last = points.at(-1)?.timestampMs ?? 0;
  const parts: string[] = [];
  let previous = -Infinity;
  for (const { timestampMs, value } of points) {
    if (value == null) {
      previous = -Infinity;
      continue;
    }
    const connected = timestampMs - previous <= maxGap;
    const x = ((timestampMs - last) * pixelsPerMs).toFixed(1);
    const y = toY(value).toFixed(1);
    // A round zero-length segment keeps an isolated reading visible.
    parts.push((connected ? "L" : "M") + x + "," + y + (connected ? "" : "l0,0"));
    previous = timestampMs;
  }
  return parts.join(" ");
}
