use crate::{
    app::AppState,
    config::schema::OverlayConfig,
    error::{AppError, IpcError},
};
use tauri::{AppHandle, Manager};

mod bandwidth;
mod clipboard;
mod media;
mod shell;

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BandwidthProcess {
    pub pid: u32,
    pub name: String,
    pub upload_bytes_per_sec: u64,
    pub download_bytes_per_sec: u64,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardEntry {
    pub id: u64,
    pub kind: String,
    pub preview: String,
    pub width: u32,
    pub height: u32,
    pub at: i64,
}

#[derive(serde::Serialize, specta::Type)]
pub struct ClipboardPage {
    paused: bool,
    items: Vec<ClipboardEntry>,
}

pub(crate) fn configure(cfg: &OverlayConfig) {
    if !cfg.desktop || !cfg.clipboard_history {
        clipboard::reset();
    }
    if !cfg.desktop || !cfg.bandwidth_monitor {
        bandwidth::stop();
    }
}

#[tauri::command]
#[specta::specta]
pub async fn island_bandwidth(
    app: AppHandle,
    stop: bool,
) -> Result<Option<Vec<BandwidthProcess>>, IpcError> {
    if stop {
        bandwidth::stop();
        return Ok(None);
    }
    if !desktop(&app)?.bandwidth_monitor {
        return Err(AppError::Invalid("带宽排行未开启".into()).into());
    }
    Ok(tauri::async_runtime::spawn_blocking(bandwidth::sample)
        .await
        .map_err(AppError::Tauri)??)
}

#[tauri::command]
#[specta::specta]
pub async fn island_clipboard_history(
    app: AppHandle,
    action: String,
    id: Option<u64>,
) -> Result<ClipboardPage, IpcError> {
    let hwnd = if action == "copy" {
        app.get_webview_window(&super::window_cmd::active_overlay_label())
            .ok_or_else(|| AppError::NotFound("灵动岛".into()))?
            .hwnd()
            .map_err(AppError::Tauri)?
            .0 as isize
    } else {
        0
    };
    Ok(
        tauri::async_runtime::spawn_blocking(move || clipboard::run(&app, &action, id, hwnd))
            .await
            .map_err(AppError::Tauri)??,
    )
}

fn desktop(app: &AppHandle) -> Result<OverlayConfig, AppError> {
    let overlay = app.state::<AppState>().config.snapshot().overlay;
    if !overlay.desktop {
        return Err(AppError::Invalid("灵动岛已关闭".into()));
    }
    Ok(overlay)
}

#[tauri::command]
#[specta::specta]
pub async fn island_media(
    app: AppHandle,
    source: String,
    action: String,
    previous: Vec<String>,
) -> Result<media::IslandMedia, IpcError> {
    desktop(&app)?;
    Ok(
        tauri::async_runtime::spawn_blocking(move || media::read(source, action, previous))
            .await
            .map_err(AppError::Tauri)??,
    )
}

#[tauri::command]
#[specta::specta]
pub async fn island_files(
    app: AppHandle,
    paths: Vec<String>,
    drag: bool,
) -> Result<Vec<bool>, IpcError> {
    desktop(&app)?;
    if paths.is_empty() || paths.len() > 32 {
        return Err(AppError::Invalid("文件数超出范围".into()).into());
    }
    let (paths, status) = tauri::async_runtime::spawn_blocking(move || {
        let status: Vec<_> = paths.iter().map(|p| shell::available(p)).collect();
        (paths, status)
    })
    .await
    .map_err(AppError::Tauri)?;
    if drag && status.iter().all(|ok| *ok) {
        let window = app
            .get_webview_window(&super::window_cmd::active_overlay_label())
            .ok_or_else(|| AppError::NotFound("灵动岛".into()))?;
        let handle = window.hwnd().map_err(AppError::Tauri)?.0 as isize;
        let (tx, rx) = tokio::sync::oneshot::channel();
        window
            .run_on_main_thread(move || {
                let _ = tx.send(shell::drag(handle, paths));
            })
            .map_err(AppError::Tauri)?;
        rx.await.map_err(|_| AppError::Other("拖放中断".into()))??;
    }
    Ok(status)
}
