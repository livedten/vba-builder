//! Two-step, exact Win64 registry path migration; never binds or loads a library.
use crate::{Error, Result};
use std::path::Path;

#[derive(Debug, PartialEq, Eq)]
pub struct Summary {
    pub changes: usize,
    pub matching: usize,
    pub unresolved: usize,
}

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
mod engine {
    use super::*;
    use crate::{
        MAX_FILE, MAX_STREAM, compression, decode, dir, inspect_container, read_stream, rebuild,
        reference_audit::{Lookup, parse_libid, registry_key},
        structure::encode,
    };
    use serde::{Deserialize, Serialize};
    use sha2::{Digest, Sha256};
    use std::io::Cursor;

    #[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub(super) struct Plan {
        schema_version: u32,
        template_sha256: String,
        code_page: u16,
        matching: usize,
        unresolved: usize,
        changes: Vec<Change>,
    }
    #[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Change {
        index: usize,
        original_libid: String,
        new_path: String,
    }

    impl Plan {
        pub(super) fn summary(&self) -> Summary {
            Summary {
                changes: self.changes.len(),
                matching: self.matching,
                unresolved: self.unresolved,
            }
        }
    }

    // Only conservative drive-letter syntax; no filesystem probing. Reject
    // reserved Windows device names even when followed by an extension.
    fn safe_path(path: &str) -> bool {
        let b = path.as_bytes();
        b.len() > 3
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && b[2] == b'\\'
            && !path[3..]
                .chars()
                .any(|c| c.is_control() || "<>:|?*#%\"/".contains(c))
            && path[3..].split('\\').all(|part| {
                let base = part
                    .split('.')
                    .next()
                    .unwrap_or("")
                    .trim_end()
                    .to_ascii_uppercase();
                !part.is_empty()
                    && !part.ends_with([' ', '.'])
                    && !matches!(
                        base.as_str(),
                        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
                    )
                    && !["COM", "LPT"].iter().any(|p| {
                        base.strip_prefix(p).is_some_and(|n| {
                            matches!(
                                n,
                                "1" | "2"
                                    | "3"
                                    | "4"
                                    | "5"
                                    | "6"
                                    | "7"
                                    | "8"
                                    | "9"
                                    | "¹"
                                    | "²"
                                    | "³"
                            )
                        })
                    })
            })
    }

    // Preserve all bytes except the path and the two enclosing length fields.
    fn patch(record: &[u8], original: &str, path: &str, cp: u16) -> Result<Vec<u8>> {
        let bad = || Error::format("unsupported registered reference record");
        if !safe_path(path) {
            return Err(bad());
        }
        let mut pos = 0usize;
        let number = |p: usize| -> Option<usize> {
            Some(u32::from_le_bytes(record.get(p..p.checked_add(4)?)?.try_into().ok()?) as usize)
        };
        if record.starts_with(&[0x16, 0]) {
            for id in [0x16, 0x3e] {
                if record.get(pos..pos + 2) != Some(&[id, 0]) {
                    return Err(bad());
                }
                pos = pos
                    .checked_add(6)
                    .and_then(|n| n.checked_add(number(pos + 2)?))
                    .filter(|n| *n <= record.len())
                    .ok_or_else(bad)?;
            }
        }
        if record.get(pos..pos + 2) != Some(&[0x0d, 0]) {
            return Err(bad());
        }
        let len = number(pos + 6).ok_or_else(bad)?;
        let start = pos + 10;
        let end = start
            .checked_add(len)
            .filter(|n| *n <= record.len())
            .ok_or_else(bad)?;
        if number(pos + 2) != len.checked_add(10) || record.get(end..) != Some(&[0; 6]) {
            return Err(bad());
        }
        let raw = &record[start..end];
        if decode(raw, cp)? != original || encode(original, cp)? != raw {
            return Err(bad());
        }
        let parts: Vec<_> = original.splitn(5, '#').collect();
        if parts.len() != 5 {
            return Err(bad());
        }
        let replacement = encode(
            &format!(
                "{}#{}#{}#{}#{}",
                parts[0], parts[1], parts[2], path, parts[4]
            ),
            cp,
        )?;
        let n = u32::try_from(replacement.len()).map_err(|_| bad())?;
        let size = n.checked_add(10).ok_or_else(bad)?;
        let mut out = record[..pos + 2].to_vec();
        out.extend(size.to_le_bytes());
        out.extend(n.to_le_bytes());
        out.extend(replacement);
        out.extend(&record[end..]);
        Ok(out)
    }

    pub(super) fn prepare(
        bytes: &[u8],
        mut lookup: impl FnMut(&str, bool) -> Lookup,
    ) -> Result<Plan> {
        let mut c = cfb::CompoundFile::open(Cursor::new(bytes))?;
        let p = inspect_container(&mut c)?;
        let d = &p.directory;
        if d.system_kind != 3 {
            return Err(Error::format(
                "reference repair requires a Win64 VBA project",
            ));
        }
        let data = compression::decompress(
            &read_stream(&mut c, &p.storage.join("dir"))?,
            MAX_STREAM as usize,
        )?;
        let mut plan = Plan {
            schema_version: 1,
            template_sha256: format!("{:x}", Sha256::digest(bytes)),
            code_page: d.codepage,
            matching: 0,
            unresolved: 0,
            changes: vec![],
        };
        for (index, r) in d.reference_info.iter().enumerate() {
            let Some(original) = r.libid.as_deref().filter(|_| r.kind == "registered") else {
                plan.unresolved += 1;
                continue;
            };
            let Ok(id) = parse_libid(original) else {
                plan.unresolved += 1;
                continue;
            };
            let Lookup::Found(path) = lookup(&registry_key(&id, id.lcid, "win64"), true) else {
                plan.unresolved += 1;
                continue;
            };
            if !safe_path(&path)
                || patch(&data[r.start..r.end], original, &path, d.codepage).is_err()
            {
                plan.unresolved += 1;
                continue;
            }
            if id.path.eq_ignore_ascii_case(&path) {
                plan.matching += 1;
                continue;
            }
            plan.changes.push(Change {
                index,
                original_libid: original.to_owned(),
                new_path: path,
            });
        }
        Ok(plan)
    }

    pub(super) fn apply_checked(
        bytes: Vec<u8>,
        plan: &Plan,
        lookup: impl FnMut(&str, bool) -> Lookup,
    ) -> Result<Vec<u8>> {
        if &prepare(&bytes, lookup)? != plan {
            return Err(Error::format(
                "plan differs from current template or exact registry data; regenerate and review",
            ));
        }
        if plan.changes.is_empty() {
            return Err(Error::format("plan contains no path changes"));
        }
        let (base, _) = rebuild::serialize_bytes(bytes, |_| Ok(Default::default()))?;
        let mut c = cfb::CompoundFile::open(Cursor::new(base.clone()))?;
        let before = inspect_container(&mut c)?;
        let path = before.storage.join("dir");
        let mut data = compression::decompress(&read_stream(&mut c, &path)?, MAX_STREAM as usize)?;
        for change in plan.changes.iter().rev() {
            let r = &before.directory.reference_info[change.index];
            let replaced = patch(
                &data[r.start..r.end],
                &change.original_libid,
                &change.new_path,
                plan.code_page,
            )?;
            data.splice(r.start..r.end, replaced);
            if data.len() as u64 > MAX_STREAM {
                return Err(Error::format("directory exceeds stream limit"));
            }
        }
        let after = dir::parse(&data)?;
        if after.references != before.directory.references
            || after.has_forms_reference != before.directory.has_forms_reference
        {
            return Err(Error::format("reference metadata verification failed"));
        }
        rebuild::rewrite_stream(&mut c, &path, &compression::compress(&data)?)?;
        c.flush()?;
        let result = c.into_inner().into_inner();
        if result.len() as u64 > MAX_FILE {
            return Err(Error::format("output exceeds limit"));
        }
        let mut check = cfb::CompoundFile::open(Cursor::new(&result))?;
        let verified = inspect_container(&mut check)?;
        if verified.sources.len() != before.sources.len()
            || verified
                .sources
                .iter()
                .zip(&before.sources)
                .any(|(a, b)| a.name != b.name || a.kind != b.kind || a.text != b.text)
            || compression::decompress(&read_stream(&mut check, &path)?, MAX_STREAM as usize)?
                != data
        {
            return Err(Error::format("path repair read-back failed"));
        }
        let mut old = cfb::CompoundFile::open(Cursor::new(base))?;
        let paths = rebuild::stream_paths(&old);
        if paths != rebuild::stream_paths(&check) {
            return Err(Error::format("stream inventory changed"));
        }
        for p in paths.iter().filter(|p| **p != path) {
            if read_stream(&mut old, p)? != read_stream(&mut check, p)? {
                return Err(Error::format("unrelated stream changed"));
            }
        }
        Ok(result)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn path_safety() {
            assert!(safe_path(r"C:\Program Files\Example.tlb"));
            for bad in [
                r"\\server\share\x",
                r"C:\..\x",
                r"C:\x:ads",
                r"C:\%SystemRoot%\x",
                r"C:\NUL.dll",
                r"C:\COM¹.tlb",
                r"C:\x#y",
                r"C:\x.\a",
                r"C:\x\\a",
                r"C:x",
                r"C:\",
                r"C:\x/y",
            ] {
                assert!(!safe_path(bad), "{bad}");
            }
        }
        #[test]
        fn plan_apply_roundtrip_and_stale_plan() {
            let root =
                std::env::temp_dir().join(format!("vba-reference-repair-{}", std::process::id()));
            std::fs::create_dir(&root).unwrap();
            struct Cleanup(std::path::PathBuf);
            impl Drop for Cleanup {
                fn drop(&mut self) {
                    let _ = std::fs::remove_dir_all(&self.0);
                }
            }
            let _clean = Cleanup(root.clone());
            std::fs::create_dir(root.join("modules")).unwrap();
            std::fs::write(
                root.join("modules/Main.bas"),
                "Attribute VB_Name = \"Main\"\nOption Explicit\n",
            )
            .unwrap();
            let manifest = root.join("create.toml");
            std::fs::write(
                &manifest,
                r#"
schema_version = 1
name = "RepairProbe"
project_id = "12345678-9abc-4def-8123-456789abcdef"
code_page = 1251
[[modules]]
name = "Main"
kind = "standard"
[[references]]
name = "ExampleLibrary"
guid = "87654321-cba9-4fed-8321-fedcba987654"
major = 10
minor = 11
lcid = 1033
path = 'C:\Synthetic\Example.tlb'
description = "Example"
[[references]]
name = "OtherLibrary"
guid = "87654321-cba9-4fed-8321-fedcba987655"
major = 1
minor = 0
lcid = 0
path = 'C:\Synthetic\Other.tlb'
description = "Other"
"#,
            )
            .unwrap();
            let input = root.join("input.bin");
            crate::create::build(&manifest, &input).unwrap();
            let bytes = std::fs::read(input).unwrap();
            let lookup = |key: &str, view: bool| {
                assert!(view && key.ends_with("\\win64"));
                if key.ends_with(r"\a.b\409\win64") {
                    Lookup::Found(r"D:\New\Example.tlb".into())
                } else {
                    Lookup::Absent
                }
            };
            let plan = prepare(&bytes, lookup).unwrap();
            assert_eq!(
                plan.summary(),
                Summary {
                    changes: 1,
                    matching: 0,
                    unresolved: 1
                }
            );
            assert!(apply_checked(bytes.clone(), &plan, |_, _| Lookup::Absent).is_err());
            let mut tampered: Plan = toml::from_str(&toml::to_string(&plan).unwrap()).unwrap();
            tampered.changes[0].new_path = r"D:\Other\Example.tlb".into();
            assert!(apply_checked(bytes.clone(), &tampered, lookup).is_err());
            let out = apply_checked(bytes.clone(), &plan, lookup).unwrap();
            let mut c = cfb::CompoundFile::open(Cursor::new(out)).unwrap();
            let p = inspect_container(&mut c).unwrap();
            assert!(
                p.directory.reference_info[0]
                    .libid
                    .as_ref()
                    .unwrap()
                    .ends_with(r"#D:\New\Example.tlb#Example")
            );
            assert!(
                p.directory.reference_info[1]
                    .libid
                    .as_ref()
                    .unwrap()
                    .ends_with(r"#C:\Synthetic\Other.tlb#Other")
            );
            assert_eq!(p.sources.len(), 1);
        }
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn standalone(file: &Path) -> Result<()> {
    if !file
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["swp", "bin"].iter().any(|x| e.eq_ignore_ascii_case(x)))
    {
        return Err(Error::format(
            "reference path repair supports standalone .swp or .bin only",
        ));
    }
    Ok(())
}

