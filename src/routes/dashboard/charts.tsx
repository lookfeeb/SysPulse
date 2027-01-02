import { useLiveStore } from "@/stores/liveStore";
import { useHwStore } from "@/stores/hwStore";
import { fmtSpeed, fmtTemp } from "@/utils/format";
import { useState } from "react";
import { historyPoints, readingAt, tracePath, WINDOW_MS, type ChartPoint } from "./historyTimeline";
type SparklineSeries = {
  key: string;
  label: string;
  color: string;
  points: ChartPoint[];
  maxGap: number;
  format: (value: number) => string;
  unit: "speed" | "percent" | "temp";
  axis: "left" | "right";
};

function niceTickMax(rawMax: number, unit: SparklineSeries["unit"]): number {
  if (unit === "percent") return 100;
  if (unit === "temp") {
    if (rawMax <= 50) return 50;
    if (rawMax <= 70) return 70;
    if (rawMax <= 90) return 90;
    return 100;
  }
  // Continuous 1/2/5 scale across byte units. Crossing 1 KB/s must not
  // compress the entire graph into a 100 KB/s range.
  const step = 10 ** Math.floor(Math.log10(Math.max(100, rawMax)));
  return step * (rawMax <= step ? 1 : rawMax <= 2 * step ? 2 : rawMax <= 5 * step ? 5 : 10);
}

export function NetworkChart() {
  const history = useLiveStore(s => s.history);
  const end = history.at(-1)?.timestampMs ?? 0;
  const networkSeries: SparklineSeries[] = [
    {
      key: "down",
      label: "下行",
      color: "#3388cc",
      unit: "speed",
      points: historyPoints(history, end, s => s.network.total.bytesRecvPerSec),
      maxGap: 6000,
      format: fmtSpeed,
      axis: "left",
    },
    {
      key: "up",
      label: "上行",
      color: "#ff8844",
      unit: "speed",
      points: historyPoints(history, end, s => s.network.total.bytesSentPerSec),
      maxGap: 6000,
      format: fmtSpeed,
      axis: "left",
    },
  ];
  return (
    <HistoryChart chartId="network" title="网络流量" subtitle="上下行使用同一速度刻度"
      series={networkSeries} end={end} />
  );
}

export function SystemChart() {
  const history = useLiveStore(s => s.history);
  const hwHistory = useHwStore(s => s.history);
  const end = Math.max(history.at(-1)?.timestampMs ?? 0, hwHistory.at(-1)?.timestampMs ?? 0);
  const systemSeries: SparklineSeries[] = [
    {
      key: "cpu-temp",
      label: "CPU 温度",
      color: "#d946ef",
      unit: "temp",
      points: historyPoints(hwHistory, end, s => s.cpuTempC),
      maxGap: 5000,
      format: fmtTemp,
      axis: "left",
    },
    {
      key: "gpu-temp",
      label: "GPU 温度",
      color: "#22c55e",
      unit: "temp",
      points: historyPoints(hwHistory, end, s => s.gpuTempC),
      maxGap: 5000,
      format: fmtTemp,
      axis: "left",
    },
    {
      key: "mem",
      label: "内存",
      color: "#64748b",
      unit: "percent",
      points: historyPoints(history, end, s => s.memory.usedPercent),
      maxGap: 6000,
      format: (value) => `${value.toFixed(0)}%`,
      axis: "right",
    },
  ];

  return (
    <HistoryChart chartId="system" title="系统状态" subtitle="左轴温度 · 右轴内存占用"
      series={systemSeries} end={end} />
  );
}

