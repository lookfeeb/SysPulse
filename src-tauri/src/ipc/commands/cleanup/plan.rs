use super::*;
use std::collections::BTreeMap;

// Server-owned, bounded inventory. Never accepted from the webview. Keeping the
// inventory with the scan also prevents a later scan from changing a clean job.
const MAX_PLAN_BYTES: usize = 192 * 1024 * 1024;

#[derive(Debug, Clone)]
pub(super) struct PlannedFile {
    pub path: PathBuf,
    pub identity: FileIdentity,
    pub modified: SystemTime,
    pub created: SystemTime,
    pub length: u64,
    pub allocated: u64,
}

#[derive(Debug, Default)]
pub(super) struct FilePlan {
    pub files: BTreeMap<String, PlannedFile>,
    bytes: usize,
}

impl FilePlan {
    pub fn record(&mut self, file: PlannedFile) -> bool {
        let key = normalize_path_key(&file.path.to_string_lossy());
        let cost = key.len() + file.path.as_os_str().len() * 2 + 192;
        let std::collections::btree_map::Entry::Vacant(entry) = self.files.entry(key) else {
            return true;
        };
        if self.bytes.saturating_add(cost) > MAX_PLAN_BYTES {
            return false;
        }
        self.bytes += cost;
        entry.insert(file);
        true
    }

    // Resolve ownership before applying user selection. A child stays a boundary
    // even when its category is unchecked or its own rules reject the file.
    pub(super) fn finalize(&mut self, categories: &mut [CleanupCategory], scanned_at_ms: i64) {
        let roots = PlanRoots::new(categories);
        let mut seen = std::collections::HashSet::new();
        for category in categories.iter_mut() {
            for root in &mut category.paths {
                root.size_bytes = 0;
                root.file_count = 0;
            }
        }
        self.files.retain(|key, file| {
            let Some((index, path_index, rule, relative)) = roots.owner(key) else {
                return false;
            };
            let category = &mut categories[index];
            let root = &mut category.paths[path_index];
            if !eligible(
                &category.id,
                category.min_age_days,
                rule,
                relative,
                file,
                scanned_at_ms,
            ) {
                return false;
            }
            if seen.insert((index, path_index, file.identity)) {
                root.size_bytes += file.allocated;
                root.file_count += 1;
            }
            true
        });
        for category in categories {
            category.paths.retain(|root| root.file_count != 0);
            category.file_count = category.paths.iter().map(|p| p.file_count).sum();
            category.size_bytes = category.paths.iter().map(|p| p.size_bytes).sum();
        }
    }

    pub(super) fn selected_files<'a>(
        &'a self,
        scan: &ScanResult,
        ids: &[String],
        excluded: &[String],
    ) -> BTreeMap<(usize, usize), Vec<&'a PlannedFile>> {
        let roots = PlanRoots::new(&scan.categories);
        let excluded: std::collections::HashSet<_> =
            excluded.iter().map(|p| normalize_path_key(p)).collect();
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for (i, category) in scan.categories.iter().enumerate() {
            if !ids.contains(&category.id) {
                continue;
            }
            for (j, root) in category.paths.iter().enumerate() {
                let key = normalize_path_key(&root.path);
                if excluded.contains(&key) {
                    continue;
                }
                groups.insert((i, j), Vec::new());
            }
        }
        for (key, file) in &self.files {
            let Some((i, j, rule, relative)) = roots.owner(key) else {
                continue;
            };
            let Some(files) = groups.get_mut(&(i, j)) else {
                continue;
            };
            let category = &scan.categories[i];
            if eligible(
                &category.id,
                category.min_age_days,
                rule,
                relative,
                file,
                scan.scanned_at_ms,
            ) {
                files.push(file);
            }
        }
        groups
    }

    #[cfg(test)]
    pub fn under<'a>(&'a self, root: &Path) -> impl Iterator<Item = &'a PlannedFile> + 'a {
        let prefix = format!("{}\\", normalize_path_key(&root.to_string_lossy()));
        self.files
            .range(prefix.clone()..)
            .take_while(move |(key, _)| key.starts_with(&prefix))
            .map(|(_, file)| file)
    }
}

struct PlanRoots(std::collections::HashMap<String, (usize, usize, FileRule)>);

impl PlanRoots {
    fn new(categories: &[CleanupCategory]) -> Self {
        let mut roots = std::collections::HashMap::new();
        for (i, category) in categories.iter().enumerate() {
            for (j, root) in category.paths.iter().enumerate() {
                roots
                    .entry(normalize_path_key(&root.path))
                    .or_insert_with(|| {
                        (
                            i,
                            j,
                            FileRule::for_root(&category.id, Path::new(&root.path)),
                        )
                    });
            }
        }
        Self(roots)
    }

