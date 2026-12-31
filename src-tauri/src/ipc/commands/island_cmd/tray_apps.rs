//! Explorer owns third-party icons. Read its snapshots for running processes
//! and restore their main windows or invoke a matching shell button. Never launch a registry path.
use super::*;
pub(super) mod activation;
mod app_icon;
pub(super) mod status;
pub(super) fn activate(app: &AppHandle, id: &str, menu: bool) -> Result<(), AppError> {
    activation::activate(app, id, menu)
}
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{collections::BTreeMap, path::Path};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        System::Com::*,
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
};
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

fn png(data: &[u8]) -> Option<String> {
    if data.len() < 24 || data.len() > 128 * 1024 || !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    for n in [16, 20] {
        if !(1..=512).contains(&u32::from_be_bytes(data[n..n + 4].try_into().ok()?)) {
            return None;
        }
    }
    Some(format!("data:image/png;base64,{}", STANDARD.encode(data)))
}

struct Entry {
    app: IslandApp,
    tips: Vec<String>,
    pids: Vec<u32>,
}

fn entries() -> Result<BTreeMap<String, Entry>, AppError> {
    let mut system = sysinfo::System::new();
    system.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        true,
        sysinfo::ProcessRefreshKind::nothing(),
    );
    let mut apps = BTreeMap::new();
    let Ok(root) =
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Control Panel\NotifyIconSettings")
    else {
        return Ok(apps);
    };
    for key in root.enum_keys().flatten() {
        let Ok(item) = root.open_subkey(key) else {
            continue;
        };
        let Ok(path) = item.get_value::<String, _>("ExecutablePath") else {
            continue;
        };
        let Some(file) = Path::new(&path).file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let id = file.to_lowercase();
        if !id.ends_with(".exe") || crate::is_self_exe(&id) {
            continue;
        }
        let pids: Vec<_> = system
            .processes()
            .iter()
            .filter(|(_, p)| p.name().to_string_lossy().eq_ignore_ascii_case(file))
            .map(|(pid, _)| pid.as_u32())
            .collect();
        if pids.is_empty() {
            continue;
        }
        let entry = apps.entry(id.clone()).or_insert_with(|| Entry {
            app: IslandApp {
                id,
                name: file[..file.len() - 4].into(),
                icon: String::new(),
            },
            tips: Vec::new(),
            pids,
        });
        if let Ok(tip) = item.get_value::<String, _>("InitialTooltip") {
            if !tip.trim().is_empty() {
                entry.tips.push(tip);
            }
        }
        if let Ok(raw) = item.get_raw_value("IconSnapshot") {
            if let Some(icon) = png(&raw.bytes) {
                entry.app.icon = icon;
            }
        }
    }
    Ok(apps)
}

pub(super) fn list(pins: &[String]) -> Result<Vec<IslandApp>, AppError> {
    let own = IslandApp {
        id: "sysora.exe".into(),
        name: "Sysora".into(),
        icon: png(include_bytes!("../../../../icons/128x128.png")).unwrap_or_default(),
    };
    let mut apps = entries()?;
    // Keep file access off the drag hit-test and background status paths.
    for id in pins {
        if let Some(entry) = apps.get_mut(id) {
            if let Some(icon) = app_icon::for_processes(id, &entry.pids) {
                entry.app.icon = icon;
            }
        }
    }
    Ok(std::iter::once(own)
        .chain(apps.into_values().map(|e| e.app))
        .collect())
}

fn first_line(text: &str) -> &str {
    text.lines()
        .map(|s| {
            s.trim_matches(|ch: char| {
                ch.is_whitespace() || matches!(ch, '\u{200b}'..='\u{200f}' | '\u{feff}')
            })
        })
        .find(|line| !line.is_empty())
        .unwrap_or("")
}

fn matches_button(entry: &Entry, name: &str) -> bool {
    let first = first_line(name);
    if first.is_empty() {
        return false;
    }
    if entry
        .tips
        .iter()
        .any(|tip| name.trim().eq_ignore_ascii_case(tip.trim()))
    {
        return true;
    }
    // UIA names often include account names, status, or unread counts. Match
    // a complete executable stem, never a partial word such as App in AppHelper.
    let stem = &entry.app.name;
    if first.eq_ignore_ascii_case(stem) {
        return true;
    }
    if stem.chars().count() >= 4
        && first
            .get(..stem.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(stem))
        && first[stem.len()..].starts_with([' ', '(', '（', ':', '：'])
    {
        return true;
    }
    let aliases: &[&str] = match entry.app.id.as_str() {
        "weixin.exe" | "wechat.exe" => &["微信", "WeChat"],
        "qq.exe" => &["QQ"],
        _ => &[],
    };
    aliases.iter().any(|name| {
        first
            .strip_prefix(name)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '(', '（', ':', '：']))
    })
}

