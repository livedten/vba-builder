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
/// Layout preferences contain no source, project path, selection or credentials.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DesignerLayout {
    pub inspector_width: u16,
    pub zoom_percent: u16,
    pub grid: bool,
    pub snap: bool,
    pub grid_points: u32,
}
impl Default for DesignerLayout {
    fn default() -> Self {
        Self {
            inspector_width: 245,
            zoom_percent: 100,
            grid: true,
            snap: false,
            grid_points: 6,
        }
    }
}
impl DesignerLayout {
    pub fn bounded(self) -> Self {
        Self {
            inspector_width: self.inspector_width.clamp(180, 480),
            zoom_percent: self.zoom_percent.clamp(25, 200),
            grid_points: self.grid_points.clamp(2, 24),
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorkspaceLayout {
    pub explorer_width: u16,
    pub explorer_hidden: bool,
    pub properties_open: bool,
    pub ai_sidebar: bool,
    pub output_panel: bool,
    pub problems_panel: bool,
    pub designer: DesignerLayout,
}
impl Default for WorkspaceLayout {
    fn default() -> Self {
        Self {
            explorer_width: 240,
            explorer_hidden: false,
            properties_open: false,
            ai_sidebar: false,
            output_panel: false,
            problems_panel: false,
            designer: DesignerLayout::default(),
        }
    }
}
impl WorkspaceLayout {
    pub fn bounded(self) -> Self {
        Self {
            explorer_width: self.explorer_width.clamp(150, 500),
            designer: self.designer.bounded(),
            ..self
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub language: String,
    pub theme: Theme,
    pub remember: bool,
    pub workspace_layout: WorkspaceLayout,
    pub standalone_designer: DesignerLayout,
    inputs: BTreeMap<String, Vec<String>>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: String::new(),
            theme: Theme::System,
            remember: true,
            workspace_layout: WorkspaceLayout::default(),
            standalone_designer: DesignerLayout::default(),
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
    fn layout_roundtrips_and_legacy_preferences_default() {
        let old: Preferences = toml::from_str("language = 'ru'\nremember = false\n").unwrap();
        assert_eq!(old.workspace_layout, WorkspaceLayout::default());
        let mut prefs = old;
        prefs.workspace_layout.explorer_width = 400;
        prefs.workspace_layout.explorer_hidden = true;
        prefs.workspace_layout.ai_sidebar = true;
        prefs.workspace_layout.designer.zoom_percent = 125;
        prefs.standalone_designer.inspector_width = 320;
        let serialized = toml::to_string(&prefs).unwrap();
        let restored: Preferences = toml::from_str(&serialized).unwrap();
        assert_eq!(prefs.workspace_layout, restored.workspace_layout);
        assert_eq!(prefs.standalone_designer, restored.standalone_designer);
        assert!(!restored.remember);
        let invalid = WorkspaceLayout {
            explorer_width: u16::MAX,
            designer: DesignerLayout {
                inspector_width: 0,
                zoom_percent: 0,
                grid_points: u32::MAX,
                ..DesignerLayout::default()
            },
            ..WorkspaceLayout::default()
        }
        .bounded();
        assert_eq!(invalid.explorer_width, 500);
        assert_eq!(invalid.designer.inspector_width, 180);
        assert_eq!(invalid.designer.zoom_percent, 25);
        assert_eq!(invalid.designer.grid_points, 24);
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
