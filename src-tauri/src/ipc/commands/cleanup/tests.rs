use super::*;
use std::fs::{self, File, FileTimes};
use std::io::Write;

// Production admits one scan at a time; parallel tests must share that boundary.
static TEST_SCAN_DIAGNOSTICS_LOCK: Mutex<()> = Mutex::new(());

fn install_test_scan_diagnostics(
    diagnostics: Arc<ScanDiagnostics>,
) -> (ActiveScanDiagnostics, std::sync::MutexGuard<'static, ()>) {
    let lock = TEST_SCAN_DIAGNOSTICS_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // Tuple fields drop in order: clear the global diagnostics before unlocking.
    (ActiveScanDiagnostics::install(diagnostics), lock)
}

fn temp_root(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "syspulse-cleanup-test-{name}-{}-{}",
        std::process::id(),
        NEXT_SCAN_ID.fetch_add(1, Ordering::Relaxed)
    ))
}

#[test]
#[ignore = "synthetic scan benchmark; run explicitly with --ignored --nocapture"]
fn scan_synthetic_benchmark() {
    let root = temp_root("scan-benchmark");
    for index in 0..160 {
        let project = root.join(format!("project-{index}"));
        fs::create_dir_all(project.join(".turbo")).unwrap();
        fs::write(project.join("package.json"), b"{}").unwrap();
        for branch in 0..4 {
            let dir = project.join(format!("src/branch-{branch}"));
            fs::create_dir_all(&dir).unwrap();
            for file in 0..8 {
                fs::write(dir.join(format!("file-{file}.txt")), [1u8; 64]).unwrap();
            }
        }
    }
    for trial in 0..3 {
        let diagnostics = Arc::new(ScanDiagnostics::default());
        let _guard = install_test_scan_diagnostics(diagnostics.clone());
        let file_queue = Arc::new(FileScanQueue::start(4));
        let _queue_guard = ActiveScanFileQueue::install(file_queue);
        let start = Instant::now();
        let measured = dir_size(&root);
        let measure_ms = start.elapsed().as_millis();
        assert_eq!(measured.1, 5_280);
        let roots = vec![root.clone()];
        let queue = ProjectScoutQueue::new(&roots);
        let found = AtomicUsize::new(0);
        let probes = AtomicUsize::new(0);
        let reported = AtomicBool::new(false);
        let mut discovery = ProjectCacheDiscovery::default();
        let start = Instant::now();
        while let Some(task) = queue.pop() {
            scan_project_cache_task(task, &queue, &found, &probes, &reported, &mut discovery);
            queue.complete();
        }
        assert_eq!(discovery.node.len(), 160);
        eprintln!("scan benchmark trial={trial} measure_ms={measure_ms} discovery_ms={} files={} caches={}",
            start.elapsed().as_millis(), measured.1, discovery.node.len());
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn scan_jobs_finish_out_of_order_but_keep_rule_precedence() {
    let _guard = install_test_scan_diagnostics(Arc::new(ScanDiagnostics::default()));
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let finished = Arc::new(Mutex::new(Vec::new()));
    let first = finished.clone();
    let second = finished.clone();
    let category = |id: &str| CleanupCategory {
        id: id.into(),
        name: id.into(),
        description: String::new(),
        size_bytes: 0,
        file_count: 0,
        paths: Vec::new(),
        risk_level: CleanupRisk::Safe,
        default_selected: true,
        min_age_days: None,
    };
    let jobs: Vec<ScanJob<'_>> = vec![
        Box::new(move || {
            release_rx.recv_timeout(Duration::from_secs(3)).unwrap();
            first.lock().unwrap().push(1);
            vec![category("first")]
        }),
        Box::new(move || {
            second.lock().unwrap().push(2);
            release_tx.send(()).unwrap();
            vec![category("second")]
        }),
    ];
    let result = run_scan_jobs(jobs, 2);
    assert_eq!(*finished.lock().unwrap(), vec![2, 1]);
    assert_eq!(
        result
            .iter()
            .map(|category| category.id.as_str())
            .collect::<Vec<_>>(),
        vec!["first", "second"]
    );
}

#[test]
fn bounded_directory_workers_preserve_hardlinks_and_age_filter() {
    let root = temp_root("bounded-file-queue");
    fs::create_dir_all(&root).unwrap();
    let old = SystemTime::now() - Duration::from_secs(30 * 24 * 60 * 60);
    let shared = root.join("shared.tmp");
    fs::write(&shared, [7u8; 64]).unwrap();
    File::options()
        .write(true)
        .open(&shared)
        .unwrap()
        .set_times(FileTimes::new().set_modified(old))
        .unwrap();
    let branches = FILE_SCAN_QUEUE_CAPACITY + 32;
    for index in 0..branches {
        let dir = root.join(format!("branch-{index}"));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("old.tmp");
        fs::write(&path, [1u8; 64]).unwrap();
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_times(FileTimes::new().set_modified(old))
            .unwrap();
        fs::hard_link(&shared, dir.join("linked.tmp")).unwrap();
    }
    fs::write(root.join("recent.tmp"), [2u8; 64]).unwrap();
    let _guard = install_test_scan_diagnostics(Arc::new(ScanDiagnostics::default()));
    let expected = dir_size_with_min_age_inline(&root, Some(7), FileRule::All);
    assert_eq!(expected.1, branches as u64 + 1);
    for workers in [1, 4] {
        let queue = Arc::new(FileScanQueue::start(workers));
        let _queue_guard = ActiveScanFileQueue::install(queue);
        assert_eq!(dir_size_with_min_age(&root, Some(7)), expected);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn queued_directory_measurements_finish_after_cancellation() {
    struct ResetCancellation;
    impl Drop for ResetCancellation {
        fn drop(&mut self) {
            SCAN_CANCEL_REQUESTED.store(false, Ordering::SeqCst);
        }
    }
    let _guard = install_test_scan_diagnostics(Arc::new(ScanDiagnostics::default()));
    let _reset = ResetCancellation;
    let root = temp_root("cancel-file-queue");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("keep.tmp"), b"untouched").unwrap();
    let queue = Arc::new(FileScanQueue::start(2));
    let _queue_guard = ActiveScanFileQueue::install(queue);
    SCAN_CANCEL_REQUESTED.store(true, Ordering::SeqCst);
    let measurements = (0..FILE_SCAN_QUEUE_CAPACITY + 32)
        .map(|_| schedule_dir_size(&root, None))
        .collect::<Vec<_>>();
    for measurement in measurements {
        assert_eq!(measurement.wait(), (0, 0));
    }
    assert!(root.join("keep.tmp").is_file());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn project_queue_overflow_scans_inline_without_losing_candidates() {
    let root = temp_root("bounded-scout-queue");
    fs::create_dir_all(root.join("packages/project/.turbo")).unwrap();
    fs::write(root.join("packages/project/package.json"), b"{}").unwrap();
    let diagnostics = Arc::new(ScanDiagnostics::default());
    let _guard = install_test_scan_diagnostics(diagnostics);
    let queue = ProjectScoutQueue::new(&[]);
    for index in 0..PROJECT_SCOUT_QUEUE_CAPACITY {
        assert!(queue.push(ProjectScoutTask {
            root: root.clone(),
            dir: root.join(format!("pending-{index}")),
            max_depth: 24,
            depth: 1,
            mode: ProjectScoutMode::Deep,
        }));
    }
    let found = AtomicUsize::new(0);
    let probes = AtomicUsize::new(0);
    let reported = AtomicBool::new(false);
    let mut discovery = ProjectCacheDiscovery::default();
    scan_project_cache_task(
        ProjectScoutTask {
            root: root.clone(),
            dir: root.clone(),
            max_depth: 24,
            depth: 0,
            mode: ProjectScoutMode::Deep,
        },
        &queue,
        &found,
        &probes,
        &reported,
        &mut discovery,
    );
    assert_eq!(discovery.node, vec![root.join("packages/project/.turbo")]);
    assert_eq!(
        queue.tasks.lock().unwrap().len(),
        PROJECT_SCOUT_QUEUE_CAPACITY
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn only_safe_categories_are_selected_by_default() {
    assert!(cleanup_policy("win-temp").default_selected);
    assert!(cleanup_policy("installer-cache").default_selected);
    for id in [
        "browser-cache",
        "app-cache",
        "webview-cache",
        "rust-target",
        "shader-cache",
    ] {
        assert!(!cleanup_policy(id).default_selected, "{id}");
    }
}

#[test]
fn age_filter_excludes_recent_files() {
    let _guard = install_test_scan_diagnostics(Arc::new(ScanDiagnostics::default()));
    let root = temp_root("age");
    fs::create_dir_all(&root).unwrap();
    let recent = root.join("recent.tmp");
    let old = root.join("old.tmp");
    fs::write(&recent, vec![1u8; 11]).unwrap();
    let mut file = File::create(&old).unwrap();
    file.write_all(&[2u8; 17]).unwrap();
    file.set_times(
        FileTimes::new().set_modified(SystemTime::now() - Duration::from_secs(8 * 24 * 60 * 60)),
    )
    .unwrap();

    let expected = file_details(&old, &fs::metadata(&old).unwrap())
        .map(|value| value.2)
        .unwrap_or(17);
    assert_eq!(dir_size_with_min_age(&root, Some(7)), (expected, 1));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn cleanup_root_must_be_a_real_directory() {
    let root = temp_root("root");
    fs::write(&root, b"not a directory").unwrap();
    assert!(safe_cleanup_root(&root).is_none());
    fs::remove_file(root).unwrap();
}

#[test]
fn caution_category_requires_explicit_confirmation() {
    assert!(validate_risk_confirmation([CleanupRisk::Caution], false, false).is_err());
    assert!(validate_risk_confirmation([CleanupRisk::Caution], true, false).is_ok());
}

#[test]
fn advanced_category_requires_explicit_confirmation() {
    assert!(validate_risk_confirmation([CleanupRisk::Advanced], true, false).is_err());
    assert!(validate_risk_confirmation([CleanupRisk::Advanced], false, true).is_ok());
}

fn complete_test_scan() -> ScanResult {
    ScanResult {
        plan: Arc::default(),
        scan_id: "scan-1".into(),
        categories: Vec::new(),
        total_size_bytes: 0,
        total_file_count: 0,
        scanned_at_ms: 0,
        duration_ms: 0,
        scanned_paths: 0,
        skipped_paths: 0,
        ignored_paths: 0,
        hotspot_count: 0,
        scout_workers: 1,
        engineer_workers: 2,
        scout_tasks: 0,
        engineer_tasks: 0,
        project_roots: Vec::new(),
        warnings: Vec::new(),
        complete: true,
        cancelled: false,
    }
}

#[cfg(windows)]
#[test]
fn inventory_clean_preserves_changed_new_and_busy_files_without_skipping_siblings() {
    use std::os::windows::fs::OpenOptionsExt;
    let diagnostics = Arc::new(ScanDiagnostics::default());
    let _guard = install_test_scan_diagnostics(diagnostics.clone());
    CLEAN_CANCEL_REQUESTED.store(false, Ordering::SeqCst);
    SCAN_CANCEL_REQUESTED.store(false, Ordering::SeqCst);
    let root = temp_root("inventory");
    let sub = root.join("changing-directory");
    fs::create_dir_all(&sub).unwrap();
    for name in ["old.tmp", "changed.tmp", "busy.tmp"] {
        fs::write(sub.join(name), b"original").unwrap();
    }
    let category =
        scan_existing_dirs_category("app-cache", "test", "test", vec![root.clone()]).unwrap();
    let scan = ScanResult {
        plan: diagnostics.plan.clone(),
        categories: vec![category],
        ..complete_test_scan()
    };
    // Updating the directory and adding a backdated file must not suppress old.tmp
    // or let the new file enter the authorized inventory.
    fs::write(sub.join("new.tmp"), b"new").unwrap();
    File::options()
        .write(true)
        .open(sub.join("new.tmp"))
        .unwrap()
        .set_times(
            FileTimes::new().set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(86400)),
        )
        .unwrap();
    fs::write(sub.join("changed.tmp"), b"new contents").unwrap();
    let busy = File::options()
        .read(true)
        .share_mode(0)
        .open(sub.join("busy.tmp"))
        .unwrap();
    let result = do_clean(None, scan, &["app-cache".into()], &[]);
    assert_eq!(result.deleted_files, 1, "{result:?}");
    assert_eq!(result.skipped_files, 2, "{result:?}");
    assert_eq!(result.paths[0].changed_files, 1);
    assert_eq!(result.paths[0].busy_files, 1);
    assert!(!sub.join("old.tmp").exists());
    assert!(sub.join("new.tmp").exists());
    assert!(sub.join("changed.tmp").exists());
    drop(busy);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
fn inventory_rejects_root_replacement_and_backdated_file_replacement() {
    let diagnostics = Arc::new(ScanDiagnostics::default());
    let _guard = install_test_scan_diagnostics(diagnostics.clone());
    SCAN_CANCEL_REQUESTED.store(false, Ordering::SeqCst);
    let root = temp_root("inventory-replacement");
    fs::create_dir_all(&root).unwrap();
    let path = root.join("cache.bin");
    fs::write(&path, b"first").unwrap();
    let category =
        scan_existing_dirs_category("app-cache", "test", "test", vec![root.clone()]).unwrap();
    let detail = &category.paths[0];
    let file = diagnostics
        .plan
        .lock()
        .unwrap()
        .under(Path::new(&detail.path))
        .next()
        .unwrap()
        .clone();
    fs::rename(&path, root.join("original.bin")).unwrap();
    fs::write(&path, b"other").unwrap();
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_times(FileTimes::new().set_modified(file.modified))
        .unwrap();
    assert_eq!(
        delete_planned_file(detail, &file).unwrap(),
        DeleteOutcome::Changed
    );
    let previous = root.with_extension("previous");
    fs::rename(&root, &previous).unwrap();
    fs::create_dir_all(&root).unwrap();
    fs::write(&path, b"other").unwrap();
    assert_eq!(
        delete_planned_file(detail, &file).unwrap(),
        DeleteOutcome::Changed
    );
    assert!(path.exists());
    fs::remove_dir_all(root).unwrap();
    fs::remove_dir_all(previous).unwrap();
}

#[cfg(windows)]
#[test]
fn inventory_cancel_and_selective_thumbnail_rules_preserve_user_files() {
    let diagnostics = Arc::new(ScanDiagnostics::default());
    let _guard = install_test_scan_diagnostics(diagnostics.clone());
    SCAN_CANCEL_REQUESTED.store(false, Ordering::SeqCst);
    let root = temp_root("inventory-thumbnails");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("thumbcache_test.db"), b"cache").unwrap();
    fs::write(root.join("UsrClass.dat"), b"keep").unwrap();
    let category = scan_thumbnail_cache(&root).unwrap();
    let scan = ScanResult {
        plan: diagnostics.plan.clone(),
        categories: vec![category],
        ..complete_test_scan()
    };
    CLEAN_CANCEL_REQUESTED.store(true, Ordering::SeqCst);
    let cancelled = do_clean(None, scan.clone(), &["thumbnails".into()], &[]);
    CLEAN_CANCEL_REQUESTED.store(false, Ordering::SeqCst);
    assert!(cancelled.cancelled);
    assert_eq!(cancelled.deleted_files, 0);
    assert_eq!(cancelled.paths[0].cancelled_files, 1);
    let result = do_clean(None, scan, &["thumbnails".into()], &[]);
    assert_eq!(result.deleted_files, 1, "{result:?}");
    assert!(root.join("UsrClass.dat").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn cancelled_or_incomplete_scan_is_never_cleanable() {
    let base = complete_test_scan();
    assert!(scan_is_cleanable(&base));
    assert!(!scan_is_cleanable(&ScanResult {
        cancelled: true,
        ..base.clone()
    }));
    assert!(!scan_is_cleanable(&ScanResult {
        complete: false,
        ..base.clone()
    }));
    assert!(!scan_is_cleanable(&ScanResult {
        scan_id: String::new(),
        ..base
    }));
}

#[cfg(windows)]
#[test]
fn inventory_exclusion_applies_beneath_selected_ancestor_and_hardlinks_preserve_data() {
    let diagnostics = Arc::new(ScanDiagnostics::default());
    let _guard = install_test_scan_diagnostics(diagnostics.clone());
    CLEAN_CANCEL_REQUESTED.store(false, Ordering::SeqCst);
    SCAN_CANCEL_REQUESTED.store(false, Ordering::SeqCst);
    let root = temp_root("inventory-exclude");
    let cache = root.join("cache");
    let excluded = cache.join("keep");
    fs::create_dir_all(&excluded).unwrap();
    fs::write(excluded.join("keep.bin"), b"user data").unwrap();
    fs::write(root.join("source.bin"), b"source").unwrap();
    fs::hard_link(root.join("source.bin"), cache.join("link.bin")).unwrap();
    let category = scan_existing_dirs_category(
        "app-cache",
        "test",
        "test",
        vec![cache.clone(), excluded.clone()],
    )
    .unwrap();
    let scan = ScanResult {
        plan: diagnostics.plan.clone(),
        categories: vec![category],
        ..complete_test_scan()
    };
    let exclusions = normalize_excluded_paths(
        &scan,
        &[fs::canonicalize(&excluded)
            .unwrap()
            .to_string_lossy()
            .into_owned()],
    );
    assert_eq!(exclusions.len(), 1);
    let result = do_clean(None, scan, &["app-cache".into()], &exclusions);
    assert_eq!(result.deleted_files, 1, "{result:?}");
    assert_eq!(result.freed_bytes, 0); // Another link retains the allocation.
    assert_eq!(fs::read(root.join("source.bin")).unwrap(), b"source");
    assert!(excluded.join("keep.bin").exists());
    fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
fn inventory_missing_parent_is_reported_as_missing() {
    let diagnostics = Arc::new(ScanDiagnostics::default());
    let _guard = install_test_scan_diagnostics(diagnostics.clone());
    CLEAN_CANCEL_REQUESTED.store(false, Ordering::SeqCst);
    SCAN_CANCEL_REQUESTED.store(false, Ordering::SeqCst);
    let root = temp_root("inventory-missing");
    let child = root.join("child");
    fs::create_dir_all(&child).unwrap();
    fs::write(child.join("cache.bin"), b"cache").unwrap();
    let category =
        scan_existing_dirs_category("app-cache", "test", "test", vec![root.clone()]).unwrap();
    let scan = ScanResult {
        plan: diagnostics.plan.clone(),
        categories: vec![category],
        ..complete_test_scan()
    };
    fs::remove_dir_all(child).unwrap();
    let result = do_clean(None, scan, &["app-cache".into()], &[]);
    assert_eq!(result.paths[0].missing_files, 1, "{result:?}");
    assert_eq!(result.paths[0].failed_files, 0);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn path_normalization_handles_extended_windows_prefixes() {
    assert_eq!(normalize_path_key(r"\\?\C:\Temp\"), r"c:\temp");
    assert_eq!(
        normalize_path_key(r"\\?\UNC\server\share\Cache"),
        r"\\server\share\cache"
    );
    assert!(paths_overlap_keys(r"c:\work", r"c:\work\build"));
    assert!(!paths_overlap_keys(r"c:\work", r"c:\workspace"));
}

#[test]
fn scan_result_contains_only_supplied_categories() {
    let _guard = install_test_scan_diagnostics(Arc::new(ScanDiagnostics::default()));
    let diagnostics = ScanDiagnostics::default();
    let categories = vec![CleanupCategory {
        id: "win-temp".into(),
        name: "Windows 临时文件".into(),
        description: "test".into(),
        size_bytes: 0,
        file_count: 0,
        paths: Vec::new(),
        risk_level: CleanupRisk::Safe,
        default_selected: true,
        min_age_days: Some(7),
    }];
    let result = finalize_scan_result(
        categories,
        &diagnostics,
        ColonyConfig {
            scout_workers: 1,
            engineer_workers: 2,
        },
        &std::collections::HashSet::new(),
        chrono::Local::now().timestamp_millis(),
    );
    assert_eq!(result.categories.len(), 1);
    assert_eq!(result.categories[0].id, "win-temp");
}

#[test]
fn hotspot_paths_prioritize_recent_entries_and_prune_missing_paths() {
    let root = temp_root("hotspot-order");
    let older = root.join("older");
    let newer = root.join("newer");
    fs::create_dir_all(&older).unwrap();
    fs::create_dir_all(&newer).unwrap();
    let index = HotspotIndex {
        schema_version: HOTSPOT_SCHEMA_VERSION,
        entries: vec![
            HotspotEntry {
                path: older.to_string_lossy().to_string(),
                category_id: "rust-target".into(),
                matched_rule: "old".into(),
                last_seen_ms: 1,
                last_scanned_ms: 1,
                size_bytes: 1,
                file_count: 1,
                miss_count: 0,
            },
            HotspotEntry {
                path: newer.to_string_lossy().to_string(),
                category_id: "cpp-cache".into(),
                matched_rule: "new".into(),
                last_seen_ms: 2,
                last_scanned_ms: 2,
                size_bytes: 2,
                file_count: 2,
                miss_count: 0,
            },
            HotspotEntry {
                path: root.join("missing").to_string_lossy().to_string(),
                category_id: "python-cache".into(),
                matched_rule: "missing".into(),
                last_seen_ms: 3,
                last_scanned_ms: 3,
                size_bytes: 3,
                file_count: 3,
                miss_count: 0,
            },
        ],
    };
    let paths = hotspot_paths(&index);
    assert_eq!(paths, vec![newer, older]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn duplicate_paths_belong_to_the_higher_risk_category_regardless_of_order() {
    let shared = PathDetail {
        path: r"C:\cache\shared".into(),
        size_bytes: 10,
        file_count: 2,
        matched_rule: "shared".into(),
        source: "tool-global-cache".into(),
        volume_serial: Some(7),
        file_id: Some(9),
    };
    let mut categories = vec![
        CleanupCategory {
            id: "node-cache".into(),
            name: "Node".into(),
            description: String::new(),
            size_bytes: 10,
            file_count: 2,
            paths: vec![shared.clone()],
            risk_level: CleanupRisk::Advanced,
            default_selected: false,
            min_age_days: None,
        },
        CleanupCategory {
            id: "app-cache".into(),
            name: "App".into(),
            description: String::new(),
            size_bytes: 10,
            file_count: 2,
            paths: vec![PathDetail {
                path: r"\\?\C:\CACHE\SHARED".into(),
                ..shared
            }],
            risk_level: CleanupRisk::Caution,
            default_selected: false,
            min_age_days: None,
        },
    ];

    let mut reversed = categories.clone();
    reversed.reverse();
    deduplicate_category_paths(&mut reversed);
    assert!(reversed[0].paths.is_empty());
    assert_eq!(reversed[1].paths.len(), 1);
    deduplicate_category_paths(&mut categories);

    assert_eq!(categories[0].paths.len(), 1);
    assert!(categories[1].paths.is_empty());
    assert_eq!(categories[1].size_bytes, 0);
    assert_eq!(categories[1].file_count, 0);
}

#[test]
fn unrelated_programming_process_does_not_block_other_projects() {
    let processes = vec![RunningProcessInfo {
        name: "cargo.exe".into(),
        stem: "cargo".into(),
        command_paths: vec![normalize_path_key(r"C:\unrelated\workspace")],
        cwd: Some(normalize_path_key(r"C:\unrelated\workspace")),
    }];
    assert!(
        running_process_blockers_for_path("rust-target", r"D:\project\target", &processes)
            .is_empty()
    );
}

#[test]
fn programming_process_lists_cover_supported_toolchains() {
    let rust = watched_processes("rust-target").unwrap();
    assert!(rust.contains(&"cargo") && rust.contains(&"rustc"));

    let cpp = watched_processes("cpp-cache").unwrap();
    for process in [
        "cmake", "ninja", "msbuild", "cl", "clang", "gcc", "ccache", "sccache",
    ] {
        assert!(cpp.contains(&process), "{process}");
    }

    let python = watched_processes("python-cache").unwrap();
    for process in ["pip", "uv", "poetry", "pdm", "pytest", "mypy", "ruff"] {
        assert!(python.contains(&process), "{process}");
    }

    assert!(watched_processes("go-cache").unwrap().contains(&"go"));
    assert!(watched_processes("dotnet-cache")
        .unwrap()
        .contains(&"nuget"));
    assert!(watched_processes("java-cache").unwrap().contains(&"gradle"));
}

#[test]
fn ordinary_access_warning_does_not_make_scan_incomplete() {
    let _guard = install_test_scan_diagnostics(Arc::new(ScanDiagnostics::default()));
    let diagnostics = ScanDiagnostics::default();
    diagnostics.warn("C:\\protected: access denied");
    let result = finalize_scan_result(
        Vec::new(),
        &diagnostics,
        ColonyConfig {
            scout_workers: 1,
            engineer_workers: 2,
        },
        &std::collections::HashSet::new(),
        chrono::Local::now().timestamp_millis(),
    );
    assert!(result.complete);
    assert_eq!(result.skipped_paths, 1);
}

#[test]
fn budget_truncation_makes_scan_incomplete() {
    let _guard = install_test_scan_diagnostics(Arc::new(ScanDiagnostics::default()));
    let diagnostics = ScanDiagnostics::default();
    diagnostics.truncated.store(true, Ordering::Relaxed);
    let result = finalize_scan_result(
        Vec::new(),
        &diagnostics,
        ColonyConfig {
            scout_workers: 1,
            engineer_workers: 2,
        },
        &std::collections::HashSet::new(),
        chrono::Local::now().timestamp_millis(),
    );
    assert!(!result.complete);
}

#[test]
fn application_processes_only_block_overlapping_cache_paths() {
    let processes = vec![RunningProcessInfo {
        name: "code.exe".into(),
        stem: "code".into(),
        command_paths: vec![normalize_path_key(r"C:\work\project")],
        cwd: Some(normalize_path_key(r"C:\work\project")),
    }];
    assert!(running_process_blockers_for_path(
        "app-cache",
        r"C:\Users\tester\AppData\Roaming\Code\Cache",
        &processes
    )
    .is_empty());

    let overlapping = vec![RunningProcessInfo {
        name: "code.exe".into(),
        stem: "code".into(),
        command_paths: Vec::new(),
        cwd: Some(normalize_path_key(
            r"C:\Users\tester\AppData\Roaming\Code\Cache",
        )),
    }];
    assert_eq!(
        running_process_blockers_for_path(
            "app-cache",
            r"C:\Users\tester\AppData\Roaming\Code\Cache",
            &overlapping
        ),
        vec!["code.exe"]
    );
}

#[test]
fn process_argument_paths_extract_equals_values() {
    let keys = process_argument_path_keys(
        r#"--user-data-dir=\\?\C:\Users\tester\AppData\Local\Browser Data"#,
    );
    assert!(keys.contains(&normalize_path_key(
        r"C:\Users\tester\AppData\Local\Browser Data"
    )));
}

#[test]
fn browser_without_profile_arguments_blocks_only_its_own_caches() {
    let browser = vec![RunningProcessInfo {
        name: "vivaldi.exe".into(),
        stem: "vivaldi".into(),
        command_paths: Vec::new(),
        cwd: None,
    }];
    assert_eq!(
        running_process_blockers_for_path(
            "browser-cache",
            r"C:\Users\tester\AppData\Local\Vivaldi\User Data\Default\Cache",
            &browser
        ),
        vec!["vivaldi.exe"]
    );
    assert!(running_process_blockers_for_path(
        "browser-cache",
        r"C:\Users\tester\AppData\Local\Google\Chrome\User Data\Default\Cache",
        &browser
    )
    .is_empty());
    let custom = vec![RunningProcessInfo {
        name: "chrome.exe".into(),
        stem: "chrome".into(),
        command_paths: process_argument_path_keys(r"--user-data-dir=D:\BrowserProfile"),
        cwd: None,
    }];
    assert_eq!(
        running_process_blockers_for_path(
            "browser-cache",
            r"D:\BrowserProfile\Default\Cache",
            &custom
        ),
        vec!["chrome.exe"]
    );
}

#[cfg(windows)]
#[test]
fn inventory_refuses_replaced_ancestor_junction() {
    let diagnostics = Arc::new(ScanDiagnostics::default());
    let _guard = install_test_scan_diagnostics(diagnostics.clone());
    SCAN_CANCEL_REQUESTED.store(false, Ordering::SeqCst);
    let root = temp_root("junction");
    let cache = root.join("cache");
    let child = cache.join("child");
    let outside = root.join("outside");
    fs::create_dir_all(&child).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(child.join("file.bin"), b"cache").unwrap();
    fs::write(outside.join("file.bin"), b"user data").unwrap();
    let category = scan_existing_dirs_category("app-cache", "test", "test", vec![cache]).unwrap();
    let detail = &category.paths[0];
    let file = diagnostics
        .plan
        .lock()
        .unwrap()
        .under(Path::new(&detail.path))
        .next()
        .unwrap()
        .clone();
    fs::rename(&child, root.join("original")).unwrap();
    let status = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", "$ErrorActionPreference='Stop'; New-Item -ItemType Junction -Path $env:SYSPULSE_TEST_LINK -Target $env:SYSPULSE_TEST_TARGET | Out-Null"])
        .env("SYSPULSE_TEST_LINK", &child).env("SYSPULSE_TEST_TARGET", &outside)
        .status().unwrap();
    assert!(status.success());
    let outcome = delete_planned_file(detail, &file);
    // Remove just the junction before the test tree; never traverse its target.
    fs::remove_dir(&child).unwrap();
    assert_eq!(outcome.unwrap(), DeleteOutcome::Changed);
    assert_eq!(fs::read(outside.join("file.bin")).unwrap(), b"user data");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn cpp_build_directory_requires_markers_and_artifacts() {
    let root = temp_root("cpp");
    let build = root.join("build");
    fs::create_dir_all(build.join("CMakeFiles")).unwrap();
    fs::write(build.join("CMakeCache.txt"), b"cache").unwrap();
    assert!(is_verified_cpp_build_dir(&build, "build"));

    let fake = root.join("fake").join("build");
    fs::create_dir_all(&fake).unwrap();
    assert!(!is_verified_cpp_build_dir(&fake, "build"));

    let msbuild_root = root.join("msbuild");
    let obj = msbuild_root.join("obj");
    fs::create_dir_all(&obj).unwrap();
    fs::write(msbuild_root.join("sample.vcxproj"), b"project").unwrap();
    fs::write(obj.join("sample.pdb"), b"symbols").unwrap();
    assert!(is_verified_cpp_build_dir(&obj, "obj"));

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn python_project_cache_requires_project_marker() {
    let root = temp_root("python");
    let cache = root.join(".mypy_cache");
    fs::create_dir_all(&cache).unwrap();
    assert!(!is_verified_python_project_cache(&cache, ".mypy_cache"));
    fs::write(root.join("pyproject.toml"), b"[project]").unwrap();
    assert!(is_verified_python_project_cache(&cache, ".mypy_cache"));
    assert!(!is_verified_python_project_cache(
        &root.join(".venv"),
        ".venv"
    ));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn project_discovery_skips_dangerous_and_duplicate_roots() {
    let root = temp_root("project-skip");
    let appdata = root.join("AppData");
    let code = root.join("Code");
    fs::create_dir_all(&appdata).unwrap();
    fs::create_dir_all(&code).unwrap();
    assert!(should_skip_project_path(&root, "appdata", 0));
    assert!(!should_skip_project_path(&root, "code", 0));

    let mut paths = vec![
        code.clone(),
        PathBuf::from(code.to_string_lossy().to_uppercase()),
    ];
    deduplicate_paths(&mut paths);
    assert_eq!(paths.len(), 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn custom_project_roots_are_canonicalized_and_deduplicated() {
    let root = temp_root("custom-root");
    fs::create_dir_all(&root).unwrap();
    let values = vec![
        root.to_string_lossy().to_string(),
        root.to_string_lossy().to_uppercase(),
        temp_root("missing").to_string_lossy().to_string(),
    ];
    let normalized = normalize_custom_project_roots(values);
    assert_eq!(normalized.len(), 1);
    assert!(normalized[0].is_dir());
    assert_eq!(
        directory_identity(&normalized[0]),
        directory_identity(&root)
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn custom_project_roots_are_scanned_before_broad_roots() {
    let root = temp_root("custom-priority");
    fs::create_dir_all(&root).unwrap();
    let plan = project_search_plan(std::slice::from_ref(&root), &[]);
    assert!(plan.first().is_some_and(|first| {
        first.mode == ProjectScoutMode::Deep && same_path(&first.path, &root)
    }));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn every_fixed_volume_is_added_as_a_shallow_probe() {
    let fixed_a = temp_root("fixed-plan-a");
    let fixed_b = temp_root("fixed-plan-b");
    fs::create_dir_all(&fixed_a).unwrap();
    fs::create_dir_all(&fixed_b).unwrap();

    let plan = project_search_plan(&[], &[fixed_a.clone(), fixed_b.clone()]);
    for fixed in [&fixed_a, &fixed_b] {
        assert!(plan.iter().any(|root| {
            root.mode == ProjectScoutMode::FixedVolumeProbe && same_path(&root.path, fixed)
        }));
    }

    fs::remove_dir_all(fixed_a).unwrap();
    fs::remove_dir_all(fixed_b).unwrap();
}

#[test]
fn deep_roots_take_precedence_over_duplicate_volume_probe_roots() {
    let root = temp_root("fixed-plan-priority");
    fs::create_dir_all(&root).unwrap();

    let plan = project_search_plan(std::slice::from_ref(&root), std::slice::from_ref(&root));
    let matches = plan
        .iter()
        .filter(|candidate| same_path(&candidate.path, &root))
        .collect::<Vec<_>>();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].mode, ProjectScoutMode::Deep);

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn duplicate_mount_points_are_deduplicated_by_directory_identity() {
    let root = temp_root("mount-dedup");
    fs::create_dir_all(&root).unwrap();
    let alias = PathBuf::from(root.to_string_lossy().to_uppercase());
    let mut roots = vec![root.clone(), alias];

    deduplicate_directory_roots(&mut roots);
    assert_eq!(roots.len(), 1);

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn fixed_volume_probe_promotes_marked_project_to_deep_scan() {
    let volume = temp_root("fixed-probe");
    let project = volume.join("misc").join("sample");
    let target = project.join("target");
    fs::create_dir_all(target.join("debug/.fingerprint")).unwrap();
    fs::write(
        project.join("Cargo.toml"),
        b"[package]\nname='sample'\nversion='0.1.0'\n",
    )
    .unwrap();

    let plan = vec![ProjectSearchRoot {
        path: volume.clone(),
        mode: ProjectScoutMode::FixedVolumeProbe,
    }];
    let queue = ProjectScoutQueue::from_plan(&plan);
    let diagnostics = Arc::new(ScanDiagnostics::default());
    let _guard = install_test_scan_diagnostics(diagnostics);
    let found = AtomicUsize::new(0);
    let volume_probe_tasks = AtomicUsize::new(1);
    let volume_probe_limit_reported = AtomicBool::new(false);
    let mut discovery = ProjectCacheDiscovery::default();

    while let Some(task) = queue.pop() {
        scan_project_cache_task(
            task,
            &queue,
            &found,
            &volume_probe_tasks,
            &volume_probe_limit_reported,
            &mut discovery,
        );
        queue.complete();
    }
    assert!(discovery.rust.iter().any(|path| same_path(path, &target)));

    fs::remove_dir_all(volume).unwrap();
}

#[test]
fn nested_project_roots_are_assigned_once() {
    let root = temp_root("assigned-root");
    let child = root.join("projects");
    fs::create_dir_all(&child).unwrap();
    let roots = vec![root.clone(), child.clone()];
    fs::write(child.join("package.json"), b"{}").unwrap();
    fs::create_dir(child.join(".turbo")).unwrap();
    let diagnostics = Arc::new(ScanDiagnostics::default());
    let _guard = install_test_scan_diagnostics(diagnostics.clone());
    let queue = ProjectScoutQueue::new(&roots);
    let found = AtomicUsize::new(0);
    let probes = AtomicUsize::new(0);
    let reported = AtomicBool::new(false);
    let mut discovery = ProjectCacheDiscovery::default();
    while let Some(task) = queue.pop() {
        scan_project_cache_task(task, &queue, &found, &probes, &reported, &mut discovery);
        queue.complete();
    }
    assert_eq!(discovery.node, vec![child.join(".turbo")]);
    assert_eq!(diagnostics.scout_tasks.load(Ordering::Relaxed), 2);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn scout_queue_does_not_finish_while_a_worker_can_enqueue_children() {
    let _guard = install_test_scan_diagnostics(Arc::new(ScanDiagnostics::default()));
    let root = temp_root("scout-queue-race");
    let queue = Arc::new(ProjectScoutQueue::new(std::slice::from_ref(&root)));
    let task = queue.pop().unwrap();
    let waiting = queue.clone();
    let waiter = std::thread::spawn(move || waiting.pop());
    std::thread::sleep(Duration::from_millis(10));
    let child = ProjectScoutTask {
        root: root.clone(),
        dir: root.join("child"),
        max_depth: 24,
        depth: 1,
        mode: ProjectScoutMode::Deep,
    };
    queue.push(child.clone());
    queue.complete();
    let received = waiter.join().unwrap().unwrap();
    assert!(same_path(&received.dir, &child.dir));
    queue.complete();
    let _ = task;
}

#[test]
fn directory_measure_cache_reuses_result_without_zeroing_later_categories() {
    let _guard = install_test_scan_diagnostics(Arc::new(ScanDiagnostics::default()));
    let root = temp_root("measure-cache");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("cache.bin"), vec![7u8; 64]).unwrap();
    let cache = Arc::new(Mutex::new(std::collections::HashMap::new()));
    let _cache_guard = ActiveScanDirectoryMeasures::install(cache.clone());

    let first = dir_size(&root);
    let second = dir_size(&root);

    assert_eq!(first, second);
    assert_eq!(first.1, 1);
    assert!(first.0 > 0);
    assert_eq!(cache.lock().unwrap().len(), 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn scanner_handles_many_small_files_and_deep_directories() {
    let _guard = install_test_scan_diagnostics(Arc::new(ScanDiagnostics::default()));
    let root = temp_root("performance");
    let mut leaf = root.clone();
    for depth in 0..20 {
        leaf = leaf.join(format!("level-{depth}"));
    }
    fs::create_dir_all(&leaf).unwrap();
    for index in 0..2_000 {
        fs::write(leaf.join(format!("file-{index}.tmp")), [index as u8]).unwrap();
    }

    let started = Instant::now();
    let (_size, count) = dir_size(&root);
    assert_eq!(count, 2_000);
    assert!(started.elapsed() < Duration::from_secs(10));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn cargo_config_target_dir_is_discovered() {
    let root = temp_root("cargo-config");
    let cargo_dir = root.join(".cargo");
    let target = root.join("shared-target");
    fs::create_dir_all(target.join("debug/.fingerprint")).unwrap();
    fs::create_dir_all(&cargo_dir).unwrap();
    fs::write(
        cargo_dir.join("config.toml"),
        b"[build]\ntarget-dir = \"shared-target\"\n",
    )
    .unwrap();
    let discovered = cargo_target_dir_from_config(&cargo_dir.join("config.toml")).unwrap();
    assert!(same_path(&discovered, &target));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn cargo_config_absolute_target_dir_is_preserved() {
    let root = temp_root("cargo-config-absolute");
    let cargo_dir = root.join(".cargo");
    let target = temp_root("cargo-config-external-target");
    fs::create_dir_all(target.join("release/.fingerprint")).unwrap();
    fs::create_dir_all(&cargo_dir).unwrap();
    fs::write(
        cargo_dir.join("config.toml"),
        format!(
            "[build]\ntarget-dir = {:?}\n",
            target.to_string_lossy().replace('\\', "/")
        ),
    )
    .unwrap();
    let discovered = cargo_target_dir_from_config(&cargo_dir.join("config.toml")).unwrap();
    assert!(same_path(&discovered, &target));
    fs::remove_dir_all(root).unwrap();
    fs::remove_dir_all(target).unwrap();
}

#[test]
fn project_level_cargo_target_dir_is_discovered_without_parent_manifest() {
    let root = temp_root("cargo-project-target");
    let cargo_dir = root.join(".cargo");
    let crate_dir = root.join("src-tauri");
    let target = root.join("target");
    fs::create_dir_all(target.join("debug/.fingerprint")).unwrap();
    fs::create_dir_all(&crate_dir).unwrap();
    fs::create_dir_all(&cargo_dir).unwrap();
    fs::write(
        crate_dir.join("Cargo.toml"),
        b"[package]\nname='sample'\nversion='0.1.0'\n",
    )
    .unwrap();
    fs::write(
        cargo_dir.join("config.toml"),
        b"[build]\ntarget-dir = \"target\"\n",
    )
    .unwrap();

    assert!(is_verified_rust_target(&target, "target"));
    let roots = vec![root.clone()];
    let queue = ProjectScoutQueue::new(&roots);
    let diagnostics = Arc::new(ScanDiagnostics::default());
    let _guard = install_test_scan_diagnostics(diagnostics);
    let found = AtomicUsize::new(0);
    let volume_probe_tasks = AtomicUsize::new(0);
    let volume_probe_limit_reported = AtomicBool::new(false);
    let mut discovery = ProjectCacheDiscovery::default();
    let task = queue.pop().unwrap();
    scan_project_cache_task(
        task,
        &queue,
        &found,
        &volume_probe_tasks,
        &volume_probe_limit_reported,
        &mut discovery,
    );
    queue.complete();
    assert!(discovery.rust.iter().any(|path| same_path(path, &target)));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn scan_depth_limit_is_reported() {
    let _guard = install_test_scan_diagnostics(Arc::new(ScanDiagnostics::default()));
    let root = temp_root("depth-warning");
    let child = root.join("child");
    fs::create_dir_all(&child).unwrap();
    fs::write(child.join("file.tmp"), b"data").unwrap();
    let mut result = DirectoryMeasure::default();
    let visited = Mutex::new(std::collections::HashSet::new());
    dir_size_recursive(&root, &mut result, &visited, 0, 0, None, FileRule::All);
    assert!(result
        .warnings
        .iter()
        .any(|warning| warning.contains("最大扫描深度")));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn generic_node_process_does_not_block_npm_or_bun_cache() {
    let processes = vec![RunningProcessInfo {
        name: "node.exe".into(),
        stem: "node".into(),
        command_paths: process_argument_path_keys(r"C:\Program Files\nodejs\node.exe"),
        cwd: Some(normalize_path_key(r"C:\Users\tester")),
    }];
    for cache in [
        r"C:\Users\tester\AppData\Local\npm-cache",
        r"C:\Users\tester\.bun\install\cache",
    ] {
        assert!(running_process_blockers_for_path("node-cache", cache, &processes).is_empty());
    }
    let uses_cache = vec![RunningProcessInfo {
        name: "node.exe".into(),
        stem: "node".into(),
        command_paths: process_argument_path_keys(
            r"--cache=C:\Users\tester\AppData\Local\npm-cache",
        ),
        cwd: None,
    }];
    assert_eq!(
        running_process_blockers_for_path(
            "node-cache",
            r"C:\Users\tester\AppData\Local\npm-cache",
            &uses_cache
        ),
        vec!["node.exe"]
    );
}

#[test]
fn active_project_build_only_blocks_its_own_verified_target() {
    let root = temp_root("project-process");
    let target = root.join("target");
    fs::create_dir_all(target.join("debug/.fingerprint")).unwrap();
    fs::write(root.join("Cargo.toml"), "[package]").unwrap();
    let process = vec![RunningProcessInfo {
        name: "cargo.exe".into(),
        stem: "cargo".into(),
        command_paths: Vec::new(),
        cwd: Some(normalize_path_key(&root.to_string_lossy())),
    }];
    assert_eq!(
        running_process_blockers_for_path("rust-target", &target.to_string_lossy(), &process),
        vec!["cargo.exe"]
    );
    assert!(
        running_process_blockers_for_path("rust-target", r"C:\elsewhere\target", &process)
            .is_empty()
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn project_cache_rules_require_markers_and_never_select_dependency_or_source_roots() {
    let root = temp_root("extra-cache-rules");
    fs::create_dir_all(root.join("node_modules/.cache")).unwrap();
    fs::create_dir_all(root.join("node_modules/.vite")).unwrap();
    fs::create_dir_all(root.join(".next/cache")).unwrap();
    assert!(nested_node_cache_dirs(&root).is_empty());
    fs::write(root.join("package.json"), "{}").unwrap();
    assert_eq!(nested_node_cache_dirs(&root).len(), 3);
    assert_eq!(
        verified_extra_project_cache(&root.join("node_modules"), "node_modules"),
        None
    );
    assert_eq!(
        verified_extra_project_cache(&root.join(".next"), ".next"),
        None
    );
    fs::create_dir_all(root.join("obj")).unwrap();
    assert_eq!(verified_extra_project_cache(&root.join("obj"), "obj"), None);
    fs::write(root.join("Test.csproj"), "<Project />").unwrap();
    fs::write(root.join("obj/project.assets.json"), "{}").unwrap();
    assert_eq!(
        verified_extra_project_cache(&root.join("obj"), "obj"),
        Some("dotnet-cache")
    );
    fs::create_dir_all(root.join("target/maven-status")).unwrap();
    assert_eq!(
        verified_extra_project_cache(&root.join("target"), "target"),
        None
    );
    fs::write(root.join("pom.xml"), "<project />").unwrap();
    assert_eq!(
        verified_extra_project_cache(&root.join("target"), "target"),
        Some("java-cache")
    );
    fs::create_dir_all(root.join("src/__pycache__")).unwrap();
    fs::write(root.join("src/main.py"), "print(1)").unwrap();
    fs::write(root.join("src/__pycache__/main.pyc"), "compiled").unwrap();
    assert!(is_verified_python_project_cache(
        &root.join("src/__pycache__"),
        "__pycache__"
    ));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn deep_project_discovery_visits_monorepo_packages_beyond_old_depth_limit() {
    let root = temp_root("monorepo-deep");
    let mut project = root.join("packages");
    for _ in 0..11 {
        project = project.join("p");
    }
    fs::create_dir_all(project.join("node_modules/.vite")).unwrap();
    fs::write(project.join("package.json"), "{}").unwrap();
    let roots = vec![root.clone()];
    let queue = ProjectScoutQueue::new(&roots);
    let _guard = install_test_scan_diagnostics(Arc::new(ScanDiagnostics::default()));
    let found = AtomicUsize::new(0);
    let probe_tasks = AtomicUsize::new(0);
    let reported = AtomicBool::new(false);
    let mut discovery = ProjectCacheDiscovery::default();
    while let Some(task) = queue.pop() {
        scan_project_cache_task(
            task,
            &queue,
            &found,
            &probe_tasks,
            &reported,
            &mut discovery,
        );
        queue.complete();
    }
    assert!(discovery
        .node
        .iter()
        .any(|cache| same_path(cache, &project.join("node_modules/.vite"))));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn browser_profiles_include_custom_and_alternative_browsers_but_exclude_user_data() {
    let root = temp_root("browser-profiles");
    let local = root.join("local");
    let roaming = root.join("roaming");
    let relatives = [
        "Google/Chrome/User Data/Named/Cache",
        "BraveSoftware/Brave-Browser/User Data/Default/GPUCache",
        "Mozilla/Firefox/Profiles/test/cache2",
    ];
    for relative in relatives {
        fs::create_dir_all(local.join(relative)).unwrap();
    }
    fs::write(
        local.join("Google/Chrome/User Data/Named/Preferences"),
        "{}",
    )
    .unwrap();
    fs::create_dir_all(local.join("Google/Chrome/User Data/Named/Local Storage")).unwrap();
    fs::create_dir_all(roaming.join("Opera Software/Opera GX Stable/Cache")).unwrap();
    let paths = browser_cache_dirs(&local, Some(&roaming));
    assert_eq!(paths.len(), 4);
    assert!(!paths.iter().any(|path| path.ends_with("Local Storage")));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn old_scan_remains_available_until_replaced_or_consumed() {
    let old = complete_test_scan(); // scanned_at_ms = 0, deliberately older than any previous TTL.
    store_scan(&old);
    assert!(cached_scan("other").is_none());
    assert!(take_cached_scan("other").is_none());
    let cached = cached_scan(&old.scan_id).expect("old scan remains available");
    assert!(scan_is_cleanable(&cached));
    assert!(take_cached_scan(&old.scan_id).is_some());
    assert!(take_cached_scan(&old.scan_id).is_none());
    assert!(cached_scan(&old.scan_id).is_none());

    store_scan(&old);
    let latest = ScanResult {
        scan_id: "new-scan".into(),
        ..old.clone()
    };
    store_scan(&latest);
    assert!(cached_scan(&old.scan_id).is_none());
    assert!(take_cached_scan(&latest.scan_id).is_some());
}

#[cfg(windows)]
#[test]
fn nested_cache_uses_most_specific_owner_for_totals_and_deletion() {
    let diagnostics = Arc::new(ScanDiagnostics::default());
    let _guard = install_test_scan_diagnostics(diagnostics.clone());
    let root = temp_root("nested-ownership");
    let parent = root.join("Temp");
    let child = parent.join("demo/.turbo");
    fs::create_dir_all(&child).unwrap();
    fs::write(parent.join("demo/package.json"), b"{}").unwrap();
    for file in [parent.join("old.tmp"), child.join("cache.bin")] {
        fs::write(&file, vec![1u8; 8192]).unwrap();
        File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_times(
                FileTimes::new().set_modified(SystemTime::now() - Duration::from_secs(9 * 86400)),
            )
            .unwrap();
    }
    let safe =
        scan_existing_dirs_category("win-temp", "temp", "test", vec![parent.clone()]).unwrap();
    let advanced =
        scan_existing_dirs_category("node-cache", "advanced", "test", vec![child.clone()]).unwrap();
    let scan = finalize_scan_result(
        vec![safe, advanced],
        &diagnostics,
        ColonyConfig {
            scout_workers: 1,
            engineer_workers: 1,
        },
        &std::collections::HashSet::new(),
        chrono::Local::now().timestamp_millis(),
    );
    assert_eq!(scan.total_file_count, 2);
    assert_eq!(scan.categories[0].file_count, 1);
    assert_eq!(scan.categories[1].file_count, 1);
    assert_eq!(
        scan.total_size_bytes,
        diagnostics
            .plan
            .lock()
            .unwrap()
            .files
            .values()
            .map(|f| f.allocated)
            .sum::<u64>()
    );
    let result = do_clean(None, scan.clone(), &["win-temp".into()], &[]);
    assert_eq!(result.deleted_files, 1);
    assert!(!parent.join("old.tmp").exists());
    assert!(child.join("cache.bin").exists());
    let result = do_clean(None, scan, &["node-cache".into()], &[]);
    assert_eq!(result.deleted_files, 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn cargo_configuration_rejects_project_and_ancestor_and_weak_markers() {
    let root = temp_root("cargo-mixed");
    let project = root.join("project");
    let config = project.join(".cargo/config.toml");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::create_dir_all(root.join("debug/.fingerprint")).unwrap();
    fs::create_dir_all(project.join("debug/.fingerprint")).unwrap();
    for dir in [".", ".."] {
        fs::write(&config, format!("[build]\ntarget-dir = '{dir}'")).unwrap();
        assert!(cargo_target_dir_from_config(&config).is_none());
    }
    let target = project.join("target");
    fs::create_dir_all(target.join("debug")).unwrap();
    assert!(!is_rust_target_artifact_dir(&target));
    fs::create_dir_all(target.join("debug/.fingerprint")).unwrap();
    assert!(is_rust_target_artifact_dir(&target));
    fs::write(target.join("Cargo.toml"), b"[package]").unwrap();
    assert!(!is_rust_target_artifact_dir(&target));
    fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
fn cargo_plan_preserves_unrelated_files_and_rechecks_mixed_targets() {
    let diagnostics = Arc::new(ScanDiagnostics::default());
    let _guard = install_test_scan_diagnostics(diagnostics.clone());
    let root = temp_root("cargo-scope");
    fs::create_dir_all(root.join("debug/.fingerprint")).unwrap();
    fs::create_dir_all(root.join("debug/deps/src")).unwrap();
    for file in [
        "debug/deps/output.rlib",
        "debug/deps/main.rs",
        "debug/deps/design.md",
        "debug/deps/main.cpp",
        "debug/deps/src/library.rlib",
        "notes.md",
        "debug/save.txt",
    ] {
        fs::write(root.join(file), vec![1u8; 8192]).unwrap();
    }
    let cat =
        scan_existing_dirs_category("rust-target", "test", "test", vec![root.clone()]).unwrap();
    let scan = finalize_scan_result(
        vec![cat],
        &diagnostics,
        ColonyConfig {
            scout_workers: 1,
            engineer_workers: 1,
        },
        &std::collections::HashSet::new(),
        chrono::Local::now().timestamp_millis(),
    );
    assert_eq!(scan.total_file_count, 1);
    assert!(diagnostics
        .plan
        .lock()
        .unwrap()
        .files
        .values()
        .next()
        .unwrap()
        .path
        .ends_with("output.rlib"));
    fs::write(root.join("Cargo.toml"), b"[package]").unwrap();
    let report = do_clean(None, scan, &["rust-target".into()], &[]);
    assert_eq!(report.deleted_files, 0);
    assert_eq!(report.paths[0].changed_files, 1);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
fn custom_roots_reject_bare_drive_and_relative_paths_before_canonicalization() {
    assert!(normalize_custom_project_roots(vec![
        "C:".into(),
        "C:\\".into(),
        ".".into(),
        "C:.".into()
    ])
    .is_empty());
}

#[test]
fn stop_is_preserved_until_guard_release_and_reset_with_next_task() {
    let _guard = install_test_scan_diagnostics(Arc::new(ScanDiagnostics::default()));
    let first = CleanupTaskGuard::acquire(CleanupTaskKind::Scanning).unwrap();
    assert!(!cancel_cleanup());
    assert!(cancel_cleanup_scan());
    assert!(SCAN_CANCEL_REQUESTED.load(Ordering::SeqCst));
    drop(first);
    assert!(!cancel_cleanup_scan());
    let _next = CleanupTaskGuard::acquire(CleanupTaskKind::Scanning).unwrap();
    assert!(!SCAN_CANCEL_REQUESTED.load(Ordering::SeqCst));
}

#[test]
fn marked_workspaces_extend_depth_without_following_dependencies_or_unbounded_markers() {
    let root = temp_root("adaptive-depth");
    fs::create_dir_all(root.join("node_modules/pkg/.turbo")).unwrap();
    fs::write(root.join("node_modules/pkg/package.json"), b"{}").unwrap();
    fs::create_dir_all(root.join(".next/cache")).unwrap();
    fs::write(root.join("package.json"), b"{}").unwrap();
    let mut level = root.clone();
    for depth in 1..=38 {
        level = level.join("p");
        fs::create_dir(&level).unwrap();
        if depth == 26 || depth == 35 || depth == 38 {
            fs::write(level.join("package.json"), b"{}").unwrap();
            fs::create_dir(level.join(".turbo")).unwrap();
        }
    }
    let diagnostics = Arc::new(ScanDiagnostics::default());
    let _guard = install_test_scan_diagnostics(diagnostics.clone());
    let queue = ProjectScoutQueue::new(std::slice::from_ref(&root));
    let found = AtomicUsize::new(0);
    let probes = AtomicUsize::new(0);
    let reported = AtomicBool::new(false);
    let mut discovery = ProjectCacheDiscovery::default();
    while let Some(task) = queue.pop() {
        scan_project_cache_task(task, &queue, &found, &probes, &reported, &mut discovery);
        queue.complete();
    }
    assert_eq!(discovery.node.len(), 3, "{:?}", discovery.node);
    assert_eq!(diagnostics.scout_tasks.load(Ordering::Relaxed), 37);
    assert!(diagnostics
        .snapshot()
        .3
        .iter()
        .any(|line| line.contains("深度边界")));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn weak_build_names_and_fake_project_markers_are_not_evidence() {
    let root = temp_root("weak-build");
    let build = root.join("build");
    fs::create_dir_all(&build).unwrap();
    fs::create_dir(root.join("package.json")).unwrap();
    assert!(!directory_has_project_marker(&root));
    fs::write(build.join("build.ninja"), b"rules").unwrap();
    assert!(!is_verified_cpp_build_dir(&build, "build"));
    fs::write(build.join(".ninja_log"), b"log").unwrap();
    assert!(is_verified_cpp_build_dir(&build, "build"));
    fs::write(build.join("CMakeLists.txt"), b"project").unwrap();
    assert!(!is_verified_cpp_build_dir(&build, "build"));
    fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
fn mixed_cache_file_rules_agree_across_parallel_scan_preview_and_clean() {
    let root = temp_root("scoped-rules");
    let diagnostics = Arc::new(ScanDiagnostics::default());
    let _guard = install_test_scan_diagnostics(diagnostics.clone());
    let queue = Arc::new(FileScanQueue::start(3));
    let _workers = ActiveScanFileQueue::install(queue);
    let cache = Arc::new(Mutex::new(std::collections::HashMap::new()));
    let _measures = ActiveScanDirectoryMeasures::install(cache);
    let old = SystemTime::now() - Duration::from_secs(20 * 86400);
    let mut categories = Vec::new();
    let mut keep = Vec::new();
    let mut remove = Vec::new();
    for (id, dir, hit, miss) in [
        ("win-temp", "Temp", "old.TMP", "draft.docx"),
        (
            "installer-cache",
            "SquirrelTemp",
            "update.NUPKG",
            "licence.pdf",
        ),
        (
            "python-cache",
            "__pycache__",
            "module.cpython-311.pyc",
            "module.py",
        ),
        ("cpp-cache", "build", "compiler/unit.obj", "unit.cpp"),
        ("dotnet-cache", "obj", "project.assets.json", "notes.json"),
        (
            "java-cache",
            "target",
            "classes/Sample.class",
            "Sample.java",
        ),
        ("wer-cache", "CrashDumps", "process.DMP", "report.txt"),
    ] {
        let path = root.join(dir);
        let protected = format!("src/{hit}");
        for file in [hit, miss, &protected] {
            let file = path.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, [7u8; 8192]).unwrap();
            File::options()
                .write(true)
                .open(&file)
                .unwrap()
                .set_times(FileTimes::new().set_modified(old))
                .unwrap();
        }
        if id == "win-temp" {
            let recent = path.join("new.tmp");
            fs::write(&recent, [1u8; 8192]).unwrap();
            keep.push(recent);
            // A cached, unrestricted measurement must not bypass the scoped rule.
            assert_eq!(dir_size_with_min_age(&path, Some(7)).1, 3);
        }
        remove.push(path.join(hit));
        keep.extend([path.join(miss), path.join(protected)]);
        let cat = scan_existing_dirs_category(id, id, id, vec![path]).unwrap();
        assert_eq!(cat.file_count, 1, "{id}");
        categories.push(cat);
    }
    let scan = finalize_scan_result(
        categories,
        &diagnostics,
        ColonyConfig {
            scout_workers: 1,
            engineer_workers: 3,
        },
        &std::collections::HashSet::new(),
        chrono::Local::now().timestamp_millis(),
    );
    assert!(scan.complete);
    assert_eq!(scan.total_file_count, remove.len() as u64);
    let ids: Vec<_> = scan
        .categories
        .iter()
        .map(|category| category.id.clone())
        .collect();
    let report = do_clean(None, scan, &ids, &[]);
    assert_eq!(report.deleted_files, remove.len() as u64, "{report:?}");
    assert!(keep.iter().all(|file| file.is_file()));
    assert!(remove.iter().all(|file| !file.exists()));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn package_and_go_caches_require_matching_bucket_layouts() {
    let root = temp_root("hash-buckets");
    fs::create_dir(&root).unwrap();
    // TEMP can use an 8.3 alias. Compare with the same resolved root as the scanner.
    let root = fs::canonicalize(root).unwrap();
    let diagnostics = Arc::new(ScanDiagnostics::default());
    let _guard = install_test_scan_diagnostics(diagnostics.clone());
    let npm = root.join("npm-cache");
    let go = root.join("custom-go-cache");
    let data = "a".repeat(124);
    let index = "c".repeat(60);
    let action = "d".repeat(64);
    let hits = [
        npm.join(format!("_cacache/content-v2/sha512/aa/bb/{data}")),
        npm.join(format!("_cacache/index-v5/00/af/{index}")),
        npm.join("_logs/2026-debug-0.log"),
        go.join(format!("dd/{action}-a")),
        go.join(format!("dd/{action}-d")),
    ];
    let misses = [
        npm.join("private.log"),
        npm.join("_npx/01/project/index.js"),
        npm.join("_logs/personal.txt"),
        npm.join(format!("_cacache/index-v5/zz/zz/{index}")),
        npm.join(format!("_cacache/content-v2/sha512/aa/bb/{index}")),
        go.join(format!("de/{action}-d")),
        go.join(format!("dd/{action}-x")),
        go.join("dd/main.go"),
        go.join("go.mod"),
    ];
    for file in hits.iter().chain(&misses) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, [2u8; 8192]).unwrap();
    }
    let categories = vec![
        scan_existing_dirs_category("go-cache", "go", "test", vec![go]).unwrap(),
        scan_existing_dirs_category("node-cache", "node", "test", vec![npm]).unwrap(),
    ];
    let scan = finalize_scan_result(
        categories,
        &diagnostics,
        ColonyConfig {
            scout_workers: 1,
            engineer_workers: 1,
        },
        &std::collections::HashSet::new(),
        chrono::Local::now().timestamp_millis(),
    );
    assert_eq!(scan.total_file_count, hits.len() as u64);
    let plan = scan.plan.lock().unwrap();
    assert!(hits.iter().all(|hit| plan
        .files
        .contains_key(&normalize_path_key(&hit.to_string_lossy()))));
    assert!(misses.iter().all(|miss| !plan
        .files
        .contains_key(&normalize_path_key(&miss.to_string_lossy()))));
    fs::remove_dir_all(root).unwrap();
}
