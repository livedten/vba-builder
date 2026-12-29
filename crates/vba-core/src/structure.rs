//! Experimental edits of standard modules, ordinary classes and existing UserForms in standalone CFB VBA projects.
use crate::{
    Error, Kind, MAX_FILE, MAX_PROJECT, MAX_STREAM, Project, Result, compression, decode, dir,
    encoding, inspect_container, read_stream, rebuild,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Cursor, Write},
    path::Path,
};

type Container = cfb::CompoundFile<Cursor<Vec<u8>>>;

#[derive(Debug)]
pub struct Report {
    pub modules: usize,
    pub preserved_streams: usize,
    pub bytes: usize,
}

enum Edit<'a> {
    Add {
        name: &'a str,
        source: &'a Path,
        class: bool,
        native: bool,
    },
    Remove {
        name: &'a str,
        form: bool,
    },
    Rename {
        old: &'a str,
        new: &'a str,
    },
}

fn checked_name(name: &str) -> Result<()> {
    // Conservative subset: portable VBA identifiers and CFB names (31 UTF-16 units).
    if name.len() > 31
        || !name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || [
            "dir",
            "_VBA_PROJECT",
            "PROJECT",
            "PROJECTwm",
            "VBA",
            "If",
            "Then",
            "Else",
            "End",
            "Sub",
            "Function",
            "Class",
            "Module",
            "Dim",
            "As",
            "Public",
            "Private",
            "Option",
            "Explicit",
            "Next",
            "For",
            "While",
            "Do",
            "Loop",
            "Select",
            "Case",
            "Set",
            "Let",
            "Get",
            "New",
            "Nothing",
            "True",
            "False",
            "Integer",
            "String",
            "Boolean",
            "Long",
            "Object",
            "Attribute",
            "Rem",
            "Call",
            "Const",
            "Type",
            "Enum",
        ]
        .iter()
        .any(|r| r.eq_ignore_ascii_case(name))
    {
        return Err(Error::format(
            "unsupported or reserved module name (use an ASCII VBA identifier of at most 31 characters)",
        ));
    }
    Ok(())
}

fn find_editable(p: &Project, name: &str) -> Result<usize> {
    let i = p
        .sources
        .iter()
        .position(|s| s.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| Error::format("module not found"))?;
    if !matches!(p.sources[i].kind, Kind::Standard | Kind::Class) || p.directory.modules[i].readonly
    {
        return Err(Error::format(
            "only writable standard or ordinary class modules can be structurally edited",
        ));
    }
    Ok(i)
}

fn ensure_available(c: &Container, p: &Project, name: &str) -> Result<()> {
    checked_name(name)?;
    if p.sources.iter().any(|s| s.name.eq_ignore_ascii_case(name))
        || c.walk().any(|e| {
            (e.path().parent() == Some(p.storage.as_path())
                || e.path().parent() == p.storage.parent())
                && e.name().eq_ignore_ascii_case(name)
        })
        || p.directory.name.eq_ignore_ascii_case(name)
    {
        return Err(Error::format(
            "module name already exists or collides with project metadata",
        ));
    }
    Ok(())
}

fn encode(text: &str, cp: u16) -> Result<Vec<u8>> {
    let (bytes, _, errors) = encoding(cp)?.encode(text);
    if errors || decode(&bytes, cp)? != text {
        return Err(Error::format(
            "text cannot be represented losslessly in the VBA project code page",
        ));
    }
    Ok(bytes.into_owned())
}

fn record(buf: &mut Vec<u8>, id: u16, data: &[u8]) {
    buf.extend(id.to_le_bytes());
    buf.extend((data.len() as u32).to_le_bytes());
    buf.extend(data);
}

