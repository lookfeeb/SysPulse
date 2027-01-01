use super::window_cmd::active_overlay_label;
use crate::{
    app::AppState,
    error::{AppError, IpcError},
};
use tauri::{AppHandle, Emitter, Manager};
#[cfg(windows)]
mod coding;
pub(crate) mod dock;
#[cfg(windows)]
pub(crate) mod hooks;
#[cfg(windows)]
mod notifications;
#[cfg(windows)]
mod process;
#[cfg(windows)]
pub(crate) mod takeover;
#[cfg(windows)]
mod tray_apps;
#[cfg(windows)]
mod volume;

/// Zero toggles mute. Signed wheel steps adjust the default render endpoint.
#[tauri::command]
#[specta::specta]
pub async fn island_volume(app: AppHandle, steps: i8) -> Result<(u8, bool), IpcError> {
    let cfg = app.state::<AppState>().config.snapshot().overlay;
    if !cfg.desktop || !cfg.wheel_volume || !(-5..=5).contains(&steps) {
        return Err(AppError::Invalid("音量手势未开启或步长无效".into()).into());
    }
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(move || volume::adjust(steps))
        .await
        .map_err(AppError::Tauri)?
        .map_err(Into::into);
    #[cfg(not(windows))]
    Err(AppError::Invalid("仅支持 Windows".into()).into())
}

#[derive(Default, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TakeoverStatus {
    folded: Vec<String>,
    hidden: Vec<String>,
    banners: u32,
    hooks: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    codex_review: Option<CodexReview>,
    warnings: Vec<String>,
}

#[derive(Clone, serde::Serialize, specta::Type)]
pub struct CodexReview {
    trusted: u32,
    disabled: u32,
    total: u32,
}

#[tauri::command]
#[specta::specta]
pub async fn island_hook_plan() -> Vec<(String, String, Vec<String>)> {
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(hooks::preview)
        .await
        .unwrap_or_default();
    #[cfg(not(windows))]
    vec![]
}

#[tauri::command]
#[specta::specta]
pub async fn island_trust_codex(window: tauri::WebviewWindow) -> Result<bool, IpcError> {
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(move || hooks::confirm(window))
        .await
        .map_err(AppError::Tauri)?
        .map_err(|s| AppError::Invalid(s.into()).into());
    #[cfg(not(windows))]
    {
        let _ = window;
        Ok(false)
    }
}

#[tauri::command]
#[specta::specta]
pub async fn island_takeover_status(app: AppHandle) -> Result<TakeoverStatus, IpcError> {
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(move || {
        let mut status = takeover::sync(&app);
        if status.hooks.iter().any(|client| client == "Codex") {
            status.codex_review = hooks::codex_review();
        }
        tray_apps::check_visible(&mut status);
        status
    })
    .await
    .map_err(|e| AppError::Tauri(e).into());
    #[cfg(not(windows))]
    {
        let _ = app;
        Ok(TakeoverStatus::default())
    }
}

#[derive(serde::Serialize, specta::Type)]
pub struct IslandApp {
    id: String,
    name: String,
    icon: String,
}
#[derive(Clone, serde::Serialize)]
struct Notice {
    #[serde(skip_serializing_if = "Option::is_none")]
    session: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    toast: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    source: String,
    title: String,
    body: String,
    kind: &'static str,
}

impl Notice {
    #[cfg(windows)]
    fn coding(name: &str) -> Self {
        Self {
            source: name.into(),
            title: "本轮回复已完成".into(),
            body: "可返回查看结果".into(),
            kind: "coding",
            session: None,
            toast: None,
            icon: None,
        }
    }

    fn send(&self, app: &AppHandle) -> Result<(), AppError> {
        let cfg = app.state::<AppState>().config.snapshot().overlay;
        if cfg.desktop
            && match self.kind {
                "windows" => cfg.windows_notifications,
                "coding" => cfg.coding_notifications,
                _ => true,
            }
        {
            super::window_cmd::screens::broadcast(app, "island:notice", self);
            app.emit_to(active_overlay_label(), "island:notice", self)?;
        }
        Ok(())
    }
}

