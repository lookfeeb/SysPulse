use std::time::{Duration, Instant};

pub(super) const FAST_MS: u64 = 500;
const HOLD: Duration = Duration::from_secs(4);
const ACTIVE_BYTES_PER_SEC: u64 = 256_000;
const BASELINE_HALF_LIFE_S: f64 = 8.0;

#[derive(Clone, Copy)]
struct Load {
    cpu: f64,
    bytes_per_sec: f64,
}

impl Load {
    // Require both a rise per second and a departure from the recent level.
    // Floors reject idle noise. Caps keep a busy baseline from hiding a spike.
    fn rising(self, prev: Self, baseline: Self, seconds: f64) -> bool {
        let cpu_jump = (baseline.cpu * 0.5).clamp(15., 30.);
        let net_jump = baseline
            .bytes_per_sec
            .clamp(ACTIVE_BYTES_PER_SEC as f64, 2_000_000.);
        (self.cpu - prev.cpu >= 10. * seconds && self.cpu - baseline.cpu >= cpu_jump)
            || (self.bytes_per_sec - prev.bytes_per_sec >= 120_000. * seconds
                && self.bytes_per_sec - baseline.bytes_per_sec >= net_jump)
    }

    fn high(self) -> bool {
        self.cpu >= 85.
            || self.bytes_per_sec >= 10_000_000.
            || (self.cpu >= 60. && self.bytes_per_sec >= 5_000_000.)
    }
}

pub(super) struct AdaptiveEngine {
    previous: Option<(Instant, Load)>,
    baseline: Load,
    fast_until: Instant,
    normal_until: Instant,
}

impl AdaptiveEngine {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            previous: None,
            baseline: Load {
                cpu: 0.,
                bytes_per_sec: 0.,
            },
            fast_until: now + HOLD,
            normal_until: now + HOLD + HOLD,
        }
    }

    pub(super) fn update(&mut self, now: Instant, cpu: f32, traffic: u64) -> u64 {
        let load = Load {
            cpu: if cpu.is_finite() {
                cpu.clamp(0., 100.) as f64
            } else {
                0.
            },
            bytes_per_sec: traffic as f64,
        };
        let rising = match self.previous.replace((now, load)) {
            Some((at, prev)) => {
                let seconds = now.saturating_duration_since(at).as_secs_f64();
                let rising = load.rising(prev, self.baseline, seconds);
                // Use elapsed time so changing cadence doesn't change the filter.
                let alpha = 1. - (-seconds / BASELINE_HALF_LIFE_S).exp2();
                self.baseline.cpu += alpha * (load.cpu - self.baseline.cpu);
                self.baseline.bytes_per_sec +=
                    alpha * (load.bytes_per_sec - self.baseline.bytes_per_sec);
                rising
            }
            None => {
                self.baseline = load;
                false
            }
        };

        if rising || load.high() {
            self.fast_until = now + HOLD;
            self.normal_until = self.fast_until + HOLD;
        }
        if now < self.fast_until {
            return FAST_MS;
        }
        if load.cpu >= 20. || traffic >= ACTIVE_BYTES_PER_SEC {
            self.normal_until = now + HOLD;
        }
        if now < self.normal_until {
            1000
        } else {
            2000
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settled(cpu: f32, traffic: u64) -> (AdaptiveEngine, Instant) {
        let start = Instant::now();
        let mut engine = AdaptiveEngine::new(start);
        for second in 0..=10 {
            engine.update(start + Duration::from_secs(second), cpu, traffic);
        }
        (engine, start + Duration::from_secs(10))
    }

    #[test]
    fn a_single_signal_can_trigger_and_sustain_fast_sampling() {
        for (cpu, traffic) in [(95., 0), (2., 10_000_000), (60., 5_000_000)] {
            let (mut engine, t) = settled(3., 0);
            for second in 2..=30 {
                assert_eq!(
                    engine.update(t + Duration::from_secs(second), cpu, traffic),
                    500
                );
            }
        }
    }

    #[test]
    fn burst_restarts_hold_then_returns_to_idle_in_two_steps() {
        let (mut engine, t) = settled(5., 0);
        for (ms, cpu, traffic, expected) in [
            (2000, 30., 0, 500),
            (2500, 5., 0, 500),
            (5000, 5., 400_000, 500),
            (8999, 5., 0, 500),
            (9000, 5., 0, 1000),
            (12999, 5., 0, 1000),
            (13000, 5., 0, 2000),
        ] {
            assert_eq!(
                engine.update(t + Duration::from_millis(ms), cpu, traffic),
                expected
            );
        }
    }

    #[test]
    fn noise_is_ignored_and_thresholds_follow_the_baseline() {
        let (mut idle, t) = settled(3., 0);
        for (i, traffic) in [371, 23_413, 106_067, 3138, 164_581, 1002, 143_414, 206_845]
            .into_iter()
            .enumerate()
        {
            assert_eq!(
                idle.update(t + Duration::from_millis((i as u64 + 1) * 500), 5., traffic),
                2000
            );
        }
        let (mut quiet, t) = settled(3., 0);
        assert_eq!(quiet.update(t + Duration::from_secs(2), 3., 320_000), 500);
        let (mut busy, t) = settled(45., 1_000_000);
        assert_eq!(
            busy.update(t + Duration::from_secs(1), 63., 1_220_000),
            1000
        );
        assert_eq!(busy.update(t + Duration::from_secs(2), 64., 2_500_000), 500);
    }

    #[test]
    fn the_same_rise_over_a_longer_gap_is_not_a_spike() {
        for (cpu, traffic) in [(22., 0), (4., 320_000)] {
            let (mut engine, t) = settled(4., 0);
            assert_eq!(engine.update(t + Duration::from_secs(1), cpu, traffic), 500);
            let (mut engine, t) = settled(4., 0);
            assert_ne!(engine.update(t + Duration::from_secs(3), cpu, traffic), 500);
        }
    }

    #[test]
    fn baseline_half_life_is_independent_of_sampling_cadence() {
        for step in [500, 1000, 2000] {
            let (mut engine, t) = settled(0., 0);
            for i in 1..=8000 / step {
                engine.update(t + Duration::from_millis(step * i), 40., 2_000_000);
            }
            assert!((engine.baseline.cpu - 20.).abs() < 1e-6);
            assert!((engine.baseline.bytes_per_sec - 1_000_000.).abs() < 1e-6);
        }
    }

    #[test]
    fn moderate_load_does_not_flap_at_the_idle_boundary() {
        let (mut engine, t) = settled(21., 0);
        for second in 1..=10 {
            let cpu = if second % 2 == 0 { 20. } else { 19. };
            assert_eq!(engine.update(t + Duration::from_secs(second), cpu, 0), 1000);
        }
        assert_eq!(engine.update(t + Duration::from_secs(14), 5., 0), 2000);
    }
}
