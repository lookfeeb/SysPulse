//! One opt-in ETW session shared by all overlays. Keep only the current
//! counters and the last complete interval. Resolve process names on demand.
use super::{BandwidthProcess, IpcError};
use crate::error::{AppError, Result};
use parking_lot::Mutex;
use std::{
    collections::HashMap,
    mem::size_of,
    os::windows::io::{FromRawHandle, OwnedHandle},
    sync::{Arc, OnceLock},
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::{GUID, PCWSTR, PWSTR},
    Win32::{
        Foundation::{
            CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_WMI_INSTANCE_NOT_FOUND,
        },
        System::{Diagnostics::Etw::*, Threading::*},
    },
};

type Traffic = HashMap<u32, [u64; 2]>;
type Counters = Mutex<Traffic>;

fn count(map: &mut Traffic, provider: GUID, version: u8, opcode: u8, bytes: &[u8]) {
    if (provider != TcpIpGuid && provider != UdpIpGuid) || version == 0 || bytes.len() < 8 {
        return;
    }
    let dir = match opcode {
        10 | 26 => 0,
        11 | 27 => 1,
        _ => return,
    };
    let pid = u32::from_le_bytes(bytes[..4].try_into().unwrap());
    let size = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    if pid != 0 && size != 0 {
        map.entry(pid).or_default()[dir] += u64::from(size);
    }
}

unsafe extern "system" fn event(ptr: *mut EVENT_RECORD) {
    let Some(e) = ptr.as_ref() else { return };
    if e.EventHeader.ProviderId == ProcessGuid {
        if matches!(e.EventHeader.EventDescriptor.Opcode, 1 | 2) {
            crate::hw::policy::process_changed();
        }
        return;
    }
    if e.UserData.is_null() || e.UserDataLength < 8 || e.UserContext.is_null() {
        return;
    }
    // The consumer owns an Arc until ProcessTrace returns.
    let counters = &*e.UserContext.cast::<Counters>();
    let d = e.EventHeader.EventDescriptor;
    count(
        &mut counters.lock(),
        e.EventHeader.ProviderId,
        d.Version,
        d.Opcode,
        std::slice::from_raw_parts(e.UserData.cast(), 8),
    );
}

const NAME: &str = "Sysora-Traffic-v1\0";
const SESSION_ID: GUID = GUID::from_u128(0x0d73d122_f3be_4580_8791_62ec38946a91);
const MODE: u32 = EVENT_TRACE_SYSTEM_LOGGER_MODE | EVENT_TRACE_REAL_TIME_MODE;

#[repr(C)]
struct Properties {
    p: EVENT_TRACE_PROPERTIES,
    name: [u16; 512],
}
impl Properties {
    fn new() -> Self {
        let mut p = EVENT_TRACE_PROPERTIES::default();
        p.Wnode.BufferSize = size_of::<Self>() as u32;
        p.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        p.Wnode.ClientContext = 1;
        p.Wnode.Guid = SESSION_ID;
        p.LogFileMode = MODE;
        p.EnableFlags = EVENT_TRACE_FLAG_NETWORK_TCPIP | EVENT_TRACE_FLAG_PROCESS;
        p.FlushTimer = 1;
        p.LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
        Self { p, name: [0; 512] }
    }
}
// A kernel object disappears even on forced exit. ETW itself can outlive the
// process. Only a new exclusive owner may adopt our exact named network session.
struct Logger {
    handle: CONTROLTRACE_HANDLE,
    _lease: OwnedHandle,
}

fn matches_session(p: &EVENT_TRACE_PROPERTIES) -> bool {
    p.Wnode.Guid == SESSION_ID
        && p.LogFileMode & MODE == MODE
        && p.EnableFlags == (EVENT_TRACE_FLAG_NETWORK_TCPIP | EVENT_TRACE_FLAG_PROCESS)
        && p.LogFileNameOffset == 0
}

