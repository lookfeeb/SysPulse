use crate::hw::client::{HelperStatus, HwClient, HwClientError};
use crate::hw::snapshot::HwSnapshot;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, mpsc};
use tokio::time::{sleep_until, Instant};

fn next_sample_delay(failures: u32) -> Duration {
    Duration::from_secs(1u64 << failures.min(3))
}

#[derive(Clone)]
pub struct HwSamplerHandle {
    shutdown_tx: mpsc::Sender<()>,
    pub bus: broadcast::Sender<HwSnapshot>,
}

impl HwSamplerHandle {
    pub async fn shutdown(&self) {
        let _ = self.shutdown_tx.send(()).await;
    }
    pub fn subscribe(&self) -> broadcast::Receiver<HwSnapshot> {
        self.bus.subscribe()
    }
}

/// Ask the helper for a snapshot at the current sensor cadence
/// and broadcast successful samples to subscribers. Failures are
/// reported through helper status/logs and do not overwrite the last good UI
/// snapshot with empty data.
pub fn spawn(
    client: Arc<HwClient>,
    config: Arc<crate::config::ConfigManager>,
    fans: super::FanControlManager,
) -> HwSamplerHandle {
    let (shutdown_tx, mut shutdown_rx) = mpsc::channel::<()>(8);
    let (bus_tx, _) = broadcast::channel::<HwSnapshot>(16);
    let bus_clone = bus_tx.clone();
    let mut status_rx = client.watch_status();

    tauri::async_runtime::spawn(async move {
        use super::policy;
        let mut changes = config.subscribe();
        let mut cfg = config.snapshot();
        let mut hot = false;
        let mut previous = None;
        let mut previous_disk_ms = 3000;
        let mut pending_refresh = 0;
        let cores = std::thread::available_parallelism().map_or(1, usize::from) as f64;
        let mut next = Instant::now();
        let mut consecutive_failures: u32 = 0;

        loop {
            tokio::select! {
                _ = sleep_until(next), if client.status() == HelperStatus::Running => {
                    status_rx.borrow_and_update();
                    let flags = policy::plan(&cfg, hot || fans.is_active()) | pending_refresh;
                    // A busy queue or timeout must not lose a one-shot hotplug or
                    // resume. Retry just those bits, using the latest page and mode.
                    pending_refresh = flags & (policy::REFRESH | policy::DEVICES);
                    let started = Instant::now();
                    let mut interval = policy::sensor_ms(flags);
                    match client.snapshot_with_plan(flags.into()).await {
                        Ok(mut snap) => {
                            pending_refresh = 0;
                            // Shortening the schedule wakes an asynchronous disk read.
                            // The frame already in the mailbox belongs to the old period.
                            let disk_ms = snap.storage_interval_ms;
                            snap.storage_interval_ms = disk_ms.max(previous_disk_ms);
                            previous_disk_ms = disk_ms;
                            if let Some(temp) = super::fan_control::max_control_temperature(&snap) {
                                hot = temp >= if hot { 68. } else { 75. };
                            }
                            if hot || flags & (policy::REFRESH | policy::DEVICES) != 0 { interval = 1000; }
                            if flags & policy::DIAGNOSTICS == 0 {
                                snap.health = None;
                                previous = None;
                            } else if let Some(info) = &mut snap.health {
                                info.bridge_ms = started.elapsed().as_secs_f64() * 1000.;
                                info.sensor_interval_ms = policy::sensor_ms(flags);
                                info.process_cpu = cpu_percent(&mut previous, Instant::now(), info.cpu_ticks, cores);
                            }
                            consecutive_failures = 0;
                            let _ = bus_clone.send(snap);
                        }
                        Err(HwClientError::NotRunning) => {
                            // The supervisor owns exit/restart diagnostics. A process
                            // can exit between the readiness check and this request.
                            consecutive_failures = 0;
                        }
                        Err(e) => {
                            consecutive_failures = consecutive_failures.saturating_add(1);
                            // Throttle the warn so we don't spam the log.
                            if consecutive_failures <= 3 || consecutive_failures % 30 == 0 {
                                tracing::warn!("hw snapshot failed (#{consecutive_failures}): {e}");
                            }
                        }
                    }
                    // Rest after completion: slow hardware never causes catch-up bursts.
                    next = Instant::now() + if consecutive_failures == 0 {
                        Duration::from_millis(interval.into())
                    } else {
                        next_sample_delay(consecutive_failures)
                    };
                }
                _ = policy::WAKE.notified(), if consecutive_failures == 0 => {
                    // Coalesce device broadcasts; do not starve the regular tick.
                    next = next.min(Instant::now() + Duration::from_millis(250));
                }
                change = changes.recv() => {
                    cfg = match change {
                        Ok(value) => value,
                        Err(broadcast::error::RecvError::Lagged(_)) => {
                            changes = config.subscribe();
                            config.snapshot()
                        }
                        Err(broadcast::error::RecvError::Closed) => break,
                    };
                    if consecutive_failures == 0 {
                        next = next.min(Instant::now() + Duration::from_millis(250));
                    }
                }
                changed = status_rx.changed() => {
                    if changed.is_err() { break; }
                    // Readiness wakes the first sample immediately, including after
                    // a restart; startup time is not counted as sampling failures.
                    status_rx.borrow_and_update();
                    consecutive_failures = 0;
                    next = Instant::now();
                }
                _ = shutdown_rx.recv() => {
                    break;
                }
                else => { break; }
            }
        }
    });

    HwSamplerHandle {
        shutdown_tx,
        bus: bus_tx,
    }
}

