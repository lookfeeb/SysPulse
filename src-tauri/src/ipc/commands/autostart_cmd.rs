use crate::error::{AppError, IpcError};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use winreg::enums::*;
use winreg::RegKey;

/// Prevent child console windows from flashing on screen.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Legacy registry key path previously used for current-user auto-start.
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Legacy value name in the registry.
const VALUE_NAME: &str = "SysPulse";
/// Windows Task Scheduler task used for reliable elevated logon startup.
const TASK_NAME: &str = "Sysora";
static STARTUP_LOCK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

// ============================================================================
// IPC commands — auto-start via Windows Task Scheduler.
//
// Release builds request administrator privileges. HKCU\...\Run is not a
// reliable elevated startup mechanism, and unquoted paths under "Program Files"
// are ambiguous. A per-user scheduled task with RL HIGHEST starts the app at
// logon without a UAC prompt after the user has enabled it once.
// ============================================================================

#[tauri::command]
#[specta::specta]
pub fn autostart_is_enabled() -> Result<bool, IpcError> {
    let _lock = STARTUP_LOCK.lock();
    let exe_path = current_exe_path()?;
    Ok(scheduled_task_points_to(TASK_NAME, &exe_path)?
        || legacy_task_matches(&exe_path)?
        || legacy_run_matches(&exe_path)
        || current_run_matches(&exe_path))
}

fn same_install(command: &str, exe: &Path) -> bool {
    let target = Path::new(command.trim().trim_matches('"'));
    ["syspulse.exe", "sysora.exe"]
        .iter()
        .any(|name| paths_equal(target, &exe.with_file_name(name)))
}

fn legacy_run_matches(exe: &Path) -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|key| key.get_value::<String, _>(VALUE_NAME))
        .is_ok_and(|cmd| same_install(&cmd, exe))
}

fn legacy_task_matches(exe: &Path) -> Result<bool, IpcError> {
    Ok(task_action(VALUE_NAME)?.is_some_and(|cmd| same_install(&cmd, exe)))
}

// Never elevate a Run entry, overwrite a different installation or migrate from a dev build.
pub(crate) fn migrate_startup() -> Result<(), IpcError> {
    let _lock = STARTUP_LOCK.lock();
    if cfg!(debug_assertions) {
        return Ok(());
    }
    let exe = current_exe_path()?;
    if legacy_task_matches(&exe)? {
        if !scheduled_task_exists(TASK_NAME)? {
            create_scheduled_task(&exe, false)?;
        }
        if scheduled_task_points_to(TASK_NAME, &exe)? {
            delete_scheduled_task(VALUE_NAME)?;
            delete_run_values(&exe);
        }
        return Ok(());
    }
    if legacy_run_matches(&exe) {
        if current_run_matches(&exe) || scheduled_task_points_to(TASK_NAME, &exe)? {
            delete_legacy_run_value(&exe);
            return Ok(());
        }
        let run = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(RUN_KEY, KEY_READ | KEY_WRITE)
            .map_err(AppError::Io)?;
        if matches!(run.get_raw_value(TASK_NAME), Err(ref e) if e.kind()==std::io::ErrorKind::NotFound)
        {
            let command = quote_for_task_action(&exe);
            run.set_value(TASK_NAME, &command).map_err(AppError::Io)?;
            if run.get_value::<String, _>(TASK_NAME).ok().as_ref() == Some(&command) {
                delete_legacy_run_value(&exe);
            }
        }
        return Ok(());
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn autostart_enable() -> Result<(), IpcError> {
    let _lock = STARTUP_LOCK.lock();
    let exe_path = current_exe_path()?;
    if scheduled_task_exists(TASK_NAME)? && !scheduled_task_points_to(TASK_NAME, &exe_path)? {
        return Err(AppError::Config("已有其他路径的 Sysora 启动任务，已保留原任务".into()).into());
    }
    create_scheduled_task(&exe_path, true)?;
    if scheduled_task_points_to(TASK_NAME, &exe_path)? {
        if legacy_task_matches(&exe_path)? {
            delete_scheduled_task(VALUE_NAME)?;
        }
        delete_run_values(&exe_path);
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn autostart_disable() -> Result<(), IpcError> {
    let _lock = STARTUP_LOCK.lock();
    let exe = current_exe_path()?;
    if scheduled_task_points_to(TASK_NAME, &exe)? {
        delete_scheduled_task(TASK_NAME)?;
    }
    if legacy_task_matches(&exe)? {
        delete_scheduled_task(VALUE_NAME)?;
    }
    delete_run_values(&exe);
    Ok(())
}

fn current_exe_path() -> Result<PathBuf, IpcError> {
    std::env::current_exe()
        .map_err(|e| AppError::Config(format!("failed to get exe path: {e}")).into())
}

fn create_scheduled_task(exe_path: &Path, replace: bool) -> Result<(), IpcError> {
    let task_command = quote_for_task_action(exe_path);
    let output = Command::new("schtasks")
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "/Create",
            "/TN",
            TASK_NAME,
            "/TR",
            &task_command,
            "/SC",
            "ONLOGON",
            "/RL",
            "HIGHEST",
        ])
        .args(replace.then_some("/F"))
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| AppError::Config(format!("failed to run schtasks: {e}")))?;

    if output.status.success() {
        return Ok(());
    }

    Err(AppError::Config(format!(
        "failed to create startup task: {}",
        command_output_message(&output)
    ))
    .into())
}

fn delete_scheduled_task(name: &str) -> Result<(), IpcError> {
    if !scheduled_task_exists(name)? {
        return Ok(());
    }

    let output = Command::new("schtasks")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["/Delete", "/TN", name, "/F"])
        .output()
        .map_err(|e| AppError::Config(format!("failed to run schtasks: {e}")))?;

    if output.status.success() {
        return Ok(());
    }

    Err(AppError::Config(format!(
        "failed to delete startup task: {}",
        command_output_message(&output)
    ))
    .into())
}

