import { App, Button, Segmented, Switch } from "antd";
import { isQuiet, quietEnd, quietOptions, timedQuiet, watchQuietEnd } from "@/utils/islandTiming";
import {
  AppstoreFilled, ExportOutlined, BellFilled, CodeOutlined, MoonFilled,
  PlayCircleFilled, RollbackOutlined, CheckCircleFilled, InfoCircleOutlined, SafetyOutlined,
} from "@ant-design/icons";
import { useEffect, useState, type ReactNode } from "react";
import { commands, type IslandApp, type OverlayConfig, type TakeoverStatus } from "@/bindings";
import { IslandPins } from "./IslandPins";

const MAX_PINS = 12;

interface Props {
  config: OverlayConfig;
  save: (patch: Partial<OverlayConfig>) => Promise<void>;
  saving: boolean;
}

function DetailSwitch({ label, hint, result, checked, disabled, onChange }: {
  label: string;
  hint: string;
  result?: ReactNode;
  checked: boolean;
  disabled: boolean;
  onChange: (value: boolean) => void;
}) {
  const [expanded, setExpanded] = useState(false);
  return (
    <div className="island-detail">
      <div className="island-row">
        <div className="island-label">
          <button type="button" className="island-help" aria-expanded={expanded}
            aria-label={label + "说明"} onClick={() => setExpanded(!expanded)}>
            {label}<InfoCircleOutlined aria-hidden />
          </button>
          {checked && result}
        </div>
        <Switch aria-label={label} checked={checked} disabled={disabled} onChange={onChange} />
      </div>
      {expanded && <div className="overlay-hint">{hint}</div>}
    </div>
  );
}

function ResultText({ children }: { children: ReactNode }) {
  return <span className="island-result"><CheckCircleFilled aria-hidden />{children}</span>;
}

