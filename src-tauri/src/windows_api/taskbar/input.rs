//! WebView2 renders in foreign child HWNDs. Receive the physical click sequence
//! before Chromium dispatches DOM events, but only act on this overlay's HWNDs.
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::OnceLock;
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

const SETTINGS: usize = 0;
const DISMISS: usize = 1;
const EXPAND: usize = 2;
const SUBCLASS_ID: usize = 0x5350_4443;
static TRAY_MESSAGE: OnceLock<u32> = OnceLock::new();

pub enum OverlayAction {
    Click(&'static str),
    WechatPopup(u32),
    TrayStart(POINT),
    TrayEnd(bool),
    TrayHover(bool),
    TrayReturn([f64; 2]),
}

#[derive(Clone, Copy)]
enum Transfer {
    FromTray(POINT),
    FromIsland(POINT),
}

enum TrayEvent {
    Start(POINT),
    End(bool),
    Hover(bool),
    Return(POINT),
}

fn return_position(point: POINT, left: i32, top: i32, dpi: u32) -> [f64; 2] {
    let scale = dpi.max(96) as f64 / 96.;
    [
        (point.x as f64 - left as f64) / scale,
        (point.y as f64 - top as f64) / scale,
    ]
}

fn moved(a: POINT, b: POINT) -> bool {
    a.x.abs_diff(b.x).max(a.y.abs_diff(b.y)) >= 6
}

/// Only accept the shell notification area or the visible overflow popup.
/// Coordinates from WH_MOUSE_LL are physical pixels even on mixed-DPI screens.
pub(crate) unsafe fn in_tray(pt: POINT) -> bool {
    let root = GetAncestor(WindowFromPoint(pt), GA_ROOT);
    let mut name = [0u16; 64];
    let n = GetClassNameW(root, &mut name) as usize;
    let class = &name[..n];
    if class.iter().copied().eq("Shell_TrayWnd".encode_utf16()) {
        let Ok(tray) = FindWindowExW(root, HWND::default(), w!("TrayNotifyWnd"), PCWSTR::null())
        else {
            return false;
        };
        return contains(tray, pt);
    }
    [
        "TopLevelWindowForOverflowXamlIsland",
        "NotifyIconOverflowWindow",
    ]
    .iter()
    .any(|s| class.iter().copied().eq(s.encode_utf16()))
}

unsafe fn contains(window: HWND, pt: POINT) -> bool {
    IsWindowVisible(window).as_bool() && super::island::contains(window, pt)
}

static RELEASE_MESSAGE: OnceLock<u32> = OnceLock::new();
static DRAG_MESSAGE: OnceLock<u32> = OnceLock::new();
static OPEN_MESSAGE: OnceLock<u32> = OnceLock::new();
thread_local! {
    static INPUT: RefCell<Option<OverlayInput>> = const { RefCell::new(None) };
}

struct OverlayInput {
    hook: HHOOK,
    overlay: HWND,
    clicks: Clicks,
    island_pressed: bool,
    open: Rc<dyn Fn(OverlayAction)>,
    transfer: Option<Transfer>,
    tray_hover: bool,
    tray_events: std::collections::VecDeque<TrayEvent>,
}

impl Drop for OverlayInput {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWindowsHookEx(self.hook);
            let _ = RemoveWindowSubclass(self.overlay, Some(window_proc), SUBCLASS_ID);
        }
    }
}

