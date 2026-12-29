import { App, Card, Space, Typography } from "antd";
import { HolderOutlined, EyeOutlined, CheckCircleFilled, LayoutOutlined } from "@ant-design/icons";
import { useState } from "react";
import { IslandSettings } from "@/components/IslandSettings";
import { OverlayOrderEditor } from "@/components/OverlayOrderEditor";
import { useConfigStore } from "@/stores/configStore";
import type { OverlayConfig, OverlayItem } from "@/bindings";
import {
  overlayItemOptions,
  toConfigItems,
  toDisplayItems,
} from "@/utils/overlayItems";

import "./OverlayPage.css";

const { Text } = Typography;

function PlacementPreview({ desktop }: { desktop: boolean }) {
  return (
    <svg aria-hidden="true" className="placement-preview" viewBox="0 0 76 50" fill="none">
      <rect x="1" y="1" width="74" height="48" rx="6" fill="#e6effa" stroke="#bbd0e6" />
      <path d="M2 34Q22 10 40 23T74 12V41H2Z" fill="#c6dcf6" />
      <path d="M2 40Q21 27 35 32T74 22V41H2Z" fill="#a4c8ef" />
      <path d="M2 40H74V43Q74 48 69 48H7Q2 48 2 43Z" fill="white" />
      {[26, 32, 38, 44].map(x => <rect key={x} x={x} y="42" width="4" height="4" rx="1" fill="#9fb6d2" />)}
      <g transform={desktop ? "translate(23 1)" : "translate(51 40) scale(.7 .8)"}>
        <rect width="30" height="10" rx={desktop ? 5 : 2} fill={desktop ? "#162d49" : "#237ace"} />
        <circle cx="6" cy="5" r="1.6" fill="#63ebcf" />
        <path d="M10 5h5m3 0h6" stroke="white" strokeWidth="1.6" strokeLinecap="round" />
      </g>
    </svg>
  );
}

export function OverlaySettingsCard() {
  const { message } = App.useApp();
  const [saving, setSaving] = useState(false);
  const config = useConfigStore((s) => s.config);
  const patch = useConfigStore((s) => s.patch);

  if (!config) return null;
  const ov = config.overlay;

  const apply = async (changes: Partial<OverlayConfig>) => {
    setSaving(true);
    try {
      await patch({ overlay: changes });
    } finally {
      setSaving(false);
    }
  };

  return (
    <Space vertical size={16} style={{ width: "100%" }}>
      <section className="overlay-settings placement" aria-labelledby="placement-title">
        <header className="overlay-heading">
          <h3 id="placement-title"><LayoutOutlined />悬浮窗位置</h3>
        </header>
        <div role="radiogroup" aria-label="悬浮窗模式" className="placement-options">
          {[false, true].map(desktop => {
            const title = desktop ? "桌面灵动岛" : "任务栏";
            return (
              <label key={title} className="placement-choice" title={title}>
                <input
                  type="radio" name="overlay-position" aria-label={title}
                  checked={ov.desktop === desktop} disabled={saving}
                  onChange={() => void apply({ desktop }).catch(() => message.error("悬浮窗模式保存失败"))}
                />
                <PlacementPreview desktop={desktop} />
                <span>
                  <strong>{title}</strong>
                  <span className="overlay-hint">{desktop ? "单击展开应用与通知" : "悬停查看实时监控"}</span>
                </span>
                <CheckCircleFilled className="placement-check" />
              </label>
            );
          })}
        </div>
        <div className="overlay-hint placement-tip">
          {ov.desktop
            ? "拖到顶部或左右两侧即可吸附并记住位置。双击打开设置，右键可切回任务栏。"
            : "磁贴贴合任务栏通知区域，双击打开设置。"}
        </div>
      </section>
      {ov.desktop && <IslandSettings config={ov} save={apply} saving={saving} />}
      {/* 显示项选择 */}
      <Card
        size="small"
        title={
          <Space>
            <EyeOutlined style={{ color: "#3388cc" }} />
            <span style={{ fontWeight: 600, fontSize: 13, color: "#374151" }}>
              显示项
            </span>
            <Text type="secondary" style={{ fontSize: 12, fontWeight: 400 }}>
              选择悬浮窗显示哪些指标
            </Text>
          </Space>
        }
        style={{ borderRadius: 10 }}
        styles={{ body: { padding: "14px 16px" } }}
      >
        <ItemsPicker
          selected={toDisplayItems(ov.items)}
          disabled={saving}
          onChange={(items) => void apply({ items: toConfigItems(items) }).catch((error: unknown) => {
            void message.error(error instanceof Error ? error.message : String(error));
          })}
        />
      </Card>

      {/* 显示顺序 */}
      <Card
        size="small"
        title={
          <Space>
            <HolderOutlined style={{ color: "#3388cc" }} />
            <span style={{ fontWeight: 600, fontSize: 13, color: "#374151" }}>
              显示顺序
            </span>
            <Text type="secondary" style={{ fontSize: 12, fontWeight: 400 }}>
              拖动调整悬浮窗中的排列顺序
            </Text>
          </Space>
        }
        style={{ borderRadius: 10 }}
        styles={{ body: { padding: "14px 16px" } }}
      >
        <OverlayOrderEditor
          value={toDisplayItems(ov.items)}
          disabled={saving}
          onCommit={(items) => apply({ items: toConfigItems(items) })}
        />
      </Card>

    </Space>
  );
}

