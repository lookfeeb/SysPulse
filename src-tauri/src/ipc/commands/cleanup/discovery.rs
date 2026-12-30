use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ProjectScoutMode {
    Deep,
    FixedVolumeProbe,
}

#[derive(Clone)]
pub(super) struct ProjectSearchRoot {
    pub(super) path: PathBuf,
    pub(super) mode: ProjectScoutMode,
}

pub(super) fn push_project_search_root(
    roots: &mut Vec<ProjectSearchRoot>,
    path: PathBuf,
    mode: ProjectScoutMode,
) {
    if !path.is_dir() {
        return;
    }
    if let Some(existing) = roots
        .iter_mut()
        .find(|existing| same_path(&existing.path, &path))
    {
        if mode == ProjectScoutMode::Deep {
            existing.mode = ProjectScoutMode::Deep;
        }
        return;
    }
    roots.push(ProjectSearchRoot { path, mode });
}

pub(super) fn project_search_plan(
    custom_roots: &[PathBuf],
    fixed_roots: &[PathBuf],
) -> Vec<ProjectSearchRoot> {
    let mut roots = Vec::new();
    for root in custom_roots {
        push_project_search_root(&mut roots, root.clone(), ProjectScoutMode::Deep);
    }
    if let Some(home) = dirs::home_dir() {
        push_project_search_root(&mut roots, home, ProjectScoutMode::Deep);
        for path in dedicated_user_roots() {
            push_project_search_root(&mut roots, path, ProjectScoutMode::Deep);
        }
    }
    for root in fixed_roots {
        // 常见开发容器直接深扫；卷根只做有预算的浅层侦察，命中项目标记后再提升。
        for path in dedicated_volume_roots(root) {
            push_project_search_root(&mut roots, path, ProjectScoutMode::Deep);
        }
        push_project_search_root(&mut roots, root.clone(), ProjectScoutMode::FixedVolumeProbe);
    }
    roots
}

#[derive(Default)]
pub(super) struct ProjectCacheDiscovery {
    pub(super) rust: Vec<PathBuf>,
    pub(super) cpp: Vec<PathBuf>,
    pub(super) python: Vec<PathBuf>,
    pub(super) node: Vec<PathBuf>,
    pub(super) dotnet: Vec<PathBuf>,
    pub(super) java: Vec<PathBuf>,
}

impl ProjectCacheDiscovery {
    fn add_extra(&mut self, category: &str, path: PathBuf) {
        match category {
            "node-cache" => self.node.push(path),
            "dotnet-cache" => self.dotnet.push(path),
            "java-cache" => self.java.push(path),
            _ => {}
        }
    }
}

pub(super) fn verified_extra_project_cache(path: &Path, name: &str) -> Option<&'static str> {
    let parent = path.parent()?;
    if matches!(name, ".turbo" | ".parcel-cache") && parent.join("package.json").is_file() {
        return Some("node-cache");
    }
    let container = parent
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if matches!(name, ".cache" | ".vite" | "cache")
        && parent
            .parent()
            .is_some_and(|root| root.join("package.json").is_file())
        && ((container.eq_ignore_ascii_case("node_modules") && matches!(name, ".cache" | ".vite"))
            || (container.eq_ignore_ascii_case(".next") && name == "cache"))
    {
        return Some("node-cache");
    }
    if name == "obj"
        && directory_has_extension(parent, &["csproj", "fsproj", "vbproj"])
        && path.join("project.assets.json").is_file()
    {
        return Some("dotnet-cache");
    }
    if (name == "target"
        && parent.join("pom.xml").is_file()
        && (path.join("maven-status").is_dir() || path.join("maven-archiver").is_dir()))
        || (name == ".gradle"
            && [
                "build.gradle",
                "build.gradle.kts",
                "settings.gradle",
                "settings.gradle.kts",
            ]
            .iter()
            .any(|marker| parent.join(marker).is_file()))
    {
        return Some("java-cache");
    }
    None
}

pub(super) fn nested_node_cache_dirs(project: &Path) -> Vec<PathBuf> {
    if !project.join("package.json").is_file() {
        return Vec::new();
    }
    ["node_modules/.cache", "node_modules/.vite", ".next/cache"]
        .iter()
        .filter_map(|relative| {
            let mut path = project.to_path_buf();
            for component in Path::new(relative).components() {
                path.push(component);
                let metadata = std::fs::symlink_metadata(&path).ok()?;
                if !metadata.is_dir() || metadata_is_reparse_point(&metadata) {
                    return None;
                }
            }
            safe_cleanup_root(&path)
        })
        .collect()
}