/// Must be installed and removed on the UI message-loop thread.
pub fn watch(overlay: HWND, open: impl Fn(OverlayAction) + 'static) -> Result<()> {
    let open: Rc<dyn Fn(OverlayAction)> = Rc::new(open);
    // Keep the callback and its outstanding tray lookup across config refreshes.
    if INPUT.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|input| input.overlay == overlay)
    }) {
        return Ok(());
    }
    stop();
    let message = *OPEN_MESSAGE
        .get_or_init(|| unsafe { RegisterWindowMessageW(w!("Sysora.OverlayDoubleClick")) });
    let drag_message =
        *DRAG_MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("Sysora.IslandPress")) });
    let release_message = *RELEASE_MESSAGE
        .get_or_init(|| unsafe { RegisterWindowMessageW(w!("Sysora.IslandRelease")) });
    let tray_message =
        *TRAY_MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("Sysora.TrayTransfer")) });
    if tray_message == 0 || message == 0 || drag_message == 0 || release_message == 0 {
        return Err(windows::core::Error::from_win32());
    }
    unsafe {
        SetWindowSubclass(overlay, Some(window_proc), SUBCLASS_ID, 0).ok()?;
        let hook = match SetWindowsHookExW(
            WH_MOUSE_LL,
            Some(mouse_proc),
            GetModuleHandleW(PCWSTR::null())?,
            0,
        ) {
            Ok(hook) => hook,
            Err(error) => {
                let _ = RemoveWindowSubclass(overlay, Some(window_proc), SUBCLASS_ID);
                return Err(error);
            }
        };
        INPUT.with(|slot| {
            *slot.borrow_mut() = Some(OverlayInput {
                hook,
                overlay,
                clicks: Clicks::default(),
                island_pressed: false,
                transfer: None,
                tray_hover: false,
                tray_events: Default::default(),
                open,
            })
        });
    }
    tracing::info!("overlay native double-click handler installed");
    Ok(())
}

pub fn stop() {
    super::island::clear();
    // Drop outside the borrow: Win32 cleanup can reenter a window procedure.
    let input = INPUT.with(|slot| slot.borrow_mut().take());
    drop(input);
}