    fn owner<'a>(&self, key: &'a str) -> Option<(usize, usize, FileRule, &'a str)> {
        key.rmatch_indices('\\').find_map(|(split, _)| {
            self.0
                .get(&key[..split])
                .map(|&(i, j, rule)| (i, j, rule, &key[split + 1..]))
        })
    }
}

// The same rule gates expensive file-handle work, the preview and deletion.
// Directory names alone are not enough in shared temp and build directories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum FileRule {
    All,
    Temp,
    Installer,
    Bytecode,
    Cpp,
    Dotnet,
    Maven,
    CrashDump,
    Conda,
    CargoRegistry,
    Go,
    Npm,
}

impl FileRule {
    pub(super) fn for_root(id: &str, root: &Path) -> Self {
        let leaf = root
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        match id {
            "win-temp" => Self::Temp,
            "go-cache" => Self::Go,
            "node-cache"
                if leaf.eq_ignore_ascii_case(".npm") || leaf.eq_ignore_ascii_case("npm-cache") =>
            {
                Self::Npm
            }
            "python-cache" if leaf.eq_ignore_ascii_case("pkgs") => Self::Conda,
            "rust-target"
                if normalize_path_key(&root.to_string_lossy())
                    .ends_with(r"\.cargo\registry\cache") =>
            {
                Self::CargoRegistry
            }
            "installer-cache" => Self::Installer,
            "python-cache" if leaf.eq_ignore_ascii_case("__pycache__") => Self::Bytecode,
            "cpp-cache"
                if ![".ccache", "ccache", "sccache", "archives"]
                    .iter()
                    .any(|n| leaf.eq_ignore_ascii_case(n)) =>
            {
                Self::Cpp
            }
            "dotnet-cache" if leaf.eq_ignore_ascii_case("obj") => Self::Dotnet,
            "java-cache" if leaf.eq_ignore_ascii_case("target") => Self::Maven,
            "wer-cache" if leaf.eq_ignore_ascii_case("CrashDumps") => Self::CrashDump,
            _ => Self::All,
        }
    }

    pub(super) fn descend(self, name: &str, depth: u32) -> bool {
        match self {
            Self::All => true,
            Self::Go => {
                depth == 0 && name.len() == 2 && name.bytes().all(|b| b.is_ascii_hexdigit())
            }
            Self::Npm => match depth {
                0 => matches!(name, "_cacache" | "_logs"),
                1 => matches!(name, "content-v2" | "index-v5"),
                2 => name == "sha512" || is_hex(name, 2),
                3 | 4 => is_hex(name, 2),
                _ => false,
            },
            Self::Bytecode | Self::CrashDump | Self::Conda => false,
            _ => !matches!(
                name,
                ".git"
                    | ".hg"
                    | ".svn"
                    | ".cargo"
                    | "node_modules"
                    | ".venv"
                    | "venv"
                    | "src"
                    | "sources"
                    | "backup"
                    | "backups"
                    | "recovery"
            ),
        }
    }

    pub(super) fn accepts(self, name: &str) -> bool {
        let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
        match self {
            Self::All => true,
            Self::Go => name
                .rsplit_once('-')
                .is_some_and(|(hash, kind)| matches!(kind, "a" | "d") && is_hex(hash, 64)),
            Self::Npm => ext == "log" || is_hex(name, 60) || is_hex(name, 124),
            Self::Temp => {
                matches!(
                    ext,
                    "tmp" | "temp" | "log" | "etl" | "dmp" | "mdmp" | "hdmp"
                ) && !name.starts_with("~$")
                    && !name.starts_with("~wr")
            }
            Self::Installer => matches!(
                ext,
                "exe"
                    | "msi"
                    | "msix"
                    | "msixbundle"
                    | "msu"
                    | "msp"
                    | "cab"
                    | "nupkg"
                    | "zip"
                    | "7z"
                    | "gz"
                    | "xz"
                    | "tmp"
                    | "log"
            ),
            Self::Bytecode => ext == "pyc",
            Self::Conda => is_conda_archive(name),
            Self::CargoRegistry => ext == "crate",
            Self::CrashDump => matches!(ext, "dmp" | "hdmp" | "mdmp"),
            Self::Cpp => {
                matches!(
                    ext,
                    "obj"
                        | "o"
                        | "pch"
                        | "pdb"
                        | "ilk"
                        | "tlog"
                        | "idb"
                        | "exp"
                        | "ipch"
                        | "sbr"
                        | "res"
                        | "lastbuildstate"
                ) || name.ends_with(".o.d")
                    || name.ends_with(".obj.d")
                    || matches!(name, "cmake.check_cache" | ".ninja_deps" | ".ninja_log")
            }
            Self::Dotnet => {
                matches!(name, "project.assets.json" | "project.nuget.cache")
                    || matches!(ext, "pdb" | "dll" | "resources" | "cache")
                    || [
                        ".nuget.g.props",
                        ".nuget.g.targets",
                        ".nuget.dgspec.json",
                        ".filelistabsolute.txt",
                        ".generatedmsbuildeditorconfig.editorconfig",
                    ]
                    .iter()
                    .any(|suffix| name.ends_with(suffix))
            }
            Self::Maven => {
                matches!(ext, "class" | "jar" | "war" | "ear")
                    || matches!(
                        name,
                        "createdfiles.lst" | "inputfiles.lst" | "pom.properties"
                    )
            }
        }
    }

