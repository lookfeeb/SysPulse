import { NetworkChart, SystemChart } from "./dashboard/charts";
import { useLiveStore } from "@/stores/liveStore";
import { Card, Typography } from "antd";
import { useTranslation } from "react-i18next";
import { CpuReading, DiskReading, GpuReading, MemoryReading, MetricCard, NetworkReading } from "./dashboard/cards";
import "./DashboardPage.css";

export default function DashboardPage() {
  const { t } = useTranslation();
  const ready = useLiveStore(s => s.current !== null);
  if (!ready) {
    return <Typography.Text type="secondary">{t("dashboard.noData")}</Typography.Text>;
  }

  return (
    <div>
      <div className="dashboard-metric-grid">
        <MetricCard title="CPU" reading={CpuReading} />
        <MetricCard title={t("dashboard.memory")} reading={MemoryReading} />
        <MetricCard title="显卡" reading={GpuReading} />
        <MetricCard title="网速" reading={NetworkReading} wide />
        <MetricCard title="硬盘" reading={DiskReading} wide />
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
