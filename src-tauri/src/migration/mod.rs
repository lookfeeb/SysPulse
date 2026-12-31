//! One-time, copy-only upgrade. Never enumerate an entire old AppData root:
//! per-user NSIS installs can share that directory with the executable.
mod instance;
#[cfg(test)]
mod tests;

use crate::paths;
use anyhow::{bail, ensure, Context, Result};
use rusqlite::{Connection, DatabaseName, OpenFlags};
use std::{
    fs::{self, File},
    io::{self, ErrorKind},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};
use windows::{
    core::{w, HSTRING},
    Win32::{
        Storage::FileSystem::{MoveFileExW, FILE_ATTRIBUTE_REPARSE_POINT, MOVEFILE_WRITE_THROUGH},
        UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR},
    },
};

const OLD_ID: &str = "com.syspulse.app";
const NEW_ID: &str = "com.sysora.app";
const DONE: &str = ".sysora-import-v1";

pub(crate) fn report(error: &anyhow::Error) {
    let text = HSTRING::from(format!(
        "启动已暂停，旧版数据已保留。请排查后重试。\n\n{error:#}"
    ));
    unsafe {
        MessageBoxW(None, &text, w!("Sysora"), MB_ICONERROR);
    }
}

pub(crate) fn prepare() -> Result<instance::LegacyGuard> {
    let guard = instance::LegacyGuard::acquire(OLD_ID)?;
    let roaming = dirs::config_dir().context("无法定位 APPDATA")?;
    let local = dirs::data_local_dir().context("无法定位 LOCALAPPDATA")?;
    migrate(&roaming, &local)?;
    Ok(guard)
}

fn migrate(roaming: &Path, local: &Path) -> Result<()> {
    let config = roaming.join("Sysora");
    let data = local.join("Sysora");
    let profile = local.join(NEW_ID);
    import_once(&config, || {
        let old = roaming.join("SysPulse");
        if exists(&old)? {
            copy_item(&old.join("config.toml"), &config.join("config.toml"), false)?;
            copy_item(
                &old.join("traffic.db"),
                &config.join(paths::TRAFFIC_DB),
                true,
            )?;
        }
        Ok(())
    })
    .context("配置或流量历史迁移失败")?;
    import_once(&data, || {
        let old = local.join("SysPulse");
        if !exists(&old)? {
            return Ok(());
        }
        // Do not race an old recovery guardian still restoring shell settings.
        let lock = old.join("island-restore.lock");
        let _lease = if exists(&lock)? {
            Some(
                File::options()
                    .read(true)
                    .share_mode(0)
                    .open(lock)
                    .context("旧版灵动岛仍在恢复")?,
            )
        } else {
            None
        };
        for name in ["cleanup-hotspots-v1.json", "island-restore.json"] {
            copy_item(&old.join(name), &data.join(name), false)?;
        }
        let ai = old.join("ai-tools");
        if exists(&ai)? {
            let new = data.join("ai-tools");
            directory(&new)?;
            copy_item(&ai.join("ai-tools.db"), &new.join(paths::AI_DB), true)?;
            copy_item(
                &ai.join("mcp-oauth.json"),
                &new.join("mcp-oauth.json"),
                false,
            )?;
        }
        let logs = old.join("logs");
        if exists(&logs)? {
            let new = data.join("logs");
            directory(&new)?;
            for entry in fs::read_dir(logs)? {
                let entry = entry?;
                if entry.file_name().to_string_lossy().starts_with("app.log") {
                    copy_item(&entry.path(), &new.join(entry.file_name()), false)?;
                }
            }
        }
        Ok(())
    })
    .context("AI、日志或灵动岛数据迁移失败")?;
    import_once(&profile, || {
        let old = local.join(OLD_ID);
        if !exists(&old)? {
            return Ok(());
        }
        // Only the two app storage types, never cookies, browser caches or credentials.
        for prefix in ["EBWebView/Default", "Default"] {
            let mut from = old.clone();
            let mut to = profile.clone();
            for part in Path::new(prefix) {
                from.push(part);
                if !exists(&from)? {
                    break;
                }
                to.push(part);
                directory(&to)?;
            }
            if from != old.join(prefix) || !exists(&from)? {
                continue;
            }
            for store in ["IndexedDB", "Local Storage"] {
                let source = from.join(store);
                let target = to.join(store);
                if exists(&source)? && !exists(&target)? {
                    publish(&target, |tmp| copy_tree(&source, tmp))?;
                }
            }
        }
        Ok(())
    })
    .context("WebView2 存储迁移失败，请确认旧版已完全退出")?;
    Ok(())
}