    fn matches_relative(self, relative: &str) -> bool {
        if self == Self::All {
            return true;
        }
        let mut parts = relative.split('\\');
        let name = parts.next_back().unwrap_or_default();
        if !self.accepts(name) {
            return false;
        }
        match self {
            Self::Go => {
                parts
                    .next()
                    .is_some_and(|bucket| is_hex(bucket, 2) && name.starts_with(bucket))
                    && parts.next().is_none()
            }
            Self::Npm => match (parts.next(), parts.next()) {
                (Some("_logs"), None) => name.ends_with(".log"),
                (Some("_cacache"), Some("content-v2")) => {
                    parts.next() == Some("sha512") && is_hex(name, 124) && npm_bucket_pair(parts)
                }
                (Some("_cacache"), Some("index-v5")) => is_hex(name, 60) && npm_bucket_pair(parts),
                _ => false,
            },
            _ => parts
                .enumerate()
                .all(|(depth, dir)| self.descend(dir, depth as u32)),
        }
    }
}

fn is_hex(value: &str, length: usize) -> bool {
    value.len() == length && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn npm_bucket_pair<'a>(mut parts: impl Iterator<Item = &'a str>) -> bool {
    parts.next().is_some_and(|s| is_hex(s, 2))
        && parts.next().is_some_and(|s| is_hex(s, 2))
        && parts.next().is_none()
}

fn eligible(
    id: &str,
    min_age_days: Option<u32>,
    rule: FileRule,
    relative: &str,
    file: &PlannedFile,
    scanned_at_ms: i64,
) -> bool {
    if let Some(days) = min_age_days {
        let Some(cutoff) = scan_timestamp(scanned_at_ms)
            .and_then(|time| time.checked_sub(Duration::from_secs(u64::from(days) * 86400)))
        else {
            return false;
        };
        if file.modified > cutoff {
            return false;
        }
    }
    if !rule.matches_relative(relative) {
        return false;
    }
    match id {
        "thumbnails" => !relative.contains('\\') && is_thumbnail_cache_file(relative),
        "rust-target" if rule != FileRule::CargoRegistry => {
            // A shared target can also contain unrelated files. Only include Cargo
            // metadata and known output subtrees, never sources or manifests.
            if matches!(relative, ".rustc_info.json" | "cachedir.tag") {
                return true;
            }
            let Some((profile, artifact)) = relative.split_once('\\') else {
                return false;
            };
            if !matches!(profile, "debug" | "release")
                || artifact
                    .split('\\')
                    .any(|p| matches!(p, "src" | ".git" | ".cargo" | "cargo.toml" | "cargo.lock"))
            {
                return false;
            }
            let name = artifact.rsplit('\\').next().unwrap_or_default();
            let binary = name.rsplit_once('.').is_some_and(|(_, ext)| {
                matches!(
                    ext,
                    "exe"
                        | "pdb"
                        | "dll"
                        | "rlib"
                        | "rmeta"
                        | "d"
                        | "lib"
                        | "exp"
                        | "o"
                        | "obj"
                        | "a"
                )
            });
            match artifact.split_once('\\') {
                None => binary || artifact == ".cargo-lock",
                Some(("deps" | "examples", rest)) => !rest.contains('\\') && binary,
                Some(("incremental", _)) => {
                    binary || name.ends_with(".bin") || name.ends_with(".lock")
                }
                Some(("build", _)) => {
                    binary
                        || matches!(
                            name,
                            "output" | "stderr" | "root-output" | "invoked.timestamp"
                        )
                }
                Some((".fingerprint", _)) => {
                    name == "invoked.timestamp" || !name.contains('.') || name.ends_with(".json")
                }
                _ => false,
            }
        }
        _ => true,
    }
}