#[cfg(all(test, windows, feature = "desktop-tests"))]
pub(super) fn coding_fixture(name: &str) -> impl serde::Serialize + Clone {
    Notice::coding(name)
}

#[cfg(windows)]
pub(crate) fn start(app: AppHandle) {
    takeover::start(app.clone());
    notifications::start(app.clone());
    super::jobs::listen(&app);
    coding::start(app);
}

#[cfg(windows)]
#[derive(Default)]
pub(super) struct TrayGesture(
    std::cell::RefCell<Option<tauri::async_runtime::JoinHandle<Option<String>>>>,
);

#[cfg(windows)]
impl TrayGesture {
    pub(super) fn handle(
        &self,
        app: &AppHandle,
        action: crate::windows_api::taskbar::OverlayAction,
    ) {
        use crate::windows_api::taskbar::OverlayAction::*;
        let label = active_overlay_label();
        match action {
            TrayStart(pt) => {
                self.0
                    .replace(Some(tauri::async_runtime::spawn_blocking(move || {
                        tray_apps::pressed_icon(pt)
                    })));
            }
            TrayHover(over) => {
                let _ = app.emit_to(label, "island:tray-hover", over);
            }
            TrayEnd(drop_here) => {
                let _ = app.emit_to(&label, "island:tray-hover", false);
                let pending = self.0.take();
                if !drop_here {
                    let _ = app.emit_to(label, "island:input", "dismiss");
                    return;
                }
                let Some(scan) = pending else { return };
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let icon = scan.await.ok().flatten();
                    let state = app.state::<AppState>();
                    if !state.config.desktop_overlay() || label != active_overlay_label() {
                        return;
                    }
                    let message = match icon {
                        None => "无法识别此托盘图标",
                        Some(id) => match state.config.change_tray_pin(&id, true) {
                            Ok(_) if crate::is_self_exe(&id) => "已固定到灵动岛",
                            Ok(_) => {
                                let handle = app.clone();
                                let target = id.clone();
                                let result = tauri::async_runtime::spawn_blocking(move || {
                                    let mut status = takeover::sync(&handle);
                                    tray_apps::check_visible(&mut status);
                                    if status.hidden.contains(&target) {
                                        "已固定，原托盘图标已隐藏"
                                    } else if status.folded.contains(&target) {
                                        "已固定，原图标仅设置为折叠到「∧」"
                                    } else {
                                        "已固定，原托盘图标未隐藏"
                                    }
                                })
                                .await;
                                let cfg = state.config.snapshot().overlay;
                                if !cfg.desktop
                                    || !cfg.tray_pins.contains(&id)
                                    || label != active_overlay_label()
                                {
                                    return;
                                }
                                if cfg.keep_tray_icons.contains(&id) {
                                    "已固定，按设置保留原托盘图标"
                                } else {
                                    result.unwrap_or("已固定，无法确认托盘状态")
                                }
                            }
                            Err(AppError::Invalid(_)) => "最多固定 12 个应用",
                            Err(_) => "保存固定应用失败",
                        },
                    };
                    let _ = app.emit_to(label, "island:drop", message);
                });
            }
            TrayReturn(point) => {
                let _ = app.emit_to(label, "island:return", point);
            }
            Click(_) => {}
        }
    }
}

#[tauri::command]
#[specta::specta]
pub fn island_move_pin(app: AppHandle, id: String, target: String) -> Result<bool, IpcError> {
    #[cfg(windows)]
    return app
        .state::<AppState>()
        .config
        .move_tray_pin(&id, &target)
        .map_err(Into::into);
    #[cfg(not(windows))]
    {
        let _ = (app, id, target);
        Ok(false)
    }
}

#[derive(serde::Serialize, specta::Type)]
pub struct TrayState {
    id: String,
    snapshot: String,
    foreground: bool,
    unread: Option<u32>,
    syncing: bool,
}

#[tauri::command]
#[specta::specta]
pub async fn island_tray_state(app: AppHandle) -> Result<Vec<TrayState>, IpcError> {
    #[cfg(windows)]
    {
        let cfg = app.state::<AppState>().config.snapshot().overlay;
        if !cfg.desktop || cfg.tray_pins.is_empty() {
            return Ok(vec![]);
        }
        tauri::async_runtime::spawn_blocking(move || tray_apps::status::read(&cfg.tray_pins))
            .await
            .map_err(AppError::Tauri)?
            .map_err(Into::into)
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        Ok(vec![])
    }
}