fn unicode(name: &str) -> Vec<u8> {
    name.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn names_record(buf: &mut Vec<u8>, name: &str) {
    record(buf, 0x19, name.as_bytes());
    record(buf, 0x47, &unicode(name));
    record(buf, 0x1a, name.as_bytes());
    record(buf, 0x32, &unicode(name));
}

fn module_record(buf: &mut Vec<u8>, name: &str, kind: Kind) {
    names_record(buf, name);
    record(buf, 0x1c, &[]);
    record(buf, 0x48, &[]);
    record(buf, 0x31, &0u32.to_le_bytes());
    record(buf, 0x1e, &0u32.to_le_bytes());
    record(buf, 0x2c, &0xffffu16.to_le_bytes());
    record(buf, if kind == Kind::Standard { 0x21 } else { 0x22 }, &[]);
    record(buf, 0x2b, &[]);
}

fn name_map(names: &[String], cp: u16) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    for name in names {
        data.extend(encode(name, cp)?);
        data.push(0);
        data.extend(unicode(name));
        data.extend([0, 0]);
    }
    data.extend([0, 0]);
    Ok(data)
}

fn same_names(a: &[String], b: &[String]) -> bool {
    let a_set: BTreeSet<_> = a.iter().collect();
    let b_set: BTreeSet<_> = b.iter().collect();
    a.len() == a_set.len() && b.len() == b_set.len() && a_set == b_set
}

fn edit_names(mut names: Vec<String>, old: Option<&str>, new: Option<&str>) -> Vec<String> {
    if let Some(old) = old {
        if let Some(pos) = names.iter().position(|n| n == old) {
            if let Some(new) = new {
                names[pos] = new.to_owned();
            } else {
                names.remove(pos);
            }
        }
    } else if let Some(new) = new {
        names.push(new.to_owned());
    }
    names
}

fn module_declarations(text: &str) -> Vec<(String, String)> {
    text.lines()
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            match key {
                "Module" | "Class" | "BaseClass" => Some((key.to_owned(), value.to_owned())),
                "Document" => Some((key.to_owned(), value.split('/').next()?.to_owned())),
                _ => None,
            }
        })
        .collect()
}

// Keep all non-target PROJECT lines verbatim, including password metadata and line endings.
fn patch_declarations(
    text: &str,
    old: Option<&str>,
    new: Option<&str>,
    kind: Kind,
) -> Result<String> {
    let key = match kind {
        Kind::Standard => "Module",
        Kind::Class => "Class",
        Kind::Form => "BaseClass",
        _ => return Err(Error::format("unsupported structural declaration")),
    };
    let prefix = format!("{key}=");
    let lines: Vec<_> = text.split_inclusive('\n').collect();
    let mut out = String::new();
    let mut workspace = false;
    let mut properties = true;
    let mut target_count = 0;
    let last_module = lines
        .iter()
        .enumerate()
        .take_while(|(_, l)| !l.starts_with('['))
        .filter(|(_, l)| {
            ["Module=", "Class=", "BaseClass=", "Document="]
                .iter()
                .any(|p| l.starts_with(p))
        })
        .map(|(i, _)| i)
        .last()
        .ok_or_else(|| Error::format("missing PROJECT module declarations"))?;
    for (i, line) in lines.into_iter().enumerate() {
        let body = line.trim_end_matches(['\r', '\n']);
        let ending = &line[body.len()..];
        if body.starts_with('[') {
            properties = false;
            workspace = body.eq_ignore_ascii_case("[Workspace]");
        }
        let mut matched = false;
        if let Some(old) = old {
            if properties && body.strip_prefix(&prefix).is_some_and(|s| s == old) {
                target_count += 1;
                matched = true;
                if let Some(new) = new {
                    out.push_str(&format!("{key}={new}{ending}"));
                }
            } else if workspace && body.split_once('=').is_some_and(|(key, _)| key == old) {
                matched = true;
                if let Some(new) = new {
                    let (_, value) = body
                        .split_once('=')
                        .ok_or_else(|| Error::format("invalid workspace entry"))?;
                    out.push_str(&format!("{new}={value}{ending}"));
                }
            }
        }
        if !matched {
            out.push_str(line);
        }
        if old.is_none() && i == last_module {
            if ending.is_empty() {
                return Err(Error::format("unterminated PROJECT module line"));
            }
            let name = new.ok_or_else(|| Error::format("missing new module name"))?;
            out.push_str(&format!("{key}={name}{ending}"));
        }
    }
    if old.is_some() && target_count != 1 {
        return Err(Error::format(
            "PROJECT declaration does not uniquely match target",
        ));
    }
    Ok(out)
}

