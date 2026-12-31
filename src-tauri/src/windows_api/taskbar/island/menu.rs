//! Position newly opened tray menus near the physical click. Keep the island
//! below the popup without changing another process's topmost flag.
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
    existing: Vec<isize>,
    anchor: Option<POINT>,
    deadline: Instant,
    popup: Option<HWND>,
}

thread_local! {
    static MENU: RefCell<Option<Menu>> = const { RefCell::new(None) };
    static CLICK: Cell<Option<(POINT, Instant)>> = const { Cell::new(None) };
}

pub(in crate::windows_api::taskbar) fn remember_click(point: POINT) {
    CLICK.set(Some((point, Instant::now())));
}

// Snapshot on the activation worker before Explorer is asked to show a menu.
// The UI thread may receive the queued watch after the popup is already visible.
pub(crate) fn prepare_tray_menu(pids: Vec<u32>) -> impl FnOnce() + Send {
    struct Snapshot<'a> {
        pids: &'a [u32],
        visible: Vec<isize>,
    }
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        let snapshot = &mut *(data.0 as *mut Snapshot<'_>);
        let mut pid = 0;
        if IsWindowVisible(hwnd).as_bool() {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if snapshot.pids.contains(&pid) {
                snapshot.visible.push(hwnd.0 as isize);
            }
        }
        BOOL(1)
    }
    let mut snapshot = Snapshot {
        pids: &pids,
        visible: Vec::new(),
    };
    let captured =
        unsafe { EnumWindows(Some(collect), LPARAM(&mut snapshot as *mut _ as isize)) }.is_ok();
    let existing = snapshot.visible;
    move || {
        let anchor = CLICK.take().and_then(|(point, at)| {
            (captured && at.elapsed() < DISCOVERY && contains(HWND(DESKTOP.get() as _), point))
                .then_some(point)
        });
        start(pids, existing, anchor);
    }
}

pub(crate) fn watch(pids: Vec<u32>) {
    start(pids, Vec::new(), None);
}