#[derive(Clone)]
pub(super) struct ProjectScoutTask {
    pub(super) root: PathBuf,
    pub(super) dir: PathBuf,
    pub(super) depth: u32,
    pub(super) max_depth: u32,
    pub(super) mode: ProjectScoutMode,
}

pub(super) struct ProjectScoutQueue {
    pub(super) tasks: Mutex<std::collections::VecDeque<ProjectScoutTask>>,
    pub(super) ready: Condvar,
    pub(super) pending: AtomicUsize,
    assigned_keys: std::collections::HashSet<String>,
    assigned_identities: std::collections::HashSet<FileIdentity>,
}

pub(super) const PROJECT_SCOUT_QUEUE_CAPACITY: usize = 4096;

impl ProjectScoutQueue {
    #[cfg(test)]
    pub(super) fn new(roots: &[PathBuf]) -> Self {
        let roots = roots
            .iter()
            .cloned()
            .map(|path| ProjectSearchRoot {
                path,
                mode: ProjectScoutMode::Deep,
            })
            .collect::<Vec<_>>();
        Self::from_plan(&roots)
    }

    pub(super) fn from_plan(roots: &[ProjectSearchRoot]) -> Self {
        let tasks = roots
            .iter()
            .map(|root| ProjectScoutTask {
                root: root.path.clone(),
                dir: root.path.clone(),
                depth: 0,
                max_depth: project_search_depth(&root.path),
                mode: root.mode,
            })
            .collect::<std::collections::VecDeque<_>>();
        Self {
            pending: AtomicUsize::new(tasks.len()),
            tasks: Mutex::new(tasks),
            ready: Condvar::new(),
            assigned_keys: roots
                .iter()
                .map(|root| normalize_path_key(&root.path.to_string_lossy()))
                .collect(),
            assigned_identities: roots
                .iter()
                .filter_map(|root| directory_identity(&root.path))
                .collect(),
        }
    }

    pub(super) fn push(&self, task: ProjectScoutTask) -> bool {
        let mut tasks = self
            .tasks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if tasks.len() >= PROJECT_SCOUT_QUEUE_CAPACITY {
            return false;
        }
        self.pending.fetch_add(1, Ordering::Relaxed);
        tasks.push_back(task);
        self.ready.notify_one();
        true
    }

    fn is_assigned_root(&self, path: &Path) -> bool {
        self.assigned_keys
            .contains(&normalize_path_key(&path.to_string_lossy()))
            || directory_identity(path)
                .is_some_and(|identity| self.assigned_identities.contains(&identity))
    }

