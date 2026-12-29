//! Conservative, canonical Office OPC adapter. It never opens a host.
use crate::{Error, MAX_FILE, Project, Result, inspect_container, rebuild};
use quick_xml::{Reader, events::Event};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Cursor, Read, Write},
    path::Path,
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const REL_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const TYPE_NS: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const OFFICE_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
const VBA_REL: &str = "http://schemas.microsoft.com/office/2006/relationships/vbaProject";
const VBA_TYPE: &str = "application/vnd.ms-office.vbaProject";
const XML_LIMIT: u64 = 2 * 1024 * 1024;
const TOTAL_LIMIT: u64 = 512 * 1024 * 1024;

#[derive(Clone, Copy)]
struct Host {
    ext: &'static str,
    main: &'static str,
    rels: &'static str,
    vba: &'static str,
    content_type: &'static str,
}

fn host(path: &Path) -> Result<Host> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let (main, rels, vba, content_type) = match ext.as_str() {
        "xlsm" => (
            "xl/workbook.xml",
            "xl/_rels/workbook.xml.rels",
            "xl/vbaProject.bin",
            "application/vnd.ms-excel.sheet.macroEnabled.main+xml",
        ),
        "docm" => (
            "word/document.xml",
            "word/_rels/document.xml.rels",
            "word/vbaProject.bin",
            "application/vnd.ms-word.document.macroEnabled.main+xml",
        ),
        "pptm" => (
            "ppt/presentation.xml",
            "ppt/_rels/presentation.xml.rels",
            "ppt/vbaProject.bin",
            "application/vnd.ms-powerpoint.presentation.macroEnabled.main+xml",
        ),
        _ => {
            return Err(Error::format(
                "supported Office extensions: .xlsm, .docm, .pptm",
            ));
        }
    };
    Ok(Host {
        ext: match ext.as_str() {
            "xlsm" => "xlsm",
            "docm" => "docm",
            _ => "pptm",
        },
        main,
        rels,
        vba,
        content_type,
    })
}

fn err(e: impl std::fmt::Display) -> Error {
    Error::format(format!("Office ZIP/XML: {e}"))
}

type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;

// zip's name map collapses exact duplicates. Cross-check the classic EOCD entry
// count, and deliberately refuse ZIP64, spanning, self-extracting and padded files.
fn open(bytes: &[u8]) -> Result<Archive<'_>> {
    if bytes.len() as u64 > MAX_FILE || bytes.len() < 22 || !bytes.starts_with(b"PK\x03\x04") {
        return Err(Error::format("unsupported Office ZIP container"));
    }
    let start = bytes.len().saturating_sub(65557);
    let mut candidates = (start..=bytes.len() - 22).filter(|&i| {
        bytes[i..i + 4] == *b"PK\x05\x06"
            && i + 22 + usize::from(u16::from_le_bytes([bytes[i + 20], bytes[i + 21]]))
                == bytes.len()
    });
    let e = candidates
        .next()
        .ok_or_else(|| Error::format("missing ZIP directory terminator"))?;
    if candidates.next().is_some() {
        return Err(Error::format("ambiguous ZIP directory terminator"));
    }
    let u16at = |i| u16::from_le_bytes([bytes[e + i], bytes[e + i + 1]]);
    let u32at = |i| u32::from_le_bytes(bytes[e + i..e + i + 4].try_into().unwrap()) as usize;
    let count = usize::from(u16at(10));
    if u16at(4) != 0
        || u16at(6) != 0
        || u16at(8) != u16at(10)
        || count == 0
        || count > 4096
        || u32at(16).checked_add(u32at(12)) != Some(e)
    {
        return Err(Error::format("unsupported ZIP directory geometry"));
    }
    let mut z = ZipArchive::new(Cursor::new(bytes)).map_err(err)?;
    if z.len() != count || z.central_directory_start() != u32at(16) as u64 {
        return Err(Error::format("duplicate or inconsistent ZIP entries"));
    }
    let mut names = BTreeSet::new();
    let mut total = 0u64;
    for i in 0..z.len() {
        let f = z.by_index(i).map_err(err)?;
        let name = f.name();
        let lower = name.to_ascii_lowercase();
        let components = name.trim_end_matches('/').split('/');
        if name.is_empty()
            || name.contains(['\\', ':', '\0'])
            || name.chars().any(char::is_control)
            || components
                .into_iter()
                .any(|c| c.is_empty() || matches!(c, "." | ".."))
            || !names.insert(lower.clone())
            || f.is_symlink()
            || f.encrypted()
            || !matches!(
                f.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
            || f.size() > MAX_FILE
        {
            return Err(Error::format("unsafe or unsupported ZIP entry"));
        }
        // Reject signature-bearing packages rather than invalidate signatures.
        if lower.contains("signature") || lower.starts_with("_xmlsignatures/") {
            return Err(Error::format(
                "signature-bearing Office package is not supported",
            ));
        }
        total = total
            .checked_add(f.size())
            .ok_or_else(|| Error::format("ZIP size overflow"))?;
        if total > TOTAL_LIMIT {
            return Err(Error::format("expanded Office package exceeds limit"));
        }
    }
    Ok(z)
}

