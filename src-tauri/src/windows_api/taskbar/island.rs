//! UI-thread positioning in physical pixels. Never move windows or touch
//! settings from the low-level mouse callback.
pub(crate) mod ambient;
pub(crate) mod avoidance;
mod fullscreen;
pub(crate) mod menu;
use crate::config::{
    schema::{IslandAnchor, IslandEdge},
    ConfigManager, OverlayConfig,
};
use std::{
    cell::{Cell, RefCell},
    sync::Arc,
};
use windows::core::Result;
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::{
        CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, GetMonitorInfoW,
        GetWindowRgnBox, MonitorFromPoint, PtInRegion, SetWindowRgn, HRGN, MONITORINFO,
        MONITOR_DEFAULTTONEAREST, RGN_ERROR, RGN_OR,
    },
    UI::{
        HiDpi::GetDpiForWindow,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

const FRAME_SUBCLASS: usize = 0x5350_4652;

unsafe extern "system" fn frame_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _data: usize,
) -> LRESULT {
    if message == WM_NCACTIVATE {
        // Even without WS_CAPTION, DefWindowProc can paint behind the first
        // translucent pixels of the notch. Keep Tao's activation handling,
        // but request no non-client repaint for either focus transition.
        return DefSubclassProc(window, message, wparam, LPARAM(-1));
    }
    if message == WM_NCDESTROY {
        ambient::remove(window);
        avoidance::remove(window);
        let _ = RemoveWindowSubclass(window, Some(frame_proc), id);
    }
    DefSubclassProc(window, message, wparam, lparam)
}

fn watch_frame(window: HWND) -> Result<()> {
    // Reusing the same procedure and ID updates an existing subclass.
    unsafe { SetWindowSubclass(window, Some(frame_proc), FRAME_SUBCLASS, 0).ok() }
}

#[derive(Clone, Copy)]
struct Drag {
    down: POINT,
    original: RECT,
    moved: bool,
    pending_size: Option<(i32, i32)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Clip {
    bounds: RECT,
    parts: Option<[RECT; 2]>,
    diameter: i32,
}

impl Clip {
    fn strip(self) -> RECT {
        self.parts.map_or(self.bounds, |parts| parts[0])
    }

    fn strip_region(self) -> Result<HRGN> {
        let r = self.strip();
        let (w, h) = dimensions(r);
        let d = self.diameter.min(w).min(h);
        let region = unsafe {
            if d > 1 {
                // RoundRect excludes an extra trailing pixel compared with RectRgn.
                CreateRoundRectRgn(r.left, r.top, r.right + 1, r.bottom + 1, d, d)
            } else {
                CreateRectRgn(r.left, r.top, r.right, r.bottom)
            }
        };
        if region.is_invalid() {
            return Err(windows::core::Error::from_win32());
        }
        Ok(region)
    }
}

// SetWindowRgn transfers ownership. Keep our own rounded strip for the mouse
// hook so it never has to allocate or query the window region during a drag.
struct HitRegion(HRGN);
impl Drop for HitRegion {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.0);
        }
    }
}

pub(crate) fn top_diameter(cfg: &OverlayConfig, scale: f64) -> i32 {
    let _ = (cfg, scale);
    // Keep the native top window rectangular. The CSS strip owns only its
    // lower corners, and a GDI rounded region creates visible stepped pixels
    // along the magnetic edge at fractional DPI scales.
    0
}

// The panel is centered within the taller strip. When the panel is taller,
// the strip keeps its own anchor, exactly as in the fixed WebView viewport.
fn shape(bounds: RECT, anchor: IslandAnchor, side: Option<[i32; 4]>, diameter: i32) -> Clip {
    let mut clip = Clip {
        bounds,
        parts: None,
        diameter: if anchor.edge == IslandEdge::Top {
            diameter
        } else {
            0
        },
    };
    let Some([width, height, panel, gap]) = side else {
        return clip;
    };
    let (w, h) = dimensions(bounds);
    if width <= 0 || height <= 0 || panel <= 0 || gap < 0 {
        return clip;
    }
    let strip = position(bounds, (width, height), anchor);
    let mut card = bounds;
    // The translucent cards float apart from the strip. Keep the intervening
    // desktop outside the window region and the low-level pointer hit test.
    match anchor.edge {
        IslandEdge::Top => {
            if gap >= h - height {
                return clip;
            }
            card.top = strip.bottom + gap;
        }
        edge => {
            if gap >= w - width {
                return clip;
            }
            if edge == IslandEdge::Left {
                card.left = strip.right + gap;
            } else {
                card.right = strip.left - gap;
            }
            let inset = (h - panel).max(0) / 2;
            card.top += inset;
            card.bottom -= inset;
        }
    }
    clip.parts = Some([strip, card]);
    clip
}

