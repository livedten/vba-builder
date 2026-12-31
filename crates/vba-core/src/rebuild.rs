//! Experimental template-based serialization. Never executes VBA or edits the template.
use crate::{
    Error, Kind, MAX_FILE, MAX_PROJECT, MAX_STREAM, Project, Result, compression, decode, dir,
    encoding, export_filename, inspect_container, read_stream,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{Cursor, Read, Seek, Write},
    path::{Path, PathBuf},
};

type Container = cfb::CompoundFile<Cursor<Vec<u8>>>;

#[derive(Debug)]
pub struct Report {
    pub modules: usize,
    pub changed: usize,
    pub removed_cache_streams: usize,
    pub designer_streams_changed: usize,
    pub preserved_streams: usize,
    pub bytes: usize,
}

pub(crate) fn load(path: &Path, limit: u64) -> Result<Vec<u8>> {
    if !fs::metadata(path)?.is_file() {
        return Err(Error::format("input must be a regular file"));
    }
    let mut data = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err(Error::format("input size limit exceeded"));
    }
    Ok(data)
}

// Check the documented protection state only. Never modify CMG, DPB or GC.
fn check_protection(project: &str) -> Result<()> {
    let mut fields = project.lines().filter_map(|line| {
        line.strip_prefix("CMG=\"")
            .and_then(|v| v.strip_suffix('"'))
    });
    let field = fields
        .next()
        .ok_or_else(|| Error::format("missing project protection metadata"))?;
    if fields.next().is_some()
        || field.len() < 22
        || field.len() > 28
        || field.len() % 2 != 0
        || !field.is_ascii()
    {
        return Err(Error::format("invalid project protection metadata"));
    }
    let bytes = (0..field.len())
        .step_by(2)
        .map(|p| {
            u8::from_str_radix(&field[p..p + 2], 16)
                .map_err(|_| Error::format("invalid protection metadata"))
        })
        .collect::<Result<Vec<_>>>()?;
    let seed = bytes[0];
    if seed ^ bytes[1] != 2 {
        return Err(Error::format("unsupported protection metadata version"));
    }
    let ignored = usize::from((seed & 6) / 2);
    let mut last_plain = seed ^ bytes[2];
    let mut last = bytes[2];
    let mut previous = bytes[1];
    let mut data = Vec::new();
    for &byte in &bytes[3..] {
        let plain = byte ^ previous.wrapping_add(last_plain);
        data.push(plain);
        previous = last;
        last = byte;
        last_plain = plain;
    }
    if data.len() != ignored + 8
        || data[ignored..ignored + 4] != 4u32.to_le_bytes()
        || data[ignored + 4..] != [0; 4]
    {
        return Err(Error::format(
            "protected or invalid VBA project; unlock it normally in its host before rebuilding",
        ));
    }
    Ok(())
}

fn signature_guard(c: &mut Container) -> Result<()> {
    let paths: Vec<_> = c
        .walk()
        .filter(|e| e.is_stream() && e.name().to_ascii_lowercase().contains("signature"))
        .map(|e| e.path().to_path_buf())
        .collect();
    for p in paths {
        let bytes = read_stream(c, &p)?;
        // Observed ten-byte empty signature record in standalone APC/SWP containers.
        // Preserve it unchanged; reject every other signature-like stream.
        let empty_apc = p == Path::new("/apc/The VBA Project/VBA Project Signature")
            && bytes == [0xcd, 0x01, 0x04, 0x00, 0, 0, 0, 0, 0, 0];
        if !empty_apc {
            return Err(Error::format(
                "signature-bearing or unrecognized signature stream; rebuilding refused",
            ));
        }
    }
    Ok(())
}

pub(crate) fn text_input(path: &Path) -> Result<String> {
    let data = load(path, MAX_STREAM)?;
    let value =
        String::from_utf8(data).map_err(|_| Error::format("replacement source must be UTF-8"))?;
    Ok(value.strip_prefix('\u{feff}').unwrap_or(&value).to_owned())
}

pub(crate) fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
}

fn module_attributes(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim)
        .filter(|line| {
            // Procedure attributes include a dot before their VB_ key.
            line.get(..13)
                .is_some_and(|p| p.eq_ignore_ascii_case("Attribute VB_"))
                && line
                    .split_once('=')
                    .is_some_and(|(key, _)| !key.contains('.'))
        })
        .collect()
}