    pub(super) fn pop(&self) -> Option<ProjectScoutTask> {
        let mut tasks = self
            .tasks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        loop {
            if SCAN_CANCEL_REQUESTED.load(Ordering::Relaxed) {
                self.pending.fetch_sub(tasks.len(), Ordering::AcqRel);
                tasks.clear();
                self.ready.notify_all();
                return None;
            }
            if let Some(task) = tasks.pop_front() {
                return Some(task);
            }
            if self.pending.load(Ordering::Acquire) == 0 {
                return None;
            }
            tasks = self
                .ready
                .wait(tasks)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    pub(super) fn complete(&self) {
        let _tasks = self
            .tasks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.pending.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.ready.notify_all();
        }
    }
}

pub(super) fn discover_project_caches(
    custom_roots: &[PathBuf],
    hotspot_roots: &[PathBuf],
    scout_workers: usize,
) -> ProjectCacheDiscovery {
    let mut discovery = ProjectCacheDiscovery::default();
    for path in hotspot_roots {
        let name = path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_lowercase();
        if is_verified_rust_target(path, &name) {
            discovery.rust.push(path.clone());
        } else if is_verified_cpp_build_dir(path, &name) {
            discovery.cpp.push(path.clone());
        } else if is_verified_python_project_cache(path, &name) {
            discovery.python.push(path.clone());
        } else if let Some(category) = verified_extra_project_cache(path, &name) {
            discovery.add_extra(category, path.clone());
        }
    }

    let fixed_roots = fixed_disk_roots();
    let search_plan = project_search_plan(custom_roots, &fixed_roots);
    let queue = Arc::new(ProjectScoutQueue::from_plan(&search_plan));
    let volume_probe_tasks = Arc::new(AtomicUsize::new(
        search_plan
            .iter()
            .filter(|root| root.mode == ProjectScoutMode::FixedVolumeProbe)
            .count(),
    ));
    let volume_probe_limit_reported = Arc::new(AtomicBool::new(false));
    let found = Arc::new(AtomicUsize::new(
        discovery.rust.len()
            + discovery.cpp.len()
            + discovery.python.len()
            + discovery.node.len()
            + discovery.dotnet.len()
            + discovery.java.len(),
    ));
    let workers = (1..scout_workers.max(1))
        .filter_map(|index| {
            let queue = queue.clone();
            let found = found.clone();
            let volume_probe_tasks = volume_probe_tasks.clone();
            let volume_probe_limit_reported = volume_probe_limit_reported.clone();
            std::thread::Builder::new()
                .name(format!("cleanup-scout-{index}"))
                .spawn(move || {
                    run_project_scout(
                        &queue,
                        &found,
                        &volume_probe_tasks,
                        &volume_probe_limit_reported,
                    )
                })
                .ok()
        })
        .collect::<Vec<_>>();
    let local = run_project_scout(
        &queue,
        &found,
        &volume_probe_tasks,
        &volume_probe_limit_reported,
    );
    for mut part in std::iter::once(local).chain(workers.into_iter().map(|worker| {
        worker.join().unwrap_or_else(|_| {
            with_scan_diagnostics(|diagnostics| {
                diagnostics.truncated.store(true, Ordering::Relaxed);
                diagnostics.warn("项目发现线程异常，结果不完整");
            });
            ProjectCacheDiscovery::default()
        })
    })) {
        discovery.rust.append(&mut part.rust);
        discovery.cpp.append(&mut part.cpp);
        discovery.python.append(&mut part.python);
        discovery.node.append(&mut part.node);
        discovery.dotnet.append(&mut part.dotnet);
        discovery.java.append(&mut part.java);
    }
    deduplicate_paths(&mut discovery.rust);
    deduplicate_paths(&mut discovery.cpp);
    deduplicate_paths(&mut discovery.python);
    deduplicate_paths(&mut discovery.node);
    deduplicate_paths(&mut discovery.dotnet);
    deduplicate_paths(&mut discovery.java);
    discovery
}

fn run_project_scout(
    queue: &ProjectScoutQueue,
    found: &AtomicUsize,
    probes: &AtomicUsize,
    reported: &AtomicBool,
) -> ProjectCacheDiscovery {
    let mut discovery = ProjectCacheDiscovery::default();
    while let Some(task) = queue.pop() {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            scan_project_cache_task(task, queue, found, probes, reported, &mut discovery);
        }));
        // Always retire the parent so other consumers cannot wait forever.
        queue.complete();
        if outcome.is_err() {
            with_scan_diagnostics(|diagnostics| {
                diagnostics.truncated.store(true, Ordering::Relaxed);
                diagnostics.warn("项目目录任务异常，结果不完整");
            });
        }
    }
    discovery
}

pub(super) fn normalize_custom_project_roots(roots: Vec<String>) -> Vec<PathBuf> {
    let mut paths = roots
        .into_iter()
        .take(16)
        .filter_map(|value| {
            let path = PathBuf::from(value.trim_matches('"'));
            if !path.is_absolute() || is_volume_root(&path) {
                return None;
            }
            safe_cleanup_root(&path).filter(|path| is_safe_project_root(path))
        })
        .collect::<Vec<_>>();
    deduplicate_paths(&mut paths);
    paths
}

pub(super) fn is_safe_project_root(path: &Path) -> bool {
    if is_volume_root(path) {
        return false;
    }
    let normalized = normalize_path_key(&path.to_string_lossy());
    let dangerous_roots = [
        std::env::var("WINDIR").ok().map(PathBuf::from),
        std::env::var("ProgramFiles").ok().map(PathBuf::from),
        std::env::var("ProgramFiles(x86)").ok().map(PathBuf::from),
        std::env::var("ProgramData").ok().map(PathBuf::from),
        dirs::data_local_dir(),
        dirs::data_dir(),
    ];
    !dangerous_roots.into_iter().flatten().any(|dangerous| {
        let dangerous = normalize_path_key(&dangerous.to_string_lossy());
        normalized == dangerous
            || dangerous
                .strip_prefix(&normalized)
                .is_some_and(|suffix| suffix.starts_with('\\'))
    })
}

