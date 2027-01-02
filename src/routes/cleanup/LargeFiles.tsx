import { useEffect, useState } from "react";
import { useLocation } from "react-router-dom";
import { Button, InputNumber, Modal, Table, Alert } from "antd";
import { FolderOpenOutlined, SearchOutlined } from "@ant-design/icons";
import { open } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { create } from "zustand";
import { commands, type LargeFileScanResult } from "@/bindings";
import { fmtBytes } from "@/utils/format";
import { errorMessage } from "@/utils/errorMessage";

export const useLargeFiles = create<{
  size: number;
  busy: boolean;
  result?: LargeFileScanResult;
  error?: string;
  id?: number;
  root?: string;
  count: number;
  stopping: boolean;
}>(() => ({ size: 100, busy: false, count: 0, stopping: false }));
const set = useLargeFiles.setState;
async function stopScan(id: number) {
  const current = () => useLargeFiles.getState().busy && useLargeFiles.getState().id === id;
  if (!current()) return;
  set({ stopping: true, error: undefined });
  try {
    if (await commands.cancelIslandJob(id)) return;
    if (current()) set({ stopping: false, error: "未能停止扫描，请重试" });
  } catch (error) {
    if (current()) set({ stopping: false, error: "停止扫描失败，" + errorMessage(error) });
  }
}
async function scan(size: number) {
  try {
    const root = await open({ directory: true, multiple: false, title: "选择要检查的文件夹" });
    if (!root || useLargeFiles.getState().busy) return;
    set({ root, busy: true, result: undefined, error: undefined, id: undefined, count: 0, stopping: false });
    try {
      let seq = 0;
      const off = await listen<{ kind: string; seq: number; id: number; count: number; state: string }>(
        "island:job",
        ({ payload: j }) => {
          if (j.kind !== "large" || j.seq <= seq || !useLargeFiles.getState().busy) return;
          seq = j.seq;
          set({ id: j.id, count: j.count, stopping: j.state === "stopping" || useLargeFiles.getState().stopping });
        },
      );
      try {
        set({ result: await commands.scanLargeFiles({ root, minSizeMb: size, limit: 100 }), error: undefined });
      } finally {
        off();
      }
    } finally {
      set({ busy: false });
    }
  } catch (error) {
    set({ error: errorMessage(error) });
  }
}

export default function LargeFiles({ disabled }: { disabled: boolean }) {
  const [visible, show] = useState(false);
  const { size, root, busy, result, id, count, error, stopping } = useLargeFiles();
  const minimum = (value: number) => {
    if (!busy && value !== size) set({ size: value, result: undefined, error: undefined });
  };
  const location = useLocation();
  useEffect(() => {
    if (location.state?.large) show(true);
  }, [location]);
  return (
    <>
      <Button icon={<SearchOutlined />} disabled={disabled} onClick={() => show(true)}>
        {busy ? "扫描中…" : "大文件"}
      </Button>
      <Modal centered title={<div className="cl-large-heading"><span><SearchOutlined /></span>
        <div>大文件扫描<small>快速定位占用磁盘空间的大体积文件</small></div>
      </div>} width={576} className="cl-dialog cl-large" open={visible} onCancel={() => show(false)} footer={null}>
        <div className="cl-thresholds">
          快捷阈值
          {[100, 500, 1024, 5120].map(n => <button key={n} disabled={busy} aria-pressed={size === n}
            onClick={() => minimum(n)}>{n >= 1024 ? n / 1024 + " GB" : n + " MB"}</button>)}
        </div>
        <div className="cl-large-form">
          <InputNumber
            aria-label="文件大小下限"
            min={1}
            max={1048576}
            precision={0}
            value={size}
            disabled={busy}
            onChange={(v) => minimum(v ?? 100)}
          />{" "}
          MB 及以上
          {!busy && <Button type="primary" icon={<FolderOpenOutlined />} disabled={disabled} onClick={() => void scan(size)}>
            选择目录并扫描
          </Button>}
          {busy && (
            <Button disabled={!id || stopping} onClick={() => id && void stopScan(id)}>
              {stopping ? "正在停止" : "停止"}
            </Button>
          )}
        </div>
        {(busy || result) && <div className="cl-large-root" title={root}><FolderOpenOutlined /> {root}</div>}
        {busy && <div className="cl-pulse" />}
        <p aria-live="polite">
          {busy
            ? "已检查 " + count.toLocaleString() + " 个文件"
            : result
              ? (result.cancelled ? "已停止 · " : "") +
                "已检查 " +
                result.totalScanned.toLocaleString() +
                " 个文件，列出 " +
                result.files.length +
                " 项"
              : "只读检查所选目录，按大小列出前 100 个文件，支持后台运行。"}
        </p>
        {error && <Alert type="error" title={error} />}
        {result && result.skipped > 0 && <Alert type="warning" showIcon
          title={`结果不完整，已跳过 ${result.skipped.toLocaleString()} 个文件或目录`}
          description="可能包含无法读取的项目、链接、系统目录或超出扫描深度的目录。" />}
        {result && (
          <Table
            size="small"
            rowKey="path"
            dataSource={result.files}
            pagination={{ pageSize: 8, showSizeChanger: false }}
            columns={[
              { title: "文件路径", dataIndex: "path", ellipsis: true },
              { title: "大小", dataIndex: "sizeBytes", width: 110, render: (n) => fmtBytes(n) },
              {
                title: "定位",
                width: 58,
                render: (_, f) => (
                  <Button
                    type="text"
                    icon={<FolderOpenOutlined />}
                    aria-label="在文件夹中显示"
                    onClick={() => void revealItemInDir(f.path).catch((e) => set({ error: errorMessage(e) }))}
                  />
                ),
              },
            ]}
          />
        )}
      </Modal>
    </>
  );
}
