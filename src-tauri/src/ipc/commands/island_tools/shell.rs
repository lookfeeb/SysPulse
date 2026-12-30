use crate::error::Result;
use std::path::Path;
use windows::{
    core::HSTRING,
    Win32::{
        Foundation::HWND,
        System::{
            Com::{CoTaskMemFree, IDataObject},
            Ole::{OleInitialize, OleUninitialize, DROPEFFECT_COPY},
        },
        UI::Shell::{
            BHID_DataObject, Common::ITEMIDLIST, SHCreateShellItemArrayFromIDLists, SHDoDragDrop,
            SHParseDisplayName,
        },
    },
};

fn plain_drive(target: &str) -> bool {
    let b = target.as_bytes();
    b.len() >= 3
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && b[2] == b'\\'
        && !target[2..].contains([':', '"', '*', '?', '<', '>', '|', '/'])
        && !target.chars().any(char::is_control)
}

struct Item(*mut ITEMIDLIST);
impl Drop for Item {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0.cast())) }
    }
}

pub(super) fn available(path: &str) -> bool {
    plain_drive(path) && Path::new(path).exists()
}

// Run on the overlay's STA. Shell supplies the standard IDataObject and drag source.
pub(super) fn drag(hwnd: isize, paths: Vec<String>) -> Result<()> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { OleUninitialize() }
        }
    }
    unsafe {
        OleInitialize(None)?;
        let _apartment = Apartment;
        let mut items = Vec::new();
        for path in paths {
            let mut ptr = std::ptr::null_mut();
            SHParseDisplayName(&HSTRING::from(path), None, &mut ptr, 0, None)?;
            items.push(Item(ptr));
        }
        let ptrs: Vec<_> = items.iter().map(|i| i.0.cast_const()).collect();
        let array = SHCreateShellItemArrayFromIDLists(&ptrs)?;
        let data: IDataObject = array.BindToHandler(None, &BHID_DataObject)?;
        SHDoDragDrop(HWND(hwnd as *mut _), &data, None, DROPEFFECT_COPY)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_transfer_requires_a_local_drive_path() {
        assert!(plain_drive(r"C:\Program Files\report.txt"));
        assert!(!plain_drive(r"\\server\share"));
        assert!(!plain_drive(r"C:\test.txt:file.exe"));
        assert!(!plain_drive("https://example.org"));
    }
}
