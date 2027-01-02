//! Experimental VBE FRM/FRX convention for Microsoft Forms.
//! The external wrapper is empirical; native acceptance must be tested.
use crate::{Error, MAX_FILE, MAX_STREAM, Result, classfile, decode, forms, read_stream, rebuild};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Cursor, Write},
    path::{Path, PathBuf},
};

const CLSID: &str = "c62a69f0-16dc-11ce-9e98-00aa00574a4f";
const ZERO_CLSID: &str = "00000000-0000-0000-0000-000000000000";
const FRAME: &str = "\u{3}VBFrame";
const WRAPPER: usize = 24;
const PREFIX: [u8; 4] = [0x4c, 0x42, 0x08, 0x00];
const SIGNATURE: [u8; 8] = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
const GEOMETRY: [(&str, i32); 4] = [
    ("ClientLeft", -120),
    ("ClientTop", -465),
    ("ClientWidth", 240),
    ("ClientHeight", 585),
];

type Container = cfb::CompoundFile<Cursor<Vec<u8>>>;

struct Frame {
    name: String,
    properties: BTreeMap<String, String>,
    code: String,
}

pub(crate) fn identifier(name: &str) -> bool {
    !name.is_empty()
        && name.encode_utf16().count() <= 31
        && name.chars().next().is_some_and(char::is_alphabetic)
        && name.chars().all(|c| c.is_alphanumeric() || c == '_')
        && ![
            "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
            "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
        ]
        .iter()
        .any(|r| r.eq_ignore_ascii_case(name))
}

fn parse_frame(text: &str) -> Result<Frame> {
    if text.contains('\0') {
        return Err(Error::format("NUL in form text"));
    }
    let text = rebuild::normalize(text.strip_prefix('\u{feff}').unwrap_or(text));
    let mut lines = text.split_inclusive("\r\n");
    if lines.next().map(str::trim) != Some("VERSION 5.00") {
        return Err(Error::format("unsupported FRM version"));
    }
    let begin = lines
        .next()
        .ok_or_else(|| Error::format("missing designer header"))?;
    let fields = begin.split_whitespace().collect::<Vec<_>>();
    if fields.len() != 3
        || !fields[0].eq_ignore_ascii_case("Begin")
        || !fields[1].eq_ignore_ascii_case(&format!("{{{CLSID}}}"))
        || !identifier(fields[2])
    {
        return Err(Error::format("unsupported designer class or form name"));
    }
    let mut properties = BTreeMap::new();
    let mut ended = false;
    for line in lines.by_ref() {
        let line = line.trim();
        if line.eq_ignore_ascii_case("End") {
            ended = true;
            break;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| Error::format("unsupported designer property line"))?;
        let key = key.trim();
        if ![
            "Caption",
            "ClientHeight",
            "ClientLeft",
            "ClientTop",
            "ClientWidth",
            "OleObjectBlob",
            "ShowModal",
            "StartUpPosition",
            "TypeInfoVer",
        ]
        .contains(&key)
            || properties
                .insert(key.to_owned(), value.trim().to_owned())
                .is_some()
        {
            return Err(Error::format("unknown or duplicate designer property"));
        }
    }
    if !ended {
        return Err(Error::format("missing designer End"));
    }
    Ok(Frame {
        name: fields[2].to_owned(),
        properties,
        code: lines.collect(),
    })
}

pub(crate) fn verify_internal_class(clsid: &str) -> Result<()> {
    if clsid != CLSID && clsid != ZERO_CLSID {
        return Err(Error::format("unsupported designer root class"));
    }
    Ok(())
}

pub(crate) fn verify_internal_identity(text: &str, name: &str) -> Result<()> {
    let frame = parse_frame(text)?;
    if frame.name != name
        || !frame.code.trim().is_empty()
        || frame.properties.contains_key("OleObjectBlob")
    {
        return Err(Error::format(
            "unsupported or mismatched internal designer frame",
        ));
    }
    Ok(())
}

pub(crate) fn check_identity(code: &str, name: &str) -> Result<()> {
    let identity = format!("Attribute VB_Name = \"{name}\"");
    if code.lines().next() != Some(identity.as_str())
        || code
            .lines()
            .filter(|line| {
                line.trim_start()
                    .to_ascii_lowercase()
                    .starts_with("attribute vb_name =")
            })
            .count()
            != 1
        || code.contains('\0')
    {
        return Err(Error::format(
            "form code must begin with a single matching VB_Name",
        ));
    }
    Ok(())
}

fn geometry(frame: &Frame) -> Result<[i32; 4]> {
    let mut result = [0; 4];
    for (i, (key, adjustment)) in GEOMETRY.iter().enumerate() {
        let v = frame
            .properties
            .get(*key)
            .ok_or_else(|| Error::format("missing form geometry"))?;
        let n: f64 = v
            .parse()
            .map_err(|_| Error::format("invalid form geometry"))?;
        let rounded = n.round();
        // Native exports can have small fractional twip noise.
        if !n.is_finite()
            || (n - rounded).abs() > 0.01
            || rounded < f64::from(i32::MIN)
            || rounded > f64::from(i32::MAX)
            || (i >= 2 && rounded <= 0.0)
        {
            return Err(Error::format("unsupported form geometry"));
        }
        result[i] = (rounded as i32)
            .checked_add(*adjustment)
            .ok_or_else(|| Error::format("form geometry overflow"))?;
    }
    Ok(result)
}

fn parse_frx(bytes: &[u8], geometry: [i32; 4]) -> Result<Container> {
    if bytes.len() < WRAPPER + 512
        || bytes[..4] != PREFIX
        || bytes[WRAPPER..WRAPPER + 8] != SIGNATURE
        || u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize != bytes.len() - WRAPPER
    {
        return Err(Error::format("unsupported or truncated FRX wrapper"));
    }
    for (i, n) in geometry.iter().enumerate() {
        if i32::from_le_bytes(bytes[8 + i * 4..12 + i * 4].try_into().unwrap()) != *n {
            return Err(Error::format("FRX wrapper geometry differs from FRM"));
        }
    }
    let mut c = cfb::CompoundFile::open(Cursor::new(bytes[WRAPPER..].to_vec()))?;
    if c.entry("/")?.clsid().to_string() != CLSID
        || !c.is_stream("/f")
        || !c.is_stream("/o")
        || !c.is_stream("/\u{1}CompObj")
        || c.exists(format!("/{FRAME}"))
    {
        return Err(Error::format("unsupported FRX root designer storage"));
    }
    let paths = c
        .walk()
        .take(8193)
        .map(|e| (e.path().to_path_buf(), e.is_stream()))
        .collect::<Vec<_>>();
    if paths.len() > 8192 {
        return Err(Error::format("FRX entry limit exceeded"));
    }
    let mut total = 0u64;
    for (p, stream) in paths {
        if p.iter().count() > 65 {
            return Err(Error::format("FRX nesting limit exceeded"));
        }
        if stream {
            total += read_stream(&mut c, &p)?.len() as u64;
            if total > MAX_FILE {
                return Err(Error::format("FRX payload limit exceeded"));
            }
        }
    }
    Ok(c)
}

fn pair(frame_text: &str, frx: &[u8], file: &str) -> Result<(Frame, Container)> {
    let frame = parse_frame(frame_text)?;
    if frame.properties.get("OleObjectBlob") != Some(&format!("\"{file}\":0000"))
        || frame.properties.contains_key("TypeInfoVer")
    {
        return Err(Error::format(
            "expected exact same-directory FRX reference at offset zero",
        ));
    }
    check_identity(&frame.code, &frame.name)?;
    let c = parse_frx(frx, geometry(&frame)?)?;
    Ok((frame, c))
}

fn logical_path(parts: &[String]) -> PathBuf {
    let mut p = PathBuf::from("/");
    for part in parts {
        p.push(part);
    }
    p
}