fn import_once(dir: &Path, import: impl FnOnce() -> Result<()>) -> Result<()> {
    directory(dir)?;
    let done = dir.join(DONE);
    if !exists(&done)? {
        import()?;
        File::create_new(done)?.sync_all()?;
    }
    Ok(())
}

fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            ensure!(
                meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0,
                "不自动迁移重解析点 {}",
                path.display()
            );
            Ok(true)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn directory(path: &Path) -> Result<()> {
    if !exists(path)? {
        fs::create_dir(path)?;
    }
    ensure!(path.is_dir(), "目标目录不可用 {}", path.display());
    Ok(())
}

// Windows MoveFileEx without REPLACE_EXISTING is a same-volume no-clobber publish.
fn publish(target: &Path, write: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let tmp = target.with_file_name(format!(".sysora-{}.tmp", uuid::Uuid::new_v4()));
    let result = write(&tmp).and_then(|_| {
        unsafe {
            MoveFileExW(
                &HSTRING::from(tmp.as_path()),
                &HSTRING::from(target),
                MOVEFILE_WRITE_THROUGH,
            )?;
        }
        Ok(())
    });
    if result.is_err() {
        if tmp.is_dir() {
            let _ = fs::remove_dir_all(&tmp);
        } else {
            let _ = fs::remove_file(&tmp);
        }
    }
    result.with_context(|| format!("无法迁移 {}", target.display()))
}

fn copy_item(source: &Path, target: &Path, sqlite: bool) -> Result<()> {
    if exists(target)? {
        ensure!(target.is_file(), "文件名冲突 {}", target.display());
        return Ok(());
    }
    if !exists(source)? {
        return Ok(());
    }
    ensure!(source.is_file(), "源文件不可用 {}", source.display());
    if sqlite {
        for suffix in ["-wal", "-shm", "-journal"] {
            let sidecar = |p: &Path| {
                p.with_file_name(format!(
                    "{}{suffix}",
                    p.file_name().unwrap().to_string_lossy()
                ))
            };
            exists(&sidecar(source))?;
            ensure!(
                !exists(&sidecar(target))?,
                "目标数据库存在孤立日志，请先备份并检查"
            );
        }
    }
    publish(target, |tmp| {
        if !sqlite {
            return copy_file(source, tmp);
        }
        let db = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.backup(DatabaseName::Main, tmp, None)?;
        {
            let check = Connection::open(tmp)?;
            let mode: String = check.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0))?;
            ensure!(mode == "delete", "数据库快照未合并");
            let integrity: String = check.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
            ensure!(integrity == "ok", "数据库完整性检查失败");
        }
        File::options().write(true).open(tmp)?.sync_all()?;
        Ok(())
    })
}

fn copy_file(from: &Path, to: &Path) -> Result<()> {
    let mut input = File::options().read(true).share_mode(1).open(from)?;
    let mut output = File::create_new(to)?;
    io::copy(&mut input, &mut output)?;
    output.sync_all()?;
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        let item = entry?;
        let file = item.path();
        let dest = to.join(item.file_name());
        if !exists(&file)? {
            bail!("迁移期间 WebView 文件发生变化");
        }
        if file.is_dir() {
            copy_tree(&file, &dest)?;
        } else {
            copy_file(&file, &dest)?;
        }
    }
    Ok(())
}
