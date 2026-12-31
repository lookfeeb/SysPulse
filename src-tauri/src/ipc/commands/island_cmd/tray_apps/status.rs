//! Read only while the apps panel is open. Never reveal an icon to inspect it.
//! Window titles and UIA names stay local to this scan.
use super::*;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM};

fn unread_count(label: &str) -> Option<u32> {
    let text = label.to_ascii_lowercase();
    for (index, c) in text.char_indices() {
        if !c.is_ascii_digit() {
            continue;
        }
        let before = &text[..index];
        if before.ends_with(|ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '.' | ',' | '-'))
        {
            continue;
        }
        let tail = &text[index..];
        let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
        let Ok(n) = tail[..digits].parse::<u32>() else {
            continue;
        };
        let plus = tail[digits..].starts_with('+');
        let suffix = tail[digits..].trim_start_matches('+').trim_start();
        let prefix = before.trim_end_matches([' ', ':', '：']);
        if n > 0
            && (["条未读", "条新消息", "封未读", "个未读", "未读"]
                .iter()
                .any(|s| suffix.starts_with(s))
                || suffix
                    .strip_prefix("unread")
                    .is_some_and(|rest| !rest.starts_with(|ch: char| ch.is_ascii_alphabetic()))
                || ((prefix.ends_with("未读") || prefix.ends_with("unread"))
                    && (suffix.is_empty() || suffix.starts_with([')', '）', ']']))))
        {
            return Some(if plus && n == 99 { 100 } else { n });
        }
    }
    None
}

fn syncing(label: &str) -> bool {
    label.lines().any(|line| {
        let text = line.trim().to_ascii_lowercase();
        text.starts_with("正在同步")
            || text.starts_with("同步中")
            || text.starts_with("syncing ")
            || text == "syncing"
            || text.contains(" - syncing ")
            || text.contains(" - 正在同步")
    })
}

struct Scan<'a> {
    apps: &'a BTreeMap<String, Entry>,
    states: BTreeMap<String, TrayState>,
}

// Hidden tray registrations often have no accessible shell button. Some
// applications still expose an explicit unread count in their main title.
unsafe extern "system" fn inspect_title(hwnd: HWND, data: LPARAM) -> BOOL {
    let scan = &mut *(data.0 as *mut Scan<'_>);
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == std::process::id() {
        return BOOL(1);
    }
    let Some(state) = scan.states.values_mut().find(|s| {
        scan.apps
            .get(&s.id)
            .is_some_and(|app| app.pids.contains(&pid))
    }) else {
        return BOOL(1);
    };
    state.foreground |= hwnd == GetForegroundWindow();
    if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 != 0
        || GetWindow(hwnd, GW_OWNER).is_ok()
    {
        return BOOL(1);
    }
    let mut buf = [0u16; 256];
    let n = GetWindowTextW(hwnd, &mut buf);
    if n > 0 {
        state.unread = state
            .unread
            .max(unread_count(&String::from_utf16_lossy(&buf[..n as usize])));
    }
    BOOL(1)
}

pub(in super::super) fn read(pins: &[String]) -> Result<Vec<TrayState>, AppError> {
    let apps = entries()?;
    let states = pins
        .iter()
        .filter_map(|id| {
            let entry = apps.get(id)?;
            Some((
                id.clone(),
                TrayState {
                    id: id.clone(),
                    snapshot: entry.app.icon.clone(),
                    foreground: false,
                    unread: None,
                    syncing: false,
                },
            ))
        })
        .collect();
    let mut scan = Scan {
        apps: &apps,
        states,
    };
    if scan.states.is_empty() {
        return Ok(Vec::new());
    }
    unsafe {
        let _ = EnumWindows(Some(inspect_title), LPARAM(&mut scan as *mut _ as isize));
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
            let _ = visit_buttons(true, |button, name| {
                if let Some(id) = unique_id(&apps, name) {
                    if let Some(state) = scan.states.get_mut(&id) {
                        if !button.CurrentIsOffscreen()?.as_bool() {
                            state.unread = unread_count(name).or(state.unread);
                            state.syncing = syncing(name);
                        }
                    }
                }
                Ok(false)
            });
            CoUninitialize();
        }
    }
    Ok(scan.states.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_require_explicit_labels() {
        for (label, count) in [
            ("微信（12 条未读消息）", 12),
            ("QQ: 105 unread messages", 105),
            ("Mail\nUnread: 3", 3),
            ("有 2 条新消息", 2),
            ("微信 (99+条未读)", 100),
        ] {
            assert_eq!(unread_count(label), Some(count), "{label}");
        }
        for label in [
            "Notion (42)",
            "0 未读",
            "1.25 unread",
            "2026-10-20",
            "1234567890123456789 unread",
            "同步 6 个文件",
            "v12 unreadable",
        ] {
            assert_eq!(unread_count(label), None, "{label}");
        }
        assert!(syncing("OneDrive\n正在同步 3 个文件"));
        assert!(syncing("OneDrive - Syncing 2 files"));
        assert!(!syncing("OneDrive - Not syncing"));
        assert!(!syncing("已同步"));
    }
}
