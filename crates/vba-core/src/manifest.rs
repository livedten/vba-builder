//! Manifest-driven source tree. Exact template identity prevents accidental host-resource mixing.
use crate::{
    Error, Kind, MAX_FILE, MAX_PROJECT, MAX_STREAM, Project, Result, classfile, inspect_container,
    rebuild,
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

fn create_manifest(p: &Project, hash: String) -> Manifest {
    let mut paths = BTreeSet::new();
    let components = p
        .sources
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let (dir, ext, format) = match s.kind {
                Kind::Standard => ("modules", "bas", "vba-source"),
                Kind::Class => ("classes", "cls", "vbe-class"),
                Kind::Form => ("forms", "frm.txt", "source-only"),
                Kind::Document => ("documents", "document.txt", "source-only"),
                Kind::Other => ("other", "vba.txt", "source-only"),
            };
            let mut path = if portable(&s.name) {
                format!("{dir}/{}.{ext}", s.name)
            } else {
                format!("{dir}/component_{:04}.{ext}", i + 1)
            };
            if !paths.insert(path.to_lowercase()) {
                path = format!("{dir}/component_{:04}.{ext}", i + 1);
                // Module names may themselves match generated fallback names.
                while !paths.insert(path.to_lowercase()) {
                    path = path.replacen('/', "/_", 1);
                }
            }
            Component {
                name: s.name.clone(),
                kind: s.kind.to_string(),
                path,
                format: format.to_owned(),
            }
        })
        .collect();
    Manifest {
        schema_version: 1,
        project_name: p.directory.name.clone(),
        code_page: p.directory.codepage,
        source_encoding: "UTF-8".to_owned(),
        template_sha256: hash,
        components,
    }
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
    let bytes = rebuild::load(template, MAX_FILE)?;
    let hash = fingerprint(&bytes);
    let mut c = cfb::CompoundFile::open(Cursor::new(bytes))?;
    let p = inspect_container(&mut c)?;
    let manifest = create_manifest(&p, hash);
    let mut sources = Vec::new();
    for (s, m) in p.sources.iter().zip(&manifest.components) {
        let text = if s.kind == Kind::Class {
            classfile::render(s)?
        } else {
            s.text.clone()
        };
        sources.push((m.path.clone(), text));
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
        rebuild::write_output(&path, text.as_bytes())?;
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
    let (bytes, report) = rebuild::serialize_source_bytes(original, |p| {
        let expected = create_manifest(p, hash);
        if manifest != expected {
            return Err(Error::format(
                "manifest differs from template module set or canonical paths; use structural commands and re-export",
            ));
        }
        let mut replacements = BTreeMap::new();
        let mut total = 0usize;
        let mut expected_dirs: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for (i, (m, s)) in manifest.components.iter().zip(&p.sources).enumerate() {
            let (dir, file) = m
                .path
                .split_once('/')
                .ok_or_else(|| Error::format("invalid canonical path"))?;
            expected_dirs.entry(dir).or_default().insert(file);
            directory(&folder.join(dir))?;
            let path = folder.join(&m.path);
            regular(&path)?;
            let raw = rebuild::load(&path, MAX_STREAM)?;
            let text = String::from_utf8(raw)
                .map_err(|_| Error::format("project source must be UTF-8"))?;
            let text = text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned();
            let text = if s.kind == Kind::Class {
                classfile::parse(&text, &s.name)?
            } else {
                text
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
            if actual.iter().map(String::as_str).collect::<BTreeSet<_>>() != expected {
                return Err(Error::format(
                    "source folder contains missing or unexpected components",
                ));
            }
        }
        Ok(replacements)
    })?;
    rebuild::write_output(output, &bytes)?;
    Ok(report)
}