fn attribute_line(name: &str) -> String {
    format!("Attribute VB_Name = \"{name}\"")
}

fn add_text(name: &str, source: &Path) -> Result<String> {
    let text = rebuild::normalize(&rebuild::text_input(source)?);
    let attr = attribute_line(name);
    if text.contains('\0')
        || text.lines().next() != Some(attr.as_str())
        || text.lines().skip(1).map(str::trim).any(|line| {
            let lower = line.to_ascii_lowercase();
            lower.starts_with("attribute vb_") && !lower.starts_with("attribute vb_description =")
        })
    {
        return Err(Error::format(
            "new .bas must begin with the exact Attribute VB_Name and contain standard-module code only",
        ));
    }
    Ok(text)
}

fn renamed_text(old: &str, new: &str, text: &str) -> Result<String> {
    let text = rebuild::normalize(text);
    let old_attr = attribute_line(old);
    let first = text.lines().next().unwrap_or("");
    if first != old_attr
        || text
            .lines()
            .filter(|l| l.to_ascii_lowercase().starts_with("attribute vb_name ="))
            .count()
            != 1
    {
        return Err(Error::format(
            "module name attribute does not match directory",
        ));
    }
    Ok(format!("{}{}", attribute_line(new), &text[first.len()..]))
}

// Host-specific data is opaque. Refuse obvious references rather than rewriting it.
fn guard_paths(c: &mut Container, paths: Vec<std::path::PathBuf>, names: &[&str]) -> Result<()> {
    for path in paths {
        let bytes = read_stream(c, &path)?;
        for name in names {
            let ascii = name.as_bytes();
            let utf = unicode(name);
            let name_match = path.components().any(|part| {
                part.as_os_str()
                    .to_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case(name))
            });
            if name_match
                || bytes
                    .windows(ascii.len())
                    .any(|w| w.eq_ignore_ascii_case(ascii))
                || bytes
                    .windows(utf.len())
                    .any(|w| w.eq_ignore_ascii_case(&utf))
            {
                return Err(Error::format(
                    "host metadata may reference a changed module name; structural edit refused",
                ));
            }
        }
    }
    Ok(())
}

fn host_guard(c: &mut Container, parent: &Path, names: &[&str]) -> Result<()> {
    let paths = c
        .walk()
        .filter(|e| !e.path().starts_with(parent) && e.is_stream())
        .map(|e| e.path().to_path_buf())
        .collect();
    guard_paths(c, paths, names)
}

// Identify the designer by MODULESTREAMNAME, never by a guessed display name.
fn form_root(c: &mut Container, p: &Project, i: usize) -> Result<std::path::PathBuf> {
    let parent = p
        .storage
        .parent()
        .ok_or_else(|| Error::format("missing project root"))?;
    let m = &p.directory.modules[i];
    checked_name(&m.stream)?;
    let candidate = parent.join(&m.stream);
    let entry = c.entry(&candidate)?;
    let root = entry.path().to_path_buf();
    if !entry.is_storage()
        || root.parent() != Some(parent)
        || root == p.storage
        || !c.is_stream(root.join("f"))
    {
        return Err(Error::format("invalid designer storage identity"));
    }
    crate::vbeform::verify_internal_class(&entry.clsid().to_string())?;
    let frame = read_stream(c, &root.join("\u{3}VBFrame"))?;
    crate::vbeform::verify_internal_identity(&decode(&frame, p.directory.codepage)?, &m.name)?;
    // Unknown streams, including other designers, may refer to this form.
    // Known project metadata is edited explicitly; source references are not rewritten.
    let project_path = parent.join("PROJECT");
    let wm_path = parent.join("PROJECTwm");
    let mut known = BTreeSet::from([
        project_path,
        wm_path,
        p.storage.join("dir"),
        p.storage.join("_VBA_PROJECT"),
    ]);
    for module in &p.directory.modules {
        known.insert(
            c.entry(p.storage.join(&module.stream))?
                .path()
                .to_path_buf(),
        );
    }
    let paths = c
        .walk()
        .filter(|e| e.is_stream() && !e.path().starts_with(&root) && !known.contains(e.path()))
        .map(|e| e.path().to_path_buf())
        .collect();
    guard_paths(c, paths, &[&m.name, &m.stream])?;
    Ok(root)
}

