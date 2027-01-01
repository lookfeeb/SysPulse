//! Hook entry point. No GUI, single-instance lock or elevation request.
#![windows_subsystem = "windows"]

fn main() {
    #[cfg(windows)]
    sysora_lib::handle_island_event();
}
