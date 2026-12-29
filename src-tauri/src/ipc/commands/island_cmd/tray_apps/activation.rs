use super::*;
use std::{thread::sleep, time::Duration};
use windows::core::Interface;
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::{
    Foundation::{BOOL, HWND, LPARAM, RECT},
    UI::Shell::{FOLDERID_OneDrive, SHGetKnownFolderPath, KF_FLAG_DEFAULT},
};

struct WindowSearch<'a> {
    pids: &'a [u32],
    visible: Option<HWND>,
    hidden: Option<HWND>,
    ambiguous: bool,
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
    if IsWindowVisible(hwnd).as_bool() {
        search.visible = Some(hwnd);
        return BOOL(0);
    }
    // Electron hides its main window on close. Never expose a message host,
    // splash screen, owned dialog or one of several ambiguous hidden windows.
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
    let mut rect = RECT::default();
    let mut class = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut class) as usize;
    let electron = class[..len]
        .iter()
        .copied()
        .eq("Chrome_WidgetWin_1".encode_utf16());
    if (style & WS_SYSMENU.0 != 0 || electron)
        && style & (WS_THICKFRAME | WS_MINIMIZEBOX).0 != 0
        && style & (WS_CHILD | WS_POPUP).0 == 0
        && GetWindow(hwnd, GW_OWNER).is_err()
        && GetWindowRect(hwnd, &mut rect).is_ok()
        && rect.right - rect.left >= 200
        && rect.bottom - rect.top >= 100
    {
        search.ambiguous |= search.hidden.replace(hwnd).is_some();
    }
    BOOL(1)
}

unsafe fn restore_window(entry: &Entry) -> bool {
    let mut search = WindowSearch {
        pids: &entry.pids,
        visible: None,
        hidden: None,
        ambiguous: false,
    };
    let _ = EnumWindows(Some(find_window), LPARAM(&mut search as *mut _ as isize));
    let Some(hwnd) = search
        .visible
        .or(search.hidden.filter(|_| !search.ambiguous))
    else {
        return false;
    };
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if !entry.pids.contains(&pid) {
        return false;
    }
    let iconic = IsIconic(hwnd).as_bool();
    let hidden = !IsWindowVisible(hwnd).as_bool();
    if hidden || iconic {
        let _ = ShowWindowAsync(hwnd, if iconic { SW_RESTORE } else { SW_SHOW });
        for _ in 0..15 {
            if IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() {
                break;
            }
            sleep(Duration::from_millis(12));
        }
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return false;
        }
    }
    // A successful restore is still useful when Windows denies a focus steal.
    SetForegroundWindow(hwnd).as_bool() || GetForegroundWindow() == hwnd || hidden || iconic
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

pub(super) fn activate(app: &AppHandle, id: &str, menu: bool) -> Result<(), AppError> {
    let apps = entries()?;
    let entry = apps
        .get(id)
        .ok_or_else(|| AppError::NotFound("应用未运行".into()))?;
    if menu {
        let pids = entry.pids.clone();
        app.run_on_main_thread(move || crate::windows_api::taskbar::island::menu::watch(pids))?;
    }
    unsafe {
        let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        // Right-click must never restore the main window or run a left-click fallback.
        let opened = if menu {
            com && (invoke_icon(&apps, id, Action::Menu)
                || takeover::invoke_tray(app, id, || invoke_tray_button(&apps, id, Action::Menu)))
        } else {
            (com && invoke_icon(&apps, id, Action::Open))
                || (id != "onedrive.exe" && restore_window(entry))
                || (com
                    && takeover::invoke_tray(app, id, || {
                        invoke_tray_button(&apps, id, Action::Open)
                    }))
                || (id == "onedrive.exe" && open_sync_folder())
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
    #[ignore = "interactive desktop: opens a pinned Notion window and OneDrive flyout"]
    fn live_tray_activation() {
        let apps = entries().unwrap();
        let notion = apps.get("notion.exe").expect("Notion must be running");
        let drive = apps.get("onedrive.exe").expect("OneDrive must be running");
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            assert!(restore_window(notion), "Notion did not restore");
            sleep(Duration::from_millis(250));
            let mut pid = 0;
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
            println!("Notion foreground: {}", notion.pids.contains(&pid));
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
