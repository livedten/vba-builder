//! Local structural fingerprints: no source text or library paths in the report.
//! A matching logical inventory is not evidence of VBA compilation or native compatibility.
use crate::{
    Error, MAX_FILE, MAX_STREAM, Result, compression, inspect_container, office, read_stream,
    rebuild,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io::Cursor, path::Path};

pub(crate) fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Module {
    pub name: String,
    pub kind: String,
    pub source_sha256: String,
    pub source_bytes_utf8: usize,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Reference {
    pub kind: String,
    pub name: Option<String>,
    pub record_sha256: String,
    pub registered_libid_parseable: bool,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub path: String,
    pub kind: &'static str,
    pub bytes: u64,
    pub sha256: Option<String>,
    pub clsid: String,
    pub state_bits: u32,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Snapshot {
    pub schema_version: u32,
    pub format: String,
    pub artifact_sha256: String,
    pub project_sha256: String,
    pub project_name: String,
    pub code_page: u16,
    pub system_kind: u32,
    pub modules: Vec<Module>,
    pub references: Vec<Reference>,
    pub entries: Vec<Entry>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Comparison {
    pub artifact_equal: bool,
    pub project_bytes_equal: bool,
    pub logical_equal: bool,
    pub modules_equal: bool,
    pub references_equal: bool,
    pub inventory_equal: bool,
}

/// Names only, no source text or library paths. Groups repeated names rather
/// than silently discarding them. Order-only changes remain visible in summary.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct NamedChanges {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub modified: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct DetailedComparison {
    pub summary: Comparison,
    pub modules: NamedChanges,
    pub references: NamedChanges,
    pub entries: NamedChanges,
}

fn named_changes<T: PartialEq>(old: &[T], new: &[T], key: impl Fn(&T) -> String) -> NamedChanges {
    let group = |items: &[T]| {
        let mut map: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, item) in items.iter().enumerate() {
            map.entry(key(item)).or_default().push(i);
        }
        map
    };
    let a = group(old);
    let b = group(new);
    let mut result = NamedChanges::default();
    for (name, indices) in &a {
        match b.get(name) {
            None => result.removed.push(name.clone()),
            Some(other)
                if indices.len() != other.len()
                    || indices.iter().zip(other).any(|(&i, &j)| old[i] != new[j]) =>
            {
                result.modified.push(name.clone())
            }
            _ => {}
        }
    }
    for name in b.keys() {
        if !a.contains_key(name) {
            result.added.push(name.clone());
        }
    }
    result
}

impl Snapshot {
    pub fn compare_details(&self, other: &Self) -> DetailedComparison {
        DetailedComparison {
            summary: self.compare(other),
            modules: named_changes(&self.modules, &other.modules, |m| m.name.clone()),
            references: named_changes(&self.references, &other.references, |r| {
                format!("{} · {}", r.name.as_deref().unwrap_or("(unnamed)"), r.kind)
            }),
            entries: named_changes(&self.entries, &other.entries, |e| e.path.clone()),
        }
    }

    /// Logical CFB comparison excludes allocation, timestamps and outer Office
    /// package parts. Stream bytes, storage classes, state bits, names and
    /// order-sensitive module/reference records are included.
    pub fn compare(&self, other: &Self) -> Comparison {
        let modules_equal = self.modules == other.modules;
        let references_equal = self.references == other.references;
        let inventory_equal = self.entries == other.entries;
        Comparison {
            artifact_equal: self.artifact_sha256 == other.artifact_sha256,
            project_bytes_equal: self.project_sha256 == other.project_sha256,
            logical_equal: modules_equal
                && references_equal
                && inventory_equal
                && self.project_name == other.project_name
                && self.code_page == other.code_page
                && self.system_kind == other.system_kind
                && self.format == other.format,
            modules_equal,
            references_equal,
            inventory_equal,
        }
    }
}

pub(crate) fn snapshot_bytes(
    raw: &[u8],
    format: &str,
    artifact_sha256: String,
) -> Result<Snapshot> {
    let mut c = cfb::CompoundFile::open(Cursor::new(raw))?;
    let p = inspect_container(&mut c)?;
    let dir = compression::decompress(
        &read_stream(&mut c, &p.storage.join("dir"))?,
        MAX_STREAM as usize,
    )?;
    let modules = p
        .sources
        .iter()
        .map(|m| Module {
            name: m.name.clone(),
            kind: m.kind.to_string(),
            source_sha256: sha(m.text.as_bytes()),
            source_bytes_utf8: m.text.len(),
        })
        .collect();
    let references = p
        .directory
        .reference_info
        .iter()
        .map(|r| Reference {
            kind: r.kind.to_owned(),
            name: r.name.clone(),
            record_sha256: sha(&dir[r.start..r.end]),
            registered_libid_parseable: r.kind == "registered"
                && r.libid
                    .as_deref()
                    .is_some_and(|s| crate::reference_audit::parse_libid(s).is_ok()),
        })
        .collect();
    let mut entries = Vec::new();
    let mut paths = Vec::new();
    for e in c.walk() {
        if paths.len() >= 8192 {
            return Err(Error::format("too many CFB entries for diagnostics"));
        }
        paths.push(e.path().to_path_buf());
    }
    paths.sort();
    let mut total = 0u64;
    for path in paths {
        let e = c.entry(&path)?;
        let stream = e.is_stream();
        // Root mini-stream length is allocator state, not logical storage data.
        let size = if stream { e.len() } else { 0 };
        let clsid = e.clsid().to_string();
        let state_bits = e.state_bits();
        let name = path
            .to_str()
            .ok_or_else(|| Error::format("non-Unicode CFB path"))?
            .replace('\\', "/");
        let digest = if stream {
            total = total
                .checked_add(size)
                .filter(|n| *n <= MAX_FILE)
                .ok_or_else(|| Error::format("diagnostic stream total exceeds limit"))?;
            Some(sha(&read_stream(&mut c, &path)?))
        } else {
            None
        };
        entries.push(Entry {
            path: name,
            kind: if stream { "stream" } else { "storage" },
            bytes: size,
            sha256: digest,
            clsid,
            state_bits,
        });
    }
    Ok(Snapshot {
        schema_version: 2,
        format: format.to_owned(),
        artifact_sha256,
        project_sha256: sha(raw),
        project_name: p.directory.name,
        code_page: p.directory.codepage,
        system_kind: p.directory.system_kind,
        modules,
        references,
        entries,
    })
}

pub fn inspect(file: &Path) -> Result<Snapshot> {
    let format = file
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let bytes = rebuild::load(file, MAX_FILE)?;
    let hash = sha(&bytes);
    match format.as_str() {
        "swp" | "bin" => snapshot_bytes(&bytes, &format, hash),
        "xlsm" | "docm" | "pptm" => {
            snapshot_bytes(&office::embedded_bytes(file, &bytes)?, &format, hash)
        }
        _ => Err(Error::format(
            "diagnostics supports .swp, .bin, .xlsm, .docm, .pptm",
        )),
    }
}

/// A report is local and may contain private internal names and hashes.
/// Exclusive creation; neither project nor existing report is overwritten.
pub fn write_report(file: &Path, output: &Path) -> Result<Snapshot> {
    let s = inspect(file)?;
    let text =
        toml::to_string_pretty(&s).map_err(|_| Error::format("cannot serialize diagnostics"))?;
    if text.len() > 16 * 1024 * 1024 {
        return Err(Error::format("diagnostic report too large"));
    }
    rebuild::write_output(output, text.as_bytes())?;
    Ok(s)
}

/// Build twice without writing a macro; compare logical inventories. Timestamp
/// variability is explicitly reported, never normalized away in the real output.
pub fn verify_build(manifest: &Path, swp: bool) -> Result<Comparison> {
    let (first, _) = crate::create::serialize(manifest, swp)?;
    let a = snapshot_bytes(&first, if swp { "swp" } else { "bin" }, sha(&first))?;
    drop(first);
    let (second, _) = crate::create::serialize(manifest, swp)?;
    let b = snapshot_bytes(&second, if swp { "swp" } else { "bin" }, sha(&second))?;
    Ok(a.compare(&b))
}
