mod adaptive;

use crate::config::{schema::SamplingMode, ConfigManager};
use crate::hw::policy;
use crate::monitor::{MonitorRegistry, Snapshot};
use crate::storage::{TrafficDelta, WriterHandle};
use adaptive::{AdaptiveEngine, FAST_MS};
use chrono::NaiveDate;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, mpsc};
use tokio::time::{sleep_until, Instant as Tick};

fn deadline(start: Tick, period_ms: u64) -> Tick {
    start + Duration::from_millis(period_ms.max(1))
}

// Only advance the deadline. Counter reads need at least 200 ms between them.
fn expedite(next: &mut Tick, last: Tick, target_ms: u64) {
    *next = (*next).min(deadline(last, target_ms.max(250)));
}

#[cfg(test)]
mod interval_tests {
    use super::*;
    use futures_util::FutureExt;

    #[tokio::test]
    async fn shutdown_waits_for_the_sampler_to_finish() {
        let (shutdown_tx, mut rx) = mpsc::channel(1);
        let handle = SamplerHandle {
            shutdown_tx,
            bus: broadcast::channel(1).0,
        };
        let mut done = Box::pin(handle.shutdown());
        assert!(done.as_mut().now_or_never().is_none());
        assert_eq!(rx.recv().await, Some(()));
        assert!(done.as_mut().now_or_never().is_none());
        drop(rx);
        done.await;
    }

    #[tokio::test]
    async fn initial_and_reconfigured_timers_wait_for_their_period() {
        for milliseconds in [500, 1250, 5000] {
            let start = Tick::now();
            let next = deadline(start, milliseconds);
            assert_eq!(next - start, Duration::from_millis(milliseconds));
            assert!(Box::pin(sleep_until(next)).now_or_never().is_none());
        }
    }

    #[tokio::test]
    async fn demand_only_advances_a_deadline_and_coalesces_bursts() {
        let last = Tick::now() - Duration::from_millis(600);
        let mut next = last + Duration::from_secs(2);
        expedite(&mut next, last, 500);
        expedite(&mut next, last, 1000);
        assert_eq!(next, last + Duration::from_millis(500));
        tokio::time::timeout(Duration::from_millis(200), sleep_until(next))
            .await
            .unwrap();
        let last = Tick::now();
        next = last + Duration::from_secs(2);
        expedite(&mut next, last, 0);
        assert_eq!(next, last + Duration::from_millis(250));
        assert!(Box::pin(sleep_until(next)).now_or_never().is_none());
    }
}

#[derive(Clone)]
pub struct SamplerHandle {
    shutdown_tx: mpsc::Sender<()>,
    pub bus: broadcast::Sender<Snapshot>,
}

impl SamplerHandle {
    pub async fn shutdown(&self) {
        let _ = self.shutdown_tx.send(()).await;
        // The receiver is dropped only after the last observe/send_delta finishes.
        self.shutdown_tx.closed().await;
    }
    pub fn subscribe(&self) -> broadcast::Receiver<Snapshot> {
        self.bus.subscribe()
    }
}

fn sample_interval(
    cfg: &crate::config::AppConfig,
    engine: &mut AdaptiveEngine,
    now: Instant,
    snap: &Snapshot,
) -> u64 {
    let total = &snap.network.total;
    let traffic = total
        .bytes_recv_per_sec
        .saturating_add(total.bytes_sent_per_sec);
    let cpu = snap.cpu.usage_percent;
    policy::observe(cpu, traffic);
    let adaptive = if cfg.general.mode() == SamplingMode::Smart {
        engine.update(now, cpu, traffic)
    } else {
        FAST_MS
    };
    policy::system_ms(cfg, adaptive)
}