impl Logger {
    fn acquire(name: PCWSTR) -> Result<Self> {
        unsafe {
            let raw = CreateMutexW(None, false, windows::core::w!("Global\\Sysora.Traffic.v1"))?;
            let busy = GetLastError() == ERROR_ALREADY_EXISTS;
            let lease = OwnedHandle::from_raw_handle(raw.0);
            if busy {
                return Err(AppError::Other("带宽采集已由其他实例使用".into()));
            }
            let mut handle = CONTROLTRACE_HANDLE::default();
            let mut query = Properties::new();
            // Do not mistake input fields for session metadata on a partial query.
            query.p.Wnode.Guid = GUID::zeroed();
            query.p.LogFileMode = 0;
            query.p.EnableFlags = EVENT_TRACE_FLAG(0);
            let status = ControlTraceW(handle, name, &mut query.p, EVENT_TRACE_CONTROL_QUERY);
            if status == ERROR_WMI_INSTANCE_NOT_FOUND {
                let mut props = Properties::new();
                StartTraceW(&mut handle, name, &mut props.p).ok()?;
            } else {
                status.ok()?;
                handle.Value = query.p.Wnode.Anonymous1.HistoricalContext;
                if !matches_session(&query.p) || handle.Value == 0 {
                    return Err(AppError::Other("同名跟踪会话无法验证，已保留原会话".into()));
                }
            }
            Ok(Self {
                handle,
                _lease: lease,
            })
        }
    }
}

impl Drop for Logger {
    fn drop(&mut self) {
        let status = unsafe {
            ControlTraceW(
                self.handle,
                PCWSTR::null(),
                &mut Properties::new().p,
                EVENT_TRACE_CONTROL_STOP,
            )
        };
        if status.is_err() && status != ERROR_WMI_INSTANCE_NOT_FOUND {
            tracing::warn!(?status, "Failed to stop Sysora network trace");
        }
    }
}
struct Consumer(PROCESSTRACE_HANDLE);
impl Drop for Consumer {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseTrace(self.0);
        }
    }
}
const INTERVAL: Duration = Duration::from_secs(1);

struct Snapshot {
    traffic: Traffic,
    seconds: f64,
    rows: OnceLock<Vec<BandwidthProcess>>,
}

impl Snapshot {
    fn rows(&self) -> &[BandwidthProcess] {
        self.rows
            .get_or_init(|| leaders(&self.traffic, self.seconds))
    }
}

struct Session {
    _logger: Logger,
    reader: thread::JoinHandle<()>,
    counters: Arc<Counters>,
    window: SampleWindow,
}

struct SampleWindow {
    since: Instant,
    latest: Option<Arc<Snapshot>>,
}

impl SampleWindow {
    fn publish(&mut self, now: Instant, traffic: Traffic) {
        let elapsed = now.duration_since(self.since);
        self.since = now;
        // Discard an interval spanning a sleep or prolonged scheduler stall.
        self.latest = (elapsed < INTERVAL * 3).then(|| {
            Arc::new(Snapshot {
                traffic,
                seconds: elapsed.as_secs_f64(),
                rows: OnceLock::new(),
            })
        });
    }

    fn read(&self, now: Instant) -> Option<Arc<Snapshot>> {
        if now.duration_since(self.since) >= INTERVAL * 3 {
            return None;
        }
        self.latest.clone()
    }
}

struct Monitor {
    enabled: bool,
    session: Option<Session>,
    retry: Option<(Instant, IpcError)>,
}

static LIVE: Mutex<Monitor> = Mutex::new(Monitor {
    enabled: false,
    session: None,
    retry: None,
});

fn failure(error: &AppError) -> IpcError {
    let (code, message) = match error {
        AppError::Windows(e) if e.code().0 as u32 == 0x800705AA => (
            "ETW_RESOURCES",
            "Windows 跟踪资源不足，进程排行暂不可用。总网速不受影响。",
        ),
        AppError::Windows(e) if matches!(e.code().0 as u32, 0x80070005 | 0x80070522) => {
            ("ETW_ACCESS", "缺少系统跟踪权限，请检查管理员权限。")
        }
        AppError::Other(reason) => ("ETW_CONFLICT", reason.as_str()),
        _ => ("ETW_UNAVAILABLE", "无法启动进程流量采集，请稍后重试。"),
    };
    IpcError {
        code: code.into(),
        message: message.into(),
    }
}

impl Monitor {
    // Shared cooldown across WebViews, without a background retry timer.
    fn ensure(
        &mut self,
        now: Instant,
        create: impl FnOnce() -> Result<Session>,
    ) -> std::result::Result<(), IpcError> {
        if self.session.is_some() {
            return Ok(());
        }
        if let Some((until, err)) = &self.retry {
            if now < *until {
                return Err(err.clone());
            }
        }
        match create() {
            Ok(session) => {
                self.session = Some(session);
                self.retry = None;
                Ok(())
            }
            Err(error) => {
                let err = failure(&error);
                tracing::warn!(?error, "Cannot start bandwidth monitoring");
                self.retry = Some((now + Duration::from_secs(5), err.clone()));
                Err(err)
            }
        }
    }
}

