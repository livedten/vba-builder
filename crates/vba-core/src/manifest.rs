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

pub mod session;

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
    let (bytes, report) = build_project_bytes(rebuild::load(template, MAX_FILE)?, folder)?;
    rebuild::write_output(output, &bytes)?;
    Ok(report)
}

/// Shared manifest pipeline for file builds and in-memory workspace loading.
fn build_project_bytes(original: Vec<u8>, folder: &Path) -> Result<(Vec<u8>, rebuild::Report)> {
    directory(folder)?;
    let config = folder.join(MANIFEST);
    regular(&config)?;
    let config = rebuild::load(&config, 4 * 1024 * 1024)?;
    let config =
        std::str::from_utf8(&config).map_err(|_| Error::format("manifest must be UTF-8"))?;
    let manifest: Manifest = toml::from_str(config)
        .map_err(|e| Error::format(format!("invalid project manifest: {e}")))?;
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
            if p.directory.modules[i].readonly && !changes.is_empty() {
                return Err(Error::format("editing a read-only form is not supported"));
            }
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
            && (!matches!(s.kind, Kind::Standard | Kind::Class | Kind::Form)
                || p.directory.modules[i].readonly)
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
    Ok((bytes, report))
}

/// Bounded, immutable project snapshot for the local multi-component editor.
/// Drafts are keyed by the original component index; no on-disk input is reopened.
pub struct Workspace {
    original: Vec<u8>,
    project: Project,
    components: Vec<WorkspaceComponent>,
    staged: bool,
}

/// Bounded structural operations. Form rename remains unsupported.
pub enum WorkspaceEdit {
    AddModule {
        name: String,
        class: bool,
    },
    AddBlankForm {
        name: String,
        caption: String,
    },
    ImportForm {
        frm: std::path::PathBuf,
        frx: std::path::PathBuf,
    },
    Remove {
        name: String,
    },
    Rename {
        old: String,
        new: String,
    },
}

pub struct WorkspaceComponent {
    pub name: String,
    pub kind: Kind,
    /// UTF-8, LF line endings; module-level attributes are not editable.
    pub body: String,
    pub editable: bool,
}

const EDIT_LIMIT: usize = 512 * 1024;

impl Workspace {
    pub fn open(path: &Path) -> Result<Self> {
        regular(path)?;
        Self::from_bytes(rebuild::load(path, MAX_FILE)?, false)
    }

