import type { ComponentType } from "react";
import { Card, Tooltip } from "antd";
import { useTranslation } from "react-i18next";
import { useShallow } from "zustand/react/shallow";
import { useHwStore } from "@/stores/hwStore";
import { useLiveStore } from "@/stores/liveStore";
import { fmtBytes, fmtFreq, fmtSpeed, fmtTemp, maxValid, sumValid } from "@/utils/format";
import { firstText, joinLines } from "./helpers";

type ReadingProps = { details?: boolean };

// Sampling only updates the readout. The card, tooltip trigger and title stay
// outside the subscriptions, and a closed tooltip has no live subscribers.
export function MetricCard({ title, reading: Reading, wide }: {
  title: string;
  reading: ComponentType<ReadingProps>;
  wide?: boolean;
}) {
  return (
    <Tooltip title={<Reading details />} destroyOnHidden
      styles={{ root: { width: 220, fontVariantNumeric: "tabular-nums" } }}>
      <Card className={`dashboard-card dashboard-card--${wide ? "half" : "third"}`}>
        <div className="dashboard-metric-title">{title}</div>
        <Reading />
      </Card>
    </Tooltip>
  );
}

function percent(value?: number | null) {
  return value != null && Number.isFinite(value) ? `${value.toFixed(1)}%` : "--";
}

function PercentReading({ value, first, second }: { value: string; first: string; second: string }) {
  return <>
    <div className="dashboard-percent">{value}</div>
    <CardLines first={first} second={second} />
  </>;
}

export function CpuReading({ details }: ReadingProps) {
  const { t } = useTranslation();
  const { usage, model, cores } = useLiveStore(useShallow(({ current }) => ({
    usage: percent(current?.cpu.usagePercent), model: current?.cpu.model, cores: current?.cpu.physicalCores,
  })));
  const { temp, freq, name } = useHwStore(useShallow(({ current }) => ({
    temp: fmtTemp(current?.cpu?.packageTempC), freq: fmtFreq(current?.cpu?.frequencyMhz),
    name: model || current?.cpu?.name || "--",
  })));
  if (details) return joinLines([
    `CPU 占用：${usage}`, `CPU 温度：${temp}`, `CPU 频率：${freq}`, `型号：${name}`, `核心：${cores || "--"}`,
  ]);
  return <PercentReading value={usage} first={`温度 ${temp} · 频率 ${freq}`}
    second={cores ? `${name} · ${cores} ${t("dashboard.cores")}` : name} />;
}

export function MemoryReading({ details }: ReadingProps) {
  const { usage, used, total } = useLiveStore(useShallow(({ current }) => ({
    usage: percent(current?.memory.usedPercent),
    used: fmtBytes(current?.memory.usedBytes), total: fmtBytes(current?.memory.totalBytes),
  })));
  const frequency = useHwStore(s => fmtFreq(s.current?.memory?.frequencyMhz));
  if (details) return joinLines([`内存占用：${usage}`, `已用：${used}`, `总量：${total}`, `频率：${frequency}`]);
  return <PercentReading value={usage} first={`${used} / ${total}`} second={`频率 ${frequency}`} />;
}

export function GpuReading({ details }: ReadingProps) {
  const { usage, temp, memory, model } = useHwStore(useShallow(({ current }) => {
    const gpus = current?.gpus ?? [];
    const used = sumValid(gpus.map(gpu => gpu.memUsedMb));
    const total = sumValid(gpus.map(gpu => gpu.memTotalMb));
    return {
      usage: percent(maxValid(gpus.map(gpu => gpu.usagePercent))),
      temp: fmtTemp(maxValid(gpus.map(gpu => gpu.tempC))),
      memory: used != null && total != null ? `${used.toFixed(0)} / ${total.toFixed(0)} MB` : "--",
      model: firstText(gpus.map(gpu => gpu.name)),
    };
  }));
  const gpus = useHwStore(s => details ? s.current?.gpus : undefined);
  if (details) {
    const list = (gpus ?? []).map(gpu => gpu.name || `GPU ${gpu.index}`);
    return joinLines([`显卡占用：${usage}`, `显卡温度：${temp}`, `显存：${memory}`, `数量：${list.length}`, ...list]);
  }
  return <PercentReading value={usage} first={`温度 ${temp} · 显存 ${memory}`} second={model} />;
}

export function NetworkReading({ details }: ReadingProps) {
  const { down, up, totalDown, totalUp } = useLiveStore(useShallow(({ current }) => {
    const net = current?.network.total;
    return {
      down: fmtSpeed(net?.bytesRecvPerSec), up: fmtSpeed(net?.bytesSentPerSec),
      totalDown: fmtBytes(net?.bytesRecvTotal), totalUp: fmtBytes(net?.bytesSentTotal),
    };
  }));
  if (details) return joinLines([
    `下行速度：${down}`, `上行速度：${up}`, `下行累计：${totalDown}`, `上行累计：${totalUp}`,
  ]);
  return <>
    <div className="dashboard-speed-row">
      <SpeedValue label="↓" value={down} />
      <SpeedValue label="↑" value={up} />
    </div>
    <CardLines first={`下行累计 ${totalDown}`} second={`上行累计 ${totalUp}`} />
  </>;
}

export function DiskReading({ details }: ReadingProps) {
  const { read, write, temp, space, model } = useHwStore(useShallow(({ current }) => {
    const disks = current?.disks ?? [];
    const primary = disks.find(d => d.totalBytes > 0 && d.usedBytes != null && Number.isFinite(d.usedBytes));
    return {
      read: fmtSpeed(sumValid(disks.map(d => d.readBytesPerSec))),
      write: fmtSpeed(sumValid(disks.map(d => d.writeBytesPerSec))),
      temp: fmtTemp(maxValid(disks.map(d => d.tempC))),
      space: primary?.usedBytes != null
        ? `可用 ${fmtBytes(Math.max(0, primary.totalBytes - primary.usedBytes))} / ${fmtBytes(primary.totalBytes)}` : "--",
      model: firstText(disks.map(d => d.model)),
    };
  }));
  const disks = useHwStore(s => details ? s.current?.disks : undefined);
  if (details) {
    const list = (disks ?? []).map(d => `${d.model || `Disk ${d.index}`} · 温度 ${fmtTemp(d.tempC)} · 健康 ${d.health || "--"}`);
    return joinLines([`读取速度：${read}`, `写入速度：${write}`, `最高温度：${temp}`, `主盘空间：${space}`, `数量：${list.length}`, ...list]);
  }
  return <>
    <div className="dashboard-speed-row">
      <SpeedValue label="读" value={read} />
      <SpeedValue label="写" value={write} />
    </div>
    <CardLines first={`温度 ${temp} · ${space}`} second={model} />
  </>;
}

function SpeedValue({ label, value }: { label: string; value: string }) {
  return (
    <div className="dashboard-speed-value">
      <span className="dashboard-speed-label">{label}</span>
      <div className="dashboard-speed-number">{value}</div>
    </div>
  );
}

function CardLines({ first, second }: { first: string; second: string }) {
  return (
    <div className="dashboard-card-lines">
      <div>{first}</div>
      <div>{second}</div>
    </div>
  );
}
