import { useEffect, useState } from "react";
import { Alert, App as AntdApp, Card, Space, Typography } from "antd";
import { useLiveStore } from "@/stores/liveStore";
import { useHwStore } from "@/stores/hwStore";
import { isAdmin, resetAllFanControls } from "@/ipc";
import SummaryCards from "@/components/HardwarePanels/SummaryCards";
import SensorList from "@/components/HardwarePanels/SensorList";

// Subscribe only the small diagnostic label to the faster system sampler.
function SystemPeriod() {
  const interval = useLiveStore(s => s.current?.network?.sampleIntervalMs);
  return interval != null && interval > 0 ? <span>CPU 占用和网速实测间隔 {interval} ms</span> : null;
}

function MissingDiagnostics() {
  const [delayed, setDelayed] = useState(false);
  useEffect(() => {
    // The first frame may have been produced before the page change.
    const timer = window.setTimeout(() => setDelayed(true), 5000);
    return () => window.clearTimeout(timer);
  }, []);
  return delayed ? (
    <Typography.Paragraph type="secondary" style={{ margin: "12px 0 0", fontSize: 12 }}>
      已收到硬件读数，暂未收到采集诊断。若刚更新程序，请完全退出后启动新版 Sysora。
    </Typography.Paragraph>
  ) : null;
}

export default function HardwarePage() {
  const { message } = AntdApp.useApp();
  const snap = useHwStore((s) => s.current);
  const health = snap?.health;
  const stale = useHwStore((s) => s.stale);
  const storageStale = useHwStore((s) => s.storageStale);
  const helperStatus = useHwStore((s) => s.helperStatus);
  const helperReason = useHwStore((s) => s.helperReason);
  const fanControl = useHwStore((s) => s.fanControl);
  const setFanControl = useHwStore((s) => s.setFanControl);
  const prime = useHwStore((s) => s.prime);

  const [admin, setAdmin] = useState(false);

  useEffect(() => {
    void prime();
    void isAdmin().then(setAdmin).catch(() => setAdmin(false));
  }, [prime]);

  async function resetAllFans() {
    try {
      const next = await resetAllFanControls();
      setFanControl(next);
      void message.success("已恢复全部风扇 BIOS 控制");
    } catch (e: unknown) {
      void message.error(e instanceof Error ? e.message : String(e));
    }
  }

  const fanControlDisabled = helperStatus !== "running" || stale;

  return (
    <Space vertical size={16} style={{ width: "100%" }}>
      {/* 状态提示 */}
      {helperStatus === "running" && (stale || storageStale) && (
        <Alert type="warning" showIcon title={stale ? "硬件采集延迟" : "磁盘采集延迟"} description="暂时显示最近一次读数，超过 30 秒显示未知；自动风扇控制不使用延迟读数。" />
      )}
      {helperStatus === "unavailable" && (
        <Alert
          type="error"
          showIcon
          title="硬件采集模块不可用"
          description={
            helperReason ||
            "硬件模块未能加载，请重新启动程序；若仍无法恢复，请修复安装。"
          }
          style={{ borderRadius: 8 }}
        />
      )}
      {helperStatus === "starting" && (
        <Alert type="info" showIcon title="硬件采集模块正在启动…" style={{ borderRadius: 8 }} />
      )}
      {fanControl.fuseHold && (
        <Alert
          type="error"
          showIcon
          title="风扇控制已熔断"
          description={fanControl.fuseReason || "已恢复 BIOS 控制，温度下降后可重新启用。"}
          action={
            <Typography.Link onClick={() => void resetAllFans()}>
              恢复 BIOS 控制
            </Typography.Link>
          }
          style={{ borderRadius: 8 }}
        />
      )}

      {/* 概览卡片 */}
      <Card
        size="small"
        title={
          <span style={{ fontWeight: 600, fontSize: 13, color: "#374151" }}>
            硬件概览
          </span>
        }
        style={{ borderRadius: 10 }}
        styles={{ body: { padding: "12px 16px" } }}
      >
        <SummaryCards snap={snap} />
        {snap?.cpu && snap.cpu.packageTempC == null && !stale && (
          <Typography.Paragraph type="secondary" style={{ margin: "12px 0 0", fontSize: 12 }}>
            未读取到 CPU 温度。{admin ? "请检查传感器与驱动支持情况。" : "部分设备需要管理员权限和受支持的驱动。"}
          </Typography.Paragraph>
        )}
        {helperStatus === "running" && snap && !health && !stale && <MissingDiagnostics />}
        {health && (
          <details style={{ marginTop: 12, fontSize: 12, fontVariantNumeric: "tabular-nums" }}>
            <summary style={{ cursor: "pointer" }}>
              采集诊断 · 传感器 {health.sensorMs.toFixed(1)} ms · 硬盘 {health.storageMs.toFixed(1)} ms
              {health.anomalies > 0 && <Typography.Text type="warning"> · 累计异常 {health.anomalies} 次</Typography.Text>}
            </summary>
            <Space wrap size={[18, 4]} style={{ marginTop: 8 }}>
              <SystemPeriod />
              <span>传感器周期 {health.sensorIntervalMs / 1000} 秒</span>
              <span>硬盘周期 {(snap.storageIntervalMs ?? 3000) / 1000} 秒</span>
              <span>接口耗时 {health.portsMs.toFixed(1)} ms</span>
              <span>快照读取 {health.bridgeMs.toFixed(2)} ms</span>
              <span>快照大小 {(health.frameBytes / 1024).toFixed(1)} KiB</span>
              <span>Sysora 进程 CPU {health.processCpu == null ? "—" : health.processCpu.toFixed(2) + "%"}</span>
              <span>进程工作集 {health.workingSet ? (health.workingSet / 1048576).toFixed(1) + " MiB" : "—"}</span>
            </Space>
          </details>
        )}
      </Card>

      {/* 传感器详情 */}
      <SensorList snap={snap} isAdmin={admin} fanControlDisabled={fanControlDisabled} />
    </Space>
  );
}
