//! Compose a live thumbnail inside this island only. No window pixels enter the WebView.
use parking_lot::Mutex;
use std::{collections::HashMap, sync::OnceLock};
use windows::Win32::{
    Foundation::{BOOL, HWND, RECT},
    Graphics::Dwm::*,
    UI::WindowsAndMessaging::{GetClientRect, IsWindow},
};
struct Thumbnail(isize);
impl Drop for Thumbnail {
    fn drop(&mut self) {
        unsafe {
            let _ = DwmUnregisterThumbnail(self.0);
        }
    }
}
fn previews() -> &'static Mutex<HashMap<isize, Vec<Thumbnail>>> {
    static MAP: OnceLock<Mutex<HashMap<isize, Vec<Thumbnail>>>> = OnceLock::new();
    MAP.get_or_init(Default::default)
}
pub(crate) fn prune() {
    previews()
        .lock()
        .retain(|dest, _| unsafe { IsWindow(HWND(*dest as _)).as_bool() });
}
pub(super) fn clear(dest: isize) {
    previews().lock().remove(&dest);
}

pub(super) fn show(dest: isize, source: isize, [left, top, right, bottom]: [i32; 4]) -> bool {
    unsafe {
        let window = HWND(dest as _);
        let mut area = RECT::default();
        if GetClientRect(window, &mut area).is_err()
            || left < 0
            || top < 0
            || right > area.right
            || bottom > area.bottom
            || right <= left
            || bottom <= top
        {
            return false;
        }
        let Ok(handle) = DwmRegisterThumbnail(window, HWND(source as _)) else {
            return false;
        };
        let thumbnail = Thumbnail(handle);
        let Ok(size) = DwmQueryThumbnailSourceSize(handle) else {
            return false;
        };
        if size.cx <= 0 || size.cy <= 0 {
            return false;
        }
        let scale =
            ((right - left) as f64 / size.cx as f64).min((bottom - top) as f64 / size.cy as f64);
        let dx = (right - left - (size.cx as f64 * scale).round() as i32) / 2;
        let dy = (bottom - top - (size.cy as f64 * scale).round() as i32) / 2;
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE,
            rcDestination: RECT {
                left: left + dx,
                top: top + dy,
                right: right - dx,
                bottom: bottom - dy,
            },
            fVisible: BOOL(1),
            ..Default::default()
        };
        if DwmUpdateThumbnailProperties(handle, &props).is_err() {
            return false;
        }
        previews().lock().entry(dest).or_default().push(thumbnail);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::{core::w, Win32::UI::WindowsAndMessaging::*};
    #[test]
    #[ignore = "requires an interactive desktop with DWM"]
    fn thumbnail_lifecycle() {
        unsafe {
            let create = || {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    w!("STATIC"),
                    w!("Sysora preview test"),
                    WS_POPUP | WS_VISIBLE,
                    -31000,
                    -31000,
                    260,
                    160,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap()
            };
            let source = create();
            let dest = create();
            let window = dest.0 as isize;
            assert!(!show(window, source.0 as isize, [-1, 0, 60, 40]));
            assert!(show(window, source.0 as isize, [8, 8, 130, 80]));
            assert!(show(window, source.0 as isize, [140, 8, 240, 80]));
            assert_eq!(previews().lock()[&window].len(), 2);
            clear(window);
            assert!(!previews().lock().contains_key(&window));
            DestroyWindow(dest).unwrap();
            DestroyWindow(source).unwrap();
        }
    }
}