pub(super) fn record_scan_file(
    path: &Path,
    metadata: &std::fs::Metadata,
) -> Option<(u64, u64, u64)> {
    let details = if metadata.is_file() && !metadata_is_reparse_point(metadata) {
        file_details(path, metadata)
    } else {
        None
    };
    let Some(diagnostics) = current_scan_diagnostics() else {
        return details;
    };
    let file = (|| {
        if !metadata.is_file() || metadata_is_reparse_point(metadata) {
            return None;
        }
        let (volume, id, allocated) = details?;
        Some(PlannedFile {
            path: path.to_path_buf(),
            identity: (volume, id),
            modified: metadata.modified().ok()?,
            created: metadata.created().ok()?,
            length: metadata.len(),
            allocated,
        })
    })();
    match file {
        Some(file) => {
            if !diagnostics
                .plan
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .record(file)
                && !diagnostics.truncated.swap(true, Ordering::Relaxed)
            {
                diagnostics.warn("文件清单达到内存上限，请缩小项目目录范围后重新扫描");
            }
        }
        None => diagnostics.warn(format!(
            "{}: 无法记录文件身份，清理时将保留",
            path.display()
        )),
    }
    details
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DeleteOutcome {
    Deleted(u64),
    Changed,
    Missing,
}

/// Lock every ancestor against replacement, then validate and delete using one
/// file handle. A successful check of a path followed by remove_file(path) is
/// insufficient: another process can rename an ancestor between those steps.
#[cfg(windows)]
pub(super) fn delete_planned_file(
    root: &PathDetail,
    expected: &PlannedFile,
) -> std::io::Result<DeleteOutcome> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        FileDispositionInfo, GetFileInformationByHandle, SetFileInformationByHandle,
        BY_HANDLE_FILE_INFORMATION, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    let root_path = Path::new(&root.path);
    if !path_is_within_key(
        &normalize_path_key(&expected.path.to_string_lossy()),
        &normalize_path_key(&root.path),
    ) {
        return Ok(DeleteOutcome::Changed);
    }
    let identity = |file: &std::fs::File| -> std::io::Result<FileIdentity> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }
            .map_err(|_| std::io::Error::last_os_error())?;
        Ok((
            u64::from(info.dwVolumeSerialNumber),
            (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        ))
    };
    let mut locks = Vec::new();
    let ancestors: Vec<_> = expected
        .path
        .parent()
        .into_iter()
        .flat_map(Path::ancestors)
        .collect();
    let mut root_verified = false;
    for directory in ancestors.into_iter().rev() {
        if directory.as_os_str().is_empty() {
            continue;
        }
        let handle = std::fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES.0)
            .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(directory);
        let handle = match handle {
            Ok(handle) => handle,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(DeleteOutcome::Missing)
            }
            Err(error) => return Err(error),
        };
        let meta = handle.metadata()?;
        if !meta.is_dir() || metadata_is_reparse_point(&meta) {
            return Ok(DeleteOutcome::Changed);
        }
        if same_path(directory, root_path) {
            if Some(identity(&handle)?) != root.volume_serial.zip(root.file_id) {
                return Ok(DeleteOutcome::Changed);
            }
            root_verified = true;
        }
        locks.push(handle);
    }
    if !root_verified {
        return Ok(DeleteOutcome::Changed);
    }
    // DELETE | FILE_READ_ATTRIBUTES; no write/delete sharing, so writers and
    // replacement cannot race the validation. Busy files remain untouched.
    let handle = match std::fs::OpenOptions::new()
        .access_mode(0x0001_0000 | FILE_READ_ATTRIBUTES.0)
        .share_mode(FILE_SHARE_READ.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(&expected.path)
    {
        Ok(handle) => handle,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(DeleteOutcome::Missing)
        }
        Err(error) => return Err(error),
    };
    let meta = handle.metadata()?;
    if !meta.is_file()
        || metadata_is_reparse_point(&meta)
        || identity(&handle)? != expected.identity
        || meta.len() != expected.length
        || meta.modified()? != expected.modified
        || meta.created()? != expected.created
    {
        return Ok(DeleteOutcome::Changed);
    }
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(handle.as_raw_handle()), &mut info) }
        .map_err(|_| std::io::Error::last_os_error())?;
    let reclaimed = if info.nNumberOfLinks == 1 {
        expected.allocated
    } else {
        0
    };
    let disposition = FILE_DISPOSITION_INFO {
        DeleteFile: true.into(),
    };
    unsafe {
        SetFileInformationByHandle(
            HANDLE(handle.as_raw_handle()),
            FileDispositionInfo,
            &disposition as *const _ as _,
            std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    }
    .map_err(|_| std::io::Error::last_os_error())?;
    drop(handle);
    drop(locks);
    Ok(DeleteOutcome::Deleted(reclaimed))
}

#[cfg(not(windows))]
pub(super) fn delete_planned_file(
    _root: &PathDetail,
    _expected: &PlannedFile,
) -> std::io::Result<DeleteOutcome> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "清理执行器仅支持 Windows",
    ))
}
