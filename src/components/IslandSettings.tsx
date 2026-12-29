import { App, Button, Switch } from "antd";
import {
  AppstoreOutlined, ExportOutlined, BellOutlined, CodeOutlined,
  PlayCircleOutlined, RollbackOutlined, ThunderboltOutlined,
} from "@ant-design/icons";
import { useEffect, useState } from "react";
import { commands, type OverlayConfig, type TakeoverStatus } from "@/bindings";

interface Props {
  config: OverlayConfig;
  save: (patch: Partial<OverlayConfig>) => Promise<void>;
  saving: boolean;
}

export function IslandSettings({ config, save, saving }: Props) {
  const { message } = App.useApp();
  const [checking, setChecking] = useState(false);
  const [access, setAccess] = useState<boolean>();
  const [status, setStatus] = useState<TakeoverStatus>();
  useEffect(() => {
    if (saving) return;
    let active = true;
    let timer: number | undefined;
    const check = async () => {
      const [result, allowed] = await Promise.all([
        commands.islandTakeoverStatus().catch(() => undefined),
        config.windowsNotifications
          ? commands.islandNotificationAccess(false).catch(() => false)
          : undefined,
      ]);
      if (!active) return;
      setStatus(result ?? { folded: [], hidden: [], banners: 0, hooks: [], warnings: ["无法读取接管状态"] });
      if (config.windowsNotifications) setAccess(allowed);
      if (config.windowsNotifications || config.codingHooks || (config.foldTray && config.trayPins.length)) {
        timer = window.setTimeout(check, 8000);
      }
    };
    setStatus(undefined);
    void check();
    return () => { active = false; window.clearTimeout(timer); };
  }, [config, saving]);

  const update = (patch: Partial<OverlayConfig>) =>
    save(patch).catch(() => message.error("灵动岛设置保存失败"));

  const toggleWindows = async (enabled: boolean) => {
    if (enabled) {
      setChecking(true);
      const allowed = await commands.islandNotificationAccess(true).catch(() => false);
      setChecking(false);
      setAccess(allowed);
      if (!allowed) return;
    } else setAccess(undefined);
    await update(enabled ? { windowsNotifications: true } : { windowsNotifications: false, manageBanners: false });
  };

  const settings = (notifications: boolean) =>
    void commands.islandSystemSettings(notifications).catch(() => message.error("打开系统设置失败"));

  const unconfirmed = config.trayPins.filter(id => id !== "syspulse.exe" && !status?.folded.includes(id));
  const foldedOnly = status?.folded.filter(id => !status.hidden?.includes(id)) ?? [];
  const locked = saving || checking;
  return (
    <section className="overlay-settings island-settings" aria-labelledby="island-title">
      <header className="overlay-heading">
        <h3 id="island-title"><ThunderboltOutlined />灵动岛</h3>
        <Button size="small" color="primary" variant="filled" icon={<PlayCircleOutlined />}
          onClick={() => void commands.islandPreview().catch(() => message.error("发送预览失败"))}>
          预览通知
        </Button>
      </header>
      <div className="island-group">
        <span className="island-symbol apps"><AppstoreOutlined /></span>
        <div className="island-row">
          <div className="island-label">
            <strong>托盘应用</strong>
            <span className="island-count" aria-label="已固定应用数量">{config.trayPins.length} / 12</span>
          </div>
          <Button type="link" size="small" onClick={() => settings(false)}>任务栏设置 <ExportOutlined /></Button>
        </div>
        <div className="overlay-hint">拖入后隐藏原图标，拖回托盘时恢复。部分应用只能折叠到「∧」。</div>
        {!config.foldTray && !!config.trayPins.length &&
          <div className="overlay-hint">再次拖入图标时，会重新尝试隐藏所有已固定的第三方图标。</div>}
        {config.foldTray && !!status?.hidden?.length &&
          <span className="island-result">已隐藏 {status.hidden.length} 个应用的托盘图标</span>}
        {config.foldTray && !!foldedOnly.length &&
          <div className="overlay-hint">仅设置为折叠到「∧」的应用有 {foldedOnly.join("、")}</div>}
        {config.foldTray && status && !!unconfirmed.length &&
          <div className="island-warning">未确认折叠的应用有 {unconfirmed.join("、")}</div>}
      </div>

      <div className="island-group">
        <span className="island-symbol notices"><BellOutlined /></span>
        <div className="island-row">
          <div className="island-label">
            <strong>同步 Windows 通知</strong>
            <Button type="link" size="small" onClick={() => settings(true)}>系统通知设置 <ExportOutlined /></Button>
          </div>
          <Switch aria-label="同步 Windows 通知" checked={config.windowsNotifications} disabled={locked}
            loading={checking} onChange={value => void toggleWindows(value)} />
        </div>
        <div className="overlay-hint">显示通知标题和正文，内存中只保留最近 100 条。</div>
        {access === false && <div className="island-warning">请检查 Windows 通知访问权限后重试。</div>}
        {config.windowsNotifications && (
          <div className="island-sub">
            <div className="island-row">
              <div className="island-label">
                <strong>接管通知横幅</strong>
                {config.manageBanners && status &&
                  <span className="island-result">{status.banners} 项已设置为不显示横幅</span>}
              </div>
              <Switch aria-label="接管通知横幅" checked={config.manageBanners}
                disabled={locked || (!config.manageBanners && !access)}
                onChange={manageBanners => void update({ manageBanners })} />
            </div>
            <div className="overlay-hint">尝试关闭所有进入通知中心的应用横幅。同步中断时恢复原设置。</div>
          </div>
        )}
      </div>

      <div className="island-group">
        <span className="island-symbol coding"><CodeOutlined /></span>
        <div className="island-row">
          <strong>编程完成提醒</strong>
          <Switch aria-label="编程完成提醒" checked={config.codingNotifications} disabled={locked}
            onChange={enabled => void update(enabled ? { codingNotifications: true } : { codingNotifications: false, codingHooks: false })} />
        </div>
        <div className="overlay-hint">从 Codex、Claude Code、Gemini CLI 和 Antigravity 的本地会话识别回复完成。</div>
        {config.codingNotifications && (
          <div className="island-sub">
            <div className="island-row">
              <div className="island-label">
                <strong>原生完成回调</strong>
                {config.codingHooks && status &&
                  <span className="island-result">{status.hooks.length ? "已配置 " + status.hooks.join("、") : "未配置回调"}</span>}
              </div>
              <Switch aria-label="原生完成回调" checked={config.codingHooks} disabled={locked}
                onChange={codingHooks => void update({ codingHooks })} />
            </div>
            <div className="overlay-hint">保留已有通知命令。Codex 若已有 notify，请在 /hooks 中审核 Stop 回调。部分客户端需重启。</div>
          </div>
        )}
      </div>
      {status?.warnings.map(warning => <div className="island-warning" key={warning}>{warning}</div>)}
      <footer className="island-footer">
        <span className="overlay-hint">切回任务栏或正常退出会恢复第三方设置，保留固定列表。</span>
        <Button size="small" type="text" icon={<RollbackOutlined />}
          disabled={locked || !(config.foldTray || config.manageBanners || config.codingHooks)}
          onClick={() => void update({ foldTray: false, manageBanners: false, codingHooks: false })}>
          关闭接管并恢复
        </Button>
      </footer>
    </section>
  );
}