thread_local! {
    // Window-relative bounds of the only visible and interactive part of the host.
    static SIDE: Cell<Option<[i32; 4]>> = const {Cell::new(None)};
    static TOP_DIAMETER: Cell<i32> = const { Cell::new(i32::MAX) };
    static HIT_REGION: RefCell<Option<HitRegion>> = const { RefCell::new(None) };
    static CLIP: Cell<Option<Clip>> = const {Cell::new(None)};
    static EXPANDED: Cell<bool> = const {Cell::new(false)};
    static DESKTOP: Cell<isize> = const {Cell::new(0)};
    static DRAG: Cell<Option<Drag>> = const {Cell::new(None)};
    static CONFIG: RefCell<Option<Arc<ConfigManager>>> = const {RefCell::new(None)};
}
pub(super) fn active() -> bool {
    DESKTOP.get() != 0
}

pub(super) fn enabled(window: HWND) -> bool {
    DESKTOP.get() == window.0 as isize
}
pub(super) fn expanded() -> bool {
    EXPANDED.get()
}
pub(crate) fn set_expanded(value: bool) {
    // A resize queued before the drag must not reopen the panel.
    if value && DRAG.get().is_some_and(|drag| drag.moved) {
        return;
    }
    EXPANDED.set(value);
    if !value {
        menu::stop();
    }
}
pub(crate) fn clear() {
    set_expanded(false);
    SIDE.set(None);
    let window = HWND(DESKTOP.replace(0) as *mut _);
    if !window.is_invalid() {
        ambient::remove(window);
        avoidance::remove(window);
        unsafe {
            let _ = RemoveWindowSubclass(window, Some(frame_proc), FRAME_SUBCLASS);
        }
    }
    if SCREEN.take().is_some() {
        unsafe {
            let _ = KillTimer(window, SCREEN_TIMER);
        }
    }
    fullscreen::configure(window, false);
    stop(window);
    HIT_REGION.replace(None);
    if CLIP.take().is_some() && unsafe { IsWindow(window).as_bool() } {
        unsafe {
            SetWindowRgn(window, HRGN::default(), true);
        }
    }
    CONFIG.replace(None);
}

pub(crate) fn work(point: POINT) -> Result<RECT> {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        GetMonitorInfoW(MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST), &mut info).ok()?;
    }
    Ok(info.rcWork)
}
fn rect(window: HWND) -> Result<RECT> {
    let mut r = RECT::default();
    unsafe {
        GetWindowRect(window, &mut r)?;
    }
    Ok(r)
}

fn dimensions(r: RECT) -> (i32, i32) {
    (r.right - r.left, r.bottom - r.top)
}

fn offset(r: RECT, x: i32, y: i32) -> RECT {
    RECT {
        left: r.left + x,
        right: r.right + x,
        top: r.top + y,
        bottom: r.bottom + y,
    }
}

pub(super) fn visible_bounds(window: HWND) -> Result<RECT> {
    let host = rect(window)?;
    Ok(match CLIP.get() {
        Some(clip) if enabled(window) => offset(clip.bounds, host.left, host.top),
        _ => host,
    })
}

// Only the fixed strip is a move handle. The second region belongs to
// interactive content (including draggable pins), even when the gap is zero.
fn strip_bounds(window: HWND) -> Result<RECT> {
    let host = rect(window)?;
    Ok(match CLIP.get() {
        Some(clip) => offset(clip.strip(), host.left, host.top),
        None => host,
    })
}

