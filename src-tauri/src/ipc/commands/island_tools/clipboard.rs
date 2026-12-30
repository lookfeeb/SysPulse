//! Session-only clipboard history. Never return raw pixels or full clipboard
//! payloads over IPC. Ignore opt-out markers before requesting delayed formats.
use super::{ClipboardEntry, ClipboardPage};
use crate::error::{AppError, Result};
use parking_lot::Mutex;
use windows::{
    core::w,
    Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
        System::{DataExchange::*, Memory::*},
    },
};

const TEXT: u32 = 13;
const DIB: u32 = 8;
const MIB: usize = 1024 * 1024;
struct Item {
    info: ClipboardEntry,
    format: u32,
    data: Vec<u8>,
}
#[derive(Default)]
struct History {
    items: Vec<Item>,
    paused: bool,
    sequence: Option<u32>,
    next: u64,
}
static HISTORY: Mutex<History> = Mutex::new(History {
    items: Vec::new(),
    paused: false,
    sequence: None,
    next: 0,
});

pub(super) fn reset() {
    let mut h = HISTORY.lock();
    h.items.clear();
    h.paused = false;
    h.sequence = None;
}

fn describe(format: u32, data: &mut Vec<u8>) -> Option<(String, u32, u32)> {
    if format == TEXT {
        let mut units = Vec::new();
        for pair in data.chunks_exact(2) {
            let unit = u16::from_le_bytes([pair[0], pair[1]]);
            if unit == 0 {
                data.truncate(2 * (units.len() + 1));
                let text = String::from_utf16(&units).ok()?;
                if text.trim().is_empty() {
                    return None;
                }
                return Some((
                    text.chars()
                        .take(80)
                        .map(|c| if c.is_control() { ' ' } else { c })
                        .collect(),
                    0,
                    0,
                ));
            }
            units.push(unit);
        }
        return None;
    }
    if format != DIB || data.len() < 40 {
        return None;
    }
    let num = |at| i32::from_le_bytes(data[at..at + 4].try_into().unwrap());
    let header = num(0);
    let width = num(4);
    let height = num(8).unsigned_abs();
    let depth = u16::from_le_bytes([data[14], data[15]]);
    if !matches!(header, 40 | 108 | 124)
        || width <= 0
        || height == 0
        || width > 32768
        || height > 32768
        || data[12..14] != [1, 0]
        || !matches!(depth, 24 | 32)
        || num(16) != 0
    {
        return None;
    }
    let stride = (width as usize * depth as usize).div_ceil(32) * 4;
    if header as u64 + stride as u64 * height as u64 > data.len() as u64 {
        return None;
    }
    Some((format!("图片 · {width} × {height}"), width as u32, height))
}

impl History {
    fn add(&mut self, format: u32, mut data: Vec<u8>) {
        let Some((preview, width, height)) = describe(format, &mut data) else {
            return;
        };
        self.items.retain(|i| i.format != format || i.data != data);
        self.next += 1;
        let info = ClipboardEntry {
            id: self.next,
            kind: if format == TEXT { "text" } else { "image" }.into(),
            preview,
            width,
            height,
            at: chrono::Utc::now().timestamp_millis(),
        };
        self.items.insert(0, Item { info, format, data });
        while self.items.len() > 20
            || self.items.iter().map(|i| i.data.capacity()).sum::<usize>() > 32 * MIB
        {
            self.items.pop();
        }
    }
    fn poll(&mut self) -> Result<()> {
        let seq = unsafe { GetClipboardSequenceNumber() };
        if self.paused || seq == 0 || self.sequence == Some(seq) {
            return Ok(());
        }
        if self.sequence.is_some() {
            let _open = Open::new(HWND::default())?;
            if let Some((fmt, data)) = unsafe { read() } {
                self.add(fmt, data)
            }
            self.sequence = Some(unsafe { GetClipboardSequenceNumber() });
        } else {
            self.sequence = Some(seq)
        }
        Ok(())
    }
}