// Match only dedicated notification windows. Generic Qt tools include menus
// and chat windows, so they must never be treated as new messages.
pub(super) unsafe fn on_popup(window: HWND) {
    if window.is_invalid() || !super::island::active() || GetAncestor(window, GA_ROOT) != window {
        return;
    }
    let mut class = [0u16; 64];
    let len = GetClassNameW(window, &mut class) as usize;
    if !matches!(
        String::from_utf16_lossy(&class[..len]).as_str(),
        "WeChatNotificationWnd" | "WeChatNotifyWnd"
    ) {
        return;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(window, Some(&mut pid));
    let open = INPUT.with(|slot| slot.borrow().as_ref().map(|input| input.open.clone()));
    if let Some(open) = open {
        open(OverlayAction::WechatPopup(pid));
    }
}

// Called from the UI timer or release handler, never inside the hook.
pub(super) fn strip_drag(window: HWND, active: bool) {
    let open = INPUT.with(|slot| {
        let mut slot = slot.borrow_mut();
        let input = slot.as_mut().filter(|input| input.overlay == window)?;
        if active {
            input.clicks = Clicks::default();
        }
        Some(input.open.clone())
    });
    if let Some(open) = open {
        open(OverlayAction::Click(if active {
            "drag"
        } else {
            "drag-end"
        }));
    }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let message = wparam.0 as u32;
    if code >= 0
        && matches!(
            message,
            WM_MOUSEMOVE
                | WM_LBUTTONDOWN
                | WM_LBUTTONUP
                | WM_RBUTTONDOWN
                | WM_MBUTTONDOWN
                | WM_XBUTTONDOWN
        )
    {
        let target = INPUT.with(|slot| {
            slot.borrow().as_ref().map(|input| {
                (
                    input.overlay,
                    input.clicks.pressed.is_some(),
                    matches!(input.transfer, Some(Transfer::FromTray(_))),
                )
            })
        });
        if let Some((overlay, pressed, from_tray)) = target {
            if message == WM_MOUSEMOVE && !pressed && !from_tray {
                return CallNextHookEx(None, code, wparam, lparam);
            }
            let event = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            // Mouse moves only matter during a press (drag rejection).
            let needs_hit = message != WM_MOUSEMOVE;
            let over = needs_hit
                && IsWindowVisible(overlay).as_bool()
                && super::is_overlay_hit(overlay, WindowFromPoint(event.pt));
            let desktop = super::island::enabled(overlay);
            let strip_press = message == WM_LBUTTONDOWN
                && desktop
                && over
                && super::island::on_strip(overlay, event.pt);
            let down = !matches!(message, WM_MOUSEMOVE | WM_LBUTTONUP);
            let post = |action| {
                let _ = PostMessageW(
                    overlay,
                    *OPEN_MESSAGE.get().unwrap(),
                    WPARAM(action),
                    LPARAM(0),
                );
            };
            // Keep the hook independent of UI Automation, IPC and filesystem I/O.
            // Preserve the expanded hit area until a tray gesture ends.
            let send = |action: TrayEvent| {
                if PostMessageW(overlay, *TRAY_MESSAGE.get().unwrap(), WPARAM(0), LPARAM(0)).is_ok()
                {
                    INPUT.with(|slot| {
                        if let Some(input) = slot.borrow_mut().as_mut() {
                            input.tray_events.push_back(action);
                        }
                    });
                }
            };
            if desktop && from_tray && message == WM_MOUSEMOVE {
                let hover = contains(overlay, event.pt);
                let changed = INPUT.with(|slot| {
                    slot.borrow_mut().as_mut().is_some_and(|input| {
                        std::mem::replace(&mut input.tray_hover, hover) != hover
                    })
                });
                if changed {
                    send(TrayEvent::Hover(hover));
                }
                return CallNextHookEx(None, code, wparam, lparam);
            }
            if desktop && needs_hit {
                if message == WM_RBUTTONDOWN && over && super::island::expanded() {
                    super::island::menu::remember_click(event.pt);
                }
                let start = message == WM_LBUTTONDOWN && !over && in_tray(event.pt);
                if down && !over && !start && super::island::expanded() {
                    post(DISMISS);
                }
                let previous = INPUT.with(|slot| {
                    let mut input = slot.borrow_mut();
                    let input = input.as_mut()?;
                    input.tray_hover = false;
                    let old = input.transfer.take();
                    if start {
                        input.transfer = Some(Transfer::FromTray(event.pt));
                    } else if message == WM_LBUTTONDOWN
                        && over
                        && !strip_press
                        && super::island::expanded()
                    {
                        input.transfer = Some(Transfer::FromIsland(event.pt));
                    }
                    old
                });
                if let Some(Transfer::FromTray(from)) = previous {
                    let drop_here = message == WM_LBUTTONUP
                        && moved(from, event.pt)
                        && contains(overlay, event.pt);
                    send(TrayEvent::End(drop_here));
                }
                if start {
                    send(TrayEvent::Start(event.pt));
                }
                if let Some(Transfer::FromIsland(from)) = previous {
                    if message == WM_LBUTTONUP
                        && moved(from, event.pt)
                        && super::island::expanded()
                        && in_tray(event.pt)
                    {
                        send(TrayEvent::Return(from));
                    }
                }
            } else if !desktop && needs_hit {
                INPUT.with(|s| {
                    if let Some(i) = s.borrow_mut().as_mut() {
                        i.transfer = None;
                    }
                });
            }
            let expanded = desktop && super::island::expanded();
            // Clicks::feed forgets a press once it becomes a drag. Track its
            // release separately, including when the pointer leaves the window.
            if matches!(message, WM_LBUTTONDOWN | WM_LBUTTONUP) {
                let msg = INPUT.with(|slot| {
                    let mut slot = slot.borrow_mut();
                    let input = slot.as_mut()?;
                    if message == WM_LBUTTONDOWN {
                        input.island_pressed = strip_press;
                        if input.island_pressed {
                            return DRAG_MESSAGE.get();
                        }
                    } else if std::mem::take(&mut input.island_pressed) {
                        return RELEASE_MESSAGE.get();
                    }
                    None
                });
                if let Some(msg) = msg {
                    let _ = PostMessageW(
                        overlay,
                        *msg,
                        WPARAM(event.pt.x as usize),
                        LPARAM(event.pt.y as isize),
                    );
                }
            }
            let action = INPUT.with(|slot| {
                let mut slot = slot.borrow_mut();
                let input = slot.as_mut()?;
                input.clicks.action(
                    message,
                    event.pt,
                    event.time,
                    if !over {
                        Surface::Outside
                    } else if expanded {
                        Surface::Panel
                    } else if desktop {
                        Surface::Island
                    } else {
                        Surface::Taskbar
                    },
                    GetDoubleClickTime(),
                    click_tolerance(
                        desktop,
                        GetSystemMetrics(SM_CXDOUBLECLK),
                        GetSystemMetrics(SM_CYDOUBLECLK),
                    ),
                )
            });
            if let Some(action) = action {
                post(action);
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _data: usize,
) -> LRESULT {
    if TRAY_MESSAGE.get().copied() == Some(message) {
        let event = INPUT.with(|slot| {
            let mut slot = slot.borrow_mut();
            let input = slot.as_mut().filter(|input| input.overlay == window)?;
            Some((input.open.clone(), input.tray_events.pop_front()?))
        });
        if let Some((open, event)) = event.filter(|_| super::island::enabled(window)) {
            match event {
                TrayEvent::Start(pt) => open(OverlayAction::TrayStart(pt)),
                TrayEvent::End(drop_here) => open(OverlayAction::TrayEnd(drop_here)),
                TrayEvent::Hover(over) => open(OverlayAction::TrayHover(over)),
                TrayEvent::Return(point) => {
                    let mut r = windows::Win32::Foundation::RECT::default();
                    if GetWindowRect(window, &mut r).is_ok() {
                        open(OverlayAction::TrayReturn(return_position(
                            point,
                            r.left,
                            r.top,
                            windows::Win32::UI::HiDpi::GetDpiForWindow(window),
                        )));
                    }
                }
            }
        }
        return LRESULT(0);
    }
    let released = RELEASE_MESSAGE.get().copied() == Some(message);
    if released || DRAG_MESSAGE.get().copied() == Some(message) {
        let point = POINT {
            x: wparam.0 as i32,
            y: lparam.0 as i32,
        };
        let result = if released {
            super::island::update(window, point, true)
        } else {
            super::island::begin(window, point)
        };
        if let Err(error) = result {
            tracing::warn!(?error, "island drag unavailable");
        }
        return LRESULT(0);
    }
    if message == WM_TIMER && super::island::is_timer(wparam.0) {
        if super::island::enabled(window) {
            if let Err(error) = super::island::tick(window) {
                super::island::stop(window);
                tracing::warn!(?error, "island drag interrupted");
            }
        } else {
            let _ = KillTimer(window, wparam.0);
        }
        return LRESULT(0);
    }
    if message == WM_MOUSEACTIVATE {
        // A child otherwise forwards activation to Explorer. Preserve shell
        // focus while allowing WebView2 to receive ordinary/context-menu clicks.
        return LRESULT(MA_NOACTIVATE as isize);
    }
    if OPEN_MESSAGE.get().copied() == Some(message) {
        let callback = INPUT.with(|slot| {
            let slot = slot.borrow();
            let input = slot.as_ref().filter(|input| input.overlay == window)?;
            let action = match wparam.0 {
                SETTINGS if !super::island::enabled(window) => "settings",
                DISMISS if super::island::expanded() => "dismiss",
                EXPAND if super::island::enabled(window) && !super::island::expanded() => "toggle",
                _ => return None,
            };
            Some((input.open.clone(), action))
        });
        if let Some((open, action)) = callback {
            if action == "settings" && super::island::enabled(window) {
                open(OverlayAction::Click("dismiss"));
            }
            open(OverlayAction::Click(action));
        }
        return LRESULT(0);
    }
    if message == WM_NCDESTROY {
        let _ = RemoveWindowSubclass(window, Some(window_proc), id);
    }
    DefSubclassProc(window, message, wparam, lparam)
}

#[derive(Clone, Copy)]
struct Press {
    point: POINT,
    time: u32,
}

#[derive(Default)]
struct Clicks {
    first: Option<Press>,
    pressed: Option<Press>,
    second: bool,
}

fn click_tolerance(desktop: bool, x: i32, y: i32) -> (i32, i32) {
    // Keep movement strictly below the minimum physical drag threshold
    // even when Windows has a large double-click rectangle.
    let max = if desktop { 3 } else { i32::MAX };
    ((x.max(2) / 2).min(max), (y.max(2) / 2).min(max))
}

#[derive(Clone, Copy, PartialEq)]
enum Surface {
    Outside,
    Taskbar,
    Island,
    Panel,
}

impl Clicks {
    // Only the taskbar uses double-clicks. Desktop panel clicks belong to WebView2.
    fn action(
        &mut self,
        message: u32,
        point: POINT,
        time: u32,
        surface: Surface,
        interval: u32,
        tolerance: (i32, i32),
    ) -> Option<usize> {
        if surface == Surface::Panel {
            *self = Self::default();
            return None;
        }
        if self.feed(
            message,
            point,
            time,
            surface != Surface::Outside,
            interval,
            tolerance,
        ) {
            return (surface == Surface::Taskbar).then_some(SETTINGS);
        }
        if surface == Surface::Island && message == WM_LBUTTONUP {
            return self.first.take().map(|_| EXPAND);
        }
        None
    }

    fn feed(
        &mut self,
        message: u32,
        point: POINT,
        time: u32,
        over: bool,
        interval: u32,
        tolerance: (i32, i32),
    ) -> bool {
        let close = |a: POINT, b: POINT| {
            (a.x as i64 - b.x as i64).abs() <= tolerance.0 as i64
                && (a.y as i64 - b.y as i64).abs() <= tolerance.1 as i64
        };
        match message {
            WM_LBUTTONDOWN if over => {
                self.second = self.first.is_some_and(|first| {
                    time.wrapping_sub(first.time) <= interval && close(first.point, point)
                });
                self.first = None;
                self.pressed = Some(Press { point, time });
            }
            WM_LBUTTONUP if over => {
                if let Some(pressed) = self.pressed.take().filter(|p| close(p.point, point)) {
                    if self.second {
                        *self = Self::default();
                        return true;
                    }
                    self.first = Some(pressed);
                } else {
                    *self = Self::default();
                }
            }
            WM_MOUSEMOVE => {
                if self.pressed.is_some_and(|p| !close(p.point, point)) {
                    *self = Self::default();
                }
            }
            _ => *self = Self::default(),
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_transfers_respect_drag_threshold_and_window_dpi() {
        let start = POINT { x: -1800, y: -150 };
        assert!(!moved(start, POINT { x: -1796, y: -151 }));
        assert!(moved(start, POINT { x: -1794, y: -150 }));
        assert_eq!(return_position(start, -1920, -210, 144), [80., 40.]);
        assert_eq!(return_position(start, -1920, -210, 120), [96., 48.]);
    }

    fn click(clicks: &mut Clicks, time: u32, x: i32, over: bool) -> bool {
        let point = POINT { x, y: -100 };
        assert!(!clicks.feed(WM_LBUTTONDOWN, point, time, over, 500, (4, 4)));
        clicks.feed(
            WM_LBUTTONUP,
            point,
            time.wrapping_add(20),
            over,
            500,
            (4, 4),
        )
    }

    #[test]
    fn two_completed_clicks_open_once_including_across_tick_wrap() {
        for start in [100, u32::MAX - 80] {
            let mut clicks = Clicks::default();
            assert!(!click(&mut clicks, start, -200, true));
            assert!(click(&mut clicks, start.wrapping_add(150), -198, true));
            assert!(!click(&mut clicks, start.wrapping_add(220), -198, true));
        }
    }

    #[test]
    fn slow_distant_outside_and_other_button_clicks_do_not_open() {
        for (delay, x, over) in [(501, 10, true), (150, 20, true), (150, 10, false)] {
            let mut clicks = Clicks::default();
            assert!(!click(&mut clicks, 100, 10, true));
            assert!(!click(&mut clicks, 100 + delay, x, over));
        }
        let mut clicks = Clicks::default();
        assert!(!click(&mut clicks, 100, 10, true));
        clicks.feed(
            WM_RBUTTONDOWN,
            POINT { x: 10, y: -100 },
            150,
            true,
            500,
            (4, 4),
        );
        assert!(!click(&mut clicks, 200, 10, true));
    }

    #[test]
    fn only_taskbar_double_clicks_open_settings() {
        let pt = POINT { x: 50, y: 50 };
        for second in [Surface::Panel, Surface::Island] {
            let mut clicks = Clicks::default();
            let mut feed = |msg, t, surface| clicks.action(msg, pt, t, surface, 500, (3, 3));
            assert_eq!(feed(WM_LBUTTONDOWN, 10, Surface::Island), None);
            assert_eq!(feed(WM_LBUTTONUP, 20, Surface::Island), Some(EXPAND));
            assert_eq!(feed(WM_LBUTTONDOWN, 80, second), None);
            assert_eq!(
                feed(WM_LBUTTONUP, 90, second),
                (second == Surface::Island).then_some(EXPAND)
            );
            for t in [100, 150] {
                assert_eq!(feed(WM_LBUTTONDOWN, t, Surface::Panel), None);
                assert_eq!(feed(WM_LBUTTONUP, t + 10, Surface::Panel), None);
            }
            assert_eq!(feed(WM_LBUTTONDOWN, 200, Surface::Taskbar), None);
            assert_eq!(feed(WM_LBUTTONUP, 210, Surface::Taskbar), None);
            assert_eq!(feed(WM_LBUTTONDOWN, 250, Surface::Taskbar), None);
            assert_eq!(feed(WM_LBUTTONUP, 260, Surface::Taskbar), Some(SETTINGS));
        }
    }

    #[test]
    fn double_click_and_minimum_drag_clear_the_sequence() {
        let mut clicks = Clicks::default();
        assert!(!click(&mut clicks, 100, 10, true));
        assert!(clicks.first.is_some());
        assert!(click(&mut clicks, 200, 10, true));
        assert!(clicks.first.is_none());
        let origin = POINT { x: 10, y: 10 };
        let tolerance = click_tolerance(true, 20, 20);
        clicks.feed(WM_LBUTTONDOWN, origin, 300, true, 500, tolerance);
        assert!(!clicks.feed(
            WM_LBUTTONUP,
            POINT { x: 14, ..origin },
            310,
            true,
            500,
            tolerance
        ));
        assert!(clicks.first.is_none());
        assert_eq!(click_tolerance(false, 20, 20), (10, 10));
    }

    #[test]
    fn tray_drag_tolerance_handles_negative_coordinates() {
        let from = POINT { x: -240, y: 87 };
        assert!(!moved(from, POINT { x: -239, y: 84 }));
        assert!(moved(from, POINT { x: 0, y: -340 }));
    }

    #[test]
    fn dragging_out_and_back_cancels_the_sequence() {
        let mut clicks = Clicks::default();
        let origin = POINT { x: 10, y: -100 };
        clicks.feed(WM_LBUTTONDOWN, origin, 100, true, 500, (4, 4));
        clicks.feed(
            WM_MOUSEMOVE,
            POINT { x: 30, ..origin },
            110,
            false,
            500,
            (4, 4),
        );
        assert!(!clicks.feed(WM_LBUTTONUP, origin, 120, true, 500, (4, 4)));
        assert!(!click(&mut clicks, 200, 10, true));
    }
}
