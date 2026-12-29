//! Batch structural validation. Does not execute, rewrite or upload files.
use crate::{Error, Result, inspect, office};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub result: std::result::Result<usize, String>,
}

pub fn validate(folder: &Path) -> Result<Vec<Entry>> {
    if !fs::symlink_metadata(folder)?.is_dir() {
        return Err(Error::format("batch input must be a regular directory"));
    }
    let mut paths = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_file()
            && path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
                ["bin", "swp", "xlsm", "docm", "pptm"]
                    .iter()
                    .any(|e| e.eq_ignore_ascii_case(s))
            })
        {
            paths.push(path);
            if paths.len() > 4096 {
                return Err(Error::format("too many batch inputs"));
            }
        }
    }
    paths.sort();
    let mut result = Vec::new();
    for path in paths {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let parsed = if matches!(ext.as_str(), "xlsm" | "docm" | "pptm") {
            office::inspect(&path)
        } else {
            inspect(&path)
        };
        result.push(Entry {
            path,
            result: parsed.map(|p| p.sources.len()).map_err(|e| e.to_string()),
        });
    }
    Ok(result)
}

/// Create one SWP per immediate child directory containing project.toml.
/// Output directory must not exist; successful projects survive other failures.
pub fn create_swp(folder: &Path, output: &Path) -> Result<Vec<Entry>> {
    if !fs::symlink_metadata(folder)?.is_dir() {
        return Err(Error::format("batch input must be a regular directory"));
    }
    let mut jobs = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let manifest = entry.path().join("project.toml");
        if !manifest.is_file() {
            continue;
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| Error::format("invalid project folder name"))?;
        crate::structure::checked_name(&name)?;
        // Apply conservative Windows restrictions as for single-project creation.
        let upper = name.to_ascii_uppercase();
        if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (upper.len() == 4
                && (upper.starts_with("COM") || upper.starts_with("LPT"))
                && matches!(upper.as_bytes()[3], b'1'..=b'9'))
            || !names.insert(upper)
        {
            return Err(Error::format("reserved or duplicate project folder name"));
        }
        jobs.push((manifest, output.join(format!("{name}.swp"))));
        if jobs.len() > 4096 {
            return Err(Error::format("too many batch projects"));
        }
    }
    if jobs.is_empty() {
        return Err(Error::format(
            "no project.toml found in immediate child directories",
        ));
    }
    jobs.sort();
    fs::create_dir(output)?;
    let result = jobs
        .into_iter()
        .map(|(manifest, path)| {
            let result = crate::create::build_swp(&manifest, &path)
                .map(|r| r.modules)
                .map_err(|e| e.to_string());
            Entry { path, result }
        })
        .collect();
    Ok(result)
}