fn cpu_percent(
    previous: &mut Option<(Instant, u64)>,
    now: Instant,
    ticks: u64,
    cores: f64,
) -> Option<f64> {
    if ticks == 0 {
        *previous = None;
        return None;
    }
    let (last, old) = previous.replace((now, ticks))?;
    let elapsed = now.saturating_duration_since(last).as_secs_f64();
    let delta = ticks.checked_sub(old)?;
    (elapsed > 0.).then(|| (delta as f64 / 100_000. / elapsed / cores).min(100.))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore = "real CPU, network and hardware samplers, private runtime, no fan writes"]
    async fn real_sampling_modes_and_page_demand() {
        use crate::{
            config::ConfigManager,
            hw::{policy, FanControlManager},
            storage,
        };
        use serde_json::json;
        let path =
            std::env::temp_dir().join(format!("sysora-demand-{}.toml", uuid::Uuid::new_v4()));
        let cfg = ConfigManager::load(path.clone()).unwrap();
        cfg.apply_patch(json!({"overlay":{"hardwareAlerts":true}}))
            .unwrap();
        let pool = r2d2::Pool::builder()
            .max_size(1)
            .build(r2d2_sqlite::SqliteConnectionManager::memory())
            .unwrap();
        storage::migrations::migrate(&pool.get().unwrap()).unwrap();
        let writer = storage::spawn_writer(Arc::new(pool));
        let stats = crate::sampler::spawn(cfg.clone(), writer);
        let client = Arc::new(HwClient::new(
            std::env::var("HW_NATIVE_DIR").unwrap().into(),
        ));
        let sampler = spawn(client.clone(), cfg.clone(), FanControlManager::new());
        let mut hw = sampler.subscribe();
        client.start();
        let result = tokio::time::timeout(Duration::from_secs(75), async {
            // The first frame after changing cadence can still be from the old schedule.
            let background = loop {
                let s = hw.recv().await.unwrap();
                if s.memory.is_some() && s.is_fresh() { break s; }
            };
            assert!(background.health.is_none());
            assert_eq!(background.storage_interval_ms,15000);
            policy::page(r#""hardware""#);
            let live = loop {
                let s = hw.recv().await.unwrap();
                if s.health.as_ref().is_some_and(|h|h.process_cpu.is_some()) && s.storage_interval_ms==3000 { break s; }
            };
            let diag=live.health.as_ref().unwrap();
            assert_eq!(diag.sensor_interval_ms,1000);
            assert!(diag.working_set>0 && live.is_fresh());
            println!("hardware page: {} ms, storage {} ms, CPU present {}, GPUs {}, disks {}, fans {}, frame {} B",
                diag.sensor_interval_ms,live.storage_interval_ms,live.cpu.is_some(),live.gpus.len(),live.disks.len(),live.fans.len(),diag.frame_bytes);
            for (mode,ms) in [("smart",500),("eco",1000),("realtime",500),("manual",1250)] {
                let mut cpu=stats.subscribe();
                cfg.apply_patch(json!({"general":{"samplingMode":mode,"sampleIntervalMs":1250}})).unwrap();
                let mut consecutive=0;
                while consecutive<2 {
                    let sample=cpu.recv().await.unwrap();
                    let period=sample.network.sample_interval_ms;
                    println!("{mode} measured {period} ms");
                    if period.abs_diff(ms) < 150 {consecutive+=1;} else {consecutive=0;}
                }
            }
            // Allow two PDH samples and asynchronous metadata discovery before inspecting storage.
            if let Ok(out)=std::env::var("HW_NATIVE_JSON") {
                let frame = hw.recv().await.unwrap();
                println!("settled: {} disks, {} with read and write rates", frame.disks.len(),
                    frame.disks.iter().filter(|d| d.read_bytes_per_sec.is_some() && d.write_bytes_per_sec.is_some()).count());
                std::fs::write(out,serde_json::to_vec(&frame).unwrap()).unwrap();
            }
            cfg.apply_patch(json!({"general":{"samplingMode":"eco"}})).unwrap();
            policy::page(r#""other""#);
            loop {
                let s = hw.recv().await.unwrap();
                if s.health.is_none() && s.storage_interval_ms==15000 {break;}
            }
            println!("left hardware page: storage 15000 ms, diagnostics disabled");

            // Observe past both smart holds. Real background activity can keep
            // the machine busy, so only assert the supported cadence bands.
            let mut cpu = stats.subscribe();
            cfg.apply_patch(json!({"general":{"samplingMode":"smart"}})).unwrap();
            let start = Instant::now();
            cpu.recv().await.unwrap(); // may straddle the mode change
            while start.elapsed() < Duration::from_secs(20) {
                let sample = cpu.recv().await.unwrap();
                let period = sample.network.sample_interval_ms;
                println!("smart background {period} ms, CPU {:.1}%, traffic {} B/s",
                    sample.cpu.usage_percent, sample.network.total.bytes_sent_per_sec
                        .saturating_add(sample.network.total.bytes_recv_per_sec));
                assert!([500, 1000, 2000].iter().any(|ms| period.abs_diff(*ms) < 150));
            }
            policy::page(r#""dashboard""#);
            for _ in 0..3 {
                let period = cpu.recv().await.unwrap().network.sample_interval_ms;
                println!("smart dashboard {period} ms");
                assert!(period.abs_diff(500) < 150 || period.abs_diff(1000) < 150);
            }
            policy::page(r#""other""#);
        }).await;
        stats.shutdown().await;
        sampler.shutdown().await;
        tokio::time::timeout(Duration::from_secs(10), client.shutdown())
            .await
            .unwrap();
        std::fs::remove_file(path).unwrap();
        result.unwrap();
    }

    #[test]
    fn normalized_process_cpu_resets_after_a_gap() {
        let mut last = None;
        let t = Instant::now();
        assert_eq!(cpu_percent(&mut last, t, 100, 4.), None);
        assert_eq!(
            cpu_percent(&mut last, t + Duration::from_secs(2), 10_000_100, 4.),
            Some(12.5)
        );
        assert_eq!(cpu_percent(&mut last, t, 0, 4.), None);
        assert_eq!(cpu_percent(&mut last, t, 200, 4.), None);
    }
    #[test]
    fn failed_collection_backs_off_with_a_bound_and_success_resets() {
        assert_eq!(next_sample_delay(0), Duration::from_secs(1));
        assert_eq!(next_sample_delay(1), Duration::from_secs(2));
        assert_eq!(next_sample_delay(2), Duration::from_secs(4));
        assert_eq!(next_sample_delay(u32::MAX), Duration::from_secs(8));
    }
}
