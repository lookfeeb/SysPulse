//! The helper never starts Tauri. Only the process holding the journal lock
//! may change shell preferences. A new owner invalidates any late recovery.
use super::{OverlayConfig, RegKey, Store, HKEY_CURRENT_USER};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Seek, Write},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::Path,
    process::{Child, Command, Stdio},
};
use uuid::Uuid;
use windows::{
    core::{Owned, HSTRING},
    Win32::{
        Foundation::{HANDLE, WAIT_OBJECT_0},
        System::Threading::{
            CreateEventW, OpenEventW, OpenProcess, SetEvent, WaitForMultipleObjects,
            WaitForSingleObject, CREATE_NO_WINDOW, EVENT_MODIFY_STATE, INFINITE,
            PROCESS_SYNCHRONIZE, SYNCHRONIZATION_SYNCHRONIZE,
        },
    },
};

const FLAG: &str = "--island-recovery";

fn event(token: Uuid, kind: &str) -> HSTRING {
    HSTRING::from(format!(r"Local\SysPulse.Island.{token}.{kind}"))
}

fn lock(journal: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(journal.with_extension("lock"))
}

#[derive(Default)]
pub(super) struct Protection {
    lease: Option<File>,
    watcher: Option<Watcher>,
}

struct Watcher {
    child: Child,
    stop: OwnedHandle,
}

impl Protection {
    pub(super) fn claim(&mut self, journal: &Path) -> io::Result<()> {
        if self.lease.is_none() {
            self.lease = Some(lock(journal)?);
        }
        Ok(())
    }

    pub(super) fn ready(&mut self) -> bool {
        self.watcher
            .as_mut()
            .is_some_and(|w| matches!(w.child.try_wait(), Ok(None)))
    }

    pub(super) fn arm(&mut self, store: &Store) -> anyhow::Result<()> {
        let token = Uuid::new_v4();
        let lease = self.lease.as_mut().expect("claim before arm");
        lease.rewind()?;
        lease.write_all(token.as_bytes())?;
        // CreateEventW returns a new owned handle on success. Neither event
        // nor the exclusive file is inherited by the child.
        let ready = unsafe { Owned::new(CreateEventW(None, true, false, &event(token, "ready"))?) };
        let stop = unsafe {
            OwnedHandle::from_raw_handle(CreateEventW(None, true, false, &event(token, "stop"))?.0)
        };
        let mut command = Command::new(&store.exe);
        #[cfg(not(test))]
        command.args([FLAG, &std::process::id().to_string(), &token.to_string()]);
        #[cfg(test)]
        super::tests::configure_helper(&mut command, store, token);
        let mut child = command
            .creation_flags(CREATE_NO_WINDOW.0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let handles = [*ready, HANDLE(child.as_raw_handle())];
        if unsafe { WaitForMultipleObjects(&handles, false, 5000) } != WAIT_OBJECT_0 {
            let _ = child.kill();
            anyhow::bail!("recovery helper did not signal readiness");
        }
        self.watcher = Some(Watcher { child, stop });
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn terminate_for_test(&mut self) {
        let watcher = self.watcher.as_mut().unwrap();
        watcher.child.kill().unwrap();
        watcher.child.wait().unwrap();
    }

    pub(super) fn disarm(&mut self) {
        if let Some(w) = self.watcher.take() {
            // Restoration is already complete. Never block user shutdown
            // indefinitely if the OS suspends the helper.
            unsafe {
                let _ = SetEvent(HANDLE(w.stop.as_raw_handle()));
                WaitForSingleObject(HANDLE(w.child.as_raw_handle()), 1000);
            }
        }
    }
}

pub(crate) fn handle_guardian() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(FLAG)) {
        return false;
    }
    let pid = args.next().and_then(|v| v.to_str()?.parse().ok());
    let token = args.next().and_then(|v| v.to_str()?.parse().ok());
    if let (Some(pid), Some(token), None) = (pid, token, args.next()) {
        let _ = watch(
            pid,
            token,
            &Store::local(),
            &RegKey::predef(HKEY_CURRENT_USER),
        );
    }
    true
}

pub(super) fn watch(pid: u32, token: Uuid, store: &Store, registry: &RegKey) -> anyhow::Result<()> {
    // Open the actual process before acknowledging readiness so PID reuse
    // cannot redirect the wait after takeover begins.
    let crashed = unsafe {
        let parent = Owned::new(OpenProcess(PROCESS_SYNCHRONIZE, false, pid)?);
        let stop = Owned::new(OpenEventW(
            SYNCHRONIZATION_SYNCHRONIZE,
            false,
            &event(token, "stop"),
        )?);
        let ready = Owned::new(OpenEventW(
            EVENT_MODIFY_STATE,
            false,
            &event(token, "ready"),
        )?);
        SetEvent(*ready)?;
        WaitForMultipleObjects(&[*parent, *stop], false, INFINITE) == WAIT_OBJECT_0
    };
    if crashed {
        recover(token, store, registry)?;
    }
    Ok(())
}

pub(super) fn recover(token: Uuid, store: &Store, registry: &RegKey) -> anyhow::Result<()> {
    let mut lease = lock(&store.file)?;
    let mut owner = [0; 16];
    lease.read_exact(&mut owner)?;
    if owner == *token.as_bytes() {
        store
            .reconcile(registry, &OverlayConfig::default(), false)
            .map_err(anyhow::Error::msg)?;
    }
    Ok(())
}