pub(super) fn on_strip(window: HWND, pt: POINT) -> bool {
    hit_test(window, pt, false)
}

pub(super) fn contains(window: HWND, pt: POINT) -> bool {
    hit_test(window, pt, true)
}

fn hit_test(window: HWND, pt: POINT, include_panel: bool) -> bool {
    let Ok(host) = rect(window) else { return false };
    let x = pt.x - host.left;
    let y = pt.y - host.top;
    let inside = |r: RECT| (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y);
    let Some(clip) = CLIP.get().filter(|_| enabled(window)) else {
        return inside(offset(host, -host.left, -host.top));
    };
    if include_panel && clip.parts.is_some_and(|parts| inside(parts[1])) {
        return true;
    }
    inside(clip.strip())
        && HIT_REGION.with(|slot| {
            slot.borrow()
                .as_ref()
                .map_or(true, |r| unsafe { PtInRegion(r.0, x, y).as_bool() })
        })
}

fn clip_to(window: HWND, clip: Clip) -> Result<()> {
    if CLIP.get() == Some(clip) {
        return Ok(());
    }
    let hit = if clip.diameter > 0 {
        Some(HitRegion(clip.strip_region()?))
    } else {
        None
    };
    apply_region(window, clip)?;
    HIT_REGION.replace(hit);
    CLIP.set(Some(clip));
    Ok(())
}
fn apply_region(window: HWND, clip: Clip) -> Result<()> {
    unsafe {
        let region = clip.strip_region()?;
        if let Some([_, panel]) = clip.parts {
            let card = CreateRectRgn(panel.left, panel.top, panel.right, panel.bottom);
            let failed = card.is_invalid() || CombineRgn(region, region, card, RGN_OR) == RGN_ERROR;
            if !card.is_invalid() {
                let _ = DeleteObject(card);
            }
            if failed {
                let _ = DeleteObject(region);
                return Err(windows::core::Error::from_win32());
            }
        }
        // Windows owns the region on success. Unlike CSS transparency this
        // also excludes unused space from hit testing in other processes.
        if SetWindowRgn(window, region, true) == 0 {
            let error = windows::core::Error::from_win32();
            let _ = DeleteObject(region);
            return Err(error);
        }
    }
    Ok(())
}

// Mouse-follow is transient. Never persist cursor movements or reposition
// during a drag, an expanded panel, or a native menu.
const SCREEN_TIMER: usize = 0x5350_5343;
thread_local! {
    static SCREEN: Cell<Option<(IslandAnchor,bool,RECT)>>=const{Cell::new(None)};
}

fn monitor_area(anchor: IslandAnchor, follow: bool) -> Result<RECT> {
    let mut point = POINT {
        x: anchor.monitor_x,
        y: anchor.monitor_y,
    };
    if follow {
        unsafe {
            GetCursorPos(&mut point)?;
        }
    }
    work(point)
}

// Keep an open panel on the same display. Re-resolve the old center in
// case the display was unplugged or its work area changed while reading.
fn area_for_panel(old: RECT) -> Result<RECT> {
    work(POINT {
        x: (old.left + old.right) / 2,
        y: (old.top + old.bottom) / 2,
    })
}

unsafe extern "system" fn screen_tick(window: HWND, _: u32, _: usize, _: u32) {
    if !enabled(window) || DRAG.get().is_some() || menu::yielding(window) {
        return;
    }
    let Some((anchor, follow, old)) = SCREEN.get() else {
        return;
    };
    let target = if follow && expanded() {
        area_for_panel(old)
    } else {
        monitor_area(anchor, follow)
    };
    let Ok(area) = target else {
        return;
    };
    if old == area {
        return;
    }
    if let Ok(visible) = visible_bounds(window) {
        if arrange(window, area, anchor, dimensions(visible), false).is_ok() {
            SCREEN.set(Some((anchor, follow, area)));
        }
    }
}

