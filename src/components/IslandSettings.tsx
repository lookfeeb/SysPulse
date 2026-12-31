import "./IslandSettings.css";
import { enabled, features, type Feature } from "@/utils/islandOptions";
import { islandStyle } from "@/utils/islandAppearance";
import { App, Button, Input, Segmented, Select, Switch, Tabs } from "antd";
import { isQuiet, quietEnd, quietOptions, timedQuiet, watchQuietEnd } from "@/utils/islandTiming";
import {
  AppstoreFilled, AppstoreOutlined, BellFilled, BellOutlined, CodeOutlined,
  CustomerServiceOutlined, DesktopOutlined, ExportOutlined, MoonFilled,
  ProfileOutlined, RollbackOutlined, SettingOutlined, SkinOutlined, SwitcherOutlined, ThunderboltOutlined,
  PlayCircleFilled, CheckCircleFilled, InfoCircleOutlined, SafetyOutlined,
} from "@ant-design/icons";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { commands, type IslandApp, type OverlayConfig, type TakeoverStatus } from "@/bindings";
import { IslandPins } from "./IslandPins";
import { IslandControls } from "./IslandControls";
import { IslandDisplaySettings } from "./IslandDisplay";
import { changeDuration, durations } from "@/utils/islandSettings";

const MAX_PINS = 12;
const symbols: Partial<Record<Feature, ReactNode>> = {
  dynamic: <SwitcherOutlined />, glass: <SkinOutlined />, music: <CustomerServiceOutlined />,
  phase: <ProfileOutlined />, dots: <AppstoreOutlined />, copy: <DesktopOutlined />,
  groups: <BellOutlined />, eco: <ThunderboltOutlined />,
};