fn inventory<F: std::io::Read + std::io::Seek>(
    c: &cfb::CompoundFile<F>,
) -> BTreeMap<std::path::PathBuf, (bool, String, u32)> {
    c.walk()
        .map(|e| {
            (
                e.path().to_path_buf(),
                (e.is_stream(), e.clsid().to_string(), e.state_bits()),
            )
        })
        .collect()
}

fn run(template: &Path, output: &Path, edit: Edit<'_>) -> Result<Report> {
    // Use the already-tested template serializer to clear all performance caches and verify preservation.
    let (baseline, _) = rebuild::serialize(template, |_| Ok(BTreeMap::new()))?;
    let mut c = cfb::CompoundFile::open(Cursor::new(baseline.clone()))?;
    let p = inspect_container(&mut c)?;
    let parent = p
        .storage
        .parent()
        .ok_or_else(|| Error::format("project root missing"))?;
    let project_path = parent.join("PROJECT");
    let wm_path = parent.join("PROJECTwm");
    let dpath = p.storage.join("dir");
    let meta = compression::decompress(&read_stream(&mut c, &dpath)?, MAX_STREAM as usize)?;
    let d = dir::parse(&meta)?;
    let cp = d.codepage;
    let mut names: Vec<_> = d.modules.iter().map(|m| m.name.clone()).collect();
    let declarations = decode(&read_stream(&mut c, &project_path)?, cp)?;
    let original_declarations = module_declarations(&declarations);
    let project_names: Vec<_> = original_declarations
        .iter()
        .map(|(_, n)| n.clone())
        .collect();
    if !same_names(&names, &project_names) {
        return Err(Error::format(
            "PROJECT and dir disagree on module identities",
        ));
    }
    for (key, name) in &original_declarations {
        let kind = p.sources.iter().find(|s| &s.name == name).map(|s| s.kind);
        let declared = match key.as_str() {
            "Module" => Kind::Standard,
            "Class" => Kind::Class,
            "BaseClass" => Kind::Form,
            "Document" => Kind::Document,
            _ => return Err(Error::format("unknown PROJECT declaration type")),
        };
        if kind != Some(declared) {
            return Err(Error::format(
                "PROJECT module type disagrees with parsed type",
            ));
        }
    }
    let wm_original = read_stream(&mut c, &wm_path)?;
    // Some native APC files put PROJECTwm in PROJECT declaration order rather than dir
    // order. Preserve the observed ordering if and only if both lists have identical
    // identities and every name map byte matches one of these two known layouts.
    let wm_names = if wm_original == name_map(&names, cp)? {
        names.clone()
    } else if wm_original == name_map(&project_names, cp)? {
        project_names.clone()
    } else {
        return Err(Error::format(
            "PROJECTwm does not match either known module ordering",
        ));
    };
    let mut texts: Vec<_> = p.sources.iter().map(|s| s.text.clone()).collect();
    let mut kinds: Vec<_> = p.sources.iter().map(|s| s.kind).collect();
    let mut index = None;
    let mut new_name = None;
    let mut old_name = None;
    let mut new_code = None;
    let edited_kind;
    let mut removed_designer = None;
    match edit {
        Edit::Add {
            name,
            source,
            class,
            native,
        } => {
            ensure_available(&c, &p, name)?;
            if names.len() >= 4096 {
                return Err(Error::format("module limit exceeded"));
            }
            host_guard(&mut c, parent, &[name])?;
            edited_kind = if class { Kind::Class } else { Kind::Standard };
            let text = if class {
                let text = crate::classfile::read(source, cp, native, name)?;
                crate::classfile::validate_new_class(&text, name)?;
                text
            } else {
                add_text(name, source)?
            };
            names.push(name.to_owned());
            texts.push(text.clone());
            kinds.push(edited_kind);
            new_name = Some(name);
            new_code = Some(text);
        }
        Edit::Remove { name, form } => {
            checked_name(name)?;
            let i = if form {
                p.sources
                    .iter()
                    .enumerate()
                    .find(|(i, s)| {
                        s.name.eq_ignore_ascii_case(name)
                            && s.kind == Kind::Form
                            && !p.directory.modules[*i].readonly
                    })
                    .map(|(i, _)| i)
                    .ok_or_else(|| Error::format("writable UserForm not found"))?
            } else {
                find_editable(&p, name)?
            };
            edited_kind = kinds[i];
            if names.len() <= 1 {
                return Err(Error::format("refusing to remove final module"));
            }
            let original = &d.modules[i].name;
            if edited_kind == Kind::Class {
                crate::classfile::validate_new_class(&texts[i], original)?;
                if c.is_storage(parent.join(original)) {
                    return Err(Error::format(
                        "class has an associated storage; structural edit refused",
                    ));
                }
            }
            if form {
                removed_designer = Some(form_root(&mut c, &p, i)?);
            } else {
                host_guard(&mut c, parent, &[original])?;
            }
            index = Some(i);
            old_name = Some(original.as_str());
            names.remove(i);
            texts.remove(i);
            kinds.remove(i);
        }
        Edit::Rename { old, new } => {
            checked_name(old)?;
            ensure_available(&c, &p, new)?;
            let i = find_editable(&p, old)?;
            edited_kind = kinds[i];
            let original = &d.modules[i].name;
            if edited_kind == Kind::Class {
                crate::classfile::validate_new_class(&texts[i], original)?;
                if c.is_storage(parent.join(original)) {
                    return Err(Error::format(
                        "class has an associated storage; structural edit refused",
                    ));
                }
            }
            host_guard(&mut c, parent, &[original, new])?;
            let text = renamed_text(original, new, &texts[i])?;
            index = Some(i);
            old_name = Some(original.as_str());
            names[i] = new.to_owned();
            texts[i] = text.clone();
            new_name = Some(new);
            new_code = Some(text);
        }
    }
    if texts.iter().map(|t| t.len()).sum::<usize>() > MAX_PROJECT * 4 {
        return Err(Error::format("source size limit exceeded"));
    }

    let mut metadata = meta[..d.modules_start].to_vec();
    metadata[d.count_position..d.count_position + 2]
        .copy_from_slice(&(names.len() as u16).to_le_bytes());
    for (i, m) in d.modules.iter().enumerate() {
        if index == Some(i) {
            if let Some(name) = new_name {
                names_record(&mut metadata, name);
                metadata.extend(&meta[m.names_end..m.record_end]);
            }
        } else {
            metadata.extend(&meta[m.record_start..m.record_end]);
        }
    }
    if index.is_none() {
        module_record(
            &mut metadata,
            new_name.ok_or_else(|| Error::format("missing new module"))?,
            edited_kind,
        );
    }
    metadata.extend(&meta[d.modules_end..]);
    let parsed = dir::parse(&metadata)?;
    if parsed.modules.iter().map(|m| &m.name).ne(names.iter())
        || parsed.modules.iter().any(|m| m.offset != 0)
    {
        return Err(Error::format("new directory metadata verification failed"));
    }
    let updated = patch_declarations(&declarations, old_name, new_name, edited_kind)?;
    let updated_declarations = module_declarations(&updated);
    let updated_names: Vec<_> = updated_declarations
        .iter()
        .map(|(_, n)| n.clone())
        .collect();
    if updated_names != edit_names(project_names, old_name, new_name)
        || !same_names(&updated_names, &names)
    {
        return Err(Error::format(
            "new PROJECT declaration list verification failed",
        ));
    }
    let wm_bytes = name_map(&edit_names(wm_names, old_name, new_name), cp)?;
    let before_paths = rebuild::stream_paths(&c);
    let mut modified = BTreeSet::from([dpath.clone(), project_path.clone(), wm_path.clone()]);
    let mut expected = before_paths.clone();
    let mut expected_entries = inventory(&c);
    if let Some(root) = &removed_designer {
        expected.retain(|path| !path.starts_with(root));
        expected_entries.retain(|path, _| !path.starts_with(root));
        c.remove_storage_all(root)?;
    }
    if let Some(i) = index {
        let path = p.storage.join(&d.modules[i].stream);
        c.remove_stream(&path)?;
        expected.remove(&path);
        expected_entries.remove(&path);
        modified.insert(path);
    }
    if let (Some(name), Some(text)) = (new_name, new_code) {
        let path = p.storage.join(name);
        let source = compression::compress(&encode(&text, cp)?)?;
        c.create_stream(&path)?.write_all(&source)?;
        expected.insert(path.clone());
        let entry = c.entry(&path)?;
        expected_entries.insert(
            path.clone(),
            (true, entry.clsid().to_string(), entry.state_bits()),
        );
        modified.insert(path);
    }
    rebuild::rewrite_stream(&mut c, &dpath, &compression::compress(&metadata)?)?;
    rebuild::rewrite_stream(&mut c, &project_path, &encode(&updated, cp)?)?;
    rebuild::rewrite_stream(&mut c, &wm_path, &wm_bytes)?;
    c.flush()?;
    let bytes = c.into_inner().into_inner();
    if bytes.len() as u64 > MAX_FILE {
        return Err(Error::format("output size limit exceeded"));
    }
    let mut verified = cfb::CompoundFile::open(Cursor::new(bytes.as_slice()))?;
    let after = inspect_container(&mut verified)?;
    if after.sources.len() != names.len()
        || !after
            .sources
            .iter()
            .zip(names.iter().zip(texts.iter().zip(&kinds)))
            .all(|(s, (n, (t, k)))| &s.name == n && &s.text == t && &s.kind == k)
        || rebuild::stream_paths(&verified) != expected
        || inventory(&verified) != expected_entries
        || read_stream(&mut verified, &wm_path)? != wm_bytes
        || read_stream(&mut verified, &project_path)? != encode(&updated, cp)?
    {
        return Err(Error::format("structural edit verification failed"));
    }
    let mut before = cfb::CompoundFile::open(Cursor::new(baseline))?;
    let mut preserved_streams = 0;
    for path in expected.difference(&modified) {
        if read_stream(&mut before, path)? != read_stream(&mut verified, path)? {
            return Err(Error::format("unrelated stream changed unexpectedly"));
        }
        preserved_streams += 1;
    }
    rebuild::write_output(output, &bytes)?;
    Ok(Report {
        modules: names.len(),
        preserved_streams,
        bytes: bytes.len(),
    })
}

pub fn add(template: &Path, name: &str, source: &Path, output: &Path) -> Result<Report> {
    run(
        template,
        output,
        Edit::Add {
            name,
            source,
            class: false,
            native: false,
        },
    )
}
pub fn remove(template: &Path, name: &str, output: &Path) -> Result<Report> {
    run(template, output, Edit::Remove { name, form: false })
}
/// Remove an existing writable UserForm and its verified designer subtree.
pub fn remove_form(template: &Path, name: &str, output: &Path) -> Result<Report> {
    run(template, output, Edit::Remove { name, form: true })
}
pub fn rename(template: &Path, old: &str, new: &str, output: &Path) -> Result<Report> {
    run(template, output, Edit::Rename { old, new })
}

pub fn add_class(
    template: &Path,
    name: &str,
    source: &Path,
    output: &Path,
    native: bool,
) -> Result<Report> {
    run(
        template,
        output,
        Edit::Add {
            name,
            source,
            class: true,
            native,
        },
    )
}
