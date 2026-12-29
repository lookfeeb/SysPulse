//! Keep this island below the pinned app's popup without changing another
//! process's topmost flag. All state belongs to the overlay's UI thread.
use super::*;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{BOOL, LPARAM};

const MENU_TIMER: usize = 0x5350_4d4e;
const DISCOVERY: Duration = Duration::from_secs(2);
const ORDER_ONLY: SET_WINDOW_POS_FLAGS =
    SET_WINDOW_POS_FLAGS(SWP_NOMOVE.0 | SWP_NOSIZE.0 | SWP_NOACTIVATE.0 | SWP_NOOWNERZORDER.0);

struct Menu {
    window: HWND,
    pids: Vec<u32>,
    deadline: Instant,
    popup: Option<HWND>,
}

thread_local! {
    static MENU: RefCell<Option<Menu>> = const { RefCell::new(None) };
}

pub(crate) fn watch(pids: Vec<u32>) {
    let window = HWND(DESKTOP.get() as _);
    if window.is_invalid() || !expanded() || pids.is_empty() {
        return;
    }
    stop();
    if unsafe { SetTimer(window, MENU_TIMER, 60, Some(timer)) } != 0 {
        MENU.replace(Some(Menu {
            window,
            pids,
            deadline: Instant::now() + DISCOVERY,
            popup: None,
        }));
    }
}

pub(in crate::windows_api::taskbar) fn yielding(window: HWND) -> bool {
    MENU.with_borrow(|s| {
        s.as_ref()
            .is_some_and(|m| m.window == window && m.popup.is_some())
    })
}

pub(super) fn stop() {
    if let Some(menu) = MENU.take() {
        unsafe {
            let _ = KillTimer(menu.window, MENU_TIMER);
            if menu.popup.is_some() && enabled(menu.window) && IsWindow(menu.window).as_bool() {
                let _ = SetWindowPos(menu.window, HWND_TOPMOST, 0, 0, 0, 0, ORDER_ONLY);
            }
        }
    }
}

unsafe fn matches_popup(menu: &Menu, hwnd: HWND) -> bool {
    if hwnd == menu.window || !IsWindowVisible(hwnd).as_bool() {
        return false;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if !menu.pids.contains(&pid) {
        return false;
    }
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
    if style & (WS_CHILD | WS_POPUP).0 != WS_POPUP.0 {
        return false;
    }
    // Standard Win32 menus, Electron popups and tray flyouts. Exclude
    // ordinary application frames belonging to the same process.
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    if ex & WS_EX_TOOLWINDOW.0 == 0 && style & (WS_CAPTION | WS_THICKFRAME).0 != 0 {
        return false;
    }
    let (Ok(p), Ok(i)) = (rect(hwnd), visible_bounds(menu.window)) else {
        return false;
    };
    p.left < i.right && i.left < p.right && p.top < i.bottom && i.top < p.bottom
}

unsafe fn place_behind(window: HWND, popup: HWND) {
    if !super::super::is_above_window(window, popup) {
        return;
    }
    // A non-topmost popup (e.g. OneDrive) cannot cover a topmost island.
    // Demote only our own window and keep it immediately below the popup.
    if GetWindowLongPtrW(popup, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0
        && GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0
    {
        let _ = SetWindowPos(window, HWND_NOTOPMOST, 0, 0, 0, 0, ORDER_ONLY);
    }
    if IsWindow(popup).as_bool() {
        let _ = SetWindowPos(window, popup, 0, 0, 0, 0, ORDER_ONLY);
    }
}

// The shell hook sees SHOW/FOREGROUND before the next positioning pass.
// Never hold a RefCell borrow across SetWindowPos, which can re-enter us.
pub(in crate::windows_api::taskbar) unsafe fn on_show(hwnd: HWND) {
    let target = MENU.with_borrow_mut(|slot| {
        let menu = slot.as_mut()?;
        if menu.popup.is_some() || !matches_popup(menu, hwnd) {
            return None;
        }
        menu.popup = Some(hwnd);
        Some(menu.window)
    });
    if let Some(window) = target {
        place_behind(window, hwnd);
    }
}

unsafe extern "system" fn timer(window: HWND, _: u32, _: usize, _: u32) {
    let Some((popup, expired)) = MENU.with_borrow(|s| {
        let m = s.as_ref().filter(|m| m.window == window)?;
        Some((m.popup, Instant::now() >= m.deadline))
    }) else {
        return;
    };
    if let Some(hwnd) = popup {
        if MENU.with_borrow(|s| s.as_ref().is_some_and(|m| matches_popup(m, hwnd))) {
            place_behind(window, hwnd);
        } else {
            stop();
        }
    } else if expired {
        stop();
    } else {
        // Covers an already shown popup and systems without WinEvent hooks.
        unsafe extern "system" fn visit(hwnd: HWND, _: LPARAM) -> BOOL {
            on_show(hwnd);
            BOOL((!MENU.with_borrow(|s| s.as_ref().is_some_and(|m| m.popup.is_some()))) as i32)
        }
        let _ = EnumWindows(Some(visit), LPARAM(0));
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{ensure_above_window, is_above_window};
    use super::*;
    use windows::core::w;

    struct Fixture(HWND);
    impl Fixture {
        unsafe fn new(topmost: bool) -> Self {
            let mut ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            if topmost {
                ex |= WS_EX_TOPMOST;
            }
            Self(
                CreateWindowExW(
                    ex,
                    w!("STATIC"),
                    w!("SysPulse menu test"),
                    WS_POPUP | WS_VISIBLE,
                    -30000,
                    -30000,
                    60,
                    80,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap(),
            )
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }

    #[test]
    fn menu_survives_shell_reorder_and_resize_then_island_recovers() {
        unsafe {
            for topmost in [true, false] {
                let popup = Fixture::new(topmost);
                let island = Fixture::new(true);
                let hwnd = island.0;
                DESKTOP.set(hwnd.0 as isize);
                set_expanded(true);
                let bounds = rect(hwnd).unwrap();
                watch(vec![0]);
                on_show(popup.0);
                assert!(!yielding(hwnd));
                watch(vec![std::process::id()]);
                on_show(popup.0);
                assert!(yielding(hwnd));
                assert!(is_above_window(popup.0, hwnd));
                let bar = Fixture::new(true);
                assert!(!ensure_above_window(hwnd, bar.0).unwrap());
                place(hwnd, bounds, false).unwrap();
                assert!(expanded() && is_above_window(popup.0, hwnd));
                assert_eq!(rect(hwnd).unwrap(), bounds);
                assert_eq!(
                    GetWindowLongPtrW(popup.0, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0,
                    topmost
                );
                drop(popup);
                timer(hwnd, WM_TIMER, MENU_TIMER, 0);
                assert!(!yielding(hwnd));
                assert!(is_above_window(hwnd, bar.0));
                assert!(expanded());
                clear();
            }
        }
    }
}
