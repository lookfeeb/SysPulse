import { NetworkChart, SystemChart } from "./dashboard/charts";
import { useHwStore } from "@/stores/hwStore";
import { useLiveStore } from "@/stores/liveStore";
import { fmtBytes, fmtFreq, fmtTemp } from "@/utils/format";
import { Card, Typography } from "antd";
import { useTranslation } from "react-i18next";
import { DiskCard, GpuCard, MetricCard, NetworkCard } from './dashboard/cards';
import { useShallow } from "zustand/react/shallow";
import './DashboardPage.css';

function CpuReading() {
  const { t } = useTranslation();
  const cpu = useLiveStore(useShallow(({ current }) => current && ({
    usagePercent: current.cpu.usagePercent, model: current.cpu.model, physicalCores: current.cpu.physicalCores,
  })));
  const hwCpu = useHwStore(useShallow(({ current }) => ({
    packageTempC: current?.cpu?.packageTempC, frequencyMhz: current?.cpu?.frequencyMhz, name: current?.cpu?.name,
  })));
  if (!cpu) return null;
  return (
    <MetricCard
      title="CPU"
      value={cpu.usagePercent}
      precision={1}
      suffix="%"
      lines={[
        `温度 ${fmtTemp(hwCpu.packageTempC)} · 频率 ${fmtFreq(hwCpu.frequencyMhz)}`,
        `${cpu.model || hwCpu.name || "--"}${cpu.physicalCores ? ` · ${cpu.physicalCores} ${t("dashboard.cores")}` : ""
        }`,
      ]}
      details={[
        `CPU 占用：${cpu.usagePercent.toFixed(1)}%`,
        `CPU 温度：${fmtTemp(hwCpu.packageTempC)}`,
        `CPU 频率：${fmtFreq(hwCpu.frequencyMhz)}`,
        `型号：${cpu.model || hwCpu.name || "--"}`,
        `核心：${cpu.physicalCores || "--"}`,
      ]}
    />
  );
}

function MemoryReading() {
  const { t } = useTranslation();
  const mem = useLiveStore(useShallow(s => s.current?.memory));
  const frequency = useHwStore(s => s.current?.memory?.frequencyMhz);
  if (!mem) return null;
  return (
    <MetricCard
      title={t("dashboard.memory")}
      value={mem.usedPercent}
      precision={1}
      suffix="%"
      lines={[
        `${fmtBytes(mem.usedBytes)} / ${fmtBytes(mem.totalBytes)}`,
        frequency
          ? `频率 ${fmtFreq(frequency)}`
          : "频率 --",
      ]}
      details={[
        `内存占用：${mem.usedPercent.toFixed(1)}%`,
        `已用：${fmtBytes(mem.usedBytes)}`,
        `总量：${fmtBytes(mem.totalBytes)}`,
        `频率：${fmtFreq(frequency)}`,
      ]}
    />
  );
}

function NetworkReading() {
  const net = useLiveStore(s => s.current?.network.total);
  return net && <NetworkCard down={net.bytesRecvPerSec} up={net.bytesSentPerSec}
    totalDown={net.bytesRecvTotal} totalUp={net.bytesSentTotal} />;
}

function GpuReading() {
  const gpus = useHwStore(s => s.current?.gpus);
  return <GpuCard gpus={gpus ?? []} />;
}

function DiskReading() {
  const disks = useHwStore(s => s.current?.disks);
  return <DiskCard disks={disks ?? []} />;
}

export default function DashboardPage() {
  const { t } = useTranslation();
  const ready = useLiveStore(s => s.current !== null);
  if (!ready) {
    return <Typography.Text type="secondary">{t("dashboard.noData")}</Typography.Text>;
  }

  return (
    <div>
      <div className="dashboard-metric-grid">
        <CpuReading />
        <MemoryReading />
        <GpuReading />
        <NetworkReading />
        <DiskReading />
      </div>

      <Card
        className="dashboard-history-card"
        title={t("dashboard.live60s")}
        style={{ marginTop: 16, borderRadius: 12 }}
      >
        <div className="dashboard-history-grid">
          <NetworkChart />
          <SystemChart />
        </div>
      </Card>
    </div>
  );
}
