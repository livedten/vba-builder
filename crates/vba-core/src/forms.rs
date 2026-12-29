//! Lossless, read-only designer inventory and snapshot. Not a VBE FRM/FRX file.
use crate::{Error, Kind, MAX_FILE, MAX_STREAM, Result, inspect_container, read_stream, rebuild};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::Cursor,
    path::{Path, PathBuf},
};

const MAX_ENTRIES: usize = 8192;
const MANIFEST: &str = "designer.toml";

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub path: Vec<String>,
    pub kind: String,
    pub clsid: String,
    pub state_bits: u32,
    pub length: u64,
    pub sha256: Option<String>,
    pub file: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Designer {
    pub schema_version: u32,
    pub module: String,
    pub stream_name: String,
    pub code_page: u16,
    pub entries: Vec<Entry>,
}

pub(crate) struct Snapshot {
    pub(crate) designer: Designer,
    pub(crate) code: String,
    pub(crate) blobs: Vec<(String, Vec<u8>)>,
}

fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

pub(crate) fn snapshot(template: &Path, name: &str) -> Result<Snapshot> {
    let bytes = rebuild::load(template, MAX_FILE)?;
    let mut c = cfb::CompoundFile::open(Cursor::new(bytes))?;
    snapshot_container(&mut c, name)
}

pub(crate) fn snapshot_container<F: std::io::Read + std::io::Seek>(
    c: &mut cfb::CompoundFile<F>,
    name: &str,
) -> Result<Snapshot> {
    let p = inspect_container(c)?;
    let mut matches = p
        .sources
        .iter()
        .enumerate()
        .filter(|(_, s)| s.kind == Kind::Form && s.name.to_lowercase() == name.to_lowercase());
    let (i, source) = matches
        .next()
        .ok_or_else(|| Error::format("UserForm not found"))?;
    if matches.next().is_some() {
        return Err(Error::format("ambiguous UserForm identity"));
    }
    let stream = &p.directory.modules[i].stream;
    let parent = p
        .storage
        .parent()
        .ok_or_else(|| Error::format("missing project root"))?;
    // MS-OVBA 2.2.10: designer storage is named by MODULESTREAMNAME.
    // Avoid fallback guesses based on module display names or arbitrary streams.
    let candidate = parent.join(stream);
    let root = c.entry(&candidate)?;
    if !root.is_storage() || root.path().parent() != Some(parent) {
        return Err(Error::format("designer is not a sibling storage"));
    }
    let root = root.path().to_path_buf();
    capture_storage(
        c,
        &root,
        &source.name,
        stream,
        p.directory.codepage,
        &source.text,
    )
}

/// Capture a logical designer, including the root entry. Physical root mini-stream
/// length is allocation metadata, not a logical storage payload.
pub(crate) fn capture_storage<F: std::io::Read + std::io::Seek>(
    c: &mut cfb::CompoundFile<F>,
    root: &Path,
    module: &str,
    stream: &str,
    code_page: u16,
    code: &str,
) -> Result<Snapshot> {
    let mut raw = Vec::new();
    for e in c.walk_storage(root)? {
        if raw.len() >= MAX_ENTRIES {
            return Err(Error::format("designer entry limit exceeded"));
        }
        let rel = e
            .path()
            .strip_prefix(root)
            .map_err(|_| Error::format("designer entry outside storage"))?;
        let path: Vec<String> = rel
            .iter()
            .map(|n| {
                n.to_str()
                    .map(str::to_owned)
                    .ok_or_else(|| Error::format("non-Unicode designer entry"))
            })
            .collect::<Result<_>>()?;
        if path.len() > 64 {
            return Err(Error::format("designer nesting limit exceeded"));
        }
        raw.push((
            path,
            e.path().to_path_buf(),
            e.is_stream(),
            e.clsid().to_string(),
            e.state_bits(),
            if e.is_stream() { e.len() } else { 0 },
        ));
    }
    raw.sort_by(|a, b| a.0.cmp(&b.0));
    // Require the documented VBFrame stream and primary form stream. Do not infer
    // missing data or interpret unknown control payloads.
    let frame = raw.iter().any(|(path, _, stream, ..)| {
        *stream && path.len() == 1 && path[0].eq_ignore_ascii_case("\u{3}VBFrame")
    });
    let f = raw.iter().any(|(path, _, stream, ..)| {
        *stream && path.len() == 1 && path[0].eq_ignore_ascii_case("f")
    });
    if !frame || !f {
        return Err(Error::format("missing VBFrame or primary form stream"));
    }
    let mut entries = Vec::new();
    let mut blobs = Vec::new();
    let mut total = 0u64;
    for (path, full, is_stream, clsid, state_bits, length) in raw {
        let (file, sha256) = if is_stream {
            let bytes = read_stream(c, &full)?;
            if bytes.len() as u64 != length {
                return Err(Error::format("designer stream length mismatch"));
            }
            total += length;
            if total > MAX_FILE {
                return Err(Error::format("designer size limit exceeded"));
            }
            let file = format!("{:04}.bin", blobs.len() + 1);
            let digest = hash(&bytes);
            blobs.push((file.clone(), bytes));
            (Some(file), Some(digest))
        } else {
            (None, None)
        };
        entries.push(Entry {
            path,
            kind: if is_stream { "stream" } else { "storage" }.into(),
            clsid,
            state_bits,
            length,
            sha256,
            file,
        });
    }
    Ok(Snapshot {
        designer: Designer {
            schema_version: 1,
            module: module.to_owned(),
            stream_name: stream.to_owned(),
            code_page,
            entries,
        },
        code: code.to_owned(),
        blobs,
    })
}

