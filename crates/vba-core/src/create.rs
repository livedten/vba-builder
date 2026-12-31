//! Create a host-neutral MS-OVBA CFB project, not a host-specific wrapper.
use crate::{
    Error, Kind, MAX_FILE, MAX_PROJECT, MAX_STREAM, Result, classfile, compression,
    inspect_container, read_stream, rebuild,
    structure::{add_text, checked_name, encode, module_record, name_map, record, unicode},
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Cursor, Write},
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema_version: u32,
    name: String,
    project_id: String,
    code_page: u16,
    modules: Vec<ModuleSpec>,
    #[serde(default)]
    references: Vec<Reference>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModuleSpec {
    name: String,
    kind: ModuleKind,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum ModuleKind {
    Standard,
    Class,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reference {
    pub(crate) name: String,
    pub(crate) guid: String,
    pub(crate) major: u16,
    pub(crate) minor: u16,
    pub(crate) lcid: u32,
    pub(crate) path: String,
    pub(crate) description: String,
}

#[derive(Debug)]
pub struct Report {
    pub modules: usize,
    pub references: usize,
    pub bytes: usize,
}

pub(crate) fn guid(value: &str) -> Result<String> {
    if value.len() != 36
        || !value.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
        || !value.bytes().any(|b| b != b'-' && b != b'0')
    {
        return Err(Error::format(
            "expected a non-nil canonical GUID without braces",
        ));
    }
    Ok(format!("{{{}}}", value.to_ascii_uppercase()))
}

fn portable_name(name: &str) -> Result<()> {
    checked_name(name)?;
    let upper = name.to_ascii_uppercase();
    if matches!(upper.as_str(), "CON" | "NUL" | "PRN" | "AUX")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && matches!(upper.as_bytes()[3], b'1'..=b'9'))
    {
        return Err(Error::format("reserved Windows filename"));
    }
    Ok(())
}

fn file(path: &Path) -> Result<()> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(Error::format(
            "expected a regular source file, not a symlink",
        ));
    }
    Ok(())
}

// MS-OVBA 2.4.3: Data Encryption for newly created, unlocked projects.
// No password is generated; this is format metadata, not security encryption.
fn protection(id: &str, data: &[u8], seed: u8) -> String {
    let key = id.bytes().fold(0u8, u8::wrapping_add);
    let mut previous = seed ^ 2;
    let mut last = seed ^ key;
    let mut last_plain = key;
    let mut result = vec![seed, previous, last];
    let ignored = [0; 3];
    for plain in ignored[..usize::from((seed & 6) / 2)]
        .iter()
        .copied()
        .chain((data.len() as u32).to_le_bytes())
        .chain(data.iter().copied())
    {
        let encrypted = plain ^ previous.wrapping_add(last_plain);
        result.push(encrypted);
        previous = last;
        last = encrypted;
        last_plain = plain;
    }
    result.iter().map(|b| format!("{b:02X}")).collect()
}

pub(crate) fn registered_reference(r: &Reference, cp: u16) -> Result<Vec<u8>> {
    portable_name(&r.name)?;
    let id = guid(&r.guid)?;
    let mut out = Vec::new();
    if r.path.is_empty()
        || r.description.is_empty()
        || [&r.path, &r.description]
            .iter()
            .any(|s| s.chars().any(|c| c == '#' || c.is_control()))
        || encode(&r.description, cp)?.len() > 255
    {
        return Err(Error::format(
            "invalid registered reference path or description",
        ));
    }
    let libid = encode(
        &format!(
            "*\\G{id}#{:X}.{:X}#{:X}#{}#{}",
            r.major, r.minor, r.lcid, r.path, r.description
        ),
        cp,
    )?;
    record(&mut out, 0x16, r.name.as_bytes());
    record(&mut out, 0x3e, &unicode(&r.name));
    let mut payload = (libid.len() as u32).to_le_bytes().to_vec();
    payload.extend(libid);
    payload.extend([0; 6]);
    record(&mut out, 0x0d, &payload);
    Ok(out)
}

