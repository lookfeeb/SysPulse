use embed_manifest::manifest::ExecutionLevel;
use embed_manifest::new_manifest;
use tauri_build::{try_build, Attributes, WindowsAttributes};

fn main() {
    // Cached linker arguments contain absolute manifest/resource paths.
    // Regenerate them when either Cargo target-directory configuration changes.
    println!("cargo:rerun-if-changed=../.cargo/config.toml");
    println!("cargo:rerun-if-changed=.cargo/config.toml");

    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        // embed_manifest sets link arguments on bins only. The bindings example
        // also links Tauri and needs TaskDialogIndirect from Common Controls v6.
        println!("cargo:rustc-link-arg-examples=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-examples=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'");
        if std::env::var_os("CARGO_FEATURE_DESKTOP_TESTS").is_some() {
            // embed_manifest targets application bins, not lib test harnesses.
            // Tauri's TaskDialogIndirect import needs Common Controls v6 even
            // in an ignored integration test, before the harness can start.
            println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
            println!("cargo:rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'");
        }
        let level = if std::env::var("PROFILE").as_deref() == Ok("release") {
            ExecutionLevel::RequireAdministrator
        } else {
            ExecutionLevel::AsInvoker
        };
        // A normal client cannot launch the elevated GUI for every callback.
        // MSVC must embed a distinct manifest in each binary (including ARM64).
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        for (bin, execution) in [
            ("Sysora", level),
            ("SysoraEvent", ExecutionLevel::AsInvoker),
        ] {
            let file = out.join(format!("{bin}.manifest"));
            let manifest = new_manifest(bin).requested_execution_level(execution);
            std::fs::write(&file, manifest.to_string()).expect("write application manifest");
            println!("cargo:rustc-link-arg-bin={bin}=/MANIFEST:EMBED");
            println!(
                "cargo:rustc-link-arg-bin={bin}=/MANIFESTINPUT:{}",
                file.display()
            );
            println!("cargo:rustc-link-arg-bin={bin}=/MANIFESTUAC:NO");
        }
    }

    let attrs = Attributes::new().windows_attributes(WindowsAttributes::new_without_app_manifest());
    if let Err(e) = try_build(attrs) {
        panic!("tauri_build failed: {e:#}");
    }
}
