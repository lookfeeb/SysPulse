//! Opt-in real Tauri/WebView2 lifecycle regression, using a private browser
//! profile and hidden windows. Does not start samplers or restart Explorer.
use super::*;
use crate::windows_api::taskbar::{OverlayRecovery, ShellIdentity};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, RegisterWindowMessageW, SendMessageW};

// A bounded test pump deliberately yields between iterations; run_return would
// not let the assertions drive destruction and recreation in the same runtime.
#[allow(deprecated)]
fn pump_until(app: &mut tauri::App, mut ready: impl FnMut(&tauri::App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !ready(app) {
        assert!(
            Instant::now() < deadline,
            "Tauri/WebView2 lifecycle timed out"
        );
        app.run_iteration(|_, _| {});
        std::thread::sleep(Duration::from_millis(10));
    }
}

// Deliberately contains no JavaScript double-click handler. A physical mouse
// must open the real config window through the native hook and production code.
#[test]
#[allow(deprecated)]
#[ignore = "interactive desktop fixture: double-click the overlay three times, closing config between rounds"]
fn physical_double_click_opens_hidden_minimized_and_recreated_overlay() {
    use crate::windows_api::taskbar::{dock_to_layout, PixelRect, TaskbarEdge, TaskbarLayout};
    use windows::Win32::Foundation::{POINT, RECT};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, GetForegroundWindow};

    let profile = std::env::temp_dir().join(format!("sysora-click-test-{}", uuid::Uuid::new_v4()));
    let mut context = tauri::generate_context!();
    for window in &mut context.config_mut().app.windows {
        window.url = tauri::WebviewUrl::External(
            format!("overlay-test://localhost/{}", window.label)
                .parse()
                .unwrap(),
        );
        window.visible = false;
        window.data_directory = Some(profile.clone());
        if window.label == CONFIG_LABEL {
            window.title = "Sysora 主窗口验收 — 关闭后继续".into();
            window.width = 600.0;
            window.height = 360.0;
            window.min_width = None;
            window.min_height = None;
        }
    }
    let loaded = Arc::new(AtomicUsize::new(0));
    let loaded_callback = loaded.clone();
    let mut app = tauri::Builder::default().any_thread()
        .register_uri_scheme_protocol("overlay-test", |_, request| {
            let text = if request.uri().path() == "/config" {
                "主窗口已打开。关闭此窗口，继续下一轮双击验收。"
            } else { "双击这里打开主窗口（原生鼠标验收，无网页双击处理）" };
            tauri::http::Response::builder().header("Content-Type", "text/html; charset=utf-8")
                .body(format!("<html><meta charset='utf-8'><body style='margin:0;background:#e5f2ff;color:#163b61;font:18px sans-serif;display:flex;align-items:center;justify-content:center;height:100vh'>{text}</body></html>").into_bytes()).unwrap()
        })
        .on_page_load(move |webview, payload| {
            if webview.label() == OVERLAY_LABEL && payload.event() == tauri::webview::PageLoadEvent::Finished {
                loaded_callback.fetch_add(1, Ordering::Relaxed);
            }
        })
        .on_window_event(crate::app::on_window_event).build(context).unwrap();
    app.run_iteration(|_, _| {});
    pump_until(&mut app, |_| loaded.load(Ordering::Relaxed) >= 1);
    let surface = tauri::WebviewWindowBuilder::new(
        app.handle(),
        "test-taskbar",
        tauri::WebviewUrl::External("overlay-test://localhost/surface".parse().unwrap()),
    )
    .title("Sysora 悬浮窗双击验收")
    .inner_size(620.0, 140.0)
    .position(100.0, 100.0)
    .build()
    .unwrap();
    let config = app.get_webview_window(CONFIG_LABEL).unwrap();
    let native_config = HWND(config.hwnd().unwrap().0 as *mut _);
    let native_surface = HWND(surface.hwnd().unwrap().0 as *mut _);
    let dock = |app: &tauri::App| {
        let overlay = app.get_webview_window(OVERLAY_LABEL).unwrap();
        watch_overlay_events(app.handle(), &overlay).unwrap();
        let mut rect = RECT::default();
        let mut origin = POINT::default();
        unsafe {
            GetClientRect(native_surface, &mut rect).unwrap();
            ClientToScreen(native_surface, &mut origin).ok().unwrap();
        }
        dock_to_layout(
            HWND(overlay.hwnd().unwrap().0 as *mut _),
            &TaskbarLayout {
                hwnd: native_surface,
                edge: TaskbarEdge::Bottom,
                bar: PixelRect {
                    x: origin.x,
                    y: origin.y,
                    w: rect.right,
                    h: rect.bottom,
                },
                tray_notify: None,
            },
            Some((600, 100)),
        )
        .unwrap();
    };
    let wait_for = |app: &mut tauri::App, ready: &dyn Fn() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(180);
        while !ready() {
            assert!(
                Instant::now() < deadline,
                "physical mouse verification timed out"
            );
            app.run_iteration(|_, _| {});
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    dock(&app);
    for round in 1..=3 {
        eprintln!(
            "READY round {round}: double-click the blue overlay, then close the config window"
        );
        wait_for(&mut app, &|| {
            config.is_visible().unwrap() && !config.is_minimized().unwrap()
        });
        assert_eq!(
            unsafe { GetForegroundWindow() },
            native_config,
            "main window must reach the foreground"
        );
        eprintln!("PASS round {round}: physical double-click showed and focused the main window");
        if round == 3 {
            break;
        }
        wait_for(&mut app, &|| !config.is_visible().unwrap());
        if round == 1 {
            config.show().unwrap();
            config.minimize().unwrap();
            pump_until(&mut app, |_| config.is_minimized().unwrap());
        } else {
            app.get_webview_window(OVERLAY_LABEL)
                .unwrap()
                .destroy()
                .unwrap();
            pump_until(&mut app, |app| {
                app.get_webview_window(OVERLAY_LABEL).is_none()
            });
            get_or_create_overlay_window(app.handle()).unwrap().unwrap();
            pump_until(&mut app, |_| loaded.load(Ordering::Relaxed) >= 2);
            dock(&app);
        }
    }
    for window in app.webview_windows().into_values() {
        window.destroy().unwrap();
    }
    pump_until(&mut app, |app| app.webview_windows().is_empty());
    drop(app);
    let _ = std::fs::remove_dir_all(profile);
}

#[test]
#[allow(deprecated)]
#[ignore = "requires Windows desktop and WebView2; run separately with --ignored --test-threads=1"]
fn shell_broadcast_recreates_a_live_tauri_host_and_settings_ipc_still_works() {
    let profile =
        std::env::temp_dir().join(format!("sysora-overlay-test-{}", uuid::Uuid::new_v4()));
    let mut context = tauri::generate_context!();
    for window in &mut context.config_mut().app.windows {
        window.url = tauri::WebviewUrl::External("overlay-test://localhost".parse().unwrap());
        window.visible = false;
        window.center = false;
        window.x = Some(-30000.0);
        window.y = Some(-30000.0);
        window.data_directory = Some(profile.clone());
    }
    let loaded = Arc::new(AtomicUsize::new(0));
    let loaded_for_callback = loaded.clone();
    let mut app = tauri::Builder::default()
        .any_thread()
        .register_uri_scheme_protocol("overlay-test", |_, _| {
            tauri::http::Response::builder()
                .header("Content-Type", "text/html")
                .body(b"<html><body>Sysora regression</body></html>".to_vec())
                .unwrap()
        })
        .on_page_load(move |webview, payload| {
            if webview.label() == OVERLAY_LABEL
                && payload.event() == tauri::webview::PageLoadEvent::Finished
            {
                loaded_for_callback.fetch_add(1, Ordering::Relaxed);
            }
        })
        .invoke_handler(tauri::generate_handler![show_config_window])
        .on_window_event(crate::app::on_window_event)
        .build(context)
        .unwrap();
    // run_iteration performs Tauri setup/window creation on the first pass.
    app.run_iteration(|_, _| {});
    pump_until(&mut app, |_| loaded.load(Ordering::Relaxed) >= 1);
    let config = app.get_webview_window(CONFIG_LABEL).unwrap();
    let native_config = HWND(config.hwnd().unwrap().0 as *mut _);
    crate::windows_api::taskbar::watch_taskbar_restarts(native_config).unwrap();
    let mut recovery = OverlayRecovery::new(ShellIdentity::current());
    assert!(
        ShellIdentity::current().is_some(),
        "requires a Windows shell"
    );

    for iteration in 0..2 {
        let overlay = app.get_webview_window(OVERLAY_LABEL).unwrap();
        let native_overlay = HWND(overlay.hwnd().unwrap().0 as *mut _);
        assert!(unsafe { IsWindow(native_overlay).as_bool() });
        unsafe {
            SendMessageW(
                native_config,
                RegisterWindowMessageW(w!("TaskbarCreated")),
                WPARAM(0),
                LPARAM(0),
            );
        }
        restore_taskbar_overlay(app.handle(), &mut recovery).unwrap();
        pump_until(&mut app, |app| {
            app.get_webview_window(OVERLAY_LABEL).is_none()
        });
        assert!(!unsafe { IsWindow(native_overlay).as_bool() });
        // Confirm the pending state clears only after runtime label removal.
        assert_eq!(
            recovery.observe(ShellIdentity::current(), None),
            crate::windows_api::taskbar::RecoveryAction::DockOrCreate
        );
        let replacement = get_or_create_overlay_window(app.handle()).unwrap().unwrap();
        pump_until(&mut app, |_| {
            loaded.load(Ordering::Relaxed) >= iteration + 2
        });
        // Exercise the same frontend -> Rust command used by double-click.
        replacement
            .eval("window.__TAURI_INTERNALS__.invoke('show_config_window')")
            .unwrap();
        pump_until(&mut app, |_| config.is_visible().unwrap());
        config.hide().unwrap();
    }
    for window in app.webview_windows().into_values() {
        window.destroy().unwrap();
    }
    pump_until(&mut app, |app| app.webview_windows().is_empty());
    drop(app);
    // WebView2 may release profile files asynchronously; removal is best effort.
    let _ = std::fs::remove_dir_all(profile);
}

mod island_fixture {
    #[tauri::command(rename = "get_overlay_config")]
    pub fn test_overlay_config() -> super::OverlayConfig {
        super::OverlayConfig::default()
    }

    #[tauri::command(rename = "resize_overlay")]
    pub fn test_overlay_size(
        args: super::ResizeArgs,
        sender: tauri::State<'_, std::sync::mpsc::Sender<super::ResizeArgs>>,
    ) {
        sender.send(args).unwrap();
    }
}

/// Run the production overlay on 127.0.0.1:5186. No user settings,
/// real mouse events, tray access or production background services.
#[test]
#[allow(deprecated)]
#[ignore = "requires the local Vite fixture, Windows desktop and WebView2"]
fn island_webview_keeps_the_same_viewport_and_readings() {
    use crate::config::{
        schema::{IslandAnchor, IslandEdge},
        ConfigManager,
    };
    use crate::windows_api::taskbar::island;
    use windows::Win32::Foundation::{COLORREF, RECT};
    use windows::Win32::UI::WindowsAndMessaging::*;

    let profile = std::env::temp_dir().join(format!("sysora-island-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&profile).unwrap();
    let manager = ConfigManager::load(profile.join("test.toml")).unwrap();
    let mut context = tauri::generate_context!();
    let mut window = context
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == OVERLAY_LABEL)
        .unwrap()
        .clone();
    context.config_mut().app.windows.clear();
    context.config_mut().build.dev_url = Some("http://127.0.0.1:5186".parse().unwrap());
    window.visible = false;
    window.data_directory = Some(profile.clone());
    let (sizes, resize) = std::sync::mpsc::channel::<ResizeArgs>();
    let mut app = tauri::Builder::default()
        .any_thread()
        .manage(sizes)
        .invoke_handler(tauri::generate_handler![
            island_fixture::test_overlay_config,
            island_fixture::test_overlay_size,
            register_overlay_tooltip_regions
        ])
        .build(context)
        .unwrap();
    app.run_iteration(|_, _| {});
    let (sender, receiver) = std::sync::mpsc::channel();
    let overlay = tauri::WebviewWindowBuilder::from_config(app.handle(), &window)
        .unwrap()
        .on_document_title_changed(move |_, title| {
            let _ = sender.send(title);
        })
        .build()
        .unwrap();
    let hwnd = HWND(overlay.hwnd().unwrap().0 as *mut _);
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA).unwrap();
    }
    let bounds = || {
        let mut r = RECT::default();
        unsafe { GetWindowRect(hwnd, &mut r).unwrap() };
        r
    };
    pump_until(&mut app, |_| resize.try_recv().is_ok());
    let mut cfg = manager.snapshot().overlay;
    cfg.desktop = true;
    for (edge, name) in [
        (IslandEdge::Right, "right"),
        (IslandEdge::Left, "left"),
        (IslandEdge::Top, "top"),
    ] {
        cfg.anchor = Some(IslandAnchor {
            edge,
            monitor_x: 0,
            monitor_y: 0,
            offset: 6700,
        });
        island::dock(hwnd, &cfg, manager.clone(), Some((60, 100))).unwrap();
        let host = bounds();
        let mut reference = None;
        for step in 0..=6 {
            match step {
                0 => overlay.emit("overlay:config-changed", &cfg).unwrap(),
                1 => overlay.emit("island:notice", serde_json::json!({"kind":"preview","source":"Test","title":"完成","body":"test"})).unwrap(),
                3 | 5 => overlay.emit("island:input", "toggle").unwrap(),
                _ => overlay.eval("document.querySelector('.island-dismiss').click()").unwrap()
            }
            let mut size = None;
            pump_until(&mut app, |_| {
                assert_eq!(bounds(), host);
                size = resize.try_recv().ok();
                size.is_some()
            });
            let size = size.unwrap();
            assert_eq!(size.expanded, Some(step % 2 == 1));
            let scale = overlay.scale_factor().unwrap();
            let px = |v| logical_to_physical(v, scale) as i32;
            assert_eq!(
                size.side.map(|parts| parts[3]),
                (step % 2 == 1).then_some(12)
            );
            island::dock_layout(
                hwnd,
                &cfg,
                manager.clone(),
                Some((px(size.width), px(size.height))),
                size.side
                    .map(|parts| parts.map(|v| (f64::from(v) * scale).round() as i32)),
            )
            .unwrap();
            overlay
                .eval(format!(
                    r#"requestAnimationFrame(() => requestAnimationFrame(() => {{
              const r = document.querySelector('.compact-strip').getBoundingClientRect();
              if (!r.width || !r.height) {{ document.title = 'error:missing adaptive strip'; return; }}
              // The unread bell changes the strip length. Its screen anchor must stay fixed.
              const root = getComputedStyle(document.querySelector('#root'));
              const x = r.x + r.width * Number(root.getPropertyValue('--anchor-x'));
              const y = r.y + r.height * Number(root.getPropertyValue('--anchor-y'));
              document.title = 'sample:' + JSON.stringify([innerWidth,innerHeight,Math.round(x),Math.round(y),{step}]);
            }}))"#
                ))
                .unwrap();
            let mut sample = None;
            pump_until(&mut app, |_| {
                assert_eq!(bounds(), host, "host moved on {name} step {step}");
                for title in receiver.try_iter() {
                    assert!(!title.starts_with("error:"), "{title}");
                    if let Some(json) = title.strip_prefix("sample:") {
                        sample = Some(serde_json::from_str::<serde_json::Value>(json).unwrap());
                    }
                }
                sample.is_some()
            });
            let sample = sample.unwrap();
            let values = sample.as_array().unwrap();
            assert_eq!(
                &values[..4],
                reference
                    .get_or_insert_with(|| values[..4].to_vec())
                    .as_slice()
            );
            assert_eq!(bounds(), host);
            // Transparent CSS cannot hide a native caption on focus changes.
            assert_eq!(
                unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32 & WS_CAPTION.0,
                0
            );
        }
        eprintln!("{name} stable viewport and readings: {reference:?}");
    }
    overlay.emit("overlay:config-changed", &cfg).unwrap();
    for source in ["Codex", "Claude Code", "Gemini CLI", "Antigravity"] {
        let notice = crate::ipc::commands::island_cmd::coding_fixture(source);
        overlay.emit("island:notice", notice).unwrap();
        pump_until(&mut app, |_| {
            resize.try_iter().any(|size| size.expanded == Some(true))
        });
        overlay
            .eval(
                r#"
            (() => { const notice = document.querySelector('.notice-surface[data-kind="coding"]');
            document.title = 'coding:' + notice?.querySelector('.notice-meta span')?.textContent
                + '/' + notice?.querySelector('.notice-count')?.textContent
                + '/' + Boolean(notice?.querySelector('.notice-done'))
                + '/' + (notice?.querySelector('strong')?.textContent ?? ''); })();
        "#,
            )
            .unwrap();
        let mut rendered = None;
        pump_until(&mut app, |_| {
            rendered = receiver
                .try_iter()
                .find(|title| title.starts_with("coding:"));
            rendered.is_some()
        });
        // Only Codex includes a reply preview in the adaptive banner.
        let excerpt = if source == "Codex" {
            "本轮回复已完成"
        } else {
            ""
        };
        assert_eq!(
            rendered.unwrap(),
            format!("coding:{source}/1 条未读/true/{excerpt}")
        );
        overlay
            .eval("document.querySelector('.island-dismiss').click()")
            .unwrap();
        pump_until(&mut app, |_| {
            resize.try_iter().any(|size| size.expanded == Some(false))
        });
        eprintln!("{source} completion banner opened and closed");
    }
    island::clear();
    overlay.destroy().unwrap();
    pump_until(&mut app, |app| app.webview_windows().is_empty());
    drop(app);
    drop(manager);
    let _ = std::fs::remove_dir_all(profile);
}

