use super::{dock_position, dock_size, find_taskbar_layout, TaskbarLayout};
use windows::core::Result;
use windows::Win32::Foundation::{
    GetLastError, SetLastError, ERROR_INVALID_WINDOW_HANDLE, HWND, POINT, RECT, WIN32_ERROR,
};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::WindowsAndMessaging::{
    GetParent, GetWindow, GetWindowLongPtrW, GetWindowRect, IsChild, IsWindow, SetParent,
    SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, GWL_STYLE, GW_HWNDPREV, HWND_NOTOPMOST, HWND_TOP,
    HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    WS_CAPTION, WS_CHILD, WS_CLIPSIBLINGS, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

/// All parenting, sizing and positioning runs on the window's UI thread.
/// Do not use Tao's cached popup flags or screen-coordinate setters afterwards.
pub fn dock_overlay(overlay: HWND, content_size: Option<(i32, i32)>) -> Result<()> {
    let Some(layout) = find_taskbar_layout() else {
        // Explorer may be restarting. The watchdog retries with its new HWND.
        return Ok(());
    };
    dock_to_layout(overlay, &layout, content_size).map(|_| ())
}

pub(crate) fn dock_to_layout(
    overlay: HWND,
    layout: &TaskbarLayout,
    content_size: Option<(i32, i32)>,
) -> Result<bool> {
    let mut before = RECT::default();
    unsafe { GetWindowRect(overlay, &mut before)? };
    let (content_w, content_h) =
        content_size.unwrap_or((before.right - before.left, before.bottom - before.top));
    let (width, height) = dock_size(layout, content_w, content_h);
    let (x, y) = dock_position(layout, width, height);

    let attached = match attach_to_taskbar(overlay, layout.hwnd) {
        Ok(changed) => changed,
        Err(error) => {
            // Windows can reject cross-band parenting while Start is already
            // open. Keep a usable popup and retry when the shell returns to its
            // desktop band; never leave a half-converted child window behind.
            tracing::debug!(?error, "taskbar attachment deferred; retaining popup");
            unsafe {
                SetWindowPos(
                    overlay,
                    HWND_TOPMOST,
                    x,
                    y,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                )?;
            }
            return Ok(true);
        }
    };
    let mut origin = POINT { x, y };
    unsafe { ScreenToClient(layout.hwnd, &mut origin).ok()? };
    let visible = unsafe { GetWindowLongPtrW(overlay, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0 };
    if !attached
        && visible
        && before
            == (RECT {
                left: x,
                top: y,
                right: x + width,
                bottom: y + height,
            })
    {
        return raise_child_if_needed(overlay);
    }
    let mut flags = SWP_NOACTIVATE;
    if attached {
        flags |= SWP_FRAMECHANGED;
    }
    if !visible {
        flags |= SWP_SHOWWINDOW;
    }
    unsafe {
        SetWindowPos(overlay, HWND_TOP, origin.x, origin.y, width, height, flags)?;
    }
    Ok(true)
}

pub(super) fn is_taskbar_child(overlay: HWND, taskbar: HWND) -> bool {
    unsafe {
        GetWindowLongPtrW(overlay, GWL_STYLE) as u32 & WS_CHILD.0 != 0
            && GetParent(overlay).ok() == Some(taskbar)
    }
}

fn attach_to_taskbar(overlay: HWND, taskbar: HWND) -> Result<bool> {
    if is_taskbar_child(overlay, taskbar) {
        return Ok(false);
    }
    unsafe {
        if !IsWindow(taskbar).as_bool() {
            return Err(windows::core::Error::from(ERROR_INVALID_WINDOW_HANDLE));
        }
        let style = GetWindowLongPtrW(overlay, GWL_STYLE);
        let ex_style = GetWindowLongPtrW(overlay, GWL_EXSTYLE);
        let child_style = (style as u32 | WS_CHILD.0 | WS_CLIPSIBLINGS.0) & !WS_POPUP.0;
        let child_ex_style = (ex_style as u32 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0)
            & !(WS_EX_APPWINDOW.0 | WS_EX_TOPMOST.0);
        // WS_EX_TOPMOST is managed by SetWindowPos; writing the style bit alone
        // leaves Windows' internal topmost state behind even after SetParent.
        SetWindowPos(
            overlay,
            HWND_NOTOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        )?;
        let result = set_window_long(overlay, GWL_STYLE, child_style as isize)
            .and_then(|_| set_window_long(overlay, GWL_EXSTYLE, child_ex_style as isize))
            .and_then(|_| SetParent(overlay, taskbar).map(|_| ()));
        if let Err(error) = result {
            let _ = set_window_long(overlay, GWL_STYLE, style);
            let _ = set_window_long(overlay, GWL_EXSTYLE, ex_style);
            if ex_style as u32 & WS_EX_TOPMOST.0 != 0 {
                let _ = SetWindowPos(
                    overlay,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
            return Err(error);
        }
    }
    Ok(true)
}

/// Reverse the WS_CHILD conversion before positioning in desktop coordinates.
pub(super) fn detach(overlay: HWND) -> Result<()> {
    unsafe {
        let style = GetWindowLongPtrW(overlay, GWL_STYLE) as u32;
        if style & WS_CHILD.0 != 0 {
            SetParent(overlay, HWND::default())?;
            set_window_long(
                overlay,
                GWL_STYLE,
                ((style & !WS_CHILD.0) | WS_POPUP.0) as isize,
            )?;
        }
        let ex = GetWindowLongPtrW(overlay, GWL_EXSTYLE) as u32;
        let wanted = (ex | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) & !WS_EX_APPWINDOW.0;
        if ex != wanted {
            set_window_long(overlay, GWL_EXSTYLE, wanted as isize)?;
        }
    }
    Ok(())
}

/// Tao keeps WS_CAPTION even when decorations are disabled. WM_NCACTIVATE
/// can then paint a title bar behind the WebView's transparent lower corners.
/// The caller applies SWP_FRAMECHANGED with its next positioning operation.
pub(super) fn remove_island_caption(window: HWND) -> Result<bool> {
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_STYLE);
        let borderless = style & !(WS_CAPTION.0 as isize);
        if style == borderless {
            return Ok(false);
        }
        set_window_long(window, GWL_STYLE, borderless)?;
        Ok(true)
    }
}

unsafe fn set_window_long(
    hwnd: HWND,
    index: windows::Win32::UI::WindowsAndMessaging::WINDOW_LONG_PTR_INDEX,
    value: isize,
) -> Result<()> {
    SetLastError(WIN32_ERROR(0));
    let previous = SetWindowLongPtrW(hwnd, index, value);
    if previous == 0 && GetLastError().0 != 0 {
        return Err(windows::core::Error::from_win32());
    }
    Ok(())
}

pub(super) fn raise_child_if_needed(overlay: HWND) -> Result<bool> {
    // EnumWindows excludes children (and the taskbar in Start's shell band).
    // Check sibling order instead, and avoid repainting an unchanged WebView.
    if unsafe { GetWindow(overlay, GW_HWNDPREV) }.is_err() {
        return Ok(false);
    }
    unsafe {
        SetWindowPos(
            overlay,
            HWND_TOP,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        )?;
    }
    Ok(true)
}

/// WebView2 has nested child HWNDs. GA_ROOT now resolves to Explorer, so it
/// cannot be used to decide whether the pointer is over the overlay itself.
pub fn is_overlay_hit(overlay: HWND, hit: HWND) -> bool {
    overlay == hit || unsafe { IsChild(overlay, hit).as_bool() }
}

#[cfg(test)]
mod tests {
    use super::super::{PixelRect, TaskbarEdge};
    use super::*;
    use windows::core::w;
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetForegroundWindow, IsWindowVisible, SendMessageW,
        MA_ACTIVATEANDEAT, MA_NOACTIVATE, WM_LBUTTONDOWN, WM_MOUSEACTIVATE,
    };

    struct Window(HWND);

    impl Window {
        fn new(parent: Option<HWND>) -> Self {
            Self(unsafe {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    w!("STATIC"),
                    w!("Sysora taskbar docking regression"),
                    WS_VISIBLE | if parent.is_some() { WS_CHILD } else { WS_POPUP },
                    -32000,
                    -32000,
                    1,
                    1,
                    parent.unwrap_or_default(),
                    None,
                    None,
                    None,
                )
                .unwrap()
            })
        }

        fn layout(&self) -> TaskbarLayout {
            unsafe {
                SetWindowPos(self.0, HWND_TOP, -30000, -30000, 800, 48, SWP_NOACTIVATE).unwrap();
            }
            TaskbarLayout {
                hwnd: self.0,
                edge: TaskbarEdge::Bottom,
                bar: PixelRect {
                    x: -30000,
                    y: -30000,
                    w: 800,
                    h: 48,
                },
                tray_notify: Some(PixelRect {
                    x: -29300,
                    y: -30000,
                    w: 100,
                    h: 48,
                }),
            }
        }
    }

    impl Drop for Window {
        fn drop(&mut self) {
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }

    #[test]
    fn secondary_island_forwards_focus_changes_without_painting_the_caption() {
        use super::super::island;
        use crate::config::schema::{IslandAnchor, IslandEdge};
        use windows::Win32::UI::WindowsAndMessaging::WM_NCACTIVATE;

        // Stand in for Tao below the island subclass. Echo the repaint
        // argument so the test can also detect swallowed activation messages.
        unsafe extern "system" fn activation_probe(
            window: HWND,
            message: u32,
            wparam: WPARAM,
            lparam: LPARAM,
            _id: usize,
            _data: usize,
        ) -> LRESULT {
            if message == WM_NCACTIVATE {
                return LRESULT(lparam.0);
            }
            DefSubclassProc(window, message, wparam, lparam)
        }

        let _desktop = crate::windows_api::taskbar::WINDOW_TEST_LOCK.lock();
        let window = Window::new(None);
        let hwnd = window.0;
        let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
        unsafe {
            set_window_long(hwnd, GWL_STYLE, style | WS_CAPTION.0 as isize).unwrap();
            SetWindowSubclass(hwnd, Some(activation_probe), 1, 0)
                .ok()
                .unwrap();
        }
        let area = RECT {
            left: -30000,
            top: -30000,
            right: -29000,
            bottom: -29000,
        };
        let anchor = IslandAnchor {
            edge: IslandEdge::Top,
            offset: 5000,
            monitor_x: area.left,
            monitor_y: area.top,
        };
        island::place_copy(hwnd, area, anchor, (195, 45), None, 0, false).unwrap();
        unsafe {
            for active in [1, 0] {
                assert_eq!(
                    SendMessageW(hwnd, WM_NCACTIVATE, WPARAM(active), LPARAM(0)),
                    LRESULT(-1)
                );
            }
            assert_eq!(GetWindowLongPtrW(hwnd, GWL_STYLE), style);
        }
        assert!(!remove_island_caption(hwnd).unwrap());
    }

    #[test]
    fn island_drag_uses_release_point_and_preserves_pending_resize() {
        let _desktop = crate::windows_api::taskbar::WINDOW_TEST_LOCK.lock();
        use super::super::island;
        use crate::config::{schema::IslandEdge, ConfigManager};
        use windows::Win32::UI::WindowsAndMessaging::{
            SetLayeredWindowAttributes, LWA_ALPHA, WS_EX_LAYERED,
        };

        let popup = Window::new(None);
        let hwnd = popup.0;
        // The native window stays completely transparent. No cursor input is injected.
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            set_window_long(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize).unwrap();
            SetLayeredWindowAttributes(hwnd, windows::Win32::Foundation::COLORREF(0), 0, LWA_ALPHA)
                .unwrap();
        }
        let path =
            std::env::temp_dir().join(format!("sysora-island-{}.toml", uuid::Uuid::new_v4()));
        let manager = ConfigManager::load(path.clone()).unwrap();
        let overlay = manager
            .apply_patch(serde_json::json!({"overlay":{"desktop":true}}))
            .unwrap()
            .overlay;
        let host = || {
            let mut r = RECT::default();
            unsafe { GetWindowRect(hwnd, &mut r).unwrap() };
            r
        };
        let bounds = || island::visible_bounds(hwnd).unwrap();
        let check_region = |_edge| unsafe {
            use windows::Win32::Graphics::Gdi::{
                CreateRectRgn, DeleteObject, GetWindowRgn, PtInRegion, SIMPLEREGION,
            };
            let region = CreateRectRgn(0, 0, 0, 0);
            // The top strip now keeps a rectangular native region. Its lower
            // corners are rendered by CSS so fractional-DPI GDI edges cannot
            // introduce stepped pixels.
            assert_eq!(GetWindowRgn(hwnd, region), SIMPLEREGION);
            let clip = bounds();
            let origin = host();
            let inside = |x, y| PtInRegion(region, x - origin.left, y - origin.top).as_bool();
            for x in [clip.left, clip.right - 1] {
                for y in [clip.top, clip.bottom - 1] {
                    assert!(inside(x, y));
                    assert!(island::on_strip(hwnd, POINT { x, y }));
                    assert!(island::contains(hwnd, POINT { x, y }));
                }
                assert!(inside(x, (clip.top + clip.bottom) / 2));
            }
            for y in [clip.top, clip.bottom - 1] {
                assert!(inside((clip.left + clip.right) / 2, y));
            }
            assert!(!inside(clip.left - 1, clip.top));
            assert!(!inside(clip.left, clip.bottom));
            assert!(!inside(clip.right, clip.top));
            assert!(!inside(clip.left, clip.top - 1));
            DeleteObject(region).ok().unwrap();
        };
        let area = island::work(POINT::default()).unwrap();
        let center = POINT {
            x: (area.left + area.right) / 2,
            y: (area.top + area.bottom) / 2,
        };
        island::dock(hwnd, &overlay, manager.clone(), Some((120, 32))).unwrap();
        let down = POINT {
            x: bounds().left + 10,
            y: bounds().top + 10,
        };
        island::begin(hwnd, down).unwrap();
        island::update(hwnd, down, true).unwrap();
        assert!(manager.snapshot().overlay.anchor.is_none());

        island::begin(hwnd, down).unwrap();
        island::dock(hwnd, &overlay, manager.clone(), Some((150, 36))).unwrap();
        island::dock(hwnd, &overlay, manager.clone(), None).unwrap();
        island::update(hwnd, center, false).unwrap();
        assert_eq!(bounds().left, center.x - 10);
        assert!(manager.snapshot().overlay.anchor.is_none());
        island::update(
            hwnd,
            POINT {
                x: area.right - 1,
                y: center.y,
            },
            true,
        )
        .unwrap();
        let r = bounds();
        assert_eq!(r.right, area.right);
        assert_eq!(r.right - r.left, 150);
        assert_eq!(
            manager.snapshot().overlay.anchor.unwrap().edge,
            IslandEdge::Right
        );
        island::update(hwnd, down, true).unwrap();
        assert_eq!(bounds(), r);
        island::clear();
        drop(manager);

        // Reopen from disk after each drag and mode switch. Use a non-central
        // top position so a fallback to the initial anchor cannot pass.
        let reload = || ConfigManager::load(path.clone()).unwrap();
        let size = Some((150, 36));
        let mut expected = r;
        for edge in [IslandEdge::Right, IslandEdge::Left, IslandEdge::Top] {
            let saved = reload().snapshot().overlay;
            assert!(saved.desktop);
            assert_eq!(saved.anchor.unwrap().edge, edge);
            island::dock(hwnd, &saved, reload(), size).unwrap();
            assert_eq!(bounds(), expected);
            let fixed = host();
            check_region(edge);
            // The visible rectangle changes, the actual HWND must not.
            island::dock(hwnd, &saved, reload(), Some((290, 260))).unwrap();
            let open = bounds();
            assert_eq!(fixed, host());
            assert_ne!(expected, open);
            check_region(edge);
            match edge {
                IslandEdge::Right => assert_eq!(open.right, expected.right),
                IslandEdge::Left => assert_eq!(open.left, expected.left),
                IslandEdge::Top => assert_eq!(open.top, expected.top),
            }
            if edge != IslandEdge::Top {
                use windows::Win32::Graphics::Gdi::{
                    CreateRectRgn, DeleteObject, GetWindowRgn, PtInRegion, COMPLEXREGION,
                };
                island::dock_layout(
                    hwnd,
                    &saved,
                    reload(),
                    Some((196, 288)),
                    Some([52, 288, 186, 0]),
                )
                .unwrap();
                island::dock(hwnd, &saved, reload(), None).unwrap();
                let b = bounds();
                let x = if edge == IslandEdge::Right {
                    b.left + 30
                } else {
                    b.right - 30
                };
                let strip = if edge == IslandEdge::Right {
                    b.right - 20
                } else {
                    b.left + 20
                };
                unsafe {
                    let region = CreateRectRgn(0, 0, 0, 0);
                    assert_eq!(GetWindowRgn(hwnd, region), COMPLEXREGION);
                    for (x, y, hit) in [
                        (x, b.top + 20, false),
                        (x, b.bottom - 20, false),
                        (x, b.top + 80, true),
                        (strip, b.top + 20, true),
                    ] {
                        assert_eq!(
                            PtInRegion(region, x - fixed.left, y - fixed.top).as_bool(),
                            hit
                        );
                        assert_eq!(island::contains(hwnd, POINT { x, y }), hit);
                    }
                    DeleteObject(region).ok().unwrap();
                }
            }
            island::dock(hwnd, &saved, reload(), size).unwrap();
            assert_eq!(bounds(), expected);
            assert_eq!(fixed, host());
            check_region(edge);
            island::clear();
            assert_eq!(bounds(), host());

            reload()
                .apply_patch(serde_json::json!({"overlay":{"desktop":false}}))
                .unwrap();
            let taskbar = reload().snapshot().overlay;
            assert!(!taskbar.desktop);
            assert_eq!(taskbar.anchor, saved.anchor);
            reload()
                .apply_patch(serde_json::json!({"overlay":{"desktop":true}}))
                .unwrap();
            let restored = reload();
            let cfg = restored.snapshot().overlay;
            assert_eq!(cfg, saved);
            island::dock(hwnd, &cfg, restored, size).unwrap();
            assert_eq!(bounds(), expected);

            let target = match edge {
                IslandEdge::Right => POINT {
                    x: area.left + 1,
                    y: center.y + 45,
                },
                IslandEdge::Left => POINT {
                    x: (area.left + center.x) / 2,
                    y: area.top + 1,
                },
                IslandEdge::Top => break,
            };
            island::begin(
                hwnd,
                POINT {
                    x: expected.left + 10,
                    y: expected.top + 10,
                },
            )
            .unwrap();
            island::update(hwnd, target, true).unwrap();
            expected = bounds();
            island::clear();
        }
        island::clear();
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn expanded_strip_drags_without_moving_the_panel_or_losing_the_grab_point() {
        let _desktop = crate::windows_api::taskbar::WINDOW_TEST_LOCK.lock();
        use super::super::island;
        use crate::config::{schema::IslandEdge, ConfigManager};
        use windows::Win32::UI::WindowsAndMessaging::{
            SetLayeredWindowAttributes, LWA_ALPHA, WS_EX_LAYERED,
        };

        let popup = Window::new(None);
        let hwnd = popup.0;
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            set_window_long(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize).unwrap();
            SetLayeredWindowAttributes(hwnd, windows::Win32::Foundation::COLORREF(0), 0, LWA_ALPHA)
                .unwrap();
        }
        let path = std::env::temp_dir().join(format!("island-drag-{}.toml", uuid::Uuid::new_v4()));
        let config = ConfigManager::load(path.clone()).unwrap();
        let area = island::work(POINT::default()).unwrap();
        let cx = (area.left + area.right) / 2;
        let cy = (area.top + area.bottom) / 2;
        for (edge, next, release) in [
            (
                IslandEdge::Top,
                IslandEdge::Right,
                POINT {
                    x: area.right - 1,
                    y: cy,
                },
            ),
            (
                IslandEdge::Right,
                IslandEdge::Left,
                POINT {
                    x: area.left + 1,
                    y: cy,
                },
            ),
            (
                IslandEdge::Left,
                IslandEdge::Top,
                POINT {
                    x: cx,
                    y: area.top + 1,
                },
            ),
        ] {
            let cfg = config
                .apply_patch(serde_json::json!({"overlay":{
                    "desktop":true, "islandStyle":"adaptive",
                    "anchor":{"edge":edge,"monitorX":cx,"monitorY":cy,"offset":5000}
                }}))
                .unwrap()
                .overlay;
            let (size, parts) = if edge == IslandEdge::Top {
                ((304, 237), [156, 36, 201, 0])
            } else {
                ((362, 208), [46, 132, 208, 12])
            };
            island::dock_layout(hwnd, &cfg, config.clone(), Some(size), Some(parts)).unwrap();
            island::set_expanded(true);
            let bounds = || island::visible_bounds(hwnd).unwrap();
            let open = bounds();
            let origin = match edge {
                IslandEdge::Top => (open.left + 74, open.top),
                IslandEdge::Left => (open.left, open.top + 38),
                IslandEdge::Right => (open.right - 46, open.top + 38),
            };
            let press = POINT {
                x: origin.0 + 18,
                y: origin.1 + 15,
            };
            let panel = POINT {
                x: open.left + 150,
                y: open.top + 100,
            };
            assert!(island::on_strip(hwnd, press));
            assert!(island::contains(hwnd, panel));
            assert!(!island::on_strip(hwnd, panel));
            island::begin(hwnd, press).unwrap();
            island::update(
                hwnd,
                POINT {
                    x: press.x + 1,
                    y: press.y,
                },
                true,
            )
            .unwrap();
            assert_eq!(bounds(), open);
            assert!(island::expanded());

            island::begin(hwnd, press).unwrap();
            island::dock_layout(hwnd, &cfg, config.clone(), Some(size), Some(parts)).unwrap();
            if edge != IslandEdge::Left {
                island::update(hwnd, POINT { x: cx, y: cy }, false).unwrap();
                assert_eq!((bounds().left, bounds().top), (cx - 18, cy - 15));
                island::dock_layout(hwnd, &cfg, config.clone(), Some(size), Some(parts)).unwrap();
                island::set_expanded(true);
                assert!(!island::expanded());
            }
            island::update(hwnd, release, true).unwrap();
            assert!(!island::expanded());
            assert_eq!(bounds().right - bounds().left, parts[0]);
            assert_eq!(bounds().bottom - bounds().top, parts[1]);
            assert_eq!(config.snapshot().overlay.anchor.unwrap().edge, next);
            match next {
                IslandEdge::Right => assert_eq!(bounds().right, area.right),
                IslandEdge::Left => assert_eq!(bounds().left, area.left),
                IslandEdge::Top => assert_eq!(bounds().top, area.top),
            }
        }
        island::clear();
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn desktop_round_trip_detaches_and_redocks_without_losing_the_webview() {
        let _desktop = crate::windows_api::taskbar::WINDOW_TEST_LOCK.lock();
        let bar = Window::new(None);
        let popup = Window::new(None);
        let webview = Window::new(Some(popup.0));
        let layout = bar.layout();
        for _ in 0..2 {
            dock_to_layout(popup.0, &layout, Some((240, 32))).unwrap();
            assert!(is_taskbar_child(popup.0, bar.0));
            detach(popup.0).unwrap();
            assert_eq!(
                unsafe { GetWindowLongPtrW(popup.0, GWL_STYLE) } as u32 & WS_CHILD.0,
                0
            );
            assert!(is_overlay_hit(popup.0, webview.0));
        }
    }

    #[test]
    fn child_docking_keeps_screen_coordinates_and_does_not_repaint_or_activate() {
        let _desktop = crate::windows_api::taskbar::WINDOW_TEST_LOCK.lock();
        let foreground = unsafe { GetForegroundWindow() };
        let taskbar = Window::new(None);
        let overlay = Window::new(None);
        let layout = taskbar.layout();
        unsafe {
            SetWindowPos(
                overlay.0,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            )
            .unwrap();
        }
        assert!(dock_to_layout(overlay.0, &layout, Some((240, 32))).unwrap());
        assert!(is_taskbar_child(overlay.0, taskbar.0));
        let mut rect = RECT::default();
        unsafe {
            GetWindowRect(overlay.0, &mut rect).unwrap();
        }
        assert_eq!(
            rect,
            RECT {
                left: -29540,
                top: -30000,
                right: -29300,
                bottom: -29952
            }
        );
        let style = unsafe { GetWindowLongPtrW(overlay.0, GWL_STYLE) as u32 };
        let ex_style = unsafe { GetWindowLongPtrW(overlay.0, GWL_EXSTYLE) as u32 };
        assert_eq!(style & WS_POPUP.0, 0);
        assert_eq!(ex_style & WS_EX_TOPMOST.0, 0);
        assert!(unsafe { IsWindowVisible(overlay.0).as_bool() });
        for _ in 0..30 {
            assert!(!dock_to_layout(overlay.0, &layout, None).unwrap());
        }
        assert_eq!(foreground, unsafe { GetForegroundWindow() });
    }

    #[test]
    fn repairs_child_order_and_accepts_only_overlay_descendants_for_hover() {
        let _desktop = crate::windows_api::taskbar::WINDOW_TEST_LOCK.lock();
        let taskbar = Window::new(None);
        let overlay = Window::new(None);
        let layout = taskbar.layout();
        dock_to_layout(overlay.0, &layout, Some((240, 32))).unwrap();
        let webview = Window::new(Some(overlay.0));
        let renderer = Window::new(Some(webview.0));
        let sibling = Window::new(Some(taskbar.0));
        unsafe {
            SetWindowPos(
                sibling.0,
                HWND_TOP,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            )
            .unwrap();
        }
        assert!(raise_child_if_needed(overlay.0).unwrap());
        assert!(!raise_child_if_needed(overlay.0).unwrap());
        assert!(is_overlay_hit(overlay.0, overlay.0));
        assert!(is_overlay_hit(overlay.0, renderer.0));
        assert!(!is_overlay_hit(overlay.0, sibling.0));
        assert!(!is_overlay_hit(overlay.0, taskbar.0));
    }

    #[test]
    fn webview_mouse_activation_does_not_let_the_shell_eat_clicks() {
        let _desktop = crate::windows_api::taskbar::WINDOW_TEST_LOCK.lock();
        unsafe extern "system" fn shell_activation(
            window: HWND,
            message: u32,
            wparam: WPARAM,
            lparam: LPARAM,
            _id: usize,
            _data: usize,
        ) -> LRESULT {
            if message == WM_MOUSEACTIVATE {
                LRESULT(MA_ACTIVATEANDEAT as isize)
            } else {
                DefSubclassProc(window, message, wparam, lparam)
            }
        }

        let taskbar = Window::new(None);
        let overlay = Window::new(Some(taskbar.0));
        let renderer = Window::new(Some(overlay.0));
        let activation = LPARAM(((WM_LBUTTONDOWN << 16) | 1) as isize);
        unsafe {
            SetWindowSubclass(taskbar.0, Some(shell_activation), 1, 0)
                .ok()
                .unwrap();
            // Reproduce the inherited shell behavior before installing the fix.
            assert_eq!(
                SendMessageW(
                    renderer.0,
                    WM_MOUSEACTIVATE,
                    WPARAM(taskbar.0 .0 as usize),
                    activation
                )
                .0,
                MA_ACTIVATEANDEAT as isize,
            );
        }
        dock_to_layout(overlay.0, &taskbar.layout(), Some((240, 32))).unwrap();
        super::super::watch_overlay_input(overlay.0, |_| {}).unwrap();
        struct StopInput;
        impl Drop for StopInput {
            fn drop(&mut self) {
                super::super::input::stop();
            }
        }
        let _stop = StopInput;
        for _ in 0..2 {
            assert_eq!(
                unsafe {
                    SendMessageW(
                        renderer.0,
                        WM_MOUSEACTIVATE,
                        WPARAM(taskbar.0 .0 as usize),
                        activation,
                    )
                }
                .0,
                MA_NOACTIVATE as isize,
            );
        }
        super::super::input::stop();
        assert_eq!(
            unsafe {
                SendMessageW(
                    renderer.0,
                    WM_MOUSEACTIVATE,
                    WPARAM(taskbar.0 .0 as usize),
                    activation,
                )
                .0
            },
            MA_ACTIVATEANDEAT as isize
        );
    }

    #[test]
    fn failed_attachment_preserves_popup_and_replacement_windows_can_dock() {
        let _desktop = crate::windows_api::taskbar::WINDOW_TEST_LOCK.lock();
        let overlay = Window::new(None);
        let style = unsafe { GetWindowLongPtrW(overlay.0, GWL_STYLE) };
        let ex_style = unsafe { GetWindowLongPtrW(overlay.0, GWL_EXSTYLE) };
        assert!(attach_to_taskbar(overlay.0, HWND(1usize as *mut _)).is_err());
        assert!(attach_to_taskbar(overlay.0, overlay.0).is_err());
        assert_eq!(style, unsafe { GetWindowLongPtrW(overlay.0, GWL_STYLE) });
        assert_eq!(ex_style, unsafe {
            GetWindowLongPtrW(overlay.0, GWL_EXSTYLE)
        });
        let taskbar = Window::new(None);
        dock_to_layout(overlay.0, &taskbar.layout(), Some((240, 32))).unwrap();
        drop(taskbar);
        assert!(!unsafe { IsWindow(overlay.0).as_bool() });
        let replacement_taskbar = Window::new(None);
        let replacement_overlay = Window::new(None);
        dock_to_layout(
            replacement_overlay.0,
            &replacement_taskbar.layout(),
            Some((240, 32)),
        )
        .unwrap();
        assert!(is_taskbar_child(
            replacement_overlay.0,
            replacement_taskbar.0
        ));
    }
}
