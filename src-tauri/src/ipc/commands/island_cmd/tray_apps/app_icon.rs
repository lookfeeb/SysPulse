//! Read the main icon group as data only. Never use a registry path or run
//! application code. The caller retains Explorer's snapshot on any failure.
use super::png;
use std::{os::windows::ffi::OsStrExt, path::Path};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::{FreeLibrary, BOOL, HMODULE},
        System::LibraryLoader::{
            EnumResourceNamesW, FindResourceW, LoadLibraryExW, LoadResource, LockResource,
            SizeofResource, LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_IMAGE_RESOURCE,
        },
        UI::WindowsAndMessaging::{RT_GROUP_ICON, RT_ICON},
    },
};

pub(super) fn for_processes(id: &str, pids: &[u32]) -> Option<String> {
    let mut system = System::new();
    let selected: Vec<_> = pids.iter().copied().map(Pid::from_u32).collect();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&selected),
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    let path = system
        .processes()
        .values()
        .filter_map(|p| p.exe())
        .find(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(id))
        })?;
    extract(path)
}

struct Resources(HMODULE);

impl Drop for Resources {
    fn drop(&mut self) {
        unsafe {
            let _ = FreeLibrary(self.0);
        }
    }
}

impl Resources {
    // The returned slice is valid only while its resource mapping is alive.
    unsafe fn read(&self, name: PCWSTR, kind: PCWSTR) -> Option<&[u8]> {
        let info = FindResourceW(self.0, name, kind);
        if info.is_invalid() {
            return None;
        }
        let size = SizeofResource(self.0, info) as usize;
        if !(1..=128 * 1024).contains(&size) {
            return None;
        }
        let ptr = LockResource(LoadResource(self.0, info).ok()?);
        if ptr.is_null() {
            return None;
        }
        Some(std::slice::from_raw_parts(ptr.cast(), size))
    }
}

// GRPICONDIR contains 14-byte entries. A zero dimension represents 256px.
fn candidates(group: &[u8]) -> Option<Vec<(u16, u16)>> {
    if group.get(..4)? != [0, 0, 1, 0] {
        return None;
    }
    let count = u16::from_le_bytes(group.get(4..6)?.try_into().ok()?) as usize;
    if count > 256 {
        return None;
    }
    let mut icons = Vec::new();
    for entry in group.get(6..6 + count * 14)?.chunks_exact(14) {
        let width = if entry[0] == 0 { 256 } else { entry[0] as u16 };
        if width >= 48 && entry[0] == entry[1] {
            icons.push((width, u16::from_le_bytes([entry[12], entry[13]])));
        }
    }
    icons.sort_unstable_by_key(|i| std::cmp::Reverse(i.0));
    Some(icons)
}

unsafe extern "system" fn first_group(
    module: HMODULE,
    kind: PCWSTR,
    name: PCWSTR,
    context: isize,
) -> BOOL {
    // EnumResourceNamesW supplies a temporary name, so resolve it synchronously.
    let (resources, result) = &mut *(context as *mut (&Resources, Option<String>));
    if resources.0 != module {
        return BOOL(0);
    }
    if let Some(entries) = resources.read(name, kind).and_then(candidates) {
        *result = entries.into_iter().find_map(|(side, id)| {
            let bytes = resources.read(PCWSTR(id as usize as _), RT_ICON)?;
            let dim = u32::from(side).to_be_bytes();
            if bytes.get(16..20)? != dim || bytes.get(20..24)? != dim {
                return None;
            }
            png(bytes)
        });
    }
    BOOL(0)
}

fn extract(path: &Path) -> Option<String> {
    if !path.is_absolute() || path.as_os_str().to_string_lossy().starts_with(r"\\") {
        return None;
    }
    let wide: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        let resources = Resources(
            LoadLibraryExW(
                PCWSTR(wide.as_ptr()),
                None,
                LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE,
            )
            .ok()?,
        );
        let mut context: (&Resources, Option<String>) = (&resources, None);
        let _ = EnumResourceNamesW(
            resources.0,
            RT_GROUP_ICON,
            Some(first_group),
            &mut context as *mut _ as isize,
        );
        context.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picks_largest_square_and_rejects_truncated_groups() {
        let mut group = vec![0, 0, 1, 0, 4, 0];
        for (w, h, id) in [(20, 20, 1), (64, 64, 2), (0, 0, 3), (128, 64, 4)] {
            group.extend([w, h, 0, 0, 1, 0, 32, 0, 0, 0, 0, 0, id, 0]);
        }
        assert_eq!(candidates(&group).unwrap(), [(256, 3), (64, 2)]);
        group.pop();
        assert!(candidates(&group).is_none());
        assert!(candidates(&[]).is_none());
    }
}
