import { create } from "zustand";
import { listen } from "@tauri-apps/api/event";
import { commands, type CleanArgs, type CleanResult, type ScanResult } from "@/bindings";
import { createEventBinder } from "@/utils/bindOnce";
import { errorMessage } from "@/utils/errorMessage";
import { fmtBytes } from "@/utils/format";

type CleanupProgress = {
  percent: number; processedItems: number; totalItems: number;
  currentCategory: string; currentPath: string | null;
  freedBytes: number; deletedFiles: number; done: boolean;
};
type CleanupScanProgress = {
  stage: string; phase: string; scannedPaths: number; skippedPaths: number;
  ignoredPaths: number; scoutTasks: number; engineerTasks: number;
  currentPath: string | null; done: boolean; cancelled: boolean;
};
type Notice = { id: number; type: "success" | "warning" | "error"; text: string };
type CleanupState = {
  taskId: number;
  preparing: boolean;
  cleanError: string | null;
  scan: ScanResult | null;
  phase: "idle" | "scanning" | "cleaning";
  consumed: boolean;
  cancelRequested: boolean;
  scanProgress: CleanupScanProgress | null;
  cleanProgress: CleanupProgress | null;
  lastCleanResult: CleanResult | null;
  notice: Notice | null;
  invalidate: () => void;
  startScan: (projectRoots: string[]) => Promise<void>;
  cancelScan: () => Promise<void>;
  clean: (args: CleanArgs) => Promise<void>;
};

let noticeId = 0;
let taskId = 0;
const notice = (type: Notice["type"], text: string): Notice => ({ id: ++noticeId, type, text });
const initialProgress = (): CleanupScanProgress => ({
  stage: "queen", phase: "准备扫描", scannedPaths: 0, skippedPaths: 0,
  ignoredPaths: 0, scoutTasks: 0, engineerTasks: 0, currentPath: null,
  done: false, cancelled: false,
});

// 任务属于应用，不属于路由；页面卸载只取消 React 订阅，不取消 IPC 或事件监听。
export const useCleanupStore = create<CleanupState>((set, get) => ({
  taskId: 0, preparing: false, cleanError: null, scan: null, phase: "idle", consumed: false, cancelRequested: false,
  scanProgress: null, cleanProgress: null, lastCleanResult: null, notice: null,
  invalidate() {
    if (get().phase !== "idle") return;
    set({ scan: null, consumed: false, scanProgress: null, cleanError: null });
  },
  async startScan(projectRoots) {
    if (get().phase !== "idle") return;
    set({ taskId: ++taskId, preparing: true, cleanError: null, phase: "scanning", scan: null, consumed: false, cancelRequested: false,
      scanProgress: initialProgress(), cleanProgress: null, notice: null });
    try {
      await bindCleanupEvents();
      if (get().cancelRequested) {
        set({ notice: notice("warning", "扫描已停止") });
        return;
      }
      set({ preparing: false });
      const scan = await commands.scanCleanup({ projectRoots: [...projectRoots] });
      set({ scan, notice: scan.cancelled
        ? notice("warning", "扫描已停止，当前结果仅供审核")
        : !scan.complete
          ? notice("warning", "扫描达到限制，当前结果仅供审核，请缩小扫描范围后重试")
          : scan.skippedPaths || scan.warnings.length
            ? notice("warning", "扫描完成，部分项目已跳过，请查看扫描提示")
            : notice("success", `扫描完成，发现 ${fmtBytes(scan.totalSizeBytes)}`) });
    } catch (error) {
      set({ notice: notice("error", `扫描失败：${errorMessage(error)}`) });
    } finally {
      set({ phase: "idle", preparing: false, cancelRequested: false });
    }
  },
  async cancelScan() {
    const phase = get().phase;
    if (!["scanning", "cleaning"].includes(phase) || get().cancelRequested) return;
    const cancelledTask = get().taskId;
    set({ cancelRequested: true });
    // No native task exists yet. The awaiting start will observe this flag.
    if (get().preparing) return;
    try {
      const stop = () => phase === "cleaning" ? commands.cancelCleanup() : commands.cancelCleanupScan();
      // Cancellation can overtake the start command before the worker acquires its guard.
      const active = () => get().taskId === cancelledTask && get().phase === phase;
      for (const delay of [0, 50, 100, 200, 400, 800]) {
        if (delay) await new Promise(resolve => setTimeout(resolve, delay));
        if (!active() || await stop()) return;
      }
      if (active()) set({ cancelRequested: false, notice: notice("warning", "未能停止当前任务，请重试") });
    } catch (error) {
      if (get().taskId === cancelledTask && get().phase === phase) {
        set({ cancelRequested: false, notice: notice("error", `停止${phase === "cleaning" ? "清理" : "扫描"}失败：${errorMessage(error)}`) });
      }
    }
  },
  async clean(args) {
    const current = get();
    if (current.phase !== "idle" || current.consumed || !current.scan?.complete
      || current.scan.cancelled || current.scan.scanId !== args.scanId) return;
    // 同步占用快照，快速双击、切页或重新挂载均不能重复提交删除。
    set({ taskId: ++taskId, preparing: true, cleanError: null, phase: "cleaning", consumed: true, lastCleanResult: null, notice: null,
      cleanProgress: { percent: 0, processedItems: 0, totalItems: 0,
        currentCategory: "正在校验扫描快照", currentPath: null, freedBytes: 0,
        deletedFiles: 0, done: false } });
    try {
      await bindCleanupEvents();
      if (get().cancelRequested) {
        set({ consumed: false, cleanProgress: null, notice: notice("warning", "清理已停止，未删除文件") });
        return;
      }
      set({ preparing: false });
      const result = await commands.cleanCategories(args);
      set({ lastCleanResult: result, scan: null,
        cleanProgress: { ...get().cleanProgress!, freedBytes: result.freedBytes,
          deletedFiles: result.deletedFiles, percent: result.cancelled ? get().cleanProgress!.percent : 100, done: true },
        notice: notice(result.skippedFiles || result.cancelled ? "warning" : "success",
          result.cancelled
            ? `清理已停止，已处理的结果已保留`
            : result.skippedFiles
            ? `已清理 ${fmtBytes(result.freedBytes)}，保留 ${result.skippedFiles.toLocaleString()} 个文件`
            : `已释放 ${fmtBytes(result.freedBytes)}，删除 ${result.deletedFiles.toLocaleString()} 个文件`) });
    } catch (error) {
      set({ cleanProgress: null, cleanError: errorMessage(error), notice: notice("error", `清理失败：${errorMessage(error)}`) });
    } finally {
      set({ phase: "idle", preparing: false, cancelRequested: false });
    }
  },
}));

const bindCleanupEvents = createEventBinder(async () => {
  const unlistenScan = await listen<CleanupScanProgress>("cleanup:scan-progress", ({ payload }) => {
    const state = useCleanupStore.getState();
    if (state.phase === "scanning") {
      useCleanupStore.setState({ scanProgress: payload });
    }
  });
  try {
    const unlistenClean = await listen<CleanupProgress>("cleanup:progress", ({ payload }) => {
      if (useCleanupStore.getState().phase === "cleaning") {
        useCleanupStore.setState({ cleanProgress: payload });
      }
    });
    return [unlistenScan, unlistenClean];
  } catch (error) {
    unlistenScan();
    throw error;
  }
});
