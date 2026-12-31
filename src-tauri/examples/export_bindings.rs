// Keep this developer utility outside src/bin, which Tauri scans for bundled binaries.
fn main() {
    sysora_lib::export_bindings();
}
