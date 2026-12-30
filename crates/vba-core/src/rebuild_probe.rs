//! Local differential tests for the SWP writer. No host launches or macro execution.
use crate::{Error, Kind, MAX_FILE, Result, diagnostics, inspect_container, read_stream, rebuild};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io::Cursor, path::Path};

const NAMES: [&str; 4] = [
    "01-exact-copy.swp",
    "02-identical-streams.swp",
    "03-reset-caches.swp",
    "04-comment-edit.swp",
];
const COMMENT: &str = "' VBA Builder differential test (comment only)";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Status {
    NotRun,
    Pass,
    Fail,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    file: String,
    sha256: String,
    bytes_equal_to_original: bool,
    open: Status,
    compile: Status,
    evidence: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Probe {
    schema_version: u32,
    builder_version: String,
    host_version: String,
    cases: Vec<Case>,
}

fn record(file: &str, bytes: &[u8], original: &[u8]) -> Case {
    Case {
        file: file.into(),
        sha256: diagnostics::sha(bytes),
        bytes_equal_to_original: bytes == original,
        open: Status::NotRun,
        compile: Status::NotRun,
        evidence: String::new(),
    }
}

/// A CFB-only control: apply the same stream rewrite operations without changing
/// its logical data, VBA source, or caches. All directory metadata and stream
/// payloads used by the logical comparison must match the original.
fn rewrite_identical(original: &[u8]) -> Result<Vec<u8>> {
    let mut c = cfb::CompoundFile::open(Cursor::new(original.to_vec()))?;
    let p = inspect_container(&mut c)?;
    let mut paths = vec![p.storage.join("dir"), p.storage.join("_VBA_PROJECT")];
    paths.extend(
        p.directory
            .modules
            .iter()
            .map(|m| p.storage.join(&m.stream)),
    );
    for path in paths {
        let bytes = read_stream(&mut c, &path)?;
        rebuild::rewrite_stream(&mut c, &path, &bytes)?;
    }
    c.flush()?;
    let output = c.into_inner().into_inner();
    if output.len() as u64 > MAX_FILE {
        return Err(Error::format("CFB control exceeds file limit"));
    }
    Ok(output)
}

/// Generate four controlled variants, all validated before creating the folder.
/// The source template is never edited. Protected/signed templates follow the
/// ordinary serializer guards. The final variant adds only an ASCII comment.
pub fn make(template: &Path, output: &Path) -> Result<()> {
    if !template
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("swp"))
    {
        return Err(Error::format(
            "differential probe requires a standalone SWP",
        ));
    }
    let original = rebuild::load(template, MAX_FILE)?;
    let mut c = cfb::CompoundFile::open(Cursor::new(original.as_slice()))?;
    let p = inspect_container(&mut c)?;
    let (index, module) = p
        .sources
        .iter()
        .enumerate()
        .find(|(i, m)| m.kind == Kind::Standard && !p.directory.modules[*i].readonly)
        .ok_or_else(|| Error::format("probe requires an editable standard module"))?;
    let edited = format!("{}\r\n{COMMENT}\r\n", module.text);
    drop(c);
    // Validate normal writer guards before any output is created.
    let (reset, reset_report) =
        rebuild::serialize_bytes(original.clone(), |_| Ok(BTreeMap::new()))?;
    let (changed, changed_report) = rebuild::serialize_source_bytes(original.clone(), |_| {
        Ok(BTreeMap::from([(index, edited)]))
    })?;
    if reset_report.changed != 0 || changed_report.changed != 1 {
        return Err(Error::format("probe source change accounting failed"));
    }
    let rewritten = rewrite_identical(&original)?;
    let snap = |data: &[u8]| diagnostics::snapshot_bytes(data, "swp", diagnostics::sha(data));
    let before = snap(&original)?;
    let rewrite_snapshot = snap(&rewritten)?;
    let reset_snapshot = snap(&reset)?;
    let changed_snapshot = snap(&changed)?;
    if !before.compare(&rewrite_snapshot).logical_equal
        || !before.compare(&reset_snapshot).modules_equal
        || !before.compare(&reset_snapshot).references_equal
        || !before.compare(&changed_snapshot).references_equal
        || before.modules.len() != changed_snapshot.modules.len()
        || before
            .modules
            .iter()
            .zip(&changed_snapshot.modules)
            .filter(|(a, b)| a != b)
            .count()
            != 1
        || before.modules[index] == changed_snapshot.modules[index]
    {
        return Err(Error::format("differential variant verification failed"));
    }
    let variants = [&original, &rewritten, &reset, &changed];
    let probe = Probe {
        schema_version: 1,
        builder_version: env!("CARGO_PKG_VERSION").into(),
        host_version: String::new(),
        cases: NAMES
            .iter()
            .zip(variants)
            .map(|(name, bytes)| record(name, bytes, &original))
            .collect(),
    };
    let report = toml::to_string_pretty(&probe)
        .map_err(|_| Error::format("probe report serialization failed"))?;
    fs::create_dir(output)?;
    for (name, bytes) in NAMES.iter().zip(variants) {
        rebuild::write_output(&output.join(name), bytes)?;
    }
    rebuild::write_output(&output.join("probe.toml"), report.as_bytes())?;
    rebuild::write_output(
        &output.join("PROBE.md"),
        include_str!("../../../docs/REBUILD_PROBE.md").as_bytes(),
    )?;
    Ok(())
}

