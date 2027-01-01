//! Bounded snapshots. Neither paths nor updater errors cross the overlay boundary.
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Listener};

#[derive(Debug, Clone, Default, serde::Serialize)]
pub(super) struct Job {
    pub id: u64,
    pub seq: u64,
    pub kind: &'static str,
    pub state: &'static str,
    pub phase: String,
    pub count: u64,
    pub total: u64,
    pub bytes: u64,
    pub speed: u64,
    pub at: i64,
}
#[derive(Default)]
struct Jobs {
    seq: u64,
    slots: [Option<Job>; 2],
}
static JOBS: Mutex<Jobs> = Mutex::new(Jobs {
    seq: 0,
    slots: [None, None],
});
impl Jobs {
    fn change(
        &mut self,
        kind: &'static str,
        start: bool,
        update: impl FnOnce(&mut Job),
    ) -> Option<Job> {
        let slot = &mut self.slots[usize::from(kind == "update")];
        self.seq += 1;
        if start {
            *slot = Some(Job {
                id: self.seq,
                kind,
                state: "active",
                ..Job::default()
            });
        }
        let job = slot
            .as_mut()
            .filter(|j| j.kind == kind && matches!(j.state, "active" | "stopping"))?;
        update(job);
        job.seq = self.seq;
        job.at = chrono::Utc::now().timestamp_millis();
        Some(job.clone())
    }
}
fn publish(app: &AppHandle, kind: &'static str, start: bool, update: impl FnOnce(&mut Job)) {
    let job = JOBS.lock().unwrap().change(kind, start, update);
    if let Some(job) = job {
        let _ = app.emit("island:job", job);
    }
}
pub(super) fn progress(app: &AppHandle, kind: &'static str, update: impl FnOnce(&mut Job)) {
    publish(app, kind, false, update)
}
// CleanupTaskGuard and INSTALL_LOCK each serialize one slot. Drop this before releasing them.
pub(super) struct Run(AppHandle, &'static str);
impl Run {
    pub fn start(app: &AppHandle, kind: &'static str) -> Self {
        publish(app, kind, true, |_| {});
        Self(app.clone(), kind)
    }
    pub fn finish(self, state: &'static str, update: impl FnOnce(&mut Job)) {
        progress(&self.0, self.1, |j| {
            update(j);
            j.state = state;
        });
    }
}
impl Drop for Run {
    fn drop(&mut self) {
        progress(&self.0, self.1, |j| j.state = "failed");
    }
}
pub(super) fn listen(app: &AppHandle) {
    let handle = app.clone();
    app.listen("island:jobs-sync", move |_| {
        let slots = JOBS.lock().unwrap().slots.clone();
        for job in slots.into_iter().flatten() {
            let _ = handle.emit("island:job", job);
        }
    });
}
#[tauri::command]
#[specta::specta]
pub fn cancel_island_job(app: AppHandle, id: u64) -> bool {
    let mut jobs = JOBS.lock().unwrap();
    let Some(job) = jobs.slots[0]
        .as_ref()
        .filter(|j| j.id == id && j.state == "active")
    else {
        return false;
    };
    let kind = job.kind;
    if !super::cleanup_cmd::cancel_job(kind) {
        return false;
    }
    let snapshot = jobs.change(kind, false, |j| j.state = "stopping");
    drop(jobs);
    let _ = app.emit("island:job", snapshot);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_slots_ignore_late_progress() {
        let mut jobs = Jobs::default();
        let scan = jobs.change("scan", true, |_| {}).unwrap();
        jobs.change("update", true, |j| j.bytes = 123);
        let end = jobs
            .change("scan", false, |j| j.state = "cancelled")
            .unwrap();
        assert_eq!(scan.id, end.id);
        assert!(scan.seq < end.seq);
        assert!(jobs.change("scan", false, |_| {}).is_none());
        let clean = jobs.change("clean", true, |_| {}).unwrap();
        assert!(clean.id > end.seq && jobs.change("scan", false, |_| {}).is_none());
        assert_eq!(jobs.slots[1].as_ref().unwrap().bytes, 123);
    }
}