pub fn plan(file: &Path, output: &Path) -> Result<Summary> {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        standalone(file)?;
        let plan = engine::prepare(
            &crate::rebuild::load(file, crate::MAX_FILE)?,
            crate::reference_audit::registry_lookup,
        )?;
        let serialized = toml::to_string_pretty(&plan)
            .map_err(|_| Error::format("cannot serialize reference plan"))?;
        if serialized.len() > 16 * 1024 * 1024 {
            return Err(Error::format("reference plan exceeds limit"));
        }
        crate::rebuild::write_output(output, serialized.as_bytes())?;
        Ok(plan.summary())
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        let _ = (file, output);
        Err(Error::format("reference path repair requires Windows x64"))
    }
}

pub fn apply(file: &Path, plan_file: &Path, output: &Path) -> Result<Summary> {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        standalone(file)?;
        standalone(output)?;
        if !file
            .extension()
            .unwrap()
            .to_string_lossy()
            .eq_ignore_ascii_case(&output.extension().unwrap().to_string_lossy())
        {
            return Err(Error::format("output must use the same project extension"));
        }
        let raw = crate::rebuild::load(plan_file, 16 * 1024 * 1024)?;
        let text =
            std::str::from_utf8(&raw).map_err(|_| Error::format("reference plan must be UTF-8"))?;
        let plan: engine::Plan =
            toml::from_str(text).map_err(|_| Error::format("invalid reference plan TOML"))?;
        let result = engine::apply_checked(
            crate::rebuild::load(file, crate::MAX_FILE)?,
            &plan,
            crate::reference_audit::registry_lookup,
        )?;
        crate::rebuild::write_output(output, &result)?;
        Ok(plan.summary())
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        let _ = (file, plan_file, output);
        Err(Error::format("reference path repair requires Windows x64"))
    }
}