pub(crate) fn place_copy(
    window: HWND,
    area: RECT,
    anchor: IslandAnchor,
    content: (i32, i32),
    parts: Option<[i32; 4]>,
    diameter: i32,
    hide: bool,
) -> Result<()> {
    if !unsafe { IsWindow(window).as_bool() } {
        return Ok(());
    }
    watch_frame(window)?;
    let host = position(area, content, anchor);
    let local = offset(host, -host.left, -host.top);
    let mut flags = SWP_NOACTIVATE;
    if super::docking::remove_island_caption(window)? {
        flags |= SWP_FRAMECHANGED;
    }
    apply_region(window, shape(local, anchor, parts, diameter))?;
    unsafe {
        SetWindowPos(
            window,
            HWND_TOPMOST,
            host.left,
            host.top,
            local.right,
            local.bottom,
            flags,
        )?;
    }
    avoidance::layout(
        window,
        area,
        anchor,
        parts.map_or(content, |p| (p[0], p[1])),
    );
    ambient::layout(window, area, anchor, parts.is_none().then_some(content));
    refresh_copy(window, hide);
    Ok(())
}

pub(crate) fn refresh_copy(window: HWND, hide: bool) {
    unsafe {
        if !IsWindow(window).as_bool() {
            return;
        }
        // The watchdog can run before WebView2 has sent its first size.
        // Never expose the template window at its default position.
        if GetWindowRgnBox(window, &mut RECT::default()) == RGN_ERROR {
            return;
        }
        let hidden = hide && fullscreen::foreground_covers(window);
        if hidden == IsWindowVisible(window).as_bool() {
            let _ = ShowWindow(window, if hidden { SW_HIDE } else { SW_SHOWNOACTIVATE });
        }
    }
}

fn anchor_for(area: RECT, r: RECT) -> (IslandAnchor, i32) {
    let left = r.left - area.left;
    let right = area.right - r.right;
    let top = r.top - area.top;
    let (edge, distance, along, span) = if top <= left && top <= right {
        (IslandEdge::Top, top, left, left + right)
    } else {
        let (edge, distance) = if left <= right {
            (IslandEdge::Left, left)
        } else {
            (IslandEdge::Right, right)
        };
        (edge, distance, top, top + area.bottom - r.bottom)
    };
    let offset = if span <= 0 {
        5000
    } else {
        ((along.clamp(0, span) as i64 * 10000 + span as i64 / 2) / span as i64) as u16
    };
    (
        IslandAnchor {
            edge,
            monitor_x: (area.left + area.right) / 2,
            monitor_y: (area.top + area.bottom) / 2,
            offset,
        },
        distance,
    )
}

