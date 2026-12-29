//! Text representation of ordinary VBE class modules. No designer resources.
use crate::{Error, Kind, MAX_STREAM, Result, Source, decode, encoding, rebuild};
use std::path::Path;

pub const HEADER: &str = "VERSION 1.0 CLASS\r\nBEGIN\r\n  MultiUse = -1  'True\r\nEND\r\n";

fn identity(text: &str, name: &str) -> Result<()> {
    let expected = format!("Attribute VB_Name = \"{name}\"");
    if text.contains('\0')
        || text.lines().next() != Some(expected.as_str())
        || text
            .lines()
            .filter(|l| {
                l.trim_start()
                    .to_ascii_lowercase()
                    .starts_with("attribute vb_name =")
            })
            .count()
            != 1
    {
        return Err(Error::format(
            "class source must contain exactly one matching VB_Name attribute at its start",
        ));
    }
    Ok(())
}

/// Serialize standard VBE class text, with the conventional MultiUse envelope.
/// Internal module attributes and procedure attributes remain untouched.
pub fn render(source: &Source) -> Result<String> {
    if source.kind != Kind::Class {
        return Err(Error::format("not an ordinary class module"));
    }
    let text = rebuild::normalize(&source.text);
    identity(&text, &source.name)?;
    Ok(format!("{HEADER}{text}"))
}

/// Accept the conventional text-only VBA class envelope, not VB6 designer files.
/// Return the stored VBA source without the external class-file header.
pub fn parse(text: &str, name: &str) -> Result<String> {
    let input = rebuild::normalize(text.strip_prefix('\u{feff}').unwrap_or(text));
    let mut lines = input.split_inclusive("\r\n");
    let trim = |s: &str| s.trim().to_owned();
    let version = lines.next().map(trim).unwrap_or_default();
    let begin = lines.next().map(trim).unwrap_or_default();
    let multi = lines.next().map(trim).unwrap_or_default();
    let end = lines.next().map(trim).unwrap_or_default();
    let value = multi.split('\'').next().unwrap_or("").trim();
    let valid_multi = value.split_once('=').is_some_and(|(key, value)| {
        key.trim().eq_ignore_ascii_case("MultiUse") && value.trim() == "-1"
    });
    if !version.eq_ignore_ascii_case("VERSION 1.0 CLASS")
        || !begin.eq_ignore_ascii_case("BEGIN")
        || !end.eq_ignore_ascii_case("END")
        || !valid_multi
    {
        return Err(Error::format(
            "unsupported .cls envelope; expected conventional VBE VERSION 1.0 CLASS / MultiUse = -1",
        ));
    }
    let code: String = lines.collect();
    identity(&code, name)?;
    Ok(code)
}

/// New classes are limited to ordinary VBA private/public-not-creatable modules.
/// Preserve additional recognized attribute values; reject host-specific designer classes.
pub(crate) fn validate_new_class(code: &str, name: &str) -> Result<()> {
    identity(code, name)?;
    let mut attrs = std::collections::BTreeMap::new();
    for line in code.lines().map(str::trim) {
        let lower = line.to_ascii_lowercase();
        if !lower.starts_with("attribute vb_") {
            continue;
        }
        let (key, value) = lower
            .split_once('=')
            .ok_or_else(|| Error::format("invalid class attribute"))?;
        let key = key.trim();
        let value = value.trim();
        if attrs.insert(key.to_owned(), value.to_owned()).is_some() {
            return Err(Error::format("duplicate class attribute"));
        }
        match key {
            "attribute vb_name" | "attribute vb_description" => {}
            "attribute vb_globalnamespace"
            | "attribute vb_creatable"
            | "attribute vb_templatederived"
            | "attribute vb_customizable"
                if value == "false" => {}
            "attribute vb_predeclaredid" | "attribute vb_exposed"
                if matches!(value, "false" | "true") => {}
            _ => {
                return Err(Error::format(
                    "unsupported new class attribute or instancing mode",
                ));
            }
        }
    }
    for key in [
        "attribute vb_globalnamespace",
        "attribute vb_creatable",
        "attribute vb_predeclaredid",
        "attribute vb_exposed",
    ] {
        if !attrs.contains_key(key) {
            return Err(Error::format(
                "new .cls must contain ordinary VBA class attributes",
            ));
        }
    }
    Ok(())
}

pub(crate) fn encoded(text: &str, cp: u16) -> Result<Vec<u8>> {
    let (bytes, _, errors) = encoding(cp)?.encode(text);
    if errors || decode(&bytes, cp)? != text {
        return Err(Error::format(
            "class text cannot be encoded losslessly in project code page",
        ));
    }
    Ok(bytes.into_owned())
}

pub(crate) fn read(path: &Path, cp: u16, native: bool, name: &str) -> Result<String> {
    let data = rebuild::load(path, MAX_STREAM)?;
    let text = if native {
        decode(&data, cp)?
    } else {
        String::from_utf8(data).map_err(|_| {
            Error::format("class file must be UTF-8 (or use explicit native-code-page mode)")
        })?
    };
    parse(&text, name)
}

/// Export one class as a conventional .cls. Native mode uses the template code page.
pub fn export(template: &Path, name: &str, output: &Path, native: bool) -> Result<()> {
    let p = crate::inspect(template)?;
    let source = p
        .sources
        .iter()
        .find(|s| s.name.to_lowercase() == name.to_lowercase())
        .ok_or_else(|| Error::format("class not found"))?;
    let text = render(source)?;
    let bytes = if native {
        encoded(&text, p.directory.codepage)?
    } else {
        text.into_bytes()
    };
    rebuild::write_output(output, &bytes)
}
