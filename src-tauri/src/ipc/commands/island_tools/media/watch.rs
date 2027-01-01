//! The callback never calls into a player. One worker coalesces bursts and
//! unregisters all handlers when the last island stops requesting snapshots.
use super::{Manager, Session};
use parking_lot::Mutex;
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering::*},
        mpsc::{self, Receiver, SyncSender},
        Arc,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter};
use windows::{
    core::Result,
    Foundation::{EventRegistrationToken, TypedEventHandler},
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

const TIMELINE: u8 = 1;
const STATUS: u8 = 2;
const ART: u8 = 4;
const SESSIONS: u8 = 8;
const STOP: u8 = 16;
const IDLE: Duration = Duration::from_secs(100);

struct Worker {
    last: Mutex<Instant>,
    ready: AtomicBool,
    pending: AtomicU8,
    wake: SyncSender<()>,
}

static ACTIVE: Mutex<Option<Arc<Worker>>> = Mutex::new(None);

impl Worker {
    fn signal(&self, flag: u8) {
        self.pending.fetch_or(flag, Release);
        let _ = self.wake.try_send(());
    }
}

pub(in crate::ipc::commands::island_tools) fn stop() {
    if let Some(worker) = ACTIVE.lock().take() {
        worker.signal(STOP);
    }
}

pub(in crate::ipc::commands::island_tools) fn ensure(app: AppHandle) -> bool {
    let mut active = ACTIVE.lock();
    if let Some(worker) = active.as_ref() {
        *worker.last.lock() = Instant::now();
        return worker.ready.load(Acquire);
    }
    let (wake, rx) = mpsc::sync_channel(1);
    let worker = Arc::new(Worker {
        last: Mutex::new(Instant::now()),
        ready: AtomicBool::new(false),
        pending: AtomicU8::new(0),
        wake,
    });
    let owner = worker.clone();
    if std::thread::Builder::new()
        .name("island-media".into())
        .spawn(move || {
            if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok() {
                run(&owner, rx, &app);
                unsafe { RoUninitialize() };
            }
            let mut slot = ACTIVE.lock();
            if slot.as_ref().is_some_and(|w| Arc::ptr_eq(w, &owner)) {
                *slot = None;
            }
        })
        .is_ok()
    {
        *active = Some(worker);
    }
    false
}

#[derive(Default)]
struct Handlers(Vec<Box<dyn FnOnce()>>);
impl Drop for Handlers {
    fn drop(&mut self) {
        for remove in self.0.drain(..) {
            remove();
        }
    }
}

macro_rules! listen {
    ($list:ident, $worker:ident, $target:ident, $add:ident, $remove:ident, $flag:expr) => {{
        let w = $worker.clone();
        let token: EventRegistrationToken =
            $target.$add(&TypedEventHandler::new(move |_, _| {
                w.signal($flag);
                Ok(())
            }))?;
        let target = $target.clone();
        $list.0.push(Box::new(move || {
            let _ = target.$remove(token);
        }));
    }};
}

fn subscribe(worker: &Arc<Worker>) -> Result<(Manager, Handlers)> {
    let manager = Manager::RequestAsync()?.get()?;
    let mut events = Handlers::default();
    listen!(
        events,
        worker,
        manager,
        SessionsChanged,
        RemoveSessionsChanged,
        SESSIONS
    );
    listen!(
        events,
        worker,
        manager,
        CurrentSessionChanged,
        RemoveCurrentSessionChanged,
        STATUS
    );
    Ok((manager, events))
}

fn bind(worker: &Arc<Worker>, manager: &Manager) -> Result<Handlers> {
    let sessions = manager.GetSessions()?;
    let mut events = Handlers::default();
    for index in 0..sessions.Size()? {
        let session: Session = sessions.GetAt(index)?;
        listen!(
            events,
            worker,
            session,
            MediaPropertiesChanged,
            RemoveMediaPropertiesChanged,
            ART
        );
        listen!(
            events,
            worker,
            session,
            PlaybackInfoChanged,
            RemovePlaybackInfoChanged,
            STATUS
        );
        listen!(
            events,
            worker,
            session,
            TimelinePropertiesChanged,
            RemoveTimelinePropertiesChanged,
            TIMELINE
        );
    }
    Ok(events)
}

fn run(worker: &Arc<Worker>, rx: Receiver<()>, app: &AppHandle) {
    while worker.last.lock().elapsed() < IDLE {
        if worker.pending.load(Acquire) & STOP != 0 {
            return;
        }
        let result = watch(worker, &rx, app);
        worker.ready.store(false, Release);
        if result.is_ok() {
            return;
        }
        // Reconnect after a player closes mid-registration or the broker resets.
        let _ = app.emit("island:media-changed", false);
        for _ in 0..20 {
            if worker.pending.load(Acquire) & STOP != 0 {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

fn watch(worker: &Arc<Worker>, rx: &Receiver<()>, app: &AppHandle) -> Result<()> {
    let (manager, _events) = subscribe(worker)?;
    let mut _sessions = bind(worker, &manager)?;
    worker.ready.store(true, Release);
    worker.signal(STATUS);
    let mut last = Instant::now();
    loop {
        let remaining = IDLE.saturating_sub(worker.last.lock().elapsed());
        if remaining.is_zero() {
            return Ok(());
        }
        if rx.recv_timeout(remaining).is_err() {
            continue;
        }
        std::thread::sleep(Duration::from_millis(45));
        let mut flags = worker.pending.swap(0, AcqRel);
        // Limit clock-only invalidations. Transport and track changes bypass the wait.
        if flags == TIMELINE {
            let wait = Duration::from_millis(900).saturating_sub(last.elapsed());
            let deadline = Instant::now() + wait;
            while flags == TIMELINE
                && rx
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .is_ok()
            {
                flags |= worker.pending.swap(0, AcqRel);
            }
        }
        if flags & STOP != 0 {
            return Ok(());
        }
        if flags & SESSIONS != 0 {
            _sessions = bind(worker, &manager)?;
        }
        if flags != 0 {
            let _ = app.emit("island:media-changed", flags & (ART | SESSIONS) != 0);
            last = Instant::now();
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires interactive Windows session"]
fn media_subscribe_probe() {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED).unwrap() };
    {
        let (wake, _rx) = mpsc::sync_channel(1);
        let worker = Arc::new(Worker {
            last: Mutex::new(Instant::now()),
            ready: AtomicBool::new(false),
            pending: AtomicU8::new(0),
            wake,
        });
        let (manager, _events) = subscribe(&worker).unwrap();
        let _sessions = bind(&worker, &manager).unwrap();
        if std::env::var_os("SYSORA_TEST_PLAYER").is_some() {
            let deadline = Instant::now() + Duration::from_secs(5);
            while worker.pending.load(Acquire) & STATUS == 0 {
                _rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .expect("no playback change");
            }
        }
    }
    unsafe { RoUninitialize() };
}
