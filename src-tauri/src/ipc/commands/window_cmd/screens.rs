//! Additional monitors own independent WebViews. They share readings and
//! preferences, but never replace the shell hook or the primary tray target.
use super::*;
use crate::config::schema::IslandAnchor;
use crate::windows_api::taskbar::island;
use windows::Win32::Foundation::{HWND, POINT};

const PREFIX: &str = "overlay-screen-";

#[derive(Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct IslandDisplay {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub scale: u32,
    pub width: u32,
    pub height: u32,
}

fn area(m: &tauri::Monitor) -> RECT {
    let a = m.work_area();
    RECT {
        left: a.position.x,
        top: a.position.y,
        right: a.position.x + a.size.width as i32,
        bottom: a.position.y + a.size.height as i32,
    }
}
fn label(r: RECT) -> String {
    format!("{PREFIX}{}-{}-{}-{}", r.left, r.top, r.right, r.bottom)
}
fn active(cfg: &OverlayConfig) -> bool {
    cfg.desktop && cfg.monitor_mode == "all"
}

pub(super) fn displays(app: &AppHandle) -> Result<Vec<IslandDisplay>, AppError> {
    let mut rows: Vec<_> = app
        .available_monitors()?
        .iter()
        .map(|m| {
            let r = area(m);
            IslandDisplay {
                name: m.name().cloned().unwrap_or_default(),
                x: (r.left + r.right) / 2,
                y: (r.top + r.bottom) / 2,
                scale: (m.scale_factor() * 100.).round() as u32,
                width: m.size().width,
                height: m.size().height,
            }
        })
        .collect();
    rows.sort_by_key(|s| (s.x, s.y));
    Ok(rows)
}

pub(crate) fn broadcast<S: serde::Serialize + Clone>(app: &AppHandle, event: &str, payload: &S) {
    for name in COPIES.read().iter() {
        let _ = app.emit_to(name.as_str(), event, payload);
    }
}

static COPIES: parking_lot::RwLock<Vec<String>> = parking_lot::RwLock::new(Vec::new());

fn secondary_labels(primary: RECT, monitors: impl Iterator<Item = RECT>) -> Vec<String> {
    let mut targets = Vec::new();
    for r in monitors {
        if r != primary && !targets.contains(&label(r)) {
            targets.push(label(r));
        }
    }
    targets
}

pub(super) fn sync(app: &AppHandle) -> Result<(), AppError> {
    let Some(state) = app.try_state::<AppState>() else {
        return Ok(());
    };
    if !state.config.desktop_overlay() && COPIES.read().is_empty() {
        return Ok(());
    }
    let cfg = state.config.snapshot().overlay;
    if !active(&cfg) && COPIES.read().is_empty() {
        return Ok(());
    }
    let mut targets = Vec::new();
    if active(&cfg) {
        let (x, y) = cfg.anchor.map_or((0, 0), |a| (a.monitor_x, a.monitor_y));
        let primary = island::work(POINT { x, y })?;
        targets = secondary_labels(primary, app.available_monitors()?.iter().map(area));
    }
    for (name, w) in app.webview_windows() {
        if name.starts_with(PREFIX) && !targets.contains(&name) {
            w.destroy()?;
        }
    }
    *COPIES.write() = targets.clone();
    for name in targets {
        if let Some(w) = app.get_webview_window(&name) {
            let raw = w.hwnd()?.0 as isize;
            let hide = crate::ipc::commands::island_cmd::scene::hide_fullscreen(&cfg);
            app.run_on_main_thread(move || island::refresh_copy(HWND(raw as *mut _), hide))?;
            continue;
        }
        let Some(mut spec) = app
            .config()
            .app
            .windows
            .iter()
            .find(|w| w.label == OVERLAY_LABEL)
            .cloned()
        else {
            continue;
        };
        spec.label = name;
        tauri::WebviewWindowBuilder::from_config(app, &spec)?.build()?;
    }
    Ok(())
}

pub(super) fn resize(
    app: &AppHandle,
    w: &tauri::WebviewWindow,
    args: ResizeArgs,
) -> Result<(), AppError> {
    let cfg = app.state::<AppState>().config.snapshot().overlay;
    if !active(&cfg) {
        return Ok(());
    }
    let Some(m) = app
        .available_monitors()?
        .into_iter()
        .find(|m| label(area(m)) == w.label())
    else {
        return Ok(());
    };
    let cfg = crate::ipc::commands::island_cmd::scene::effective(cfg);
    let scale = m.scale_factor();
    let content = (
        logical_to_physical(args.width.max(6), scale) as i32,
        logical_to_physical(args.height.max(6), scale) as i32,
    );
    let parts = args
        .side
        .map(|p| p.map(|n| (n as f64 * scale).round() as i32));
    let anchor = cfg.anchor.unwrap_or(IslandAnchor {
        edge: crate::config::schema::IslandEdge::Top,
        monitor_x: 0,
        monitor_y: 0,
        offset: 5000,
    });
    let raw = w.hwnd()?.0 as isize;
    let target = w.clone();
    app.run_on_main_thread(move || {
        let window = HWND(raw as *mut _);
        if !unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(window).as_bool() } {
            return;
        }
        let screen = target.clone();
        island::ambient::watch(window, &cfg, move |light| {
            let _ = screen.emit_to(screen.label(), "island:ambient", light);
        });
        island::avoidance::watch(
            window,
            cfg.island_options
                .get("smartHide")
                .is_some_and(|v| v == "1"),
            move |overlap| {
                let _ = target.emit_to(target.label(), "island:overlap", overlap);
            },
        );
        if let Err(e) = island::place_copy(
            window,
            area(&m),
            anchor,
            content,
            parts,
            island::top_diameter(&cfg, scale),
            crate::ipc::commands::island_cmd::scene::hide_fullscreen(&cfg),
        ) {
            tracing::warn!(?e, "secondary island layout failed");
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unplug_mirrors_and_primary_changes_leave_one_island_per_screen() {
        let a = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1040,
        };
        let b = RECT {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1380,
        };
        assert_eq!(secondary_labels(b, [a, a, b].into_iter()), vec![label(a)]);
        assert_eq!(secondary_labels(a, [a, b].into_iter()), vec![label(b)]);
        assert!(secondary_labels(b, [b].into_iter()).is_empty());
    }
    #[test]
    fn displays_have_distinct_labels_after_rearrangement() {
        let left = RECT {
            left: -1920,
            top: -200,
            right: 0,
            bottom: 880,
        };
        assert_ne!(label(left), label(RECT { top: 0, ..left }));
        assert_ne!(
            label(left),
            label(RECT {
                left: 0,
                right: 1920,
                ..left
            })
        );
        assert!(label(left).starts_with(PREFIX));
    }
}
