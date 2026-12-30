import { useEffect, useState } from "react";
import { Button, Segmented, Select } from "antd";
import { DesktopOutlined, CodeOutlined, CoffeeOutlined, SlidersOutlined, TrophyOutlined } from "@ant-design/icons";
import { commands, type IslandDisplay, type OverlayConfig } from "@/bindings";
import { switchScene } from "@/utils/islandScenes";

export function IslandScenes({ config, disabled, update }: {
  config: OverlayConfig;
  disabled: boolean;
  update: (changes: Partial<OverlayConfig>) => void;
}) {
  const [displays, setDisplays] = useState<IslandDisplay[]>([]);
  const [failed, setFailed] = useState(false);
  const [refresh, reload] = useState(0);
  useEffect(() => {
    let active = true;
    void commands.islandDisplays().then(rows => {
      if (active) { setDisplays(rows); setFailed(!rows.length); }
    }).catch(() => { if (active) { setDisplays([]); setFailed(true); } });
    return () => { active = false; };
  }, [refresh]);
  const { anchor, monitorMode } = config;
  const current = anchor && displays.find(d =>
    Math.abs(d.x - anchor.monitorX) <= d.width / 2 && Math.abs(d.y - anchor.monitorY) <= d.height / 2);
  return <div className="island-group island-display">
    <div className="island-scene">
      <strong>使用场景</strong>
      <Segmented block aria-label="使用场景" disabled={disabled} value={config.scene}
        options={[
          {label:"原设置",icon:<SlidersOutlined />,value:"custom"},
          {label:"办公",icon:<CoffeeOutlined />,value:"office"},
          {label:"游戏",icon:<TrophyOutlined />,value:"game"},
          {label:"编程",icon:<CodeOutlined />,value:"coding"},
        ]}
        onChange={scene => update(switchScene(config, scene))} />
      <div className="overlay-hint">场景分别保存经典模式的显示项和外观，以及各模式的提醒。游戏默认勿扰并在全屏时隐藏。</div>
    </div>
    <span className="island-symbol" aria-hidden><DesktopOutlined /></span>
    <div className="island-row island-timing island-position">
      <strong>显示位置</strong>
      <Segmented aria-label="显示位置" disabled={disabled} value={monitorMode}
        options={[{label:"固定屏幕",value:"fixed"}, {label:"跟随鼠标",value:"follow"},
          {label:"每屏显示",value:"all"}]}
        onChange={monitorMode => update({monitorMode})} />
    </div>
    {monitorMode === "follow" ? <div className="overlay-hint">展开期间停留在当前屏幕，收起后继续跟随。</div> :
      <div className="island-row island-timing">
        <span>{monitorMode === "all" ? "主监控条" : "所在屏幕"}</span>
        <Select className="island-screen" aria-label="所在屏幕" disabled={disabled}
          placeholder={anchor ? "原屏幕不可用，暂用邻近屏幕" : "系统主屏幕"}
          value={current ? current.x + ":" + current.y : undefined}
          onOpenChange={open => { if (open) reload(n => n+1); }}
          options={displays.map((d,i) => ({value:d.x + ":" + d.y,
            label:"屏幕 " + (i+1) + " · " + d.width + "×" + d.height + " · " + d.scale + "%"}))}
          onChange={key => {
            const d = displays.find(d => d.x + ":" + d.y === key);
            if (d) update({anchor:{edge:anchor?.edge ?? "top",offset:anchor?.offset ?? 5000,
              monitorX:d.x,monitorY:d.y}});
          }} />
      </div>}
    {failed && monitorMode !== "follow" && <div className="island-warning" role="status">
      无法读取屏幕列表。<Button type="link" size="small" onClick={() => reload(n => n + 1)}>重试</Button>
    </div>}
    {monitorMode === "all" && <div className="overlay-hint">各屏共享设置。拖动位置、拖入托盘应用请使用主监控条。</div>}
  </div>;
}
