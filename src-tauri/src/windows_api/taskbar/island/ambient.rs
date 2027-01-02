//! Sample only the free edge of a settled island. One worker per screen,
//! woken by layout and shell events. No screen capture or polling loop.
use super::*;
use std::collections::HashMap;
use tokio::sync::watch;
use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};

type Samples = [(i32, i32); 5];

thread_local! {
    static TARGETS: RefCell<HashMap<isize,watch::Sender<Option<Samples>>>> = RefCell::new(HashMap::new());
}

fn points(area: RECT, strip: RECT, edge: IslandEdge) -> Option<Samples> {
    let (w, h) = dimensions(strip);
    if w <= 0 || h <= 0 {
        return None;
    }
    let samples = [1, 3, 5, 7, 9].map(|i| match edge {
        IslandEdge::Top => (strip.left + i * w / 10, strip.bottom + 5),
        IslandEdge::Left => (strip.right + 5, strip.top + i * h / 10),
        IslandEdge::Right => (strip.left - 6, strip.top + i * h / 10),
    });
    samples
        .iter()
        .all(|&(x, y)| x >= area.left && x < area.right && y >= area.top && y < area.bottom)
        .then_some(samples)
}

fn brightness(rgb: [u32; 5]) -> Option<u8> {
    // COLORREF is 0x00BBGGRR. Ignore invalid reads and small icons/cursor highlights.
    let mut values = [0; 5];
    let mut n = 0;
    for c in rgb.into_iter().filter(|&c| c != u32::MAX) {
        values[n] = ((54 * (c & 255) + 183 * ((c >> 8) & 255) + 19 * ((c >> 16) & 255)) >> 8) as u8;
        n += 1;
    }
    values[..n].sort_unstable();
    (n >= 3).then_some(values[n / 2])
}

fn sample(raw: isize, samples: Samples) -> Option<u8> {
    unsafe {
        if !IsWindowVisible(HWND(raw as *mut _)).as_bool() {
            return None;
        }
        let dc = GetDC(HWND::default());
        if dc.is_invalid() {
            return None;
        }
        let colors = samples.map(|(x, y)| GetPixel(dc, x, y).0);
        let _ = ReleaseDC(HWND::default(), dc);
        brightness(colors)
    }
}

pub(crate) fn watch(
    window: HWND,
    cfg: &OverlayConfig,
    notify: impl Fn(Option<u8>) + Send + 'static,
) {
    if cfg.island_options.get("adaptive").is_some_and(|v| v == "0") {
        return remove(window);
    }
    let raw = window.0 as isize;
    TARGETS.with(|targets| {
        targets.borrow_mut().entry(raw).or_insert_with(|| {
            let (tx, mut rx) = watch::channel(None);
            tauri::async_runtime::spawn(async move {
                while rx.changed().await.is_ok() {
                    tokio::time::sleep(std::time::Duration::from_millis(160)).await;
                    if !matches!(rx.has_changed(), Ok(false)) {
                        continue;
                    }
                    let Some(points) = *rx.borrow_and_update() else {
                        continue;
                    };
                    let light = tauri::async_runtime::spawn_blocking(move || sample(raw, points))
                        .await
                        .unwrap_or(None);
                    // Discard stale samples after a drag, panel open or teardown.
                    if matches!(rx.has_changed(), Ok(false)) {
                        notify(light);
                    }
                }
            });
            tx
        });
    });
}

pub(super) fn layout(window: HWND, area: RECT, anchor: IslandAnchor, size: Option<(i32, i32)>) {
    TARGETS.with(|targets| {
        if let Some(tx) = targets.borrow().get(&(window.0 as isize)) {
            let next = size.and_then(|s| points(area, position(area, s, anchor), anchor.edge));
            tx.send_if_modified(|current| {
                if *current == next {
                    return false;
                }
                *current = next;
                true
            });
        }
    });
}

pub(crate) fn refresh() {
    TARGETS.with(|targets| {
        for tx in targets.borrow().values() {
            tx.send_if_modified(|value| value.is_some());
        }
    });
}

pub(super) fn remove(window: HWND) {
    TARGETS.with(|targets| {
        targets.borrow_mut().remove(&(window.0 as isize));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_outside_strip_on_the_same_screen() {
        let area = RECT {
            left: -1920,
            top: 40,
            right: 0,
            bottom: 1080,
        };
        let strip = RECT {
            left: -900,
            top: 40,
            right: -600,
            bottom: 86,
        };
        assert!(points(area, strip, IslandEdge::Top)
            .unwrap()
            .iter()
            .all(|p| p.1 > strip.bottom));
        assert!(points(area, strip, IslandEdge::Left)
            .unwrap()
            .iter()
            .all(|p| p.0 > strip.right));
        assert!(points(area, strip, IslandEdge::Right)
            .unwrap()
            .iter()
            .all(|p| p.0 < strip.left));
        assert!(points(area, area, IslandEdge::Top).is_none());
    }

    #[test]
    fn ignores_outliers_and_invalid_samples() {
        assert_eq!(
            brightness([0, 0xffffff, 0x222222, 0x222222, u32::MAX]),
            Some(34)
        );
        assert_eq!(brightness([0xffffff; 5]), Some(255));
        assert_eq!(brightness([0xff; 5]), Some(53));
        assert_eq!(brightness([u32::MAX, u32::MAX, u32::MAX, 0, 1]), None);
    }
}