fn directory(m: &Manifest, names: &[(String, Kind)]) -> Result<Vec<u8>> {
    let mut d = Vec::new();
    record(&mut d, 1, &3u32.to_le_bytes()); // PROJECTSYSKIND: Win64
    for id in [2, 0x14] {
        record(&mut d, id, &0x409u32.to_le_bytes());
    }
    record(&mut d, 3, &m.code_page.to_le_bytes());
    record(&mut d, 4, m.name.as_bytes());
    for id in [5, 0x40, 6, 0x3d] {
        record(&mut d, id, &[]);
    }
    for id in [7, 8] {
        record(&mut d, id, &0u32.to_le_bytes());
    }
    d.extend(9u16.to_le_bytes());
    d.extend(4u32.to_le_bytes());
    d.extend(1u32.to_le_bytes());
    d.extend(0u16.to_le_bytes());
    for id in [0x0c, 0x3c] {
        record(&mut d, id, &[]);
    }
    let mut ref_names = BTreeSet::new();
    let mut ref_ids = BTreeSet::new();
    for r in &m.references {
        portable_name(&r.name)?;
        let id = guid(&r.guid)?;
        if !ref_names.insert(r.name.to_ascii_lowercase())
            || !ref_ids.insert((id.clone(), r.major, r.minor, r.lcid))
        {
            return Err(Error::format(
                "duplicate reference name or type library identity",
            ));
        }
        d.extend(registered_reference(r, m.code_page)?);
    }
    record(&mut d, 0x0f, &(names.len() as u16).to_le_bytes());
    record(&mut d, 0x13, &0xffffu16.to_le_bytes());
    for (name, kind) in names {
        module_record(&mut d, name, *kind);
    }
    record(&mut d, 0x10, &[]);
    Ok(d)
}

fn project_text(m: &Manifest, id: &str, names: &[(String, Kind)]) -> String {
    let mut p = format!("ID=\"{id}\"\r\n");
    for (name, kind) in names {
        let label = if *kind == Kind::Standard {
            "Module"
        } else {
            "Class"
        };
        p.push_str(&format!("{label}={name}\r\n"));
    }
    p.push_str(&format!("Name=\"{}\"\r\nHelpContextID=\"0\"\r\nVersionCompatible32=\"393222000\"\r\nCMG=\"{}\"\r\nDPB=\"{}\"\r\nGC=\"{}\"\r\n\r\n[Host Extender Info]\r\n", m.name,
        protection(id, &[0; 4], 0), protection(id, &[0], 0x12), protection(id, &[0xff], 0x24)));
    p
}

/// Create a raw .bin file from UTF-8 BAS/CLS sources and an explicit manifest.
/// No compile, reference binding, or host acceptance is implied.
pub fn build(manifest: &Path, output: &Path) -> Result<Report> {
    build_format(manifest, output, false)
}

/// Experimentally create the observed SOLIDWORKS APC envelope, without any template.
/// The wrapper is empirical, not a proof of native host compatibility.
pub fn build_swp(manifest: &Path, output: &Path) -> Result<Report> {
    build_format(manifest, output, true)
}

fn build_format(manifest: &Path, output: &Path, swp: bool) -> Result<Report> {
    let extension = if swp { "swp" } else { "bin" };
    if !output
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case(extension))
    {
        return Err(Error::format(format!(
            "new output must have .{extension} extension"
        )));
    }
    let (bytes, report) = serialize(manifest, swp)?;
    rebuild::write_output(output, &bytes)?;
    Ok(report)
}

/// Generate and verify a new container in memory, without writing any output.
pub(crate) fn serialize(manifest: &Path, swp: bool) -> Result<(Vec<u8>, Report)> {
    file(manifest)?;
    let m: Manifest = toml::from_str(
        &String::from_utf8(rebuild::load(manifest, 1024 * 1024)?)
            .map_err(|_| Error::format("manifest must be UTF-8"))?,
    )
    .map_err(|e| Error::format(format!("invalid creation manifest: {e}")))?;
    let folder = manifest.parent().unwrap_or(Path::new(".")).join("modules");
    if !fs::symlink_metadata(&folder)?.is_dir() {
        return Err(Error::format(
            "modules must be a regular directory, not a symlink",
        ));
    }
    let cp = m.code_page;
    serialize_with(m, swp, |spec, kind| {
        let ext = if kind == Kind::Standard { "bas" } else { "cls" };
        let path = folder.join(format!("{}.{ext}", spec.name));
        file(&path)?;
        if kind == Kind::Standard {
            add_text(&spec.name, &path)
        } else {
            classfile::read(&path, cp, false, &spec.name)
        }
    })
}

/// Generate one standard module without touching the filesystem.
pub(crate) fn blank_bytes(
    name: &str,
    project_id: &str,
    code_page: u16,
    swp: bool,
) -> Result<Vec<u8>> {
    let first = if name.eq_ignore_ascii_case("Main") {
        "Module1"
    } else {
        "Main"
    };
    let m = Manifest {
        schema_version: 1,
        name: name.into(),
        project_id: project_id.into(),
        code_page,
        modules: vec![ModuleSpec {
            name: first.into(),
            kind: ModuleKind::Standard,
        }],
        references: Vec::new(),
    };
    serialize_with(m, swp, |spec, _| {
        Ok(format!(
            "Attribute VB_Name = \"{}\"\r\nOption Explicit\r\n",
            spec.name
        ))
    })
    .map(|(bytes, _)| bytes)
}

