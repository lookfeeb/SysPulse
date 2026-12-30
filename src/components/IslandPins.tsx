import { App, Button, Checkbox } from "antd";
import { ArrowDownOutlined, ArrowUpOutlined, ReloadOutlined } from "@ant-design/icons";
import { useState } from "react";
import { commands, type IslandApp, type OverlayConfig, type TakeoverStatus } from "@/bindings";

type Props = {
  config: OverlayConfig;
  status?: TakeoverStatus;
  apps?: IslandApp[];
  disabled: boolean;
  refreshing: boolean;
  failed: boolean;
  onRefresh: () => void;
  onKeep: (id: string, keep: boolean) => void;
  onExpand: (open: boolean) => void;
};

function pinStatus(id: string, managed: boolean, keep: boolean, status?: TakeoverStatus) {
  if (id === "syspulse.exe") return ["own", "自身图标"];
  if (keep) return ["kept", "由 Windows 管理"];
  if (!managed) return ["normal", "未接管"];
  if (!status) return ["normal", "检查中"];
  if (status.hidden.includes(id)) return ["hidden", "已隐藏"];
  if (status.folded.includes(id)) return ["folded", "仅折叠到 ∧"];
  return ["unknown", "未确认隐藏"];
}

export function IslandPins({ config, status, apps, disabled, refreshing, failed, onRefresh, onKeep, onExpand }: Props) {
  const { message } = App.useApp();
  const [busy, setBusy] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const pins = config.trayPins;

  async function edit(id: string, target?: string) {
    if (busy || disabled) return;
    setBusy(true);
    try {
      // Config events carry the saved order, including concurrent island drops.
      const changed = target ? await commands.islandMovePin(id, target) : await commands.islandUnpinApp(id);
      if (!changed) message.warning("固定列表已变化，请核对后重试");
      else if (!target) message.success("已取消固定");
    } catch {
      message.error(target ? "排序保存失败，请重试" : "取消固定失败，请重试");
    } finally {
      setBusy(false);
    }
  }

  return (
    <details className="island-pins" onToggle={event => {
      const open = event.currentTarget.open;
      setExpanded(open);
      onExpand(open);
    }}>
      <summary>管理已固定应用</summary>
      {expanded && <>
        <div className="island-row">
          <span className="overlay-hint">勾选后保留原托盘入口，已折叠的图标仍在「∧」里。</span>
          <Button size="small" type="link" loading={refreshing} disabled={disabled || busy}
            icon={<ReloadOutlined aria-hidden />} onClick={onRefresh}>刷新状态</Button>
        </div>
        {failed && <div className="island-warning" role="status">未能读取托盘应用，请刷新重试。</div>}
        <ol aria-label="固定应用顺序" className="island-pin-list">
          {pins.map((id, index) => {
            const app = apps?.find(a => a.id === id);
            const name = app?.name || id.slice(0, -4);
            const keep = config.keepTrayIcons.includes(id);
            const [state, text] = pinStatus(id, config.foldTray, keep, status);
            const unavailable = apps && !app && id !== "syspulse.exe";
            return (
              <li key={id} data-pin-id={id}>
                <span className="island-pin-icon" aria-hidden>
                  {app?.icon ? <img alt="" draggable={false} src={app.icon} /> : name.slice(0, 1).toUpperCase()}
                </span>
                <span className="island-pin-info">
                  <strong title={id}>{name}</strong>
                  <span className="island-pin-status" data-state={state}>
                    {text}{unavailable && " · 未检测到应用"}
                  </span>
                </span>
                <div className="island-pin-buttons">
                  {id !== "syspulse.exe" && (
                    <Checkbox aria-label={"保留托盘 " + name} checked={keep} disabled={disabled || busy}
                      onChange={event => onKeep(id, event.target.checked)}>保留托盘</Checkbox>
                  )}
                  <Button type="text" size="small" icon={<ArrowUpOutlined aria-hidden />}
                    aria-label={"上移 " + name} title="上移" disabled={disabled || busy || index === 0}
                    onClick={() => void edit(id, pins[index - 1])} />
                  <Button type="text" size="small" icon={<ArrowDownOutlined aria-hidden />}
                    aria-label={"下移 " + name} title="下移" disabled={disabled || busy || index === pins.length - 1}
                    onClick={() => void edit(id, pins[index + 1])} />
                  <Button type="text" size="small" aria-label={"取消固定 " + name}
                    disabled={disabled || busy} onClick={() => void edit(id)}>取消固定</Button>
                </div>
              </li>
            );
          })}
        </ol>
      </>}
    </details>
  );
}
