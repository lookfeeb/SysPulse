export const SENSOR_FRESH_MS = 5000;
export const SENSOR_DISPLAY_MS = 30000;

// The background disk cadence has the same 2 s scheduling allowance as the
// normal 3 s cadence. Never extend safety-critical sensor freshness.
export function storageFreshMs(interval?: number): number {
  return interval === 15000 ? 17000 : SENSOR_FRESH_MS;
}

export function sensorAge(reported: number | undefined, elapsed = 0): number {
  return reported == null ? Math.max(0, elapsed) : Number.isFinite(reported) && reported >= 0
    ? reported + Math.max(0, elapsed) : Infinity;
}

/** Keep a bounded last reading with a visible delay indication. Never use this
 * display grace period for fan-control decisions. Missing fields stay missing. */
export function visibleHardware<T extends {
  sampleAgeMs?: number; storageAgeMs?: number;
  cpu?: unknown; gpus?: unknown[]; memory?: unknown;
  motherboard?: { interfacesAgeMs?: number; interfaces?: unknown[]; temperaturesC?: unknown[]; voltagesV?: unknown[] } | null;
  fans?: unknown[]; disks?: unknown[];
}>(snapshot: T, elapsed = 0): T {
  const fastExpired = sensorAge(snapshot.sampleAgeMs, elapsed) > SENSOR_DISPLAY_MS;
  const board = snapshot.motherboard;
  const interfacesFresh = board?.interfaces != null && sensorAge(board.interfacesAgeMs, elapsed) <= 15000;
  const storageExpired = sensorAge(snapshot.storageAgeMs, elapsed) > SENSOR_DISPLAY_MS;
  const clearFast = fastExpired && (snapshot.cpu != null || snapshot.memory != null ||
    snapshot.fans?.length || snapshot.gpus?.length || (board && (!interfacesFresh ||
      board.temperaturesC?.length || board.voltagesV?.length)));
  if (!clearFast && !(storageExpired && snapshot.disks?.length) &&
      !(!interfacesFresh && board?.interfaces?.length)) return snapshot;
  const motherboard = board ? (fastExpired && !interfacesFresh ? null : {
    ...board,
    ...(fastExpired ? { temperaturesC: [], voltagesV: [] } : {}),
    ...(!interfacesFresh ? { interfaces: [] } : {}),
  }) : board;
  return {
    ...snapshot,
    motherboard,
    ...(fastExpired ? { cpu: null, gpus: [], memory: null, fans: [] } : {}),
    ...(storageExpired ? { disks: [] } : {}),
  };
}