fn part(z: &mut Archive<'_>, name: &str, limit: u64) -> Result<Vec<u8>> {
    let f = z.by_name(name).map_err(err)?;
    let size = f.size();
    if f.is_dir() || size > limit {
        return Err(Error::format("invalid Office part size"));
    }
    let mut data = Vec::new();
    f.take(limit + 1).read_to_end(&mut data)?;
    if data.len() as u64 != size {
        return Err(Error::format("Office part size mismatch"));
    }
    Ok(data)
}

// Require the simple canonical namespace/root and flat child records. Reject DTDs,
// arbitrary XML nesting and unknown structural events instead of interpreting them.
fn records(
    bytes: &[u8],
    root: &str,
    namespace: &str,
) -> Result<Vec<(String, BTreeMap<String, String>)>> {
    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().trim_text(true);
    let mut result = Vec::new();
    let mut opened = false;
    let mut closed = false;
    loop {
        match reader.read_event().map_err(err)? {
            Event::Decl(_) | Event::Comment(_) => {}
            Event::Start(e) if !opened => {
                if e.name().as_ref() != root.as_bytes() {
                    return Err(Error::format("unexpected OPC XML root"));
                }
                let ns = e
                    .attributes()
                    .find_map(|a| a.ok().filter(|a| a.key.as_ref() == b"xmlns"));
                if ns
                    .map(|a| a.unescape_value().map(|s| s.into_owned()))
                    .transpose()
                    .map_err(err)?
                    .as_deref()
                    != Some(namespace)
                {
                    return Err(Error::format("unexpected OPC XML namespace"));
                }
                opened = true;
            }
            Event::Empty(e) if opened && !closed => {
                let name = std::str::from_utf8(e.name().as_ref())
                    .map_err(err)?
                    .to_owned();
                let mut attrs = BTreeMap::new();
                for a in e.attributes() {
                    let a = a.map_err(err)?;
                    let key = std::str::from_utf8(a.key.as_ref()).map_err(err)?.to_owned();
                    let value = a.unescape_value().map_err(err)?.into_owned();
                    if key == "xmlns"
                        || key.starts_with("xmlns:")
                        || attrs.insert(key, value).is_some()
                    {
                        return Err(Error::format("unexpected OPC XML attribute"));
                    }
                }
                result.push((name, attrs));
                if result.len() > 4096 {
                    return Err(Error::format("too many OPC XML records"));
                }
            }
            Event::End(e) if opened && !closed && e.name().as_ref() == root.as_bytes() => {
                closed = true
            }
            Event::Text(t) if t.is_empty() => {}
            Event::Eof if closed => break,
            _ => return Err(Error::format("unsupported OPC XML structure")),
        }
    }
    Ok(result)
}

fn relationship(z: &mut Archive<'_>, rels: &str, kind: &str, targets: &[&str]) -> Result<()> {
    let xml = part(z, rels, XML_LIMIT)?;
    let records = records(&xml, "Relationships", REL_NS)?;
    let mut matches = 0;
    for (tag, attrs) in records {
        if tag != "Relationship" {
            return Err(Error::format("unexpected relationship record"));
        }
        if attrs.get("Type").is_some_and(|s| s == kind) {
            matches += 1;
            if attrs.get("TargetMode").is_some_and(|s| s != "Internal")
                || !attrs
                    .get("Target")
                    .is_some_and(|s| targets.contains(&s.as_str()))
            {
                return Err(Error::format(
                    "VBA relationship is external or noncanonical",
                ));
            }
        }
        if attrs
            .get("Type")
            .is_some_and(|s| s.to_ascii_lowercase().contains("signature"))
        {
            return Err(Error::format("signature relationship is not supported"));
        }
    }
    if matches != 1 {
        return Err(Error::format("missing or ambiguous OPC relationship"));
    }
    Ok(())
}

fn project_bytes(z: &mut Archive<'_>, h: Host) -> Result<Vec<u8>> {
    let xml = part(z, "[Content_Types].xml", XML_LIMIT)?;
    let records = records(&xml, "Types", TYPE_NS)?;
    let mut types = BTreeMap::new();
    let mut defaults = BTreeMap::new();
    for (tag, attrs) in records {
        let (key, map) = match tag.as_str() {
            "Override" => ("PartName", &mut types),
            "Default" => ("Extension", &mut defaults),
            _ => return Err(Error::format("unsupported content type record")),
        };
        let name = attrs
            .get(key)
            .ok_or_else(|| Error::format("missing content type key"))?;
        let mime = attrs
            .get("ContentType")
            .ok_or_else(|| Error::format("missing content type"))?;
        if mime.to_ascii_lowercase().contains("signature")
            || map.insert(name.clone(), mime.clone()).is_some()
        {
            return Err(Error::format("duplicate or signed content type"));
        }
    }
    if types.get(&format!("/{}", h.main)).map(String::as_str) != Some(h.content_type)
        || types
            .get(&format!("/{}", h.vba))
            .or_else(|| defaults.get("bin"))
            .map(String::as_str)
            != Some(VBA_TYPE)
    {
        return Err(Error::format("unexpected Office main/VBA content type"));
    }
    if z.file_names()
        .filter(|n| n.to_ascii_lowercase().ends_with("/vbaproject.bin"))
        .count()
        != 1
    {
        return Err(Error::format("missing or multiple VBA project parts"));
    }
    if z.by_name(h.main).map_err(err)?.is_dir() {
        return Err(Error::format("missing main Office part"));
    }
    relationship(
        z,
        "_rels/.rels",
        OFFICE_REL,
        &[h.main, &format!("/{}", h.main)],
    )?;
    relationship(
        z,
        h.rels,
        VBA_REL,
        &["vbaProject.bin", &format!("/{}", h.vba)],
    )?;
    part(z, h.vba, MAX_FILE)
}

