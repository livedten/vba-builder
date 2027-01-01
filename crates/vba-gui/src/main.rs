//! Cross-platform Focus frontend and optional original Win32 launcher.
#![cfg_attr(windows, windows_subsystem = "windows")]
mod ai;
mod ai_panel;
mod code_editor;
mod dev_tools;
#[cfg(all(windows, target_arch = "x86_64"))]
mod dialogs;
mod focus_model;
mod focus_ui;
mod form_designer;
mod icon_asset;
mod ide_icons;
mod navigation;
mod operations;
mod project_editor;
mod sw_help;
#[cfg(all(windows, target_arch = "x86_64"))]
mod windows_ui;
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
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
    if args.iter().any(|s| s == "--smoke-focus") {
        if !focus_ui::smoke(manifest) {
            std::process::exit(1);
        }
        return;
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    if args.iter().any(|s| s == "--classic" || s == "--smoke-ui") {
        if !windows_ui::run(args.iter().any(|s| s == "--smoke-ui"), language, manifest) {
            std::process::exit(1)
        }
        return;
    }
    if let Err(e) = focus_ui::run(language, args.iter().any(|s| s == "--smoke-window")) {
        eprintln!("VBA Builder GUI: {e}");
        std::process::exit(1)
    }
}

