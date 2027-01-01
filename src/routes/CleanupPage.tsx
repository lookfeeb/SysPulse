import { useState } from "react";
import { Alert, Button, Modal, Progress } from "antd";
import { DatabaseOutlined, FolderOpenOutlined, ScanOutlined, StopOutlined, DeleteOutlined, ExclamationCircleOutlined, ThunderboltOutlined } from "@ant-design/icons";
import { MAX_PROJECT_ROOTS } from "./cleanupSelection";
import { fmtBytes } from "@/utils/format";
import CleanupDetailModal from "./cleanup/CleanupDetailModal";
import CleanupResultNotice from "./cleanup/CleanupResultNotice";
import LargeFiles, { useLargeFiles } from "./cleanup/LargeFiles";
import ProjectRootsModal from "./cleanup/ProjectRootsModal";
import { type CleanupModel, useCleanupModel } from "./cleanup/useCleanupModel";
import CleanupResults, { SpaceOverview } from "./cleanup/CleanupResults";
import SkippedItems from "./cleanup/SkippedItems";
import "./cleanup/CleanupPage.css";

function ScanStatus({ model: m, largeBusy }: { model: CleanupModel; largeBusy: boolean }) {
  const { cleanupCache: scan, scanning, cleaning, scanProgress, cleanProgress, scanButton, compactNumber: count } = m;
  const status = cleaning ? "正在清理" : scanning ? m.progressMeta.label : scan
    ? "扫描快照 · " + m.scanTime : m.lastCleanResult ? "清理已结束" : "准备就绪";
  return <section className="cl-card cl-status" aria-label="扫描状态">
    <div className="cl-status-head">
      <b><i className={m.busy ? "busy" : m.scanIncomplete ? "warning" : ""} />{status}</b>
      <SkippedItems model={m} />
    </div>
    <div className="cl-telemetry">
      <div><strong>{count(scanning ? scanProgress?.scannedPaths ?? 0 : scan?.scannedPaths ?? 0)}</strong>已检查项</div>
      <div><strong>{scan ? (scan.durationMs / 1000).toFixed(1) + " s" : "—"}</strong>扫描用时</div>
    </div>
    {m.busy ? <div className="cl-job" aria-live="polite">
      <b>{cleaning ? cleanProgress?.currentCategory : scanProgress?.phase}</b>
      <p title={m.heroScanDetail}>{m.heroScanDetail}</p>
      {cleaning && cleanProgress ? <>
        <Progress size="small" percent={cleanProgress.percent} />
        已释放 {fmtBytes(cleanProgress.freedBytes)} · {count(cleanProgress.deletedFiles)} 个文件
      </> : <><div className="cl-pulse" />目录发现 {count(m.heroScoutTasks)} · 缓存检查 {count(m.heroEngineerTasks)} · 跳过 {count(scanProgress?.skippedPaths ?? 0)}</>}
    </div> : <p>扫描与清理可在后台继续，切换页面不会中断。</p>}
    <Button block type="primary" danger={scanButton.danger} disabled={scanButton.disabled || (largeBusy && !m.busy)}
      icon={m.busy ? <StopOutlined/> : <ScanOutlined/>} onClick={m.onScanButton}>
      {!m.busy && (scan || m.lastCleanResult || m.cleanError) ? "重新扫描" : scanButton.label}
    </Button>
  </section>;
}

