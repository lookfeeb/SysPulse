import type { ReactNode } from "react";
import { Button, Select, Switch } from "antd";
import { defaultSections, overviewSections, sectionNames } from "@/utils/islandSections";
import { ArrowUpOutlined, ArrowDownOutlined, ControlOutlined, ToolOutlined } from "@ant-design/icons";
import type { OverlayConfig } from "@/bindings";

const toggles = [
  ["musicSpectrum", "实时频谱", "播放时显示声音的频段强度，音频仅在本机分析，不保存。"],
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

export function IslandControls({ page, config, disabled, update, children }: {
  children?: ReactNode;
  page: "general" | "tools" | "music" | "dock";
  config: OverlayConfig;
  disabled: boolean;
  update: (changes: Partial<OverlayConfig>) => void;
}) {
  const sections = overviewSections(config.overviewSections);
  const general = page === "general";
  function renderToggle([key, label, hint]: typeof toggles[number] | typeof tools[number]) {
    return <div className="island-row island-option" key={key}>
      <div>{label}<div className="overlay-hint">{hint}</div></div>
      <Switch checked={!!config[key]} disabled={disabled} aria-label={label} onChange={value => update({[key]: value})} />
    </div>;
  }
  if (page === "dock") return renderToggle(toggles[1]);
  if (page === "music") {
    const player = config.islandOptions?.spectrumSource === "player";
    return <>
      {renderToggle(toggles[0])}
      {config.musicSpectrum && <div className="island-row island-option">
        <div>频谱来源<div className="overlay-hint">{player
          ? "仅分析播放器进程。同一浏览器的标签页可能共享声音。无法识别时暂停频谱。"
          : "分析默认输出设备上的所有声音，包括消息提示音。"}</div></div>
        <Select size="small" aria-label="频谱来源" disabled={disabled} style={{minWidth:116}}
          value={player ? "player" : "system"}
          options={[{value:"player",label:"当前播放器"}, {value:"system",label:"系统混音"}]}
          onChange={spectrumSource => update({islandOptions:{...config.islandOptions, spectrumSource}})} />
      </div>}
    </>;
  }
  return <div className="island-group">
    <span className="island-symbol" aria-hidden>{general ? <ControlOutlined /> : <ToolOutlined />}</span>
    <strong>{general ? "鼠标与显示" : "监控与效率"}</strong>
    {general && <div className="overlay-hint">自动跟随鼠标所在屏幕，展开期间保持原位。</div>}
    {children}
    {general && <div className="overlay-hint">分栏时，悬停哪一栏就预览哪一项。悬停铃铛查看未读。</div>}
    {general && <details className="island-appearance">
      <summary>综合概览 · 排序与显示</summary>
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
              aria-label={"概览显示"+name} onChange={on => update({overviewSections:on ? [...sections,key] : sections.filter(x=>x!==key)})}/>
          </div>
        </div>;
      })}
      <Button size="small" disabled={disabled} onClick={() => update({overviewSections:defaultSections})}>恢复默认顺序</Button>
    </details>}
    {general && <details className="island-muted island-gestures">
      <summary>鼠标与收纳</summary>
      {toggles.slice(2).map(renderToggle)}
      <div className="island-row island-option">
        <div>智能隐藏<div className="overlay-hint">挡住前台窗口标题栏时缩成细条，移入或收到提醒时恢复。</div></div>
        <Switch aria-label="智能隐藏" checked={config.islandOptions?.smartHide === "1"} disabled={disabled}
          onChange={on => update({islandOptions:{...config.islandOptions,smartHide:on ? "1" : "0"}})} />
      </div>
    </details>}
    {!general && tools.map(renderToggle)}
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
