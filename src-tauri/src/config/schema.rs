use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum OverlayItem {
    NetDown,
    NetUp,
    Cpu,
    CpuFreq,
    Mem,
    DiskRead,
    DiskWrite,
    Gpu,
    CpuTemp,
    GpuTemp,
    GpuUsage,
    DiskTemp,
    FanRpm,
    MbTemp,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum NetworkMonitorMode {
    All,
    Specified,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, specta::Type)]
#[serde(default, rename_all = "camelCase")]
pub struct GeneralConfig {
    pub sample_interval_ms: u32,
    /// When true, the sampler dynamically adjusts the interval based on system activity.
    /// Active (CPU>50% or net>1MB/s) → 500ms, idle → 2000ms.
    /// The `sample_interval_ms` field is ignored when adaptive is enabled.
    pub adaptive_interval: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            sample_interval_ms: 1000,
            adaptive_interval: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, specta::Type)]
#[serde(default, rename_all = "camelCase")]
pub struct OverlayConfig {
    pub desktop: bool,
    pub fold_tray: bool,
    pub manage_banners: bool,
    pub coding_hooks: bool,
    pub tray_pins: Vec<String>,
    /// Leave these pinned apps in their original Windows tray positions.
    pub keep_tray_icons: Vec<String>,
    pub windows_notifications: bool,
    pub coding_notifications: bool,
    pub quiet_island: bool,
    pub quiet_until: u32,
    pub notice_duration_ms: u32,
    pub private_previews: bool,
    pub muted_sources: Vec<String>,
    pub anchor: Option<IslandAnchor>,
    pub items: Vec<OverlayItem>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum IslandEdge {
    Top,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct IslandAnchor {
    pub edge: IslandEdge,
    // Physical monitor center and relative position in ten-thousandths.
    pub monitor_x: i32,
    pub monitor_y: i32,
    pub offset: u16,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            desktop: false,
            fold_tray: true,
            manage_banners: false,
            coding_hooks: false,
            tray_pins: vec![],
            keep_tray_icons: vec![],
            windows_notifications: false,
            coding_notifications: false,
            quiet_island: false,
            quiet_until: 0,
            notice_duration_ms: 4800,
            private_previews: false,
            muted_sources: vec![],
            anchor: None,
            items: vec![
                OverlayItem::NetDown,
                OverlayItem::NetUp,
                OverlayItem::Cpu,
                OverlayItem::Mem,
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, specta::Type)]
#[serde(default, rename_all = "camelCase")]
pub struct NetworkConfig {
    pub monitor_mode: NetworkMonitorMode,
    pub monitor_interfaces: Vec<String>,
    pub include_loopback: bool,
    pub include_virtual: bool,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            monitor_mode: NetworkMonitorMode::All,
            monitor_interfaces: vec![],
            include_loopback: false,
            include_virtual: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, specta::Type)]
#[serde(default, rename_all = "camelCase")]
pub struct HistoryConfig {
    pub retain_days: u32,
}

impl Default for HistoryConfig {
    fn default() -> Self {
        Self { retain_days: 400 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, specta::Type)]
#[serde(default, rename_all = "camelCase")]
pub struct AppConfig {
    pub schema_version: u32,
    pub general: GeneralConfig,
    pub overlay: OverlayConfig,
    pub network: NetworkConfig,
    pub history: HistoryConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            general: GeneralConfig::default(),
            overlay: OverlayConfig::default(),
            network: NetworkConfig::default(),
            history: HistoryConfig::default(),
        }
    }
}

pub const CURRENT_SCHEMA_VERSION: u32 = 4;