fn position(area: RECT, size: (i32, i32), anchor: IslandAnchor) -> RECT {
    let width = size.0.clamp(1, (area.right - area.left).max(1));
    let height = size.1.clamp(1, (area.bottom - area.top).max(1));
    let along = |span: i32| ((span as i64 * anchor.offset.min(10000) as i64 + 5000) / 10000) as i32;
    let left = match anchor.edge {
        IslandEdge::Top => area.left + along(area.right - area.left - width),
        IslandEdge::Left => area.left,
        IslandEdge::Right => area.right - width,
    };
    let top = if anchor.edge == IslandEdge::Top {
        area.top
    } else {
        area.top + along(area.bottom - area.top - height)
    };
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

fn place(window: HWND, r: RECT, changed: bool) -> Result<()> {
    let mut flags = SWP_NOACTIVATE;
    if !fullscreen::hidden() {
        flags |= SWP_SHOWWINDOW;
    }
    let preserve_order = menu::yielding(window);
    if preserve_order {
        flags |= SWP_NOZORDER;
    }
    if changed {
        flags |= SWP_FRAMECHANGED;
    }
    unsafe {
        if !changed && (fullscreen::hidden() || IsWindowVisible(window).as_bool()) {
            let old = rect(window)?;
            if old == r
                && (preserve_order
                    || GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0)
            {
                return Ok(());
            }
            if dimensions(old) == dimensions(r) {
                flags |= SWP_NOSIZE;
            }
        }
        SetWindowPos(
            window,
            HWND_TOPMOST,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            flags,
        )
    }
}

#[cfg(test)]
pub(crate) fn dock(
    window: HWND,
    cfg: &OverlayConfig,
    config: Arc<ConfigManager>,
    size: Option<(i32, i32)>,
) -> Result<()> {
    dock_layout(window, cfg, config, size, None)
}

pub(crate) fn dock_layout(
    window: HWND,
    cfg: &OverlayConfig,
    config: Arc<ConfigManager>,
    size: Option<(i32, i32)>,
    side: Option<[i32; 4]>,
) -> Result<()> {
    let changed = !enabled(window);
    if changed {
        super::docking::detach(window)?;
        clear();
        watch_frame(window)?;
        CONFIG.replace(Some(config));
        DESKTOP.set(window.0 as isize);
    }
    fullscreen::configure(window, cfg.hide_fullscreen);
    let scale = f64::from(unsafe { GetDpiForWindow(window) }.max(96)) / 96.0;
    TOP_DIAMETER.set(top_diameter(cfg, scale));
    let drag = DRAG.get();
    if side.is_some() && drag.is_some_and(|d| d.moved) {
        return Ok(());
    }
    if size.is_some() {
        SIDE.set(side);
    }
    if let Some(mut drag) = drag {
        drag.pending_size = size.or(drag.pending_size);
        DRAG.set(Some(drag));
        return Ok(());
    }
    let anchor = cfg.anchor.unwrap_or(IslandAnchor {
        edge: IslandEdge::Top,
        monitor_x: 0,
        monitor_y: 0,
        offset: 5000,
    });
    let follow = cfg.monitor_mode == "follow";
    let old = SCREEN.get();
    let area = match old {
        Some((a, true, r)) if follow && expanded() && a == anchor => area_for_panel(r)?,
        _ => monitor_area(anchor, follow)?,
    };
    if old.map(|(_, mode, _)| mode) != Some(follow) {
        unsafe {
            SetTimer(
                window,
                SCREEN_TIMER,
                if follow { 250 } else { 1500 },
                Some(screen_tick),
            );
        }
    }
    SCREEN.set(Some((anchor, follow, area)));
    let content = size.unwrap_or(dimensions(visible_bounds(window)?));
    arrange(window, area, anchor, content, changed)
}

// Reserve room for both panel layouts once. Never move or resize WebView2
// for a panel toggle: DWM can otherwise present the old frame at the new origin.
fn arrange(
    window: HWND,
    area: RECT,
    anchor: IslandAnchor,
    content: (i32, i32),
    changed: bool,
) -> Result<()> {
    let dpi = unsafe { GetDpiForWindow(window) }.max(96) as i32;
    let reserve = |logical: i32| (logical * dpi + 95) / 96;
    let previous = if changed {
        (0, 0)
    } else {
        dimensions(rect(window)?)
    };
    let capacity = (
        reserve(400).max(content.0).max(previous.0),
        reserve(640).max(content.1).max(previous.1),
    );
    let host = position(area, capacity, anchor);
    let local = offset(host, -host.left, -host.top);
    let clip = position(local, content, anchor);
    // Install the clip before showing a newly detached host.
    let caption_removed = super::docking::remove_island_caption(window)?;
    clip_to(window, shape(clip, anchor, SIDE.get(), TOP_DIAMETER.get()))?;
    place(window, host, changed || caption_removed)?;
    ambient::layout(
        window,
        area,
        anchor,
        SIDE.get().is_none().then_some(content),
    );
    avoidance::layout(
        window,
        area,
        anchor,
        SIDE.get().map_or(content, |p| (p[0], p[1])),
    );
    Ok(())
}

// The hook posts press and release coordinates. Track movement with a short-lived
// UI timer so motion never floods the WebView queue, even at 8 kHz.
const TIMER: usize = 0x5350_4944;
pub(super) fn begin(window: HWND, point: POINT) -> Result<()> {
    if !enabled(window) {
        return Ok(());
    }
    // A new press also ends a previous gesture whose release was lost.
    stop(window);
    let original = strip_bounds(window)?;
    if unsafe { SetTimer(window, TIMER, 12, None) } == 0 {
        return Err(windows::core::Error::from_win32());
    }
    DRAG.set(Some(Drag {
        down: point,
        original,
        moved: false,
        pending_size: None,
    }));
    Ok(())
}

pub(super) fn is_timer(id: usize) -> bool {
    id == TIMER
}

pub(crate) fn stop(window: HWND) {
    if let Some(drag) = DRAG.take() {
        unsafe {
            let _ = KillTimer(window, TIMER);
        }
        if drag.moved {
            super::input::strip_drag(window, false);
        }
    }
}

pub(super) fn tick(window: HWND) -> Result<()> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    let released = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } >= 0;
    let mut cursor = POINT::default();
    unsafe {
        GetCursorPos(&mut cursor)?;
    }
    // Polling also finishes the gesture if Windows drops the release message.
    update(window, cursor, released)
}

