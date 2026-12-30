//! One live system logger, owned exclusively by this overlay. Only PID and
//! byte counts leave the callback. Dropped requests expire after five seconds.
use super::BandwidthProcess;
use crate::error::{AppError, Result};
use parking_lot::Mutex;
use std::{
    collections::HashMap,
    mem::size_of,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::{GUID, PCWSTR, PWSTR},
    Win32::{
        Foundation::CloseHandle,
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
        p.Wnode.Guid = GUID::from_u128(uuid::Uuid::new_v4().as_u128());
        p.LogFileMode = EVENT_TRACE_SYSTEM_LOGGER_MODE | EVENT_TRACE_REAL_TIME_MODE;
        p.EnableFlags = EVENT_TRACE_FLAG_NETWORK_TCPIP;
        p.FlushTimer = 1;
        p.LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
        Self { p, name: [0; 512] }
    }
}
struct Logger(CONTROLTRACE_HANDLE);
impl Drop for Logger {
    fn drop(&mut self) {
        unsafe {
            let _ = ControlTraceW(
                self.0,
                PCWSTR::null(),
                &mut Properties::new().p,
                EVENT_TRACE_CONTROL_STOP,
            );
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
struct Session {
    _logger: Logger,
    reader: thread::JoinHandle<()>,
    counters: Arc<Counters>,
    since: Instant,
}
static LIVE: Mutex<Option<Session>> = Mutex::new(None);

pub(super) fn stop() {
    LIVE.lock().take();
}

fn start() -> Result<Session> {
    let mut name: Vec<u16> = format!("SysPulse-Traffic-{}\0", uuid::Uuid::new_v4())
        .encode_utf16()
        .collect();
    let mut handle = CONTROLTRACE_HANDLE::default();
    let mut props = Properties::new();
    unsafe {
        StartTraceW(&mut handle, PCWSTR(name.as_ptr()), &mut props.p).ok()?;
    }
    let logger = Logger(handle);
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
    thread::Builder::new().spawn(move || loop {
        thread::sleep(Duration::from_secs(1));
        let mut live = LIVE.lock();
        let Some(s) = live.as_ref() else { break };
        if s._logger.0 != handle {
            break;
        }
        if s.since.elapsed() >= Duration::from_secs(5) || s.reader.is_finished() {
            live.take();
            break;
        }
    })?;
    Ok(Session {
        _logger: logger,
        reader,
        counters,
        since: Instant::now(),
    })
}

fn process_name(pid: u32) -> Option<String> {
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

pub(super) fn sample() -> Result<Option<Vec<BandwidthProcess>>> {
    let mut live = LIVE.lock();
    if crate::app::is_shutting_down() {
        return Err(AppError::Other("正在退出".into()));
    }
    let Some(s) = live.as_mut() else {
        *live = Some(start()?);
        return Ok(None);
    };
    if s.reader.is_finished() {
        live.take();
        return Err(AppError::Other("网络事件采集已中断".into()));
    }
    let seconds = s.since.elapsed().as_secs_f64();
    if seconds < 1.0 {
        return Ok(None);
    }
    let map = std::mem::take(&mut *s.counters.lock());
    s.since = Instant::now();
    drop(live);
    let mut rows: Vec<_> = map.into_iter().collect();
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
    Ok(Some(result))
}

#[cfg(test)]
mod tests {
    use super::*;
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
    #[ignore = "requires system logger permission"]
    fn live_traffic() {
        assert!(sample().unwrap().is_none());
        let receiver = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let sender = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        for _ in 0..10 {
            sender
                .send_to(&[0; 512], receiver.local_addr().unwrap())
                .unwrap();
        }
        thread::sleep(Duration::from_secs(2));
        let rows = sample();
        stop();
        let rows = rows.unwrap().unwrap();
        eprintln!("traffic rows: {}", rows.len());
        assert!(rows
            .iter()
            .any(|r| r.pid == std::process::id() && r.upload_bytes_per_sec > 0));
    }
}
