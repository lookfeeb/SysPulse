//! A single local, per-user inbound pipe. One bounded frame per callback.
use super::super::coding::Event;
use std::{
    io::{self, Write},
    os::windows::fs::OpenOptionsExt,
    time::Duration,
};
use tokio::{
    io::AsyncReadExt,
    net::windows::named_pipe::{NamedPipeServer, ServerOptions},
    sync::mpsc::Sender,
};
use windows::{
    core::{HSTRING, PWSTR},
    Win32::{
        Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL},
        Security::{
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            },
            GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY,
            TOKEN_USER,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    },
};
const LIMIT: usize = 8192;
fn sid() -> windows::core::Result<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        // TOKEN_USER and the variable-length SID share this aligned buffer.
        let mut buffer = [0usize; 64];
        let mut size = 0;
        let result = GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            std::mem::size_of_val(&buffer) as u32,
            &mut size,
        );
        let _ = CloseHandle(token);
        result?;
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let mut raw = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut raw)?;
        let text = raw.to_string();
        LocalFree(HLOCAL(raw.0.cast()));
        Ok(text?)
    }
}
fn name(user: &str) -> String {
    format!(r"\\.\pipe\Sysora.Events.v1.{user}")
}
fn create(user: &str, path: &str, first: bool) -> io::Result<NamedPipeServer> {
    unsafe {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // Also allow medium integrity clients when the GUI runs elevated.
        let sddl = HSTRING::from(format!("D:P(A;;GA;;;{user})S:(ML;;NW;;;ME)"));
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, 1, &mut sd, None)
            .map_err(io::Error::other)?;
        let mut attrs = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd.0,
            ..Default::default()
        };
        let pipe = ServerOptions::new()
            .reject_remote_clients(true)
            .first_pipe_instance(first)
            .access_outbound(false)
            .in_buffer_size(LIMIT as u32)
            .create_with_security_attributes_raw(
                path,
                (&mut attrs as *mut SECURITY_ATTRIBUTES).cast(),
            );
        LocalFree(HLOCAL(sd.0));
        pipe
    }
}
fn deliver(path: &str, data: &[u8]) -> bool {
    if data.len() > LIMIT {
        return false;
    }
    for attempt in 0..6 {
        // SECURITY_ANONYMOUS. Never allow the reader to impersonate this callback.
        match std::fs::OpenOptions::new()
            .write(true)
            .security_qos_flags(0)
            .open(path)
        {
            Ok(mut file) => {
                return file.write_all(data).is_ok();
            }
            Err(e) if e.raw_os_error() == Some(231) => std::thread::sleep(Duration::from_millis(4)),
            // A reconnect may be between the old and new pipe instances.
            Err(e) if e.kind() == io::ErrorKind::NotFound && attempt == 0 => {
                std::thread::sleep(Duration::from_millis(8))
            }
            _ => return false,
        }
    }
    false
}
pub(super) fn send(event: &Event) {
    if let (Ok(user), Ok(bytes)) = (sid(), serde_json::to_vec(event)) {
        let path = name(&user);
        if bytes.len() <= LIMIT && !deliver(&path, &bytes) {
            super::super::coding::recovery::offline(event);
            // The listener may have started between the failed write and commit.
            deliver(&path, &bytes);
        }
    }
}
async fn read(pipe: NamedPipeServer) -> Option<Event> {
    let mut data = vec![];
    let mut bounded = pipe.take((LIMIT + 1) as u64);
    tokio::time::timeout(Duration::from_millis(150), bounded.read_to_end(&mut data))
        .await
        .ok()?
        .ok()?;
    if data.len() > LIMIT {
        return None;
    }
    serde_json::from_slice(&data).ok()
}
pub(in crate::ipc::commands::island_cmd) async fn receive(
    tx: Sender<Option<Event>>,
) -> io::Result<()> {
    let user = sid().map_err(io::Error::other)?;
    let path = name(&user);
    receive_at(user, path, tx).await
}
async fn receive_at(user: String, path: String, tx: Sender<Option<Event>>) -> io::Result<()> {
    let mut pipe = create(&user, &path, true)?;
    super::super::coding::ready(true);
    if tx.send(None).await.is_err() {
        return Ok(());
    }
    loop {
        pipe.connect().await?;
        let next = create(&user, &path, false)?;
        if let Some(event) = read(std::mem::replace(&mut pipe, next)).await {
            if tx.send(Some(event)).await.is_err() {
                return Ok(());
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn unchanged_sender_reconnects_after_receiver_restart() {
        let user = sid().unwrap();
        let path = name(&uuid::Uuid::new_v4().to_string());
        let event = super::super::super::coding::parse(
            0,
            br#"{"session_id":"same","hook_event_name":"PreToolUse"}"#,
        )
        .unwrap();
        let data = serde_json::to_vec(&event).unwrap();
        for _ in 0..2 {
            let (tx, mut rx) = tokio::sync::mpsc::channel(8);
            let listener = tokio::spawn(receive_at(user.clone(), path.clone(), tx));
            assert_eq!(
                tokio::time::timeout(Duration::from_secs(3), rx.recv())
                    .await
                    .unwrap(),
                Some(None)
            );
            assert!(deliver(&path, &data));
            assert_eq!(
                tokio::time::timeout(Duration::from_secs(3), rx.recv())
                    .await
                    .unwrap(),
                Some(Some(event.clone()))
            );
            listener.abort();
            let _ = listener.await;
            assert!(!deliver(&path, &data));
        }
    }
    #[tokio::test]
    async fn long_codex_stop_survives_the_real_pipe_without_forwarding_prompts() {
        let path = name(&uuid::Uuid::new_v4().to_string());
        let pipe = create(&sid().unwrap(), &path, true).unwrap();
        let input = serde_json::json!({
            "session_id":"s".repeat(160), "turn_id":"t".repeat(160),
            "hook_event_name":"Stop","cwd":format!("C:\\{}", "a\\".repeat(510)),
            "prompt":"private","last_assistant_message":"🎉".repeat(50000)
        });
        let event =
            super::super::super::coding::parse(0, &serde_json::to_vec(&input).unwrap()).unwrap();
        let bytes = serde_json::to_vec(&event).unwrap();
        assert!(bytes.len() <= LIMIT);
        assert!(!String::from_utf8_lossy(&bytes).contains("private"));
        let client = tokio::task::spawn_blocking(move || deliver(&path, &bytes));
        tokio::time::timeout(Duration::from_secs(3), pipe.connect())
            .await
            .unwrap()
            .unwrap();
        let received = read(pipe).await.unwrap();
        assert!(client.await.unwrap());
        assert_eq!(
            serde_json::to_value(received).unwrap()["reply"],
            "🎉".repeat(767) + "…"
        );
    }

    #[tokio::test]
    async fn local_pipe_delivers_sanitized_events() {
        let user = sid().unwrap();
        let path = name(&uuid::Uuid::new_v4().to_string());
        let pipe = create(&user, &path, true).unwrap();
        assert!(create(&user, &path, true).is_err());
        let event = super::super::super::coding::parse(
            0,
            br#"{"session_id":"session","hook_event_name":"PreCompact","prompt":"secret"}"#,
        )
        .unwrap();
        let bytes = serde_json::to_vec(&event).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("secret"));
        let client = tokio::task::spawn_blocking(move || deliver(&path, &bytes));
        tokio::time::timeout(Duration::from_secs(3), pipe.connect())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(read(pipe).await.unwrap(), event);
        assert!(client.await.unwrap());
    }
}
