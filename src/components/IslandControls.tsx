import { Button, Segmented, Select, Switch } from "antd";
import { defaultSections, overviewSections, sectionNames } from "@/utils/islandSections";
import { ArrowUpOutlined, ArrowDownOutlined, ControlOutlined, ToolOutlined } from "@ant-design/icons";
import type { OverlayConfig } from "@/bindings";
import { appearance, defaultAppearance, compactMetrics, islandStyle } from "@/utils/islandAppearance";

const toggles = [
  ["musicSpectrum", "实时频谱", "播放时分析默认输出设备的系统混音，仅显示频段强度，不保存音频。"],
  ["dockPreview", "窗口缩略图", "悬停固定应用时预览窗口。开启「隐藏消息预览」后自动隐藏。"],
  ["hideFullscreen", "全屏时隐藏", "退出游戏或视频全屏后自动恢复。"],
  ["wheelVolume", "滚轮调节音量", "每格调节 2%，中键切换静音。"],
  ["autoRetract", "边缘自动收纳", "闲置 4 秒缩成细条，移入恢复。"],
] as const;
const tools = [
  ["bandwidthMonitor", "进程带宽排行", "开启后在后台每秒统计进程上传和下载，可能需要管理员权限。"],
  ["clipboardHistory", "剪贴板历史", "仅在内存中保留最近 20 条文字或图片，关闭即清空。未标记的敏感内容也可能被记录。"],
  ["hardwareAlerts", "硬件异常提醒", "CPU 温度或内存连续 3 次达到阈值时提醒，恢复后自动清除高亮。"],
] as const;
const controls = [
  ["islandFontSize", "字号", 11, 18, "px"],
  ["islandIconSize", "图标", 11, 20, "px"],
  ["islandOpacity", "背景不透明度", 40, 100, "%"],
  ["islandRadius", "圆角", 0, 32, "px"],
] as const;