#[tauri::command]
#[specta::specta]
pub fn island_unpin_app(app: AppHandle, id: String) -> Result<bool, IpcError> {
    #[cfg(windows)]
    return app
        .state::<AppState>()
        .config
        .change_tray_pin(&id, false)
        .map_err(Into::into);
    #[cfg(not(windows))]
    {
        let _ = (app, id);
        Ok(false)
    }
}

#[tauri::command]
#[specta::specta]
pub async fn island_tray_apps(app: AppHandle) -> Result<Vec<IslandApp>, IpcError> {
    #[cfg(windows)]
    let pins = app.state::<AppState>().config.snapshot().overlay.tray_pins;
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(move || tray_apps::list(&pins))
        .await
        .map_err(AppError::Tauri)?
        .map_err(Into::into);
    #[cfg(not(windows))]
    Ok(Vec::new())
}

#[tauri::command]
#[specta::specta]
pub async fn island_open_app(app: AppHandle, id: String) -> Result<(), IpcError> {
    pinned_app_action(app, id, false).await
}

#[tauri::command]
#[specta::specta]
pub async fn island_app_menu(app: AppHandle, id: String) -> Result<(), IpcError> {
    pinned_app_action(app, id, true).await
}

async fn pinned_app_action(app: AppHandle, id: String, menu: bool) -> Result<(), IpcError> {
    let cfg = app.state::<AppState>().config.snapshot().overlay;
    if !cfg.desktop || !cfg.tray_pins.contains(&id) {
        return Err(AppError::Invalid("应用未固定".into()).into());
    }
    if crate::is_self_exe(&id) {
        if menu {
            let overlay = app
                .get_webview_window(&active_overlay_label())
                .ok_or_else(|| AppError::NotFound("灵动岛已关闭".into()))?;
            #[cfg(windows)]
            app.run_on_main_thread(|| {
                crate::windows_api::taskbar::island::menu::watch(vec![std::process::id()]);
            })
            .map_err(AppError::Tauri)?;
            overlay
                .popup_menu(&crate::tray::build_menu(&app)?)
                .map_err(AppError::Tauri)?;
            return Ok(());
        }
        return super::window_cmd::open_config_window(&app).map_err(Into::into);
    }
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(move || tray_apps::activate(&app, &id, menu))
        .await
        .map_err(AppError::Tauri)?
        .map_err(Into::into);
    #[cfg(not(windows))]
    Err(AppError::Invalid("仅支持 Windows".into()).into())
}

#[tauri::command]
#[specta::specta]
pub async fn island_notification_access(app: AppHandle, request: bool) -> Result<bool, IpcError> {
    #[cfg(windows)]
    return notifications::access(app, request)
        .await
        .map_err(Into::into);
    #[cfg(not(windows))]
    {
        let _ = (app, request);
        Ok(false)
    }
}

