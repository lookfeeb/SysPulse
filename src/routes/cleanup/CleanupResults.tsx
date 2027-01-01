import { useEffect, useRef, useState } from "react";
import { App, Button, Checkbox, Empty, Select, Tooltip } from "antd";
import { DownOutlined, FolderOpenOutlined, CodeOutlined, ScanOutlined, CheckCircleOutlined } from "@ant-design/icons";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { fmtBytes } from "@/utils/format";
import { displayPath } from "@/utils/path";
import { normalizePathKey, PROGRAMMING_CATEGORY_ID, type DisplayCategory } from "../cleanupSelection";
import type { CleanupModel } from "./useCleanupModel";

const colors = ["#10b981","#3b82f6","#0ea5e9","#f59e0b","#8b5cf6","#64748b","#ec4899","#f97316","#6366f1"];
const presets = { safe: "仅选安全项", daily: "日常缓存（不含编程）", all: "全选", clear: "清空" } as const;
const filters = { all: "全部", safe: "安全", caution: "谨慎", advanced: "高级" } as const;

export function SpaceOverview({ model: m, locate }: { model: CleanupModel; locate: (id: string) => void }) {
  const { cleanupCache: scan, lastCleanResult: result, categoryRows: rows } = m;
  if (!scan) return <section className="cl-card cl-empty">
    <span>{m.scanning || !result ? <ScanOutlined spin={m.scanning} /> : <CheckCircleOutlined/>}</span>
    <h2>{m.scanning ? "正在统计可清理空间" : result ? "已释放 " + fmtBytes(result.freedBytes) : "扫描磁盘空间"}</h2>
    <p>{m.scanning ? "扫描完成后可按类别查看和选择缓存。" : result ? "重新扫描可查看剩余缓存。" : "先检查缓存和临时文件，确认后再清理。"}</p>
  </section>;
  const percent = scan.totalSizeBytes ? Math.min(100, 100 * m.totalSelected / scan.totalSizeBytes) : 0;
  const segments = rows.map(({category}, i) => ({ ...category, color: colors[i % colors.length] })).filter(c => c.sizeBytes > 0);
  return <section className="cl-card cl-space" aria-label="磁盘清理概览">
    <div className="cl-metrics">
      <div>发现可清理空间<strong>{fmtBytes(scan.totalSizeBytes)}</strong>{rows.length} 个类别 · {m.totalPathCount} 条路径</div>
      <div>已选清理<strong>{fmtBytes(m.totalSelected)}</strong>{m.selectedPathCount} 条路径 · {m.compactNumber(m.selectedFiles)} 个文件</div>
    </div>
    <div className="cl-dist"><b>空间分布</b><span>已选占比 {percent.toFixed(2)}%</span></div>
    <div className="cl-track">
      {segments.map(c => <Tooltip key={c.id} title={c.name + " · " + fmtBytes(c.sizeBytes)}>
        <button style={{ background: c.color, flexGrow: c.sizeBytes }} aria-label={`定位${c.name}`} onClick={() => locate(c.id)} />
      </Tooltip>)}
    </div>
    <div className="cl-legend">{segments.map(c =>
      <button key={c.id} onClick={() => locate(c.id)} title={fmtBytes(c.sizeBytes)}><i style={{background:c.color}}/>{c.name}</button>
    )}</div>
    <div className="cl-presets"><b>快捷策略</b>
      {(Object.keys(presets) as (keyof typeof presets)[]).map(key =>
        <button key={key} disabled={m.readOnly} onClick={() => m.applyPreset(key)}>{presets[key]}</button>)}
    </div>
  </section>;
}

function Paths({ category, model: m }: { category: DisplayCategory; model: CleanupModel }) {
  const { message } = App.useApp();
  return <div className="cl-paths">
    <div><b>路径明细</b><Button type="link" size="small" onClick={() => m.openDetail(category)}>查看全部规则</Button></div>
    {(category.childCategories ?? [category]).map(child => child.paths.map(path => {
      const label = displayPath(path.path);
      return <div key={child.id + path.path}>
        <Checkbox aria-label={`选择路径 ${label}`} disabled={m.readOnly}
          checked={m.selected.has(child.id) && !m.excludedPaths.has(normalizePathKey(path.path))}
          onChange={() => m.togglePath(child, path)} />
        <button title={`在文件管理器中定位：${label}`} onClick={() =>
          void revealItemInDir(path.path).catch(() => message.error("无法定位此目录，请检查目录或访问权限"))}>
          <FolderOpenOutlined /><span>{label}</span>
          <small title={path.matchedRule}>{category.childCategories && child.name + " · "}{path.matchedRule}</small>
        </button>
        <span>{fmtBytes(path.sizeBytes)}<small>{m.compactNumber(path.fileCount)} 个文件</small></span>
      </div>;
    }))}
  </div>;
}