pub(super) fn update(window: HWND, cursor: POINT, released: bool) -> Result<()> {
    let Some(mut drag) = DRAG.get().filter(|_| enabled(window)) else {
        return Ok(());
    };
    let dx = cursor.x - drag.down.x;
    let dy = cursor.y - drag.down.y;
    let dpi = unsafe { GetDpiForWindow(window) }.max(96) as i32;
    if !drag.moved && dx.abs().max(dy.abs()) >= 4 * dpi / 96 {
        drag.moved = true;
        // Preserve the press offset while the WebView processes the collapse.
        // This also handles a fast release before the first timer tick.
        if let Some(clip) = CLIP.get().filter(|clip| clip.parts.is_some()) {
            clip_to(
                window,
                Clip {
                    bounds: clip.strip(),
                    parts: None,
                    ..clip
                },
            )?;
        }
        if SIDE.take().is_some() {
            drag.pending_size = None;
        }
        set_expanded(false);
        // Record even a drag first detected on mouse-up so stop always
        // pairs the start with an end, including on a failed move.
        DRAG.set(Some(drag));
        super::input::strip_drag(window, true);
    }
    if drag.moved {
        let result = move_strip(window, drag, cursor, released, dpi);
        if released || result.is_err() {
            stop(window);
        }
        return result;
    }
    if released {
        stop(window);
        if let (Some(size), Some(config)) = (drag.pending_size, CONFIG.with(|c| c.borrow().clone()))
        {
            let overlay = config.snapshot().overlay;
            if overlay.desktop {
                dock_layout(window, &overlay, config, Some(size), SIDE.get())?;
            }
        }
    }
    Ok(())
}

