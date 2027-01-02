use super::*;
use std::collections::HashSet;
use std::time::Duration;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use windows::UI::Notifications::{
    KnownNotificationBindings,
    Management::{
        UserNotificationListener as Listener, UserNotificationListenerAccessStatus as Status,
    },
    NotificationKinds, UserNotification,
};

use std::sync::atomic::{AtomicI64, Ordering};
static LAST_POLL: AtomicI64 = AtomicI64::new(0);

pub(super) fn healthy() -> bool {
    (0..=4000)
        .contains(&(chrono::Utc::now().timestamp_millis() - LAST_POLL.load(Ordering::Acquire)))
}

struct Runtime;
impl Runtime {
    fn new() -> windows::core::Result<Self> {
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)?;
        }
        Ok(Self)
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe {
            RoUninitialize();
        }
    }
}

// Windows requires the permission prompt to originate on the UI thread.
// Never block the message loop while the user responds.
pub(super) async fn access(app: AppHandle, request: bool) -> Result<bool, AppError> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let operation = (|| -> windows::core::Result<_> {
            let listener = Listener::Current()?;
            if request && listener.GetAccessStatus()? != Status::Allowed {
                Ok(Some(listener.RequestAccessAsync()?))
            } else {
                Ok(None)
            }
        })();
        let _ = tx.send(operation);
    })?;
    let op = rx
        .await
        .map_err(|_| AppError::Other("通知授权中断".into()))??;
    tauri::async_runtime::spawn_blocking(move || {
        let _runtime = Runtime::new()?;
        if let Some(op) = op {
            if op.get()? != Status::Allowed {
                return Ok(false);
            }
        }
        let listener = Listener::Current()?;
        if listener.GetAccessStatus()? != Status::Allowed {
            return Ok(false);
        }
        // Some unpackaged hosts report Allowed but cannot query the collection.
        listener
            .GetNotificationsAsync(NotificationKinds::Toast)?
            .get()?;
        Ok(true)
    })
    .await?
}

fn logo(info: &windows::ApplicationModel::AppInfo) -> windows::core::Result<Option<String>> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use windows::{Foundation::Size, Storage::Streams::DataReader};
    let stream = info
        .DisplayInfo()?
        .GetLogo(Size {
            Width: 48.,
            Height: 48.,
        })?
        .OpenReadAsync()?
        .get()?;
    let size = stream.Size()?;
    if !(8..=65536).contains(&size) {
        return Ok(None);
    }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    if reader.LoadAsync(size as u32)?.get()? as u64 != size {
        return Ok(None);
    }
    let mut bytes = vec![0; size as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(bytes
        .starts_with(b"\x89PNG\r\n\x1a\n")
        .then(|| format!("data:image/png;base64,{}", STANDARD.encode(bytes))))
}
fn parse(n: &UserNotification) -> windows::core::Result<Notice> {
    let binding = n
        .Notification()?
        .Visual()?
        .GetBinding(&KnownNotificationBindings::ToastGeneric()?)?;
    let text = binding.GetTextElements()?;
    let mut lines = (0..text.Size()?.min(4))
        .filter_map(|i| text.GetAt(i).ok()?.Text().ok())
        .map(|s| s.to_string_lossy().chars().take(160).collect::<String>())
        .filter(|s| !s.trim().is_empty());
    let source = n
        .AppInfo()
        .and_then(|info| info.DisplayInfo()?.DisplayName())
        .map(|name| name.to_string_lossy().chars().take(48).collect())
        .unwrap_or_else(|_| "Windows".into());
    Ok(Notice {
        reply: None,
        icon: None,
        session: None,
        toast: Some(format!("{}-{}", n.Id()?, n.CreationTime()?.UniversalTime)),
        source,
        title: lines.next().unwrap_or_default(),
        body: lines.collect::<Vec<_>>().join(" · "),
        kind: "windows",
    })
}

type Key = (u32, i64);
#[derive(Default)]
struct Feed {
    previous: Option<HashSet<Key>>,
    logos: std::collections::HashMap<String, Option<String>>,
}

impl Feed {
    fn collect(&mut self, keys: Vec<Key>) -> Vec<Key> {
        let previous = self.previous.replace(keys.iter().copied().collect());
        let Some(previous) = previous else {
            return vec![];
        };
        let mut added: Vec<_> = keys.into_iter().filter(|k| !previous.contains(k)).collect();
        added.sort_by_key(|k| k.1);
        added
    }