pub fn export(template: &Path, name: &str, out: &Path) -> Result<Designer> {
    let s = snapshot(template, name)?;
    let manifest = toml::to_string_pretty(&s.designer)
        .map_err(|e| Error::format(format!("designer manifest serialization: {e}")))?;
    fs::create_dir(out)?;
    fs::create_dir(out.join("streams"))?;
    for (file, bytes) in s.blobs {
        rebuild::write_output(&out.join("streams").join(file), &bytes)?;
    }
    rebuild::write_output(&out.join("code.frm.txt"), s.code.as_bytes())?;
    rebuild::write_output(&out.join(MANIFEST), manifest.as_bytes())?;
    Ok(s.designer)
}

fn regular(path: &Path) -> Result<()> {
    if !fs::symlink_metadata(path)?.file_type().is_file() {
        return Err(Error::format("designer snapshot requires regular files"));
    }
    Ok(())
}

fn directory(path: &Path) -> Result<()> {
    if !fs::symlink_metadata(path)?.file_type().is_dir() {
        return Err(Error::format("designer snapshot requires real directories"));
    }
    Ok(())
}

/// Verify exact designer metadata and bytes against another template (e.g. rebuilt SWP).
/// The separate code file is deliberately not compared: code may have changed.
pub fn verify(template: &Path, name: &str, bundle: &Path) -> Result<Designer> {
    let s = snapshot(template, name)?;
    directory(bundle)?;
    let path = bundle.join(MANIFEST);
    regular(&path)?;
    let manifest = rebuild::load(&path, 8 * 1024 * 1024)?;
    let manifest: Designer = toml::from_str(
        std::str::from_utf8(&manifest)
            .map_err(|_| Error::format("designer manifest must be UTF-8"))?,
    )
    .map_err(|e| Error::format(format!("invalid designer manifest: {e}")))?;
    if manifest != s.designer {
        return Err(Error::format("designer metadata or hashes differ"));
    }
    let streams = bundle.join("streams");
    directory(&streams)?;
    let expected: BTreeSet<PathBuf> = s.blobs.iter().map(|(f, _)| streams.join(f)).collect();
    let actual: BTreeSet<PathBuf> = fs::read_dir(&streams)?
        .map(|e| {
            let e = e?;
            if !e.file_type()?.is_file() {
                return Err(Error::format("designer streams must be regular files"));
            }
            Ok(e.path())
        })
        .collect::<Result<_>>()?;
    if expected != actual {
        return Err(Error::format("designer snapshot stream set differs"));
    }
    for (file, bytes) in s.blobs {
        let p = streams.join(file);
        regular(&p)?;
        if rebuild::load(&p, MAX_STREAM)? != bytes {
            return Err(Error::format("designer stream payload differs"));
        }
    }
    Ok(manifest)
}
