use crate::config::ConfigManager;
use crate::hw::{HwClient, HwSamplerHandle, HwSnapshot};
use crate::ipc::commands::window_cmd::{
    apply_overlay_config, spawn_overlay_tooltip_watchdog, spawn_taskbar_overlay_watchdog,
};
use crate::ipc::events::{
    emit_config_changed, emit_hw_update, emit_overlay_config_changed, emit_stats,
};
use crate::monitor::Snapshot;
use crate::sampler::SamplerHandle;
use crate::storage::{spawn_writer, TrafficStore, WriterHandle};
use crate::{ai, hw, logging, paths, sampler, storage, tray};
use parking_lot::RwLock;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{App, AppHandle, Emitter, Listener, Manager, WindowEvent};

/// State injected as Tauri managed state and consumed by IPC commands.
pub struct AppState {
    pub config: Arc<ConfigManager>,
    pub sampler: SamplerHandle,
    pub writer: WriterHandle,
    pub last_snapshot: Arc<RwLock<Option<Snapshot>>>,
    pub hw_client: Arc<HwClient>,
    pub hw_sampler: HwSamplerHandle,
    pub last_hw_snapshot: Arc<RwLock<Option<HwSnapshot>>>,
    pub fan_control: hw::FanControlManager,
    pub fan_watchdog_token: tokio_util::sync::CancellationToken,
}