pub(super) fn configure(enabled: bool) {
    let mut live = LIVE.lock();
    let enabled = enabled && !crate::app::is_shutting_down();
    if enabled == live.enabled {
        return;
    }
    live.enabled = enabled;
    if enabled {
        let _ = live.ensure(Instant::now(), start);
    } else {
        live.session = None;
        live.retry = None;
    }
}

fn start() -> Result<Session> {
    let mut name: Vec<u16> = NAME.encode_utf16().collect();
    let logger = Logger::acquire(PCWSTR(name.as_ptr()))?;
    let counters = Arc::new(Counters::default());
    let data = counters.clone();
    let mut file = EVENT_TRACE_LOGFILEW {
        LoggerName: PWSTR(name.as_mut_ptr()),
        Context: Arc::as_ptr(&data).cast_mut().cast(),
        ..Default::default()
    };
    file.Anonymous1.ProcessTraceMode =
        PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
    file.Anonymous2.EventRecordCallback = Some(event);
    let trace = unsafe { OpenTraceW(&mut file) };
    if trace.Value == u64::MAX {
        return Err(windows::core::Error::from_win32().into());
    }
    let consumer = Consumer(trace);
    let reader = thread::Builder::new().spawn(move || {
        unsafe {
            let _ = ProcessTrace(&[consumer.0], None, None);
        }
        drop((consumer, data, name));
    })?;
    // A rapid off/on can reuse an ETW handle. Only publish to our own session.
    let owner = Arc::downgrade(&counters);
    thread::Builder::new().spawn(move || loop {
        thread::sleep(INTERVAL);
        let mut live = LIVE.lock();
        let Some(s) = live.session.as_mut() else {
            break;
        };
        if owner.as_ptr() != Arc::as_ptr(&s.counters) {
            break;
        }
        if s.reader.is_finished() {
            live.session = None;
            break;
        }
        let traffic = std::mem::take(&mut *s.counters.lock());
        s.window.publish(Instant::now(), traffic);
    })?;
    Ok(Session {
        _logger: logger,
        reader,
        counters,
        window: SampleWindow {
            since: Instant::now(),
            latest: None,
        },
    })
}

pub(in crate::ipc::commands) fn process_name(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let result = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        result.ok()?;
        Some(
            String::from_utf16_lossy(&buf[..len as usize])
                .rsplit('\\')
                .next()?
                .to_owned(),
        )
    }
}

pub(super) fn sample() -> std::result::Result<Option<Vec<BandwidthProcess>>, IpcError> {
    let mut live = LIVE.lock();
    // A delayed IPC call must never restart a monitor disabled in settings.
    if !live.enabled || crate::app::is_shutting_down() {
        return Err(AppError::Invalid("带宽排行未开启".into()).into());
    }
    let Some(s) = live.session.as_ref() else {
        live.ensure(Instant::now(), start)?;
        return Ok(None);
    };
    if s.reader.is_finished() {
        live.session = None;
        return Err(IpcError {
            code: "ETW_UNAVAILABLE".into(),
            message: "网络事件采集已中断".into(),
        });
    }
    let latest = s.window.read(Instant::now());
    drop(live);
    Ok(latest.map(|snapshot| snapshot.rows().to_vec()))
}

