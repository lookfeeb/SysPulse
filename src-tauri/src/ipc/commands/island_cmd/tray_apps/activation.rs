use super::*;
use std::{thread::sleep, time::Duration};
use windows::core::Interface;
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::{
    Foundation::{BOOL, HWND, LPARAM},
    UI::Shell::{FOLDERID_OneDrive, SHGetKnownFolderPath, KF_FLAG_DEFAULT},
};

struct WindowSearch<'a> {
    pids: &'a [u32],
    visible: Option<HWND>,
    list: Vec<HWND>,
}

unsafe extern "system" fn find_window(hwnd: HWND, data: LPARAM) -> BOOL {
    let search = &mut *(data.0 as *mut WindowSearch<'_>);
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if !search.pids.contains(&pid)
        || GetWindowTextLengthW(hwnd) == 0
        || GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0
            != 0
        || !IsWindowEnabled(hwnd).as_bool()
    {
        return BOOL(1);
    }
    // Only the application can reliably revive a window it hid itself.
    if !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }
    search.visible.get_or_insert(hwnd);
    search.list.push(hwnd);
    BOOL((search.list.len() < 32) as i32)
}

pub(super) unsafe fn visible_window(entry: &Entry) -> Option<HWND> {
    let mut search = WindowSearch {
        pids: &entry.pids,
        visible: None,
        list: vec![],
    };
    let _ = EnumWindows(Some(find_window), LPARAM(&mut search as *mut _ as isize));
    search.visible
}

pub(in super::super) fn windows(id: &str, activate: Option<isize>) -> Vec<(isize, String)> {
    let Ok(apps) = entries() else { return vec![] };
    let Some(entry) = apps.get(id) else {
        return vec![];
    };
    unsafe {
        let mut search = WindowSearch {
            pids: &entry.pids,
            visible: None,
            list: vec![],
        };
        let _ = EnumWindows(Some(find_window), LPARAM(&mut search as *mut _ as isize));
        search
            .list
            .into_iter()
            .filter_map(|hwnd| {
                let key = hwnd.0 as isize;
                if let Some(target) = activate {
                    return (target == key && focus(entry, hwnd)).then(|| (key, String::new()));
                }
                let mut buf = [0u16; 160];
                let n = GetWindowTextW(hwnd, &mut buf);
                (n > 0).then(|| (key, String::from_utf16_lossy(&buf[..n as usize])))
            })
            .collect()
    }
}

unsafe fn restore_window(entry: &Entry) -> bool {
    let Some(hwnd) = visible_window(entry) else {
        return false;
    };
    focus(entry, hwnd)
}
unsafe fn focus(entry: &Entry, hwnd: HWND) -> bool {
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if !entry.pids.contains(&pid)
        || !IsWindowVisible(hwnd).as_bool()
        || !IsWindowEnabled(hwnd).as_bool()
    {
        return false;
    }
    if IsIconic(hwnd).as_bool() {
        if !ShowWindowAsync(hwnd, SW_RESTORE).as_bool() {
            return false;
        }
        for _ in 0..15 {
            if !IsIconic(hwnd).as_bool() {
                break;
            }
            sleep(Duration::from_millis(12));
        }
    }
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    entry.pids.contains(&pid)
        && IsWindowVisible(hwnd).as_bool()
        && !IsIconic(hwnd).as_bool()
        && IsWindowEnabled(hwnd).as_bool()
        && (GetForegroundWindow() == hwnd || SetForegroundWindow(hwnd).as_bool())
}

unsafe fn invoke_button(button: &IUIAutomationElement) -> bool {
    button
        .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
        .and_then(|trigger| trigger.Invoke())
        .is_ok()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Open,
    Menu,
}

unsafe fn invoke_icon(apps: &BTreeMap<String, Entry>, id: &str, action: Action) -> bool {
    visit_buttons(true, |button, name| {
        if unique_id(apps, name).as_deref() != Some(id) || button.CurrentIsOffscreen()?.as_bool() {
            return Ok(false);
        }
        Ok(match action {
            Action::Open => invoke_button(button),
            Action::Menu => button
                .cast::<IUIAutomationElement3>()
                .and_then(|element| element.ShowContextMenu())
                .is_ok(),
        })
    })
    .unwrap_or(false)
}

// Explorer populates the regular notification area asynchronously. Never
// toggle the overflow window, even when a button fails to appear.
pub(super) unsafe fn invoke_tray_button(
    apps: &BTreeMap<String, Entry>,
    id: &str,
    action: Action,
) -> bool {
    for delay in [0, 16, 32, 64, 100] {
        sleep(Duration::from_millis(delay));
        if invoke_icon(apps, id, action) {
            // Give Explorer a chance to deliver the callback before re-hiding.
            sleep(Duration::from_millis(32));
            return true;
        }
    }
    false
}

unsafe fn open_sync_folder() -> bool {
    let Ok(path) = SHGetKnownFolderPath(&FOLDERID_OneDrive, KF_FLAG_DEFAULT, None) else {
        return false;
    };
    let folder = path.to_string();
    CoTaskMemFree(Some(path.0.cast()));
    folder.is_ok_and(|s| Path::new(&s).is_dir() && open::that(s).is_ok())
}