fn wrap(s: &forms::Snapshot, frame: &Frame) -> Result<Vec<u8>> {
    let mut c = cfb::CompoundFile::create_with_version(cfb::Version::V3, Cursor::new(Vec::new()))?;
    let blobs: BTreeMap<_, _> = s
        .blobs
        .iter()
        .map(|(f, b)| (f.as_str(), b.as_slice()))
        .collect();
    let mut expected = BTreeSet::new();
    for e in &s.designer.entries {
        if e.path == [FRAME] {
            continue;
        }
        let p = logical_path(&e.path);
        if !expected.insert(p.clone()) {
            return Err(Error::format("duplicate FRX entry"));
        }
        if e.path.is_empty() {
            if e.clsid != CLSID && e.clsid != ZERO_CLSID {
                return Err(Error::format("unsupported designer root CLSID"));
            }
            c.set_storage_clsid(
                &p,
                CLSID.parse().map_err(|_| Error::format("invalid CLSID"))?,
            )?;
        } else if e.kind == "storage" {
            c.create_storage(&p)?;
            c.set_storage_clsid(
                &p,
                e.clsid
                    .parse()
                    .map_err(|_| Error::format("invalid storage CLSID"))?,
            )?;
        } else if e.kind == "stream" {
            if e.clsid != ZERO_CLSID {
                return Err(Error::format("unsupported stream CLSID"));
            }
            let b = e
                .file
                .as_deref()
                .and_then(|f| blobs.get(f))
                .ok_or_else(|| Error::format("missing designer blob"))?;
            c.create_stream(&p)?.write_all(b)?;
        } else {
            return Err(Error::format("unsupported designer entry kind"));
        }
        c.set_state_bits(&p, e.state_bits)?;
    }
    c.flush()?;
    let raw = c.into_inner().into_inner();
    if raw.len() as u64 > MAX_FILE - WRAPPER as u64 {
        return Err(Error::format("FRX output too large"));
    }
    let geo = geometry(frame)?;
    let mut result = Vec::with_capacity(WRAPPER + raw.len());
    result.extend(PREFIX);
    result.extend((raw.len() as u32).to_le_bytes());
    for x in geo {
        result.extend(x.to_le_bytes());
    }
    result.extend(raw);
    let mut rebuilt = parse_frx(&result, geo)?;
    let actual = rebuilt
        .walk()
        .map(|e| e.path().to_path_buf())
        .collect::<BTreeSet<_>>();
    if actual != expected {
        return Err(Error::format("FRX entry set changed during serialization"));
    }
    for e in &s.designer.entries {
        if e.path == [FRAME] {
            continue;
        }
        let p = logical_path(&e.path);
        let got = rebuilt.entry(&p)?;
        let clsid = if e.path.is_empty() {
            CLSID
        } else {
            e.clsid.as_str()
        };
        if got.clsid().to_string() != clsid
            || got.state_bits() != e.state_bits
            || got.is_stream() != (e.kind == "stream")
        {
            return Err(Error::format("FRX entry metadata changed"));
        }
        if got.is_stream() {
            let b = e
                .file
                .as_deref()
                .and_then(|f| blobs.get(f))
                .ok_or_else(|| Error::format("missing designer stream"))?;
            if read_stream(&mut rebuilt, &p)? != *b {
                return Err(Error::format("FRX stream payload changed"));
            }
        }
    }
    Ok(result)
}

// The VBE external UserForm representation omits these template-owned
// internal attributes. Never invent them for a replacement; retain the
// existing template values only if every visible attribute matches exactly.
fn internal_only_attribute(line: &str) -> bool {
    line.split_once('=').is_some_and(|(key, _)| {
        [
            "Attribute VB_Base",
            "Attribute VB_TemplateDerived",
            "Attribute VB_Customizable",
        ]
        .iter()
        .any(|expected| key.trim().eq_ignore_ascii_case(expected))
    })
}

pub(crate) fn attribute_header(code: &str) -> (&str, &str) {
    let len = code
        .split_inclusive("\r\n")
        .take_while(|line| {
            line.split_once('=').is_some_and(|(key, _)| {
                key.trim().to_ascii_lowercase().starts_with("attribute vb_") && !key.contains('.')
            })
        })
        .map(str::len)
        .sum();
    code.split_at(len)
}

fn external_code(code: &str) -> String {
    let code = rebuild::normalize(code);
    let (header, body) = attribute_header(&code);
    let mut result: String = header
        .split_inclusive("\r\n")
        .filter(|line| !internal_only_attribute(line))
        .collect();
    result.push_str(body);
    result
}

fn restore_template_attributes(old: &str, incoming: &str) -> Result<String> {
    let old = rebuild::normalize(old);
    let incoming = rebuild::normalize(incoming);
    let (old_header, _) = attribute_header(&old);
    let (incoming_header, body) = attribute_header(&incoming);
    if incoming_header == old_header {
        return Ok(incoming);
    }
    let external = external_code(&old);
    let (external_header, _) = attribute_header(&external);
    if incoming_header != external_header {
        return Err(Error::format(
            "FRM attributes differ from the template's visible or complete attributes",
        ));
    }
    Ok(format!("{old_header}{body}"))
}

/// Produce an experimental native-style pair, in the template's original code page.
pub fn export(template: &Path, name: &str, out: &Path) -> Result<()> {
    let s = forms::snapshot(template, name)?;
    let (frm, frx) = render_pair(&s)?;
    let name = &s.designer.module;
    fs::create_dir(out)?;
    rebuild::write_output(&out.join(format!("{name}.frx")), &frx)?;
    rebuild::write_output(&out.join(format!("{name}.frm")), &frm)?;
    Ok(())
}

pub(crate) fn render_pair(s: &forms::Snapshot) -> Result<(Vec<u8>, Vec<u8>)> {
    let entry = s
        .designer
        .entries
        .iter()
        .find(|e| e.path == [FRAME])
        .ok_or_else(|| Error::format("missing exact VBFrame stream"))?;
    let data = s
        .blobs
        .iter()
        .find(|(f, _)| Some(f) == entry.file.as_ref())
        .ok_or_else(|| Error::format("missing VBFrame bytes"))?;
    let frame = parse_frame(&decode(&data.1, s.designer.code_page)?)?;
    if !frame.name.eq_ignore_ascii_case(&s.designer.module)
        || !frame.code.trim().is_empty()
        || frame.properties.contains_key("OleObjectBlob")
    {
        return Err(Error::format("VBFrame identity or contents differ"));
    }
    check_identity(&s.code, &frame.name)?;
    let filename = format!("{}.frx", frame.name);
    let mut text = format!(
        "VERSION 5.00\r\nBegin {{{}}} {}\r\n",
        CLSID.to_ascii_uppercase(),
        frame.name
    );
    for key in [
        "Caption",
        "ClientHeight",
        "ClientLeft",
        "ClientTop",
        "ClientWidth",
        "OleObjectBlob",
        "ShowModal",
        "StartUpPosition",
    ] {
        if key == "OleObjectBlob" {
            text.push_str(&format!("   {key:<16} =   \"{filename}\":0000\r\n"));
        } else if let Some(value) = frame.properties.get(key) {
            text.push_str(&format!("   {key:<16} =   {value}\r\n"));
        }
    }
    text.push_str("End\r\n");
    text.push_str(&external_code(&s.code));
    let bytes = classfile::encoded(&text, s.designer.code_page)?;
    let frx = wrap(s, &frame)?;
    pair(&decode(&bytes, s.designer.code_page)?, &frx, &filename)?;
    Ok((bytes, frx))
}

/// Verify and extract UTF-8 VBA code from an explicitly supplied native VBE pair.
fn load_pair_bytes(frm: &Path, frx: &Path) -> Result<(Vec<u8>, Vec<u8>, String)> {
    let filename = frx
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| Error::format("FRX filename must be Unicode"))?;
    let stem = frx
        .file_stem()
        .and_then(|n| n.to_str())
        .ok_or_else(|| Error::format("invalid FRX filename"))?;
    if !identifier(stem)
        || !filename.ends_with(".frx")
        || frm.parent() != frx.parent()
        || frm.file_stem() != frx.file_stem()
        || frm.extension().and_then(|n| n.to_str()) != Some("frm")
    {
        return Err(Error::format(
            "expected matching adjacent .frm and .frx files",
        ));
    }
    Ok((
        rebuild::load(frm, MAX_STREAM)?,
        rebuild::load(frx, MAX_FILE)?,
        filename.to_owned(),
    ))
}

fn read_pair(frm: &Path, frx: &Path, code_page: u16) -> Result<(Frame, Container)> {
    let (text, bytes, filename) = load_pair_bytes(frm, frx)?;
    pair(&decode(&text, code_page)?, &bytes, &filename)
}

pub fn read(frm: &Path, frx: &Path, code_page: u16) -> Result<String> {
    Ok(read_pair(frm, frx, code_page)?.0.code)
}

pub fn extract_code(frm: &Path, frx: &Path, code_page: u16, output: &Path) -> Result<()> {
    let code = read(frm, frx, code_page)?;
    rebuild::write_output(output, code.as_bytes())
}

/// Prepare a new designer from a supported adjacent FRM/FRX pair.
pub(crate) fn prepare_import(
    frm: &Path,
    frx: &Path,
    code_page: u16,
    name: &str,
) -> Result<forms::Snapshot> {
    let (frame, resources) = read_pair(frm, frx, code_page)?;
    import_frame(frame, resources, code_page, name)
}

fn import_frame(
    frame: Frame,
    mut resources: Container,
    code_page: u16,
    name: &str,
) -> Result<forms::Snapshot> {
    if frame.name != name {
        return Err(Error::format(
            "FRM filename and internal form identity differ",
        ));
    }
    let mut properties = frame.properties.clone();
    properties.remove("OleObjectBlob");
    // MS-OVBA 2.3.5.13 defines a default of zero for a newly initialized
    // designer's save counter; the external pair does not carry this value.
    properties.insert("TypeInfoVer".into(), "0".into());
    let bytes = internal_frame(&frame.name, &properties, code_page)?;
    resources
        .create_stream(Path::new("/").join(FRAME))?
        .write_all(&bytes)?;
    forms::capture_storage(
        &mut resources,
        Path::new("/"),
        name,
        name,
        code_page,
        &frame.code,
    )
}

fn internal_frame(name: &str, properties: &BTreeMap<String, String>, cp: u16) -> Result<Vec<u8>> {
    let mut text = format!(
        "VERSION 5.00\r\nBegin {{{}}} {} \r\n",
        CLSID.to_ascii_uppercase(),
        name
    );
    for key in [
        "Caption",
        "ClientHeight",
        "ClientLeft",
        "ClientTop",
        "ClientWidth",
        "ShowModal",
        "StartUpPosition",
        "TypeInfoVer",
    ] {
        if let Some(value) = properties.get(key) {
            text.push_str(&format!("   {key:<16} =   {value}\r\n"));
        }
    }
    text.push_str("End\r\n");
    let encoded = classfile::encoded(&text, cp)?;
    let checked = parse_frame(&decode(&encoded, cp)?)?;
    if &checked.properties != properties || checked.name != name || !checked.code.is_empty() {
        return Err(Error::format("VBFrame property verification failed"));
    }
    Ok(encoded)
}

