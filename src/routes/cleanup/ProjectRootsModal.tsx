import { useState } from "react";
import { MAX_PROJECT_ROOTS, normalizePathKey, normalizeProjectRoots, removeProjectRoot } from "@/routes/cleanupSelection";
import { CheckCircleOutlined, CloseOutlined, DeleteOutlined, EditOutlined, FolderAddOutlined, FolderOpenOutlined, SafetyCertificateOutlined } from "@ant-design/icons";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { displayPath } from "@/utils/path";
import { App, Button, Input, Modal, Popconfirm, Tooltip } from "antd";
import type { CleanupModel } from "./useCleanupModel";
import "./CleanupModal.css";
import "./ProjectRootsModal.css";

export default function ProjectRootsModal({ model }: { model: CleanupModel }) {
  const { message } = App.useApp();
  const { busy, onAddProjectRoot, onReplaceProjectRoot, persistProjectRoots, projectManagerOpen, projectRoots, setProjectManagerOpen } = model;
  const [input, setInput] = useState("");
  // Suggest only workspace parents that were actually observed by this scan.
  const suggestions = projectManagerOpen && projectRoots.length < MAX_PROJECT_ROOTS
    ? normalizeProjectRoots(model.categories.flatMap(c => c.paths)
        .filter(p => p.source === "project-discovery" && /[\\/](node_modules|target|\.next|\.nuxt)[\\/]*$/i.test(p.path))
        .map(p => displayPath(p.path).replace(/[\\/][^\\/]+[\\/]*$/, "")))
        .filter(p => !projectRoots.some(r => normalizePathKey(r) === normalizePathKey(p))).slice(0, 2)
    : [];
  const add = async () => {
    if (await onAddProjectRoot(input.trim())) setInput("");
  };
  return <Modal title={null} closable={false} open={projectManagerOpen} onCancel={() => setProjectManagerOpen(false)}
    footer={null} width={576} centered className="cleanup-modal cleanup-project-modal cl-dialog"
    styles={{ container: { padding: 0, overflow: "hidden" }, body: { padding: 0 } }}>
    <div className="project-scope cleanup-modal-shell">
      <header className="cleanup-modal-header">
        <span className="cleanup-modal-icon"><FolderOpenOutlined /></span>
        <div className="cleanup-modal-heading"><h2>项目目录管理</h2><p>添加常用工作区，优先检查缓存与编译产物</p></div>
        <Button type="text" className="cleanup-modal-close" icon={<CloseOutlined />} onClick={() => setProjectManagerOpen(false)} aria-label="关闭项目目录管理" />
      </header>
      <div className="project-scope-auto">
        <span><SafetyCertificateOutlined /> 自动扫描</span>
        <strong>用户目录</strong><strong>固定磁盘</strong>
        <span className="project-scope-auto-note">无需手动添加</span>
      </div>
      <section className="project-scope-content" aria-label="优先扫描目录">
        <div className="project-scope-toolbar">
          <div><h3>优先扫描目录 <span>{projectRoots.length} / {MAX_PROJECT_ROOTS}</span></h3><p>只清理匹配规则的缓存，保留项目源文件。</p></div>
        </div>
        <div className="project-scope-input">
          <Input aria-label="项目目录路径" value={input} allowClear placeholder="输入完整路径，或留空选择文件夹"
            disabled={busy || projectRoots.length >= MAX_PROJECT_ROOTS} onChange={e => setInput(e.target.value)} onPressEnter={() => void add()} />
          <Button type="primary" icon={<FolderAddOutlined />} disabled={busy || projectRoots.length >= MAX_PROJECT_ROOTS} onClick={() => void add()}>添加目录</Button>
        </div>
        {!!suggestions.length && <div className="project-scope-suggestions">快速添加
          {suggestions.map(path => <Button key={path} size="small" disabled={busy} title={path}
            onClick={() => void onAddProjectRoot(path)}>{path}</Button>)}
        </div>}
        <div className="project-scope-list">
          {projectRoots.length ? projectRoots.map((root, index) => {
            const readableRoot = displayPath(root);
            const name = readableRoot.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || readableRoot;
            return <article className="project-scope-root" key={normalizePathKey(root)}>
              <span className="project-scope-root-icon"><FolderOpenOutlined /></span>
              <div className="project-scope-root-copy">
                <strong>{name}</strong>
                <Tooltip title={readableRoot} placement="topLeft"><button type="button" title={`在文件管理器中定位：${readableRoot}`} onClick={() => void revealItemInDir(root).catch(() => message.error("无法定位此目录，请检查目录是否仍存在或有访问权限"))}>{readableRoot}</button></Tooltip>
              </div>
              <div className="project-scope-root-actions">
                <Tooltip title="替换目录"><Button type="text" size="small" icon={<EditOutlined />} aria-label={`替换目录 ${root}`} disabled={busy} onClick={() => void onReplaceProjectRoot(index)} /></Tooltip>
                <Popconfirm title="移除此扫描目录？" description="仅移除扫描配置，磁盘上的文件会保留。" disabled={busy} onConfirm={() => persistProjectRoots(removeProjectRoot(projectRoots, index))}>
                  <Button type="text" danger size="small" icon={<DeleteOutlined />} aria-label={`移除目录 ${root}`} disabled={busy} />
                </Popconfirm>
              </div>
            </article>;
          }) : <div className="project-scope-empty">
            <span><FolderAddOutlined /></span><strong>添加你的第一个工作区</strong>
            <p>选择存放项目的文件夹，扫描时会优先检查。<br />暂不添加也可使用自动扫描。</p>
          </div>}
        </div>
      </section>
      <footer className="project-scope-footer cleanup-modal-footer">
        <span><CheckCircleOutlined /> 更改自动保存</span>
        <Popconfirm title="清空全部项目目录？" description="仅移除扫描配置，磁盘上的文件会保留。" onConfirm={() => persistProjectRoots([])} disabled={busy || projectRoots.length === 0}>
          <Button type="text" danger disabled={busy || projectRoots.length === 0}>清空列表</Button>
        </Popconfirm>
        <Button onClick={() => setProjectManagerOpen(false)}>完成</Button>
      </footer>
    </div>
  </Modal>;
}
