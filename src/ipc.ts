import { Channel } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { commands } from "@/bindings";
import type {
  AppConfig,
  AppInfo,
  DailyTraffic,
  FanControlStatus,
  FanCurvePoint,
  HelperStatus,
  HelperStatusEvent,
  HistoryChange,
  HistoryQuery,
  HwSnapshot,
  JsonValue,
  Snapshot,
} from "@/bindings";

export class IpcError extends Error {
  code: string;

  constructor(code: string, message: string) {
    super(message);
    this.code = code;
    this.name = "IpcError";
  }
}

async function call<T>(promise: Promise<T>): Promise<T> {
  try {
    return await promise;
  } catch (e: unknown) {
    if (e && typeof e === "object" && "code" in e && "message" in e) {
      const err = e as { code: string; message: string };
      throw new IpcError(err.code, err.message);
    }
    throw e instanceof Error ? e : new IpcError("UNKNOWN", String(e));
  }
}

export const getConfig = () => call(commands.getConfig());

export type ConfigPatch = Partial<Omit<AppConfig, "general" | "overlay">> & {
  general?: Partial<AppConfig["general"]>;
  overlay?: Partial<AppConfig["overlay"]>;
};
export const setConfig = (patch: ConfigPatch) =>
  call(commands.setConfig({ patch: patch as unknown as JsonValue }));

export const resetConfig = () => call(commands.resetConfig());

export const getRealtimeStats = () => call(commands.getRealtimeStats());

export function subscribeStats(
  handler: (s: Snapshot) => void,
): Promise<UnlistenFn> {
  return getCurrentWindow().listen<Snapshot>("stats:update", (e) => handler(e.payload));
}

// The writer owns one live view. Serialize registrations so a late IPC request
// cannot replace a newer filter, and skip requests cancelled before dispatch.
let historyReady = Promise.resolve();
export function queryTrafficHistory(
  query: HistoryQuery,
  onChange: (change: HistoryChange) => void,
  signal: AbortSignal,
) {
  const snapshot = historyReady.then(async () => {
    signal.throwIfAborted();
    // Multiple interfaces can update the same date in a single sample.
    const pending = new Map<string, DailyTraffic>();
    let frame: number | undefined;
    const cancelFrame = () => {
      if (frame !== undefined) cancelAnimationFrame(frame);
      frame = undefined;
      pending.clear();
    };
    const channel = new Channel<HistoryChange>((change) => {
      if (signal.aborted) return;
      if (change.event === "Pruned") {
        cancelFrame();
        onChange(change);
        return;
      }
      pending.set(change.row.date, change.row);
      frame ??= requestAnimationFrame(() => {
        frame = undefined;
        if (!signal.aborted) {
          for (const row of pending.values()) onChange({ event: "Row", row });
        }
        pending.clear();
      });
    });
    const rows = await call(commands.queryTrafficHistory(query, channel));
    const stop = () => {
      cancelFrame();
      void call(commands.unwatchTrafficHistory(channel.id)).catch((error) => {
        console.warn("流量历史取消订阅失败", error);
      });
    };
    if (signal.aborted) stop();
    else signal.addEventListener("abort", stop, { once: true });
    return rows;
  });
  historyReady = snapshot.then(() => undefined, () => undefined);
  return snapshot;
}

export const exportTrafficCsv = (query: HistoryQuery, path: string) =>
  call(commands.exportTrafficCsv({ query, path }));

export const getAppInfo = () => call(commands.getAppInfo());

export const openPath = async (path: string) => {
  await call(commands.openPath({ path }));
};

export const quitApp = async () => {
  await call(commands.quitApp());
};

export const getHwSnapshot = () => call(commands.getHwSnapshot());

export const getHelperStatus = () => call(commands.getHelperStatus());

export const isAdmin = () => call(commands.isAdmin());

export const getFanControlState = () => call(commands.getFanControlState());

export const setFanManual = (fanId: string, pwm: number) =>
  call(commands.setFanManual({ fanId, pwm }));

export const setFanCurve = (fanId: string, curve: FanCurvePoint[]) =>
  call(commands.setFanCurve({ fanId, curve }));

export const resetFanControl = (fanId: string) =>
  call(commands.resetFanControl({ fanId }));

export const resetAllFanControls = () => call(commands.resetAllFanControls());

export function subscribeHwUpdate(
  handler: (s: HwSnapshot) => void,
): Promise<UnlistenFn> {
  return getCurrentWindow().listen<HwSnapshot>("hw:update", (e) => handler(e.payload));
}

export function subscribeHelperStatus(
  handler: (s: HelperStatusEvent) => void,
): Promise<UnlistenFn> {
  return listen<HelperStatusEvent>("hw:helper-status", (e) => handler(e.payload));
}

export function subscribeFanControl(
  handler: (s: FanControlStatus) => void,
): Promise<UnlistenFn> {
  return listen<FanControlStatus>("fan-control:changed", (e) => handler(e.payload));
}

export type {
  AppConfig,
  AppInfo,
  DailyTraffic,
  FanControlStatus,
  FanCurvePoint,
  HelperStatus,
  HelperStatusEvent,
  HistoryQuery,
  HwSnapshot,
  JsonValue,
  Snapshot,
};
