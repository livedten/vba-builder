//! Native Windows launcher. All parsing, validation and writing remain in the
//! separate safe-Rust CLI. The Win32 FFI is confined to the platform module.
#![cfg_attr(all(windows, target_arch = "x86_64"), windows_subsystem = "windows")]

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
mod operations;

#[cfg(all(windows, target_arch = "x86_64"))]
mod windows_ui;

#[cfg(all(windows, target_arch = "x86_64"))]
mod dialogs;

#[cfg(all(windows, target_arch = "x86_64"))]
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let smoke = args.iter().any(|s| s == "--smoke-ui");
    let language = if args.iter().any(|s| s == "--ru") {
        Some(operations::Language::Russian)
    } else if args.iter().any(|s| s == "--en") {
        Some(operations::Language::English)
    } else {
        None
    };
    let manifest = args
        .windows(2)
        .find(|a| a[0] == "--smoke-manifest")
        .map(|a| a[1].as_os_str());
    if !windows_ui::run(smoke, language, manifest) {
        std::process::exit(1);
    }
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn main() {
    eprintln!("Native GUI preview requires Windows x64. Use the CLI or optional Tk frontend.");
}