#[tauri::command]
#[specta::specta]
pub fn island_system_settings(notifications: bool) -> Result<(), IpcError> {
    open::that(if notifications {
        "ms-settings:notifications"
    } else {
        "ms-settings:taskbar"
    })
    .map_err(AppError::Io)?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn island_preview(app: AppHandle) -> Result<(), IpcError> {
    Notice {
        source: "Sysora".into(),
        title: "灵动岛通知预览".into(),
        body: "编程助手已完成本轮回复".into(),
        kind: "preview",
        session: None,
        toast: None,
        icon: None,
    }
    .send(&app)?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn island_open_coding(
    app: AppHandle,
    source: String,
    id: String,
    only_tool: bool,
) -> Result<String, IpcError> {
    Ok(tauri::async_runtime::spawn_blocking(move || {
        coding::tasks::open(&app, &source, &id, only_tool)
    })
    .await
    .map_err(AppError::Tauri)??)
}

#[tauri::command]
#[specta::specta]
pub async fn island_dock_preview(
    app: AppHandle,
    window: tauri::WebviewWindow,
    id: String,
    bounds: Option<[i32; 4]>,
    activate: Option<i64>,
    page: Option<u32>,
) -> Result<Vec<(i64, String, bool)>, IpcError> {
    let label = window.label();
    if label != active_overlay_label() && !label.starts_with("overlay-screen-") {
        return Ok(vec![]);
    }
    let dest = window.hwnd().map_err(AppError::Tauri)?.0 as isize;
    dock::clear(dest);
    let allowed = || {
        let cfg = app.state::<AppState>().config.snapshot().overlay;
        cfg.desktop && cfg.dock_preview && !cfg.private_previews && cfg.tray_pins.contains(&id)
    };
    if !allowed() || (bounds.is_none() && activate.is_none()) {
        return Ok(vec![]);
    }
    let key = id.clone();
    let sources = tauri::async_runtime::spawn_blocking(move || {
        tray_apps::activation::windows(&key, activate.map(|h| h as isize))
    })
    .await
    .map_err(AppError::Tauri)?;
    if !allowed() {
        return Ok(vec![]);
    }
    let Some([l, t, r, b]) = bounds else {
        return Ok(sources
            .into_iter()
            .map(|(h, title)| (h as i64, title, true))
            .collect());
    };
    if l < 0 || t < 0 || r <= l || b <= t || r > 65536 || b > 65536 {
        return Ok(vec![]);
    }
    let first = page.unwrap_or_default().min(10) as usize * 3;
    let n = sources.len().saturating_sub(first).clamp(1, 3) as i32;
    let mut result = Vec::new();
    for (j, (h, title)) in sources.into_iter().enumerate() {
        let index = j as i32 - first as i32;
        let ok = index >= 0
            && index < n
            && dock::show(
                dest,
                h,
                [
                    l + (r - l) * index / n + 2,
                    t,
                    l + (r - l) * (index + 1) / n - 2,
                    b,
                ],
            );
        result.push((h as i64, title, ok));
    }
    Ok(result)
}

#[tauri::command]
#[specta::specta]
pub async fn island_git(
    app: AppHandle,
    id: String,
) -> Option<(String, String, u32, u32, u32, Option<u32>)> {
    let cfg = app.state::<AppState>().config.snapshot().overlay;
    if !cfg.desktop
        || !cfg.coding_notifications
        || cfg.island_options.get("git").is_some_and(|v| v == "0")
    {
        return None;
    }
    tauri::async_runtime::spawn_blocking(move || coding::tasks::git(&id))
        .await
        .ok()
        .flatten()
}

pub(crate) mod scene;
mod system;
#[tauri::command]
#[specta::specta]
pub async fn island_system_activity(app: AppHandle) -> serde_json::Value {
    let cfg = app.state::<AppState>().config.snapshot().overlay;
    if !cfg.desktop {
        return serde_json::Value::Null;
    }
    let on = |k: &str| cfg.island_options.get(k).is_some_and(|x| x == "1");
    let (copy, usb) = (on("copy"), on("usb"));
    tauri::async_runtime::spawn_blocking(move || system::read(copy, usb))
        .await
        .unwrap_or_default()
}
#[tauri::command]
#[specta::specta]
pub async fn island_usb_action(app: AppHandle, key: String, letter: String) -> Result<(), String> {
    let cfg = app.state::<AppState>().config.snapshot().overlay;
    if !cfg.desktop || !cfg.island_options.get("usb").is_some_and(|v| v == "1") {
        return Err("USB 提醒未开启".into());
    }
    tauri::async_runtime::spawn_blocking(move || system::action(key, letter))
        .await
        .map_err(|_| "读取失败")?
}

#[tauri::command]
#[specta::specta]
pub async fn island_open_notice(app: AppHandle, key: String) -> bool {
    let cfg = app.state::<AppState>().config.snapshot().overlay;
    if !cfg.desktop
        || !cfg.windows_notifications
        || cfg.island_options.get("launch").is_some_and(|v| v == "0")
    {
        return false;
    }
    tauri::async_runtime::spawn_blocking(move || notifications::open(key).unwrap_or(false))
        .await
        .unwrap_or(false)
}
