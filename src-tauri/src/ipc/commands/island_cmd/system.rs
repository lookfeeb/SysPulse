//! Explorer operation windows, Windows presentation state and removable disks.
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::sync::OnceLock;
use std::{
    os::windows::process::CommandExt,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{BOOL, HWND, LPARAM},
    Storage::FileSystem::GetLogicalDrives,
    System::Com::*,
    UI::{Accessibility::*, Shell::*, WindowsAndMessaging::*},
};
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

fn percent(title: &str) -> Option<u8> {
    let (left, _) = title.split_once('%')?;
    let s = left
        .trim_end()
        .rsplit(|c: char| !c.is_ascii_digit())
        .next()?;
    if left.trim_end().strip_suffix(s)?.ends_with(['.', ',']) {
        return None;
    }
    s.parse().ok().filter(|n: &u8| *n <= 100)
}
unsafe extern "system" fn find(hwnd: HWND, data: LPARAM) -> BOOL {
    let out = &mut *(data.0 as *mut Vec<(isize, Option<u8>)>);
    let mut class = [0; 64];
    let n = GetClassNameW(hwnd, &mut class);
    if n > 0
        && IsWindowVisible(hwnd).as_bool()
        && String::from_utf16_lossy(&class[..n as usize]) == "OperationStatusWindow"
    {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let mut shell = 0;
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut shell));
        if pid != shell || pid == 0 {
            return BOOL(1);
        }
        let mut text = [0; 128];
        let n = GetWindowTextW(hwnd, &mut text);
        out.push((
            hwnd.0 as isize,
            percent(&String::from_utf16_lossy(&text[..n.max(0) as usize])),
        ));
    }
    BOOL((out.len() < 12) as i32)
}
// Only allow numeric transfer units and duration text. Do not return paths or filenames.
fn field(label: &str) -> Option<String> {
    let (key, value) = label.split_once([':', '：'])?;
    let key = match key.trim().to_ascii_lowercase().as_str() {
        "speed" | "速度" => "速度",
        "time remaining" | "剩余时间" => "剩余时间",
        "total size" | "总大小" => "总大小",
        "copied" | "已复制" => "已复制",
        _ => return None,
    };
    let v = value.trim();
    if v.len() > 64 || !v.contains(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let mut rest = v.to_lowercase();
    for token in [
        "about",
        "remaining",
        "seconds",
        "second",
        "minutes",
        "minute",
        "hours",
        "hour",
        "bytes",
        "byte",
        "kb",
        "mb",
        "gb",
        "tb",
        "/s",
        "大约",
        "约",
        "小时",
        "分钟",
        "/秒",
        "秒",
        "字节",
    ] {
        rest = rest.replace(token, "");
    }
    if rest
        .chars()
        .all(|c| c.is_ascii_digit() || " ,.，:".contains(c))
    {
        Some(format!("{key} {v}"))
    } else {
        None
    }
}
fn range_percent(min: f64, max: f64, value: f64) -> Option<u8> {
    if !min.is_finite() || !max.is_finite() || max <= min || !(min..=max).contains(&value) {
        return None;
    }
    Some(((value - min) / (max - min) * 100.).floor() as u8)
}
unsafe fn fields(
    u: &IUIAutomation,
    h: isize,
) -> windows::core::Result<(Vec<String>, Vec<Option<u8>>)> {
    let root = u.ElementFromHandle(HWND(h as _))?;
    let nodes = root.FindAll(TreeScope_Descendants, &u.CreateTrueCondition()?)?;
    let mut values = vec![];
    let mut bars = vec![];
    for index in 0..nodes.Length()?.min(96) {
        let node = nodes.GetElement(index)?;
        let Ok(kind) = node.CurrentControlType() else {
            continue;
        };
        if kind == UIA_ProgressBarControlTypeId {
            let progress = node
                .GetCurrentPatternAs::<IUIAutomationRangeValuePattern>(UIA_RangeValuePatternId)
                .ok()
                .and_then(|b| {
                    range_percent(
                        b.CurrentMinimum().ok()?,
                        b.CurrentMaximum().ok()?,
                        b.CurrentValue().ok()?,
                    )
                });
            bars.push(progress);
        } else if kind == UIA_TextControlTypeId {
            if let Some(label) = node
                .CurrentName()
                .ok()
                .and_then(|name| field(&name.to_string()))
            {
                values.push(label);
            }
        }
    }
    if values.iter().filter(|v| v.starts_with("速度")).count() > 1 {
        values.clear();
    }
    Ok((values, bars))
}
fn operations() -> Value {
    static CACHE: OnceLock<Mutex<Option<(Instant, Value)>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(Default::default).lock();
    if let Some((_, v)) = cache
        .as_ref()
        .filter(|(at, _)| at.elapsed() < Duration::from_millis(800))
    {
        return v.clone();
    }
    let v = scan_operations();
    *cache = Some((Instant::now(), v.clone()));
    v
}
fn scan_operations() -> Value {
    let mut out: Vec<(isize, Option<u8>)> = vec![];
    unsafe {
        let _ = EnumWindows(Some(find), LPARAM(&mut out as *mut _ as isize));
        if out.is_empty() {
            return json!([]);
        }
        let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let u: Option<IUIAutomation> = if com {
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()
        } else {
            None
        };
        let rows = out
            .into_iter()
            .flat_map(|(h, p)| {
                let (extra, bars) = u
                    .as_ref()
                    .and_then(|ui| fields(ui, h).ok())
                    .unwrap_or_default();
                if bars.len() > 1 {
                    // Several operations can share a dialog. Never assign
                    // aggregate text (speed, ETA or size) to a single row.
                    return bars.into_iter().enumerate().map(|(index,value)|
                       json!({"id":format!("{h}-{index}"),"percent":value,"extra":[]})
                    ).collect::<Vec<_>>();
                }
                vec![json!({"id":h,"percent":p.or(bars.first().copied().flatten()),"extra":extra})]
            })
            .collect();
        drop(u);
        if com {
            CoUninitialize();
        }
        Value::Array(rows)
    }
}
#[derive(Clone, serde::Deserialize, serde::Serialize)]
struct Disk {
    #[serde(skip_serializing)]
    instance: String,
    #[serde(default)]
    key: String,
    name: String,
    volumes: Vec<Volume>,
}
#[derive(Clone, serde::Deserialize, serde::Serialize)]
struct Volume {
    letter: String,
    size: Option<u64>,
    free: Option<u64>,
}
fn disks() -> Option<Vec<Disk>> {
    let ps = std::path::PathBuf::from(std::env::var_os("SystemRoot")?)
        .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let mut proc = std::process::Command::new(ps)
        .creation_flags(0x08000000)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("usb.ps1"),
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let pipe = proc.stdout.take()?;
    let reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut buf = vec![];
        pipe.take(262144).read_to_end(&mut buf).ok()?;
        Some(buf)
    });
    let start = Instant::now();
    loop {
        if let Ok(Some(status)) = proc.try_wait() {
            if !status.success() {
                return None;
            }
            break;
        }
        if start.elapsed() > Duration::from_secs(12) {
            let _ = proc.kill();
            let _ = proc.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut rows: Vec<Disk> = serde_json::from_slice(&reader.join().ok()??).ok()?;
    for row in &mut rows {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        row.instance.hash(&mut hash);
        row.key = format!("{:x}", hash.finish());
    }
    Some(rows)
}
#[derive(Default)]
struct Inventory {
    snapshot: Option<(u32, Instant, Value)>,
    busy: bool,
}

// Keep PowerShell off the notification-state and progress query path.
// One in-flight scan is shared by all monitors, including when the drive mask changes.
fn usb() -> (Value, bool) {
    static CACHE: OnceLock<Mutex<Inventory>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let mut state = cache.lock();
    let mask = unsafe { GetLogicalDrives() };
    if mask == 0 {
        return (Value::Null, false);
    }
    if let Some((last, at, rows)) = &state.snapshot {
        if mask == *last
            && at.elapsed() < Duration::from_secs(if rows.is_null() { 30 } else { 120 })
        {
            return (rows.clone(), false);
        }
    }
    if !state.busy {
        state.busy = true;
        if std::thread::Builder::new()
            .name("island-usb".into())
            .spawn(move || {
                let result = json!(disks());
                let mut state = cache.lock();
                state.snapshot = Some((mask, Instant::now(), result));
                state.busy = false;
            })
            .is_err()
        {
            state.busy = false;
            return (Value::Null, false);
        }
    }
    (
        state
            .snapshot
            .as_ref()
            .map_or(Value::Null, |(_, _, rows)| rows.clone()),
        true,
    )
}
#[link(name = "cfgmgr32")]
extern "system" {
    fn CM_Locate_DevNodeW(dev: *mut u32, id: *const u16, flags: u32) -> u32;
    fn CM_Request_Device_EjectW(
        dev: u32,
        veto: *mut u32,
        name: *mut u16,
        len: u32,
        flags: u32,
    ) -> u32;
}
pub(super) fn action(key: String, letter: String) -> Result<(), String> {
    let disk = disks()
        .and_then(|items| items.into_iter().find(|d| d.key == key))
        .ok_or("设备已移除或无法读取")?;
    if !letter.is_empty() {
        if letter.len() != 1
            || !letter.as_bytes()[0].is_ascii_uppercase()
            || !disk.volumes.iter().any(|v| v.letter == letter)
        {
            return Err("盘符已变更".into());
        }
        let exe =
            std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("无法定位系统目录")?)
                .join("explorer.exe");
        std::process::Command::new(exe)
            .arg(format!("{letter}:\\"))
            .spawn()
            .map_err(|_| "无法打开目录")?;
        return Ok(());
    }
    let instance = disk.instance.encode_utf16().chain([0]).collect::<Vec<_>>();
    let (mut dev, mut veto) = (0, 0);
    let mut name = [0; 512];
    unsafe {
        if CM_Locate_DevNodeW(&mut dev, instance.as_ptr(), 0) != 0 {
            return Err("设备已移除".into());
        }
        if CM_Request_Device_EjectW(dev, &mut veto, name.as_mut_ptr(), 512, 0) != 0 {
            return Err(match veto {
                3..=6 => "设备正被占用，请关闭文件后重试",
                _ => "系统拒绝弹出，请检查占用或权限",
            }
            .into());
        }
    }
    Ok(())
}
pub(super) fn read(copy: bool, storage: bool, smart: bool) -> Value {
    let quiet = smart
        && unsafe {
            matches!(
                SHQueryUserNotificationState(),
                Ok(QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE | QUNS_BUSY)
            )
        };
    let color = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\DWM")
        .and_then(|r| r.get_value::<u32, _>("ColorizationColor"))
        .ok()
        .map(|v| format!("#{:06x}", v & 0xffffff));
    let (usb, pending) = if storage { usb() } else { (Value::Null, false) };
    json!({"quiet":quiet,"color":color,"operations":if copy{operations()}else{Value::Null},"usb":usb,"pending":pending})
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_numeric_fields() {
        assert_eq!(range_percent(10., 110., 109.99), Some(99));
        assert_eq!(range_percent(0., 0., 0.), None);
        assert_eq!(range_percent(0., 100., f64::NAN), None);
        assert_eq!(percent("已完成 48%"), Some(48));
        assert_eq!(percent("192%"), None);
        assert_eq!(percent("2.5%"), None);
        assert!(field("速度: 43.6 MB/s").is_some());
        assert!(field("速度： 43.6 MB/秒").is_some());
        assert!(field("名称: private.txt").is_none());
        assert!(field("Speed: 23 private").is_none());
    }
    #[test]
    #[ignore = "read-only Windows probe"]
    fn live_system() {
        let start = Instant::now();
        let mut v = read(true, true, true);
        println!("first read {:?}", start.elapsed());
        while v["pending"] == true && start.elapsed() < Duration::from_secs(16) {
            std::thread::sleep(Duration::from_millis(200));
            v = read(true, true, true);
        }
        println!(
            "accent={} operations={} usb_available={}",
            v["color"].is_string(),
            v["operations"].as_array().unwrap().len(),
            v["usb"].is_array()
        );
        assert!(v["usb"].is_array());
    }
}