export default function CleanupResults({ model: m, focus }: { model: CleanupModel; focus?: { id: string } }) {
  const [risk, setRisk] = useState<keyof typeof filters>("all");
  const [sort, setSort] = useState("default");
  const [expanded, expand] = useState<string>();
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!focus) return;
    setRisk("all");
    expand(focus.id);
    const frame = requestAnimationFrame(() => {
      list.current?.querySelector(".cl-row.is-open .cl-main")?.scrollIntoView({ block: "center" });
    });
    return () => cancelAnimationFrame(frame);
  }, [focus]);

  const rows = m.categoryRows.filter(r => risk === "all" || r.category.riskLevel === risk);
  if (sort === "size") rows.sort((a,b) => b.category.sizeBytes - a.category.sizeBytes);
  if (sort === "risk") {
    const levels = { safe:0, caution:1, advanced:2 };
    rows.sort((a,b) => levels[a.category.riskLevel] - levels[b.category.riskLevel]);
  }
  const max = Math.max(1, ...m.categoryRows.map(r => r.category.sizeBytes));
  return <section className="cl-card cl-results" ref={list} aria-label="扫描结果">
    <div className="cl-tools">
      <div>{(Object.keys(filters) as (keyof typeof filters)[]).map(key =>
        <button key={key} aria-pressed={risk === key} onClick={() => setRisk(key)}>
          {filters[key]} <small>{m.categoryRows.filter(r => key === "all" || r.category.riskLevel === key).length}</small>
        </button>)}</div>
      <label>排序 <Select aria-label="结果排序" size="small" value={sort} onChange={setSort}
        options={[{value:"default",label:"默认顺序"},{value:"size",label:"占用空间降序"},{value:"risk",label:"安全优先"}]} /></label>
    </div>
    <div className="cl-cols cl-head"><span>清理项目（点击展开路径明细）</span><span>路径</span><span>占用空间</span><span>已选空间</span></div>
    {rows.map(({category:c, selection:s, selectedSize, selectedFiles}) => {
      const open = expanded === c.id;
      const meta = m.riskMeta(c.riskLevel);
      return <article key={c.id} className={"cl-row" + (open ? " is-open" : "")}>
        <div className="cl-main">
          <Checkbox aria-label={`选择${c.name}`} checked={s.checked} indeterminate={s.indeterminate}
            disabled={m.readOnly || !c.paths.length} onChange={() => m.toggleCategory(c)} />
          <button className="cl-cols" aria-expanded={open} onClick={() => expand(open ? undefined : c.id)}>
            <i style={{width: (100 * c.sizeBytes / max) + "%"}} />
            <span className="cl-title">
              <span>{c.id === PROGRAMMING_CATEGORY_ID ? <CodeOutlined /> : m.categoryIcon(c.id)}</span>
              <span><b>{c.name}</b> <span className="cleanup-risk-pill" style={{color:meta.color,background:meta.background}}>{meta.label}</span>
                <small title={c.description}>{c.minAgeDays != null && `仅 ${c.minAgeDays} 天以上 · `}{c.description}</small>
              </span>
            </span>
            <span>{s.checkedPathCount}/{s.totalPathCount}</span><b>{fmtBytes(c.sizeBytes)}</b>
            <span className={s.checkedPathCount ? "selected" : ""}>{fmtBytes(selectedSize)}<small>{m.compactNumber(selectedFiles)} 文件</small></span>
            <DownOutlined />
          </button>
        </div>
        {open && <Paths model={m} category={c} />}
      </article>;
    })}
    {!rows.length && <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="没有符合条件的清理项目"/>}
  </section>;
}