pub(super) fn scan_project_cache_task(
    task: ProjectScoutTask,
    queue: &ProjectScoutQueue,
    found: &AtomicUsize,
    volume_probe_tasks: &AtomicUsize,
    volume_probe_limit_reported: &AtomicBool,
    discovery: &mut ProjectCacheDiscovery,
) {
    let Some(diagnostics) = current_scan_diagnostics() else {
        return;
    };
    diagnostics.dispatch_scout();
    diagnostics.progress("scout", "正在并发发现项目缓存", Some(&task.dir));
    if !diagnostics.should_continue(&task.dir) {
        return;
    }
    if !std::fs::symlink_metadata(&task.dir)
        .is_ok_and(|meta| meta.is_dir() && !metadata_is_reparse_point(&meta))
    {
        diagnostics.skip_expected(1);
        return;
    }
    let entries = match std::fs::read_dir(&task.dir) {
        Ok(entries) => entries,
        Err(error) => {
            diagnostics.warn(format!(
                "{}: 读取项目目录失败: {}",
                task.dir.display(),
                error
            ));
            return;
        }
    };
    // ReadDir carries the attributes on Windows. Keep only child names while
    // looking for project markers; don't stat package.json or open two Cargo
    // configs in every ordinary source folder. Bound the buffer for wide trees.
    let marked = std::cell::Cell::new(false);
    let mut children = entries
        .take_while(|_| diagnostics.try_visit(&task.dir))
        .filter_map(|entry| {
            let entry = entry
                .map_err(|error| {
                    diagnostics.warn(format!(
                        "{}: 读取项目目录项失败: {}",
                        task.dir.display(),
                        error
                    ));
                })
                .ok()?;
            let metadata = entry
                .metadata()
                .map_err(|error| {
                    diagnostics.warn(format!(
                        "{}: 读取元数据失败: {}",
                        entry.path().display(),
                        error
                    ));
                })
                .ok()?;
            if metadata_is_reparse_point(&metadata) {
                diagnostics.skip_expected(1);
                return None;
            }
            if metadata.is_dir() {
                return Some(entry.file_name());
            }
            if !marked.get() && metadata.is_file() && is_project_marker(&entry.file_name()) {
                marked.set(true);
            }
            None
        });
    const BUFFER: usize = 1024;
    let buffered: Vec<_> = children.by_ref().take(BUFFER).collect();
    if !diagnostics.should_continue(&task.dir) {
        return;
    }
    let project =
        marked.get() || (buffered.len() == BUFFER && directory_has_project_marker(&task.dir));
    let mut scan_root = task.root;
    let mut scan_depth = task.depth;
    let mut scan_mode = task.mode;
    let mut max_depth = task.max_depth;
    if project && scan_mode == ProjectScoutMode::FixedVolumeProbe {
        scan_root = task.dir.clone();
        scan_depth = 0;
        scan_mode = ProjectScoutMode::Deep;
        max_depth = project_search_depth(&scan_root);
    }
    // Let verified workspaces reach nested packages. Repeated manifests
    // cannot reset the absolute depth limit.
    if project {
        max_depth = max_depth.max((scan_depth + 28).min(36));
    }
    let mut checked_node = false;
    for child_name in buffered.into_iter().chain(children) {
        if !diagnostics.should_continue(&task.dir) {
            return;
        }
        if found.load(Ordering::Relaxed) >= MAX_PROJECT_CACHE_PATHS {
            if !diagnostics.truncated.swap(true, Ordering::Relaxed) {
                diagnostics.warn(format!(
                    "项目缓存候选达到 {} 项，已停止发现",
                    MAX_PROJECT_CACHE_PATHS
                ));
            }
            return;
        }
        let path = task.dir.join(&child_name);
        let name = child_name.to_string_lossy().to_ascii_lowercase();
        if matches!(name.as_str(), "node_modules" | ".next") {
            if !checked_node {
                checked_node = true;
                for cache in nested_node_cache_dirs(&task.dir) {
                    discovery.node.push(cache);
                    found.fetch_add(1, Ordering::Relaxed);
                }
            }
            // Only inspect the known cache subdirectories, not dependencies or bundled output.
            continue;
        }
        if name == ".cargo" {
            if let Some(target) = cargo_config_target_from_project_root(&task.dir) {
                discovery.rust.push(target);
                found.fetch_add(1, Ordering::Relaxed);
            }
            continue;
        }
        if queue.is_assigned_root(&path) {
            diagnostics.skip_expected(1);
            continue;
        }
        if is_verified_rust_target(&path, &name) {
            discovery.rust.push(path);
            found.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        if is_verified_cpp_build_dir(&path, &name) {
            discovery.cpp.push(path);
            found.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        if is_verified_python_project_cache(&path, &name) {
            discovery.python.push(path);
            found.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        if let Some(category) = verified_extra_project_cache(&path, &name) {
            discovery.add_extra(category, path);
            found.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        if should_skip_project_path(&scan_root, &name, scan_depth) {
            continue;
        }
        let next_mode = match scan_mode {
            ProjectScoutMode::Deep => (scan_depth < max_depth).then_some(ProjectScoutMode::Deep),
            ProjectScoutMode::FixedVolumeProbe => {
                if is_project_container_name(&name) {
                    Some(ProjectScoutMode::Deep)
                } else if scan_depth < FIXED_VOLUME_PROBE_DEPTH {
                    Some(ProjectScoutMode::FixedVolumeProbe)
                } else if directory_has_project_marker(&path) {
                    // 到达浅侦察边界时仍检查下一层目录自身，避免漏掉名称不典型的项目根。
                    Some(ProjectScoutMode::Deep)
                } else {
                    None
                }
            }
        };
        if next_mode.is_none() {
            diagnostics.warn(format!(
                "{}: 已达到项目发现深度边界；可将此目录加入扫描根继续检查",
                path.display()
            ));
        }
        if let Some(next_mode) = next_mode {
            if next_mode == ProjectScoutMode::FixedVolumeProbe
                && volume_probe_tasks
                    .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                        (value < MAX_FIXED_VOLUME_PROBE_TASKS).then_some(value + 1)
                    })
                    .is_err()
            {
                diagnostics.skip_expected(1);
                if !volume_probe_limit_reported.swap(true, Ordering::Relaxed) {
                    diagnostics.warn(format!(
                        "固定分区浅层侦察超过 {} 个目录预算，已保留已发现候选并停止扩展",
                        MAX_FIXED_VOLUME_PROBE_TASKS
                    ));
                }
                continue;
            }
            let promote = scan_mode == ProjectScoutMode::FixedVolumeProbe
                && next_mode == ProjectScoutMode::Deep;
            let child = ProjectScoutTask {
                root: if promote {
                    path.clone()
                } else {
                    scan_root.clone()
                },
                max_depth: if promote {
                    project_search_depth(&path)
                } else {
                    max_depth
                },
                dir: path,
                depth: if promote { 0 } else { scan_depth + 1 },
                mode: next_mode,
            };
            if !queue.push(child.clone()) {
                scan_project_cache_task(
                    child,
                    queue,
                    found,
                    volume_probe_tasks,
                    volume_probe_limit_reported,
                    discovery,
                );
            }
        }
    }
}

pub(super) fn is_project_container_name(name: &str) -> bool {
    const CONTAINER_NAMES: &[&str] = &[
        "code",
        "dev",
        "develop",
        "development",
        "git",
        "github",
        "gitlab",
        "project",
        "projects",
        "repo",
        "repos",
        "repository",
        "repositories",
        "source",
        "sources",
        "src",
        "workspace",
        "workspaces",
        "www",
    ];
    CONTAINER_NAMES.contains(&name)
}

fn is_project_marker(name: &std::ffi::OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    matches!(
        name.to_ascii_lowercase().as_str(),
        "cargo.toml"
            | "package.json"
            | "pnpm-workspace.yaml"
            | "pyproject.toml"
            | "setup.py"
            | "setup.cfg"
            | "tox.ini"
            | "go.mod"
            | "cmakelists.txt"
            | "meson.build"
            | "xmake.lua"
            | "build.gradle"
            | "build.gradle.kts"
            | "settings.gradle"
            | "settings.gradle.kts"
            | "pom.xml"
    ) || name.rsplit_once('.').is_some_and(|(_, ext)| {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "sln" | "vcxproj" | "csproj" | "fsproj" | "vbproj"
        )
    })
}

pub(super) fn directory_has_project_marker(path: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(path) else {
        return false;
    };
    let diagnostics = current_scan_diagnostics();
    for entry in entries {
        if diagnostics.as_ref().is_some_and(|d| !d.try_visit(path)) {
            break;
        }
        let Ok(entry) = entry else { continue };
        if is_project_marker(&entry.file_name())
            && entry
                .metadata()
                .is_ok_and(|meta| meta.is_file() && !metadata_is_reparse_point(&meta))
        {
            return true;
        }
    }
    false
}

pub(super) fn project_search_depth(root: &Path) -> u32 {
    if dirs::home_dir().is_some_and(|home| same_path(&home, root)) {
        return 12;
    }
    if is_volume_root(root) {
        return 12;
    }
    let is_broad_user_root = [
        dirs::desktop_dir(),
        dirs::document_dir(),
        dirs::download_dir(),
    ]
    .into_iter()
    .flatten()
    .any(|path| same_path(&path, root));
    if is_broad_user_root {
        16
    } else {
        24
    }
}

pub(super) fn should_skip_project_path(root: &Path, name: &str, depth: u32) -> bool {
    if name == ".git" || name == ".svn" || name == ".hg" {
        return true;
    }
    let always_skip = matches!(
        name,
        "appdata"
            | "node_modules"
            | "target"
            | "vendor"
            | ".gradle"
            | ".m2"
            | ".nuget"
            | ".cargo"
            | ".rustup"
            | ".cache"
            | ".venv"
            | "venv"
            | "__pycache__"
            | "$recycle.bin"
            | "system volume information"
            | "windows"
            | "program files"
            | "program files (x86)"
            | "programdata"
            | "recovery"
            | "msocache"
    ) || (depth == 0 && name.starts_with('.'));
    if always_skip {
        return true;
    }
    if depth != 0 {
        return false;
    }
    // Dedicated roots have already been assigned by the queue. Avoid resolving
    // special folders and reopening each of them for every child of a root.
    (name == "users" && is_volume_root(root))
        || (matches!(
            name,
            "contacts"
                | "favorites"
                | "links"
                | "music"
                | "pictures"
                | "saved games"
                | "searches"
                | "videos"
                | "3d objects"
        ) && dirs::home_dir().is_some_and(|home| same_path(&home, root)))
}

pub(super) fn dedicated_user_roots() -> Vec<PathBuf> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    [
        dirs::desktop_dir(),
        dirs::document_dir(),
        dirs::download_dir(),
        Some(home.join("OneDrive")),
        Some(home.join("source").join("repos")),
        Some(home.join("projects")),
        Some(home.join("code")),
        Some(home.join("src")),
        Some(home.join("dev")),
    ]
    .into_iter()
    .flatten()
    .filter(|path| !is_volume_root(path) && path.is_dir())
    .collect()
}