struct Open;
impl Open {
    fn new(hwnd: HWND) -> Result<Self> {
        unsafe {
            OpenClipboard(hwnd)?;
        }
        Ok(Self)
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

unsafe fn read() -> Option<(u32, Vec<u8>)> {
    for marker in [
        w!("ExcludeClipboardContentFromMonitorProcessing"),
        w!("CanIncludeInClipboardHistory"),
        w!("CanUploadToCloudClipboard"),
        w!("Clipboard Viewer Ignore"),
        w!("KeePassClipboardOwnerIgnore"),
        w!("DisableClipboardHistory"),
        w!("Clipboard Monitor Ignore"),
    ] {
        let fmt = RegisterClipboardFormatW(marker);
        // Conservatively skip even if the marker's data is missing or malformed.
        if fmt == 0 || IsClipboardFormatAvailable(fmt).is_ok() {
            return None;
        }
    }
    let (fmt, limit) = if IsClipboardFormatAvailable(TEXT).is_ok() {
        (TEXT, 65536)
    } else if IsClipboardFormatAvailable(DIB).is_ok() {
        (DIB, 8 * MIB)
    } else {
        return None;
    };
    let mem = HGLOBAL(GetClipboardData(fmt).ok()?.0);
    let size = GlobalSize(mem);
    if size == 0 || size > limit {
        return None;
    }
    let ptr = GlobalLock(mem);
    if ptr.is_null() {
        return None;
    }
    let data = std::slice::from_raw_parts(ptr.cast(), size).to_vec();
    let _ = GlobalUnlock(mem);
    Some((fmt, data))
}

unsafe fn write(hwnd: HWND, item: &Item) -> Result<u32> {
    let _open = Open::new(hwnd)?;
    let mem = GlobalAlloc(GMEM_MOVEABLE, item.data.len())?;
    let ptr = GlobalLock(mem);
    if ptr.is_null() {
        let _ = GlobalFree(mem);
        return Err(AppError::Other("复制失败".into()));
    }
    std::ptr::copy_nonoverlapping(item.data.as_ptr(), ptr.cast(), item.data.len());
    let _ = GlobalUnlock(mem);
    if let Err(e) = EmptyClipboard().and_then(|_| SetClipboardData(item.format, HANDLE(mem.0))) {
        let _ = GlobalFree(mem);
        return Err(e.into());
    }
    Ok(GetClipboardSequenceNumber())
}

pub(super) fn run(
    app: &tauri::AppHandle,
    action: &str,
    id: Option<u64>,
    handle: isize,
) -> Result<ClipboardPage> {
    let mut h = HISTORY.lock();
    if !super::desktop(app)?.clipboard_history {
        return Err(AppError::Invalid("剪贴板历史未开启".into()));
    }
    match action {
        "poll" | "list" => h.poll()?,
        "pause" => h.paused = true,
        "resume" => {
            h.paused = false;
            h.sequence = Some(unsafe { GetClipboardSequenceNumber() });
        }
        "clear" => {
            h.items.clear();
            h.sequence = Some(unsafe { GetClipboardSequenceNumber() });
        }
        "delete" => h.items.retain(|i| Some(i.info.id) != id),
        "copy" if handle != 0 => {
            let item = h
                .items
                .iter()
                .find(|i| Some(i.info.id) == id)
                .ok_or_else(|| AppError::NotFound("记录不存在".into()))?;
            h.sequence = Some(unsafe { write(HWND(handle as *mut _), item)? });
        }
        _ => return Err(AppError::Invalid("无效剪贴板操作".into())),
    }
    Ok(ClipboardPage {
        paused: h.paused,
        items: if action == "poll" {
            vec![]
        } else {
            h.items.iter().map(|i| i.info.clone()).collect()
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn encoded(text: &str) -> Vec<u8> {
        text.encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect()
    }
    #[test]
    fn validates_text_and_limits_history() {
        let mut h = History::default();
        h.add(TEXT, vec![65, 0]);
        h.add(TEXT, encoded("  "));
        assert!(h.items.is_empty());
        for n in 0..22 {
            h.add(TEXT, encoded(&format!("中文{n}")));
        }
        h.add(TEXT, encoded("中文9"));
        assert_eq!(h.items.len(), 20);
        assert_eq!(h.items[0].info.preview, "中文9");
        assert_eq!(h.items[1].info.preview, "中文21");
    }
    #[test]
    fn checks_pixels_before_preserving_image() {
        let mut dib = vec![0; 44];
        dib[0] = 40;
        dib[4] = 1;
        dib[8] = 1;
        dib[12] = 1;
        dib[14] = 32;
        assert_eq!(describe(DIB, &mut dib).unwrap().1, 1);
        dib[4] = 2;
        assert!(describe(DIB, &mut dib).is_none());
        dib[4] = 1;
        dib[16] = 5;
        assert!(describe(DIB, &mut dib).is_none());
    }
}
