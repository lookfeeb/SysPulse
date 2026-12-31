//! Ephemeral display preferences. Never write a detected scene back to ConfigManager.
use super::{coding, AppHandle, AppState, Manager};
use crate::config::{OverlayConfig, OverlayItem};
use windows::Win32::UI::{
    Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN},
    WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
};

#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum Scene {
    #[default]
    Personal,
    Office,
    Coding,
    Game,
}

static CURRENT: parking_lot::Mutex<Scene> = parking_lot::Mutex::new(Scene::Personal);

fn foreground_app(exe: &str) -> Scene {
    match exe.to_ascii_lowercase().as_str() {
        "winword.exe" | "excel.exe" | "powerpnt.exe" | "outlook.exe" | "onenote.exe"
        | "wps.exe" | "et.exe" | "wpp.exe" | "soffice.bin" => Scene::Office,
        "code.exe"
        | "code - insiders.exe"
        | "cursor.exe"
        | "devenv.exe"
        | "idea64.exe"
        | "pycharm64.exe"
        | "webstorm64.exe"
        | "goland64.exe"
        | "rider64.exe"
        | "clion64.exe"
        | "rustrover64.exe"
        | "codex.exe"
        | "antigravity.exe" => Scene::Coding,
        _ => Scene::Personal,
    }
}

fn choose(game: bool, app: Scene, task: bool) -> Scene {
    if game {
        Scene::Game
    } else if app != Scene::Personal {
        app
    } else if task {
        Scene::Coding
    } else {
        Scene::Personal
    }
}

#[derive(Default)]
pub(crate) struct Detector {
    last: Option<(usize, u32, Scene)>,
}

impl Detector {
    // Called by the existing two-second display watchdog, once for all WebViews.
    pub(crate) fn refresh(&mut self, app: &AppHandle) {
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        if !state.config.desktop_overlay() {
            self.last = None;
            *CURRENT.lock() = Scene::Personal;
            return;
        }
        let game = matches!(
            unsafe { SHQueryUserNotificationState() },
            Ok(QUNS_RUNNING_D3D_FULL_SCREEN)
        );
        let front = unsafe { GetForegroundWindow() };
        let mut pid = 0;
        if !front.is_invalid() {
            unsafe {
                GetWindowThreadProcessId(front, Some(&mut pid));
            }
        }
        let hwnd = front.0 as usize;
        let foreground = match self.last {
            Some((h, p, scene)) if h == hwnd && p == pid => scene,
            _ if pid == 0 || pid == std::process::id() => Scene::Personal,
            _ => super::super::island_tools::process_name(pid)
                .map_or(Scene::Personal, |name| foreground_app(&name)),
        };
        self.last = Some((hwnd, pid, foreground));
        let next = choose(game, foreground, coding::tasks::active());
        let previous = std::mem::replace(&mut *CURRENT.lock(), next);
        if previous == next {
            return;
        }
        crate::ipc::events::emit_overlay_config_changed(app, &state.config.snapshot());
        if previous == Scene::Game || next == Scene::Game {
            if let Err(error) = super::super::window_cmd::dock_overlay_now(app) {
                tracing::debug!(?error, "refresh game visibility");
            }
        }
    }
}

pub(crate) fn hide_fullscreen(cfg: &OverlayConfig) -> bool {
    cfg.hide_fullscreen || (cfg.desktop && *CURRENT.lock() == Scene::Game)
}

pub(crate) fn effective(cfg: OverlayConfig) -> OverlayConfig {
    project(cfg, *CURRENT.lock())
}

fn project(mut cfg: OverlayConfig, scene: Scene) -> OverlayConfig {
    use OverlayItem::*;
    if !cfg.desktop {
        return cfg;
    }
    let (name, items, palette): (_, &[_], _) = match scene {
        Scene::Personal => return cfg,
        Scene::Office => ("office", &[NetUp, NetDown, Mem], "ocean"),
        Scene::Coding => ("coding", &[Cpu, Mem, NetUp, NetDown], "plum"),
        Scene::Game => ("game", &[Cpu, GpuUsage, Mem], "midnight"),
    };
    cfg.scene = name.into();
    if cfg.island_style == "classic" {
        let saved = cfg.scenes.iter().find(|s| s.name == name);
        if let Some(s) = saved {
            if !s.items.is_empty() {
                cfg.items.clone_from(&s.items);
            }
            cfg.island_palette.clone_from(&s.island_palette);
            cfg.island_font.clone_from(&s.island_font);
            cfg.island_font_size = s.island_font_size.clamp(11, 18);
            cfg.island_icon_size = s.island_icon_size.clamp(11, 20);
            cfg.island_opacity = s.island_opacity.clamp(40, 100);
            cfg.island_radius = s.island_radius.min(32);
        } else {
            let defaults = OverlayConfig::default();
            if cfg.items == defaults.items {
                cfg.items = items.to_vec();
            }
            if cfg.island_palette == defaults.island_palette {
                cfg.island_palette = palette.into();
            }
        }
    }
    cfg
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn foreground_and_game_override_background_tasks() {
        assert_eq!(choose(true, foreground_app("Code.exe"), true), Scene::Game);
        assert_eq!(
            choose(false, foreground_app("EXCEL.EXE"), true),
            Scene::Office
        );
        assert_eq!(
            choose(false, foreground_app("Code.exe"), false),
            Scene::Coding
        );
        assert_eq!(
            choose(false, foreground_app("chrome.exe"), true),
            Scene::Coding
        );
        assert_eq!(
            choose(false, foreground_app("unknown.exe"), false),
            Scene::Personal
        );
    }

    #[test]
    fn session_only_preserves_user_settings_and_restores() {
        let mut base = OverlayConfig {
            desktop: true,
            private_previews: true,
            quiet_until: 123,
            tray_pins: vec!["test.exe".into()],
            ..Default::default()
        };
        let before = base.clone();
        for (scene, palette) in [
            (Scene::Game, "midnight"),
            (Scene::Coding, "plum"),
            (Scene::Office, "ocean"),
        ] {
            let view = project(base.clone(), scene);
            assert_eq!(view.island_palette, palette);
            assert_ne!(view.items, base.items);
            assert_eq!(view.quiet_until, 123);
            assert_eq!(view.tray_pins, base.tray_pins);
            assert!(view.private_previews && !view.windows_notifications);
        }
        assert_eq!(project(base.clone(), Scene::Personal), before);
        base.items = vec![OverlayItem::CpuTemp];
        assert_eq!(project(base.clone(), Scene::Coding).items, base.items);
        base.desktop = false;
        assert_eq!(project(base.clone(), Scene::Game), base);
    }
}