/* ------------------------------------------------------------------ */
/* 显示项选择（用可点击的 chip，选中高亮）                              */
/* ------------------------------------------------------------------ */

function ItemsPicker({
  selected,
  disabled: saving,
  onChange,
}: {
  selected: OverlayItem[];
  disabled: boolean;
  onChange: (items: OverlayItem[]) => void;
}) {
  const MAX_ITEMS = 6;
  const selectedSet = new Set(selected);
  const atLimit = selected.length >= MAX_ITEMS;

  const toggle = (item: OverlayItem) => {
    if (selectedSet.has(item)) {
      onChange(selected.filter((i) => i !== item));
    } else if (!atLimit) {
      onChange([...selected, item]);
    }
  };

  return (
    <div>
      <div style={{ display: "flex", flexWrap: "wrap", gap: 8 }}>
        {overlayItemOptions.map((opt) => {
          const active = selectedSet.has(opt.value);
          const disabled = saving || (active ? selected.length === 1 : atLimit);
          return (
            <button
              key={opt.value}
              type="button"
              onClick={() => toggle(opt.value)}
              disabled={disabled}
              style={{
                border: `1px solid ${active ? "#3388cc" : "#e5e7eb"}`,
                background: active ? "#eff6ff" : disabled ? "#f9fafb" : "#ffffff",
                color: active ? "#1d4ed8" : disabled ? "#d1d5db" : "#6b7280",
                fontSize: 12,
                fontWeight: active ? 600 : 400,
                padding: "5px 12px",
                borderRadius: 20,
                cursor: disabled ? "not-allowed" : "pointer",
                transition: "all 120ms ease",
                userSelect: "none",
                lineHeight: 1.4,
                display: "inline-flex",
                alignItems: "center",
                gap: 6,
                opacity: disabled ? 0.5 : 1,
              }}
              onMouseEnter={(e) => {
                if (!active && !disabled) e.currentTarget.style.borderColor = "#93c5fd";
              }}
              onMouseLeave={(e) => {
                if (!active && !disabled) e.currentTarget.style.borderColor = "#e5e7eb";
              }}
            >
              <span
                style={{
                  width: 6,
                  height: 6,
                  borderRadius: "50%",
                  background: active ? "#3388cc" : "#d1d5db",
                  display: "inline-block",
                }}
              />
              {opt.label}
            </button>
          );
        })}
      </div>
      <div style={{ marginTop: 8, fontSize: 11, color: atLimit ? "#f97316" : "#9ca3af" }}>
        已选 {selected.length}/{MAX_ITEMS}
        {atLimit && " — 已达上限，取消已选项后才能添加新的"}
      </div>
    </div>
  );
}