pub(super) fn dedicated_volume_roots(root: &Path) -> Vec<PathBuf> {
    ["Code", "code", "Dev", "dev", "Projects", "projects", "src"]
        .into_iter()
        .map(|name| root.join(name))
        .filter(|path| path.exists())
        .collect()
}

pub(super) fn same_path(left: &Path, right: &Path) -> bool {
    if normalize_path_key(&left.to_string_lossy()) == normalize_path_key(&right.to_string_lossy()) {
        return true;
    }
    match (directory_identity(left), directory_identity(right)) {
        (Some(left), Some(right)) => left == right,
        _ => false,
    }
}

pub(super) fn is_volume_root(path: &Path) -> bool {
    path.parent().is_none() || path.parent().is_some_and(|parent| parent == path)
}

pub(super) fn is_verified_rust_target(path: &Path, name: &str) -> bool {
    if name != "target" || !is_rust_target_artifact_dir(path) {
        return false;
    }
    let Some(parent) = path.parent() else {
        return false;
    };
    parent.join("Cargo.toml").is_file()
        || cargo_config_target_from_project_root(parent)
            .is_some_and(|target| same_path(&target, path))
}

pub(super) fn is_rust_target_artifact_dir(path: &Path) -> bool {
    // A profile name or CACHEDIR.TAG alone is not proof of a Cargo output directory.
    if !path.is_absolute()
        || !is_safe_project_root(path)
        || [
            "Cargo.toml",
            "Cargo.lock",
            ".cargo",
            ".git",
            "src",
            "package.json",
            "pyproject.toml",
        ]
        .iter()
        .any(|marker| path.join(marker).exists())
    {
        return false;
    }
    path.join(".rustc_info.json").is_file()
        || ["debug", "release"].iter().any(|profile| {
            let dir = path.join(profile);
            dir.join(".fingerprint").is_dir()
                || (dir.join("deps").is_dir() && dir.join("build").is_dir())
        })
}