fn move_strip(window: HWND, drag: Drag, cursor: POINT, released: bool, dpi: i32) -> Result<()> {
    let area = work(cursor)?;
    let size = drag.pending_size.unwrap_or(dimensions(drag.original));
    let left = drag.original.left + (cursor.x - drag.down.x);
    let top = drag.original.top + (cursor.y - drag.down.y);
    let free = RECT {
        left,
        top,
        right: left + size.0,
        bottom: top + size.1,
    };
    let (anchor, distance) = anchor_for(area, free);
    if !released {
        let target = if distance <= 18 * dpi / 96 {
            position(area, size, anchor)
        } else {
            free
        };
        // During a drag the page still uses the starting edge. Move the
        // entire host by the visible strip's delta, keeping its local clip.
        let host = rect(window)?;
        let visible = visible_bounds(window)?;
        return place(
            window,
            offset(host, target.left - visible.left, target.top - visible.top),
            false,
        );
    }
    arrange(window, area, anchor, size, false)?;
    if let Some(config) = CONFIG.with(|c| c.borrow().clone()) {
        if let Err(e) = config.apply_patch(serde_json::json!({"overlay":{"anchor":anchor}})) {
            tracing::warn!(?e, "saving island position failed");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const AREA: RECT = RECT {
        left: -1920,
        top: 20,
        right: 0,
        bottom: 1060,
    };
    #[test]
    fn three_edges_round_trip_on_negative_monitor_and_no_bottom_snap() {
        for (x, y, edge) in [
            (-1100, 21, IslandEdge::Top),
            (-1915, 670, IslandEdge::Left),
            (-243, 970, IslandEdge::Right),
            (-1500, 1040, IslandEdge::Left),
        ] {
            let (a, _) = anchor_for(
                AREA,
                RECT {
                    left: x,
                    top: y,
                    right: x + 240,
                    bottom: y + 40,
                },
            );
            assert_eq!(a.edge, edge);
            let r = position(AREA, (240, 40), a);
            assert!(
                r.left >= AREA.left
                    && r.right <= AREA.right
                    && r.top >= AREA.top
                    && r.bottom <= AREA.bottom
            );
            assert!(r.top == AREA.top || r.left == AREA.left || r.right == AREA.right);
            assert_eq!(position(AREA, (240, 40), anchor_for(AREA, r).0), r);
        }
    }
    #[test]
    fn top_region_is_rectangular_and_preserves_card_and_strip_bounds_at_mixed_dpi() {
        use windows::Win32::Graphics::Gdi::GetRgnBox;
        let anchor = IslandAnchor {
            edge: IslandEdge::Top,
            offset: 5000,
            monitor_x: 0,
            monitor_y: 0,
        };
        for dpi in [96, 120, 144, 192] {
            let px = |n| (n * dpi + 48) / 96;
            let size = (px(174), px(36));
            let bounds = position(AREA, (px(320), px(224)), anchor);
            let clip = shape(bounds, anchor, Some([size.0, size.1, px(182), px(6)]), 0);
            let [r, card] = clip.parts.unwrap();
            assert_eq!(card.top - r.bottom, px(6));
            for strip in [
                clip,
                Clip {
                    bounds: r,
                    parts: None,
                    ..clip
                },
            ] {
                let hit = HitRegion(strip.strip_region().unwrap());
                let mut actual = RECT::default();
                unsafe {
                    GetRgnBox(hit.0, &mut actual);
                }
                assert_eq!(actual, r);
                for x in [r.left, r.right - 1] {
                    for y in [r.top, r.bottom - 1] {
                        assert!(unsafe { PtInRegion(hit.0, x, y) }.as_bool());
                    }
                    assert!(unsafe { PtInRegion(hit.0, x, r.top + size.1 / 2) }.as_bool());
                }
            }
        }
    }

    #[test]
    fn notification_gap_excludes_desktop_on_all_three_edges() {
        for edge in [IslandEdge::Top, IslandEdge::Left, IslandEdge::Right] {
            let anchor = IslandAnchor {
                edge,
                offset: 6700,
                monitor_x: 0,
                monitor_y: 0,
            };
            let bounds = position(AREA, (360, 320), anchor);
            let [strip, card] = shape(bounds, anchor, Some([60, 120, 188, 12]), i32::MAX)
                .parts
                .unwrap();
            assert_eq!(strip, position(bounds, (60, 120), anchor));
            let gap = match edge {
                IslandEdge::Top => card.top - strip.bottom,
                IslandEdge::Left => card.left - strip.right,
                IslandEdge::Right => strip.left - card.right,
            };
            assert_eq!(gap, 12);
            assert_eq!(dimensions(card).1, 188);
        }
    }

    #[test]
    fn compact_handles_stay_on_the_edge_at_mixed_scales() {
        for dpi in [96, 120, 144, 192] {
            for edge in [IslandEdge::Top, IslandEdge::Left, IslandEdge::Right] {
                let a = IslandAnchor {
                    edge,
                    offset: 7500,
                    monitor_x: -960,
                    monitor_y: 540,
                };
                let thin = (6 * dpi + 95) / 96;
                let length = 72 * dpi / 96;
                let size = if edge == IslandEdge::Top {
                    (length, thin)
                } else {
                    (thin, length)
                };
                let r = position(AREA, size, a);
                assert_eq!(dimensions(r), size);
                assert!(r.top == AREA.top || r.left == AREA.left || r.right == AREA.right);
            }
        }
    }
    #[test]
    fn centering_resize_and_invalid_offsets_stay_in_bounds() {
        let mut a = IslandAnchor {
            edge: IslandEdge::Top,
            offset: 5000,
            monitor_x: 0,
            monitor_y: 0,
        };
        for width in [80, 350, 2200] {
            let r = position(AREA, (width, 48), a);
            assert_eq!(r.left + r.right, -1920);
        }
        a.offset = u16::MAX;
        assert_eq!(position(AREA, (100, 48), a).right, 0);
    }
}