    /// Reopen a canonical exported source tree, with an explicit original or its
    /// exact bundled workspace template. Never guesses a template by extension.
    pub fn open_sources(folder: &Path, template: Option<&Path>) -> Result<Self> {
        directory(folder)?;
        let bundled;
        let template = match template {
            Some(path) => path,
            None => {
                let mut candidates = Vec::new();
                for name in ["workspace-template.swp", "workspace-template.bin"] {
                    let path = folder.join(name);
                    match fs::symlink_metadata(&path) {
                        Ok(_) => {
                            regular(&path)?;
                            candidates.push(path);
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(e) => return Err(e.into()),
                    }
                }
                if candidates.len() != 1 {
                    return Err(Error::format(
                        "provide the exact template, or one bundled workspace-template.swp/.bin",
                    ));
                }
                bundled = candidates.pop().unwrap();
                &bundled
            }
        };
        regular(template)?;
        let (bytes, _) = build_project_bytes(rebuild::load(template, MAX_FILE)?, folder)?;
        Self::from_bytes(bytes, true)
    }

    /// Approximate retained byte cost for a conservative bounded in-memory history.
    pub fn history_bytes(&self) -> usize {
        self.original
            .len()
            .saturating_add(
                self.project
                    .sources
                    .iter()
                    .map(|s| s.text.len())
                    .sum::<usize>(),
            )
            .saturating_add(self.components.iter().map(|c| c.body.len()).sum::<usize>())
    }

    /// Local structural comparison with the initially opened workspace. Includes
    /// pending source drafts and designer streams, not VBA syntax or runtime tests.
    pub fn compare_with(
        &self,
        drafts: &BTreeMap<usize, String>,
        baseline: &Self,
    ) -> Result<crate::diagnostics::Comparison> {
        Ok(self.compare_details(drafts, baseline)?.summary)
    }

    pub fn compare_details(
        &self,
        drafts: &BTreeMap<usize, String>,
        baseline: &Self,
    ) -> Result<crate::diagnostics::DetailedComparison> {
        let replacements = self.replacements(drafts)?;
        let (bytes, _) =
            rebuild::serialize_source_bytes(self.original.clone(), |_| Ok(replacements))?;
        let format = |w: &Self| {
            if w.project.storage.starts_with("/apc") {
                "swp"
            } else {
                "bin"
            }
        };
        let a = crate::diagnostics::snapshot_bytes(
            &baseline.original,
            format(baseline),
            fingerprint(&baseline.original),
        )?;
        let b = crate::diagnostics::snapshot_bytes(&bytes, format(self), fingerprint(&bytes))?;
        Ok(a.compare_details(&b))
    }

    fn from_bytes(original: Vec<u8>, staged: bool) -> Result<Self> {
        let mut c = cfb::CompoundFile::open(Cursor::new(original.as_slice()))?;
        let project = inspect_container(&mut c)?;
        drop(c);
        let components = project
            .sources
            .iter()
            .enumerate()
            .map(|(i, source)| {
                let code = rebuild::normalize(&source.text);
                let (header, body) = vbeform::attribute_header(&code);
                let editable = matches!(source.kind, Kind::Standard | Kind::Class | Kind::Form)
                    && code.starts_with(&format!("Attribute VB_Name = \"{}\"\r\n", source.name))
                    && !project.directory.modules[i].readonly
                    && !header.is_empty()
                    && body.len() <= EDIT_LIMIT;
                WorkspaceComponent {
                    name: source.name.clone(),
                    kind: source.kind,
                    body: if editable { body } else { code.as_str() }.replace("\r\n", "\n"),
                    editable,
                }
            })
            .collect();
        Ok(Self {
            original,
            project,
            components,
            staged,
        })
    }

    pub fn name(&self) -> &str {
        &self.project.directory.name
    }
    pub fn code_page(&self) -> u16 {
        self.project.directory.codepage
    }
    pub fn components(&self) -> &[WorkspaceComponent] {
        &self.components
    }

    pub fn blank(name: &str, project_id: &str, code_page: u16, swp: bool) -> Result<Self> {
        Self::from_bytes(
            crate::create::blank_bytes(name, project_id, code_page, swp)?,
            true,
        )
    }

    pub fn staged(&self) -> bool {
        self.staged
    }
    pub fn has_forms_reference(&self) -> bool {
        self.project.directory.has_forms_reference
    }

    /// Build a new verified snapshot with all pending code edits and exactly one
    /// structural action. No files are created; failure leaves the old workspace intact.
    pub fn stage(&self, drafts: &BTreeMap<usize, String>, edit: &WorkspaceEdit) -> Result<Self> {
        let replacements = self.replacements(drafts)?;
        // Conservative textual guard: do not remove/rename a name referenced
        // in other modules or (for rename) in its own code body. No compiler or
        // reference analysis is implied; indirect references still need review.
        let reference = match edit {
            WorkspaceEdit::Remove { name } => Some((name.as_str(), true)),
            WorkspaceEdit::Rename { old, .. } => Some((old.as_str(), false)),
            _ => None,
        };
        if let Some((name, removing)) = reference {
            let lower = name.to_ascii_lowercase();
            for (i, source) in self.project.sources.iter().enumerate() {
                let target = source.name.eq_ignore_ascii_case(name);
                if target && removing {
                    continue;
                }
                let text = replacements.get(&i).unwrap_or(&source.text);
                let normalized = rebuild::normalize(text);
                let body = vbeform::attribute_header(&normalized).1;
                if body.to_ascii_lowercase().contains(&lower) {
                    return Err(Error::format(format!(
                        "possible reference in {}; review source before editing structure",
                        source.name
                    )));
                }
            }
        }
        let (baseline, _) =
            rebuild::serialize_source_bytes(self.original.clone(), |_| Ok(replacements))?;
        let form;
        let action = match edit {
            WorkspaceEdit::AddModule { name, class } => {
                if !portable(name) {
                    return Err(Error::format("non-portable component name"));
                }
                crate::structure::Edit::AddGenerated {
                    name,
                    class: *class,
                }
            }
            WorkspaceEdit::AddBlankForm { name, caption } => {
                form = vbeform::LayoutSession::blank(
                    name,
                    caption,
                    [6000, 4000],
                    false,
                    self.code_page(),
                )?;
                crate::structure::Edit::AddSessionForm { session: &form }
            }
            WorkspaceEdit::ImportForm { frm, frx } => crate::structure::Edit::AddVbeForm {
                frm,
                frx,
                code_page: self.code_page(),
            },
            WorkspaceEdit::Remove { name } => {
                let component = self
                    .components
                    .iter()
                    .find(|c| c.name.eq_ignore_ascii_case(name))
                    .ok_or_else(|| Error::format("component not found"))?;
                crate::structure::Edit::Remove {
                    name,
                    form: component.kind == Kind::Form,
                }
            }
            WorkspaceEdit::Rename { old, new } => {
                if !portable(new) {
                    return Err(Error::format("non-portable component name"));
                }
                crate::structure::Edit::Rename { old, new }
            }
        };
        let (bytes, _) = crate::structure::run_bytes(baseline, action)?;
        Self::from_bytes(bytes, true)
    }

    pub fn references(&self) -> &[crate::dir::ReferenceInfo] {
        &self.project.directory.reference_info
    }

    /// Stage a supported reference edit and current code drafts atomically.
    /// No environment probing or dependency resolution is performed.
    pub fn stage_reference(
        &self,
        drafts: &BTreeMap<usize, String>,
        edit: &crate::references::WorkspaceReferenceEdit,
    ) -> Result<Self> {
        let replacements = self.replacements(drafts)?;
        let (base, _) =
            rebuild::serialize_source_bytes(self.original.clone(), |_| Ok(replacements))?;
        let bytes = crate::references::stage(base, edit)?;
        Self::from_bytes(bytes, true)
    }

    /// Open an editable form from the immutable workspace, incorporating its current code draft.
    pub fn edit_form(&self, index: usize, draft: Option<&str>) -> Result<vbeform::LayoutSession> {
        let component = self
            .components
            .get(index)
            .filter(|c| c.editable && c.kind == Kind::Form)
            .ok_or_else(|| Error::format("form is missing or read-only"))?;
        let mut container = cfb::CompoundFile::open(Cursor::new(self.original.as_slice()))?;
        let snapshot = forms::snapshot_container(&mut container, &component.name)?;
        let session = vbeform::LayoutSession::from_snapshot(snapshot)?;
        if let Some(body) = draft {
            self.replacements(&BTreeMap::from([(index, body.to_owned())]))?;
            session.stage_code(body)
        } else {
            Ok(session)
        }
    }

    /// Apply a verified form-pair session and other code drafts as one new snapshot.
    /// The form session is the sole authority for the target form's code; a duplicate
    /// target draft is rejected rather than silently overwritten.
    pub fn stage_form(
        &self,
        index: usize,
        session: &vbeform::LayoutSession,
        other_drafts: &BTreeMap<usize, String>,
    ) -> Result<Self> {
        let component = self
            .components
            .get(index)
            .filter(|c| c.editable && c.kind == Kind::Form && c.name == session.preview().name)
            .ok_or_else(|| {
                Error::format("form session target is missing, mismatched or read-only")
            })?;
        if other_drafts.contains_key(&index) {
            return Err(Error::format("conflicting target form code draft"));
        }
        let mut replacements = self.replacements(other_drafts)?;
        let mut container = cfb::CompoundFile::open(Cursor::new(self.original.as_slice()))?;
        let (code, resource_edits, additions) =
            vbeform::prepare_session_replacement(&mut container, &self.project, index, session)?;
        drop(container);
        // Keep module-level attributes and enforce the same workspace code limits.
        let body = session.code_body()?;
        let checked = self.replacements(&BTreeMap::from([(index, body.clone())]))?;
        let expected = checked
            .get(&index)
            .unwrap_or(&self.project.sources[index].text);
        if rebuild::normalize(expected) != rebuild::normalize(&code) {
            return Err(Error::format(
                "form code differs from validated workspace body",
            ));
        }
        if component.body != body {
            replacements.insert(index, code);
        }
        let (bytes, _) = if resource_edits.is_empty() && additions.is_empty() {
            rebuild::serialize_source_bytes(self.original.clone(), |_| Ok(replacements))?
        } else {
            rebuild::serialize_bytes(self.original.clone(), |_| Ok(replacements))?
        };
        let bytes = vbeform::apply_resource_edits(bytes, &resource_edits)?;
        let bytes = vbeform::apply_container_additions(bytes, &additions)?;
        let next = Self::from_bytes(bytes, true)?;
        let verified = next.edit_form(index, None)?;
        if verified.preview() != session.preview() || verified.code_body()? != body {
            return Err(Error::format("staged project form verification failed"));
        }
        Ok(next)
    }

    fn replacements(&self, drafts: &BTreeMap<usize, String>) -> Result<BTreeMap<usize, String>> {
        let mut replacements = BTreeMap::new();
        let mut total = 0usize;
        for (&i, body) in drafts {
            let c = self
                .components
                .get(i)
                .ok_or_else(|| Error::format("unknown workspace component"))?;
            if !c.editable
                || body.len() > EDIT_LIMIT
                || body
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
            {
                return Err(Error::format(
                    "component is read-only or draft exceeds supported limits",
                ));
            }
            if &c.body == body {
                continue;
            }
            let old = &self.project.sources[i].text;
            let normalized = rebuild::normalize(old);
            let (header, _) = vbeform::attribute_header(&normalized);
            let new = format!("{header}{}", rebuild::normalize(body));
            rebuild::validate_source(old, &new)?;
            classfile::encoded(&new, self.code_page())?;
            total += new.len();
            if total > MAX_PROJECT {
                return Err(Error::format("workspace draft size limit exceeded"));
            }
            replacements.insert(i, new);
        }
        Ok(replacements)
    }

    /// Check code identity and encoding, not syntax, host behavior or compilation.
    pub fn validate_drafts(&self, drafts: &BTreeMap<usize, String>) -> Result<usize> {
        Ok(self.replacements(drafts)?.len())
    }

    /// Save a canonical manifest source tree. With full=true native FRM/FRX
    /// representations are required; any unsupported form fails before writing.
    pub fn write_sources(
        &self,
        drafts: &BTreeMap<usize, String>,
        out: &Path,
        full: bool,
    ) -> Result<Manifest> {
        self.write_sources_with_template(drafts, out, full, false)
    }

    /// Optionally bundle the exact captured template with ordinary project exports.
    /// Staged snapshots always include it because the former template no longer matches.
    pub fn write_sources_with_template(
        &self,
        drafts: &BTreeMap<usize, String>,
        out: &Path,
        full: bool,
        bundle: bool,
    ) -> Result<Manifest> {
        let replacements = self.replacements(drafts)?;
        let manifest = create_manifest(&self.project, fingerprint(&self.original), full)?;
        let mut container = cfb::CompoundFile::open(Cursor::new(self.original.as_slice()))?;
        let mut files = Vec::new();
        let mut total = 0u64;
        for (i, (source, component)) in self
            .project
            .sources
            .iter()
            .zip(&manifest.components)
            .enumerate()
        {
            let text = replacements.get(&i).unwrap_or(&source.text);
            if full && source.kind == Kind::Form {
                let mut snapshot = forms::snapshot_container(&mut container, &source.name)?;
                snapshot.code = text.clone();
                let (frm, frx) = vbeform::render_pair(&snapshot)?;
                total += (frm.len() + frx.len()) as u64;
                files.push((component.path.clone(), frm));
                files.push((format!("forms/{}.frx", source.name), frx));
            } else {
                let data = if source.kind == Kind::Class {
                    classfile::render(&crate::Source {
                        name: source.name.clone(),
                        kind: source.kind,
                        text: text.clone(),
                    })?
                    .into_bytes()
                } else {
                    text.as_bytes().to_vec()
                };
                total += data.len() as u64;
                files.push((component.path.clone(), data));
            }
            if total > MAX_FILE + MAX_PROJECT as u64 * 4 {
                return Err(Error::format("workspace export size limit exceeded"));
            }
        }
        let config = toml::to_string_pretty(&manifest)
            .map_err(|e| Error::format(format!("manifest serialization failed: {e}")))?;
        fs::create_dir(out)?;
        for (file, bytes) in files {
            let path = out.join(file);
            let parent = path
                .parent()
                .ok_or_else(|| Error::format("manifest path has no parent"))?;
            fs::create_dir_all(parent)?;
            rebuild::write_output(&path, &bytes)?;
        }
        if self.staged || bundle {
            let filename = if self.project.storage.starts_with("/apc") {
                "workspace-template.swp"
            } else {
                "workspace-template.bin"
            };
            rebuild::write_output(&out.join(filename), &self.original)?;
        }
        rebuild::write_output(&out.join(MANIFEST), config.as_bytes())?;
        Ok(manifest)
    }

    /// Rebuild code-only against the exact captured CFB, preserving designer streams.
    pub fn build(&self, drafts: &BTreeMap<usize, String>, out: &Path) -> Result<rebuild::Report> {
        let replacements = self.replacements(drafts)?;
        let (bytes, report) =
            rebuild::serialize_source_bytes(self.original.clone(), |_| Ok(replacements))?;
        rebuild::write_output(out, &bytes)?;
        Ok(report)
    }
}

