//! Compare the foreground caption with the normal strip, never the tiny
//! retracted handle. Otherwise shrinking can immediately trigger a wake-up.
use super::*;
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;

struct Target {
    bounds: RECT,
    overlap: Option<bool>,
    notify: Rc<dyn Fn(bool)>,
}

thread_local! {
    static TARGETS: RefCell<HashMap<isize, Target>> = RefCell::new(HashMap::new());
    static LOCATION: Cell<HWINEVENTHOOK> = Cell::new(HWINEVENTHOOK::default());
}

fn intersects(strip: RECT, caption: RECT) -> bool {
    strip.right > strip.left
        && strip.bottom > strip.top
        && strip.left < caption.right
        && caption.left < strip.right
        && strip.top < caption.bottom
        && caption.top < strip.bottom
}

unsafe fn caption() -> Option<RECT> {
    let front = GetForegroundWindow();
    if front.is_invalid()
        || front == GetShellWindow()
        || !IsWindowVisible(front).as_bool()
        || IsIconic(front).as_bool()
        || GetWindowLongPtrW(front, GWL_STYLE) as u32 & WS_CAPTION.0 != WS_CAPTION.0
    {
        return None;
    }
    let mut bounds = rect(front).ok()?;
    let dpi = GetDpiForWindow(front).max(96);
    let frame =
        GetSystemMetricsForDpi(SM_CYFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
    bounds.top += frame;
    bounds.bottom = bounds
        .bottom
        .min(bounds.top + GetSystemMetricsForDpi(SM_CYCAPTION, dpi));
    (bounds.bottom > bounds.top).then_some(bounds)
}

pub(crate) fn refresh() {
    if TARGETS.with(|targets| targets.borrow().is_empty()) {
        return;
    }
    update(unsafe { caption() });
}

fn update(caption: Option<RECT>) {
    let changes = TARGETS.with(|targets| {
        targets
            .borrow_mut()
            .values_mut()
            .filter_map(|t| {
                let overlap = caption.is_some_and(|r| intersects(t.bounds, r));
                (t.overlap.replace(overlap) != Some(overlap)).then(|| (t.notify.clone(), overlap))
            })
            .collect::<Vec<_>>()
    });
    for (notify, overlap) in changes {
        notify(overlap);
    }
}

unsafe extern "system" fn moved(
    _: HWINEVENTHOOK,
    _: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if object == OBJID_WINDOW.0 && child == 0 && hwnd == GetForegroundWindow() {
        refresh();
    }
}

pub(crate) fn remove(window: HWND) {
    if TARGETS.with(|targets| {
        let mut targets = targets.borrow_mut();
        targets.remove(&(window.0 as isize)).is_some() && targets.is_empty()
    }) {
        let hook = LOCATION.take();
        if !hook.0.is_null() {
            unsafe {
                let _ = UnhookWinEvent(hook);
            }
        }
    }
}

pub(crate) fn watch(window: HWND, active: bool, notify: impl Fn(bool) + 'static) {
    if !active {
        return remove(window);
    }
    if LOCATION.get().0.is_null() {
        let hook = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_LOCATIONCHANGE,
                EVENT_OBJECT_LOCATIONCHANGE,
                None,
                Some(moved),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if hook.0.is_null() {
            tracing::warn!("island caption movement hook unavailable");
        }
        LOCATION.set(hook);
    }
    TARGETS.with(|targets| {
        targets
            .borrow_mut()
            .entry(window.0 as isize)
            .or_insert_with(|| Target {
                bounds: RECT::default(),
                overlap: None,
                notify: Rc::new(notify),
            });
    });
}

pub(super) fn layout(window: HWND, area: RECT, anchor: IslandAnchor, size: (i32, i32)) {
    if TARGETS.with(|targets| targets.borrow().is_empty()) {
        return;
    }
    let threshold = (unsafe { GetDpiForWindow(window) }.max(96) as i32 * 8) / 96;
    if set_bounds(window, area, anchor, size, threshold) {
        refresh();
    }
}

fn set_bounds(
    window: HWND,
    area: RECT,
    anchor: IslandAnchor,
    size: (i32, i32),
    threshold: i32,
) -> bool {
    TARGETS.with(|targets| {
        let mut targets = targets.borrow_mut();
        let Some(t) = targets.get_mut(&(window.0 as isize)) else {
            return false;
        };
        let size = if size.0.min(size.1) <= threshold && t.bounds.right > t.bounds.left {
            dimensions(t.bounds)
        } else {
            size
        };
        t.bounds = position(area, size, anchor);
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retracted_handle_keeps_its_full_footprint_and_notifies_only_on_transitions() {
        let window = HWND::default();
        let changes = Rc::new(RefCell::new(Vec::new()));
        let events = changes.clone();
        TARGETS.with(|targets| {
            targets.borrow_mut().insert(
                0,
                Target {
                    bounds: RECT {
                        left: 400,
                        top: 0,
                        right: 600,
                        bottom: 36,
                    },
                    overlap: None,
                    notify: Rc::new(move |over| events.borrow_mut().push(over)),
                },
            );
        });
        let area = RECT {
            left: 0,
            top: 0,
            right: 1000,
            bottom: 700,
        };
        let anchor = IslandAnchor {
            edge: IslandEdge::Top,
            offset: 5000,
            monitor_x: 0,
            monitor_y: 0,
        };
        let cap = RECT {
            left: 405,
            top: 18,
            right: 450,
            bottom: 46,
        };
        update(Some(cap));
        set_bounds(window, area, anchor, (72, 6), 8);
        update(Some(cap));
        update(None);
        update(None);
        remove(window);
        assert_eq!(*changes.borrow(), [true, false]);
    }

    #[test]
    fn caption_overlap_excludes_touching_edges_and_other_monitors() {
        let strip = RECT {
            left: -860,
            right: -650,
            top: 0,
            bottom: 36,
        };
        assert!(intersects(
            strip,
            RECT {
                left: -800,
                right: 0,
                top: 24,
                bottom: 48
            }
        ));
        assert!(!intersects(strip, offset(strip, 0, 36)));
        assert!(!intersects(strip, offset(strip, 1920, 0)));
        assert!(!intersects(strip, offset(strip, -210, 0)));
    }
}