function CleanupAction({ model: m, largeBusy }: { model: CleanupModel; largeBusy: boolean }) {
  const [confirm, setConfirm] = useState(false);
  const size = fmtBytes(m.totalSelected);
  const summary = `已选 ${m.categoryRows.filter(row => row.selection.checkedPathCount).length} 个类别 · ${m.selectedPathCount} 条路径 · ${m.compactNumber(m.selectedFiles)} 个文件`;
  const disabled = !m.canClean || largeBusy;
  if (m.cleaning && m.cleanProgress) {
    const progress = m.cleanProgress;
    return <Modal centered open={confirm} title="正在清理磁盘" width={448} className="cl-confirm cl-cleaning"
      onCancel={() => setConfirm(false)} footer={<>
        <Button danger disabled={m.scanButton.disabled} onClick={m.onScanButton}>{m.scanButton.label}</Button>
        <Button type="primary" onClick={() => setConfirm(false)}>转到后台</Button>
      </>}>
      <div role="status">
        <strong>{progress.currentCategory}</strong>
        <Progress percent={progress.percent} status="active" />
        <div className="cl-current-path" title={m.heroScanDetail}>{m.heroScanDetail}</div>
        <p>已释放 {fmtBytes(progress.freedBytes)} · 已清理 {m.compactNumber(progress.deletedFiles)} 个文件</p>
      </div>
    </Modal>;
  }
  if (!m.selectedPathCount || m.readOnly) return null;
  return <>
    <footer className="cl-action">
      <span className="cl-mark"><ThunderboltOutlined /></span>
      <div><strong>预计释放 <em>{size}</em></strong><small>{summary}</small></div>
      <Button type="text" onClick={() => m.applyPreset("clear")}>取消选择</Button>
      <Button danger type="primary" disabled={disabled} icon={<DeleteOutlined />} onClick={() => setConfirm(true)}>清理 {size}</Button>
    </footer>
    <Modal className="cl-confirm" open={confirm} centered width={448} title={<><ExclamationCircleOutlined /> 确认执行磁盘清理？</>}
      okText="确认清理" cancelText="取消" onCancel={() => setConfirm(false)}
      okButtonProps={{ danger: true, disabled }} onOk={() => { if (!disabled) void m.onClean().finally(() => setConfirm(false)); }}>
      <strong>预计释放 {size}</strong><p>{summary}</p>
      <div className="cl-confirm-list">
        {m.categoryRows.filter(row => row.selection.checkedPathCount).map(({category, selectedSize}) =>
          <div key={category.id}><span>{category.name} · {m.riskMeta(category.riskLevel).label}</span><b>{fmtBytes(selectedSize)}</b></div>)}
      </div>
      {m.selectedAdvanced && <p>包含高级维护项，请确认已核对路径和匹配规则。</p>}
      {m.selectedCaution && <p>包含可再生成的缓存，下次使用时可能需要重新下载。</p>}
      <p>清理后无法撤销。被占用或扫描后发生变化的文件会保留。</p>
    </Modal>
  </>;
}

export default function CleanupPage() {
  const m = useCleanupModel();
  const largeBusy = useLargeFiles(s => s.busy);
  const [focus, setFocus] = useState<{ id: string }>();
  return <div className="cleanup-page">
    <header className="cl-top">
      <span className="cl-mark"><DatabaseOutlined /></span>
      <div><h1>磁盘清理</h1><p>检查缓存与临时文件，释放磁盘空间</p></div>
      <nav>
        <LargeFiles disabled={m.busy}/>
        <Button icon={<FolderOpenOutlined />} disabled={m.busy} onClick={() => m.setProjectManagerOpen(true)}>
          项目目录 <small>{m.projectRoots.length}/{MAX_PROJECT_ROOTS}</small>
        </Button>
      </nav>
    </header>
    {m.cleanError && <Alert type="error" showIcon title="清理失败，请重新扫描" description={m.cleanError} />}
    {m.scanIncomplete && <Alert type="warning" showIcon title="扫描结果不完整" description="请重新完成扫描后再清理。" />}
    <div className="cl-overview">
      <SpaceOverview model={m} locate={id => setFocus({ id })} />
      <ScanStatus model={m} largeBusy={largeBusy} />
    </div>
    {m.lastCleanResult && !m.scanning && <CleanupResultNotice result={m.lastCleanResult} />}
    {m.cleanupCache && <>
      <CleanupResults model={m} focus={focus} key={m.cleanupCache.scanId} />
      <CleanupAction model={m} largeBusy={largeBusy} />
    </>}
    <CleanupDetailModal model={m}/>
    <ProjectRootsModal model={m}/>
  </div>;
}