fn validated(bytes: &[u8]) -> Result<Project> {
    let mut c = cfb::CompoundFile::open(Cursor::new(bytes))?;
    let p = inspect_container(&mut c)?;
    if p.storage != Path::new("/VBA") {
        return Err(Error::format("Office requires a raw VBA project"));
    }
    Ok(p)
}

fn input(file: &Path) -> Result<(Host, Vec<u8>)> {
    Ok((host(file)?, rebuild::load(file, MAX_FILE)?))
}

/// Read and validate the embedded part of the exact supplied package.
pub(crate) fn embedded_bytes(file: &Path, bytes: &[u8]) -> Result<Vec<u8>> {
    let raw = project_bytes(&mut open(bytes)?, host(file)?)?;
    validated(&raw)?;
    Ok(raw)
}

/// Inspect an embedded VBA project. Never executes code.
pub fn inspect(file: &Path) -> Result<Project> {
    let (h, bytes) = input(file)?;
    validated(&project_bytes(&mut open(&bytes)?, h)?)
}

/// Copy the exact embedded VBA part to a new .bin file.
pub fn extract(file: &Path, output: &Path) -> Result<()> {
    if !output
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("bin"))
    {
        return Err(Error::format("output must be .bin"));
    }
    let (h, bytes) = input(file)?;
    let raw = project_bytes(&mut open(&bytes)?, h)?;
    validated(&raw)?;
    rebuild::write_output(output, &raw)
}

fn digest(z: &mut Archive<'_>, i: usize) -> Result<([u8; 32], u64)> {
    let mut f = z.by_index(i).map_err(err)?;
    let mut hash = Sha256::new();
    let mut count = 0;
    let mut buf = [0; 65536];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > f.size() || count > MAX_FILE {
            return Err(Error::format("ZIP inflated size mismatch"));
        }
        hash.update(&buf[..n]);
    }
    if count != f.size() {
        return Err(Error::format("ZIP part size mismatch"));
    }
    Ok((hash.finalize().into(), count))
}

/// Replace code in an existing standard/class/form module; preserve other OPC
/// part payloads and reject signed packages. No document module edits.
pub fn replace(file: &Path, module: &str, source: &Path, output: &Path) -> Result<rebuild::Report> {
    let (h, original) = input(file)?;
    if host(output)?.ext != h.ext {
        return Err(Error::format("Office output extension must match input"));
    }
    let mut z = open(&original)?;
    let raw = project_bytes(&mut z, h)?;
    validated(&raw)?;
    let (new, report) = rebuild::serialize_bytes(raw, |p| rebuild::replacement(p, module, source))?;
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    w.set_raw_comment(z.comment().to_vec().into_boxed_slice());
    let mut hashes = Vec::with_capacity(z.len());
    for i in 0..z.len() {
        let name = z
            .name_for_index(i)
            .ok_or_else(|| Error::format("missing ZIP entry"))?
            .to_owned();
        if name == h.vba {
            let f = z.by_index(i).map_err(err)?;
            let mut opts = SimpleFileOptions::default().compression_method(f.compression());
            if let Some(t) = f.last_modified() {
                opts = opts.last_modified_time(t);
            }
            w.start_file(&name, opts).map_err(err)?;
            w.write_all(&new)?;
            hashes.push((name, (Sha256::digest(&new).into(), new.len() as u64)));
        } else {
            let hash = digest(&mut z, i)?;
            w.raw_copy_file(z.by_index_raw(i).map_err(err)?)
                .map_err(err)?;
            hashes.push((name, hash));
        }
    }
    let result = w.finish().map_err(err)?.into_inner();
    let mut verified = open(&result)?;
    if verified.comment() != z.comment()
        || verified.len() != hashes.len()
        || project_bytes(&mut verified, h)? != new
    {
        return Err(Error::format("Office package verification failed"));
    }
    for (i, (name, expected)) in hashes.iter().enumerate() {
        if verified.name_for_index(i) != Some(name) || digest(&mut verified, i)? != *expected {
            return Err(Error::format("Office part payload changed unexpectedly"));
        }
    }
    // Complete verified output only; the original Office file is never edited.
    rebuild::write_output(output, &result)?;
    Ok(report)
}
