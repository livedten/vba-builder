#![forbid(unsafe_code)]
use std::{env, path::Path, process::ExitCode};

fn help() {
    println!(
        "VBA Builder {}\n\nUSAGE:\n  vba-builder create-project <manifest.toml> <new.bin>\n  vba-builder create-swp <manifest.toml> <new.swp>\n  vba-builder office-inspect <file.xlsm|docm|pptm>\n  vba-builder office-extract <file> <new.bin>\n  vba-builder office-replace <file> <module> <source> <new-file>\n  vba-builder list-references <file>\n  vba-builder audit-references <file>\n  vba-builder diagnose <file> <new-report.toml>\n  vba-builder compare-projects <first-file> <second-file>\n  vba-builder verify-build <manifest.toml> <swp|bin>\n  vba-builder plan-reference-paths <project.swp|bin> <new-plan.toml>\n  vba-builder apply-reference-paths <project.swp|bin> <plan.toml> <new-output>\n  vba-builder make-host-kit <new-directory>\n  vba-builder make-rebuild-probe <template.swp> <new-directory>\n  vba-builder check-rebuild-probe <probe-directory>\n  vba-builder check-host-report <report.toml> <tested-artifact>\n  vba-builder add-reference <template> <reference.toml> <new-output>\n  vba-builder remove-reference <template> <name> <new-output>\n  vba-builder copy-references <template> <donor> <new-output>\n  vba-builder batch-validate <directory>\n  vba-builder batch-create-swp <projects-directory> <new-output-directory>\n  vba-builder inspect <file>\n  vba-builder extract <file> <new-directory>\n  vba-builder validate <file>\n  vba-builder replace <template> <module> <source-file> <new-output>\n  vba-builder build <template> <export-directory> <new-output>\n  vba-builder add-module <template> <name> <source.bas> <new-output>\n  vba-builder remove-module <template> <name> <new-output>\n  vba-builder remove-form <template> <name> <new-output>\n  vba-builder add-form <template> <donor> <name> <new-output>\n  vba-builder add-vbe-form <template> <form.frm> <form.frx> <code-page> <new-output>\n  vba-builder rename-module <template> <old-name> <new-name> <new-output>\n  vba-builder export-project <template> <new-directory>\n  vba-builder export-project-full <template> <new-directory>\n  vba-builder build-project <template> <project-directory> <new-output>\n  vba-builder export-class <template> <name> <new.cls> [--native]\n  vba-builder add-class <template> <name> <source.cls> <new-output> [--native]\n  vba-builder replace-class <template> <name> <source.cls> <new-output> [--native]\n  vba-builder preview-form <template> <name>\n  vba-builder preview-vbe-form <form.frm> <form.frx> <code-page>\n  vba-builder export-form <template> <name> <new-directory>\n  vba-builder verify-form <template> <name> <snapshot-directory>\n  vba-builder export-vbe-form <template> <name> <new-directory>\n  vba-builder verify-vbe-form <form.frm> <form.frx> <code-page>\n  vba-builder extract-vbe-form-code <form.frm> <form.frx> <code-page> <new-code-file>\n  vba-builder replace-vbe-form <template> <name> <form.frm> <form.frx> <new-output>\n\nExperimental standalone VBA serialization; no macro execution or compilation.",
        env!("CARGO_PKG_VERSION")
    );
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let cmd = args.first().and_then(|s| s.to_str()).unwrap_or("");
    match (cmd, args.len()) {
        ("--version" | "-V", 1) => println!("vba-builder {}", env!("CARGO_PKG_VERSION")),
        ("--help" | "-h" | "help", 1) | ("", 0) => help(),
        ("create-project" | "create-swp", 3) => {
            let build = if cmd == "create-swp" {
                vba_core::create::build_swp
            } else {
                vba_core::create::build
            };
            let report = build(Path::new(&args[1]), Path::new(&args[2]))?;
            println!(
                "Created experimental VBA container: {} modules, {} registered references, {} bytes. No compilation; native host testing is required.",
                report.modules, report.references, report.bytes
            );
        }
        ("office-extract", 3) => {
            vba_core::office::extract(Path::new(&args[1]), Path::new(&args[2]))?;
            println!("Extracted exact embedded VBA part; no host test performed.");
        }
        ("office-replace", 5) => {
            let r = vba_core::office::replace(
                Path::new(&args[1]),
                args[2].to_str().ok_or("module name must be Unicode")?,
                Path::new(&args[3]),
                Path::new(&args[4]),
            )?;
            println!(
                "Rebuilt embedded VBA: {} modules ({} changed). Other Office part payloads verified; host test required.",
                r.modules, r.changed
            );
        }
        ("audit-references", 2) => {
            let report = vba_core::reference_audit::audit(Path::new(&args[1]))?;
            for entry in &report.entries {
                println!(
                    "{:?} [{}] {:?}: {:?}; path {:?}",
                    entry.name, entry.kind, entry.identity, entry.registration, entry.path_relation
                );
            }
            println!(
                "{} references; registry metadata only, no DLL loading, file probing or host binding.",
                report.entries.len()
            );
            if !report.all_exact() {
                return Err(
                    "one or more references require manual review (or none are declared)".into(),
                );
            }
        }
        ("diagnose", 3) => {
            let r = vba_core::diagnostics::write_report(Path::new(&args[1]), Path::new(&args[2]))?;
            println!(
                "Structural report: {} modules, {} references, {} CFB entries. SHA-256: {}. Keep the report local; no host test performed.",
                r.modules.len(),
                r.references.len(),
                r.entries.len(),
                r.artifact_sha256
            );
        }
        ("compare-projects", 3) | ("verify-build", 3) => {
            let r = if cmd == "compare-projects" {
                vba_core::diagnostics::inspect(Path::new(&args[1]))?
                    .compare(&vba_core::diagnostics::inspect(Path::new(&args[2]))?)
            } else {
                let swp = match args[2].to_str() {
                    Some("swp") => true,
                    Some("bin") => false,
                    _ => return Err("verify-build format must be swp or bin".into()),
                };
                vba_core::diagnostics::verify_build(Path::new(&args[1]), swp)?
            };
            println!(
                "Artifact bytes equal: {}; embedded project bytes equal: {}; logical CFB inventory equal: {}; source modules equal: {}; reference records equal: {}; stream/storage inventory equal: {}.",
                r.artifact_equal,
                r.project_bytes_equal,
                r.logical_equal,
                r.modules_equal,
                r.references_equal,
                r.inventory_equal
            );
            println!(
                "Logical comparison excludes CFB timestamps, allocation and outer Office document data. No native VBA-host evidence."
            );
            if !r.logical_equal {
                return Err("logical VBA project differs".into());
            }
        }
        ("plan-reference-paths", 3) | ("apply-reference-paths", 4) => {
            let r = if cmd == "plan-reference-paths" {
                vba_core::reference_repair::plan(Path::new(&args[1]), Path::new(&args[2]))?
            } else {
                vba_core::reference_repair::apply(
                    Path::new(&args[1]),
                    Path::new(&args[2]),
                    Path::new(&args[3]),
                )?
            };
            println!(
                "{}: {} path changes, {} already matching, {} unresolved. Registry metadata only; review locally and test in the native host.",
                cmd, r.changes, r.matching, r.unresolved
            );
        }
        ("make-host-kit", 2) => {
            let sha = vba_core::hostkit::create_kit(Path::new(&args[1]))?;
            println!(
                "Created experimental host test kit; BuilderProbe.swp SHA-256: {sha}. Follow HOST_TEST.md. No host launched."
            );
        }
        ("make-rebuild-probe", 3) => {
            vba_core::rebuild_probe::make(Path::new(&args[1]), Path::new(&args[2]))?;
            println!(
                "Created four local SWP controls and probe.toml. See PROBE.md; no VBA host launched."
            );
        }
        ("check-rebuild-probe", 2) => {
            let r = vba_core::rebuild_probe::check(Path::new(&args[1]))?;
            println!(
                "Four artifact fingerprints verified; CFB control physically distinct: {}.",
                r.cfb_control_distinct
            );
            println!(
                "Manually reported: {} open passes, {} compile passes. First ordered open failure: {}; first ordered compile failure: {}.",
                r.open_pass,
                r.compile_pass,
                r.first_open_failure.unwrap_or("none established"),
                r.first_compile_failure.unwrap_or("none established")
            );
            println!("Manual observations only; no independent host validation or execution.");
            if !r.all_open_and_compile_pass {
                return Err("differential probe incomplete or failed".into());
            }
        }
        ("check-host-report", 3) => {
            let r = vba_core::hostkit::check_report(Path::new(&args[1]), Path::new(&args[2]))?;
            println!(
                "Manually reported: {} pass, {} fail, {} not run; metadata complete: {}; artifact hash matches: {}.",
                r.passed, r.failed, r.not_run, r.metadata_complete, r.hash_matches
            );
            println!(
                "This checks completeness and fingerprint only, not the truth of reported observations."
            );
            if !r.all_reported_pass() {
                return Err("host report incomplete, failed or mismatched".into());
            }
        }
        ("list-references", 2) => {
            let p = vba_core::inspect(Path::new(&args[1]))?;
            for r in p.directory.reference_info {
                println!("{:?} [{}] {:?}", r.name, r.kind, r.libid);
            }
        }
        ("copy-references", 4) => {
            let count = vba_core::references::copy(
                Path::new(&args[1]),
                Path::new(&args[2]),
                Path::new(&args[3]),
            )?;
            println!(
                "Copied {count} compatible reference records; native binding is not verified."
            );
        }
        ("add-reference" | "remove-reference", 4) => {
            let count = if cmd == "add-reference" {
                vba_core::references::add(
                    Path::new(&args[1]),
                    Path::new(&args[2]),
                    Path::new(&args[3]),
                )?
            } else {
                vba_core::references::remove(
                    Path::new(&args[1]),
                    args[2].to_str().ok_or("reference name must be Unicode")?,
                    Path::new(&args[3]),
                )?
            };
            println!("Serialized {count} references; reference binding and host tests required.");
        }
        ("batch-validate", 2) | ("batch-create-swp", 3) => {
            let entries = if cmd == "batch-validate" {
                vba_core::batch::validate(Path::new(&args[1]))?
            } else {
                vba_core::batch::create_swp(Path::new(&args[1]), Path::new(&args[2]))?
            };
            let mut failed = 0;
            for entry in &entries {
                match &entry.result {
                    Ok(n) => println!("OK {:?}: {n} source modules", entry.path),
                    Err(e) => {
                        failed += 1;
                        println!("ERROR {:?}: {e}", entry.path);
                    }
                }
            }
            println!(
                "{} files: {} successful, {failed} failed; structural validation only.",
                entries.len(),
                entries.len() - failed
            );
            if failed != 0 {
                return Err("batch contains invalid files".into());
            }
        }
        ("inspect" | "validate" | "office-inspect", 2) => {
            let project = if cmd == "office-inspect" {
                vba_core::office::inspect(Path::new(&args[1]))?
            } else {
                vba_core::inspect(Path::new(&args[1]))?
            };
            if cmd == "validate" {
                println!(
                    "OK: readable VBA metadata and {} source module(s); no syntax or host validation performed.",
                    project.sources.len()
                );
            } else {
                println!(
                    "Project: {:?}\nStorage: {:?}\nCode page: {}\nReferences: {}\nMSForms control reference: {}\nModules: {}",
                    project.directory.name,
                    project.storage,
                    project.directory.codepage,
                    project.directory.references,
                    if project.directory.has_forms_reference {
                        "yes"
                    } else {
                        "no"
                    },
                    project.sources.len()
                );
                for source in &project.sources {
                    println!(
                        "  {:?} [{}] ({} UTF-8 bytes)",
                        source.name,
                        source.kind,
                        source.text.len()
                    );
                }
            }
        }
        ("extract", 3) => {
            let project = vba_core::inspect(Path::new(&args[1]))?;
            vba_core::extract(&project, Path::new(&args[2]))?;
            println!(
                "Exported {} code modules. Non-standard modules are code-only, not complete importable components.",
                project.sources.len()
            );
        }
        ("replace", 5) | ("build", 4) => {
            let report = if cmd == "replace" {
                vba_core::rebuild::replace(
                    Path::new(&args[1]),
                    args[2].to_str().ok_or("module name must be Unicode")?,
                    Path::new(&args[3]),
                    Path::new(&args[4]),
                )?
            } else {
                vba_core::rebuild::build(
                    Path::new(&args[1]),
                    Path::new(&args[2]),
                    Path::new(&args[3]),
                )?
            };
            if report.changed == 0 {
                println!(
                    "No source changes: copied original bytes exactly; no native compilation performed."
                );
            }
            println!(
                "Serialized {} modules ({} changed); removed {} cache streams; verified {} unchanged streams; {} bytes. Host testing is required.",
                report.modules,
                report.changed,
                report.removed_cache_streams,
                report.preserved_streams,
                report.bytes
            );
        }
        ("add-module", 5) | ("remove-module", 4) | ("remove-form", 4) | ("rename-module", 5) => {
            let input = Path::new(&args[1]);
            let name = args[2].to_str().ok_or("module name must be Unicode")?;
            let report = match cmd {
                "add-module" => {
                    vba_core::structure::add(input, name, Path::new(&args[3]), Path::new(&args[4]))?
                }
                "remove-form" => {
                    vba_core::structure::remove_form(input, name, Path::new(&args[3]))?
                }
                "remove-module" => vba_core::structure::remove(input, name, Path::new(&args[3]))?,
                "rename-module" => vba_core::structure::rename(
                    input,
                    name,
                    args[3].to_str().ok_or("module name must be Unicode")?,
                    Path::new(&args[4]),
                )?,
                _ => unreachable!(),
            };
            println!(
                "Serialized {} modules; verified {} unrelated streams; {} bytes. Cross-module code references are not rewritten; host testing is required.",
                report.modules, report.preserved_streams, report.bytes
            );
        }
        ("add-form", 5) => {
            let report = vba_core::structure::add_form(
                Path::new(&args[1]),
                Path::new(&args[2]),
                args[3].to_str().ok_or("form name must be Unicode")?,
                Path::new(&args[4]),
            )?;
            println!(
                "Imported UserForm; {} modules; verified {} unrelated streams; {} bytes. Host testing is required.",
                report.modules, report.preserved_streams, report.bytes
            );
        }
        ("export-project" | "export-project-full", 3) => {
            let full = cmd == "export-project-full";
            let manifest = if full {
                vba_core::manifest::export_project_full(Path::new(&args[1]), Path::new(&args[2]))?
            } else {
                vba_core::manifest::export_project(Path::new(&args[1]), Path::new(&args[2]))?
            };
            println!(
                "Exported {} components and vba-project.toml. {}",
                manifest.components.len(),
                if full {
                    "Native-style FRM/FRX pairs; FRM uses project code page. Native VBE import unverified."
                } else {
                    "Forms are code-only."
                }
            );
        }
        ("build-project", 4) => {
            let report = vba_core::manifest::build_project(
                Path::new(&args[1]),
                Path::new(&args[2]),
                Path::new(&args[3]),
            )?;
            if report.changed == 0 && report.designer_streams_changed == 0 {
                println!(
                    "No source changes: copied original bytes exactly; no native compilation performed."
                );
            }
            println!(
                "Serialized {} modules ({} changed); {} designer streams changed; verified {} unchanged streams; {} bytes. Host testing is required.",
                report.modules,
                report.changed,
                report.designer_streams_changed,
                report.preserved_streams,
                report.bytes
            );
        }
        ("preview-form", 3) | ("preview-vbe-form", 4) => {
            let p = if cmd == "preview-form" {
                vba_core::vbeform::preview_project(
                    Path::new(&args[1]),
                    args[2].to_str().ok_or("invalid form name")?,
                )?
            } else {
                vba_core::vbeform::preview_pair(
                    Path::new(&args[1]),
                    Path::new(&args[2]),
                    args[3].to_str().ok_or("invalid code page")?.parse()?,
                )?
            };
            println!(
                "Form {:?} caption {:?}, client twips {:?}; {} controls",
                p.name,
                p.caption,
                p.client_twips,
                p.controls.len()
            );
            for c in p.controls {
                println!(
                    "{:?} [{}] depth={} position={:?} size={:?} (HIMETRIC) caption={:?} warning={:?}",
                    c.name,
                    c.kind(),
                    c.depth,
                    c.position,
                    c.size,
                    c.caption,
                    c.detail_warning
                );
            }
            println!("Static preview; actual host rendering and execution not tested.");
        }
        ("export-form" | "verify-form", 4) => {
            let template = Path::new(&args[1]);
            let name = args[2].to_str().ok_or("form name must be Unicode")?;
            let bundle = Path::new(&args[3]);
            let designer = if cmd == "export-form" {
                vba_core::forms::export(template, name, bundle)?
            } else {
                vba_core::forms::verify(template, name, bundle)?
            };
            println!(
                "{} designer entries. Raw designer snapshot, not importable FRM/FRX.",
                designer.entries.len()
            );
        }
        ("export-vbe-form", 4) => {
            vba_core::vbeform::export(
                Path::new(&args[1]),
                args[2].to_str().ok_or("form name must be Unicode")?,
                Path::new(&args[3]),
            )?;
            println!(
                "Experimental native-style FRM/FRX pair exported; VBE import testing is required."
            );
        }
        ("verify-vbe-form", 4) | ("extract-vbe-form-code", 5) => {
            let frm = Path::new(&args[1]);
            let frx = Path::new(&args[2]);
            let code_page = args[3]
                .to_str()
                .ok_or("code page must be numeric")?
                .parse::<u16>()?;
            if cmd == "verify-vbe-form" {
                vba_core::vbeform::read(frm, frx, code_page)?;
            } else {
                vba_core::vbeform::extract_code(frm, frx, code_page, Path::new(&args[4]))?;
            }
            println!(
                "Supported FRM/FRX structure verified; native import and VBA compilation are unverified."
            );
        }
        ("add-vbe-form", 6) => {
            let code_page = args[4]
                .to_str()
                .ok_or("code page must be numeric")?
                .parse::<u16>()?;
            let report = vba_core::vbeform::add(
                Path::new(&args[1]),
                Path::new(&args[2]),
                Path::new(&args[3]),
                code_page,
                Path::new(&args[5]),
            )?;
            println!(
                "Added UserForm from FRM/FRX; {} modules; verified {} unrelated streams; {} bytes. Host testing is required.",
                report.modules, report.preserved_streams, report.bytes
            );
        }
        ("replace-vbe-form", 6) => {
            let changed = vba_core::vbeform::replace(
                Path::new(&args[1]),
                args[2].to_str().ok_or("form name must be Unicode")?,
                Path::new(&args[3]),
                Path::new(&args[4]),
                Path::new(&args[5]),
            )?;
            println!("{changed} designer streams changed; native host testing is required.");
        }
        ("export-class", 4 | 5) => {
            let native = args.len() == 5;
            if native && args[4] != "--native" {
                return Err("expected --native".into());
            }
            vba_core::classfile::export(
                Path::new(&args[1]),
                args[2].to_str().ok_or("class name must be Unicode")?,
                Path::new(&args[3]),
                native,
            )?;
            println!("Exported conventional VBE class file. Host import testing is required.");
        }
        ("add-class" | "replace-class", 5 | 6) => {
            let native = args.len() == 6;
            if native && args[5] != "--native" {
                return Err("expected --native".into());
            }
            let template = Path::new(&args[1]);
            let name = args[2].to_str().ok_or("class name must be Unicode")?;
            let src = Path::new(&args[3]);
            let out = Path::new(&args[4]);
            if cmd == "add-class" {
                let report = vba_core::structure::add_class(template, name, src, out, native)?;
                println!(
                    "Serialized {} modules; verified {} unrelated streams. Host testing is required.",
                    report.modules, report.preserved_streams
                );
            } else {
                let report = vba_core::rebuild::replace_class(template, name, src, out, native)?;
                if report.changed == 0 {
                    println!(
                        "No source changes: copied original bytes exactly; no native compilation performed."
                    );
                }
                println!(
                    "Serialized {} modules ({} changed); verified {} unchanged streams. Host testing is required.",
                    report.modules, report.changed, report.preserved_streams
                );
            }
        }
        _ => {
            help();
            return Err("invalid command or argument count".into());
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Error: {e}");
            ExitCode::FAILURE
        }
    }
}