// Check the taskbar on drop and on settings-page status requests. A missing
// match (dynamic tooltip, different Explorer version) is not proof of hiding.
pub(super) fn check_visible(status: &mut TakeoverStatus) {
    if status.folded.is_empty() {
        return;
    }
    let Ok(mut apps) = entries() else { return };
    apps.retain(|id, _| status.folded.contains(id));
    if apps.is_empty() {
        return;
    }
    let mut visible = std::collections::BTreeSet::new();
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }
        let _ = visit_buttons(false, |button, name| {
            if button.CurrentIsOffscreen()?.as_bool() {
                return Ok(false);
            }
            for (id, entry) in &apps {
                if matches_button(entry, name) {
                    visible.insert(id.as_str());
                }
            }
            Ok(false)
        });
        CoUninitialize();
    }
    if !visible.is_empty() {
        status.folded.retain(|id| !visible.contains(id.as_str()));
        status.hidden.retain(|id| !visible.contains(id.as_str()));
        let names = visible.into_iter().collect::<Vec<_>>().join("、");
        status.warnings.push(format!(
            "任务栏仍显示 {names}，可在任务栏设置中确认折叠状态"
        ));
    }
}

unsafe fn visit_buttons(
    include_overflow: bool,
    mut visit: impl FnMut(&IUIAutomationElement, &str) -> windows::core::Result<bool>,
) -> windows::core::Result<bool> {
    visit_shell_elements(include_overflow, |button| {
        if button
            .CurrentAutomationId()
            .is_ok_and(|id| id == "NotifyItemIcon")
        {
            if let Ok(name) = button.CurrentName() {
                return visit(button, &name.to_string());
            }
        }
        Ok(false)
    })
}