// Always let Explorer deliver the app's own click first, including hidden pins.
fn open_app(
    id: &str,
    visible_icon: impl FnOnce() -> bool,
    restore: impl FnOnce() -> bool,
    tray: impl FnOnce() -> bool,
    sync_folder: impl FnOnce() -> bool,
) -> bool {
    visible_icon()
        || tray()
        || (!matches!(id, "notion.exe" | "onedrive.exe") && restore())
        || (id == "onedrive.exe" && sync_folder())
}

pub(super) fn activate(app: &AppHandle, id: &str, menu: bool) -> Result<(), AppError> {
    let apps = entries()?;
    let entry = apps
        .get(id)
        .ok_or_else(|| AppError::NotFound("应用未运行".into()))?;
    if menu {
        let watch =
            crate::windows_api::taskbar::island::menu::prepare_tray_menu(entry.pids.clone());
        app.run_on_main_thread(watch)?;
    }
    unsafe {
        let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        // Right-click must never restore the main window or run a left-click fallback.
        let opened = if menu {
            com && (invoke_icon(&apps, id, Action::Menu)
                || takeover::invoke_tray(app, id, || invoke_tray_button(&apps, id, Action::Menu)))
        } else {
            open_app(
                id,
                || com && invoke_icon(&apps, id, Action::Open),
                || restore_window(entry),
                || {
                    com && takeover::invoke_tray(app, id, || {
                        invoke_tray_button(&apps, id, Action::Open)
                    })
                },
                || open_sync_folder(),
            )
        };
        if com {
            CoUninitialize();
        }
        if opened {
            return Ok(());
        }
    }
    Err(AppError::Other(
        if menu {
            "无法调出该应用的托盘菜单"
        } else {
            "未找到可用的应用窗口或托盘入口"
        }
        .into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notion_only_uses_the_tray_even_if_unavailable() {
        let unexpected = || -> bool { panic!("unexpected activation path") };
        assert!(open_app(
            "notion.exe",
            || true,
            unexpected,
            unexpected,
            unexpected
        ));
        for delivered in [true, false] {
            assert_eq!(
                open_app("notion.exe", || false, unexpected, || delivered, unexpected),
                delivered
            );
        }
    }

    #[test]
    fn native_click_precedes_visible_window_and_folder_fallbacks() {
        let unexpected = || -> bool { panic!("unexpected activation path") };
        assert!(open_app(
            "other.exe",
            || true,
            unexpected,
            unexpected,
            unexpected
        ));
        assert!(open_app(
            "other.exe",
            || false,
            unexpected,
            || true,
            unexpected
        ));
        assert!(open_app(
            "other.exe",
            || false,
            || true,
            || false,
            unexpected
        ));
        assert!(!open_app(
            "other.exe",
            || false,
            || false,
            || false,
            unexpected
        ));
        assert!(open_app(
            "onedrive.exe",
            || false,
            unexpected,
            || false,
            || true
        ));
    }
    #[test]
    fn hidden_main_window_is_not_a_restore_candidate() {
        unsafe {
            let hwnd = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("Test app"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                400,
                300,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let mut search = WindowSearch {
                pids: &[std::process::id()],
                visible: None,
                list: vec![],
            };
            let _ = find_window(hwnd, LPARAM(&mut search as *mut _ as isize));
            DestroyWindow(hwnd).unwrap();
            assert!(search.visible.is_none());
        }
    }
    #[test]
    #[ignore = "interactive desktop: checks the visible Weixin icon, menu and activation without pinning"]
    fn live_weixin_visible_icon() {
        let id = "weixin.exe";
        let apps = entries().unwrap();
        let entry = apps.get(id).expect("Weixin must be running");
        let icon = list(&[id.into()])
            .unwrap()
            .into_iter()
            .find(|app| app.id == id)
            .unwrap()
            .icon;
        let bytes = STANDARD.decode(icon.split_once(',').unwrap().1).unwrap();
        let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
        println!("Weixin icon width: {width}");
        assert!(width >= 48);
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            let mut center = None;
            visit_buttons(false, |button, name| {
                if unique_id(&apps, name).as_deref() == Some(id)
                    && !button.CurrentIsOffscreen()?.as_bool()
                {
                    let r = button.CurrentBoundingRectangle()?;
                    center = Some(windows::Win32::Foundation::POINT {
                        x: (r.left + r.right) / 2,
                        y: (r.top + r.bottom) / 2,
                    });
                    return Ok(true);
                }
                Ok(false)
            })
            .unwrap();
            assert_eq!(
                pressed_icon(center.expect("Weixin must be visible")).as_deref(),
                Some(id)
            );
            for action in [Action::Menu, Action::Open] {
                assert!(invoke_icon(&apps, id, action));
                let mut activated = false;
                for _ in 0..25 {
                    sleep(Duration::from_millis(100));
                    let hwnd = GetForegroundWindow();
                    let mut pid = 0;
                    let thread = GetWindowThreadProcessId(hwnd, Some(&mut pid));
                    if !entry.pids.contains(&pid) || !IsWindowVisible(hwnd).as_bool() {
                        continue;
                    }
                    let mut info = GUITHREADINFO {
                        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                        ..Default::default()
                    };
                    let menu = GetGUIThreadInfo(thread, &mut info).is_ok()
                        && !info.hwndMenuOwner.is_invalid();
                    if action == Action::Open
                        && (menu || IsIconic(hwnd).as_bool() || !IsWindowEnabled(hwnd).as_bool())
                    {
                        continue;
                    }
                    assert_ne!(
                        SendMessageTimeoutW(
                            hwnd,
                            WM_NULL,
                            None,
                            None,
                            SMTO_ABORTIFHUNG | SMTO_BLOCK,
                            1000,
                            None
                        )
                        .0,
                        0
                    );
                    if action == Action::Menu && menu {
                        let _ = PostMessageW(info.hwndMenuOwner, WM_CANCELMODE, None, None);
                    }
                    activated = true;
                    break;
                }
                assert!(
                    activated,
                    "Weixin did not respond, menu={}",
                    action == Action::Menu
                );
                sleep(Duration::from_millis(300));
            }
            CoUninitialize();
        }
    }

    #[test]
    #[ignore = "interactive desktop: requests pinned Notion and OneDrive menus without selecting items"]
    fn live_tray_context_menu() {
        let apps = entries().unwrap();
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            for id in ["notion.exe", "onedrive.exe"] {
                let entry = apps.get(id).expect("fixture application must be running");
                let before = GetForegroundWindow();
                let sent = takeover::test_invoke_hidden(id, || {
                    invoke_tray_button(&apps, id, Action::Menu)
                });
                sleep(Duration::from_millis(450));
                let foreground = GetForegroundWindow();
                let mut pid = 0;
                let thread = GetWindowThreadProcessId(foreground, Some(&mut pid));
                let mut info = GUITHREADINFO {
                    cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                    ..Default::default()
                };
                let native_menu =
                    GetGUIThreadInfo(thread, &mut info).is_ok() && !info.hwndMenuOwner.is_invalid();
                let mut class = [0u16; 128];
                let len = GetClassNameW(foreground, &mut class) as usize;
                println!(
                    "{id} sent={sent} foreground={} changed={} native_menu={native_menu} class={}",
                    entry.pids.contains(&pid),
                    before != foreground,
                    String::from_utf16_lossy(&class[..len])
                );
                if native_menu && entry.pids.contains(&pid) && before != foreground {
                    let _ = PostMessageW(info.hwndMenuOwner, WM_CANCELMODE, None, None);
                    sleep(Duration::from_millis(180));
                }
                assert!(sent, "{id} did not accept the tray menu request");
            }
            CoUninitialize();
        }
    }

    #[test]
    #[ignore = "interactive desktop: invokes the pinned Notion icon and checks its window"]
    fn live_notion_activation() {
        let apps = entries().unwrap();
        let notion = apps.get("notion.exe").expect("Notion must be running");
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            assert!(open_app(
                "notion.exe",
                || invoke_icon(&apps, "notion.exe", Action::Open),
                || panic!("must not show Notion directly"),
                || takeover::test_invoke_hidden("notion.exe", || {
                    invoke_tray_button(&apps, "notion.exe", Action::Open)
                }),
                || panic!("must not open a folder"),
            ));
            CoUninitialize();
            for _ in 0..30 {
                sleep(Duration::from_millis(100));
                let hwnd = GetForegroundWindow();
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if notion.pids.contains(&pid)
                    && IsWindowVisible(hwnd).as_bool()
                    && !IsIconic(hwnd).as_bool()
                    && IsWindowEnabled(hwnd).as_bool()
                    && GetWindowTextLengthW(hwnd) > 0
                {
                    assert_ne!(
                        SendMessageTimeoutW(
                            hwnd,
                            WM_NULL,
                            None,
                            None,
                            SMTO_ABORTIFHUNG | SMTO_BLOCK,
                            1000,
                            None
                        )
                        .0,
                        0,
                        "Notion did not process window messages"
                    );
                    return;
                }
            }
            panic!("Notion did not activate an enabled window");
        }
    }

    #[test]
    #[ignore = "interactive desktop: opens a pinned OneDrive flyout"]
    fn live_tray_activation() {
        let apps = entries().unwrap();
        let drive = apps.get("onedrive.exe").expect("OneDrive must be running");
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            let mut pid = 0;
            assert!(takeover::test_invoke_hidden("onedrive.exe", || {
                invoke_tray_button(&apps, "onedrive.exe", Action::Open)
            }));
            sleep(Duration::from_millis(600));
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
            assert!(drive.pids.contains(&pid), "OneDrive did not receive focus");
            println!("OneDrive foreground with tray icon hidden");
            CoUninitialize();
        }
    }
}
