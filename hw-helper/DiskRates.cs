using System.Runtime.InteropServices;

namespace Sysora.HwHelper;

// One query owned by the storage thread. English paths also work on localized Windows.
internal sealed class DiskRates : IDisposable
{
    private nint _query, _read, _write;
    private const uint DoubleFormat = 0x200;
    private const uint MoreData = 0x800007D2;

    [StructLayout(LayoutKind.Sequential)]
    private struct Item
    {
        public nint Name;
        public uint Status;
        public double Value;
    }

    [DllImport("pdh.dll", ExactSpelling = true)]
    private static extern uint PdhOpenQueryW(nint source, nuint data, out nint query);
    [DllImport("pdh.dll", ExactSpelling = true, CharSet = CharSet.Unicode)]
    private static extern uint PdhAddEnglishCounterW(nint query, string path, nuint data, out nint counter);
    [DllImport("pdh.dll", ExactSpelling = true)]
    private static extern uint PdhCollectQueryData(nint query);
    [DllImport("pdh.dll", ExactSpelling = true)]
    private static extern uint PdhGetFormattedCounterArrayW(nint counter, uint format, ref uint size, out uint count, nint items);
    [DllImport("pdh.dll", ExactSpelling = true)]
    private static extern uint PdhCloseQuery(nint query);

    public void Fill(List<DiskHw> disks)
    {
        if (!disks.Any(d => d.ReadBytesPerSec == null || d.WriteBytesPerSec == null)) return;
        bool first = _query == 0;
        if (first) {
            if (PdhOpenQueryW(0, 0, out var query) != 0) return;
            _query = query;
            if (PdhAddEnglishCounterW(query, @"\PhysicalDisk(*)\Disk Read Bytes/sec", 0, out _read) != 0 ||
                PdhAddEnglishCounterW(query, @"\PhysicalDisk(*)\Disk Write Bytes/sec", 0, out _write) != 0) {
                Dispose();
                return;
            }
        }
        if (PdhCollectQueryData(_query) != 0) { Dispose(); return; }
        if (first) return; // Rate counters require two samples.
        Apply(_read, disks, true);
        Apply(_write, disks, false);
    }

    private static void Apply(nint counter, List<DiskHw> disks, bool read)
    {
        uint size = 0;
        if (PdhGetFormattedCounterArrayW(counter, DoubleFormat, ref size, out _, 0) != MoreData ||
            size == 0 || size > 1024 * 1024) return;
        int stride = Marshal.SizeOf<Item>();
        int capacity = (int)size;
        nint items = Marshal.AllocHGlobal(capacity);
        try {
            if (PdhGetFormattedCounterArrayW(counter, DoubleFormat, ref size, out uint count, items) != 0 ||
                count > capacity / stride) return;
            for (int i = 0; i < count; i++) {
                var item = Marshal.PtrToStructure<Item>(items + i * stride);
                if (item.Status > 1 || !double.IsFinite(item.Value) || item.Value < 0) continue;
                // Instances are "1 C: D:", "2" or "_Total". Never distribute the total.
                var name = Marshal.PtrToStringUni(item.Name);
                if (name == null || !int.TryParse(name.Split(' ', 2)[0], out int index)) continue;
                var disk = disks.Find(d => d.Index == index);
                if (disk == null) continue;
                if (read) disk.ReadBytesPerSec ??= item.Value;
                else disk.WriteBytesPerSec ??= item.Value;
            }
        } finally { Marshal.FreeHGlobal(items); }
    }

    public void Dispose()
    {
        if (_query != 0) PdhCloseQuery(_query);
        _query = 0;
    }
}