pub(crate) fn validate_source(old: &str, new: &str) -> Result<()> {
    if new.contains('\0')
        || module_attributes(old) != module_attributes(new)
        || !new
            .lines()
            .next()
            .is_some_and(|line| line.starts_with("Attribute VB_Name = "))
    {
        return Err(Error::format(
            "replacement must retain module-level attributes and begin with Attribute VB_Name; use exported code, not a designer file",
        ));
    }
    Ok(())
}

pub(crate) fn rewrite_stream(c: &mut Container, path: &Path, bytes: &[u8]) -> Result<()> {
    let mut s = c.open_stream(path)?;
    s.set_len(0)?;
    s.write_all(bytes)?;
    Ok(())
}

pub(crate) fn stream_paths<F: Read + Seek>(c: &cfb::CompoundFile<F>) -> BTreeSet<PathBuf> {
    c.walk()
        .filter(|e| e.is_stream())
        .map(|e| e.path().to_path_buf())
        .collect()
}

pub(crate) fn serialize(
    template: &Path,
    make_replacements: impl FnOnce(&Project) -> Result<BTreeMap<usize, String>>,
) -> Result<(Vec<u8>, Report)> {
    serialize_bytes(load(template, MAX_FILE)?, make_replacements)
}

pub(crate) fn serialize_bytes(
    original: Vec<u8>,
    make_replacements: impl FnOnce(&Project) -> Result<BTreeMap<usize, String>>,
) -> Result<(Vec<u8>, Report)> {
    serialize_impl(original, make_replacements, false)
}

/// Code-only operations may preserve the original artifact when all source is unchanged.
/// Structural callers must continue using serialize_bytes to invalidate dependent caches.
pub(crate) fn serialize_source_bytes(
    original: Vec<u8>,
    make_replacements: impl FnOnce(&Project) -> Result<BTreeMap<usize, String>>,
) -> Result<(Vec<u8>, Report)> {
    serialize_impl(original, make_replacements, true)
}