pub fn spawn(config: Arc<ConfigManager>, writer: WriterHandle) -> SamplerHandle {
    let (shutdown_tx, mut shutdown_rx) = mpsc::channel(8);
    let (bus_tx, _) = broadcast::channel::<Snapshot>(32);
    let bus_for_task = bus_tx.clone();
    let mut cfg_rx = config.subscribe();

    tauri::async_runtime::spawn(async move {
        let initial_cfg = config.snapshot();
        let mut registry = match tokio::task::spawn_blocking({
            let cfg = initial_cfg.clone();
            move || MonitorRegistry::build(&cfg)
        })
        .await
        .unwrap()
        {
            Ok(r) => r,
            Err(e) => {
                tracing::error!(?e, "failed to build collectors");
                return;
            }
        };
        let mut current_cfg = initial_cfg;
        let mut last_sample = Tick::now();
        let mut adaptive_engine = AdaptiveEngine::new(last_sample.into_std());

        // Per-luid prev totals to compute deltas for persistence (separate from
        // per-second rate computation in the collector).
        let mut delta_tracker = TrafficDeltaTracker::new();

        // Immediately perform first sample so UI gets data ASAP (don't wait for first tick),
        // and initialize persistence baselines so the next sample records real deltas.
        let mut next = {
            let now = last_sample.into_std();
            let snap = registry.sample(now, &current_cfg);
            let interval = sample_interval(&current_cfg, &mut adaptive_engine, now, &snap);
            delta_tracker.observe(&snap, &writer).await;
            let _ = bus_for_task.send(snap);
            deadline(last_sample, interval)
        };

        loop {
            tokio::select! {
                _ = policy::SYSTEM_WAKE.notified() => {
                    let mut demand = policy::wake_ms(&current_cfg);
                    if policy::take_system_refresh() {
                        registry.invalidate_memory();
                        adaptive_engine = AdaptiveEngine::new(Instant::now());
                        demand = 250;
                    }
                    expedite(&mut next, last_sample, demand);
                }
                _ = sleep_until(next) => {
                    last_sample = Tick::now();
                    let now = last_sample.into_std();
                    let snap = registry.sample(now, &current_cfg);
                    let target = sample_interval(&current_cfg, &mut adaptive_engine, now, &snap);
                    next = deadline(last_sample, target);
                    delta_tracker.observe(&snap, &writer).await;

                    let _ = bus_for_task.send(snap);
                }
                change = cfg_rx.recv() => {
                    let new_cfg = match change {
                        Ok(cfg) => cfg,
                        Err(broadcast::error::RecvError::Lagged(_)) => {
                            cfg_rx = config.subscribe();
                            config.snapshot()
                        },
                        Err(broadcast::error::RecvError::Closed) => break,
                    };
                    if current_cfg.general != new_cfg.general {
                        let now = Tick::now();
                        adaptive_engine = AdaptiveEngine::new(now.into_std());
                        next = deadline(now, policy::system_ms(&new_cfg, FAST_MS));
                    } else if current_cfg.network != new_cfg.network && new_cfg.general.mode() == SamplingMode::Smart {
                        // A different set of interfaces has a different throughput baseline.
                        adaptive_engine = AdaptiveEngine::new(Instant::now());
                        expedite(&mut next, last_sample, FAST_MS);
                    }
                    if let Err(e) = registry.reconfigure(&new_cfg) {
                        tracing::warn!(?e, "registry reconfigure failed");
                    }
                    current_cfg = new_cfg;
                }
                Some(()) = shutdown_rx.recv() => {
                    tracing::info!("sampler shutdown");
                    break;
                }
                else => { break; }
            }
        }
    });

    SamplerHandle {
        shutdown_tx,
        bus: bus_tx,
    }
}

#[derive(Debug, Clone, Copy)]
struct PrevTrafficTotal {
    recv: u64,
    sent: u64,
    date_local: NaiveDate,
}

struct TrafficDeltaTracker {
    prev_totals: HashMap<u64, PrevTrafficTotal>,
    last_date: Option<NaiveDate>,
}

impl TrafficDeltaTracker {
    fn new() -> Self {
        Self {
            prev_totals: HashMap::new(),
            last_date: None,
        }
    }

    async fn observe(&mut self, snap: &Snapshot, writer: &WriterHandle) {
        let today = chrono::Local::now().date_naive();
        let date_changed = self.last_date.is_some_and(|date| date != today);
        let mut seen = std::collections::HashSet::new();

        for iface in &snap.network.interfaces {
            seen.insert(iface.luid);
            let recv = iface.accepted_bytes_recv_total;
            let sent = iface.accepted_bytes_sent_total;
            let prev = self.prev_totals.get(&iface.luid).copied();

            if let Some(prev) = prev {
                let drecv = recv.saturating_sub(prev.recv);
                let dsent = sent.saturating_sub(prev.sent);
                if drecv > 0 || dsent > 0 {
                    writer
                        .send_delta(TrafficDelta {
                            luid: iface.luid,
                            date_local: prev.date_local,
                            bytes_recv: drecv,
                            bytes_sent: dsent,
                        })
                        .await;
                }
            }

            self.prev_totals.insert(
                iface.luid,
                PrevTrafficTotal {
                    recv,
                    sent,
                    date_local: today,
                },
            );
        }

        self.prev_totals.retain(|luid, _| seen.contains(luid));
        self.last_date = Some(today);

        if date_changed {
            if let Err(error) = writer.flush().await {
                tracing::warn!(?error, "traffic flush failed; pending deltas retained");
            }
        }
    }
}
