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
    pub hide_fullscreen: bool,
    pub wheel_volume: bool,
    pub hover_trends: bool,
    pub hover_apps: bool,
    pub overview_sections: Vec<String>,
    pub music_spectrum: bool,
    #[serde(default)]
    #[specta(optional)]
    pub island_options: std::collections::BTreeMap<String, String>,
    pub dock_preview: bool,
    pub auto_retract: bool,
    pub island_style: String,
    pub monitor_mode: String,
    pub scene: String,
    pub scenes: Vec<IslandScene>,
    pub notice_rules: Vec<IslandRule>,
    /// Enable threshold-based hardware notices in the overlay.
    pub hardware_alerts: bool,
    pub cpu_alert_c: u8,
    pub memory_alert_pct: u8,
    /// Explicit opt-in for local clipboard history.
    pub clipboard_history: bool,
    pub bandwidth_monitor: bool,
    pub island_font: String,
    pub island_font_size: u8,
    pub island_icon_size: u8,
    pub island_opacity: u8,
    pub island_radius: u8,
    pub island_palette: String,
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct IslandRule {
    pub source: String,
    pub duration_ms: u32,
}

// Deliberately omit capture permissions, tray takeover, file paths and screen position.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct IslandScene {
    pub name: String,
    pub items: Vec<OverlayItem>,
    pub island_font: String,
    pub island_font_size: u8,
    pub island_icon_size: u8,
    pub island_opacity: u8,
    pub island_radius: u8,
    pub island_palette: String,
    pub hide_fullscreen: bool,
    pub quiet_island: bool,
    pub quiet_until: u32,
    pub notice_duration_ms: u32,
    pub private_previews: bool,
    pub muted_sources: Vec<String>,
    pub notice_rules: Vec<IslandRule>,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            desktop: false,
            hide_fullscreen: false,
            wheel_volume: false,
            hover_trends: false,
            hover_apps: false,
            overview_sections: ["music", "coding", "metrics", "apps", "unread"]
                .map(String::from)
                .to_vec(),
            music_spectrum: false,
            island_options: Default::default(),
            dock_preview: false,
            auto_retract: false,
            island_style: "classic".into(),
            monitor_mode: "fixed".into(),
            scene: "custom".into(),
            scenes: vec![],
            notice_rules: vec![],
            hardware_alerts: false,
            cpu_alert_c: 85,
            memory_alert_pct: 90,
            clipboard_history: false,
            bandwidth_monitor: false,
            island_font: "system".into(),
            island_font_size: 13,
            island_icon_size: 13,
            island_opacity: 100,
            island_radius: 21,
            island_palette: "midnight".into(),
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
