//! Hide the actual HWND so transparent areas cannot consume mouse input.
//! A timer also catches F11 transitions without a foreground-window change.
use super::*;
use windows::Win32::Graphics::Gdi::{ClientToScreen, MonitorFromWindow};

const TIMER: usize = 0x5350_4653;
thread_local! {
    static WATCHING: Cell<bool> = const {Cell::new(false)};
    static HIDDEN: Cell<bool> = const {Cell::new(false)};
}

fn covers(client: RECT, screen: RECT) -> bool {
    client.left <= screen.left
        && client.top <= screen.top
        && client.right >= screen.right
        && client.bottom >= screen.bottom
}

pub(super) unsafe fn foreground_covers(window: HWND) -> bool {
    let front = GetForegroundWindow();
    if front.is_invalid()
        || front == window
        || front == GetShellWindow()
        || !IsWindowVisible(front).as_bool()
        || IsIconic(front).as_bool()
    {
        return false;
    }
    let mut name = [0u16; 64];
    let length = GetClassNameW(front, &mut name) as usize;
    if matches!(
        String::from_utf16_lossy(&name[..length]).as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    ) {
        return false;
    }
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let mut client = RECT::default();
    let mut origin = POINT::default();
    // Maximized frames can extend past every edge. Their client area does not.
    GetMonitorInfoW(
        MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
        &mut info,
    )
    .as_bool()
        && GetClientRect(front, &mut client).is_ok()
        && ClientToScreen(front, &mut origin).as_bool()
        && covers(offset(client, origin.x, origin.y), info.rcMonitor)
}

pub(super) fn hidden() -> bool {
    HIDDEN.get()
}

unsafe extern "system" fn tick(window: HWND, _: u32, _: usize, _: u32) {
    if !enabled(window) || !WATCHING.get() || DRAG.get().is_some() {
        return;
    }
    let hide = foreground_covers(window);
    if HIDDEN.replace(hide) != hide {
        let _ = ShowWindow(window, if hide { SW_HIDE } else { SW_SHOWNOACTIVATE });
    }
}

pub(super) fn configure(window: HWND, active: bool) {
    if active && !WATCHING.get() {
        unsafe {
            WATCHING.set(SetTimer(window, TIMER, 400, Some(tick)) != 0);
            tick(window, WM_TIMER, TIMER, 0);
        }
    } else if !active && WATCHING.replace(false) {
        unsafe {
            let _ = KillTimer(window, TIMER);
            if HIDDEN.replace(false) && IsWindow(window).as_bool() {
                let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_full_monitor_coverage_hides_the_island() {
        let screen = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        assert!(covers(screen, screen));
        assert!(!covers(
            RECT {
                bottom: 1040,
                ..screen
            },
            screen
        ));
        assert!(!covers(RECT { top: 32, ..screen }, screen));
        assert!(!covers(offset(screen, 1920, 0), screen));
    }
}