fn start(pids: Vec<u32>, existing: Vec<isize>, anchor: Option<POINT>) {
    let window = HWND(DESKTOP.get() as _);
    if window.is_invalid() || !expanded() || pids.is_empty() {
        return;
    }
    stop();
    if unsafe { SetTimer(window, MENU_TIMER, 60, Some(timer)) } != 0 {
        MENU.replace(Some(Menu {
            window,
            pids,
            existing,
            anchor,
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
    CLICK.set(None);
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
    if hwnd == menu.window
        || menu.existing.contains(&(hwnd.0 as isize))
        || !IsWindowVisible(hwnd).as_bool()
    {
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
    true
}

fn menu_class(name: &str) -> bool {
    name == "#32768"
        || (name.starts_with("Qt")
            && (name.ends_with("QWindowPopupSaveBits") || name.ends_with("QWindowPopup")))
}

// Prefer down/right, flip on the far edges, and stay within this monitor's
// work area even when a secondary screen has a negative origin.
fn destination(point: POINT, popup: RECT, area: RECT, gap: i32) -> Option<POINT> {
    let axis = |p: i32, size: i32, lo: i32, hi: i32| {
        if size <= 0 || size > hi - lo {
            return None;
        }
        if p + gap + size <= hi {
            Some(p + gap)
        } else if p - gap - size >= lo {
            Some(p - gap - size)
        } else {
            Some((p + gap).clamp(lo, hi - size))
        }
    };
    let (w, h) = dimensions(popup);
    Some(POINT {
        x: axis(point.x, w, area.left, area.right)?,
        y: axis(point.y, h, area.top, area.bottom)?,
    })
}

unsafe fn relocation(menu: &Menu, hwnd: HWND, r: RECT) -> Option<POINT> {
    let point = menu.anchor?;
    let gap = (GetDpiForWindow(menu.window).max(96) / 24) as i32;
    let near = gap * 4;
    if (r.left - near..=r.right + near).contains(&point.x)
        && (r.top - near..=r.bottom + near).contains(&point.y)
    {
        return None;
    }
    // Never drag a notification, tooltip or an arbitrary frameless app window.
    let mut class = [0u16; 128];
    let n = GetClassNameW(hwnd, &mut class) as usize;
    if !menu_class(&String::from_utf16_lossy(&class[..n])) {
        return None;
    }
    destination(point, r, work(point).ok()?, gap)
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
        if menu.popup.is_some() || Instant::now() >= menu.deadline || !matches_popup(menu, hwnd) {
            return None;
        }
        let p = rect(hwnd).ok()?;
        let i = visible_bounds(menu.window).ok()?;
        let position = relocation(menu, hwnd, p);
        let overlaps = p.left < i.right && i.left < p.right && p.top < i.bottom && i.top < p.bottom;
        if position.is_none() && !overlaps {
            return None;
        }
        menu.popup = Some(hwnd);
        Some((menu.window, position))
    });
    if let Some((window, position)) = target {
        if let Some(pt) = position {
            // A foreign thread can be inside its modal menu loop. Don't block
            // the island, steal focus or change the popup's size or Z order.
            let _ = SetWindowPos(
                hwnd,
                None,
                pt.x,
                pt.y,
                0,
                0,
                SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER,
            );
        }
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
                    w!("Sysora menu test"),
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
    fn menu_follows_click_and_flips_inside_the_work_area() {
        let area = RECT {
            left: -1920,
            top: 40,
            right: 0,
            bottom: 1040,
        };
        let popup = RECT {
            left: 1800,
            top: 900,
            right: 2000,
            bottom: 1050,
        };
        for (x, y, left, top) in [
            (-1910, 60, -1905, 65),
            (-10, 60, -215, 65),
            (-10, 1030, -215, 875),
            (-1910, 1030, -1905, 875),
        ] {
            assert_eq!(
                destination(POINT { x, y }, popup, area, 5),
                Some(POINT { x: left, y: top })
            );
        }
        let oversized = RECT {
            bottom: 2000,
            ..popup
        };
        assert_eq!(
            destination(POINT { x: -900, y: 300 }, oversized, area, 5),
            None
        );
    }

    #[test]
    fn only_explicit_menu_classes_can_move() {
        for name in ["#32768", "Qt6121QWindowPopupSaveBits", "Qt5QWindowPopup"] {
            assert!(menu_class(name));
        }
        for name in [
            "Qt6121QWindowIcon",
            "Qt6QWindowToolTip",
            "tooltips_class32",
            "Chrome_WidgetWin_1",
            "STATIC",
        ] {
            assert!(!menu_class(name));
        }
    }

    #[test]
    fn ignores_existing_windows_and_consumes_the_click_once() {
        let _desktop = crate::windows_api::taskbar::WINDOW_TEST_LOCK.lock();
        unsafe {
            let island = Fixture::new(true);
            DESKTOP.set(island.0 .0 as isize);
            set_expanded(true);
            let existing = Fixture::new(true);
            let point = POINT {
                x: -29990,
                y: -29990,
            };
            remember_click(point);
            let begin = prepare_tray_menu(vec![std::process::id()]);
            let fresh = Fixture::new(true);
            begin();
            MENU.with_borrow(|m| assert_eq!(m.as_ref().unwrap().anchor, Some(point)));
            on_show(existing.0);
            assert!(!yielding(island.0));
            on_show(fresh.0);
            assert!(yielding(island.0));
            prepare_tray_menu(vec![std::process::id()])();
            MENU.with_borrow(|m| assert!(m.as_ref().unwrap().anchor.is_none()));
            clear();
        }
    }

    #[test]
    fn menu_survives_shell_reorder_and_resize_then_island_recovers() {
        let _desktop = crate::windows_api::taskbar::WINDOW_TEST_LOCK.lock();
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