interface Props {
  config: OverlayConfig;
  save: (patch: Partial<OverlayConfig>) => Promise<void>;
  saving: boolean;
  children: ReactNode;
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

export function IslandSettings({ config, save, saving, children }: Props) {
  const { message } = App.useApp();
  const [tab, setTab] = useState("general");
  const notifications = tab === "notifications";
  const managing = notifications || tab === "apps" || tab === "ai";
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
  const inspectPins = tab === "apps" && pinsOpen && config.trayPins.length > 0;
  const checkAccess = notifications && config.windowsNotifications;
  const polling = notifications
    ? config.windowsNotifications || config.codingHooks
    : inspectPins || (config.foldTray && config.trayPins.length > 0);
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
    config.foldTray, config.manageBanners, config.codingHooks]);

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
  const locked = saving || checking;
  const pinned = config.trayPins.length;
  const hiddenCount = managed.filter(id => status?.hidden.includes(id)).length;
  const edge = { top: "顶部", left: "左侧", right: "右侧" }[config.anchor?.edge ?? "top"];
  const controls = { config, disabled: locked, update: (changes: Partial<OverlayConfig>) => void update(changes) };
  function advanced(title:string,keys:Feature[],hint:string,extra?:ReactNode,defaults?:Partial<OverlayConfig>){
    const options=config.islandOptions??{};
    return <div className="island-group island-advanced">
      <span className="island-symbol" aria-hidden>{symbols[keys[0]] ?? <SettingOutlined />}</span>
      <div className="island-row"><strong>{title}</strong>
        <Button size="small" type="link" icon={<RollbackOutlined />} disabled={locked} onClick={()=>{
          const restored={...options};
          for(const key of keys) restored[key]=enabled(undefined,key)?"1":"0";
          if(keys.includes("glass"))restored.theme="auto";
          if(keys.includes("smart")) {
            restored.exceptions="";
            for(const key of Object.keys(restored))if(key.startsWith("priority."))restored[key]="";
          }
          void update({...defaults,islandOptions:restored});
        }}>恢复本组默认</Button></div>
      <div className="overlay-hint">{hint}</div>
      {extra}
      <div className="island-switches">
        {keys.map(key => {
          const checked = enabled(config, key);
          const initial = enabled(undefined, key);
          return <div className="island-row" key={key}>
            <span>{features[key]}
              {checked !== initial &&
                <Button size="small" type="link" disabled={locked} aria-label={"恢复默认 · " + features[key]}
                  onClick={() => option(key, initial ? "1" : "0")}>恢复默认</Button>}
            </span>
            <Switch aria-label={features[key]} checked={checked} disabled={locked}
              onChange={value => option(key, value ? "1" : "0")} />
          </div>;
        })}
      </div>
    </div>;
  }
  const option=(key:string,value:string)=>void update({islandOptions:{...config.islandOptions,[key]:value}});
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
        <div className="overlay-hint">读取 Codex、Claude Code、Gemini CLI 和 Antigravity 的本地完成事件。Codex 通知包含最终回复摘录，关闭后清空记录。</div>
        {config.codingNotifications && (
          <DetailSwitch label="原生完成回调" checked={config.codingHooks} disabled={locked}
            hint="保留已有通知命令。Codex 若已有 notify，请在 /hooks 中审核 Stop 回调。部分客户端需重启。"
            result={status && (status.hooks.length
              ? <ResultText>已配置 {status.hooks.join("、")}</ResultText>
              : <span className="overlay-hint">未配置回调</span>)}
            onChange={codingHooks => void update({ codingHooks })} />
        )}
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
        <span className="island-symbol quiet" aria-hidden><MoonFilled /></span>
        <div className="island-row">
          <div className="island-label">
            <strong>灵动岛勿扰</strong>
            {quiet && <span className="island-result" role="status">
              {config.quietIsland ? "开启中，需手动关闭" : quietEnd(config.quietUntil) + " 自动恢复"}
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
            options={durations.map(ms => ({ label: ms / 1000 + " 秒", value: ms }))}
            onChange={noticeDurationMs => void update({ noticeDurationMs })} />
        </div>
        <div className="overlay-hint">将鼠标移到横幅上可暂停计时，移开后继续。</div>
        <details className="island-muted island-rules">
          <summary>来源停留时间（{config.noticeRules.length}）</summary>
          <div className="overlay-hint">在通知中心展开消息可设置独立时长。静音或勿扰期间只保留记录。</div>
          {config.noticeRules.map(({source, durationMs}) =>
            <div className="island-row" key={source}>
              <span>{source.slice(source.indexOf(":")+1)} · {source.startsWith("coding:") ? "编程提醒" : "Windows"}</span>
              <Select size="small" aria-label={source + " 停留时间"} disabled={locked}
                value={durationMs} options={[{value:0,label:"跟随全局"},
                  ...durations.map(ms => ({label:ms / 1000 + " 秒",value:ms}))]}
                onChange={ms => void update({noticeRules:changeDuration(config.noticeRules, source, ms)})} />
            </div>)}
        </details>
        <DetailSwitch label="隐藏消息预览" checked={config.privatePreviews} disabled={locked}
          hint="横幅、悬停预览和最近通知会隐藏 Windows 消息内容和 Codex 回复摘录。进入通知中心后可查看。"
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
            <rect width="92" height="28" rx="14" fill="#142037" />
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
          { key:"general",icon:<SettingOutlined/>,label:"基础与布局",children:<>
            <IslandDisplaySettings {...controls}/><IslandControls page="general" {...controls}/>
            {advanced("活动布局",["dynamic","dual"],"自动适应办公、编程和全屏游戏。音乐和编程并存时，顶部左右排列，侧边上下排列。")}
          </>},
          { key:"appearance",icon:<SkinOutlined/>,label:"外观与动画",children:<>
            <IslandControls page="appearance" {...controls}/>
            {advanced("面板材质",["glass"],"顶部刘海条保留深色，面板跟随 Windows 强调色。",<div className="island-row">
              <span>主题</span><Segmented size="small" aria-label="面板主题" value={config.islandOptions?.theme??"auto"}
              disabled={locked} onChange={v=>option("theme",v)}
              options={[{value:"auto",label:"自动"},{value:"light",label:"浅色"},{value:"dark",label:"深色"}]}/></div>)}
            {islandStyle(config)==="classic" && <div className="island-metrics">{children}</div>}
          </>},
          {key:"music",icon:<CustomerServiceOutlined/>,label:"音乐与媒体",children:advanced("播放展示",["music","spin","vinyl"],"暂停保持角度，遵循系统减少动画设置。",<IslandControls page="music" {...controls}/>,{musicSpectrum:false})},
          {key:"ai",icon:<CodeOutlined/>,label:"AI 编程助手",children:<>{codingPage}
            {advanced("任务详情",["phase","taskMotion","changes","tokens","context","builds","errors","git"],"收起和悬停时，运行中的任务显示动效，遵循系统减少动画设置。统计仅使用客户端上报的事件，Git 仅在展开时查询。")}</>},
          {key:"apps",icon:<AppstoreOutlined/>,label:"应用与 Dock",children:<>{appsPage}
            {advanced("运行状态",["dots","bounce"],"前台使用短线，后台使用圆点，未读标红。",<IslandControls page="dock" {...controls}/>,{dockPreview:false})}</>},
          {key:"system",icon:<DesktopOutlined/>,label:"系统活动",children:<>
            {advanced("文件与设备",["copy","usb"],"按需检查资源管理器和 USB 磁盘。操作窗口关闭不代表成功，安全弹出须手动点击。")}
            <IslandControls page="tools" {...controls}/></>},
          { key:"notifications",icon:<BellOutlined/>,label:"通知与隐私",children:<>{notificationPage}
            {advanced("通知处理",["groups","priority","launch","smart","snooze"],"在消息详情设置优先级和稍后提醒。提醒加密保存在本机，关闭后暂停。Windows 不开放第三方直接回复。",<>
              <details className="island-muted"><summary>自动勿扰例外与优先级</summary>
              <div className="overlay-hint">填写应用显示名，逗号分隔。手动勿扰始终优先。</div>
              <Input key={config.islandOptions?.exceptions??""} defaultValue={config.islandOptions?.exceptions} disabled={locked} maxLength={300} placeholder="例如 日历，Teams"
              onBlur={e=>{if(e.target.value!==(config.islandOptions?.exceptions??""))option("exceptions",e.target.value);}}/>
              {Object.entries(config.islandOptions??{}).filter(([k,v])=>k.startsWith("priority.")&&v).map(([k,v])=><div key={k} className="island-row">
                <span>{k.slice(k.indexOf(":")+1)} · {["低","普通","重要","紧急"][Number(v)]}</span>
                <Button size="small" disabled={locked} onClick={()=>option(k,"")}>恢复自动</Button></div>)}</details></>)}
          </>},
          {key:"performance",icon:<ThunderboltOutlined/>,label:"性能与兼容性",children:advanced("采样频率",["eco"],"降低收起时的媒体与系统活动检查频率。若显卡兼容性不佳，可在外观中关闭玻璃材质，在 Dock 中关闭窗口缩略图。")},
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