fn serialize_impl(
    original: Vec<u8>,
    make_replacements: impl FnOnce(&Project) -> Result<BTreeMap<usize, String>>,
    preserve_noop: bool,
) -> Result<(Vec<u8>, Report)> {
    let mut container = cfb::CompoundFile::open(Cursor::new(original.clone()))?;
    let project = inspect_container(&mut container)?;
    signature_guard(&mut container)?;
    let parent = project
        .storage
        .parent()
        .ok_or_else(|| Error::format("project root missing"))?;
    let declarations = decode(
        &read_stream(&mut container, &parent.join("PROJECT"))?,
        project.directory.codepage,
    )?;
    check_protection(&declarations)?;
    let replacements = make_replacements(&project)?;
    if replacements.keys().any(|&i| i >= project.sources.len()) {
        return Err(Error::format("replacement index out of bounds"));
    }
    if preserve_noop
        && replacements
            .iter()
            .all(|(&i, text)| normalize(&project.sources[i].text) == normalize(text))
    {
        let report = Report {
            modules: project.sources.len(),
            changed: 0,
            removed_cache_streams: 0,
            designer_streams_changed: 0,
            preserved_streams: stream_paths(&container).len(),
            bytes: original.len(),
        };
        return Ok((original, report));
    }
    let dir_path = project.storage.join("dir");
    let mut meta = compression::decompress(
        &read_stream(&mut container, &dir_path)?,
        MAX_STREAM as usize,
    )?;
    let parsed = dir::parse(&meta)?;
    // MS-OVBA 2.3.4.2.3.1: PROJECTCOOKIE must be 0xFFFF on write.
    meta[parsed.project_cookie_position..parsed.project_cookie_position + 2]
        .copy_from_slice(&0xffffu16.to_le_bytes());
    let cache_path = project.storage.join("_VBA_PROJECT");
    let cache = read_stream(&mut container, &cache_path)?;
    if cache.len() < 7 || cache[..2] != [0xcc, 0x61] {
        return Err(Error::format("unrecognized _VBA_PROJECT header"));
    }
    let before_paths = stream_paths(&container);
    let mut edited = BTreeSet::from([dir_path.clone(), cache_path.clone()]);
    let mut expected = Vec::with_capacity(parsed.modules.len());
    let mut changed = 0;
    let mut total = 0usize;
    for (i, module) in parsed.modules.iter().enumerate() {
        let path = project.storage.join(&module.stream);
        if edited.contains(&path)
            || module.stream.eq_ignore_ascii_case("dir")
            || module.stream.eq_ignore_ascii_case("_VBA_PROJECT")
            || module
                .stream
                .get(..6)
                .is_some_and(|p| p.eq_ignore_ascii_case("__SRP_"))
        {
            return Err(Error::format(
                "module stream collides with reserved project metadata",
            ));
        }
        let old = &project.sources[i].text;
        let raw = read_stream(&mut container, &path)?;
        let compressed = raw
            .get(module.offset..)
            .ok_or_else(|| Error::format("invalid module offset"))?;
        let source = if let Some(text) = replacements.get(&i) {
            let text = normalize(text);
            if normalize(old) != text {
                validate_source(old, &text)?;
                let (encoded, _, errors) = encoding(parsed.codepage)?.encode(&text);
                if errors {
                    return Err(Error::format(format!(
                        "module {:?} contains text not representable in project code page {}",
                        module.name, parsed.codepage
                    )));
                }
                let result = compression::compress(&encoded)?;
                changed += 1;
                expected.push(decode(&encoded, parsed.codepage)?);
                if expected.last() != Some(&text) {
                    return Err(Error::format("non-round-trippable code page conversion"));
                }
                total += encoded.len();
                result
            } else {
                expected.push(old.clone());
                total += compression::decompress(compressed, MAX_PROJECT)?.len();
                compressed.to_vec()
            }
        } else {
            expected.push(old.clone());
            total += compression::decompress(compressed, MAX_PROJECT)?.len();
            compressed.to_vec()
        };
        if total > MAX_PROJECT {
            return Err(Error::format("rebuilt source size limit exceeded"));
        }
        meta[module.offset_position..module.offset_position + 4]
            .copy_from_slice(&0u32.to_le_bytes());
        // MS-OVBA 2.3.4.2.3.2.7: MODULECOOKIE must be 0xFFFF on write.
        meta[module.cookie_position..module.cookie_position + 2]
            .copy_from_slice(&0xffffu16.to_le_bytes());
        rewrite_stream(&mut container, &path, &source)?;
        edited.insert(path);
    }
    rewrite_stream(&mut container, &dir_path, &compression::compress(&meta)?)?;
    // Invalidate all version-dependent caches, not just the changed module.
    rewrite_stream(
        &mut container,
        &cache_path,
        &[0xcc, 0x61, 0xff, 0xff, 0, cache[5], cache[6]],
    )?;
    let caches: Vec<_> = before_paths
        .iter()
        .filter(|p| {
            p.parent() == Some(project.storage.as_path())
                && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                    n.get(..6)
                        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("__SRP_"))
                        && n.get(6..).is_some_and(|suffix| {
                            !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_hexdigit())
                        })
                })
        })
        .cloned()
        .collect();
    for path in &caches {
        if edited.contains(path) {
            return Err(Error::format("cache name collides with module"));
        }
        container.remove_stream(path)?;
    }
    container.flush()?;
    let bytes = container.into_inner().into_inner();
    if bytes.len() as u64 > MAX_FILE {
        return Err(Error::format("rebuilt file size limit exceeded"));
    }
    let mut verified = cfb::CompoundFile::open(Cursor::new(bytes.as_slice()))?;
    let after = inspect_container(&mut verified)?;
    if after.sources.len() != expected.len()
        || !after
            .sources
            .iter()
            .zip(&expected)
            .all(|(s, e)| &s.text == e)
        || after.directory.modules.iter().any(|m| m.offset != 0)
    {
        return Err(Error::format("rebuilt source verification failed"));
    }
    let expected_paths: BTreeSet<_> = before_paths
        .iter()
        .filter(|p| !caches.contains(p))
        .cloned()
        .collect();
    if stream_paths(&verified) != expected_paths {
        return Err(Error::format("unexpected stream set change"));
    }
    let mut source_container = cfb::CompoundFile::open(Cursor::new(original))?;
    let mut preserved_streams = 0;
    for p in expected_paths.difference(&edited) {
        if read_stream(&mut source_container, p)? != read_stream(&mut verified, p)? {
            return Err(Error::format("non-code stream changed unexpectedly"));
        }
        preserved_streams += 1;
    }
    let report = Report {
        modules: expected.len(),
        changed,
        removed_cache_streams: caches.len(),
        designer_streams_changed: 0,
        preserved_streams,
        bytes: bytes.len(),
    };
    Ok((bytes, report))
}