pub(super) fn is_verified_cpp_build_dir(path: &Path, name: &str) -> bool {
    // Reject ordinary source/container names before probing build marker files.
    if !matches!(
        name,
        "build"
            | "build-debug"
            | "build-release"
            | "cmake-build-debug"
            | "cmake-build-release"
            | "cmake-build-relwithdebinfo"
            | "debug"
            | "release"
            | "relwithdebinfo"
            | "obj"
            | "bin"
    ) {
        return false;
    }
    if ["CMakeLists.txt", "meson.build", "xmake.lua", ".git", "src"]
        .iter()
        .any(|marker| path.join(marker).exists())
    {
        return false;
    }
    let generated = |dir: &Path| {
        (dir.join("CMakeCache.txt").is_file() && dir.join("CMakeFiles").is_dir())
            || (dir.join("build.ninja").is_file()
                && (dir.join("meson-private").is_dir()
                    || dir.join(".ninja_log").is_file()
                    || dir.join(".ninja_deps").is_file()))
            || (dir.join(".objs").is_dir()
                && dir
                    .parent()
                    .is_some_and(|parent| parent.join("xmake.lua").is_file()))
    };
    if matches!(name, "debug" | "release" | "relwithdebinfo") {
        return generated(path) || path.parent().is_some_and(generated);
    }
    if matches!(name, "obj" | "bin") {
        let Some(project_root) = path.parent() else {
            return false;
        };
        let has_msbuild_project = directory_has_extension(project_root, &["vcxproj"]);
        let has_generated_content = path.join("Debug").is_dir()
            || path.join("Release").is_dir()
            || directory_has_extension(path, &["obj", "pch", "pdb", "ilk", "tlog"]);
        return has_msbuild_project && has_generated_content;
    }
    generated(path)
}