unsafe fn visit_shell_elements(
    include_overflow: bool,
    mut visit: impl FnMut(&IUIAutomationElement) -> windows::core::Result<bool>,
) -> windows::core::Result<bool> {
    let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
    let condition = automation.CreateTrueCondition()?;
    for class in [
        w!("Shell_TrayWnd"),
        w!("TopLevelWindowForOverflowXamlIsland"),
        w!("NotifyIconOverflowWindow"),
    ]
    .into_iter()
    .take(if include_overflow { 3 } else { 1 })
    {
        let Ok(window) = FindWindowW(class, PCWSTR::null()) else {
            continue;
        };
        let Ok(root) = automation.ElementFromHandle(window) else {
            continue;
        };
        let Ok(buttons) = root.FindAll(TreeScope_Descendants, &condition) else {
            continue;
        };
        for i in 0..buttons.Length()? {
            let Ok(button) = buttons.GetElement(i) else {
                continue;
            };
            if visit(&button)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn unique_id(entries: &BTreeMap<String, Entry>, name: &str) -> Option<String> {
    if ["Sysora", "SysPulse"]
        .iter()
        .any(|title| first_line(name).eq_ignore_ascii_case(title))
    {
        return Some("sysora.exe".into());
    }
    let mut matches = entries
        .iter()
        .filter(|(_, entry)| matches_button(entry, name));
    let (id, _) = matches.next()?;
    matches.next().is_none().then(|| id.clone())
}

// Resolve the button directly at mouse-down. The hit can be a child image.
unsafe fn button_at(
    pt: windows::Win32::Foundation::POINT,
) -> windows::core::Result<Option<String>> {
    let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
    let mut node = automation.ElementFromPoint(pt)?;
    let walker = automation.ControlViewWalker()?;
    for _ in 0..4 {
        if node.CurrentAutomationId()? == "NotifyItemIcon" && !node.CurrentIsOffscreen()?.as_bool()
        {
            return Ok(Some(node.CurrentName()?.to_string()));
        }
        node = walker.GetParentElement(&node)?;
    }
    Ok(None)
}

// Snapshot the pressed button before Explorer starts reordering icons. Never
// infer the app from the icon that happens to occupy the slot on release.
pub(super) fn pressed_icon(pt: windows::Win32::Foundation::POINT) -> Option<String> {
    let label = unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return None;
        }
        let mut label = button_at(pt).ok().flatten();
        if label.is_none() {
            let _ = visit_buttons(true, |button, name| {
                let Ok(r) = button.CurrentBoundingRectangle() else {
                    return Ok(false);
                };
                if (r.left..r.right).contains(&pt.x)
                    && (r.top..r.bottom).contains(&pt.y)
                    && !button.CurrentIsOffscreen()?.as_bool()
                {
                    label = Some(name.to_owned());
                    return Ok(true);
                }
                Ok(false)
            });
        }
        CoUninitialize();
        label
    }?;
    if first_line(&label).is_empty() {
        return None;
    }
    unique_id(&entries().ok()?, &label)
}

#[cfg(test)]
pub(super) fn invoke_test_icon(name: &str, menu: bool) -> bool {
    let id = "fixture.exe";
    let apps = BTreeMap::from([(
        id.to_owned(),
        Entry {
            app: IslandApp {
                id: id.to_owned(),
                name: name.to_owned(),
                icon: String::new(),
            },
            pids: vec![std::process::id()],
            tips: vec![name.to_owned()],
        },
    )]);
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        let clicked = activation::invoke_tray_button(
            &apps,
            id,
            if menu {
                activation::Action::Menu
            } else {
                activation::Action::Open
            },
        );
        CoUninitialize();
        clicked
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_snapshots_and_partial_matches() {
        assert!(png(&[0; 32]).is_none());
        assert!(png(include_bytes!("../../../../icons/32x32.png")).is_some());
        let entry = Entry {
            app: IslandApp {
                id: "app.exe".into(),
                name: "App".into(),
                icon: String::new(),
            },
            tips: vec!["App 正在运行".into()],
            pids: vec![],
        };
        assert!(matches_button(&entry, "App 正在运行"));
        assert!(matches_button(&entry, "APP\n42"));
        assert!(!matches_button(&entry, "AppHelper"));
        let mut apps = BTreeMap::from([("app.exe".into(), entry)]);
        assert_eq!(unique_id(&apps, "APP\n42").as_deref(), Some("app.exe"));
        assert_eq!(
            unique_id(&apps, "Sysora\nCPU 1%").as_deref(),
            Some("sysora.exe")
        );
        assert_eq!(unique_id(&apps, "SysPulse").as_deref(), Some("sysora.exe"));
        apps.insert(
            "other.exe".into(),
            Entry {
                app: IslandApp {
                    id: "other.exe".into(),
                    name: "Other".into(),
                    icon: String::new(),
                },
                tips: vec!["APP".into()],
                pids: vec![],
            },
        );
        assert_eq!(unique_id(&apps, "APP"), None);
        assert_eq!(unique_id(&apps, "  "), None);
        assert_eq!(unique_id(&apps, "OtherHelper (12)"), None);
        assert_eq!(
            unique_id(&apps, "\u{200e}Other - Account").as_deref(),
            Some("other.exe")
        );
        assert_eq!(
            unique_id(&apps, "Other Desktop (12)").as_deref(),
            Some("other.exe")
        );
    }
    #[test]
    #[ignore = "read-only Windows desktop probe"]
    fn tray_snapshot_probe() {
        let apps = list(&["chatgpt.exe".into()]).unwrap();
        if let Some(chat) = apps.iter().find(|a| a.id == "chatgpt.exe") {
            let bytes = STANDARD
                .decode(chat.icon.split_once(',').unwrap().1)
                .unwrap();
            let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
            println!("ChatGPT icon width: {width}");
            assert!(width >= 48);
        }
        assert!(apps.len() > 1);
        assert!(apps.iter().skip(1).any(|a| !a.icon.is_empty()));
        let mut status = TakeoverStatus {
            folded: apps.into_iter().skip(1).map(|a| a.id).collect(),
            ..Default::default()
        };
        check_visible(&mut status);
        println!("visible icon match: {}", !status.warnings.is_empty());
        let mut points = vec![];
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            visit_buttons(false, |button, _| {
                let r = button.CurrentBoundingRectangle()?;
                if !button.CurrentIsOffscreen()?.as_bool() {
                    points.push(windows::Win32::Foundation::POINT {
                        x: (r.left + r.right) / 2,
                        y: (r.top + r.bottom) / 2,
                    });
                }
                Ok(false)
            })
            .unwrap();
            CoUninitialize();
        }
        let recognized = points
            .iter()
            .filter(|pt| pressed_icon(**pt).is_some())
            .count();
        println!("{} / {} visible icons matched", recognized, points.len());
        let inside = points
            .iter()
            .filter(|p| unsafe { crate::windows_api::taskbar::input::in_tray(**p) })
            .count();
        println!("inside tray {} / {}", inside, points.len());
        assert!(inside > 0 && recognized > 0);
    }
}