pub fn setup(app: &mut App) -> std::result::Result<(), Box<dyn std::error::Error>> {
    if let Err(e) = paths::ensure_dirs() {
        tracing::warn!(?e, "ensure_dirs failed");
    }

    ai::setup(app)?;
    tauri::async_runtime::spawn_blocking(|| {
        if let Err(err) = crate::ipc::commands::autostart_cmd::migrate_startup() {
            tracing::warn!(?err, "startup migration deferred");
        }
    });

    // 1. Config
    let config = ConfigManager::load(paths::config_file())?;

    // 2. DB
    let store = TrafficStore::open(&paths::db_file())?;
    let _ = storage::queries::cleanup_old(store.pool(), config.snapshot().history.retain_days);

    // 3. DB writer task
    let writer = spawn_writer(Arc::new(store.pool().clone()));

    spawn_retention_cleanup(store.pool().clone(), config.clone(), writer.clone());

    // 4. Sampler
    let sampler = sampler::spawn(config.clone(), writer.clone());

    let last_snapshot = Arc::new(RwLock::new(None));

    // 5. Forward broadcast snapshots → webview events + tray + state cache
    {
        let app_handle = app.handle().clone();
        let mut rx = sampler.subscribe();
        let last_snapshot = last_snapshot.clone();
        tauri::async_runtime::spawn(async move {
            while let Some(snap) = recv_latest(&mut rx).await {
                emit_stats(&app_handle, &snap);
                tray::maybe_update_tray_stats(&app_handle, &snap);
                *last_snapshot.write() = Some(snap);
            }
        });
    }

    // 6. Centralize config side effects: frontend notifications and overlay state.
    {
        let app_handle = app.handle().clone();
        let mut cfg_rx = config.subscribe();
        let initial = config.snapshot().overlay;
        tauri::async_runtime::spawn(async move {
            crate::ipc::commands::island_tools::configure(&initial);
            let mut prev_overlay = Some(initial);
            while let Some(cfg) = recv_latest(&mut cfg_rx).await {
                crate::ipc::commands::island_tools::configure(&cfg.overlay);
                emit_config_changed(&app_handle, &cfg);
                if Some(&cfg.overlay) != prev_overlay.as_ref() {
                    if let Err(e) = apply_overlay_config(&app_handle, &cfg.overlay) {
                        tracing::warn!(?e, "apply overlay config failed");
                    }
                    emit_overlay_config_changed(&app_handle, &cfg);
                    prev_overlay = Some(cfg.overlay.clone());
                }
            }
        });
    }

    // 7. Tray
    if let Err(e) = tray::build(app.handle()) {
        tracing::warn!(?e, "tray build failed");
    }

    // 8. In-process hardware module and sampler
    let last_hw_snapshot = Arc::new(RwLock::new(None));
    let helper_path = resolve_helper_path(app)?;
    let hw_client = Arc::new(HwClient::new(helper_path.clone()));

    {
        let app_handle = app.handle().clone();
        let mut status_rx = hw_client.subscribe_status();
        tauri::async_runtime::spawn(async move {
            loop {
                match status_rx.recv().await {
                    Ok(ev) => {
                        let _ = app_handle.emit("hw:helper-status", &ev);
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }

    app.listen("monitor:demand", |event| hw::policy::page(event.payload()));
    let fan_control = hw::FanControlManager::new();
    let hw_sampler = hw::sampler::spawn(hw_client.clone(), config.clone(), fan_control.clone());

    {
        let app_handle = app.handle().clone();
        let mut hw_rx = hw_sampler.subscribe();
        let last_hw = last_hw_snapshot.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                match hw_rx.recv().await {
                    Ok(snap) => {
                        if !snap.is_connected() {
                            continue;
                        }
                        let snap = snap.into_display();
                        emit_hw_update(&app_handle, &snap);
                        *last_hw.write() = Some(snap);
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }

    // Subscribe to status and snapshots before a fast helper can publish ready.
    hw_client.start();

    if !helper_path.join("Sysora.HwHelper.dll").exists() {
        tracing::warn!(path = %helper_path.display(),
            "in-process hardware module not found; run scripts/build-helper.ps1 first");
    }

    let fan_watchdog_token = hw::fan_control::spawn_watchdog(
        app.handle().clone(),
        fan_control.clone(),
        hw_client.clone(),
        last_hw_snapshot.clone(),
    );

    // 9. Manage state for commands before showing the overlay, so its webview
    // can immediately call IPC during startup.
    app.manage(writer.clone());
    app.manage(AppState {
        config,
        sampler,
        writer,
        last_snapshot,
        hw_client,
        hw_sampler,
        last_hw_snapshot,
        fan_control,
        fan_watchdog_token,
    });

    // 10. Apply initial overlay window state (visibility / position)
    #[cfg(windows)]
    if let Some(config_window) = app.get_webview_window("config") {
        if let Ok(hwnd) = config_window.hwnd() {
            crate::ipc::events::register_config_window_hwnd(hwnd.0 as isize);
        }
    }
    if let Some(state) = app.try_state::<AppState>() {
        apply_initial_window_state(app, &state.config.snapshot());
    }
    spawn_taskbar_overlay_watchdog(app.handle().clone());
    spawn_overlay_tooltip_watchdog(app.handle().clone());
    #[cfg(windows)]
    crate::ipc::commands::island_cmd::start(app.handle().clone());

    #[cfg(windows)]
    {
        tauri::async_runtime::spawn(async {
            for delay_ms in [200_u64, 1200] {
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                crate::windows_api::internal_windows::hide_auxiliary_windows();
            }
        });
    }

    tracing::info!("setup complete");
    Ok(())
}

fn spawn_retention_cleanup(
    pool: storage::store::DbPool,
    config: Arc<ConfigManager>,
    writer: WriterHandle,
) {
    tauri::async_runtime::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(24 * 60 * 60));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        ticker.tick().await; // setup already pruned history at startup
        loop {
            ticker.tick().await;
            let retain_days = config.snapshot().history.retain_days;
            let pool = pool.clone();
            match tokio::task::spawn_blocking(move || {
                storage::queries::cleanup_old(&pool, retain_days)
            })
            .await
            .unwrap_or_else(|e| Err(crate::error::AppError::Other(format!("join: {e}"))))
            {
                Ok(Some(cutoff)) => writer.history_pruned(cutoff).await,
                Ok(None) => {}
                Err(e) => tracing::warn!(?e, "traffic history cleanup failed"),
            }
            logging::cleanup_old_logs(logging::LOG_RETAIN_DAYS);
        }
    });
}

/// Find the private runtime/assembly directory in packaged resources or the dev
/// `src-tauri/resources/hw-helper/` produced by `scripts/build-helper.ps1`.
fn resolve_helper_path(app: &App) -> tauri::Result<PathBuf> {
    // During development a previous process can still hold the copied DLL
    // in target/debug. Use the module built by build:helper:ensure directly.
    #[cfg(all(debug_assertions, not(feature = "custom-protocol")))]
    {
        let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/hw-helper");
        if dev.join("Sysora.HwHelper.dll").is_file() {
            return Ok(dev);
        }
    }
    Ok(app.path().resource_dir()?.join("sysora-hw"))
}

fn apply_initial_window_state(app: &App, cfg: &crate::config::AppConfig) {
    // Startup and later settings changes must install the same positioning
    // and native event handling; a separate show-only path misses the hooks.
    if let Err(error) = apply_overlay_config(app.handle(), &cfg.overlay) {
        tracing::warn!(?error, "apply initial overlay state failed");
    }
}

static SHUTTING_DOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn is_shutting_down() -> bool {
    SHUTTING_DOWN.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn request_quit(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        quit_gracefully(app).await;
    });
}

pub async fn quit_gracefully(app: AppHandle) {
    if SHUTTING_DOWN.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    tracing::info!("explicit shutdown requested");
    crate::ipc::commands::island_tools::configure(&Default::default());
    #[cfg(windows)]
    crate::ipc::commands::island_cmd::takeover::stop(&app);
    let cleanup = app.try_state::<AppState>().map(|state| {
        state.fan_watchdog_token.cancel();
        (
            state.fan_control.clone(),
            state.hw_client.clone(),
            state.writer.clone(),
            state.sampler.clone(),
            state.hw_sampler.clone(),
        )
    });

    if let Some((fan_control, hw_client, writer, sampler, hw_sampler)) = cleanup {
        // Run cleanup with a hard 2s deadline. Operations are parallelized
        // so a stuck hw-helper doesn't block DB flush or sampler shutdown.
        let cleanup_result = tokio::time::timeout(std::time::Duration::from_secs(2), async move {
            tokio::join!(
                async {
                    crate::hw::fan_control::reset_all_best_effort(&fan_control, &hw_client).await;
                    hw_client.shutdown().await;
                },
                async {
                    sampler.shutdown().await;
                    if let Err(error) = writer.flush().await {
                        tracing::warn!(?error, "traffic flush failed; pending deltas retained");
                    }
                },
                async {
                    hw_sampler.shutdown().await;
                },
            );
        })
        .await;
        if cleanup_result.is_err() {
            tracing::warn!("shutdown cleanup exceeded deadline");
        }
    }

    app.exit(0);
}

pub fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    if matches!(event, WindowEvent::Destroyed) {
        #[cfg(windows)]
        crate::ipc::commands::island_cmd::dock::prune();
        #[cfg(windows)]
        if crate::ipc::commands::window_cmd::is_active_overlay_label(window.label()) {
            crate::ipc::commands::window_cmd::clear_active_overlay_hwnd();
            crate::windows_api::taskbar::stop_overlay_watchers();
            crate::windows_api::custom_tooltip::destroy();
        }
        tracing::warn!(
            label = window.label(),
            shutting_down = is_shutting_down(),
            "window destroyed"
        );
    }
    if window.label() != "config" {
        return;
    }
    if let WindowEvent::CloseRequested { api, .. } = event {
        // Hide instead of closing — keeps app running in tray.
        if !is_shutting_down() {
            api.prevent_close();
            let _ = window.hide();
        }
    }
}

// A slow UI must not permanently unsubscribe on a broadcast overflow.
async fn recv_latest<T: Clone>(rx: &mut tokio::sync::broadcast::Receiver<T>) -> Option<T> {
    loop {
        match rx.recv().await {
            Ok(value) => return Some(value),
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
            Err(tokio::sync::broadcast::error::RecvError::Closed) => return None,
        }
    }
}
#[cfg(test)]
mod event_tests {
    #[tokio::test]
    async fn saturated_subscriber_continues_receiving() {
        let (tx, mut rx) = tokio::sync::broadcast::channel(1);
        tx.send(1).unwrap();
        tx.send(2).unwrap();
        assert_eq!(super::recv_latest(&mut rx).await, Some(2));
        tx.send(3).unwrap();
        assert_eq!(super::recv_latest(&mut rx).await, Some(3));
    }
}