/// Add a new UserForm directly from a conventional FRM/FRX pair to a compatible target.
pub fn add(
    template: &Path,
    frm: &Path,
    frx: &Path,
    code_page: u16,
    output: &Path,
) -> Result<crate::structure::Report> {
    crate::structure::add_vbe_form(template, frm, frx, code_page, output)
}

/// Replace an existing form's code and designer data with an adjacent FRM/FRX pair.
/// This conservative operation requires the same logical resource topology and
/// metadata. It does not create/remove controls' storage entries or new forms.
pub fn replace(
    template: &Path,
    name: &str,
    frm: &Path,
    frx: &Path,
    output: &Path,
) -> Result<usize> {
    let original = rebuild::load(template, MAX_FILE)?;
    let mut source = cfb::CompoundFile::open(Cursor::new(original.as_slice()))?;
    let project = crate::inspect_container(&mut source)?;
    let mut matches = project.sources.iter().enumerate().filter(|(_, s)| {
        s.kind == crate::Kind::Form && s.name.to_lowercase() == name.to_lowercase()
    });
    let (index, _) = matches
        .next()
        .ok_or_else(|| Error::format("UserForm not found"))?;
    if matches.next().is_some() {
        return Err(Error::format("ambiguous UserForm identity"));
    }
    let (replacement, edits) = prepare_replacement(&mut source, &project, index, frm, frx)?;
    drop(source);
    let replacements = |_: &crate::Project| Ok(BTreeMap::from([(index, replacement)]));
    let (rebuilt, _) = if edits.is_empty() {
        rebuild::serialize_source_bytes(original, replacements)?
    } else {
        rebuild::serialize_bytes(original, replacements)?
    };
    let output_bytes = apply_resource_edits(rebuilt, &edits)?;
    rebuild::write_output(output, &output_bytes)?;
    Ok(edits.len())
}

pub(crate) type ResourceEdits = BTreeMap<PathBuf, Vec<u8>>;

