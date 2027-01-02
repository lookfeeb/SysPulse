use super::jobs;
use crate::error::IpcError;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};
use tauri::{AppHandle, Emitter};

#[path = "cleanup/runtime.rs"]
mod runtime;
use runtime::*;

#[path = "cleanup/scan.rs"]
mod scan;
use scan::*;

#[path = "cleanup/tool_caches.rs"]
mod tool_caches;
use tool_caches::*;

#[path = "cleanup/discovery.rs"]
mod discovery;
use discovery::*;

#[path = "cleanup/system_caches.rs"]
mod system_caches;
use system_caches::*;

#[path = "cleanup/plan.rs"]
mod plan;
use plan::*;

#[path = "cleanup/clean.rs"]
mod clean;
use clean::*;

#[path = "cleanup/remove.rs"]
mod remove;
use remove::*;

#[path = "cleanup/large_files.rs"]
mod large_files;
use large_files::*;

#[path = "cleanup/filesystem.rs"]
mod filesystem;
use filesystem::*;

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PathDetail {
    pub path: String,
    pub size_bytes: u64,
    pub file_count: u64,
    pub matched_rule: String,
    pub source: String,
    pub volume_serial: Option<u64>,
    pub file_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CleanupCategory {
    pub id: String,
    pub name: String,
    pub description: String,
    pub size_bytes: u64,
    pub file_count: u64,
    pub paths: Vec<PathDetail>,
    pub risk_level: CleanupRisk,
    pub default_selected: bool,
    pub min_age_days: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum CleanupRisk {
    Safe,
    Caution,
    Advanced,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    #[serde(skip)]
    #[specta(skip)]
    plan: Arc<Mutex<FilePlan>>,
    pub scan_id: String,
    pub categories: Vec<CleanupCategory>,
    pub total_size_bytes: u64,
    pub total_file_count: u64,
    pub scanned_at_ms: i64,
    pub duration_ms: u64,
    pub scanned_paths: u64,
    pub skipped_paths: u64,
    pub ignored_paths: u64,
    pub hotspot_count: u64,
    pub scout_workers: u32,
    pub engineer_workers: u32,
    pub scout_tasks: u64,
    pub engineer_tasks: u64,
    pub project_roots: Vec<String>,
    pub warnings: Vec<String>,
    pub complete: bool,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CleanupScanProgressEvent {
    pub stage: String,
    pub phase: String,
    pub scanned_paths: u64,
    pub skipped_paths: u64,
    pub ignored_paths: u64,
    pub scout_tasks: u64,
    pub engineer_tasks: u64,
    pub current_path: Option<String>,
    pub done: bool,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LargeFile {
    pub path: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LargeFileScanResult {
    pub cancelled: bool,
    pub files: Vec<LargeFile>,
    pub total_scanned: u64,
    pub skipped: u64,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CleanResult {
    pub freed_bytes: u64,
    pub deleted_files: u64,
    pub skipped_files: u64,
    pub cancelled: bool,
    pub paths: Vec<CleanPathReport>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CleanPathReport {
    pub path: String,
    pub category: String,
    pub deleted_files: u64,
    pub freed_bytes: u64,
    pub changed_files: u64,
    pub missing_files: u64,
    pub busy_files: u64,
    pub failed_files: u64,
    pub cancelled_files: u64,
    pub examples: Vec<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CleanupProgressEvent {
    pub percent: u8,
    pub processed_items: u64,
    pub total_items: u64,
    pub current_category: String,
    pub current_path: Option<String>,
    pub freed_bytes: u64,
    pub deleted_files: u64,
    pub done: bool,
}

#[derive(Debug, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CleanArgs {
    pub scan_id: String,
    pub category_ids: Vec<String>,
    pub excluded_paths: Vec<String>,
    pub confirm_caution: bool,
    pub confirm_advanced: bool,
}

#[derive(Debug, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LargeFileScanArgs {
    pub root: String,
    pub min_size_mb: u64,
    pub limit: u32,
}

#[derive(Debug, Default, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ScanCleanupArgs {
    pub project_roots: Vec<String>,
}

#[tauri::command]
#[specta::specta]
pub async fn scan_cleanup(
    app: AppHandle,
    args: Option<ScanCleanupArgs>,
) -> Result<ScanResult, IpcError> {
    let guard = Arc::new(CleanupTaskGuard::acquire(CleanupTaskKind::Scanning)?);
    let job = jobs::Run::start(&app, "scan");
    clear_scan_cache();
    let app_guard = Arc::new(ActiveScanApp::install(app.clone()));
    let started = Instant::now();
    let started_at_ms = chrono::Local::now().timestamp_millis();
    let _ = app.emit(
        CLEANUP_SCAN_PROGRESS_EVENT,
        CleanupScanProgressEvent {
            stage: "queen".into(),
            phase: "准备扫描".into(),
            scanned_paths: 0,
            skipped_paths: 0,
            ignored_paths: 0,
            scout_tasks: 0,
            engineer_tasks: 0,
            current_path: None,
            done: false,
            cancelled: false,
        },
    );
    let project_roots = normalize_custom_project_roots(args.unwrap_or_default().project_roots);
    let exported_project_roots = project_roots
        .iter()
        .map(|path| path.to_string_lossy().to_string())
        .collect::<Vec<_>>();
    let colony = ColonyConfig::detect();
    let worker_guard = guard.clone();
    let worker_app_guard = app_guard.clone();
    let mut result = tokio::task::spawn_blocking(move || {
        let _lease = (worker_guard, worker_app_guard);
        do_scan(project_roots, colony, started_at_ms)
    })
    .await
    .map_err(|e| crate::error::AppError::Other(format!("cleanup scan join: {e}")))?;
    result.scan_id = format!(
        "{}-{}",
        chrono::Local::now().timestamp_millis(),
        NEXT_SCAN_ID.fetch_add(1, Ordering::Relaxed)
    );
    result.duration_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
    result.project_roots = exported_project_roots;
    store_scan(&result);
    job.finish(
        if result.cancelled {
            "cancelled"
        } else if !result.complete {
            "incomplete"
        } else if result.skipped_paths > 0 || !result.warnings.is_empty() {
            "partial"
        } else {
            "done"
        },
        |j| {
            j.count = result.scanned_paths;
            j.bytes = result.total_size_bytes;
        },
    );
    let _ = app.emit(
        CLEANUP_SCAN_PROGRESS_EVENT,
        CleanupScanProgressEvent {
            stage: "done".into(),
            phase: if result.cancelled {
                "扫描已取消".into()
            } else {
                "扫描完成".into()
            },
            scanned_paths: result.scanned_paths,
            skipped_paths: result.skipped_paths,
            ignored_paths: result.ignored_paths,
            scout_tasks: result.scout_tasks,
            engineer_tasks: result.engineer_tasks,
            current_path: None,
            done: true,
            cancelled: result.cancelled,
        },
    );
    Ok(result)
}

#[tauri::command]
#[specta::specta]
pub fn cancel_cleanup_scan() -> bool {
    CleanupTaskGuard::cancel(CleanupTaskKind::Scanning)
}

#[tauri::command]
#[specta::specta]
pub fn cancel_cleanup() -> bool {
    CleanupTaskGuard::cancel(CleanupTaskKind::Cleaning)
}

#[tauri::command]
#[specta::specta]
pub async fn clean_categories(app: AppHandle, args: CleanArgs) -> Result<CleanResult, IpcError> {
    let guard = Arc::new(CleanupTaskGuard::acquire(CleanupTaskKind::Cleaning)?);
    let ids = args.category_ids;
    let excluded = args.excluded_paths;
    let scan = cached_scan(&args.scan_id).ok_or_else(|| {
        crate::error::AppError::Invalid("扫描快照不存在，请重新扫描后再清理".into())
    })?;
    if !scan_is_cleanable(&scan) {
        return Err(crate::error::AppError::Invalid(
            "扫描已取消或结果不完整，请重新完整扫描后再清理".into(),
        )
        .into());
    }
    let excluded = normalize_excluded_paths(&scan, &excluded);
    let selected_categories: Vec<&CleanupCategory> = scan
        .categories
        .iter()
        .filter(|category| ids.iter().any(|id| id == &category.id))
        .collect();
    validate_risk_confirmation(
        selected_categories
            .iter()
            .map(|category| category.risk_level),
        args.confirm_caution,
        args.confirm_advanced,
    )?;
    let scan = take_cached_scan(&args.scan_id).ok_or_else(|| {
        crate::error::AppError::Invalid("扫描结果已失效，请重新扫描后再清理".into())
    })?;
    let job = jobs::Run::start(&app, "clean");
    let worker_guard = guard.clone();
    let result = tokio::task::spawn_blocking(move || {
        let _lease = worker_guard;
        do_clean(Some(&app), scan, &ids, &excluded)
    })
    .await
    .map_err(|e| crate::error::AppError::Other(format!("cleanup clean join: {e}")))?;
    job.finish(
        if result.cancelled {
            "cancelled"
        } else if !result.errors.is_empty() || result.skipped_files > 0 {
            "partial"
        } else {
            "done"
        },
        |j| {
            j.bytes = result.freed_bytes;
        },
    );
    Ok(result)
}

fn normalize_excluded_paths(scan: &ScanResult, excluded_paths: &[String]) -> Vec<String> {
    let known: std::collections::HashMap<String, String> = scan
        .categories
        .iter()
        .flat_map(|category| category.paths.iter())
        .map(|detail| (normalize_path_key(&detail.path), detail.path.clone()))
        .collect();
    let mut normalized = Vec::new();
    for excluded in excluded_paths {
        let key = normalize_path_key(excluded);
        let Some(canonical) = known.get(&key) else {
            continue;
        };
        if !normalized.contains(canonical) {
            normalized.push(canonical.clone());
        }
    }
    normalized
}

fn validate_risk_confirmation(
    risks: impl IntoIterator<Item = CleanupRisk>,
    confirm_caution: bool,
    confirm_advanced: bool,
) -> Result<(), IpcError> {
    let risks: Vec<_> = risks.into_iter().collect();
    if !confirm_advanced && risks.contains(&CleanupRisk::Advanced) {
        return Err(crate::error::AppError::Invalid("高级维护项未确认".into()).into());
    }
    if !confirm_caution && risks.contains(&CleanupRisk::Caution) {
        return Err(crate::error::AppError::Invalid("谨慎清理项未确认".into()).into());
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn scan_large_files(
    app: AppHandle,
    args: LargeFileScanArgs,
) -> Result<LargeFileScanResult, IpcError> {
    let _guard = CleanupTaskGuard::acquire(CleanupTaskKind::LargeScanning)?;
    if !std::fs::symlink_metadata(&args.root)
        .is_ok_and(|m| m.is_dir() && !metadata_is_reparse_point(&m))
        || std::fs::read_dir(&args.root).is_err()
    {
        return Err(crate::error::AppError::Invalid("请选择有效目录".into()).into());
    }
    let job = jobs::Run::start(&app, "large");
    let result = tokio::task::spawn_blocking(move || do_scan_large_files(&app, &args))
        .await
        .map_err(|e| crate::error::AppError::Other(format!("large-file scan join: {e}")))?;
    job.finish(
        if result.cancelled {
            "cancelled"
        } else {
            "done"
        },
        |j| {
            j.count = result.total_scanned;
            j.total = result.files.len() as u64;
        },
    );
    Ok(result)
}

pub(super) fn cancel_job(kind: &str) -> bool {
    CleanupTaskGuard::cancel(match kind {
        "scan" => CleanupTaskKind::Scanning,
        "clean" => CleanupTaskKind::Cleaning,
        "large" => CleanupTaskKind::LargeScanning,
        _ => return false,
    })
}

#[cfg(test)]
#[path = "cleanup/tests.rs"]
mod tests;
