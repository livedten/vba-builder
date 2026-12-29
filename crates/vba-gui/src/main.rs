//! Native Windows launcher. All parsing, validation and writing remain in the
//! separate safe-Rust CLI. The Win32 FFI is confined to the platform module.
#![cfg_attr(all(windows, target_arch = "x86_64"), windows_subsystem = "windows")]

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
mod operations {
    use std::{ffi::OsString, path::Path};

    pub struct Operation {
        pub title: &'static str,
        pub verb: &'static str,
        pub fields: &'static [&'static str],
    }

    pub const OPERATIONS: &[Operation] = &[
        Operation {
            title: "Inspect VBA project",
            verb: "inspect",
            fields: &["Project file"],
        },
        Operation {
            title: "Validate project",
            verb: "validate",
            fields: &["Project file"],
        },
        Operation {
            title: "Create SWP from sources",
            verb: "create-swp",
            fields: &["Manifest TOML", "New SWP file"],
        },
        Operation {
            title: "Create raw VBA project",
            verb: "create-project",
            fields: &["Manifest TOML", "New BIN file"],
        },
        Operation {
            title: "Export project sources",
            verb: "export-project",
            fields: &["Project file", "New source directory"],
        },
        Operation {
            title: "Rebuild from sources",
            verb: "build-project",
            fields: &["Template project", "Source directory", "New output file"],
        },
        Operation {
            title: "Import FRM / FRX",
            verb: "add-vbe-form",
            fields: &[
                "Template project",
                "FRM file",
                "FRX file",
                "Code page",
                "New output file",
            ],
        },
        Operation {
            title: "Inspect Office project",
            verb: "office-inspect",
            fields: &["Office file"],
        },
        Operation {
            title: "Extract Office VBA",
            verb: "office-extract",
            fields: &["Office file", "New BIN file"],
        },
        Operation {
            title: "Replace Office code",
            verb: "office-replace",
            fields: &[
                "Office file",
                "Module name",
                "Source file",
                "New Office file",
            ],
        },
        Operation {
            title: "Audit registered libraries",
            verb: "audit-references",
            fields: &["Project file"],
        },
        Operation {
            title: "Plan library paths",
            verb: "plan-reference-paths",
            fields: &["Project file", "New local TOML plan"],
        },
        Operation {
            title: "Apply library path plan",
            verb: "apply-reference-paths",
            fields: &["Project file", "Reviewed TOML plan", "New output file"],
        },
        Operation {
            title: "Diagnostic report",
            verb: "diagnose",
            fields: &["Project file", "New local TOML report"],
        },
        Operation {
            title: "Compare VBA projects",
            verb: "compare-projects",
            fields: &["First project", "Second project"],
        },
        Operation {
            title: "Verify repeated build",
            verb: "verify-build",
            fields: &["Manifest TOML", "Format: swp or bin"],
        },
        Operation {
            title: "Batch validate",
            verb: "batch-validate",
            fields: &["Directory"],
        },
        Operation {
            title: "Batch create SWP",
            verb: "batch-create-swp",
            fields: &["Projects directory", "New output directory"],
        },
        Operation {
            title: "Create host test kit",
            verb: "make-host-kit",
            fields: &["New kit directory"],
        },
        Operation {
            title: "Check host test report",
            verb: "check-host-report",
            fields: &["Report TOML", "Tested artifact"],
        },
    ];

    pub fn args(index: usize, values: &[OsString]) -> Result<Vec<OsString>, &'static str> {
        let op = OPERATIONS.get(index).ok_or("Select an operation.")?;
        if values.len() != op.fields.len()
            || values.iter().any(|v| v.to_string_lossy().trim().is_empty())
        {
            return Err("Complete all required fields.");
        }
        let mut result = vec![OsString::from(op.verb)];
        result.extend(values.iter().cloned());
        Ok(result)
    }

    pub fn sibling_cli(gui: &Path) -> Result<std::path::PathBuf, &'static str> {
        let folder = gui.parent().ok_or("GUI installation directory missing.")?;
        Ok(folder.join("vba-builder.exe"))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn fixed_allowlist_and_literal_paths() {
            for (i, op) in OPERATIONS.iter().enumerate() {
                assert!(!op.title.is_empty() && op.fields.len() <= 5 && !op.fields.is_empty());
                let v = vec![OsString::from("C:\\literal ; & name"); op.fields.len()];
                let a = args(i, &v).unwrap();
                assert_eq!(a[0], op.verb);
                assert_eq!(&a[1..], &v);
                assert!(args(i, &[]).is_err());
            }
            assert!(args(usize::MAX, &[]).is_err());
            assert!(args(0, &[OsString::from(" ")]).is_err());
            assert_eq!(
                sibling_cli(Path::new("folder/gui.exe")).unwrap(),
                Path::new("folder/vba-builder.exe")
            );
        }
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod windows_ui;

#[cfg(all(windows, target_arch = "x86_64"))]
fn main() {
    let smoke = std::env::args_os()
        .nth(1)
        .is_some_and(|s| s == "--smoke-ui");
    if !windows_ui::run(smoke) {
        std::process::exit(1);
    }
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn main() {
    eprintln!("Native GUI preview requires Windows x64. Use the CLI or optional Tk frontend.");
}
