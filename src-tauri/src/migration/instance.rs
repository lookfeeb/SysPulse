//! Compatibility with tauri-plugin-single-instance 2.4.2. Its old Windows
//! client exits only when BOTH the mutex and the top-level target exist.
use anyhow::{ensure, Result};
use windows::{
    core::{Owned, HSTRING},
    Win32::{
        Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND},
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, UnregisterClassW,
            WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
        },
    },
};

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
unsafe extern "system" fn legacy_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    DefWindowProcW(hwnd, msg, w, l)
}

pub(crate) struct LegacyGuard {
    hwnd: HWND,
    class: HSTRING,
    _mutex: Owned<HANDLE>,
}

impl LegacyGuard {
    pub(super) fn acquire(id: &str) -> Result<Self> {
        let class = HSTRING::from(format!("{id}-sic"));
        let title = HSTRING::from(format!("{id}-siw"));
        let name = HSTRING::from(format!("{id}-sim"));
        // Never parse or forward arbitrary old WM_COPYDATA command lines.
        unsafe {
            let instance = GetModuleHandleW(None)?.into();
            let wc = WNDCLASSW {
                hInstance: instance,
                lpszClassName: windows::core::PCWSTR(class.as_ptr()),
                lpfnWndProc: Some(legacy_proc),
                ..Default::default()
            };
            ensure!(RegisterClassW(&wc) != 0, "无法注册兼容窗口");
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                &class,
                &title,
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                instance,
                None,
            )?;
            // Publish the window first so a simultaneous old launch either owns
            // the mutex itself (we stop) or can always find our window.
            let mutex = CreateMutexW(None, false, &name)?;
            let exists = GetLastError() == ERROR_ALREADY_EXISTS;
            let guard = Self {
                hwnd,
                class,
                _mutex: Owned::new(mutex),
            };
            ensure!(!exists, "请先完全退出旧版 SysPulse，再启动 Sysora");
            Ok(guard)
        }
    }
}

impl Drop for LegacyGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            if let Ok(module) = GetModuleHandleW(None) {
                let _ = UnregisterClassW(&self.class, module);
            }
        }
    }
}

#[test]
fn bridge_uses_both_legacy_objects_and_releases_them() {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    let id = uuid::Uuid::new_v4().to_string();
    let class = HSTRING::from(format!("{id}-sic"));
    let title = HSTRING::from(format!("{id}-siw"));
    let guard = LegacyGuard::acquire(&id).unwrap();
    unsafe {
        assert_eq!(FindWindowW(&class, &title).unwrap(), guard.hwnd);
        let _second =
            Owned::new(CreateMutexW(None, false, &HSTRING::from(format!("{id}-sim"))).unwrap());
        assert_eq!(GetLastError(), ERROR_ALREADY_EXISTS);
    }
    drop(guard);
    assert!(unsafe { FindWindowW(&class, &title) }.is_err());
    let _guard = LegacyGuard::acquire(&id).unwrap();
}
