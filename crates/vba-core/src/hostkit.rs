//! Generate deliberately harmless acceptance fixtures and validate local,
//! manually recorded test evidence. Never launches any VBA host.
use crate::{Error, MAX_FILE, Result, create, rebuild};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fs, path::Path};

const MANIFEST: &str = r#"schema_version = 1
name = "BuilderProbe"
project_id = "89ABCDEF-1234-4ABC-8123-456789ABCDEF"
code_page = 1251

[[modules]]
name = "MainModule"
kind = "standard"

[[modules]]
name = "ProbeClass"
kind = "class"
"#;
const MAIN: &str = r#"Attribute VB_Name = "MainModule"
Option Explicit

Public Sub Main()
    Dim probe As ProbeClass
    Set probe = New ProbeClass
    ' Проверка кириллицы и класса.
    MsgBox "VBA Builder: " & probe.Value
End Sub
"#;
const CLASS: &str = r#"VERSION 1.0 CLASS
BEGIN
  MultiUse = -1
END
Attribute VB_Name = "ProbeClass"
Attribute VB_GlobalNameSpace = False
Attribute VB_Creatable = False
Attribute VB_PredeclaredId = False
Attribute VB_Exposed = False
Option Explicit

Public Property Get Value() As Long
    Value = 42
End Property
"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Host {
    Solidworks,
    Excel,
    Word,
    Powerpoint,
}

