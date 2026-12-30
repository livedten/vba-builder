//! Manifest-driven source tree. Exact template identity prevents accidental host-resource mixing.
use crate::{
    Error, Kind, MAX_FILE, MAX_PROJECT, MAX_STREAM, Project, Result, classfile, forms,
    inspect_container, rebuild, vbeform,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Cursor,
    path::Path,
};

const MANIFEST: &str = "vba-project.toml";

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Component {
    pub name: String,
    pub kind: String,
    pub path: String,
    pub format: String,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema_version: u32,
    pub project_name: String,
    pub code_page: u16,
    pub source_encoding: String,
    pub template_sha256: String,
    pub components: Vec<Component>,
}

fn fingerprint(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn portable(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 120
        && name.chars().all(|c| c.is_alphanumeric() || c == '_')
        && ![
            "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
            "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
        ]
        .iter()
        .any(|r| r.eq_ignore_ascii_case(name))
}

fn create_manifest(p: &Project, hash: String, full: bool) -> Result<Manifest> {
    let mut paths = BTreeSet::new();
    let components = p
        .sources
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let (dir, ext, format) = match s.kind {
                Kind::Standard => ("modules", "bas", "vba-source"),
                Kind::Class => ("classes", "cls", "vbe-class"),
                Kind::Form if full => ("forms", "frm", "vbe-form-pair-native"),
                Kind::Form => ("forms", "frm.txt", "source-only"),
                Kind::Document => ("documents", "document.txt", "source-only"),
                Kind::Other => ("other", "vba.txt", "source-only"),
            };
            if full && s.kind == Kind::Form && !vbeform::identifier(&s.name) {
                return Err(Error::format(
                    "UserForm name cannot be represented in a native pair",
                ));
            }
            let mut path = if (full && s.kind == Kind::Form) || portable(&s.name) {
                format!("{dir}/{}.{ext}", s.name)
            } else {
                format!("{dir}/component_{:04}.{ext}", i + 1)
            };
            if !paths.insert(path.to_lowercase()) {
                if full && s.kind == Kind::Form {
                    return Err(Error::format("native UserForm filenames collide"));
                }
                path = format!("{dir}/component_{:04}.{ext}", i + 1);
                // Module names may themselves match generated fallback names.
                while !paths.insert(path.to_lowercase()) {
                    path = path.replacen('/', "/_", 1);
                }
            }
            Ok(Component {
                name: s.name.clone(),
                kind: s.kind.to_string(),
                path,
                format: format.to_owned(),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Manifest {
        schema_version: if full { 2 } else { 1 },
        project_name: p.directory.name.clone(),
        code_page: p.directory.codepage,
        source_encoding: if full {
            "UTF-8; FRM uses code_page"
        } else {
            "UTF-8"
        }
        .to_owned(),
        template_sha256: hash,
        components,
    })
}

fn regular(path: &Path) -> Result<()> {
    if !fs::symlink_metadata(path)?.file_type().is_file() {
        return Err(Error::format(
            "manifest source must be a regular file, not a symlink",
        ));
    }
    Ok(())
}
fn directory(path: &Path) -> Result<()> {
    if !fs::symlink_metadata(path)?.file_type().is_dir() {
        return Err(Error::format("manifest directory must not be a symlink"));
    }
    Ok(())
}

pub fn export_project(template: &Path, out: &Path) -> Result<Manifest> {
    export(template, out, false)
}

/// Export native-style FRM/FRX pairs alongside ordinary UTF-8 modules.
pub fn export_project_full(template: &Path, out: &Path) -> Result<Manifest> {
    export(template, out, true)
}

fn export(template: &Path, out: &Path, full: bool) -> Result<Manifest> {
    let bytes = rebuild::load(template, MAX_FILE)?;
    let hash = fingerprint(&bytes);
    let mut c = cfb::CompoundFile::open(Cursor::new(bytes))?;
    let p = inspect_container(&mut c)?;
    let manifest = create_manifest(&p, hash, full)?;
    let mut sources = Vec::new();
    let mut total = 0u64;
    for (s, m) in p.sources.iter().zip(&manifest.components) {
        if full && s.kind == Kind::Form {
            let snapshot = forms::snapshot_container(&mut c, &s.name)?;
            let (frm, frx) = vbeform::render_pair(&snapshot)?;
            total += (frm.len() + frx.len()) as u64;
            sources.push((m.path.clone(), frm));
            sources.push((format!("forms/{}.frx", s.name), frx));
        } else {
            let text = if s.kind == Kind::Class {
                classfile::render(s)?
            } else {
                s.text.clone()
            };
            total += text.len() as u64;
            sources.push((m.path.clone(), text.into_bytes()));
        }
        if total > MAX_FILE + MAX_PROJECT as u64 * 4 {
            return Err(Error::format("exported project size limit exceeded"));
        }
    }
    let config = toml::to_string_pretty(&manifest)
        .map_err(|e| Error::format(format!("manifest serialization failed: {e}")))?;
    fs::create_dir(out)?;
    for (file, text) in sources {
        let path = out.join(file);
        let parent = path
            .parent()
            .ok_or_else(|| Error::format("manifest path has no parent"))?;
        fs::create_dir_all(parent)?;
        rebuild::write_output(&path, &text)?;
    }
    rebuild::write_output(&out.join(MANIFEST), config.as_bytes())?;
    Ok(manifest)
}

pub fn build_project(template: &Path, folder: &Path, output: &Path) -> Result<rebuild::Report> {
    directory(folder)?;
    let config = folder.join(MANIFEST);
    regular(&config)?;
    let config = rebuild::load(&config, 4 * 1024 * 1024)?;
    let config =
        std::str::from_utf8(&config).map_err(|_| Error::format("manifest must be UTF-8"))?;
    let manifest: Manifest = toml::from_str(config)
        .map_err(|e| Error::format(format!("invalid project manifest: {e}")))?;
    let original = rebuild::load(template, MAX_FILE)?;
    let hash = fingerprint(&original);
    if manifest.template_sha256 != hash {
        return Err(Error::format(
            "template SHA-256 differs; use the original template or export a new project",
        ));
    }
    let full = match manifest.schema_version {
        1 => false,
        2 => true,
        _ => return Err(Error::format("unsupported project manifest schema")),
    };
    let mut source = cfb::CompoundFile::open(Cursor::new(original.as_slice()))?;
    let p = inspect_container(&mut source)?;
    let expected = create_manifest(&p, hash, full)?;
    if manifest != expected {
        return Err(Error::format(
            "manifest differs from template module set or canonical paths; use structural commands and re-export",
        ));
    }
    let mut replacements = BTreeMap::new();
    let mut edits = vbeform::ResourceEdits::new();
    let mut resource_total = 0u64;
    let mut total = 0usize;
    let mut expected_dirs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (i, (m, s)) in manifest.components.iter().zip(&p.sources).enumerate() {
        let (dir, file) = m
            .path
            .split_once('/')
            .ok_or_else(|| Error::format("invalid canonical path"))?;
        expected_dirs
            .entry(dir.to_owned())
            .or_default()
            .insert(file.to_owned());
        directory(&folder.join(dir))?;
        let path = folder.join(&m.path);
        regular(&path)?;
        let text = if full && s.kind == Kind::Form {
            let frx = path.with_extension("frx");
            regular(&frx)?;
            expected_dirs
                .entry(dir.to_owned())
                .or_default()
                .insert(format!("{}.frx", s.name));
            let (code, changes) = vbeform::prepare_replacement(&mut source, &p, i, &path, &frx)?;
            for (p, bytes) in changes {
                resource_total += bytes.len() as u64;
                if resource_total > MAX_FILE || edits.insert(p, bytes).is_some() {
                    return Err(Error::format(
                        "designer edit size limit or overlapping resources",
                    ));
                }
            }
            code
        } else {
            let raw = rebuild::load(&path, MAX_STREAM)?;
            let text = String::from_utf8(raw)
                .map_err(|_| Error::format("project source must be UTF-8"))?;
            let text = text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned();
            if s.kind == Kind::Class {
                classfile::parse(&text, &s.name)?
            } else {
                text
            }
        };
        total += text.len();
        if total > MAX_PROJECT * 4 {
            return Err(Error::format("project source size limit exceeded"));
        }
        if rebuild::normalize(&text) != rebuild::normalize(&s.text)
            && !matches!(s.kind, Kind::Standard | Kind::Class | Kind::Form)
        {
            return Err(Error::format(
                "editing this component type is not supported",
            ));
        }
        replacements.insert(i, text);
    }
    for (dir, expected) in expected_dirs {
        let actual: BTreeSet<String> = fs::read_dir(folder.join(dir))?
            .map(|e| {
                let e = e?;
                if !e.file_type()?.is_file() {
                    return Err(Error::format("source folder contains a non-regular file"));
                }
                e.file_name()
                    .into_string()
                    .map_err(|_| Error::format("invalid filename"))
            })
            .collect::<Result<_>>()?;
        if actual != expected {
            return Err(Error::format(
                "source folder contains missing or unexpected components",
            ));
        }
    }
    drop(source);
    let make_replacements = |_: &Project| Ok(replacements);
    let (bytes, mut report) = if edits.is_empty() {
        rebuild::serialize_source_bytes(original, make_replacements)?
    } else {
        rebuild::serialize_bytes(original, make_replacements)?
    };
    let bytes = vbeform::apply_resource_edits(bytes, &edits)?;
    report.designer_streams_changed = edits.len();
    report.preserved_streams = report
        .preserved_streams
        .checked_sub(edits.len())
        .ok_or_else(|| Error::format("designer stream accounting failed"))?;
    report.bytes = bytes.len();
    rebuild::write_output(output, &bytes)?;
    Ok(report)
}