#[derive(Clone)]
pub(crate) enum NewEntry {
    Storage(&'static str),
    Stream(Vec<u8>),
}
pub(crate) type ContainerAdditions = BTreeMap<PathBuf, NewEntry>;

fn verify_new_entry<F: std::io::Read + std::io::Seek>(
    c: &mut cfb::CompoundFile<F>,
    path: &Path,
    expected: &NewEntry,
) -> Result<()> {
    let entry = c.entry(path)?;
    let valid = entry.state_bits() == 0
        && match expected {
            NewEntry::Storage(clsid) => entry.is_storage() && entry.clsid().to_string() == *clsid,
            NewEntry::Stream(bytes) => entry.is_stream() && read_stream(c, path)? == *bytes,
        };
    if !valid {
        return Err(Error::format("new container entry verification failed"));
    }
    Ok(())
}

pub(crate) fn apply_container_additions(
    bytes: Vec<u8>,
    adds: &ContainerAdditions,
) -> Result<Vec<u8>> {
    if adds.is_empty() {
        return Ok(bytes);
    }
    let mut before = cfb::CompoundFile::open(Cursor::new(bytes.as_slice()))?;
    let old = before
        .walk()
        .map(|e| {
            (
                e.path().to_path_buf(),
                (e.is_stream(), e.clsid().to_string(), e.state_bits()),
            )
        })
        .collect::<BTreeMap<_, _>>();
    if adds.keys().any(|path| old.contains_key(path)) {
        return Err(Error::format("new container entry already exists"));
    }
    let mut c = cfb::CompoundFile::open(Cursor::new(bytes.clone()))?;
    for (path, entry) in adds {
        match entry {
            NewEntry::Storage(clsid) => {
                c.create_storage(path)?;
                c.set_storage_clsid(
                    path,
                    clsid
                        .parse()
                        .map_err(|_| Error::format("invalid container CLSID"))?,
                )?;
            }
            NewEntry::Stream(data) => {
                c.create_stream(path)?.write_all(data)?;
            }
        }
    }
    c.flush()?;
    let result = c.into_inner().into_inner();
    if result.len() as u64 > MAX_FILE {
        return Err(Error::format("container size limit"));
    }
    let mut verified = cfb::CompoundFile::open(Cursor::new(result.as_slice()))?;
    if verified.walk().count() != old.len() + adds.len() {
        return Err(Error::format("unexpected container topology"));
    }
    for (path, metadata) in old {
        let entry = verified.entry(&path)?;
        if (
            entry.is_stream(),
            entry.clsid().to_string(),
            entry.state_bits(),
        ) != metadata
            || (entry.is_stream()
                && read_stream(&mut verified, &path)? != read_stream(&mut before, &path)?)
        {
            return Err(Error::format(
                "container insertion modified an existing entry",
            ));
        }
    }
    for (path, entry) in adds {
        verify_new_entry(&mut verified, path, entry)?;
    }
    drop(verified);
    Ok(result)
}

pub(crate) fn prepare_replacement<F: std::io::Read + std::io::Seek>(
    source: &mut cfb::CompoundFile<F>,
    project: &crate::Project,
    index: usize,
    frm: &Path,
    frx: &Path,
) -> Result<(String, ResourceEdits)> {
    let (frame, resources) = read_pair(frm, frx, project.directory.codepage)?;
    prepare_frame_replacement(source, project, index, frame, resources, &BTreeMap::new())
        .map(|(code, edits, _)| (code, edits))
}

/// The same checked replacement path for immutable in-memory sessions.
pub(crate) fn prepare_session_replacement<F: std::io::Read + std::io::Seek>(
    source: &mut cfb::CompoundFile<F>,
    project: &crate::Project,
    index: usize,
    session: &LayoutSession,
) -> Result<(String, ResourceEdits, ContainerAdditions)> {
    if session.code_page != project.directory.codepage {
        return Err(Error::format("form session code page differs from project"));
    }
    let (frame, resources) = pair(
        &decode(&session.frm, session.code_page)?,
        &session.frx,
        &session.filename,
    )?;
    prepare_frame_replacement(source, project, index, frame, resources, &session.additions)
}

fn prepare_frame_replacement<F: std::io::Read + std::io::Seek>(
    source: &mut cfb::CompoundFile<F>,
    project: &crate::Project,
    index: usize,
    frame: Frame,
    mut resources: Container,
    additions: &ContainerAdditions,
) -> Result<(String, ResourceEdits, ContainerAdditions)> {
    let module = project
        .sources
        .get(index)
        .filter(|s| s.kind == crate::Kind::Form)
        .ok_or_else(|| Error::format("UserForm index invalid"))?;
    let cp = project.directory.codepage;
    if frame.name != module.name {
        return Err(Error::format(
            "FRM must have the exact existing form identity",
        ));
    }
    let parent = project
        .storage
        .parent()
        .ok_or_else(|| Error::format("missing project root"))?;
    let candidate = parent.join(&project.directory.modules[index].stream);
    let entry = source.entry(&candidate)?;
    let root = entry.path().to_path_buf();
    if !entry.is_storage() || root.parent() != Some(parent) || root == project.storage {
        return Err(Error::format("invalid designer storage identity"));
    }
    let frame_path = root.join(FRAME);
    let old_frame_raw = read_stream(source, &frame_path)?;
    let old_frame = parse_frame(&decode(&old_frame_raw, cp)?)?;
    if old_frame.name != module.name
        || !old_frame.code.trim().is_empty()
        || old_frame.properties.contains_key("OleObjectBlob")
    {
        return Err(Error::format("unsupported template designer frame"));
    }

    // Canonical resource paths relative to designer root. The root CLSID is
    // normalized in the standalone FRX, but its original value is preserved in SWP.
    let mut mapped = BTreeMap::new();
    for (i, e) in source.walk_storage(&root)?.enumerate() {
        if i >= 8192 {
            return Err(Error::format("designer entry limit exceeded"));
        }
        let rel = e
            .path()
            .strip_prefix(&root)
            .map_err(|_| Error::format("designer entry outside root"))?;
        if rel == Path::new(FRAME) {
            continue;
        }
        let path = Path::new("/").join(rel);
        mapped.insert(path, e.path().to_path_buf());
    }
    let resource_paths = resources
        .walk()
        .map(|e| e.path().to_path_buf())
        .collect::<BTreeSet<_>>();
    let mut expected_paths = mapped.keys().cloned().collect::<BTreeSet<_>>();
    let mut project_additions = ContainerAdditions::new();
    for (path, entry) in additions {
        if !expected_paths.insert(path.clone()) {
            return Err(Error::format(
                "new designer resource overlaps existing resource",
            ));
        }
        verify_new_entry(&mut resources, path, entry)?;
        let rel = path
            .strip_prefix("/")
            .map_err(|_| Error::format("invalid new resource path"))?;
        project_additions.insert(root.join(rel), entry.clone());
    }
    if expected_paths.len() > 8192 || expected_paths != resource_paths {
        return Err(Error::format(
            "FRX topology differs from template; structural form edits are unsupported",
        ));
    }

    let mut edits = BTreeMap::new();
    for (relative, path) in mapped {
        let a = source.entry(&path)?;
        let b = resources.entry(&relative)?;
        let root_ok = relative == Path::new("/")
            && (a.clsid().to_string() == CLSID || a.clsid().to_string() == ZERO_CLSID);
        if a.is_stream() != b.is_stream()
            || a.state_bits() != b.state_bits()
            || (!root_ok && a.clsid() != b.clsid())
        {
            return Err(Error::format("FRX entry metadata differs from template"));
        }
        if a.is_stream() {
            let bytes = read_stream(&mut resources, &relative)?;
            if read_stream(source, &path)? != bytes {
                edits.insert(path, bytes);
            }
        }
    }

    let mut properties = frame.properties.clone();
    properties.remove("OleObjectBlob");
    if let Some(value) = old_frame.properties.get("TypeInfoVer") {
        properties.insert("TypeInfoVer".into(), value.clone());
    }
    if properties != old_frame.properties {
        let encoded = internal_frame(&frame.name, &properties, cp)?;
        edits.insert(frame_path, encoded);
    }
    let replacement = restore_template_attributes(&module.text, &frame.code)?;
    if edits.keys().any(|path| !path.starts_with(&root)) {
        return Err(Error::format("designer edit outside verified resource set"));
    }
    Ok((replacement, edits, project_additions))
}

pub(crate) fn apply_resource_edits(rebuilt: Vec<u8>, edits: &ResourceEdits) -> Result<Vec<u8>> {
    let output = rewrite_resource_streams(rebuilt, edits)?;
    if !edits.is_empty() {
        let mut verified = cfb::CompoundFile::open(Cursor::new(output.as_slice()))?;
        crate::inspect_container(&mut verified)?;
    }
    Ok(output)
}

fn rewrite_resource_streams(rebuilt: Vec<u8>, edits: &ResourceEdits) -> Result<Vec<u8>> {
    if edits.is_empty() {
        return Ok(rebuilt);
    }
    let mut copy = cfb::CompoundFile::open(Cursor::new(rebuilt.clone()))?;
    let expected_paths = rebuild::stream_paths(&copy);
    for (path, data) in edits {
        if !expected_paths.contains(path) {
            return Err(Error::format("designer edit outside verified resource set"));
        }
        rebuild::rewrite_stream(&mut copy, path, data)?;
    }
    copy.flush()?;
    let output_bytes = copy.into_inner().into_inner();
    if output_bytes.len() as u64 > MAX_FILE {
        return Err(Error::format("rebuilt file size limit exceeded"));
    }
    let mut verified = cfb::CompoundFile::open(Cursor::new(output_bytes.as_slice()))?;
    let mut before = cfb::CompoundFile::open(Cursor::new(rebuilt.as_slice()))?;
    if rebuild::stream_paths(&verified) != expected_paths {
        return Err(Error::format(
            "designer replacement changed stream topology",
        ));
    }
    for path in expected_paths {
        let expected = match edits.get(&path) {
            Some(data) => data.clone(),
            None => read_stream(&mut before, &path)?,
        };
        if read_stream(&mut verified, &path)? != expected {
            return Err(Error::format("designer replacement verification failed"));
        }
    }
    // Verify storage and stream identities/metadata, excluding timestamps and
    // physical allocation. No unrelated entry may appear or disappear.
    let inventory = |c: &cfb::CompoundFile<Cursor<&[u8]>>| {
        c.walk()
            .map(|e| {
                (
                    e.path().to_path_buf(),
                    (e.is_stream(), e.clsid().to_string(), e.state_bits()),
                )
            })
            .collect::<BTreeMap<_, _>>()
    };
    if inventory(&before) != inventory(&verified) {
        return Err(Error::format("designer replacement changed entry metadata"));
    }
    Ok(output_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_native_identifiers() {
        assert!(identifier("Dialog1"));
        assert!(identifier("Форма"));
        for bad in ["../Dialog", "NUL", "a:b", "a b", "1abc", ""] {
            assert!(!identifier(bad));
        }
    }
}

#[cfg(test)]
mod attribute_tests {
    use super::*;
    #[test]
    fn native_form_attributes_are_projected_and_restored_without_guessing() {
        let old = "Attribute VB_Name = \"Demo\"\r\nAttribute VB_Base = \"synthetic\"\r\nAttribute VB_GlobalNameSpace = False\r\nAttribute VB_TemplateDerived = False\r\nAttribute VB_Customizable = False\r\n\r\nOption Explicit\r\n";
        let external = external_code(old);
        assert!(!external.contains("VB_Base"));
        assert!(!external.contains("VB_TemplateDerived"));
        assert!(!external.contains("VB_Customizable"));
        assert_eq!(restore_template_attributes(old, &external).unwrap(), old);
        assert!(restore_template_attributes(old, &external.replace("False", "True")).is_err());
        assert!(restore_template_attributes(old, &old.replace("synthetic", "other")).is_err());
        let modified = external + "' comment\r\n";
        assert_eq!(
            restore_template_attributes(old, &modified).unwrap(),
            format!("{old}' comment\r\n")
        );
    }
}

fn preview_frame(frame: &Frame, f: &[u8], o: &[u8]) -> Result<crate::form_preview::FormPreview> {
    let g = geometry(frame)?;
    let caption = frame
        .properties
        .get("Caption")
        .and_then(|s| s.strip_prefix('"'))
        .and_then(|s| s.strip_suffix('"'))
        .map(|s| s.replace("\"\"", "\""))
        .unwrap_or_else(|| frame.name.clone());
    Ok(crate::form_preview::FormPreview {
        name: frame.name.clone(),
        caption,
        client_twips: [g[2] - GEOMETRY[2].1, g[3] - GEOMETRY[3].1],
        controls: crate::form_preview::controls(f, o)?,
    })
}

/// Inspect the explicit adjacent VBE pair without writing files or activating controls.
pub fn preview_pair(
    frm: &Path,
    frx: &Path,
    code_page: u16,
) -> Result<crate::form_preview::FormPreview> {
    let (frame, mut c) = read_pair(frm, frx, code_page)?;
    let f = read_stream(&mut c, Path::new("/f"))?;
    let o = read_stream(&mut c, Path::new("/o"))?;
    preview_frame(&frame, &f, &o)
}

/// Read the named UserForm from an existing standalone VBA project.
pub fn preview_project(project: &Path, name: &str) -> Result<crate::form_preview::FormPreview> {
    let s = forms::snapshot(project, name)?;
    let get = |key: &str| -> Result<&[u8]> {
        let entry = s
            .designer
            .entries
            .iter()
            .find(|e| e.path.len() == 1 && e.path[0].eq_ignore_ascii_case(key))
            .ok_or_else(|| Error::format("missing designer stream"))?;
        let file = entry
            .file
            .as_ref()
            .ok_or_else(|| Error::format("expected designer stream"))?;
        s.blobs
            .iter()
            .find(|(f, _)| f == file)
            .map(|(_, b)| b.as_slice())
            .ok_or_else(|| Error::format("missing designer blob"))
    };
    let frame = parse_frame(&decode(get(FRAME)?, s.designer.code_page)?)?;
    if frame.name != s.designer.module {
        return Err(Error::format("designer identity mismatch"));
    }
    preview_frame(&frame, get("f")?, get("o")?)
}

/// Read-only native container surface. Child positions are relative to the parent.
/// No host controls are activated, and opaque/unverified subtrees are not synthesized.
#[derive(Debug, PartialEq)]
pub struct ContainerPreview {
    pub size: [i32; 2],
    pub caption: Option<String>,
    pub children: Vec<ContainerChild>,
    pub page_labels: Vec<String>,
    pub tab_order: Vec<usize>,
}

#[derive(Debug, PartialEq)]
pub struct ContainerChild {
    pub control: crate::form_preview::Control,
    pub container: Option<Box<ContainerPreview>>,
    pub text_property: Option<crate::form_preview::TextProperty>,
    pub style: Option<crate::form_preview::StyleProperties>,
    pub tab_labels: Option<Vec<String>>,
}

fn parent_storage_name(id: u32) -> String {
    format!("i{id:02}")
}

fn load_container(
    c: &mut Container,
    path: &Path,
    class: u16,
    depth: usize,
    budget: &mut usize,
) -> Result<ContainerPreview> {
    use crate::form_preview as fp;
    if depth >= 8 || *budget == 0 {
        return Err(Error::format("nested preview limit"));
    }
    *budget -= 1;
    let expected_clsid = match class {
        14 => "6e182020-f460-11ce-9bcd-00aa00608e01",
        57 => "46e31370-3f7a-11ce-bed6-00aa00611080",
        7 => CLSID,
        _ => return Err(Error::format("unsupported parent class")),
    };
    let entry = c.entry(path)?;
    if !entry.is_storage() || entry.clsid().to_string() != expected_clsid {
        return Err(Error::format("embedded parent storage identity mismatch"));
    }
    let f = read_stream(c, &path.join("f"))?;
    let o = read_stream(c, &path.join("o"))?;
    let (size, caption) = fp::form_surface(&f)?;
    let controls = fp::controls(&f, &o)?;
    if controls.len() > *budget {
        return Err(Error::format("nested control count limit"));
    }
    *budget -= controls.len();
    let parents: BTreeMap<_, _> = fp::parent_sites(&f, &o)?.into_iter().collect();
    let mut children = Vec::new();
    let mut page_labels = Vec::new();
    if class == 57 {
        let tabs = fp::tab_labels(&f, &o)?;
        let mut tabstrips = tabs.into_iter().flatten();
        page_labels = tabstrips
            .next()
            .ok_or_else(|| Error::format("MultiPage TabStrip missing"))?;
        if tabstrips.next().is_some() {
            return Err(Error::format("ambiguous MultiPage TabStrip"));
        }
        let ids = fp::multipage_ids(&read_stream(c, &path.join("x"))?, page_labels.len())?;
        for (page, id) in ids.into_iter().enumerate() {
            let i = parents
                .iter()
                .find_map(|(&i, &v)| (v == id).then_some(i))
                .ok_or_else(|| Error::format("MultiPage page site missing"))?;
            let control = controls[i].clone();
            if control.class_index != 7 {
                return Err(Error::format("MultiPage child class mismatch"));
            }
            let mut container =
                load_container(c, &path.join(parent_storage_name(id)), 7, depth + 1, budget)?;
            container.caption = Some(page_labels[page].clone());
            children.push(ContainerChild {
                control,
                container: Some(Box::new(container)),
                text_property: None,
                style: None,
                tab_labels: None,
            });
        }
    } else {
        let properties = fp::text_properties(&f, &o).unwrap_or_default();
        let styles = fp::style_properties(&f, &o).unwrap_or_default();
        let tabs = fp::tab_labels(&f, &o)?;
        for (i, control) in controls.into_iter().enumerate() {
            let container = parents.get(&i).and_then(|id| {
                load_container(
                    c,
                    &path.join(parent_storage_name(*id)),
                    control.class_index,
                    depth + 1,
                    budget,
                )
                .ok()
                .map(Box::new)
            });
            children.push(ContainerChild {
                control,
                container,
                text_property: properties.get(i).copied().flatten(),
                style: styles.get(i).cloned().flatten(),
                tab_labels: tabs.get(i).cloned().flatten(),
            });
        }
    }
    let tab_order = if class == 57 {
        Vec::new()
    } else {
        fp::tab_order(&f, &o).unwrap_or_default()
    };
    Ok(ContainerPreview {
        size,
        caption,
        children,
        page_labels,
        tab_order,
    })
}

fn generated_parent(
    kind: crate::form_preview::ToolboxControl,
    id: u32,
    name: &str,
    size: [i32; 2],
) -> Result<ContainerAdditions> {
    use crate::form_preview::{self as fp, ToolboxControl as T};
    let root = Path::new("/").join(parent_storage_name(id));
    let mut entries = ContainerAdditions::new();
    let (clsid, display) = match kind {
        T::Frame => (
            "6e182020-f460-11ce-9bcd-00aa00608e01",
            "Microsoft Forms 2.0 Frame",
        ),
        T::MultiPage => (
            "46e31370-3f7a-11ce-bed6-00aa00611080",
            "Microsoft Forms 2.0 MultiPage",
        ),
        _ => return Err(Error::format("not a parent control")),
    };
    fn put_comp(entries: &mut ContainerAdditions, path: &Path, name: &str) {
        let mut b = vec![0; 28];
        b.extend(((name.len() + 1) as u32).to_le_bytes());
        b.extend(name.as_bytes());
        b.push(0);
        b.extend(0u32.to_le_bytes());
        entries.insert(path.join("\u{1}CompObj"), NewEntry::Stream(b));
    }
    entries.insert(root.clone(), NewEntry::Storage(clsid));
    put_comp(&mut entries, &root, display);
    let (f, o) = if kind == T::Frame {
        (
            fp::parent_form_stream(size, Some(name), id, &[])?,
            Vec::new(),
        )
    } else {
        let (f, o, x) = fp::multipage_streams(id, size)?;
        entries.insert(root.join("x"), NewEntry::Stream(x));
        for page_id in [id + 2, id + 3] {
            let path = root.join(parent_storage_name(page_id));
            entries.insert(path.clone(), NewEntry::Storage(CLSID));
            put_comp(&mut entries, &path, "Microsoft Forms 2.0 Form");
            entries.insert(
                path.join("f"),
                NewEntry::Stream(fp::parent_form_stream(size, None, page_id, &[])?),
            );
            entries.insert(path.join("o"), NewEntry::Stream(Vec::new()));
        }
        (f, o)
    };
    entries.insert(root.join("f"), NewEntry::Stream(f));
    entries.insert(root.join("o"), NewEntry::Stream(o));
    Ok(entries)
}

fn supported_resources(
    c: &mut Container,
    f: &[u8],
    o: &[u8],
    preview: &crate::form_preview::FormPreview,
    containers: &BTreeMap<usize, ContainerPreview>,
) -> Result<bool> {
    use crate::form_preview as fp;
    let high = fp::max_control_id(f, o)?;
    let mut ids = fp::structure_ids(f, o)?
        .into_iter()
        .collect::<BTreeSet<_>>();
    let mut names = preview
        .controls
        .iter()
        .map(|c| c.name.to_ascii_lowercase())
        .collect::<BTreeSet<_>>();
    let mut paths = BTreeSet::from([PathBuf::from("/"), PathBuf::from("/f"), PathBuf::from("/o")]);
    if c.entry("/\u{1}CompObj").is_ok() {
        paths.insert(PathBuf::from("/\u{1}CompObj"));
    }
    for (index, id) in fp::parent_sites(f, o)? {
        let Some(container) = containers.get(&index) else {
            return Ok(false);
        };
        let control = &preview.controls[index];
        let kind = match control.class_index {
            14 => fp::ToolboxControl::Frame,
            57 => fp::ToolboxControl::MultiPage,
            _ => return Ok(false),
        };
        let root = Path::new("/").join(parent_storage_name(id));
        let leaves = if kind == fp::ToolboxControl::Frame {
            vec![(root, id, container)]
        } else {
            if id > high.saturating_sub(3) || container.children.len() != 2 {
                return Ok(false);
            }
            for extra in [id + 1, id + 2, id + 3] {
                if !ids.insert(extra) {
                    return Ok(false);
                }
            }
            let mut leaves = Vec::new();
            for (page, child) in container.children.iter().enumerate() {
                let Some(surface) = child.container.as_deref() else {
                    return Ok(false);
                };
                if !names.insert(child.control.name.to_ascii_lowercase()) {
                    return Ok(false);
                }
                let page_id = id + 2 + page as u32;
                leaves.push((root.join(parent_storage_name(page_id)), page_id, surface));
            }
            leaves
        };
        // Require exact generated container metadata and all opaque resources. Only
        // the verified leaf f/o streams may differ from the empty generated subtree.
        let generated = generated_parent(kind, id, &control.name, container.size)?;
        for (path, entry) in generated {
            let leaf_stream = leaves
                .iter()
                .any(|(leaf, _, _)| path == leaf.join("f") || path == leaf.join("o"));
            if leaf_stream {
                let actual = c.entry(&path)?;
                if !actual.is_stream() || actual.state_bits() != 0 {
                    return Ok(false);
                }
            } else if verify_new_entry(c, &path, &entry).is_err() {
                return Ok(false);
            }
            if !paths.insert(path) {
                return Ok(false);
            }
        }
        for (leaf, minimum, surface) in leaves {
            let lf = read_stream(c, &leaf.join("f"))?;
            let lo = read_stream(c, &leaf.join("o"))?;
            let caption = (kind == fp::ToolboxControl::Frame).then_some(control.name.as_str());
            let empty = fp::parent_form_stream(container.size, caption, minimum, &[])?;
            if fp::max_control_id(&lf, &lo)? > high {
                return Ok(false);
            }
            for child_id in fp::generated_leaf_ids(&lf, &lo, &empty, minimum)? {
                if child_id > high || !ids.insert(child_id) {
                    return Ok(false);
                }
            }
            for child in &surface.children {
                if child.container.is_some()
                    || !names.insert(child.control.name.to_ascii_lowercase())
                {
                    return Ok(false);
                }
            }
        }
    }
    Ok(c.walk()
        .map(|e| e.path().to_path_buf())
        .collect::<BTreeSet<_>>()
        == paths)
}

fn container_previews(
    c: &mut Container,
    f: &[u8],
    o: &[u8],
) -> Result<BTreeMap<usize, ContainerPreview>> {
    let controls = crate::form_preview::controls(f, o)?;
    let mut result = BTreeMap::new();
    let mut budget = 2048usize;
    for (index, id) in crate::form_preview::parent_sites(f, o)? {
        let path = Path::new("/").join(parent_storage_name(id));
        if let Ok(preview) = load_container(c, &path, controls[index].class_index, 0, &mut budget) {
            result.insert(index, preview);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod container_preview_tests {
    use super::*;
    use crate::form_preview::{self, StructureEdit, ToolboxControl};

    fn parent_form(class: u16, id: u32) -> Vec<u8> {
        let mut f = form_preview::blank_form_stream([6000, 4000]).unwrap();
        f[8..12].copy_from_slice(&id.to_le_bytes());
        f.truncate(f.len() - 8);
        let mut site = Vec::new();
        site.extend(0x1d5u32.to_le_bytes());
        site.extend(0x80000006u32.to_le_bytes());
        site.extend(id.to_le_bytes());
        site.extend(0x40023u32.to_le_bytes());
        site.extend(0u16.to_le_bytes()); // TabIndex
        site.extend(class.to_le_bytes());
        site.extend(b"Parent");
        site.extend([0, 0]);
        site.extend(200i32.to_le_bytes());
        site.extend(300i32.to_le_bytes());
        let mut sites = vec![0, 1, 0, 0, 0, 0];
        sites.extend((site.len() as u16).to_le_bytes());
        sites.extend(site);
        f.extend(1u32.to_le_bytes());
        f.extend((sites.len() as u32).to_le_bytes());
        f.extend(sites);
        f
    }

    #[test]
    fn native_frame_preview_maps_site_id_to_storage_and_children() {
        let f = parent_form(14, 1);
        let blank = form_preview::blank_form_stream([3000, 2000]).unwrap();
        let (child_f, child_o, _) = form_preview::edit_structure(
            &blank,
            &[],
            &StructureEdit::Add {
                kind: ToolboxControl::Label,
                name: "Label1".into(),
                position: [20, 40],
                size: [800, 200],
            },
        )
        .unwrap();
        let mut c =
            cfb::CompoundFile::create_with_version(cfb::Version::V3, Cursor::new(Vec::new()))
                .unwrap();
        c.create_storage("/i01").unwrap();
        c.set_storage_clsid(
            "/i01",
            "6e182020-f460-11ce-9bcd-00aa00608e01".parse().unwrap(),
        )
        .unwrap();
        c.create_stream("/i01/f")
            .unwrap()
            .write_all(&child_f)
            .unwrap();
        c.create_stream("/i01/o")
            .unwrap()
            .write_all(&child_o)
            .unwrap();
        let containers = container_previews(&mut c, &f, &[]).unwrap();
        let frame = &containers[&0];
        assert_eq!(frame.children.len(), 1);
        assert_eq!(frame.children[0].control.caption.as_deref(), Some("Label1"));
        assert_eq!(frame.size, [5292, 3528]);
        // An unrelated storage CLSID must not be interpreted as a Frame.
        c.set_storage_clsid("/i01", CLSID.parse().unwrap()).unwrap();
        assert!(container_previews(&mut c, &f, &[]).unwrap().is_empty());
    }
}

/// Immutable form-pair snapshot for an editing session. The source paths are never
/// reopened on save, so changes to the on-disk input cannot redirect staged edits.
/// Root index and optional zero-based MultiPage page index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContainerTarget {
    pub root: usize,
    pub page: Option<usize>,
}

pub enum NestedEdit {
    Structure(crate::form_preview::StructureEdit),
    Geometry(crate::form_preview::GeometryEdit),
    TabOrder(Vec<usize>),
    Style {
        index: usize,
        style: crate::form_preview::StyleProperties,
    },
    Text {
        index: usize,
        property: crate::form_preview::TextProperty,
        value: String,
    },
}

pub struct LayoutSession {
    frm: Vec<u8>,
    frx: Vec<u8>,
    filename: String,
    code_page: u16,
    preview: crate::form_preview::FormPreview,
    structural: bool,
    properties: Vec<Option<crate::form_preview::TextProperty>>,
    styles: Vec<Option<crate::form_preview::StyleProperties>>,
    tab_labels: Vec<Option<Vec<String>>>,
    tab_order: Vec<usize>,
    containers: BTreeMap<usize, ContainerPreview>,
    additions: ContainerAdditions,
}

impl LayoutSession {
    /// Experimental source-only UserForm. The wrapper is empirical; no host acceptance
    /// or execution is implied. All components are generated from documented records.
    pub fn blank(
        name: &str,
        caption: &str,
        client_twips: [i32; 2],
        modal: bool,
        code_page: u16,
    ) -> Result<Self> {
        if !identifier(name)
            || !name.is_ascii()
            || caption.encode_utf16().count() > 128
            || caption.chars().any(|c| c.is_control() || c == '"')
        {
            return Err(Error::format("invalid form name or caption"));
        }
        let f = crate::form_preview::blank_form_stream(client_twips)?;
        let filename = format!("{name}.frx");
        let text = format!(
            "VERSION 5.00\r\nBegin {{{CLSID}}} {name}\r\n   Caption = \"{caption}\"\r\n   ClientHeight = {}\r\n   ClientLeft = 120\r\n   ClientTop = 465\r\n   ClientWidth = {}\r\n   OleObjectBlob = \"{filename}\":0000\r\n   ShowModal = {}\r\n   StartUpPosition = 1\r\nEnd\r\nAttribute VB_Name = \"{name}\"\r\nAttribute VB_GlobalNameSpace = False\r\nAttribute VB_Creatable = False\r\nAttribute VB_PredeclaredId = True\r\nAttribute VB_Exposed = False\r\nOption Explicit\r\n",
            client_twips[1],
            client_twips[0],
            if modal { "-1" } else { "0" }
        );
        let frm = classfile::encoded(&text, code_page)?;
        let frame = parse_frame(&decode(&frm, code_page)?)?;
        // MS-OLEDS 2.3.7/2.3.8: reserved header, ANSI display name,
        // zero clipboard marker. Optional extensions omitted.
        let mut comp = vec![0; 28];
        let display = b"Microsoft Forms 2.0 Form\0";
        comp.extend((display.len() as u32).to_le_bytes());
        comp.extend(display);
        comp.extend(0u32.to_le_bytes());
        let mut c =
            cfb::CompoundFile::create_with_version(cfb::Version::V3, Cursor::new(Vec::new()))?;
        c.set_storage_clsid(
            "/",
            CLSID.parse().map_err(|_| Error::format("invalid CLSID"))?,
        )?;
        c.create_stream("/f")?.write_all(&f)?;
        c.create_stream("/o")?;
        c.create_stream("/\u{1}CompObj")?.write_all(&comp)?;
        c.flush()?;
        let raw = c.into_inner().into_inner();
        let mut frx = PREFIX.to_vec();
        frx.extend((raw.len() as u32).to_le_bytes());
        for v in geometry(&frame)? {
            frx.extend(v.to_le_bytes());
        }
        frx.extend(raw);
        let session = Self::new(frm, frx, filename, code_page)?;
        if !session.structural
            || !session.preview.controls.is_empty()
            || session.preview.client_twips != client_twips
            || session.preview.caption != caption
        {
            return Err(Error::format("blank form verification failed"));
        }
        Ok(session)
    }

    pub fn from_pair(frm: &Path, frx: &Path, code_page: u16) -> Result<Self> {
        let (frm, frx, filename) = load_pair_bytes(frm, frx)?;
        Self::new(frm, frx, filename, code_page)
    }

    pub fn from_project(project: &Path, name: &str) -> Result<Self> {
        Self::from_snapshot(forms::snapshot(project, name)?)
    }

    pub(crate) fn from_snapshot(snapshot: forms::Snapshot) -> Result<Self> {
        let (frm, frx) = render_pair(&snapshot)?;
        Self::new(
            frm,
            frx,
            format!("{}.frx", snapshot.designer.module),
            snapshot.designer.code_page,
        )
    }

    fn new(frm: Vec<u8>, frx: Vec<u8>, filename: String, code_page: u16) -> Result<Self> {
        let (frame, mut c) = pair(&decode(&frm, code_page)?, &frx, &filename)?;
        let f = read_stream(&mut c, Path::new("/f"))?;
        let o = read_stream(&mut c, Path::new("/o"))?;
        let preview = preview_frame(&frame, &f, &o)?;
        let containers = container_previews(&mut c, &f, &o)?;
        let structural = crate::form_preview::structure_supported(&f, &o)
            && supported_resources(&mut c, &f, &o, &preview, &containers).unwrap_or(false);
        if !identifier(&preview.name) || filename != format!("{}.frx", preview.name) {
            return Err(Error::format("form pair identity differs from filename"));
        }
        let properties = if structural {
            crate::form_preview::text_properties(&f, &o)?
        } else {
            Vec::new()
        };
        let styles = if structural {
            crate::form_preview::style_properties(&f, &o)?
        } else {
            Vec::new()
        };
        let tab_labels = crate::form_preview::tab_labels(&f, &o)?;
        let tab_order = if structural {
            crate::form_preview::tab_order(&f, &o)?
        } else {
            Vec::new()
        };
        Ok(Self {
            frm,
            frx,
            filename,
            code_page,
            preview,
            structural,
            properties,
            styles,
            tab_labels,
            tab_order,
            containers,
            additions: BTreeMap::new(),
        })
    }

    /// Editable VBA body, excluding the FRM designer and immutable module attributes.
    pub fn code_body(&self) -> Result<String> {
        let frame = parse_frame(&decode(&self.frm, self.code_page)?)?;
        Ok(attribute_header(&frame.code).1.replace("\r\n", "\n"))
    }

    /// Stage VBA text without modifying the designer/resource bytes or module attributes.
    /// This validates container identity and encoding, not VBA syntax or runtime behavior.
    pub fn stage_code(&self, body: &str) -> Result<Self> {
        if body.len() > 512 * 1024
            || body
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
            || body.lines().any(|line| {
                let key = line.trim_start().to_ascii_lowercase();
                key.starts_with("attribute vb_")
                    && !key.split('=').next().unwrap_or("").contains('.')
            })
        {
            return Err(Error::format(
                "unsupported form code size, control character or module attribute",
            ));
        }
        let text = rebuild::normalize(&decode(&self.frm, self.code_page)?);
        let frame = parse_frame(&text)?;
        let (header, _) = attribute_header(&frame.code);
        let prefix = text
            .strip_suffix(&frame.code)
            .ok_or_else(|| Error::format("form code boundary mismatch"))?;
        let body = rebuild::normalize(body);
        let frm = classfile::encoded(&format!("{prefix}{header}{body}"), self.code_page)?;
        let mut next = Self::new(frm, self.frx.clone(), self.filename.clone(), self.code_page)?;
        next.additions = self.additions.clone();
        if next.preview != self.preview
            || next.structural != self.structural
            || next.code_body()? != body.replace("\r\n", "\n")
        {
            return Err(Error::format("staged VBA body verification failed"));
        }
        Ok(next)
    }

    pub(crate) fn code_page(&self) -> u16 {
        self.code_page
    }
    pub(crate) fn import_snapshot(&self) -> Result<forms::Snapshot> {
        let (frame, resources) = pair(
            &decode(&self.frm, self.code_page)?,
            &self.frx,
            &self.filename,
        )?;
        import_frame(frame, resources, self.code_page, &self.preview.name)
    }

    pub fn preview(&self) -> &crate::form_preview::FormPreview {
        &self.preview
    }

    pub fn tab_labels(&self, index: usize) -> Option<&[String]> {
        self.tab_labels.get(index)?.as_deref()
    }

    pub fn tab_order(&self) -> &[usize] {
        &self.tab_order
    }

    pub fn stage_tab_order(&self, order: &[usize]) -> Result<Self> {
        if !self.structural {
            return Err(Error::format("tab order unavailable for this form"));
        }
        let (_, mut c) = pair(
            &decode(&self.frm, self.code_page)?,
            &self.frx,
            &self.filename,
        )?;
        let f = read_stream(&mut c, Path::new("/f"))?;
        let o = read_stream(&mut c, Path::new("/o"))?;
        drop(c);
        let nf = crate::form_preview::edit_tab_order(&f, &o, order)?;
        let stage = self.stage_pair(BTreeMap::from([(PathBuf::from("/f"), nf)]), &self.preview)?;
        if stage.tab_order() != order {
            return Err(Error::format("staged tab order differs"));
        }
        Ok(stage)
    }

    pub fn container(&self, index: usize) -> Option<&ContainerPreview> {
        self.containers.get(&index)
    }

    /// Save a new adjacent pair in a directory that must not exist. Only persisted
    /// position and size fields are rewritten, with unchanged VBA text and logical
    /// resource inventory verified before any output is created.
    pub fn save(&self, edits: &[crate::form_preview::GeometryEdit], out: &Path) -> Result<()> {
        self.stage_geometry(edits)?.write_new(out)
    }
    pub fn stage_geometry(&self, edits: &[crate::form_preview::GeometryEdit]) -> Result<Self> {
        let text = decode(&self.frm, self.code_page)?;
        let (_, mut c) = pair(&text, &self.frx, &self.filename)?;
        let f = read_stream(&mut c, Path::new("/f"))?;
        let o = read_stream(&mut c, Path::new("/o"))?;
        drop(c);
        let (f_new, o_new) = crate::form_preview::edit_streams(&f, &o, edits)?;
        let mut expected = self.preview.clone();
        for edit in edits {
            expected.controls[edit.index].position = Some(edit.position);
            expected.controls[edit.index].size = Some(edit.size);
        }
        let mut changes = ResourceEdits::new();
        if f != f_new {
            changes.insert(PathBuf::from("/f"), f_new);
        }
        if o != o_new {
            changes.insert(PathBuf::from("/o"), o_new);
        }
        if changes.is_empty() {
            return Err(Error::format("no changed geometry"));
        }
        self.stage_pair(changes, &expected)
    }

    pub(crate) fn same_layout(&self, other: &Self) -> bool {
        self.preview == other.preview
            && self.containers == other.containers
            && self.tab_labels == other.tab_labels
            && self.tab_order == other.tab_order
            && self.styles == other.styles
    }

    pub fn nested_surface(&self, target: ContainerTarget) -> Option<&ContainerPreview> {
        let container = self.container(target.root)?;
        match target.page {
            None if container.page_labels.is_empty() => Some(container),
            Some(page) if !container.page_labels.is_empty() => {
                container.children.get(page)?.container.as_deref()
            }
            _ => None,
        }
    }

    /// Check the entire form namespace, including the displayed children of native containers.
    pub fn contains_control_name(&self, name: &str) -> bool {
        fn contains(surface: &ContainerPreview, name: &str) -> bool {
            surface.children.iter().any(|child| {
                child.control.name.eq_ignore_ascii_case(name)
                    || child
                        .container
                        .as_deref()
                        .is_some_and(|inner| contains(inner, name))
            })
        }
        self.preview
            .controls
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(name))
            || self
                .containers
                .values()
                .any(|surface| contains(surface, name))
    }

    /// Snapshot a verified leaf on the root or a generated container surface.
    pub fn copy_control(
        &self,
        target: Option<ContainerTarget>,
        index: usize,
    ) -> Result<crate::form_preview::ControlClipboard> {
        use crate::form_preview as fp;
        if !self.structural {
            return Err(Error::format("clipboard unavailable for this form"));
        }
        let (_, mut c) = pair(
            &decode(&self.frm, self.code_page)?,
            &self.frx,
            &self.filename,
        )?;
        let f = read_stream(&mut c, Path::new("/f"))?;
        let o = read_stream(&mut c, Path::new("/o"))?;
        let Some(target) = target else {
            return fp::copy_leaf(&f, &o, index);
        };
        self.nested_surface(target)
            .ok_or_else(|| Error::format("invalid container target"))?;
        let id = fp::parent_sites(&f, &o)?
            .into_iter()
            .find_map(|(i, id)| (i == target.root).then_some(id))
            .ok_or_else(|| Error::format("missing container site"))?;
        let mut path = Path::new("/").join(parent_storage_name(id));
        if let Some(page) = target.page {
            let page_ids = fp::multipage_ids(
                &read_stream(&mut c, &path.join("x"))?,
                self.container(target.root).unwrap().page_labels.len(),
            )?;
            path = path.join(parent_storage_name(
                *page_ids
                    .get(page)
                    .ok_or_else(|| Error::format("invalid page index"))?,
            ));
        }
        let lf = read_stream(&mut c, &path.join("f"))?;
        let lo = read_stream(&mut c, &path.join("o"))?;
        fp::copy_leaf(&lf, &lo, index)
    }

    /// Staged edits to a generated Frame or Page leaf. The root's global ID
    /// high-water mark prevents collisions across separate MSForms storages.
    pub fn stage_nested(&self, target: ContainerTarget, edit: &NestedEdit) -> Result<Self> {
        use crate::form_preview::{self as fp, StructureEdit};
        if !self.structural {
            return Err(Error::format("nested edits unavailable for this form"));
        }
        let surface = self
            .nested_surface(target)
            .ok_or_else(|| Error::format("invalid container target"))?;
        let (frame, mut c) = pair(
            &decode(&self.frm, self.code_page)?,
            &self.frx,
            &self.filename,
        )?;
        let mut f = read_stream(&mut c, Path::new("/f"))?;
        let o = read_stream(&mut c, Path::new("/o"))?;
        let id = fp::parent_sites(&f, &o)?
            .into_iter()
            .find_map(|(i, id)| (i == target.root).then_some(id))
            .ok_or_else(|| Error::format("missing container site"))?;
        let mut path = Path::new("/").join(parent_storage_name(id));
        if let Some(page) = target.page {
            let page_ids = fp::multipage_ids(
                &read_stream(&mut c, &path.join("x"))?,
                self.container(target.root).unwrap().page_labels.len(),
            )?;
            path = path.join(parent_storage_name(
                *page_ids
                    .get(page)
                    .ok_or_else(|| Error::format("invalid page index"))?,
            ));
        }
        let mut lf = read_stream(&mut c, &path.join("f"))?;
        let lo = read_stream(&mut c, &path.join("o"))?;
        let (nf, no, expected) = match edit {
            NestedEdit::Structure(edit) => {
                let name = match edit {
                    StructureEdit::Add { kind, name, .. } => {
                        if kind.is_parent() || self.contains_control_name(name) {
                            return Err(Error::format(
                                "nested parent type or duplicate control name",
                            ));
                        }
                        name
                    }
                    StructureEdit::Duplicate { name, .. } | StructureEdit::Paste { name, .. } => {
                        if self.contains_control_name(name) {
                            return Err(Error::format("duplicate control name"));
                        }
                        name
                    }
                    StructureEdit::Remove { index } => {
                        &surface
                            .children
                            .get(*index)
                            .ok_or_else(|| Error::format("unknown child index"))?
                            .control
                            .name
                    }
                };
                if name.eq_ignore_ascii_case(&frame.name)
                    || frame
                        .code
                        .to_ascii_lowercase()
                        .contains(&name.to_ascii_lowercase())
                {
                    return Err(Error::format(
                        "control name occurs in form code or equals form name",
                    ));
                }
                let adding = matches!(
                    edit,
                    StructureEdit::Add { .. }
                        | StructureEdit::Duplicate { .. }
                        | StructureEdit::Paste { .. }
                );
                if adding {
                    let high = fp::max_control_id(&f, &o)?;
                    fp::set_max_control_id(&mut lf, &lo, high)?;
                }
                let (nf, no, controls) = fp::edit_structure(&lf, &lo, edit)?;
                if adding {
                    fp::set_max_control_id(&mut f, &o, fp::max_control_id(&nf, &no)?)?;
                }
                (nf, no, controls)
            }
            NestedEdit::Geometry(edit) => {
                let (nf, no) = fp::edit_streams(&lf, &lo, std::slice::from_ref(edit))?;
                let mut controls = surface
                    .children
                    .iter()
                    .map(|c| c.control.clone())
                    .collect::<Vec<_>>();
                let c = controls
                    .get_mut(edit.index)
                    .ok_or_else(|| Error::format("unknown child index"))?;
                c.position = Some(edit.position);
                c.size = Some(edit.size);
                (nf, no, controls)
            }
            NestedEdit::TabOrder(order) => {
                let nf = fp::edit_tab_order(&lf, &lo, order)?;
                let controls = surface.children.iter().map(|c| c.control.clone()).collect();
                (nf, lo, controls)
            }
            NestedEdit::Style { index, style } => {
                let (nf, no) = fp::edit_style(&lf, &lo, *index, style)?;
                let controls = surface.children.iter().map(|c| c.control.clone()).collect();
                (nf, no, controls)
            }
            NestedEdit::Text {
                index,
                property,
                value,
            } => fp::edit_text(&lf, &lo, *index, *property, value)?,
        };
        let changes = BTreeMap::from([
            (PathBuf::from("/f"), f),
            (path.join("f"), nf),
            (path.join("o"), no),
        ]);
        let stage = self.stage_pair(changes, &self.preview)?;
        let after = stage
            .nested_surface(target)
            .ok_or_else(|| Error::format("edited container missing"))?;
        if after
            .children
            .iter()
            .map(|c| &c.control)
            .ne(expected.iter())
        {
            return Err(Error::format("nested edit verification failed"));
        }
        if matches!(edit, NestedEdit::TabOrder(order) if &after.tab_order != order) {
            return Err(Error::format("nested tab order verification failed"));
        }
        if matches!(edit, NestedEdit::Style { index, style }
            if after.children.get(*index).and_then(|c| c.style.as_ref()) != Some(style))
        {
            return Err(Error::format("nested style verification failed"));
        }
        Ok(stage)
    }

    pub fn structure_supported(&self) -> bool {
        self.structural
    }

    /// One structural operation per new pair. VBA source is never edited. Form-local
    /// code references are rejected conservatively; other modules require review.
    pub fn save_structure(
        &self,
        edit: &crate::form_preview::StructureEdit,
        out: &Path,
    ) -> Result<()> {
        self.stage_structure(edit)?.write_new(out)
    }
    pub fn stage_structure(&self, edit: &crate::form_preview::StructureEdit) -> Result<Self> {
        use crate::form_preview::StructureEdit;
        if !self.structural {
            return Err(Error::format("structural edits unavailable for this form"));
        }
        let text = decode(&self.frm, self.code_page)?;
        let (frame, mut c) = pair(&text, &self.frx, &self.filename)?;
        let name = match edit {
            StructureEdit::Add { name, .. }
            | StructureEdit::Duplicate { name, .. }
            | StructureEdit::Paste { name, .. } => {
                if self.contains_control_name(name) {
                    return Err(Error::format("duplicate control name"));
                }
                name
            }
            StructureEdit::Remove { index } => {
                &self
                    .preview
                    .controls
                    .get(*index)
                    .ok_or_else(|| Error::format("unknown control"))?
                    .name
            }
        };
        if name.eq_ignore_ascii_case(&frame.name)
            || frame
                .code
                .to_ascii_lowercase()
                .contains(&name.to_ascii_lowercase())
        {
            return Err(Error::format(
                "control name occurs in form code or equals form name; review references manually",
            ));
        }
        let f = read_stream(&mut c, Path::new("/f"))?;
        let o = read_stream(&mut c, Path::new("/o"))?;
        drop(c);
        let additions = match edit {
            StructureEdit::Add {
                kind, name, size, ..
            } if kind.is_parent() => generated_parent(
                *kind,
                crate::form_preview::next_parent_id(&f, &o)?,
                name,
                *size,
            )?,
            _ => ContainerAdditions::new(),
        };
        let (nf, no, controls) = crate::form_preview::edit_structure(&f, &o, edit)?;
        let mut expected = self.preview.clone();
        expected.controls = controls;
        let mut changes = ResourceEdits::new();
        changes.insert(PathBuf::from("/f"), nf);
        changes.insert(PathBuf::from("/o"), no);
        self.stage_pair_with_additions(changes, &expected, additions)
    }

    pub fn text_property(&self, index: usize) -> Option<crate::form_preview::TextProperty> {
        self.properties.get(index).copied().flatten()
    }

    /// Save a single text property into a new pair without modifying VBA code.
    pub fn save_text(
        &self,
        index: usize,
        property: crate::form_preview::TextProperty,
        value: &str,
        out: &Path,
    ) -> Result<()> {
        self.stage_text(index, property, value)?.write_new(out)
    }
    pub fn stage_text(
        &self,
        index: usize,
        property: crate::form_preview::TextProperty,
        value: &str,
    ) -> Result<Self> {
        if self.text_property(index) != Some(property) {
            return Err(Error::format("text property unavailable for this control"));
        }
        let text = decode(&self.frm, self.code_page)?;
        let (_, mut c) = pair(&text, &self.frx, &self.filename)?;
        let f = read_stream(&mut c, Path::new("/f"))?;
        let o = read_stream(&mut c, Path::new("/o"))?;
        drop(c);
        let (nf, no, controls) = crate::form_preview::edit_text(&f, &o, index, property, value)?;
        let mut expected = self.preview.clone();
        expected.controls = controls;
        let mut changes = ResourceEdits::new();
        changes.insert(PathBuf::from("/f"), nf);
        changes.insert(PathBuf::from("/o"), no);
        self.stage_pair(changes, &expected)
    }

    pub fn style(&self, index: usize) -> Option<&crate::form_preview::StyleProperties> {
        self.styles.get(index).and_then(Option::as_ref)
    }

    /// Save a verified appearance and tab-order edit, keeping the FRM bytes.
    pub fn save_style(
        &self,
        index: usize,
        style: &crate::form_preview::StyleProperties,
        out: &Path,
    ) -> Result<()> {
        self.stage_style(index, style)?.write_new(out)
    }
    pub fn stage_style(
        &self,
        index: usize,
        style: &crate::form_preview::StyleProperties,
    ) -> Result<Self> {
        if self.style(index).is_none() {
            return Err(Error::format("style unavailable for this control"));
        }
        let text = decode(&self.frm, self.code_page)?;
        let (_, mut c) = pair(&text, &self.frx, &self.filename)?;
        let f = read_stream(&mut c, Path::new("/f"))?;
        let o = read_stream(&mut c, Path::new("/o"))?;
        drop(c);
        let (nf, no) = crate::form_preview::edit_style(&f, &o, index, style)?;
        let mut changes = ResourceEdits::new();
        if nf != f {
            changes.insert(PathBuf::from("/f"), nf);
        }
        if no != o {
            changes.insert(PathBuf::from("/o"), no);
        }
        self.stage_pair(changes, &self.preview)
    }

    /// Rebuild and reparse entirely in memory. An invalid edit cannot modify
    /// either the previous session or the source files.
    fn stage_pair(
        &self,
        changes: ResourceEdits,
        expected: &crate::form_preview::FormPreview,
    ) -> Result<Self> {
        self.stage_pair_with_additions(changes, expected, ContainerAdditions::new())
    }

    fn stage_pair_with_additions(
        &self,
        changes: ResourceEdits,
        expected: &crate::form_preview::FormPreview,
        additions: ContainerAdditions,
    ) -> Result<Self> {
        let raw = rewrite_resource_streams(self.frx[WRAPPER..].to_vec(), &changes)?;
        let raw = apply_container_additions(raw, &additions)?;
        if raw.len() as u64 > MAX_FILE - WRAPPER as u64 {
            return Err(Error::format("FRX output too large"));
        }
        let mut frx = self.frx[..WRAPPER].to_vec();
        frx[4..8].copy_from_slice(&(raw.len() as u32).to_le_bytes());
        frx.extend(raw);
        let mut stage = Self::new(self.frm.clone(), frx, self.filename.clone(), self.code_page)?;
        stage.additions = self.additions.clone();
        for (path, bytes) in changes {
            if let Some(entry) = stage.additions.get_mut(&path) {
                *entry = NewEntry::Stream(bytes);
            }
        }
        stage.additions.extend(additions);
        if stage.preview() != expected || stage.structural != self.structural {
            return Err(Error::format("staged layout differs from expected edits"));
        }
        Ok(stage)
    }

    /// Save this verified snapshot into a directory that must not yet exist.
    pub fn write_new(&self, out: &Path) -> Result<()> {
        fs::create_dir(out)?;
        rebuild::write_output(&out.join(&self.filename), &self.frx)?;
        rebuild::write_output(&out.join(format!("{}.frm", self.preview.name)), &self.frm)?;
        Ok(())
    }
}
