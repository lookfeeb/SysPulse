using System.Diagnostics;
using LibreHardwareMonitor.Hardware;

namespace Sysora.HwHelper;

/// Immutable publications: reading a snapshot never waits for a device query.
public sealed class SnapshotMailbox
{
    private sealed record Publication(HwSnapshot Snapshot, long Started);
    private Publication? _latest;

    public void Publish(HwSnapshot snapshot, long started) =>
        Interlocked.Exchange(ref _latest, new Publication(snapshot, started));

    public (HwSnapshot? Snapshot, long AgeMs) Read()
    {
        var publication = Volatile.Read(ref _latest);
        return publication is null ? (null, long.MaxValue)
            : (publication.Snapshot, (long)Stopwatch.GetElapsedTime(publication.Started).TotalMilliseconds);
    }
}

public sealed class HardwareSampler : IDisposable
{
    private readonly SnapshotMailbox _fast = new();
    private readonly SnapshotMailbox _storage = new();
    private volatile bool _stop;
    private readonly SampleClock _sensorClock = new(1000), _diskClock = new(3000);
    private int _refreshDisks;
    private readonly bool _windowsRates;
    private readonly Func<IHardware[]>? _diskInventory;
    public readonly SamplingMetrics Metrics = new();
    public void Configure(SamplingPlan plan)
    {
        if (plan.DevicesChanged || plan.Refresh) Interlocked.Exchange(ref _refreshDisks, 1);
        _sensorClock.Set(plan.SensorsMs, plan.Refresh);
        _diskClock.Set(plan.StorageMs, plan.Refresh || plan.DevicesChanged);
    }
    private readonly Thread _fastThread;
    private readonly Thread _storageThread;
    private readonly object _disposeGate = new();
    private bool _disposed;

    public HardwareSampler(ComputerHost host, Func<WmiCache> metadata)
        : this(host.Inner.Hardware.ToArray(), host, metadata, NativeMemory.Read,
            () => host.Inner.Hardware.Where(h => h.HardwareType == HardwareType.Storage).ToArray(), windowsRates: true) { }

    // The same collector path can run against synthetic devices without
    // opening drivers, allowing blocking I/O and shutdown to be verified.
    public HardwareSampler(IHardware[] roots, object sensorGate, Func<WmiCache> metadata,
        Func<WmiCache, MemoryHw?>? memoryReader = null, Func<IHardware[]>? diskInventory = null, bool windowsRates = false)
    {
        _diskInventory = diskInventory;
        _windowsRates = windowsRates;
        // One LHM lifetime, disjoint device trees. Storage I/O never takes the
        // sensor/control gate and cannot delay the CPU/fan publication.
        var sensors = roots.Where(h => h.HardwareType != HardwareType.Storage).ToArray();
        var disks = roots.Where(h => h.HardwareType == HardwareType.Storage).ToArray();
        _fastThread = new Thread(() => Collect(sensorGate, sensors, metadata, _fast, _sensorClock, memoryReader)) { IsBackground = true, Name = "sensors" };
        _storageThread = new Thread(() => Collect(new object(), disks, metadata, _storage, _diskClock, null)) { IsBackground = true, Name = "storage-sensors" };
        _fastThread.Start();
        _storageThread.Start();
    }

    public void MetadataReady()
    {
        lock (_disposeGate) {
            if (!_disposed) _diskClock.Wake();
        }
    }

    private void Collect(object gate, IHardware[] devices, Func<WmiCache> metadata, SnapshotMailbox mailbox,
        SampleClock clock, Func<WmiCache, MemoryHw?>? memoryReader)
    {
        using var rates = _windowsRates && clock == _diskClock ? new DiskRates() : null;
        WmiCache? previousMetadata = null;
        while (!_stop) {
            var started = Stopwatch.GetTimestamp();
            try {
                if (clock == _diskClock && _diskInventory != null &&
                    Interlocked.Exchange(ref _refreshDisks, 0) != 0) {
                    // Run only on the disk thread; never enumerate on an ABI/fan write.
                    try { devices = _diskInventory(); }
                    catch {
                        Interlocked.Exchange(ref _refreshDisks, 1);
                        throw;
                    }
                }
                HwSnapshot snapshot;
                var wmi = metadata();
                IReadOnlyList<IHardware> refreshed;
                lock (gate) {
                    refreshed = ComputerHost.Refresh(devices, Metrics);
                    snapshot = SnapshotBuilder.Build(refreshed, wmi);
                }
                if (memoryReader != null) snapshot.Memory = memoryReader(wmi);
                // Keep the age of the last publication while all disks are in backoff.
                if (clock != _diskClock || devices.Length == 0 || refreshed.Count != 0) {
                    if (clock == _diskClock) SnapshotBuilder.AddWindowsDisks(snapshot.Disks, wmi);
                    if (rates != null) {
                        if (previousMetadata != wmi) rates.Dispose(); // Device numbers may have been reused.
                        previousMetadata = wmi;
                        try { rates.Fill(snapshot.Disks); }
                        catch (Exception) { Metrics.Failed(); rates.Dispose(); }
                    }
                    mailbox.Publish(snapshot, started);
                }
                Metrics.SensorTime(clock == _diskClock, started);
                var elapsed = Stopwatch.GetElapsedTime(started).TotalMilliseconds;
                if (elapsed > 2000) Console.Error.WriteLine($"[Sysora.HwHelper] {Thread.CurrentThread.Name} collection took {elapsed:F0} ms");
            } catch (Exception ex) { Metrics.Failed(); Console.Error.WriteLine($"[Sysora.HwHelper] collector failed: {ex}"); }
            clock.Wait(started);
        }
    }

    public HwSnapshot Read()
    {
        var (fast, age) = _fast.Read();
        var (storage, storageAge) = _storage.Read();
        return new HwSnapshot(fast, age, storage, storageAge);
    }

    // Include collection time in the period. Skip missed ticks instead of
    // running catch-up bursts or busy-looping when a driver overruns.
    public static int NextDelayMs(TimeSpan elapsed, int intervalMs)
    {
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(intervalMs);
        var remainder = Math.Max(0, elapsed.TotalMilliseconds) % intervalMs;
        return Math.Max(1, (int)Math.Ceiling(intervalMs - remainder));
    }

    public void Dispose()
    {
        lock (_disposeGate) {
            if (_disposed) return;
            _stop = true; _sensorClock.Wake(); _diskClock.Wake();
            // Driver calls cannot be safely aborted; the parent owns the
            // deadline. Never close LHM while a worker still uses a device.
            _fastThread.Join();
            _storageThread.Join();
            _sensorClock.Dispose(); _diskClock.Dispose();
            _disposed = true;
        }
    }
}
