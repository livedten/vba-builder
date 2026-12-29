#![forbid(unsafe_code)]
use std::{env, path::Path, process::ExitCode};

fn help() {
    println!(
        "VBA Builder {}\n\nUSAGE:\n  vba-builder inspect <file>\n  vba-builder extract <file> <new-directory>\n  vba-builder validate <file>\n  vba-builder replace <template> <module> <source-file> <new-output>\n  vba-builder build <template> <export-directory> <new-output>\n\nExperimental standalone VBA serialization; no macro execution or compilation.",
        env!("CARGO_PKG_VERSION")
    );
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let cmd = args.first().and_then(|s| s.to_str()).unwrap_or("");
    match (cmd, args.len()) {
        ("--version" | "-V", 1) => println!("vba-builder {}", env!("CARGO_PKG_VERSION")),
        ("--help" | "-h" | "help", 1) | ("", 0) => help(),
        ("inspect" | "validate", 2) => {
            let project = vba_core::inspect(Path::new(&args[1]))?;
            if cmd == "validate" {
                println!(
                    "OK: readable VBA metadata and {} source module(s); no syntax or host validation performed.",
                    project.sources.len()
                );
            } else {
                println!(
                    "Project: {:?}\nStorage: {:?}\nCode page: {}\nReferences: {}\nModules: {}",
                    project.directory.name,
                    project.storage,
                    project.directory.codepage,
                    project.directory.references,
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
            println!(
                "Serialized {} modules ({} changed); removed {} cache streams; verified {} unchanged streams; {} bytes. Host testing is required.",
                report.modules,
                report.changed,
                report.removed_cache_streams,
                report.preserved_streams,
                report.bytes
            );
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
