use std::path::PathBuf;

pub(crate) const TRAFFIC_DB: &str = "sysora.db";
pub(crate) const AI_DB: &str = "sysora-ai.db";
const APP_DIR: &str = "Sysora";

/// %APPDATA%\Sysora\
pub fn config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join(APP_DIR)
}

/// %LOCALAPPDATA%\Sysora\
pub fn data_local_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join(APP_DIR)
}

pub fn config_file() -> PathBuf {
    config_dir().join("config.toml")
}

pub fn db_file() -> PathBuf {
    config_dir().join(TRAFFIC_DB)
}

pub fn logs_dir() -> PathBuf {
    data_local_dir().join("logs")
}

pub fn cleanup_hotspots_file() -> PathBuf {
    data_local_dir().join("cleanup-hotspots-v1.json")
}

pub fn ensure_dirs() -> std::io::Result<()> {
    std::fs::create_dir_all(config_dir())?;
    std::fs::create_dir_all(data_local_dir())?;
    std::fs::create_dir_all(logs_dir())?;
    Ok(())
}
