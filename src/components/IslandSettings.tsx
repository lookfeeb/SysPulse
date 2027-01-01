import "./IslandSettings.css";
import { emit, listen } from "@tauri-apps/api/event";
import { clients, clientEnabled, clientStatus, pendingReview, totals, type Monitor } from "@/utils/islandMonitor";
import { enabled, features, type Feature } from "@/utils/islandOptions";
import { App, Button, Segmented, Select, Switch, Tabs } from "antd";
import {
  AppstoreFilled, AppstoreOutlined, BellFilled, BellOutlined, CodeOutlined,
  CustomerServiceOutlined, DesktopOutlined, ExportOutlined,
  RollbackOutlined, SettingOutlined,
  PlayCircleFilled, CheckCircleFilled, InfoCircleOutlined, SafetyOutlined,
} from "@ant-design/icons";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { commands, type IslandApp, type OverlayConfig, type TakeoverStatus } from "@/bindings";
import { IslandPins } from "./IslandPins";
import { IslandControls } from "./IslandControls";
import { changeDuration, durations } from "@/utils/islandSettings";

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
  const [tab, setTab] = useState("general");
  const [monitor,setMonitor]=useState<Monitor>();
  const [plan, setPlan] = useState<Awaited<ReturnType<typeof commands.islandHookPlan>>>();
  useEffect(() => {
    if (tab !== "apps" || !config.codingNotifications || config.codingHooks) return;
    let disposed = false;
    void commands.islandHookPlan().then(rows => {
      if (!disposed) setPlan(rows);
    }).catch(() => { if (!disposed) setPlan([]); });
    return () => { disposed = true; };
  }, [tab, config.codingNotifications, config.codingHooks]);
  useEffect(()=>{
    if(tab!=="apps" || !config.codingHooks){setMonitor(undefined);return;}
    let disposed=false;
    const off=listen<Monitor>("island:monitor",({payload})=>{if(!disposed)setMonitor(payload);});
    void off.then(()=>{if(!disposed)void emit("island:tasks-sync");});
    return ()=>{disposed=true;void off.then(stop=>stop());};
  },[tab,config.codingHooks]);
  const notifications = tab === "notifications";
  const managing = notifications || tab === "apps";
  const [visible, setVisible] = useState(!document.hidden);
  useEffect(() => {
    const sync = () => setVisible(!document.hidden);
    document.addEventListener("visibilitychange", sync);
    return () => document.removeEventListener("visibilitychange", sync);
  }, []);
  const permissionRequest = useRef(0);
  useEffect(() => {
    if (!notifications) setChecking(false);
    return () => { permissionRequest.current++; };
  }, [notifications]);
  const [checking, setChecking] = useState(false);
  const [access, setAccess] = useState<boolean>();
  const [status, setStatus] = useState<TakeoverStatus>();
  const [pinsOpen, setPinsOpen] = useState(false);
  const [apps, setApps] = useState<IslandApp[]>();
  const [refresh, setRefresh] = useState(0);
  const [reviewing, setReviewing] = useState(false);
  const selection = clients.map(([, key]) => Number(clientEnabled(config, key))).join("");
  const [refreshing, setRefreshing] = useState(false);
  const [scanFailed, setScanFailed] = useState(false);
  const inspectPins = tab === "apps" && pinsOpen && config.trayPins.length > 0;
  const checkAccess = notifications && config.windowsNotifications;
  const polling = notifications
    ? config.windowsNotifications || config.codingHooks
    : config.codingHooks || inspectPins || (config.foldTray && config.trayPins.length > 0);
  const pins = config.trayPins.join("|");
  const kept = config.keepTrayIcons.join("|");
  useEffect(() => {
    if (!config.trayPins.length) setPinsOpen(false);
  }, [config.trayPins.length]);
  useEffect(() => {
    if (!managing || !visible) return;
    let active = true;
    let timer: number | undefined;
    const check = async () => {
      const [result, allowed, running] = await Promise.all([
        commands.islandTakeoverStatus().catch(() => undefined),
        checkAccess
          ? commands.islandNotificationAccess(false).catch(() => false)
          : undefined,
        inspectPins ? commands.islandTrayApps().catch(() => undefined) : undefined,
      ]);
      if (!active) return;
      setRefreshing(false);
      setScanFailed(inspectPins && !running);
      setApps(running);
      setStatus(result ?? { folded: [], hidden: [], banners: 0, hooks: [], warnings: ["无法读取接管状态"] });
      if (checkAccess) setAccess(allowed);
      if (polling) {
        timer = window.setTimeout(check, 8000);
      }
    };
    setRefreshing(inspectPins);
    void check();
    return () => { active = false; window.clearTimeout(timer); };
  }, [managing, visible, notifications, checkAccess, inspectPins, polling, pins, kept, refresh,
    config.foldTray, config.manageBanners, config.codingHooks, config.desktop, selection]);

  const reviewCodex = async () => {
    setReviewing(true);
    try {
      if (await commands.islandTrustCodex()) message.success("已保存授权，请在 Codex 发送一条新消息");
    } catch (error) {
      message.error((error as { message?: string })?.message ?? "未能保存授权，请重新检查回调");
    } finally {
      setReviewing(false);
      setRefresh(n => n + 1);
    }
  };

  const update = (patch: Partial<OverlayConfig>) =>
    save(patch).catch(() => message.error("灵动岛设置保存失败"));

  const toggleWindows = async (enabled: boolean) => {
    if (enabled) {
      const request = ++permissionRequest.current;
      setChecking(true);
      const allowed = await commands.islandNotificationAccess(true).catch(() => false);
      if (request !== permissionRequest.current) return;
      setChecking(false);
      setAccess(allowed);
      if (!allowed) return;
    }
    await update(enabled ? { windowsNotifications: true } : { windowsNotifications: false, manageBanners: false });
  };

  const settings = (notifications: boolean) =>
    void commands.islandSystemSettings(notifications).catch(() => message.error("打开系统设置失败"));

  const managed = config.trayPins.filter(id => id !== "sysora.exe" && !config.keepTrayIcons.includes(id));
  const unconfirmed = managed.filter(id => !status?.folded.includes(id));
  const foldedOnly = managed.filter(id => status?.folded.includes(id) && !status.hidden.includes(id));
  const locked = saving || checking || reviewing;
  const pinned = config.trayPins.length;
  const hiddenCount = managed.filter(id => status?.hidden.includes(id)).length;
  const edge = { top: "顶部", left: "左侧", right: "右侧" }[config.anchor?.edge ?? "top"];
  const controls = { config, disabled: locked, update: (changes: Partial<OverlayConfig>) => void update(changes) };
  function choices(title: string, keys: Feature[]) {
    const selected = keys.filter(key => enabled(config, key));
    return <details className="island-muted island-choices">
      <summary>{title}<span>{selected.length === keys.length ? "全部开启" : selected.length + " / " + keys.length}</span></summary>
      <div role="group" aria-label={title}>
        {keys.map(key => <button type="button" key={key} disabled={locked} aria-pressed={selected.includes(key)}
          onClick={() => option(key, selected.includes(key) ? "0" : "1")}>{features[key]}</button>)}
      </div>
    </details>;
  }
  const option=(key:string,value:string)=>void update({islandOptions:{...config.islandOptions,[key]:value}});
  const switches = (keys: Feature[]) => keys.map(key =>
    <div className="island-row island-option" key={key}>
      <span>{features[key]}</span>
      <Switch aria-label={features[key]} checked={enabled(config,key)} disabled={locked}
        onChange={value => option(key, value ? "1" : "0")} />
    </div>);
  const appsPage = (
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
      <IslandControls page="dock" {...controls}/>
      {choices("Dock 动效", ["dots","bounce"])}
    </div>
  );
  const codingPage = (
      <div className="island-group">
        <span className="island-symbol coding" aria-hidden><CodeOutlined /></span>
        <div className="island-row">
          <strong>编程完成提醒</strong>
          <Switch aria-label="编程完成提醒" checked={config.codingNotifications} disabled={locked}
            onChange={enabled => void update(enabled ? { codingNotifications: true } : { codingNotifications: false, codingHooks: false })} />
        </div>
        <div className="overlay-hint">通过官方 Hooks 接收新活动，不读取会话日志。关闭后清空任务和统计。</div>
        {config.codingNotifications && (
          <DetailSwitch label="官方事件回调" checked={config.codingHooks} disabled={locked}
            hint="退出 Sysora 后保留回调，离线期间不记录事件。关闭开关会移除本程序添加的回调。"
            result={status && <span className="overlay-hint">已配置 {status.hooks.length} 项</span>}
            onChange={codingHooks => void update({ codingHooks })} />
        )}
        {config.codingNotifications && <>
          <div className="overlay-hint">
            {config.codingHooks
              ? "新任务开始后自动接收事件。部分客户端需要新建会话或重启。"
              : "选择客户端后开启回调。Sysora 只修改用户级配置，保留工作区和工具审批设置。"}
          </div>
          <div className="hook-diagnostics">
            {clients.map(([client, key], i) => {
              const on = clientEnabled(config, key);
              const configured = !!status?.hooks.includes(client);
              const review = i === 0 ? status?.codexReview : null;
              const pending = config.desktop && config.codingHooks && on && configured && pendingReview(review) > 0;
              return <div key={key} className="hook-client">
                <div>
                  <b>{client}</b>
                  <small>{!on ? "已关闭" : !config.codingHooks ? "待启用" : !config.desktop ? "桌面模式未开启"
                    : !status ? "检查中…" : clientStatus(monitor, i, configured, review)}</small>
                </div>
                {pending && <Button size="small" type="primary" loading={reviewing} disabled={saving}
                  onClick={() => void reviewCodex()}>审核并信任</Button>}
                <Switch size="small" aria-label={client + " 回调"} checked={on} disabled={locked}
                  onChange={value => option(key, value ? "1" : "0")} />
              </div>;
            })}
            {config.codingHooks && <div className="hook-summary">
              <span>{monitor?.ready ? totals(monitor) + "（本次监控期间）" : "本机事件管道尚未就绪"}</span>
              <Button type="link" size="small" disabled={locked} onClick={() => setRefresh(n => n + 1)}>重新检测</Button>
            </div>}
          </div>
          <div className="overlay-hint">VS Code Copilot 使用个人回调目录，也适用于本机 Copilot CLI。Codex、Claude 扩展使用各自的配置。</div>
          {!config.codingHooks && <details className="hook-plan">
            <summary>查看将要添加的回调</summary>
            {plan?.length ? plan.map(([name, path, events]) => <div key={name}>
              <b>{name}</b> · {clients.some(([label,key]) => label === name && clientEnabled(config,key)) ? path : "已关闭，跳过"}
              <div>{events.join("、")}</div>
            </div>) : plan ? "无法读取配置预览" : "正在检查客户端配置…"}
          </details>}
        </>}
        {config.codingNotifications && choices("任务详情", ["phase","taskMotion","tokens","builds","errors","idleAlert","git"])}
      </div>
  );
  const notificationPage = (
    <>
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
          <div className="overlay-hint">最近 100 条保存在内存中。手动设置的稍后提醒会在本机加密保存。可从详情打开匹配的来源应用。</div>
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
        <span className="island-symbol" aria-hidden><BellOutlined /></span>
        <div className="island-row"><strong>横幅与预览</strong></div>
        <div className="island-row island-timing">
          <span>横幅停留时间</span>
          <Segmented size="small" aria-label="横幅停留时间" disabled={locked}
            value={config.noticeDurationMs}
            options={durations.map(ms => ({ label: ms / 1000 + " 秒", value: ms }))}
            onChange={noticeDurationMs => void update({ noticeDurationMs })} />
        </div>
        <DetailSwitch label="隐藏消息预览" checked={config.privatePreviews} disabled={locked}
          hint="隐藏横幅、悬停和最近通知的正文，进入通知中心后可查看。"
          onChange={privatePreviews => void update({ privatePreviews })} />
        {choices("通知操作", ["groups","priority","launch","snooze"])}
        <details className="island-muted"><summary>来源规则</summary>
          <details className="island-muted island-rules">
            <summary>来源停留时间（{config.noticeRules.length}）</summary>
            <div className="overlay-hint">在通知中心展开消息可设置独立时长。已静音的来源只保留记录。</div>
            {config.noticeRules.map(({source, durationMs}) =>
              <div className="island-row" key={source}>
                <span>{source.slice(source.indexOf(":")+1)} · {source.startsWith("coding:") ? "编程提醒" : "Windows"}</span>
                <Select size="small" aria-label={source + " 停留时间"} disabled={locked}
                  value={durationMs} options={[{value:0,label:"跟随全局"},
                    ...durations.map(ms => ({label:ms / 1000 + " 秒",value:ms}))]}
                  onChange={ms => void update({noticeRules:changeDuration(config.noticeRules, source, ms)})} />
              </div>)}
          </details>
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
          {Object.entries(config.islandOptions??{}).filter(([k,v])=>k.startsWith("priority.")&&v).map(([k,v])=><div key={k} className="island-row">
            <span>{k.slice(k.indexOf(":")+1)} · {["低","普通","重要","紧急"][Number(v)]}</span>
            <Button size="small" disabled={locked} onClick={()=>option(k,"")}>恢复自动</Button></div>)}
        </details>
      </div>
    </>
  );
  return (
    <section className="overlay-settings island-settings" aria-labelledby="island-title" data-section={tab}>
      <header className="overlay-heading">
        <div className="island-scenery" aria-hidden="true">
          <svg viewBox="0 0 500 82" preserveAspectRatio="none">
            <circle cx="315" cy="38" r="23" fill="#fff" opacity=".78"/>
            <path fill="#d7dcff" d="M0 82 134 49 165 57 211 35 234 40 267 23 339 53 401 27 500 56V82Z"/>
            <path fill="#afcaff" d="M0 75Q92 25 185 57T359 49T500 42V82H0Z"/>
            <path fill="#80b6fb" d="M0 82Q65 51 149 70T320 63T500 56V82Z"/>
            <path fill="#699df3" d="M210 82Q300 74 351 59T500 66V82Z"/>
          </svg>
          <svg className="island-mark" viewBox="0 0 92 28">
            <path d="M0 0h92v14q0 14-14 14H14Q0 28 0 14Z" fill="#10131b" />
            <circle cx="15" cy="14" r="4" fill="#54ebc7" />
            <path d="M49 13v2m5-5v8m5-12v16m5-12v8m5-10v12m5-8v4m5-3v2"
              stroke="#9edaff" strokeWidth="2.5" strokeLinecap="round" />
          </svg>
        </div>
        <h3 id="island-title">
          灵动岛<span className="island-edge">{edge}吸附</span>
        </h3>
        <Button size="small" type="default" icon={<PlayCircleFilled aria-hidden />}
          onClick={() => void commands.islandPreview().catch(() => message.error("发送预览失败"))}>
          预览通知
        </Button>
      </header>
      <Tabs className="island-tabs" activeKey={tab} onChange={setTab} tabBarGutter={0}
        items={[
          { key:"general", icon:<SettingOutlined/>, label:"外观与交互", children:<>
            <IslandControls page="general" {...controls}>
              <div className="island-row">
                <span>面板主题</span>
                <Segmented size="small" aria-label="面板主题" value={config.islandOptions?.theme ?? "auto"}
                  disabled={locked} onChange={v => option("theme",v)}
                  options={[{value:"auto",label:"自动"},{value:"light",label:"浅色"},{value:"dark",label:"深色"}]}/>
              </div>
              {choices("布局与材质", ["dynamic","dual","glass"])}
            </IslandControls>
          </>},
          { key:"apps", icon:<AppstoreOutlined/>, label:"应用与活动", children:<>
            {appsPage}
            <div className="island-group">
              <span className="island-symbol music" aria-hidden><CustomerServiceOutlined/></span>
              <strong>音乐播放</strong>
              <IslandControls page="music" {...controls}/>
              {choices("播放展示", ["music","spin","vinyl"])}
            </div>
            {codingPage}
          </>},
          { key:"system", icon:<DesktopOutlined/>, label:"系统与效率", children:<>
            <IslandControls page="tools" {...controls}/>
            <div className="island-group">
              <span className="island-symbol" aria-hidden><DesktopOutlined/></span>
              <strong>后台活动</strong>
              <div className="overlay-hint">按需检测文件传输和 USB 磁盘。降低采样频率可减少收起时的资源占用。</div>
              {switches(["jobs","copy","usb","eco"])}
            </div>
          </>},
          { key:"notifications", icon:<BellOutlined/>, label:"通知与隐私", children:notificationPage },
        ]} />
      {managing && status?.warnings.map(warning => <div className="island-warning" role="status" key={warning}>{warning}</div>)}
      {managing && <footer className="island-footer">
        <span className="overlay-hint"><SafetyOutlined aria-hidden />切回任务栏或正常退出时恢复第三方设置，保留固定列表。</span>
        <Button size="small" type="default" icon={<RollbackOutlined aria-hidden />}
          disabled={locked || !(config.foldTray || config.manageBanners || config.codingHooks)}
          onClick={() => void update({ foldTray: false, manageBanners: false, codingHooks: false })}>
          关闭接管并恢复
        </Button>
      </footer>}
    </section>
  );
}
