using System.Diagnostics;

namespace Sysora.HwHelper;

// The low bits are shared with hw/policy.rs. Zero is the legacy ABI schedule.
public readonly record struct SamplingPlan(int Flags)
{
    public int SensorsMs => (Flags & 1) != 0 ? 2000 : 1000;
    public int StorageMs => (Flags & 2) != 0 ? 15000 : 3000;
    public int PortsMs => (Flags & 4) != 0 ? 12000 : 5000;
    public bool Refresh => (Flags & 8) != 0;
    public bool Diagnostics => (Flags & 16) != 0;
    public bool Compact => (Flags & 32) != 0;
    public bool DevicesChanged => (Flags & 64) != 0;
}

// A shorter period or an explicit refresh interrupts an idle wait. A slower
// period takes effect on the next tick without introducing a long gap.
public sealed class SampleClock(int initial) : IDisposable
{
    private int _interval = initial;
    private readonly AutoResetEvent _wake = new(false);
    public int Interval => Volatile.Read(ref _interval);
    public void Set(int ms, bool refresh)
    {
        if (Interlocked.Exchange(ref _interval, ms) > ms || refresh) _wake.Set();
    }
    public void Wake() => _wake.Set();
    public void Wait(long started) =>
        _wake.WaitOne(HardwareSampler.NextDelayMs(Stopwatch.GetElapsedTime(started), Interval));
    public void Dispose() => _wake.Dispose();
}

public sealed class SamplingMetrics
{
    private long _fast, _disk, _ports;
    private int _errors;
    public void SensorTime(bool storage, long start)
    {
        long ticks = Stopwatch.GetTimestamp() - start;
        if (storage) Interlocked.Exchange(ref _disk, ticks);
        else Interlocked.Exchange(ref _fast, ticks);
    }
    public void PortsTime(long start) => Interlocked.Exchange(ref _ports, Stopwatch.GetTimestamp() - start);
    public void Failed() => Interlocked.Increment(ref _errors);
    public void Write(BinaryWriter w, bool process)
    {
        w.Write(1000d * Interlocked.Read(ref _fast) / Stopwatch.Frequency);
        w.Write(1000d * Interlocked.Read(ref _disk) / Stopwatch.Frequency);
        w.Write(1000d * Interlocked.Read(ref _ports) / Stopwatch.Frequency);
        w.Write(Volatile.Read(ref _errors));
        long cpu = 0, memory = 0;
        if (process) {
            try {
                using var self = Process.GetCurrentProcess();
                cpu = self.TotalProcessorTime.Ticks;
                memory = self.WorkingSet64;
            } catch (Exception) { /* Diagnostics must never interrupt sensor delivery. */ }
        }
        w.Write(cpu);
        w.Write(memory);
    }
}