export function IslandSettings({ config, save, saving }: Props) {
  const { message } = App.useApp();
  const [checking, setChecking] = useState(false);
  const [, refreshTime] = useState(0);
  useEffect(() => watchQuietEnd(config.quietUntil, () => refreshTime(Date.now())), [config.quietUntil]);
  const quiet = isQuiet(config);
  const [access, setAccess] = useState<boolean>();
  const [status, setStatus] = useState<TakeoverStatus>();
  const [pinsOpen, setPinsOpen] = useState(false);
  const [apps, setApps] = useState<IslandApp[]>();
  const [refresh, setRefresh] = useState(0);
  const [refreshing, setRefreshing] = useState(false);
  const [scanFailed, setScanFailed] = useState(false);
  const inspectPins = pinsOpen && config.trayPins.length > 0;
  useEffect(() => {
    if (!config.trayPins.length) setPinsOpen(false);
  }, [config.trayPins.length]);
  useEffect(() => {
    if (saving) return;
    let active = true;
    let timer: number | undefined;
    const check = async () => {
      const [result, allowed, running] = await Promise.all([
        commands.islandTakeoverStatus().catch(() => undefined),
        config.windowsNotifications
          ? commands.islandNotificationAccess(false).catch(() => false)
          : undefined,
        inspectPins ? commands.islandTrayApps().catch(() => undefined) : undefined,
      ]);
      if (!active) return;
      setRefreshing(false);
      setScanFailed(inspectPins && !running);
      setApps(running);
      setStatus(result ?? { folded: [], hidden: [], banners: 0, hooks: [], warnings: ["无法读取接管状态"] });
      if (config.windowsNotifications) setAccess(allowed);
      if (inspectPins || config.windowsNotifications || config.codingHooks || (config.foldTray && config.trayPins.length)) {
        timer = window.setTimeout(check, 8000);
      }
    };
    setRefreshing(inspectPins);
    void check();
    return () => { active = false; window.clearTimeout(timer); };
  }, [config, saving, inspectPins, refresh]);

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

  const managed = config.trayPins.filter(id => id !== "syspulse.exe" && !config.keepTrayIcons.includes(id));
  const unconfirmed = managed.filter(id => !status?.folded.includes(id));
  const foldedOnly = managed.filter(id => status?.folded.includes(id) && !status.hidden.includes(id));
  const locked = saving || checking;
  const pinned = config.trayPins.length;
  const hiddenCount = managed.filter(id => status?.hidden.includes(id)).length;
  const edge = { top: "顶部", left: "左侧", right: "右侧" }[config.anchor?.edge ?? "top"];
  return (
    <section className="overlay-settings island-settings" aria-labelledby="island-title">
      <header className="overlay-heading">
        <h3 id="island-title">
          <svg className="island-mark" viewBox="0 0 40 20" aria-hidden="true">
            <rect width="40" height="20" rx="10" fill="#172539" />
            <circle cx="9" cy="10" r="2.5" fill="#54ebc7" />
            <path d="M17 10h3l2-4 3 8 2-6 2 2h4" stroke="#b3e6ff" strokeWidth="1.6"
              strokeLinecap="round" strokeLinejoin="round" fill="none" />
          </svg>
          灵动岛<span className="island-edge">{edge}吸附</span>
        </h3>
        <Button size="small" color="primary" variant="filled" icon={<PlayCircleFilled aria-hidden />}
          onClick={() => void commands.islandPreview().catch(() => message.error("发送预览失败"))}>
          预览通知
        </Button>
      </header>
      <div className="island-group">
        <span className="island-symbol apps" aria-hidden><AppstoreFilled /></span>
        <div className="island-row">
          <div className="island-label">
            <strong>托盘应用</strong>
            <span className="island-count" role="meter" aria-label="已固定应用数量"
              aria-valuemin={0} aria-valuemax={MAX_PINS} aria-valuenow={pinned}>
              <span className="island-meter" aria-hidden>
                {Array.from({ length: MAX_PINS }, (_, i) => <i key={i} className={i < pinned ? "filled" : undefined} />)}
              </span>
              {pinned} / {MAX_PINS}
            </span>
            {config.foldTray && hiddenCount > 0 && <ResultText>已隐藏 {hiddenCount} 个图标</ResultText>}
          </div>
          <Button type="link" size="small" onClick={() => settings(false)}>任务栏设置 <ExportOutlined aria-hidden /></Button>
        </div>
        <div className="overlay-hint">从托盘拖入固定，拖到其他图标上排序，拖回托盘恢复。部分应用只能折叠到「∧」。</div>
        {!config.foldTray && !!managed.length &&
          <div className="island-row">
            <span className="overlay-hint">已暂停隐藏。恢复时会跳过勾选「保留托盘」的应用。</span>
            <Button type="link" size="small" disabled={locked}
              onClick={() => void update({ foldTray: true })}>恢复隐藏</Button>
          </div>}
        {config.foldTray && !inspectPins && !!foldedOnly.length &&
          <div className="overlay-hint">{foldedOnly.length} 个应用仅折叠到「∧」</div>}
        {config.foldTray && !inspectPins && status && !!unconfirmed.length &&
          <div className="island-warning">{unconfirmed.length} 个应用未确认隐藏，可展开查看详情。</div>}
        {pinned > 0 && <IslandPins config={config} status={status} apps={apps} disabled={locked}
          refreshing={refreshing} failed={scanFailed} onExpand={setPinsOpen}
          onKeep={(id, keep) => void update({
            keepTrayIcons: keep ? [...config.keepTrayIcons, id] : config.keepTrayIcons.filter(pin => pin !== id),
          })}
          onRefresh={() => setRefresh(n => n + 1)} />}
      </div>

      <div className="island-group">
        <span className="island-symbol notices" aria-hidden><BellFilled /></span>
        <div className="island-row">
          <strong>同步 Windows 通知</strong>
          <div className="island-actions">
            <Button type="link" size="small" onClick={() => settings(true)}>系统通知设置 <ExportOutlined aria-hidden /></Button>
            <Switch aria-label="同步 Windows 通知" checked={config.windowsNotifications} disabled={locked}
              loading={checking} onChange={value => void toggleWindows(value)} />
          </div>
        </div>
        <div className="overlay-hint">最近 100 条通知仅保存在内存中。匹配到固定应用时，可从详情打开应用。</div>
        {access === false && <div className="island-warning">请检查 Windows 通知访问权限后重试。</div>}
        {config.windowsNotifications && (
          <DetailSwitch label="接管通知横幅" checked={config.manageBanners}
            hint="尝试关闭所有进入通知中心的应用横幅，保留通知中心记录。同步中断时恢复原设置。"
            result={status && (status.banners > 0
              ? <ResultText>已关闭 {status.banners} 项系统横幅</ResultText>
              : <span className="overlay-hint">暂无接管项</span>)}
            disabled={locked || (!config.manageBanners && !access)}
            onChange={manageBanners => void update({ manageBanners })} />
        )}
      </div>

      <div className="island-group">
        <span className="island-symbol coding" aria-hidden><CodeOutlined /></span>
        <div className="island-row">
          <strong>编程完成提醒</strong>
          <Switch aria-label="编程完成提醒" checked={config.codingNotifications} disabled={locked}
            onChange={enabled => void update(enabled ? { codingNotifications: true } : { codingNotifications: false, codingHooks: false })} />
        </div>
        <div className="overlay-hint">读取本地会话，在 Codex、Claude Code、Gemini CLI 或 Antigravity 回复完成时提醒。</div>
        {config.codingNotifications && (
          <DetailSwitch label="原生完成回调" checked={config.codingHooks} disabled={locked}
            hint="保留已有通知命令。Codex 若已有 notify，请在 /hooks 中审核 Stop 回调。部分客户端需重启。"
            result={status && (status.hooks.length
              ? <ResultText>已配置 {status.hooks.join("、")}</ResultText>
              : <span className="overlay-hint">未配置回调</span>)}
            onChange={codingHooks => void update({ codingHooks })} />
        )}
      </div>
      <div className="island-group">
        <span className="island-symbol quiet" aria-hidden><MoonFilled /></span>
        <div className="island-row">
          <div className="island-label">
            <strong>灵动岛勿扰</strong>
            {quiet && <span className="island-result" role="status">
              {config.quietIsland ? "手动关闭" : quietEnd(config.quietUntil) + " 自动恢复"}
            </span>}
          </div>
          <Switch aria-label="灵动岛勿扰" checked={quiet} disabled={locked}
            onChange={quietIsland => void update({ quietIsland, quietUntil: 0 })} />
        </div>
        <div className="overlay-hint">暂停灵动岛横幅，保留通知记录。单击月亮切换勿扰，右键选择时长。</div>
        <div className="island-row island-timing">
          <span>定时勿扰</span>
          <div className="quiet-options">
            {quietOptions.map(({minutes, label}) => (
              <Button key={minutes} size="small" disabled={locked}
                onClick={() => void update(timedQuiet(minutes))}>{label}</Button>
            ))}
          </div>
        </div>
        <div className="island-row island-timing">
          <span>横幅停留时间</span>
          <Segmented size="small" aria-label="横幅停留时间" disabled={locked}
            value={config.noticeDurationMs}
            options={[3000, 4800, 8000, 15000].map(ms => ({ label: ms / 1000 + " 秒", value: ms }))}
            onChange={noticeDurationMs => void update({ noticeDurationMs })} />
        </div>
        <div className="overlay-hint">将鼠标移到横幅上可暂停计时，移开后继续。</div>
        <DetailSwitch label="隐藏消息预览" checked={config.privatePreviews} disabled={locked}
          hint="灵动岛横幅和最近通知只显示 Windows 消息的来源。进入通知中心后才能查看标题和正文。"
          onChange={privatePreviews => void update({ privatePreviews })} />
        <details className="island-muted">
          <summary>已静音来源（{config.mutedSources.length}）</summary>
          {!config.mutedSources.length && <div className="overlay-hint">在灵动岛通知中心展开一条消息，即可单独静音该来源。</div>}
          {config.mutedSources.map(key => (
            <div className="island-row" key={key}>
              <span>{key.slice(key.indexOf(":") + 1)} · {key.startsWith("coding:") ? "编程提醒" : "Windows"}</span>
              <Button type="link" size="small" disabled={locked}
                onClick={() => void update({ mutedSources: config.mutedSources.filter(s => s !== key) })}>
                取消静音
              </Button>
            </div>
          ))}
        </details>
      </div>
      {status?.warnings.map(warning => <div className="island-warning" role="status" key={warning}>{warning}</div>)}
      <footer className="island-footer">
        <span className="overlay-hint"><SafetyOutlined aria-hidden />切回任务栏或正常退出时恢复第三方设置，保留固定列表。</span>
        <Button size="small" type="default" icon={<RollbackOutlined aria-hidden />}
          disabled={locked || !(config.foldTray || config.manageBanners || config.codingHooks)}
          onClick={() => void update({ foldTray: false, manageBanners: false, codingHooks: false })}>
          关闭接管并恢复
        </Button>
      </footer>
    </section>
  );
}