fn serialize_with(
    m: Manifest,
    swp: bool,
    load: impl Fn(&ModuleSpec, Kind) -> Result<String>,
) -> Result<(Vec<u8>, Report)> {
    let parent = Path::new(if swp { "/apc/The VBA Project" } else { "/" });
    let storage = parent.join("VBA");
    if m.schema_version != 1
        || m.modules.is_empty()
        || m.modules.len() > 4096
        || m.references.len() > 4096
    {
        return Err(Error::format(
            "unsupported schema or module/reference count",
        ));
    }
    portable_name(&m.name)?;
    crate::encoding(m.code_page)?;
    let id = guid(&m.project_id)?;
    let mut seen = BTreeSet::from([m.name.to_ascii_lowercase()]);
    let mut names = Vec::new();
    let mut texts = Vec::new();
    let mut streams = BTreeMap::<PathBuf, Vec<u8>>::new();
    let mut total = 0usize;
    for spec in &m.modules {
        portable_name(&spec.name)?;
        if !seen.insert(spec.name.to_ascii_lowercase()) {
            return Err(Error::format("duplicate module or project name"));
        }
        let kind = match spec.kind {
            ModuleKind::Standard => Kind::Standard,
            ModuleKind::Class => Kind::Class,
        };
        let text = load(spec, kind)?;
        if kind == Kind::Class {
            classfile::validate_new_class(&text, &spec.name)?;
        }
        if text.contains('\0') {
            return Err(Error::format("NUL in source"));
        }
        let encoded = encode(&text, m.code_page)?;
        total += encoded.len();
        if total > MAX_PROJECT {
            return Err(Error::format("project source size limit exceeded"));
        }
        streams.insert(storage.join(&spec.name), compression::compress(&encoded)?);
        names.push((spec.name.clone(), kind));
        texts.push(text);
    }
    streams.insert(
        storage.join("dir"),
        compression::compress(&directory(&m, &names)?)?,
    );
    streams.insert(
        storage.join("_VBA_PROJECT"),
        vec![0xcc, 0x61, 0xff, 0xff, 0, 1, 0],
    );
    streams.insert(
        parent.join("PROJECT"),
        encode(&project_text(&m, &id, &names), m.code_page)?,
    );
    let map_names: Vec<_> = names.iter().map(|(name, _)| name.clone()).collect();
    streams.insert(parent.join("PROJECTwm"), name_map(&map_names, m.code_page)?);
    if swp {
        streams.insert(
            parent.join("VBA Project Signature"),
            vec![0xcd, 1, 4, 0, 0, 0, 0, 0, 0, 0],
        );
    }
    if streams.values().any(|v| v.len() as u64 > MAX_STREAM) {
        return Err(Error::format("generated stream exceeds limit"));
    }
    let mut c = cfb::CompoundFile::create_with_version(cfb::Version::V3, Cursor::new(Vec::new()))?;
    c.create_storage_all(&storage)?;
    for (path, data) in &streams {
        c.create_stream(path)?.write_all(data)?;
    }
    c.flush()?;
    let bytes = c.into_inner().into_inner();
    if bytes.len() as u64 > MAX_FILE {
        return Err(Error::format("generated container exceeds limit"));
    }
    let mut c = cfb::CompoundFile::open(Cursor::new(&bytes))?;
    let p = inspect_container(&mut c)?;
    if p.storage != storage
        || p.directory.name != m.name
        || p.directory.codepage != m.code_page
        || p.directory.system_kind != 3
        || p.directory.references != m.references.len()
        || p.sources.len() != names.len()
        || p.directory.modules.iter().any(|module| module.offset != 0)
        || p.sources
            .iter()
            .zip(names.iter().zip(&texts))
            .any(|(s, ((name, kind), text))| &s.name != name || s.kind != *kind || &s.text != text)
        || rebuild::stream_paths(&c) != streams.keys().cloned().collect()
    {
        return Err(Error::format("generated project failed metadata read-back"));
    }
    for (path, data) in &streams {
        if &read_stream(&mut c, path)? != data {
            return Err(Error::format("generated stream failed read-back"));
        }
    }
    let report = Report {
        modules: names.len(),
        references: m.references.len(),
        bytes: bytes.len(),
    };
    Ok((bytes, report))
}
