import { useState } from "react";
import { Button, Drawer, Empty, Input } from "antd";
import { SearchOutlined, WarningOutlined } from "@ant-design/icons";
import type { ScanResult } from "@/bindings";
import type { CleanupModel } from "./useCleanupModel";
import { MAX_PROJECT_ROOTS, normalizePathKey, normalizeProjectRoots } from "../cleanupSelection";
import { displayPath } from "@/utils/path";

function parseWarning(text: string) {
  const split = text.search(/:\s+|：/);
  const path = split < 0 ? "" : displayPath(text.slice(0, split));
  const root = path.match(/^(?:[a-z]:[\\/][^\\/]+|\\\\[^\\]+\\[^\\]+)/i)?.[0] ?? "";
  return { path, root, reason: split < 0 ? text : text.slice(split + 1).trim() };
}

export default function SkippedItems({ model }: { model: CleanupModel }) {
  // Adding a root invalidates the actionable scan. Keep its diagnostics open
  // so the user can add more directories before rescan.
  const [opened, show] = useState<ScanResult | null>(null);
  const [query, search] = useState("");
  const [root, filter] = useState("");
  const scan = opened ?? model.cleanupCache;
  if (!scan || (!scan.skippedPaths && !scan.warnings.length)) return null;
  const added = new Set(model.projectRoots.map(normalizePathKey));
  const full = added.size >= MAX_PROJECT_ROOTS;
  const warnings = scan.warnings.map(parseWarning);
  const groups = [...new Set(warnings.map(w => w.root).filter(Boolean))];
  const filtered = warnings.filter(w => (!root || w.root === root)
    && (w.path + " " + w.reason).toLowerCase().includes(query.trim().toLowerCase()));
  const title = scan.skippedPaths ? `跳过 ${scan.skippedPaths.toLocaleString()} 项` : "扫描提示";
  return <>
    {model.cleanupCache && <button className="cl-skipped" onClick={() => {
      filter("");
      search("");
      show(scan);
    }}>
      <WarningOutlined /> {title}{warnings.length > 0 && `（${warnings.length} 条）`}
    </button>}
    <Drawer open={!!opened} title={`${title} · ${warnings.length} 条记录`} className="cl-drawer"
      size="min(460px, 100vw)" onClose={() => show(null)} destroyOnHidden>
      <Input prefix={<SearchOutlined />} placeholder="搜索跳过的路径或原因" allowClear value={query} onChange={e => search(e.target.value)} />
      <div className="cl-groups">
        {["", ...groups].map(g => <button key={g} aria-pressed={root === g} onClick={() => filter(g)}>{g || "全部"}</button>)}
      </div>
      {scan.skippedPaths > warnings.length && <p>仅保留了部分原因，以下为可查的 {filtered.length} 条记录。</p>}
      <div className="cl-warning-list">
        {filtered.map((w,i) => {
          const canAdd = w.reason.includes("项目发现深度边界") && normalizeProjectRoots([w.path]).length > 0;
          const exists = added.has(normalizePathKey(w.path));
          return <article key={i}>
            <div>{w.path && <code>{w.path}</code>}{w.reason}</div>
            {canAdd && <Button size="small" disabled={exists || full || model.busy}
              onClick={() => void model.onAddProjectRoot(w.path)}>
              {exists ? "已加入" : full ? "目录已满" : "加入扫描根"}
            </Button>}
          </article>;
        })}
        {!filtered.length && <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description={warnings.length ? "未找到匹配记录" : "没有详细记录"} />}
      </div>
      {!model.cleanupCache && <Button type="primary" onClick={() => {
        show(null);
        model.onScanButton();
      }}>按新目录重新扫描</Button>}
    </Drawer>
  </>;
}
