//! Only touch complete, exact Sysora registrations. Never identify ownership
//! solely by a file name or by a substring inside a shell command.
use super::*;

pub(super) fn debug(path: &Path) -> bool {
    path.parent()
        .and_then(Path::file_name)
        .is_some_and(|name| name.eq_ignore_ascii_case("debug"))
}

fn key(index: usize) -> &'static str {
    if index == 3 {
        "sysora-island"
    } else {
        "hooks"
    }
}

pub(super) fn relocate(
    index: usize,
    source: &str,
    record: &Installed,
    target: &str,
) -> Result<Option<String>, ()> {
    let mut doc: Value = serde_json::from_str(source).map_err(|_| ())?;
    let old = event_handler(index, &record.exe)?;
    let next = event_handler(index, target)?;
    let mut changed = false;
    for &name in EVENTS[index] {
        let groups = doc[key(index)][name].as_array_mut().ok_or(())?;
        let previous = event_group(index, name, &old);
        let new = event_group(index, name, &next);
        if !groups.contains(&previous) && groups.contains(&new) {
            continue;
        }
        if record.preserved.iter().any(|s| s == name) || groups.contains(&new) {
            return Err(());
        }
        let slot = groups.iter_mut().find(|v| **v == previous).ok_or(())?;
        *slot = new;
        changed = true;
    }
    Ok(changed.then(|| format!("{doc:#}\n")))
}

fn candidate(index: usize, g: &Value) -> Option<String> {
    let handler = if index == 3 || index == 4 {
        g
    } else {
        &g["hooks"][0]
    };
    let raw = handler[if index == 4 { "exec" } else { "command" }].as_str()?;
    let path = match index {
        1 | 4 => raw,
        _ => {
            let command = raw.strip_suffix(&format!(" {EVENT_FLAG} {index}"))?;
            command
                .split_once('"')
                .map_or(command, |(_, tail)| tail.trim_end_matches('"'))
        }
    }
    .replace('/', "\\");
    let p = Path::new(&path);
    // Never probe network locations or treat an inaccessible file as deleted.
    if p.as_os_str().as_encoded_bytes().get(1) != Some(&b':')
        || !p.is_absolute()
        || !debug(p)
        || p.file_name()? != "SysoraEvent.exe"
    {
        return None;
    }
    Some(path)
}

// Require a matching current registration for every event. Codex review
// also checks disabled states at both affected positions.
pub(super) fn cleanup(index: usize, source: &str, exe: &str) -> Option<String> {
    let mut doc: Value = serde_json::from_str(source).ok()?;
    let hooks = doc[key(index)].as_object_mut()?;
    let current = event_handler(index, exe).ok()?;
    let old = hooks
        .get(EVENTS[index][0])?
        .as_array()?
        .iter()
        .filter_map(|g| candidate(index, g))
        .find(|path| path != exe && matches!(Path::new(path).try_exists(), Ok(false)))?;
    let previous = event_handler(index, &old).ok()?;
    for &name in EVENTS[index] {
        let groups = hooks.get_mut(name)?.as_array_mut()?;
        let stale = event_group(index, name, &previous);
        let active = event_group(index, name, &current);
        let pos = groups.iter().position(|v| *v == stale)?;
        if groups.iter().filter(|v| **v == stale).count() != 1
            || groups.iter().filter(|v| **v == active).count() != 1
        {
            return None;
        }
        if index == 0 && (pos + 2 != groups.len() || groups[pos + 1] != active) {
            return None;
        }
        groups.remove(pos);
    }
    Some(format!("{doc:#}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relocation_preserves_third_party_entries_and_retries_after_conflict() {
        for (index, &(name, _)) in SOURCES.iter().enumerate() {
            let base = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
            std::fs::create_dir_all(base.join("antigravity-cli")).unwrap();
            std::fs::create_dir(base.join("tmp")).unwrap();
            let old = base.join("debug").join("SysoraEvent.exe");
            let exe = base.join("Installed App").join("SysoraEvent.exe");
            let mut saved = BTreeMap::new();
            let mut status = TakeoverStatus::default();
            let install = prepare_one(index, &base, &old, true, &mut saved, &mut status)
                .unwrap()
                .unwrap();
            let path = install.path.clone();
            apply(vec![install], &mut saved, &mut status);
            let edit = prepare_one(index, &base, &exe, true, &mut saved, &mut status)
                .unwrap()
                .unwrap();
            let mut doc: Value = serde_json::from_str(edit.before.as_ref().unwrap()).unwrap();
            let event = EVENTS[index][0];
            doc[key(index)][event]
                .as_array_mut()
                .unwrap()
                .insert(0, json!({"custom":true}));
            let modified = doc.to_string();
            std::fs::write(&path, &modified).unwrap();
            apply(vec![edit], &mut saved, &mut status);
            assert!(saved[name].belongs_to(&old));
            assert_eq!(status.warnings.len(), 1);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), modified);

            let retry = prepare_one(index, &base, &exe, true, &mut saved, &mut status)
                .unwrap()
                .unwrap();
            apply(vec![retry], &mut saved, &mut status);
            assert!(saved[name].belongs_to(&exe));
            let result: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            let handler = event_handler(index, exe.to_str().unwrap()).unwrap();
            for &event in EVENTS[index] {
                *doc[key(index)][event]
                    .as_array_mut()
                    .unwrap()
                    .last_mut()
                    .unwrap() = event_group(index, event, &handler);
            }
            assert_eq!(result, doc);
            assert!(
                prepare_one(index, &base, &exe, true, &mut saved, &mut status)
                    .unwrap()
                    .is_none()
            );
            std::fs::remove_dir_all(base).unwrap();
        }
    }

    #[test]
    fn only_complete_missing_debug_sets_are_cleaned() {
        let base = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let old = base.join("debug/SysoraEvent.exe");
        let current = base.join("SysoraEvent.exe");
        let old = old.to_str().unwrap().replace('/', "\\");
        let exe = current.to_str().unwrap();
        for i in 0..5 {
            let mut doc = json!({});
            let mut expected = json!({});
            for &event in EVENTS[i] {
                let stale = event_group(i, event, &event_handler(i, &old).unwrap());
                let active = event_group(i, event, &event_handler(i, exe).unwrap());
                doc[key(i)][event] = json!([{"custom":true},stale,active]);
                expected[key(i)][event] = json!([{"custom":true},active]);
            }
            let text = cleanup(i, &doc.to_string(), exe).unwrap();
            assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), expected);
            assert!(cleanup(i, &text, exe).is_none());
            doc[key(i)][EVENTS[i][1]][1]["custom"] = json!(true);
            assert!(cleanup(i, &doc.to_string(), exe).is_none());
        }
    }
}