function HistoryChart({
  chartId,
  title,
  subtitle,
  series,
  end,
}: {
  chartId: string;
  title: string;
  subtitle: string;
  series: SparklineSeries[];
  end: number;
}) {
  const [hoverAge, setHoverAge] = useState<number | null>(null);
  const [hiddenSeries, setHiddenSeries] = useState<Set<string>>(() => new Set());
  const W = 720;
  const H = 210;
  const PAD_LEFT = 58;
  const PAD_BOTTOM = 26;
  const PAD_TOP = 12;
  const PAD_RIGHT = series.some((item) => item.axis === "right") ? 42 : 12;
  const CHART_W = W - PAD_LEFT - PAD_RIGHT;
  const CHART_H = H - PAD_TOP - PAD_BOTTOM;

  const availableSeries = series.filter(item => item.points.some(point => point.value != null));
  const visibleSeries = availableSeries.filter(item => !hiddenSeries.has(item.key));
  const hoverTime = hoverAge == null ? null : end - hoverAge;

  const toggleSeries = (key: string) => {
    setHiddenSeries((current) => {
      const next = new Set(current);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  };

  const axisMax = (axis: "left" | "right") => {
    const axisSeries = visibleSeries.filter((item) => item.axis === axis);
    const unit = axisSeries[0]?.unit ?? "percent";
    return niceTickMax(Math.max(1, ...axisSeries.flatMap(item => item.points.map(p => p.value ?? 0))), unit);
  };
  const leftMax = axisMax("left");
  const rightMax = axisMax("right");

  const toY = (value: number, seriesItem: SparklineSeries) => {
    const max = seriesItem.axis === "right" ? rightMax : leftMax;
    const ratio = Math.min(1, Math.max(0, value / max));
    return PAD_TOP + CHART_H - ratio * CHART_H;
  };

  const toX = (time: number) => PAD_LEFT + CHART_W * (1 - (end - time) / WINDOW_MS);

  const primarySeries = visibleSeries.find((item) => item.axis === "left");
  const secondarySeries = visibleSeries.find((item) => item.axis === "right");

  const yTicks = primarySeries
    ? (() => {
      const count = 4;
      return Array.from({ length: count + 1 }, (_, i) => {
        const v = (leftMax * i) / count;
        return { value: v, y: PAD_TOP + CHART_H - (i / count) * CHART_H };
      });
    })()
    : [];

  const yTicksRight = secondarySeries
    ? (() => {
      const count = 4;
      return Array.from({ length: count + 1 }, (_, i) => {
        const v = (rightMax * i) / count;
        return { value: v, y: PAD_TOP + CHART_H - (i / count) * CHART_H };
      });
    })()
    : [];

  // Use actual sample times, including variable collection intervals.
  const durationSeconds = WINDOW_MS / 1000;
  const xTickCount = 4;
  const xTicks = Array.from({ length: xTickCount + 1 }, (_, i) => {
    const secAgo = durationSeconds * (1 - i / xTickCount);
    const x = PAD_LEFT + (i / xTickCount) * CHART_W;
    const label = secAgo === 0 ? "最新" : `-${secAgo.toFixed(0)}s`;
    return { x, label };
  });

  const hover = hoverTime == null ? null : {
    lines: visibleSeries.flatMap(item => {
      const value = readingAt(item.points, hoverTime, item.maxGap);
      return value == null ? [] : [{ ...item, value }];
    }),
    x: toX(hoverTime),
  };

  const updateHover = (clientX: number, svg: SVGSVGElement) => {
    const rect = svg.getBoundingClientRect();
    const x = ((clientX - rect.left) / rect.width) * W;
    const chartX = x - PAD_LEFT;
    const fraction = Math.min(1, Math.max(0, chartX / CHART_W));
    setHoverAge(Math.round((1 - fraction) * WINDOW_MS));
  };

  return (
    <section className="dashboard-history-panel">
      <div className="dashboard-history-heading">
        <div><strong>{title}</strong><span>{subtitle}</span></div>
        <span className="dashboard-history-window">{durationSeconds.toFixed(0)} 秒</span>
      </div>
      <div className="dashboard-history-legend">
        {series.map((item) => {
          const hidden = hiddenSeries.has(item.key);
          const latest = readingAt(item.points, end, item.maxGap);
          return (
            <button
              type="button"
              key={item.key}
              disabled={!availableSeries.includes(item)}
              aria-pressed={!hidden}
              onClick={() => toggleSeries(item.key)}
              className={`dashboard-history-legend-item${hidden ? " is-hidden" : ""}`}
              title={!availableSeries.includes(item) ? "暂无采样" : hidden ? "点击显示" : "点击隐藏"}
            >
              <span className="dashboard-history-dot" style={{ background: item.color }} />
              <span>{item.label}</span>
              <b style={{ color: item.color }}>{latest == null ? "--" : item.format(latest)}</b>
            </button>
          );
        })}
      </div>

      <div className="dashboard-history-chart">
        {!visibleSeries.length && (
          <div className="dashboard-history-empty">{availableSeries.length ? "点击上方图例显示曲线" : "等待采样…"}</div>
        )}
        <svg viewBox={`0 0 ${W} ${H}`} onMouseMove={(event) => updateHover(event.clientX, event.currentTarget)} onMouseLeave={() => setHoverAge(null)}>
          <defs>
            <linearGradient id={`${chartId}-surface`} x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor="#f8fbff" />
              <stop offset="100%" stopColor="#f3f7fb" />
            </linearGradient>
          </defs>
          {/* 背景 */}
          <rect
            x={PAD_LEFT}
            y={PAD_TOP}
            width={CHART_W}
            height={CHART_H}
            fill={`url(#${chartId}-surface)`}
            rx={8}
          />

          {/* Y 轴网格线 + 左侧刻度（网速） */}
          {yTicks.map((tick, i) => (
            <g key={i}>
              <line
                x1={PAD_LEFT}
                x2={PAD_LEFT + CHART_W}
                y1={tick.y}
                y2={tick.y}
                stroke={i === 0 ? "rgba(15,23,42,0.12)" : "rgba(15,23,42,0.06)"}
                strokeWidth={i === 0 ? 1 : 0.8}
              />
              <text
                x={PAD_LEFT - 4}
                y={tick.y + 4}
                textAnchor="end"
                fontSize={9}
                fill="#94a3b8"
                fontFamily="system-ui, sans-serif"
              >
                {primarySeries
                  ? primarySeries.format(tick.value).replace(" ", "\u00A0")
                  : ""}
              </text>
            </g>
          ))}

          {/* 右侧 Y 轴刻度（温度/百分比） */}
          {yTicksRight.map((tick, i) => (
            <g key={`r${i}`}>
              <text
                x={PAD_LEFT + CHART_W + 4}
                y={tick.y + 4}
                textAnchor="start"
                fontSize={9}
                fill="#64748b"
                fontFamily="system-ui, sans-serif"
              >
                {secondarySeries
                  ? secondarySeries.format(tick.value).replace(" ", "\u00A0")
                  : ""}
              </text>
            </g>
          ))}

          {/* X 轴刻度 */}
          {xTicks.map((tick, i) => (
            <g key={i}>
              <line
                x1={tick.x}
                x2={tick.x}
                y1={PAD_TOP}
                y2={PAD_TOP + CHART_H + 4}
                stroke="rgba(15,23,42,0.08)"
                strokeWidth={0.8}
              />
              <text
                x={tick.x}
                y={PAD_TOP + CHART_H + 16}
                textAnchor="middle"
                fontSize={9}
                fill="#94a3b8"
                fontFamily="system-ui, sans-serif"
              >
                {tick.label}
              </text>
            </g>
          ))}

          {/* 数据曲线 */}
          {visibleSeries.map((item) => (
            <path
              key={item.key}
              transform={`translate(${toX(item.points.at(-1)!.timestampMs)} 0)`}
              d={tracePath(item.points, item.maxGap, CHART_W / WINDOW_MS, value => toY(value, item))}
              stroke={item.color}
              fill="none"
              strokeWidth={2.2}
              vectorEffect="non-scaling-stroke"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
          ))}

          {/* 悬停竖线 */}
          {!!hover?.lines.length && (
            <line
              x1={hover.x}
              x2={hover.x}
              y1={PAD_TOP}
              y2={PAD_TOP + CHART_H}
              stroke="rgba(15,23,42,0.3)"
              strokeDasharray="3 3"
              strokeWidth={1}
            />
          )}

          {/* 悬停点 */}
          {hover &&
            hover.lines.map((item) => {
              const value = item.value;
              return (
                <circle
                  key={item.key}
                  cx={hover.x}
                  cy={toY(value, item)}
                  r={3}
                  fill={item.color}
                  stroke="white"
                  strokeWidth={1.5}
                />
              );
            })}

          {/* 图表边框 */}
          <rect
            x={PAD_LEFT}
            y={PAD_TOP}
            width={CHART_W}
            height={CHART_H}
            fill="none"
            stroke="rgba(15,23,42,0.1)"
            strokeWidth={1}
            rx={4}
          />
        </svg>

        {!!hover?.lines.length && (
          <div className="dashboard-history-tooltip" style={{ left: `min(calc(${(hover.x / W) * 100}% + 10px), calc(100% - 178px))` }}>
            <strong>{!hoverAge ? "最新采样" : `${(hoverAge / 1000).toFixed(1)} 秒前`}</strong>
            {hover.lines.map((item) => (
              <div key={item.key}>
                <span><i style={{ background: item.color }} />{item.label}</span>
                <b style={{ color: item.color }}>{item.format(item.value)}</b>
              </div>
            ))}
          </div>
        )}
      </div>
    </section>
  );
}
