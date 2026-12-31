//! Capture bounded output from read-only island queries within one time budget.
use std::{
    io::Read,
    os::windows::{io::AsRawHandle, process::CommandExt},
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{HANDLE, WAIT_OBJECT_0},
    System::Threading::{WaitForSingleObject, CREATE_NO_WINDOW},
};

pub(super) fn capture(cmd: &mut Command, timeout: Duration, limit: usize) -> Option<Vec<u8>> {
    let start = Instant::now();
    let mut child = cmd
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let remaining = || timeout.saturating_sub(start.elapsed());
    let output = child.stdout.take().and_then(|pipe| {
        // A descendant can keep stdout open even after the child exits.
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .spawn(move || {
                let mut bytes = Vec::new();
                if pipe.take(limit as u64 + 1).read_to_end(&mut bytes).is_ok()
                    && bytes.len() <= limit
                {
                    let _ = tx.send(bytes);
                }
            })
            .ok()?;
        let bytes = rx.recv_timeout(remaining()).ok()?;
        let ms = remaining().as_millis().min(u128::from(u32::MAX - 1)) as u32;
        // The owned child keeps this handle valid for the entire wait.
        let status = unsafe { WaitForSingleObject(HANDLE(child.as_raw_handle()), ms) };
        (status == WAIT_OBJECT_0).then_some(bytes)
    });
    if output.is_none() {
        let _ = child.kill();
    }
    if !child.wait().ok()?.success() {
        return None;
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_requires_complete_successful_output() {
        let run = |line: &str, limit| {
            capture(
                Command::new("cmd.exe").args(["/d", "/c", line]),
                Duration::from_secs(5),
                limit,
            )
        };
        assert_eq!(run("echo ABC", 5).unwrap(), b"ABC\r\n");
        assert!(run("echo ABC", 4).is_none());
        assert!(run("exit /b 1", 5).is_none());
    }

    #[test]
    fn capture_stops_an_unfinished_query() {
        let mut cmd = Command::new("cmd.exe");
        cmd.args(["/d", "/c", "for /L %i in (1,1,100000000) do @rem wait"]);
        assert!(capture(&mut cmd, Duration::from_millis(50), 1024).is_none());
    }
}