fn leaders(map: &Traffic, seconds: f64) -> Vec<BandwidthProcess> {
    let mut rows: Vec<_> = map.iter().map(|(&pid, &bytes)| (pid, bytes)).collect();
    let mut result = Vec::new();
    for direction in 0..2 {
        rows.sort_unstable_by_key(|(_, v)| std::cmp::Reverse(v[direction]));
        for &(pid, bytes) in rows.iter().take(5) {
            if bytes[direction] == 0 || result.iter().any(|r: &BandwidthProcess| r.pid == pid) {
                continue;
            }
            result.push(BandwidthProcess {
                pid,
                name: process_name(pid).unwrap_or_else(|| format!("PID {pid}")),
                upload_bytes_per_sec: (bytes[0] as f64 / seconds).ceil() as u64,
                download_bytes_per_sec: (bytes[1] as f64 / seconds).ceil() as u64,
            });
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_to_adopt_an_unrelated_trace() {
        let mut props = Properties::new().p;
        assert!(matches_session(&props));
        props.Wnode.Guid = GUID::zeroed();
        assert!(!matches_session(&props));
        props.Wnode.Guid = SESSION_ID;
        props.EnableFlags = EVENT_TRACE_FLAG_PROCESS;
        assert!(!matches_session(&props));
        props.EnableFlags = EVENT_TRACE_FLAG_NETWORK_TCPIP | EVENT_TRACE_FLAG_PROCESS;
        props.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
        assert!(!matches_session(&props));
    }

    #[test]
    fn resource_exhaustion_is_distinct_and_throttled_across_panels() {
        use windows::core::{Error, HRESULT};
        let mut monitor = Monitor {
            enabled: true,
            session: None,
            retry: None,
        };
        let now = Instant::now();
        let fail = || Err(Error::from_hresult(HRESULT(0x800705AAu32 as i32)).into());
        assert_eq!(monitor.ensure(now, fail).unwrap_err().code, "ETW_RESOURCES");
        assert_eq!(
            monitor
                .ensure(now + INTERVAL, || panic!("duplicate start"))
                .unwrap_err()
                .code,
            "ETW_RESOURCES"
        );
        let denied = || Err(Error::from_hresult(HRESULT(0x80070005u32 as i32)).into());
        assert_eq!(
            monitor.ensure(now + INTERVAL * 5, denied).unwrap_err().code,
            "ETW_ACCESS"
        );
    }

    #[test]
    fn counts_tcp_udp_in_both_directions() {
        let mut map = Traffic::new();
        let data = [7, 0, 0, 0, 0, 1, 0, 0];
        for op in [10, 26, 11, 27, 12] {
            count(&mut map, TcpIpGuid, 2, op, &data);
        }
        count(&mut map, UdpIpGuid, 1, 11, &data);
        count(&mut map, UdpIpGuid, 0, 10, &data);
        count(&mut map, UdpIpGuid, 1, 10, &data[..7]);
        count(&mut map, GUID::zeroed(), 2, 10, &data);
        assert_eq!(map[&7], [512, 768]);
    }
    #[test]
    fn snapshots_are_shared_and_idle_intervals_are_empty() {
        let start = Instant::now();
        let mut window = SampleWindow {
            since: start,
            latest: None,
        };
        assert!(window.read(start).is_none());
        let tick = start + Duration::from_millis(1500);
        window.publish(tick, Traffic::from([(0, [1200, 600])]));
        let first = window.read(tick).unwrap();
        let second = window.read(tick + Duration::from_millis(50)).unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(first.rows()[0].upload_bytes_per_sec, 800);
        assert_eq!(second.rows()[0].download_bytes_per_sec, 400);
        window.publish(tick + INTERVAL, Traffic::new());
        assert!(window.read(tick + INTERVAL).unwrap().rows().is_empty());
        assert_eq!(first.rows()[0].upload_bytes_per_sec, 800);
    }

    #[test]
    fn sleeping_does_not_replay_stale_traffic() {
        let start = Instant::now();
        let mut window = SampleWindow {
            since: start,
            latest: None,
        };
        window.publish(start + INTERVAL, Traffic::from([(0, [1024, 0])]));
        let wake = start + INTERVAL * 60;
        assert!(window.read(wake).is_none());
        window.publish(wake, Traffic::from([(0, [512, 0])]));
        assert!(window.read(wake).is_none());
        window.publish(wake + INTERVAL, Traffic::from([(0, [0, 256])]));
        assert_eq!(
            window.read(wake + INTERVAL).unwrap().rows()[0].download_bytes_per_sec,
            256
        );
    }

    #[test]
    #[ignore = "requires system logger permission"]
    fn live_traffic() {
        configure(true);
        assert!(sample().unwrap().is_none());
        let receiver = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let sender = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        for _ in 0..10 {
            sender
                .send_to(&[0; 512], receiver.local_addr().unwrap())
                .unwrap();
        }
        // No panel reads during warmup. A settings change must not reset the interval.
        thread::sleep(Duration::from_millis(1200));
        configure(true);
        let rows = sample();
        let again = sample();
        configure(false);
        assert!(sample().is_err());
        let rows = rows.unwrap().unwrap();
        assert_eq!(rows.len(), again.unwrap().unwrap().len());
        eprintln!("traffic rows: {}", rows.len());
        assert!(rows
            .iter()
            .any(|r| r.pid == std::process::id() && r.upload_bytes_per_sec > 0));
    }
}