#[derive(Debug)]
pub struct Summary {
    pub open_pass: usize,
    pub compile_pass: usize,
    pub first_open_failure: Option<&'static str>,
    pub first_compile_failure: Option<&'static str>,
    pub all_open_and_compile_pass: bool,
    pub cfb_control_distinct: bool,
}

/// Verify exact input hashes and ordered cases. Observations remain manual.
pub fn check(folder: &Path) -> Result<Summary> {
    let raw = rebuild::load(&folder.join("probe.toml"), 1024 * 1024)?;
    let report: Probe = toml::from_str(
        std::str::from_utf8(&raw).map_err(|_| Error::format("probe report must be UTF-8"))?,
    )
    .map_err(|_| Error::format("invalid probe report"))?;
    if report.schema_version != 1
        || report.builder_version != env!("CARGO_PKG_VERSION")
        || report.cases.len() != NAMES.len()
    {
        return Err(Error::format("probe schema, version or case count differs"));
    }
    let mut open_pass = 0;
    let mut compile_pass = 0;
    let mut first_open_failure = None;
    let mut first_compile_failure = None;
    let mut open_prefix = true;
    let mut compile_prefix = true;
    for (name, case) in NAMES.iter().zip(&report.cases) {
        if case.file != *name {
            return Err(Error::format("unexpected probe case name"));
        }
        let hash = diagnostics::sha(&rebuild::load(&folder.join(name), MAX_FILE)?);
        if !hash.eq_ignore_ascii_case(&case.sha256) {
            return Err(Error::format(format!("probe artifact changed: {name}")));
        }
        if case.bytes_equal_to_original != case.sha256.eq_ignore_ascii_case(&report.cases[0].sha256)
        {
            return Err(Error::format("inconsistent equality record"));
        }
        if (case.compile != Status::NotRun && case.open != Status::Pass)
            || ((case.open != Status::NotRun || case.compile != Status::NotRun)
                && (case.evidence.trim().is_empty()
                    || case.evidence.len() > 4096
                    || report.host_version.trim().is_empty()))
        {
            return Err(Error::format(
                "manual observations require host version, evidence, and successful open before compile",
            ));
        }
        if case.open == Status::Pass {
            open_pass += 1;
        }
        if case.compile == Status::Pass {
            compile_pass += 1;
        }
        if open_prefix && case.open == Status::Fail {
            first_open_failure = Some(*name);
        }
        if compile_prefix && case.compile == Status::Fail {
            first_compile_failure = Some(*name);
        }
        open_prefix &= case.open == Status::Pass;
        compile_prefix &= case.compile == Status::Pass;
    }
    Ok(Summary {
        open_pass,
        compile_pass,
        first_open_failure,
        first_compile_failure,
        all_open_and_compile_pass: open_pass == 4 && compile_pass == 4,
        cfb_control_distinct: !report.cases[1].bytes_equal_to_original,
    })
}
