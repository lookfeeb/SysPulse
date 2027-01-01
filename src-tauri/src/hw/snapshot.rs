use serde::{Deserialize, Serialize};

// Mirrors hw-helper/HwSnapshot.cs. Keep the two in sync.

#[derive(Debug, Clone, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SamplingHealth {
    pub sensor_ms: f64,
    pub storage_ms: f64,
    pub ports_ms: f64,
    pub anomalies: u32,
    pub bridge_ms: f64,
    pub frame_bytes: u32,
    pub sensor_interval_ms: u32,
    pub process_cpu: Option<f64>,
    pub working_set: u64,
    #[serde(skip)]
    #[specta(skip)]
    pub cpu_ticks: u64,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct HwSnapshot {
    #[serde(default)]
    pub storage_interval_ms: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub health: Option<SamplingHealth>,
    /// Local monotonic receipt time; never accepted from IPC or persisted.
    #[serde(skip)]
    #[specta(skip)]
    pub received_at: Option<std::time::Instant>,
    pub timestamp_ms: i64,
    #[serde(default)]
    pub sample_age_ms: u64,
    #[serde(default)]
    pub storage_age_ms: u64,
    pub cpu: Option<CpuHw>,
    #[serde(default)]
    #[specta(optional = false)]
    pub gpus: Vec<GpuHw>,
    pub memory: Option<MemoryHw>,
    #[serde(default)]
    #[specta(optional = false)]
    pub disks: Vec<DiskHw>,
    pub motherboard: Option<MotherboardHw>,
    #[serde(default)]
    #[specta(optional = false)]
    pub fans: Vec<FanHw>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CpuHw {
    pub name: String,
    pub package_temp_c: Option<f64>,
    #[serde(default)]
    #[specta(optional = false)]
    pub per_core_temps_c: Vec<Option<f64>>,
    #[serde(default)]
    #[specta(optional = false)]
    pub per_core_usage: Vec<Option<f64>>,
    pub total_usage: Option<f64>,
    pub frequency_mhz: Option<f64>,
    pub power_w: Option<f64>,
}

impl HwSnapshot {
    /// Account for time spent in the backend cache before handing data to a
    /// new UI subscriber. Reading the cache must not rejuvenate the sample.
    pub fn for_display(&self) -> Self {
        self.clone().into_display()
    }

    pub fn into_display(mut self) -> Self {
        let now = std::time::Instant::now();
        let elapsed = self.received_at.map_or(u64::MAX, |at| {
            now.saturating_duration_since(at)
                .as_millis()
                .min(u128::from(u64::MAX)) as u64
        });
        let snapshot = &mut self;
        snapshot.sample_age_ms = snapshot.sample_age_ms.saturating_add(elapsed);
        snapshot.storage_age_ms = snapshot.storage_age_ms.saturating_add(elapsed);
        if let Some(board) = &mut snapshot.motherboard {
            board.interfaces_age_ms = board.interfaces_age_ms.saturating_add(elapsed);
        }
        snapshot.received_at = Some(now);
        self
    }

    pub fn is_fresh(&self) -> bool {
        self.received_at.is_some_and(|at| {
            self.sample_age_ms
                .saturating_add(at.elapsed().as_millis().min(u128::from(u64::MAX)) as u64)
                <= 5000
        })
    }

    pub fn is_connected(&self) -> bool {
        self.received_at
            .is_some_and(|at| at.elapsed() <= std::time::Duration::from_secs(5))
    }
}

#[cfg(test)]
mod freshness_tests {
    use super::*;
    #[test]
    fn cached_snapshot_preserves_age_for_display_and_control() {
        let sample = HwSnapshot {
            received_at: Some(std::time::Instant::now() - std::time::Duration::from_secs(3)),
            sample_age_ms: 3000,
            storage_age_ms: 28000,
            ..Default::default()
        };
        let display = sample.for_display();
        assert!(display.sample_age_ms >= 6000);
        assert!(display.storage_age_ms >= 31000);
        assert!(!display.is_fresh());
        assert_eq!(sample.sample_age_ms, 3000);
        assert!(!HwSnapshot::default().for_display().is_fresh());
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GpuHw {
    pub index: u32,
    pub name: String,
    pub vendor: String,
    pub usage_percent: Option<f64>,
    pub mem_used_mb: Option<f64>,
    pub mem_total_mb: Option<f64>,
    pub temp_c: Option<f64>,
    pub power_w: Option<f64>,
    pub fan_rpm: Option<f64>,
    pub fan_pwm: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryHw {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub used_percent: f64,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
    #[serde(default)]
    #[specta(optional = false)]
    pub modules: Vec<MemoryModule>,
    pub frequency_mhz: Option<f64>,
    pub channels: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryModule {
    pub slot: String,
    pub capacity_bytes: u64,
    pub speed_mtps: Option<f64>,
    pub manufacturer: String,
    pub part_number: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DiskHw {
    pub index: u32,
    pub model: String,
    pub bus: String,
    pub temp_c: Option<f64>,
    pub health: String,
    pub read_bytes_per_sec: Option<f64>,
    pub write_bytes_per_sec: Option<f64>,
    pub total_bytes: u64,
    pub used_bytes: Option<u64>,
    pub identifier: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MotherboardHw {
    #[serde(default)]
    #[specta(optional = false)]
    pub interfaces: Vec<BoardInterface>,
    #[serde(default)]
    pub interfaces_age_ms: u64,
    pub vendor: String,
    pub model: String,
    pub super_io: Option<String>,
    #[serde(default)]
    #[specta(optional = false)]
    pub temperatures_c: Vec<NamedValue>,
    #[serde(default)]
    #[specta(optional = false)]
    pub voltages_v: Vec<NamedValue>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BoardInterface {
    #[serde(default)]
    #[specta(optional)]
    pub usb: Option<UsbInterfaceDetails>,
    pub id: String,
    pub name: String,
    pub kind: String,
    pub connector: Option<String>,
    pub supported_speed: Option<String>,
    pub current_speed: Option<String>,
    pub status: String,
    pub device: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UsbInterfaceDetails {
    pub logical_port_count: u32,
    pub user_connectable: Option<bool>,
    pub maximum_speed_source: Option<String>,
    pub device_capability: Option<String>,
    pub device_capability_source: Option<String>,
    pub topology_note: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct NamedValue {
    pub name: String,
    pub value: f64,
    #[serde(default)]
    #[specta(optional = false)]
    pub identifier: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FanHw {
    pub id: String,
    pub name: String,
    pub rpm: Option<f64>,
    pub pwm_percent: Option<f64>,
    pub controllable: bool,
}