pub(crate) fn write_output(output: &Path, bytes: &[u8]) -> Result<()> {
    // Exclusive create after all checks: no overwrite or output if verification failed.
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

fn run(
    template: &Path,
    output: &Path,
    make_replacements: impl FnOnce(&Project) -> Result<BTreeMap<usize, String>>,
) -> Result<Report> {
    let (bytes, report) = serialize_source_bytes(load(template, MAX_FILE)?, make_replacements)?;
    write_output(output, &bytes)?;
    Ok(report)
}

/// Replace the code of one existing standard, class or form module.
pub fn replace(template: &Path, module: &str, source: &Path, output: &Path) -> Result<Report> {
    run(template, output, |p| replacement(p, module, source))
}

pub(crate) fn replacement(
    p: &Project,
    module: &str,
    source: &Path,
) -> Result<BTreeMap<usize, String>> {
    let i = p
        .sources
        .iter()
        .position(|s| {
            s.name.eq_ignore_ascii_case(module) || s.name.to_lowercase() == module.to_lowercase()
        })
        .ok_or_else(|| Error::format("module not found"))?;
    if !matches!(p.sources[i].kind, Kind::Standard | Kind::Class | Kind::Form) {
        return Err(Error::format("editing this module kind is not supported"));
    }
    let text = text_input(source)?;
    let text = if p.sources[i].kind == Kind::Class && text.starts_with("VERSION ") {
        crate::classfile::parse(&text, &p.sources[i].name)?
    } else {
        text
    };
    Ok(BTreeMap::from([(i, text)]))
}

/// Replace a class from a full VBE .cls file using the explicit input encoding.
pub fn replace_class(
    template: &Path,
    module: &str,
    source: &Path,
    output: &Path,
    native: bool,
) -> Result<Report> {
    run(template, output, |p| {
        let i = p
            .sources
            .iter()
            .position(|s| s.name.to_lowercase() == module.to_lowercase() && s.kind == Kind::Class)
            .ok_or_else(|| Error::format("ordinary class module not found"))?;
        let text =
            crate::classfile::read(source, p.directory.codepage, native, &p.sources[i].name)?;
        Ok(BTreeMap::from([(i, text)]))
    })
}

/// Rebuild from the complete source directory created by extract.
pub fn build(template: &Path, sources: &Path, output: &Path) -> Result<Report> {
    run(template, output, |p| {
        let expected: BTreeSet<_> = p
            .sources
            .iter()
            .enumerate()
            .map(|(i, s)| export_filename(i, s))
            .collect();
        let actual: BTreeSet<_> = fs::read_dir(sources)?
            .map(|e| {
                let e = e?;
                if !e.file_type()?.is_file() {
                    return Err(Error::format("source directory contains non-regular files"));
                }
                e.file_name()
                    .into_string()
                    .map_err(|_| Error::format("invalid source filename"))
            })
            .collect::<Result<_>>()?;
        if expected != actual {
            return Err(Error::format(
                "source directory does not match the template module set; adding/removing modules is not supported",
            ));
        }
        let mut result = BTreeMap::new();
        let mut source_bytes = 0usize;
        for (i, s) in p.sources.iter().enumerate() {
            let text = text_input(&sources.join(export_filename(i, s)))?;
            source_bytes += text.len();
            if source_bytes > MAX_PROJECT * 4 {
                return Err(Error::format("replacement text size limit exceeded"));
            }
            if normalize(&text) != normalize(&s.text)
                && !matches!(s.kind, Kind::Standard | Kind::Class | Kind::Form)
            {
                return Err(Error::format("editing this module kind is not supported"));
            }
            result.insert(i, text);
        }
        Ok(result)
    })
}
