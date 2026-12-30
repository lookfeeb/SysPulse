import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ScanResult, CleanResult } from "@/bindings";

const api = vi.hoisted(() => ({ scanCleanup: vi.fn(), cleanCategories: vi.fn(), cancelCleanupScan: vi.fn(), cancelCleanup: vi.fn() }));
const events = vi.hoisted(() => new Map<string, (event: { payload: unknown }) => void>());
vi.mock("@/bindings", () => ({ commands: api }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async (name, callback) => {
  events.set(name, callback);
  return () => events.delete(name);
}) }));
import { useCleanupStore } from "./cleanupStore";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: Error) => void;
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}
const scan = (): ScanResult => ({ scanId: "scan-1", categories: [], totalSizeBytes: 1024,
  totalFileCount: 2, scannedAtMs: Date.now(),
  durationMs: 5, scannedPaths: 2, skippedPaths: 0, ignoredPaths: 0, hotspotCount: 0,
  scoutWorkers: 1, engineerWorkers: 1, scoutTasks: 1, engineerTasks: 1, projectRoots: [],
  warnings: [], complete: true, cancelled: false });
const args = { scanId: "scan-1", categoryIds: ["node-cache"], excludedPaths: [], confirmCaution: true, confirmAdvanced: true };

describe("cleanup application task lifetime", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useCleanupStore.setState(useCleanupStore.getInitialState());
  });

  it("stops during event setup without submitting either native task", async () => {
    const scanning = useCleanupStore.getState().startScan([]);
    await useCleanupStore.getState().cancelScan();
    await scanning;
    expect(api.scanCleanup).not.toHaveBeenCalled();
    expect(api.cancelCleanupScan).not.toHaveBeenCalled();
    useCleanupStore.setState({ scan: scan() });
    const cleaning = useCleanupStore.getState().clean(args);
    await useCleanupStore.getState().cancelScan();
    await cleaning;
    expect(api.cleanCategories).not.toHaveBeenCalled();
    expect(api.cancelCleanup).not.toHaveBeenCalled();
    expect(useCleanupStore.getState()).toMatchObject({ phase: "idle", consumed: false, cleanProgress: null });
  });

  it("retries when the worker has not yet received the start command", async () => {
    const request = deferred<ScanResult>();
    api.scanCleanup.mockReturnValueOnce(request.promise);
    api.cancelCleanupScan.mockResolvedValueOnce(false).mockResolvedValueOnce(true);
    const running = useCleanupStore.getState().startScan([]);
    await vi.waitFor(() => expect(api.scanCleanup).toHaveBeenCalledOnce());
    await useCleanupStore.getState().cancelScan();
    expect(api.cancelCleanupScan).toHaveBeenCalledTimes(2);
    request.resolve({ ...scan(), cancelled: true });
    await running;
  });

  it("warns about skipped paths and scan errors even when traversal finished", async () => {
    for (const patch of [{ skippedPaths: 1 }, { warnings: ["拒绝访问"] }]) {
      api.scanCleanup.mockResolvedValueOnce({ ...scan(), ...patch });
      await useCleanupStore.getState().startScan([]);
      expect(useCleanupStore.getState().notice?.type).toBe("warning");
    }
  });

  it("continues scanning without page subscribers and exposes progress/results on return", async () => {
    const request = deferred<ScanResult>();
    api.scanCleanup.mockReturnValue(request.promise);
    const leavePage = useCleanupStore.subscribe(() => {});
    const running = useCleanupStore.getState().startScan(["C:/projects"]);
    await vi.waitFor(() => expect(api.scanCleanup).toHaveBeenCalledOnce());
    leavePage();
    events.get("cleanup:scan-progress")!({ payload: { phase: "deep", scannedPaths: 42 } });
    expect(useCleanupStore.getState().phase).toBe("scanning");
    expect(useCleanupStore.getState().scanProgress?.scannedPaths).toBe(42);
    await useCleanupStore.getState().startScan([]);
    expect(api.scanCleanup).toHaveBeenCalledOnce();
    const result = scan();
    request.resolve(result);
    await running;
    expect(useCleanupStore.getState()).toMatchObject({ phase: "idle", scan: result });
    expect(api.cancelCleanupScan).not.toHaveBeenCalled();
  });

  it("cleans once across page changes without starting an expensive automatic scan", async () => {
    const request = deferred<CleanResult>();
    api.cleanCategories.mockReturnValue(request.promise);
    api.scanCleanup.mockRejectedValue(new Error("refresh failed"));
    useCleanupStore.setState({ scan: scan() });
    const running = useCleanupStore.getState().clean(args);
    await useCleanupStore.getState().clean(args);
    await vi.waitFor(() => expect(api.cleanCategories).toHaveBeenCalledOnce());
    const result: CleanResult = { freedBytes: 512, deletedFiles: 1, skippedFiles: 1, cancelled: false, paths: [], errors: [] };
    request.resolve(result);
    await running;
    expect(useCleanupStore.getState()).toMatchObject({ phase: "idle", lastCleanResult: result, consumed: true });
    expect(api.scanCleanup).not.toHaveBeenCalled();
    expect(api.cleanCategories).toHaveBeenCalledOnce();
  });

  it("cancels cleaning and preserves its partial report without rescanning", async () => {
    const request = deferred<any>();
    api.cleanCategories.mockReturnValue(request.promise);
    api.cancelCleanup.mockResolvedValue(true);
    useCleanupStore.setState({ scan: scan() });
    const running = useCleanupStore.getState().clean(args);
    await vi.waitFor(() => expect(api.cleanCategories).toHaveBeenCalledOnce());
    await useCleanupStore.getState().cancelScan();
    expect(api.cancelCleanup).toHaveBeenCalledOnce();
    request.resolve({ freedBytes: 512, deletedFiles: 1, skippedFiles: 1, cancelled: true, paths: [], errors: [] });
    await running;
    expect(useCleanupStore.getState()).toMatchObject({ phase: "idle", scan: null, consumed: true,
      lastCleanResult: { deletedFiles: 1, cancelled: true } });
    expect(api.scanCleanup).not.toHaveBeenCalled();
  });

  it("recovers cancellation controls on IPC failure instead of hanging", async () => {
    const request = deferred<ScanResult>();
    api.scanCleanup.mockReturnValue(request.promise);
    api.cancelCleanupScan.mockRejectedValue(new Error("cancel failed"));
    const running = useCleanupStore.getState().startScan([]);
    await vi.waitFor(() => expect(api.scanCleanup).toHaveBeenCalledOnce());
    await useCleanupStore.getState().cancelScan();
    expect(useCleanupStore.getState()).toMatchObject({ phase: "scanning", cancelRequested: false });
    request.resolve(scan());
    await running;
  });

  it("ignores a delayed cancellation failure from an earlier scan", async () => {
    const first = deferred<ScanResult>();
    const second = deferred<ScanResult>();
    const cancel = deferred<boolean>();
    api.scanCleanup.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
    api.cancelCleanupScan.mockReturnValue(cancel.promise);
    const firstRun = useCleanupStore.getState().startScan([]);
    await vi.waitFor(() => expect(api.scanCleanup).toHaveBeenCalledOnce());
    const cancelling = useCleanupStore.getState().cancelScan();
    first.resolve(scan());
    await firstRun;
    const secondRun = useCleanupStore.getState().startScan([]);
    cancel.reject(new Error("old cancellation failed"));
    await cancelling;
    expect(useCleanupStore.getState()).toMatchObject({ phase: "scanning", notice: null });
    second.resolve(scan());
    await secondRun;
  });

  it("clears pending progress on cleanup IPC failure and forbids snapshot reuse", async () => {
    api.cleanCategories.mockRejectedValue(new Error("cleanup failed"));
    useCleanupStore.setState({ scan: scan() });
    await useCleanupStore.getState().clean(args);
    expect(useCleanupStore.getState()).toMatchObject({ phase: "idle", consumed: true, cleanProgress: null, cleanError: "cleanup failed" });
    await useCleanupStore.getState().clean(args);
    expect(api.cleanCategories).toHaveBeenCalledOnce();
  });

  it("allows an old complete scan but still rejects wrong IDs, incomplete and cancelled results", async () => {
    const old = { ...scan(), scannedAtMs: Date.now() - 7 * 24 * 60 * 60 * 1000 };
    for (const invalid of [{ ...old, scanId: "other" }, { ...old, complete: false }, { ...old, cancelled: true }]) {
      useCleanupStore.setState({ scan: invalid });
      await useCleanupStore.getState().clean(args);
    }
    expect(api.cleanCategories).not.toHaveBeenCalled();
    api.cleanCategories.mockResolvedValue({ freedBytes: 512, deletedFiles: 1, skippedFiles: 0, cancelled: false, paths: [], errors: [] });
    api.scanCleanup.mockRejectedValue(new Error("refresh failed"));
    useCleanupStore.setState({ scan: old });
    await useCleanupStore.getState().clean(args);
    expect(api.cleanCategories).toHaveBeenCalledExactlyOnceWith(args);
    await useCleanupStore.getState().clean(args);
    expect(api.cleanCategories).toHaveBeenCalledOnce();
  });
});
