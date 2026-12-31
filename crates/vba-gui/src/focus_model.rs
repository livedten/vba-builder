//! Platform-independent catalogue, filtering and local preferences for Focus.
use crate::operations::{FieldKind, Language, OPERATIONS};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Category {
    All,
    Inspect,
    Build,
    Export,
    Modules,
    Forms,
    References,
    Diagnostics,
    Office,
}
pub const CATEGORIES: &[Category] = &[
    Category::All,
    Category::Inspect,
    Category::Build,
    Category::Export,
    Category::Modules,
    Category::Forms,
    Category::References,
    Category::Diagnostics,
    Category::Office,
];
impl Category {
    pub fn label(self, l: Language) -> &'static str {
        let (en, ru) = match self {
            Self::All => ("All operations", "Все операции"),
            Self::Inspect => ("Project overview", "Обзор проекта"),
            Self::Build => ("Build", "Сборка"),
            Self::Export => ("Export", "Экспорт"),
            Self::Modules => ("Modules & classes", "Модули и классы"),
            Self::Forms => ("Forms", "Формы"),
            Self::References => ("References", "Зависимости"),
            Self::Diagnostics => ("Diagnostics", "Диагностика"),
            Self::Office => ("Office", "Office"),
        };
        l.text(en, ru)
    }
    pub fn mark(self) -> &'static str {
        match self {
            Self::All => "≡",
            Self::Inspect => "◉",
            Self::Build => "◆",
            Self::Export => "↗",
            Self::Modules => "▤",
            Self::Forms => "▣",
            Self::References => "↔",
            Self::Diagnostics => "✓",
            Self::Office => "▧",
        }
    }
}
pub fn category(verb: &str) -> Option<Category> {
    Some(match verb {
        "inspect" | "validate" => Category::Inspect,
        "create-swp" | "create-project" | "build-project" | "build" | "batch-create-swp" => {
            Category::Build
        }
        "extract" | "export-project" | "export-project-full" => Category::Export,
        "replace" | "add-module" | "remove-module" | "rename-module" | "export-class"
        | "add-class" | "replace-class" => Category::Modules,
        "add-vbe-form"
        | "remove-form"
        | "add-form"
        | "preview-form"
        | "preview-vbe-form"
        | "export-form"
        | "verify-form"
        | "export-vbe-form"
        | "verify-vbe-form"
        | "extract-vbe-form-code"
        | "replace-vbe-form" => Category::Forms,
        "audit-references"
        | "plan-reference-paths"
        | "apply-reference-paths"
        | "list-references"
        | "add-reference"
        | "remove-reference"
        | "copy-references" => Category::References,
        "diagnose"
        | "compare-projects"
        | "verify-build"
        | "batch-validate"
        | "make-host-kit"
        | "make-rebuild-probe"
        | "check-rebuild-probe"
        | "check-host-report" => Category::Diagnostics,
        "office-inspect" | "office-extract" | "office-replace" => Category::Office,
        _ => return None,
    })
}
pub fn title(i: usize, l: Language) -> &'static str {
    match OPERATIONS[i].verb {
        "create-swp" => l.text("Create SWP from scratch", "Создать SWP с нуля"),
        "build-project" => l.text(
            "Rebuild existing project",
            "Пересобрать существующий проект",
        ),
        _ => OPERATIONS[i].title(l),
    }
}
pub fn filtered(cat: Category, query: &str) -> Vec<usize> {
    let terms = query.to_lowercase();
    OPERATIONS
        .iter()
        .enumerate()
        .filter(|(i, op)| {
            let cat_match =
                cat == Category::All || !terms.trim().is_empty() || category(op.verb) == Some(cat);
            let hay = format!(
                "{} {} {} {} {}",
                op.en,
                op.ru,
                op.verb,
                title(*i, Language::English),
                title(*i, Language::Russian)
            )
            .to_lowercase();
            cat_match && terms.split_whitespace().all(|term| hay.contains(term))
        })
        .map(|(i, _)| i)
        .collect()
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub language: String,
    pub theme: Theme,
    pub remember: bool,
    inputs: BTreeMap<String, Vec<String>>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: String::new(),
            theme: Theme::System,
            remember: true,
            inputs: BTreeMap::new(),
        }
    }
}
fn key(i: usize) -> String {
    let op = &OPERATIONS[i];
    format!("{}{}", op.verb, if op.native { "-native" } else { "" })
}
fn input(kind: FieldKind) -> bool {
    matches!(kind, FieldKind::OpenFile(_) | FieldKind::OpenDirectory)
}
impl Preferences {
    pub fn fields(&self, i: usize) -> Vec<String> {
        let op = &OPERATIONS[i];
        let saved = self.inputs.get(&key(i));
        op.fields
            .iter()
            .enumerate()
            .map(|(n, f)| {
                if self.remember && input(f.kind) {
                    saved
                        .and_then(|s| s.get(n))
                        .filter(|s| s.len() <= 32768)
                        .cloned()
                        .unwrap_or_default()
                } else {
                    String::new()
                }
            })
            .collect()
    }
    pub fn remember_fields(&mut self, i: usize, fields: &[String]) {
        if self.remember && fields.len() == OPERATIONS[i].fields.len() {
            self.inputs.insert(
                key(i),
                fields
                    .iter()
                    .zip(OPERATIONS[i].fields)
                    .map(|(v, f)| {
                        if input(f.kind) && v.len() <= 32768 {
                            v.clone()
                        } else {
                            String::new()
                        }
                    })
                    .collect(),
            );
        }
    }
    pub fn forget(&mut self) {
        self.inputs.clear();
    }
    pub fn read(path: &Path) -> Self {
        use std::io::Read;
        let mut data = String::new();
        if std::fs::File::open(path)
            .and_then(|f| f.take(1_048_577).read_to_string(&mut data))
            .is_ok()
            && data.len() <= 1_048_576
        {
            toml::from_str(&data).unwrap_or_default()
        } else {
            Self::default()
        }
    }
    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string(self).map_err(std::io::Error::other)?;
        if text.len() > 1_048_576 {
            return Err(std::io::Error::other("preferences too large"));
        }
        let parent = path
            .parent()
            .ok_or_else(|| std::io::Error::other("missing settings directory"))?;
        std::fs::create_dir_all(parent)?;
        std::fs::write(path, text)
    }
}
pub fn settings_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home.map(|h| h.join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| home.map(|h| h.join(".config")))
    }?;
    base.is_absolute()
        .then(|| base.join("vba-builder").join("focus.toml"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_operation_is_categorized_and_searchable() {
        assert_eq!(filtered(Category::All, "").len(), OPERATIONS.len());
        for (i, op) in OPERATIONS.iter().enumerate() {
            assert!(category(op.verb).is_some());
            assert!(filtered(Category::All, op.verb).contains(&i));
            assert!(filtered(Category::Office, title(i, Language::Russian)).contains(&i));
        }
        let total: usize = CATEGORIES
            .iter()
            .skip(1)
            .map(|&c| filtered(c, "").len())
            .sum();
        assert_eq!(total, OPERATIONS.len());
        assert!(filtered(Category::All, "not-an-operation").is_empty());
    }
    #[test]
    fn preferences_only_remember_input_paths() {
        let i = OPERATIONS
            .iter()
            .position(|op| op.verb == "build-project")
            .unwrap();
        let mut p = Preferences::default();
        p.remember_fields(
            i,
            &["original.swp".into(), "inputs".into(), "output.swp".into()],
        );
        let encoded = toml::to_string(&p).unwrap();
        assert!(!encoded.contains("output.swp"));
        let mut p: Preferences = toml::from_str(&encoded).unwrap();
        assert_eq!(p.fields(i), ["original.swp", "inputs", ""]);
        p.forget();
        assert_eq!(p.fields(i), ["", "", ""]);
    }
}