    fn poll(&mut self, app: &AppHandle) -> windows::core::Result<()> {
        let listener = Listener::Current()?;
        if listener.GetAccessStatus()? != Status::Allowed {
            self.previous = None;
            return Ok(());
        }
        let items = listener
            .GetNotificationsAsync(NotificationKinds::Toast)?
            .get()?;
        let mut keys = Vec::new();
        for i in 0..items.Size()? {
            let n = items.GetAt(i)?;
            keys.push((n.Id()?, n.CreationTime()?.UniversalTime));
        }
        LAST_POLL.store(chrono::Utc::now().timestamp_millis(), Ordering::Release);
        for (id, time) in self.collect(keys) {
            let Ok(n) = listener.GetNotification(id) else {
                continue;
            };
            if n.CreationTime()?.UniversalTime != time {
                continue;
            }
            if let Ok(mut notice) = parse(&n) {
                if !notice.title.is_empty() {
                    if let Ok(info) = n.AppInfo() {
                        if let Ok(id) = info.AppUserModelId() {
                            if self.logos.len() >= 64 {
                                self.logos.clear();
                            }
                            if !id.is_empty() {
                                notice.icon = self
                                    .logos
                                    .entry(id.to_string_lossy())
                                    .or_insert_with(|| logo(&info).ok().flatten())
                                    .clone();
                            }
                        }
                    }
                    let _ = notice.send(app);
                }
            }
        }
        Ok(())
    }
}

pub(super) fn start(app: AppHandle) {
    std::thread::spawn(move || {
        let Ok(_runtime) = Runtime::new() else {
            return;
        };
        let mut feed = Feed::default();
        let mut failed = false;
        while !crate::app::is_shutting_down() {
            let cfg = app.state::<AppState>().config.snapshot().overlay;
            let enabled = cfg.desktop && cfg.windows_notifications;
            let was_running = feed.previous.is_some();
            if enabled {
                if let Err(err) = feed.poll(&app) {
                    if !failed {
                        tracing::warn!(?err, "Windows notification access unavailable");
                    }
                    failed = true;
                    feed.previous = None;
                } else {
                    failed = false;
                }
            } else {
                feed.previous = None;
                failed = false;
            }
            if feed.previous.is_none() {
                feed.logos.clear();
                LAST_POLL.store(0, Ordering::Release);
            }
            if was_running != feed.previous.is_some() && cfg.manage_banners {
                takeover::sync(&app);
            }
            std::thread::sleep(Duration::from_secs(if failed { 5 } else { 1 }));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_replay_on_start_or_removal_and_reused_ids_work() {
        let mut f = Feed::default();
        assert!(f.collect(vec![(1, 1), (2, 2)]).is_empty());
        assert!(f.collect(vec![(1, 1)]).is_empty());
        assert_eq!(f.collect(vec![(1, 4), (2, 3)]), vec![(2, 3), (1, 4)]);
        assert!(f.collect(vec![(2, 3), (1, 4)]).is_empty());
    }

    #[test]
    #[ignore = "requires an authorized Windows desktop, only checks collection access"]
    fn read_only_listener_probe() {
        let _runtime = Runtime::new().unwrap();
        let listener = Listener::Current().unwrap();
        assert_eq!(listener.GetAccessStatus().unwrap(), Status::Allowed);
        listener
            .GetNotificationsAsync(NotificationKinds::Toast)
            .unwrap()
            .get()
            .unwrap()
            .Size()
            .unwrap();
    }
}

pub(super) fn open(key: String) -> windows::core::Result<bool> {
    use windows::Win32::{System::Com::*, UI::Shell::*};
    let _runtime = Runtime::new()?;
    let Some((id, stamp)) = key.split_once('-') else {
        return Ok(false);
    };
    let Ok(id) = id.parse::<u32>() else {
        return Ok(false);
    };
    let n = Listener::Current()?.GetNotification(id)?;
    if n.CreationTime()?.UniversalTime.to_string() != stamp {
        return Ok(false);
    }
    let aumid = n.AppInfo()?.AppUserModelId()?;
    if aumid.is_empty() {
        return Ok(false);
    }
    unsafe {
        let manager: IApplicationActivationManager =
            CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?;
        manager.ActivateApplication(&aumid, windows::core::PCWSTR::null(), AO_NONE)?;
    }
    Ok(true)
}