// The dev server does not exercise Tauri's nonce rewriting of embedded HTML.
#[cfg(feature = "custom-protocol")]
#[test]
#[allow(deprecated)]
#[ignore = "requires npm run build, a Windows desktop and WebView2"]
fn packaged_dashboard_styles() {
    #[tauri::command(rename = "get_realtime_stats")]
    fn sample() -> serde_json::Value {
        serde_json::json!({
            "timestampMs": 1,
            "cpu": {"usagePercent": 10, "model": "Fixture CPU"},
            "memory": {"totalBytes": 4096, "usedBytes": 2048, "usedPercent": 50},
            "network": {"total": {"bytesRecvPerSec": 0, "bytesSentPerSec": 0,
                "bytesRecvTotal": 0, "bytesSentTotal": 0}}
        })
    }

    let profile = std::env::temp_dir().join(format!("sysora-style-test-{}", uuid::Uuid::new_v4()));
    let mut context = tauri::generate_context!();
    let mut window = context
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == CONFIG_LABEL)
        .unwrap()
        .clone();
    context.config_mut().app.windows.clear();
    window.visible = false;
    window.data_directory = Some(profile.clone());
    let mut app = tauri::Builder::default()
        .any_thread()
        .invoke_handler(tauri::generate_handler![sample])
        .build(context)
        .unwrap();
    app.run_iteration(|_, _| {});
    let (sender, receiver) = std::sync::mpsc::channel();
    let view = tauri::WebviewWindowBuilder::from_config(app.handle(), &window)
        .unwrap()
        .initialization_script(
            r#"
            let blocked = 0;
            document.addEventListener('securitypolicyviolation', event => {
                if (event.effectiveDirective.startsWith('style-src')) blocked++;
            });
            const observer = new MutationObserver(() => {
                const card = document.querySelector('.dashboard-card');
                const menu = document.querySelector('.ant-menu-item');
                if (!card || !menu) return;
                observer.disconnect();
                setTimeout(() => {
                    const layout = document.querySelector('.ant-layout-has-sider');
                    const result = [getComputedStyle(layout).display,
                        getComputedStyle(menu).display,
                        menu.getBoundingClientRect().right <= card.getBoundingClientRect().left,
                        getComputedStyle(card).backgroundColor, blocked];
                    const readings = [...document.querySelectorAll('.dashboard-percent')];
                    const nodes = readings.map(n => n.firstChild);
                    const cards = [...document.querySelectorAll('.dashboard-card, .dashboard-history-panel')];
                    const layoutKey = () => JSON.stringify(cards.map(n => n.getBoundingClientRect()));
                    const initial = layoutKey();
                    let stable = true;
                    let flashes = 0, lostModel = 0;
                    const totals = document.querySelectorAll('.dashboard-card-lines')[3];
                    const model = document.querySelectorAll('.dashboard-card-lines')[2].lastElementChild;
                    new MutationObserver(records => {
                        for (const change of records) {
                            if (totals.contains(change.target) && change.oldValue?.includes('--')) flashes++;
                            if (model.contains(change.target) && change.oldValue === 'Test GPU') lostModel++;
                        }
                    }).observe(document.querySelector('.dashboard-metric-grid'), {
                        subtree: true, characterData: true, characterDataOldValue: true
                    });
                    new MutationObserver(() => {
                        stable &&= readings.length === 3 && layoutKey() === initial && cards.every(n => n.isConnected)
                            && readings.every((n, i) => {
                                const range = document.createRange();
                                range.selectNodeContents(n);
                                return n.isConnected && n.firstChild === nodes[i] &&
                                    range.getBoundingClientRect().left === n.previousElementSibling.getBoundingClientRect().left;
                            });
                    }).observe(document.querySelector('.dashboard-history-grid'), {
                        subtree: true, attributes: true, attributeFilter: ['d'], childList: true
                    });
                    window.reportDashboard = () => {
                        const charts = document.querySelectorAll('.dashboard-history-chart');
                        const count = path => path?.getAttribute('d').match(/[ML]/g)?.length ?? 0;
                        const network = count(charts[0].querySelector('path'));
                        const memory = count(charts[1].querySelector('path:last-of-type'));
                        document.title = 'samples=' + [network, memory, stable, flashes, lostModel, model.textContent].join('|');
                    };
                    document.title = 'styles=' + result.join('|');
                }, 250);
            });
            observer.observe(document, {childList: true, subtree: true});
        "#,
        )
        .on_document_title_changed(move |_, title| {
            if title.starts_with("styles=") || title.starts_with("samples=") {
                let _ = sender.send(title);
            }
        })
        .build()
        .unwrap();
    let mut result = None;
    pump_until(&mut app, |_| {
        result = receiver.try_recv().ok();
        result.is_some()
    });
    // Exercise the production CPU, memory and network collector in the isolated
    // WebView. No helper, fan control, history writer or user config is needed.
    let config = crate::config::AppConfig::default();
    let mut monitor = crate::monitor::MonitorRegistry::build(&config).unwrap();
    let mut count = 0;
    let mut next = Instant::now();
    let mut report = String::new();
    pump_until(&mut app, |app| {
        if count < 10 && Instant::now() >= next {
            let snap = monitor.sample(Instant::now(), &config);
            // Exercise both the compact overlay and full dashboard events.
            // Directly emitting only to CONFIG_LABEL masks cross-window delivery.
            crate::ipc::events::emit_stats(app.handle(), &snap);
            crate::ipc::events::emit_hw_update(
                app.handle(),
                &crate::hw::HwSnapshot {
                    timestamp_ms: snap.timestamp_ms,
                    gpus: vec![crate::hw::GpuHw {
                        name: "Test GPU".into(),
                        usage_percent: Some(23.),
                        temp_c: Some(25.),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            );
            count += 1;
            // Exercise smart foreground cadence changes without remounting cards.
            let period = if (4..=6).contains(&count) { 1000 } else { 500 };
            next = Instant::now() + Duration::from_millis(period);
        }
        if count == 10 && Instant::now() >= next {
            view.eval("window.reportDashboard()").unwrap();
            count += 1;
        }
        for message in receiver.try_iter() {
            report = message;
        }
        report.starts_with("samples=")
    });
    view.destroy().unwrap();
    pump_until(&mut app, |app| app.webview_windows().is_empty());
    drop(app);
    let _ = std::fs::remove_dir_all(profile);
    eprintln!("network | memory | stable | blank totals | GPU resets | model: {report}");
    assert_eq!(report, "samples=10|10|true|0|0|Test GPU");
    assert_eq!(
        result.unwrap(),
        "styles=flex|flex|true|rgb(255, 255, 255)|0"
    );
}

#[cfg(feature = "custom-protocol")]
#[test]
#[ignore = "requires npm run build, WebView2 and network access to the configured update manifest"]
#[allow(deprecated)]
fn packaged_history_and_update_check() {
    use crate::ipc::commands::{history_cmd, system_cmd};
    use crate::storage::{spawn_writer, TrafficDelta};
    let pool = r2d2::Pool::builder()
        .max_size(1)
        .build(r2d2_sqlite::SqliteConnectionManager::memory())
        .unwrap();
    pool.get().unwrap().execute_batch(
        "CREATE TABLE traffic_daily(date_iso TEXT, luid INTEGER, bytes_recv INTEGER, bytes_sent INTEGER, PRIMARY KEY(date_iso,luid));"
    ).unwrap();
    let writer = spawn_writer(Arc::new(pool));
    let send = |bytes| {
        tauri::async_runtime::block_on(writer.send_delta(TrafficDelta {
            luid: 1,
            date_local: chrono::Local::now().date_naive(),
            bytes_recv: bytes,
            bytes_sent: 0,
        }))
    };
    send(1024);
    let profile =
        std::env::temp_dir().join(format!("sysora-history-test-{}", uuid::Uuid::new_v4()));
    let mut context = tauri::generate_context!();
    let mut config = context
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == CONFIG_LABEL)
        .unwrap()
        .clone();
    context.config_mut().app.windows.clear();
    config.data_directory = Some(profile.clone());
    config.center = false;
    config.visible = true;
    config.focus = false;
    config.skip_taskbar = true;
    config.x = Some(-24000.);
    config.y = Some(-24000.);
    let reads = Arc::new(AtomicUsize::new(0));
    let stops = Arc::new(AtomicUsize::new(0));
    let (read_count, stop_count) = (reads.clone(), stops.clone());
    fn test_handler() -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool {
        tauri::generate_handler![
            history_cmd::query_traffic_history,
            history_cmd::unwatch_traffic_history,
            system_cmd::get_app_info
        ]
    }
    let handler = test_handler();
    let mut app = tauri::Builder::default()
        .any_thread()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(writer.clone())
        .invoke_handler(move |invoke| {
            match invoke.message.command() {
                "query_traffic_history" => {
                    read_count.fetch_add(1, Ordering::Relaxed);
                }
                "unwatch_traffic_history" => {
                    stop_count.fetch_add(1, Ordering::Relaxed);
                }
                _ => {}
            }
            handler(invoke)
        })
        .build(context)
        .unwrap();
    app.run_iteration(|_, _| {});
    let (tx, rx) = std::sync::mpsc::channel();
    let view = tauri::WebviewWindowBuilder::from_config(app.handle(), &config)
        .unwrap()
        .initialization_script(include_str!("history_probe.js"))
        .on_document_title_changed(move |_, title| {
            if title.starts_with("probe=") {
                let _ = tx.send(title);
            }
        })
        .build()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(90);
    let mut result = String::new();
    while Instant::now() < deadline {
        app.run_iteration(|_, _| {});
        if let Ok(title) = rx.try_recv() {
            eprintln!(
                "{title} (reads={}, stops={})",
                reads.load(Ordering::Relaxed),
                stops.load(Ordering::Relaxed)
            );
            if title == "probe=initial" {
                send(2048);
            }
            if title.starts_with("probe=end") || title.starts_with("probe=failed") {
                result = title;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    view.destroy().unwrap();
    pump_until(&mut app, |app| app.webview_windows().is_empty());
    drop(app);
    let _ = std::fs::remove_dir_all(profile);
    assert_eq!(result, "probe=end");
    assert_eq!(reads.load(Ordering::Relaxed), 2);
    assert_eq!(stops.load(Ordering::Relaxed), 2);
}
