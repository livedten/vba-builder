//! Read-only Windows x64 registry audit. No COM loading, DLL loading, file probing,
//! registry writes, library binding or remote lookup.
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
use crate::dir::ReferenceInfo;
use crate::{Error, Result, create::guid};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Libid {
    pub guid: String,
    pub major: u16,
    pub minor: u16,
    pub lcid: u32,
    pub path: String,
}

/// Parse a Windows type library LIBID according to MS-OVBA 2.1.1.8.
/// A '#' in a display name is permitted; a '#' in a path is not.
pub fn parse_libid(text: &str) -> Result<Libid> {
    let bad = || Error::format("unsupported Windows type-library LIBID");
    let mut fields = text.splitn(5, '#');
    let head = fields.next().ok_or_else(bad)?;
    let id = head
        .strip_prefix("*\\G{")
        .and_then(|s| s.strip_suffix('}'))
        .ok_or_else(bad)?;
    let id = guid(id)?;
    let version = fields.next().ok_or_else(bad)?;
    let (a, b) = version.split_once('.').ok_or_else(bad)?;
    let loc = fields.next().ok_or_else(bad)?;
    let path = fields.next().ok_or_else(bad)?;
    let display = fields.next().ok_or_else(bad)?;
    let hex =
        |s: &str, max| !s.is_empty() && s.len() <= max && s.bytes().all(|b| b.is_ascii_hexdigit());
    if !hex(a, 4)
        || !hex(b, 4)
        || !hex(loc, 8)
        || path.chars().chain(display.chars()).any(char::is_control)
    {
        return Err(bad());
    }
    Ok(Libid {
        guid: id,
        major: u16::from_str_radix(a, 16).map_err(|_| bad())?,
        minor: u16::from_str_radix(b, 16).map_err(|_| bad())?,
        lcid: u32::from_str_radix(loc, 16).map_err(|_| bad())?,
        path: path.to_owned(),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Registration {
    Exact64,
    Neutral64,
    Win32Only,
    Missing,
    Unreadable,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathRelation {
    SameText,
    DifferentText,
    NotComparable,
}

#[derive(Debug)]
pub struct Entry {
    pub name: Option<String>,
    pub kind: &'static str,
    pub identity: Option<(String, u16, u16, u32)>,
    pub registration: Registration,
    pub path_relation: PathRelation,
}

#[derive(Debug)]
pub struct Report {
    pub entries: Vec<Entry>,
}

impl Report {
    /// Strict diagnostic criterion, not proof of COM binding/compilation.
    pub fn all_exact(&self) -> bool {
        !self.entries.is_empty()
            && self.entries.iter().all(|r| {
                r.kind == "registered"
                    && r.registration == Registration::Exact64
                    && r.path_relation == PathRelation::SameText
            })
    }
}

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
#[derive(Debug)]
pub(crate) enum Lookup {
    Found(String),
    Absent,
    Error,
}

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
pub(crate) fn registry_key(id: &Libid, lcid: u32, platform: &str) -> String {
    format!(
        "TypeLib\\{}\\{:x}.{:x}\\{lcid:x}\\{platform}",
        id.guid, id.major, id.minor
    )
}

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
fn relation(declared: &str, registered: &str) -> PathRelation {
    // Comparison only: no expansion, canonicalization, network access or probing.
    let safe = |s: &str| !s.is_empty() && !s.contains('%') && !s.chars().any(char::is_control);
    if !safe(declared) || !safe(registered) {
        return PathRelation::NotComparable;
    }
    if declared
        .replace('/', "\\")
        .eq_ignore_ascii_case(&registered.replace('/', "\\"))
    {
        PathRelation::SameText
    } else {
        PathRelation::DifferentText
    }
}

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
fn probe(
    id: &Libid,
    lookup: &mut impl FnMut(&str, bool) -> Lookup,
) -> (Registration, PathRelation) {
    // Query the explicit 64-bit view and win64 platform first. Do not equate
    // neutral LCID with an exact one; never auto-select a newer version.
    for (loc, status) in [
        (id.lcid, Registration::Exact64),
        (0, Registration::Neutral64),
    ] {
        if loc == 0 && status == Registration::Neutral64 && id.lcid == 0 {
            continue;
        }
        match lookup(&registry_key(id, loc, "win64"), true) {
            Lookup::Found(p) => return (status, relation(&id.path, &p)),
            Lookup::Error => return (Registration::Unreadable, PathRelation::NotComparable),
            Lookup::Absent => {}
        }
    }
    // A win32 registration in either registry view is diagnostic only.
    for loc in [id.lcid, 0] {
        for view64 in [true, false] {
            match lookup(&registry_key(id, loc, "win32"), view64) {
                Lookup::Found(_) => return (Registration::Win32Only, PathRelation::NotComparable),
                Lookup::Error => return (Registration::Unreadable, PathRelation::NotComparable),
                Lookup::Absent => {}
            }
        }
        if id.lcid == 0 {
            break;
        }
    }
    (Registration::Missing, PathRelation::NotComparable)
}

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
fn audit_records(
    references: &[ReferenceInfo],
    mut lookup: impl FnMut(&str, bool) -> Lookup,
) -> Report {
    let entries = references
        .iter()
        .map(|r| {
            // For Microsoft Forms we can inspect only the original typelib's
            // registration; the opaque REFERENCECONTROL itself is still unbound.
            let id = if r.kind == "registered" || r.is_forms_control {
                r.libid.as_deref().and_then(|s| parse_libid(s).ok())
            } else {
                None
            };
            let (registration, path_relation) = id
                .as_ref()
                .map(|id| probe(id, &mut lookup))
                .unwrap_or((Registration::Unsupported, PathRelation::NotComparable));
            Entry {
                name: r.name.clone(),
                kind: r.kind,
                identity: id.map(|v| (v.guid, v.major, v.minor, v.lcid)),
                registration,
                path_relation,
            }
        })
        .collect();
    Report { entries }
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) fn registry_lookup(key: &str, view64: bool) -> Lookup {
    use winreg::{
        RegKey,
        enums::{
            HKEY_CLASSES_ROOT, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, REG_EXPAND_SZ, REG_SZ,
        },
    };
    let root = RegKey::predef(HKEY_CLASSES_ROOT);
    let flag = if view64 {
        KEY_WOW64_64KEY
    } else {
        KEY_WOW64_32KEY
    };
    let k = match root.open_subkey_with_flags(key, KEY_READ | flag) {
        Ok(k) => k,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Lookup::Absent,
        Err(_) => return Lookup::Error,
    };
    match k.get_raw_value("") {
        // Read exact registry bytes; no expansion and never load the referenced library.
        Ok(v)
            if matches!(v.vtype, REG_SZ | REG_EXPAND_SZ)
                && v.bytes.len() <= 32768
                && v.bytes.len() % 2 == 0 =>
        {
            let units: Vec<_> = v
                .bytes
                .chunks_exact(2)
                .map(|p| u16::from_le_bytes([p[0], p[1]]))
                .collect();
            let end = units.iter().position(|&x| x == 0).unwrap_or(units.len());
            if end == 0 || units[end..].iter().any(|&x| x != 0) {
                return Lookup::Error;
            }
            match String::from_utf16(&units[..end]) {
                Ok(s) => Lookup::Found(s),
                Err(_) => Lookup::Error,
            }
        }
        Ok(_) => Lookup::Error,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Lookup::Absent,
        Err(_) => Lookup::Error,
    }
}

/// Audit a standalone or embedded project, only on Windows x64.
pub fn audit(file: &Path) -> Result<Report> {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        let office = file.extension().and_then(|s| s.to_str()).is_some_and(|s| {
            ["xlsm", "docm", "pptm"]
                .iter()
                .any(|e| e.eq_ignore_ascii_case(s))
        });
        let p = if office {
            crate::office::inspect(file)?
        } else {
            crate::inspect(file)?
        };
        if p.directory.system_kind != 3 {
            return Err(Error::format(
                "reference audit requires a Win64 VBA project",
            ));
        }
        Ok(audit_records(&p.directory.reference_info, registry_lookup))
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        let _ = file;
        Err(Error::format(
            "reference registry audit requires Windows x64",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn libid() -> Libid {
        parse_libid(r"*\G{87654321-CBA9-4FED-8321-FEDCBA987654}#A.B#409#C:\Synthetic\Example.tlb#Example#display").unwrap()
    }
    #[test]
    fn hex_identity_and_invalid_libids() {
        let id = libid();
        assert_eq!((id.major, id.minor, id.lcid), (10, 11, 1033));
        assert_eq!(
            registry_key(&id, id.lcid, "win64"),
            r"TypeLib\{87654321-CBA9-4FED-8321-FEDCBA987654}\a.b\409\win64"
        );
        for bad in [
            r"*\H{87654321-CBA9-4FED-8321-FEDCBA987654}#A.B#409#file#name",
            r"*\G{bad}#1.0#0#file#name",
            r"*\G{87654321-CBA9-4FED-8321-FEDCBA987654}#10000.0#0#file#name",
            r"*\G{87654321-CBA9-4FED-8321-FEDCBA987654}#1.0#nothex#file#name",
        ] {
            assert!(parse_libid(bad).is_err());
        }
    }
    #[test]
    fn exact_neutral_32_missing_and_error() {
        let id = libid();
        assert_eq!(
            probe(&id, &mut |_, _| Lookup::Found(
                r"c:\synthetic\example.tlb".into()
            )),
            (Registration::Exact64, PathRelation::SameText)
        );
        assert_eq!(
            probe(&id, &mut |key, _| if key.ends_with(r"\0\win64") {
                Lookup::Found("Other".into())
            } else {
                Lookup::Absent
            }),
            (Registration::Neutral64, PathRelation::DifferentText)
        );
        assert_eq!(
            probe(
                &id,
                &mut |key, view64| if !view64 && key.ends_with(r"\409\win32") {
                    Lookup::Found("Other".into())
                } else {
                    Lookup::Absent
                }
            )
            .0,
            Registration::Win32Only
        );
        assert_eq!(
            probe(&id, &mut |_, _| Lookup::Absent).0,
            Registration::Missing
        );
        assert_eq!(
            probe(&id, &mut |_, _| Lookup::Error).0,
            Registration::Unreadable
        );
        assert_eq!(
            probe(&id, &mut |_, _| Lookup::Found("%SystemRoot%".into())).1,
            PathRelation::NotComparable
        );
    }
    #[test]
    fn unsupported_reference_does_not_query_registry() {
        let r = ReferenceInfo {
            name: Some("Project".into()),
            kind: "project",
            libid: None,
            is_forms_control: false,
            start: 0,
            end: 0,
        };
        let report = audit_records(&[r], |_, _| panic!("unsupported reference must not query"));
        assert_eq!(report.entries[0].registration, Registration::Unsupported);
        assert!(!report.all_exact());
        assert!(!Report { entries: vec![] }.all_exact());
    }
}