fn scheduled_task_exists(name: &str) -> Result<bool, IpcError> {
    let output = Command::new("schtasks")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["/Query", "/TN", name])
        .output()
        .map_err(|e| AppError::Config(format!("failed to run schtasks: {e}")))?;
    Ok(output.status.success())
}

fn scheduled_task_points_to(name: &str, exe_path: &Path) -> Result<bool, IpcError> {
    Ok(task_action(name)?
        .is_some_and(|cmd| paths_equal(Path::new(cmd.trim_matches('"')), exe_path)))
}

fn task_action(name: &str) -> Result<Option<String>, IpcError> {
    let output = Command::new("schtasks")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["/Query", "/TN", name, "/XML"])
        .output()
        .map_err(|e| AppError::Config(format!("failed to run schtasks: {e}")))?;

    if !output.status.success() {
        return Ok(None);
    }
    Ok(startup_action(&decode_process_bytes(&output.stdout)))
}

fn startup_action(xml: &str) -> Option<String> {
    if xml.contains("<Enabled>false</Enabled>")
        || xml.contains("<Arguments>")
        || xml.matches("<Command>").count() != 1
        || !xml.contains("<LogonTrigger")
        || !xml.contains("<RunLevel>HighestAvailable</RunLevel>")
    {
        return None;
    }
    extract_xml_tag(xml, "Command")
}

fn delete_legacy_run_value(exe: &Path) {
    if legacy_run_matches(exe) {
        if let Ok(key) =
            RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, KEY_WRITE)
        {
            let _ = key.delete_value(VALUE_NAME);
        }
    }
}

fn current_run_matches(exe: &Path) -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|key| key.get_value::<String, _>(TASK_NAME))
        .is_ok_and(|cmd| paths_equal(Path::new(cmd.trim_matches('"')), exe))
}

fn delete_run_values(exe: &Path) {
    delete_legacy_run_value(exe);
    if current_run_matches(exe) {
        if let Ok(key) =
            RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, KEY_WRITE)
        {
            let _ = key.delete_value(TASK_NAME);
        }
    }
}

fn quote_for_task_action(path: &Path) -> String {
    format!("\"{}\"", path.display())
}

fn paths_equal(left: &Path, right: &Path) -> bool {
    let left = left.canonicalize().unwrap_or_else(|_| left.to_path_buf());
    let right = right.canonicalize().unwrap_or_else(|_| right.to_path_buf());
    left.to_string_lossy()
        .eq_ignore_ascii_case(&right.to_string_lossy())
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let start_tag = format!("<{tag}>");
    let end_tag = format!("</{tag}>");
    let start = xml.find(&start_tag)? + start_tag.len();
    let end = xml[start..].find(&end_tag)? + start;
    Some(unescape_xml_basic(&xml[start..end]))
}

fn unescape_xml_basic(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn command_output_message(output: &std::process::Output) -> String {
    let stderr = decode_process_bytes(&output.stderr).trim().to_string();
    if !stderr.is_empty() {
        return stderr;
    }
    decode_process_bytes(&output.stdout).trim().to_string()
}

fn decode_process_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let words: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
            .collect();
        return String::from_utf16_lossy(&words);
    }

    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skip_custom_or_disabled_startup_actions() {
        let xml = "<Task><LogonTrigger/><RunLevel>HighestAvailable</RunLevel><Command>Sysora.exe</Command></Task>";
        assert_eq!(startup_action(xml).as_deref(), Some("Sysora.exe"));
        for s in [
            "<Enabled>false</Enabled>",
            "<Arguments>custom</Arguments>",
            "<Command>other.exe</Command>",
        ] {
            assert!(startup_action(&xml.replace("</Task>", &format!("{s}</Task>"))).is_none());
        }
        assert!(startup_action(&xml.replace("HighestAvailable", "LeastPrivilege")).is_none());
    }

    #[test]
    fn startup_legacy_action_is_scoped() {
        let exe = Path::new(r"C:\Tools\Sysora.exe");
        assert!(same_install(r#""C:\Tools\SysPulse.exe""#, exe));
        assert!(!same_install(r"C:\Elsewhere\SysPulse.exe", exe));
        assert!(!same_install(r"C:\Tools\SysPulse.exe -x", exe));
    }

    #[test]
    fn quotes_task_action_path() {
        assert_eq!(
            quote_for_task_action(Path::new(r"D:\Program Files\SysPulse\syspulse.exe")),
            r#""D:\Program Files\SysPulse\syspulse.exe""#
        );
    }

    #[test]
    fn extracts_escaped_command_from_task_xml() {
        let xml = r#"<Task><Actions><Exec><Command>D:\A&amp;B\syspulse.exe</Command></Exec></Actions></Task>"#;
        assert_eq!(
            extract_xml_tag(xml, "Command").as_deref(),
            Some(r"D:\A&B\syspulse.exe")
        );
    }
}
