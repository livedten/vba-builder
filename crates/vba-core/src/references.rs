//! Explicit editing of registered type-library records. Control/project records
//! remain opaque, and no library installation or reference resolution is done.
use crate::{
    Error, MAX_STREAM, Result, compression,
    create::{Reference, guid, registered_reference},
    dir, inspect_container, read_stream, rebuild,
};
use std::{
    io::Cursor,
    path::{Path, PathBuf},
};

enum Edit<'a> {
    Add(&'a Reference),
    Remove(&'a str),
    Copy(&'a Path),
}

/// File inputs for the workspace use the same validated reference-edit pipeline as CLI.
pub enum WorkspaceReferenceEdit {
    Add(PathBuf),
    Remove(String),
    Copy(PathBuf),
}

fn run_bytes(original: Vec<u8>, edit: Edit<'_>) -> Result<(Vec<u8>, usize)> {
    let (base, _) = rebuild::serialize_bytes(original, |_| Ok(Default::default()))?;
    let mut c = cfb::CompoundFile::open(Cursor::new(base.clone()))?;
    let old = inspect_container(&mut c)?;
    let path = old.storage.join("dir");
    let mut data = compression::decompress(&read_stream(&mut c, &path)?, MAX_STREAM as usize)?;
    let count = old.directory.references;
    let refs = &old.directory.reference_info;
    let mut expected_forms = old.directory.has_forms_reference;
    let new_count = match edit {
        Edit::Add(r) => {
            if count >= 4096 {
                return Err(Error::format("too many references"));
            }
            let id = guid(&r.guid)?;
            // Be conservative: reject adding the same typelib GUID even with a
            // different version or path, including a control's original LIBID.
            if refs.iter().any(|e| {
                e.name
                    .as_ref()
                    .is_some_and(|n| n.eq_ignore_ascii_case(&r.name))
                    || e.libid
                        .as_ref()
                        .is_some_and(|s| s.to_ascii_uppercase().contains(&id))
            }) {
                return Err(Error::format(
                    "reference name or library GUID already exists",
                ));
            }
            let record = registered_reference(r, old.directory.codepage)?;
            data.splice(
                old.directory.references_end..old.directory.references_end,
                record,
            );
            count + 1
        }
        Edit::Copy(donor) => {
            if count != 0 {
                return Err(Error::format(
                    "reference copy requires a target without existing references",
                ));
            }
            let bytes = rebuild::load(donor, crate::MAX_FILE)?;
            let mut donor = cfb::CompoundFile::open(Cursor::new(bytes))?;
            let p = inspect_container(&mut donor)?;
            if p.directory.codepage != old.directory.codepage
                || p.directory.system_kind != old.directory.system_kind
            {
                return Err(Error::format("donor code page or platform differs"));
            }
            if p.directory.references == 0
                || p.directory
                    .reference_info
                    .iter()
                    .any(|r| r.kind != "registered" && !r.is_forms_control)
                || p.directory
                    .reference_info
                    .iter()
                    .filter(|r| r.is_forms_control)
                    .count()
                    > 1
            {
                return Err(Error::format(
                    "donor must contain only registered type libraries and at most one Microsoft Forms control reference",
                ));
            }
            let donor_dir = compression::decompress(
                &read_stream(&mut donor, &p.storage.join("dir"))?,
                MAX_STREAM as usize,
            )?;
            let block = &donor_dir[p.directory.references_start..p.directory.references_end];
            data.splice(
                old.directory.references_end..old.directory.references_end,
                block.iter().copied(),
            );
            expected_forms = p.directory.has_forms_reference;
            p.directory.references
        }
        Edit::Remove(name) => {
            let hits: Vec<_> = refs
                .iter()
                .filter(|r| {
                    r.name
                        .as_ref()
                        .is_some_and(|n| n.eq_ignore_ascii_case(name))
                })
                .collect();
            if hits.len() != 1 || hits[0].kind != "registered" {
                return Err(Error::format(
                    "expected a unique named registered reference; control/project references cannot be removed",
                ));
            }
            // Common built-in host/runtime libraries are not safe removal targets.
            if [
                "VBA",
                "stdole",
                "Office",
                "Excel",
                "Word",
                "PowerPoint",
                "SldWorks",
                "SWConst",
                "VBIDE",
                "MSForms",
            ]
            .iter()
            .any(|n| n.eq_ignore_ascii_case(name))
            {
                return Err(Error::format("built-in or host reference removal refused"));
            }
            data.drain(hits[0].start..hits[0].end);
            count - 1
        }
    };
    let parsed = dir::parse(&data)?;
    if parsed.references != new_count || parsed.has_forms_reference != expected_forms {
        return Err(Error::format("reference metadata verification failed"));
    }
    rebuild::rewrite_stream(&mut c, &path, &compression::compress(&data)?)?;
    c.flush()?;
    let bytes = c.into_inner().into_inner();
    if bytes.len() as u64 > crate::MAX_FILE {
        return Err(Error::format("output exceeds limit"));
    }
    let mut verified = cfb::CompoundFile::open(Cursor::new(&bytes))?;
    let after = inspect_container(&mut verified)?;
    if after.directory.references != new_count
        || after.sources.len() != old.sources.len()
        || after
            .sources
            .iter()
            .zip(&old.sources)
            .any(|(a, b)| a.name != b.name || a.kind != b.kind || a.text != b.text)
        || compression::decompress(&read_stream(&mut verified, &path)?, MAX_STREAM as usize)?
            != data
    {
        return Err(Error::format("reference edit read-back failed"));
    }
    let mut before = cfb::CompoundFile::open(Cursor::new(base))?;
    let paths = rebuild::stream_paths(&before);
    if paths != rebuild::stream_paths(&verified) {
        return Err(Error::format("reference edit changed stream inventory"));
    }
    for p in paths.iter().filter(|p| **p != path) {
        if read_stream(&mut before, p)? != read_stream(&mut verified, p)? {
            return Err(Error::format("reference edit changed an unrelated stream"));
        }
    }
    Ok((bytes, new_count))
}

fn run(template: &Path, output: &Path, edit: Edit<'_>) -> Result<usize> {
    let (bytes, count) = run_bytes(rebuild::load(template, crate::MAX_FILE)?, edit)?;
    rebuild::write_output(output, &bytes)?;
    Ok(count)
}

/// TOML fields match a single [[references]] entry in a create manifest.
fn load_spec(spec: &Path) -> Result<Reference> {
    let data = rebuild::load(spec, 1024 * 1024)?;
    let text =
        std::str::from_utf8(&data).map_err(|_| Error::format("reference TOML must be UTF-8"))?;
    toml::from_str(text).map_err(|e| Error::format(format!("invalid reference TOML: {e}")))
}

pub(crate) fn stage(original: Vec<u8>, edit: &WorkspaceReferenceEdit) -> Result<Vec<u8>> {
    let (bytes, _) = match edit {
        WorkspaceReferenceEdit::Add(spec) => run_bytes(original, Edit::Add(&load_spec(spec)?)),
        WorkspaceReferenceEdit::Remove(name) => run_bytes(original, Edit::Remove(name)),
        WorkspaceReferenceEdit::Copy(donor) => run_bytes(original, Edit::Copy(donor)),
    }?;
    Ok(bytes)
}

pub fn add(template: &Path, spec: &Path, output: &Path) -> Result<usize> {
    run(template, output, Edit::Add(&load_spec(spec)?))
}

pub fn remove(template: &Path, name: &str, output: &Path) -> Result<usize> {
    run(template, output, Edit::Remove(name))
}

/// Copy only the compatible donor's reference record block into a new empty-reference target.
/// This preserves opaque Microsoft Forms control reference metadata but does not bind it.
pub fn copy(template: &Path, donor: &Path, output: &Path) -> Result<usize> {
    run(template, output, Edit::Copy(donor))
}