pub(super) fn directory_has_extension(path: &Path, extensions: &[&str]) -> bool {
    let Ok(entries) = std::fs::read_dir(path) else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry.file_type().is_ok_and(|kind| kind.is_file())
            && entry
                .path()
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    extensions
                        .iter()
                        .any(|value| extension.eq_ignore_ascii_case(value))
                })
    })
}

pub(super) fn is_verified_python_project_cache(path: &Path, name: &str) -> bool {
    if name == "__pycache__" {
        return directory_has_extension(path, &["pyc"])
            && path.parent().is_some_and(|parent| {
                directory_has_extension(parent, &["py"])
                    || parent.ancestors().take(8).any(|root| {
                        ["pyproject.toml", "setup.py", "setup.cfg"]
                            .iter()
                            .any(|marker| root.join(marker).is_file())
                    })
            });
    }
    if !matches!(
        name,
        ".mypy_cache" | ".pytest_cache" | ".ruff_cache" | ".tox" | ".nox"
    ) {
        return false;
    }
    let Some(project_root) = path.parent() else {
        return false;
    };
    project_root.join("pyproject.toml").is_file()
        || project_root.join("setup.py").is_file()
        || project_root.join("setup.cfg").is_file()
        || project_root.join("tox.ini").is_file()
}

pub(super) fn deduplicate_directory_roots(paths: &mut Vec<PathBuf>) {
    let mut seen = std::collections::HashSet::new();
    let mut identities = std::collections::HashSet::new();
    paths.retain(|path| {
        let key = normalize_path_key(&path.to_string_lossy());
        if !seen.insert(key) {
            return false;
        }
        match directory_identity(path) {
            Some(identity) => identities.insert(identity),
            None => true,
        }
    });
}

pub(super) fn deduplicate_paths(paths: &mut Vec<PathBuf>) {
    deduplicate_directory_roots(paths);
}