impl Host {
    fn label(self) -> &'static str {
        match self {
            Self::Solidworks => "solidworks",
            Self::Excel => "excel",
            Self::Word => "word",
            Self::Powerpoint => "powerpoint",
        }
    }
    fn extension(self) -> &'static str {
        match self {
            Self::Solidworks => "swp",
            Self::Excel => "xlsm",
            Self::Word => "docm",
            Self::Powerpoint => "pptm",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Profile {
    Basic,
    Forms,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Status {
    NotRun,
    Pass,
    Fail,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Check {
    id: String,
    status: Status,
    evidence: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReportFile {
    schema_version: u32,
    builder_version: String,
    builder_commit: String,
    host: Host,
    profile: Profile,
    host_version: String,
    windows_version: String,
    architecture: String,
    vba_version: String,
    test_date: String,
    artifact_sha256: String,
    checks: Vec<Check>,
}

fn required(host: Host, profile: Profile) -> Vec<&'static str> {
    let mut ids = vec![
        "open",
        "components",
        "references",
        "compile",
        "run",
        "save-reopen",
        "original-preserved",
        "failure-guards",
    ];
    if host != Host::Solidworks {
        ids.push("document-preserved");
    }
    if profile == Profile::Forms {
        ids.extend(["form-designer", "form-event"]);
    }
    ids
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn template(host: Host, profile: Profile, artifact_sha256: String) -> ReportFile {
    ReportFile {
        schema_version: 1,
        builder_version: env!("CARGO_PKG_VERSION").into(),
        builder_commit: String::new(),
        host,
        profile,
        host_version: String::new(),
        windows_version: String::new(),
        architecture: "x64".into(),
        vba_version: String::new(),
        test_date: String::new(),
        artifact_sha256,
        checks: required(host, profile)
            .into_iter()
            .map(|id| Check {
                id: id.into(),
                status: Status::NotRun,
                evidence: String::new(),
            })
            .collect(),
    }
}

fn save_report(path: &Path, report: &ReportFile) -> Result<()> {
    let s = toml::to_string_pretty(report)
        .map_err(|e| Error::format(format!("report serialization failed: {e}")))?;
    rebuild::write_output(path, s.as_bytes())
}

/// Produce an experimental SWP and source/acceptance templates. The generated
/// macro contains only a class returning 42 and a message box, not host API calls.
pub fn create_kit(output: &Path) -> Result<String> {
    fs::create_dir(output)?;
    let modules = output.join("modules");
    fs::create_dir(&modules)?;
    let manifest = output.join("project.toml");
    rebuild::write_output(&manifest, MANIFEST.as_bytes())?;
    rebuild::write_output(&modules.join("MainModule.bas"), MAIN.as_bytes())?;
    rebuild::write_output(&modules.join("ProbeClass.cls"), CLASS.as_bytes())?;
    let replacement = MAIN.replace("VBA Builder: ", "VBA Builder Office: ");
    rebuild::write_output(
        &output.join("OfficeReplacement.bas"),
        replacement.as_bytes(),
    )?;
    let swp = output.join("BuilderProbe.swp");
    create::build_swp(&manifest, &swp)?;
    let sha = hash(&rebuild::load(&swp, MAX_FILE)?);
    let reports = output.join("reports");
    fs::create_dir(&reports)?;
    for host in [Host::Solidworks, Host::Excel, Host::Word, Host::Powerpoint] {
        for profile in [Profile::Basic, Profile::Forms] {
            let suffix = if profile == Profile::Basic {
                "basic"
            } else {
                "forms"
            };
            let digest = if host == Host::Solidworks && profile == Profile::Basic {
                sha.clone()
            } else {
                String::new()
            };
            save_report(
                &reports.join(format!("{}-{suffix}.toml", host.label())),
                &template(host, profile, digest),
            )?;
        }
    }
    rebuild::write_output(
        &output.join("HOST_TEST.md"),
        include_str!("../../../docs/HOST_TEST.md").as_bytes(),
    )?;
    Ok(sha)
}

#[derive(Debug)]
pub struct CheckSummary {
    pub passed: usize,
    pub failed: usize,
    pub not_run: usize,
    pub metadata_complete: bool,
    pub hash_matches: bool,
}
impl CheckSummary {
    pub fn all_reported_pass(&self) -> bool {
        self.passed > 0
            && self.failed == 0
            && self.not_run == 0
            && self.metadata_complete
            && self.hash_matches
    }
}

fn nonempty(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 4096 && !s.chars().any(|c| c == '\0')
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || !b
            .iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    {
        return false;
    }
    let month = s[5..7].parse::<u8>().unwrap_or(0);
    let day = s[8..].parse::<u8>().unwrap_or(0);
    let year = s[..4].parse::<u16>().unwrap_or(0);
    let max = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 400 == 0 || (year % 4 == 0 && year % 100 != 0) => 29,
        2 => 28,
        _ => 0,
    };
    year >= 2000 && day > 0 && day <= max
}

fn summarize(r: &ReportFile, artifact_sha: &str) -> Result<CheckSummary> {
    if r.schema_version != 1 || r.builder_version != env!("CARGO_PKG_VERSION") {
        return Err(Error::format(
            "report schema or builder version differs from this executable",
        ));
    }
    let req: BTreeSet<_> = required(r.host, r.profile).into_iter().collect();
    let actual: BTreeSet<_> = r.checks.iter().map(|c| c.id.as_str()).collect();
    if req != actual || r.checks.len() != req.len() {
        return Err(Error::format(
            "missing, duplicate or unexpected test case identifiers",
        ));
    }
    let mut out = CheckSummary {
        passed: 0,
        failed: 0,
        not_run: 0,
        metadata_complete: false,
        hash_matches: false,
    };
    for check in &r.checks {
        if check.status != Status::NotRun && !nonempty(&check.evidence) {
            return Err(Error::format(
                "pass/fail requires a local observation for every test case",
            ));
        }
        match check.status {
            Status::Pass => out.passed += 1,
            Status::Fail => out.failed += 1,
            Status::NotRun => out.not_run += 1,
        }
    }
    out.metadata_complete = hex(&r.builder_commit, 40)
        && nonempty(&r.host_version)
        && nonempty(&r.windows_version)
        && r.architecture == "x64"
        && nonempty(&r.vba_version)
        && date(&r.test_date);
    out.hash_matches =
        hex(&r.artifact_sha256, 64) && r.artifact_sha256.eq_ignore_ascii_case(artifact_sha);
    Ok(out)
}

/// Check the report schema and artifact fingerprint, not the truth of manual observations.
pub fn check_report(report: &Path, artifact: &Path) -> Result<CheckSummary> {
    let data = rebuild::load(report, 1024 * 1024)?;
    let text = std::str::from_utf8(&data).map_err(|_| Error::format("report must be UTF-8"))?;
    let r: ReportFile =
        toml::from_str(text).map_err(|e| Error::format(format!("invalid host report: {e}")))?;
    if !artifact
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case(r.host.extension()))
    {
        return Err(Error::format(
            "artifact extension does not match report host",
        ));
    }
    let actual = hash(&rebuild::load(artifact, MAX_FILE)?);
    summarize(&r, &actual)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn report_cannot_pass_without_metadata_and_evidence() {
        let sha = "a".repeat(64);
        let mut r = template(Host::Solidworks, Profile::Forms, sha.clone());
        assert!(!summarize(&r, &sha).unwrap().all_reported_pass());
        r.checks[0].status = Status::Pass;
        assert!(summarize(&r, &sha).is_err());
        for c in &mut r.checks {
            c.status = Status::Pass;
            c.evidence = "Synthetic unit test observation".into();
        }
        assert!(!summarize(&r, &sha).unwrap().all_reported_pass());
        r.builder_commit = "b".repeat(40);
        r.host_version = "Synthetic test host".into();
        r.windows_version = "Synthetic test Windows".into();
        r.vba_version = "Synthetic test VBA".into();
        r.test_date = "2026-12-30".into();
        assert!(summarize(&r, &sha).unwrap().all_reported_pass());
        assert!(!summarize(&r, &"b".repeat(64)).unwrap().all_reported_pass());
        r.checks.pop();
        assert!(summarize(&r, &sha).is_err());
    }
    #[test]
    fn dates_are_calendar_dates() {
        assert!(date("2024-02-29"));
        assert!(!date("2026-02-29"));
        assert!(!date("2026-13-01"));
        assert!(!date("2026-01-00"));
    }
}
