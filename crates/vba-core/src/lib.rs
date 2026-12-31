#![forbid(unsafe_code)]
pub mod batch;
pub mod classfile;
pub mod compression;
pub mod create;
pub mod diagnostics;
pub mod dir;
pub mod form_preview;
pub mod forms;
pub mod hostkit;
pub mod manifest;
pub mod office;
pub mod rebuild;
pub mod rebuild_probe;
pub mod reference_audit;
pub mod reference_repair;
pub mod references;
pub mod structure;
pub mod vbeform;

use std::{
    fmt,
    fs::{self, File, OpenOptions},
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
};

const MAX_FILE: u64 = 128 * 1024 * 1024;
const MAX_STREAM: u64 = 32 * 1024 * 1024;
const MAX_PROJECT: usize = 64 * 1024 * 1024;

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Format(String),
}
impl Error {
    pub(crate) fn format(message: impl Into<String>) -> Self {
        Self::Format(message.into())
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::Format(e) => f.write_str(e),
        }
    }
}
impl std::error::Error for Error {}
impl From<std::io::Error> for Error {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}
pub type Result<T> = std::result::Result<T, Error>;

fn encoding(cp: u16) -> Result<&'static encoding_rs::Encoding> {
    let label: &[u8] = match cp {
        1250 => b"windows-1250",
        1251 => b"windows-1251",
        1252 => b"windows-1252",
        1253 => b"windows-1253",
        1254 => b"windows-1254",
        1255 => b"windows-1255",
        1256 => b"windows-1256",
        1257 => b"windows-1257",
        1258 => b"windows-1258",
        932 => b"shift_jis",
        936 => b"gbk",
        949 => b"euc-kr",
        950 => b"big5",
        65001 => b"utf-8",
        _ => return Err(Error::format(format!("unsupported VBA code page {cp}"))),
    };
    encoding_rs::Encoding::for_label(label).ok_or_else(|| Error::format("unknown encoding"))
}

pub(crate) fn decode(bytes: &[u8], cp: u16) -> Result<String> {
    encoding(cp)?
        .decode_without_bom_handling_and_without_replacement(bytes)
        .map(|s| s.into_owned())
        .ok_or_else(|| Error::format(format!("invalid source text for code page {cp}")))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Standard,
    Class,
    Form,
    Document,
    Other,
}
impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Standard => "standard",
            Self::Class => "class",
            Self::Form => "form",
            Self::Document => "document",
            Self::Other => "other",
        })
    }
}
#[derive(Debug)]
pub struct Source {
    pub name: String,
    pub kind: Kind,
    pub text: String,
}
#[derive(Debug)]
pub struct Project {
    pub directory: dir::Directory,
    pub storage: PathBuf,
    pub sources: Vec<Source>,
}

fn read_stream<F: Read + Seek>(cfb: &mut cfb::CompoundFile<F>, path: &Path) -> Result<Vec<u8>> {
    let stream = cfb.open_stream(path)?;
    let mut data = Vec::new();
    stream.take(MAX_STREAM + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX_STREAM {
        return Err(Error::format("stream size limit exceeded"));
    }
    Ok(data)
}

fn classify(name: &str, procedural: bool, declarations: &str) -> Kind {
    if procedural {
        return Kind::Standard;
    }
    for line in declarations.lines() {
        if let Some((key, value)) = line.split_once('=') {
            let value = if key.eq_ignore_ascii_case("Document") {
                value.split('/').next().unwrap_or(value)
            } else {
                value
            };
            if value.to_lowercase() != name.to_lowercase() {
                continue;
            }
            return match key.to_ascii_lowercase().as_str() {
                "class" => Kind::Class,
                "baseclass" => Kind::Form,
                "document" => Kind::Document,
                _ => continue,
            };
        }
    }
    Kind::Other
}

/// Read a standalone CFB VBA project, including SOLIDWORKS SWP. No host is launched.
pub fn inspect(path: &Path) -> Result<Project> {
    let file = File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return Err(Error::format(
            "input is not a regular file within the 128 MiB limit",
        ));
    }
    let mut container = cfb::CompoundFile::open(file)?;
    inspect_container(&mut container)
}

fn inspect_container<F: Read + Seek>(container: &mut cfb::CompoundFile<F>) -> Result<Project> {
    let mut candidates = container
        .walk()
        .filter(|e| {
            e.is_stream()
                && e.name().eq_ignore_ascii_case("dir")
                && e.path()
                    .parent()
                    .and_then(Path::file_name)
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case("VBA"))
        })
        .map(|e| e.path().to_path_buf());
    let dir_path = candidates
        .next()
        .ok_or_else(|| Error::format("VBA/dir stream not found"))?;
    if candidates.next().is_some() {
        return Err(Error::format("multiple VBA projects are not yet supported"));
    }
    drop(candidates);
    let storage = dir_path
        .parent()
        .ok_or_else(|| Error::format("missing VBA storage"))?
        .to_path_buf();
    let parent = storage
        .parent()
        .ok_or_else(|| Error::format("missing project storage"))?;
    let directory = dir::parse(&compression::decompress(
        &read_stream(container, &dir_path)?,
        MAX_STREAM as usize,
    )?)?;
    let declarations = decode(
        &read_stream(container, &parent.join("PROJECT"))?,
        directory.codepage,
    )?;
    let mut sources = Vec::with_capacity(directory.modules.len());
    let mut total = 0;
    for module in &directory.modules {
        let bytes = read_stream(container, &storage.join(&module.stream))?;
        let compressed = bytes
            .get(module.offset..)
            .ok_or_else(|| Error::format("MODULEOFFSET outside stream"))?;
        let source = compression::decompress(compressed, MAX_PROJECT - total)?;
        total += source.len();
        let text = decode(&source, directory.codepage)?;
        sources.push(Source {
            name: module.name.clone(),
            kind: classify(&module.name, module.procedural, &declarations),
            text,
        });
    }
    Ok(Project {
        directory,
        storage,
        sources,
    })
}

fn export_filename(i: usize, source: &Source) -> String {
    let name: String = source
        .name
        .chars()
        .take(80)
        .map(|c| {
            if c.is_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let ext = match source.kind {
        Kind::Standard => "bas",
        Kind::Class => "cls.txt",
        Kind::Form => "frm.txt",
        Kind::Document => "document.txt",
        Kind::Other => "vba.txt",
    };
    format!("{:04}_{name}.{ext}", i + 1)
}

/// Export UTF-8 code, without editing the input. Non-standard modules are code-only.
pub fn extract(project: &Project, out: &Path) -> Result<()> {
    // Refuse existing directories, including symlinks. No overwrites.
    fs::create_dir(out)?;
    for (i, source) in project.sources.iter().enumerate() {
        let path = out.join(export_filename(i, source));
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        file.write_all(source.text.as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cyrillic() {
        assert_eq!(
            decode(&[0xcf, 0xf0, 0xe8, 0xe2, 0xe5, 0xf2], 1251).unwrap(),
            "Привет"
        );
    }
    #[test]
    fn classification() {
        assert_eq!(classify("F", false, "BaseClass=F\r\n"), Kind::Form);
        assert_eq!(classify("C", false, "Class=C\r\n"), Kind::Class);
        assert_eq!(
            classify("D", false, "Document=D/&H00000000\r\n"),
            Kind::Document
        );
    }
}