export function IslandControls({ page, config, disabled, update }: {
  page: "general" | "appearance" | "tools" | "music" | "dock";
  config: OverlayConfig;
  disabled: boolean;
  update: (changes: Partial<OverlayConfig>) => void;
}) {
  const values = { ...defaultAppearance, ...config };
  const style = islandStyle(config);
  const compact = style !== "classic";
  const sections = overviewSections(config.overviewSections);
  const general = page === "general";
  const hover = config.hoverApps ? "apps" : config.hoverTrends ? "trends" : "off";
  if(page==="music"||page==="dock"){
    const [key,label,hint]=toggles[page==="music"?0:1];
    return <div className="island-row island-option"><div>{label}<div className="overlay-hint">{hint}</div></div>
      <Switch checked={!!config[key]} disabled={disabled} aria-label={label} onChange={v=>update({[key]:v})}/></div>;
  }
  if (page === "appearance") return (
    <div className="island-look">
      <div className="island-row">
        <Segmented aria-label="灵动岛样式" disabled={disabled} value={compact ? "adaptive" : "classic"}
          onChange={islandStyle => update({ islandStyle })}
          options={[{label:"经典",value:"classic"}, {label:"自适应",value:"adaptive"}]} />
        {!compact && <Button size="small" disabled={disabled} onClick={() => update(defaultAppearance)}>恢复默认外观</Button>}
      </div>
      <div className="appearance-preview" data-edge={config.anchor?.edge ?? "top"} aria-label={compact ? "灵动岛图标示例" : "网速示例"} role="img">
        <svg viewBox="0 0 600 112" aria-hidden preserveAspectRatio="none">
          <path fill="#f1fbff" d="M0 90Q100 15 219 72T450 62T600 46V112H0Z"/>
          <path fill="#b2d6fb" d="M0 52Q68 18 164 71T372 78T600 48V112H0Z"/>
          <path fill="#88b9ef" d="M0 84Q65 49 209 87T478 74T600 72V112H0Z"/>
          <path fill="#649de0" d="M0 90Q94 77 210 105T499 86T600 82V112H0Z"/>
        </svg>
        {compact ? <div className={"sample-icons " + style}>
          {compactMetrics.map(m => <svg key={m.key} viewBox="0 0 20 20" aria-hidden><path d={m.path} /></svg>)}
        </div> : <div className="sample-strip" style={{...appearance(config), display: "flex"}}>
          <span><i>↑</i> 1.6 KB/s</span><span><i>↓</i> 2.0 KB/s</span>
        </div>}
      </div>
      {compact ? <div className="overlay-hint">拖到顶部显示黑色刘海条，拖到左侧或右侧切换为 Dock。悬停查看 CPU、内存和上下行网速，单击打开应用和通知。经典模式的显示项和外观会保留。</div> :
      <div className="appearance-fields">
        <div>字体<Select aria-label="字体" disabled={disabled} size="small" value={values.islandFont}
          options={[{value:"system",label:"Segoe UI"},{value:"mono",label:"等宽数字"},{value:"yahei",label:"微软雅黑"}]}
          onChange={islandFont => update({islandFont})} /></div>
        <div>配色<Select aria-label="配色" disabled={disabled} size="small" value={values.islandPalette}
          options={[{value:"midnight",label:"午夜黑"},{value:"ocean",label:"深海蓝"},{value:"plum",label:"暮光紫"}]}
          onChange={islandPalette => update({islandPalette})} /></div>
        {controls.map(([key, label, min, max, unit]) =>
          <div key={key}>{label}
            <Select size="small" aria-label={label} disabled={disabled} value={values[key]}
              options={Array.from({length:max-min+1}, (_, i) => ({value:min+i,label:key === "islandRadius" && min+i === defaultAppearance.islandRadius
                ? "自动" : min+i+" "+unit}))}
              onChange={v => update({[key]:v})} />
          </div>)}
      </div>}
    </div>
  );
  return <div className="island-group">
    <span className="island-symbol" aria-hidden>{general ? <ControlOutlined /> : <ToolOutlined />}</span>
    <strong>{general ? "鼠标与显示" : "监控与效率"}</strong>
    {general && !compact && <div className="island-row island-timing">
      <span>鼠标悬停</span>
      <Segmented aria-label="鼠标悬停" disabled={disabled} value={hover}
        options={[{label:"不展开",value:"off"}, {label:"性能曲线",value:"trends"}, {label:"应用面板",value:"apps"}]}
        onChange={mode => update({hoverApps: mode === "apps", hoverTrends: mode === "trends"})} />
    </div>}
    {general && <div className="overlay-hint">{compact ? "悬停查看音乐、编程任务、系统概览、固定应用和未读消息。悬停铃铛可单独查看未读消息。" : hover === "trends"
      ? "展示近 60 秒的 CPU、内存与网速。播放音乐时同时显示播放控制、固定应用和未读消息。"
      : hover === "apps" ? "移开自动收起，单击保持展开。播放音乐时悬停可直接控制播放。" : "单击监控条打开应用和通知。"}</div>}
    {general && (compact || hover !== "off") && <details className="island-appearance">
      <summary>悬停面板 · 排序与显示</summary>
      {[...sections, ...defaultSections.filter(key => !sections.includes(key))].map((key,index) => {
        const name = sectionNames[key];
        const visible = sections.includes(key);
        function move(delta: number) {
          const next = [...sections];
          next.splice(index,1);
          next.splice(index+delta,0,key);
          update({overviewSections:next});
        }
        return <div className="island-row island-option" key={key}>
          <span>{name}</span>
          <div>
            {visible && <>
              <Button type="text" size="small" disabled={disabled || index === 0} aria-label={"上移"+name}
                icon={<ArrowUpOutlined/>} onClick={() => move(-1)} />
              <Button type="text" size="small" disabled={disabled || index === sections.length - 1} aria-label={"下移"+name}
                icon={<ArrowDownOutlined/>} onClick={() => move(1)} />
            </>}
            <Switch checked={visible} disabled={disabled || (visible && sections.length === 1)}
              aria-label={"悬停显示"+name} onChange={on => update({overviewSections:on ? [...sections,key] : sections.filter(x=>x!==key)})}/>
          </div>
        </div>;
      })}
      <Button size="small" disabled={disabled} onClick={() => update({overviewSections:defaultSections})}>恢复默认顺序</Button>
    </details>}
    {(general ? toggles.slice(2) : tools).map(([key, label, hint]) => <div className="island-row island-option" key={key}>
      <div>{label}<div className="overlay-hint">{hint}</div></div>
      <Switch checked={!!config[key]} disabled={disabled} aria-label={label} onChange={v => update({[key]: v})} />
    </div>)}
    {!general && config.hardwareAlerts && <div className="appearance-fields alert-thresholds">
      <div>CPU 温度<Select aria-label="CPU 温度阈值" disabled={disabled} size="small" value={config.cpuAlertC ?? 85}
        options={Array.from({length:61}, (_, i) => ({value:i+50,label:i+50+" °C"}))}
        onChange={cpuAlertC => update({cpuAlertC})} /></div>
      <div>内存占用<Select aria-label="内存阈值" disabled={disabled} size="small" value={config.memoryAlertPct ?? 90}
        options={Array.from({length:51}, (_, i) => ({value:i+50,label:i+50+" %"}))}
        onChange={memoryAlertPct => update({memoryAlertPct})} /></div>
    </div>}
  </div>;
}
