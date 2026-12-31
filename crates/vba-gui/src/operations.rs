//! Safe, platform-independent metadata for the native launcher.
use std::{ffi::OsString, path::Path};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Language {
    English,
    Russian,
}
impl Language {
    pub fn text(self, en: &'static str, ru: &'static str) -> &'static str {
        match self {
            Self::English => en,
            Self::Russian => ru,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FieldKind {
    OpenFile(&'static str),
    SaveFile(&'static str),
    OpenDirectory,
    NewDirectory(&'static str),
    Text,
}

#[derive(Clone, Copy)]
pub struct Field {
    pub en: &'static str,
    pub ru: &'static str,
    pub kind: FieldKind,
}
impl Field {
    pub fn label(self, lang: Language) -> &'static str {
        lang.text(self.en, self.ru)
    }
}

pub struct Operation {
    pub en: &'static str,
    pub ru: &'static str,
    pub verb: &'static str,
    pub fields: &'static [Field],
    pub native: bool,
}
impl Operation {
    pub fn title(&self, lang: Language) -> &'static str {
        lang.text(self.en, self.ru)
    }
}
use FieldKind::*;
const fn field(en: &'static str, ru: &'static str, kind: FieldKind) -> Field {
    Field { en, ru, kind }
}
const PROJECT: Field = field("VBA project", "Проект VBA", OpenFile("swp;bin"));
const ANY_PROJECT: Field = field(
    "Project file",
    "Файл проекта",
    OpenFile("swp;bin;xlsm;docm;pptm"),
);
const OFFICE: Field = field("Office file", "Файл Office", OpenFile("xlsm;docm;pptm"));
const TEMPLATE: Field = field("Template project", "Исходный проект", OpenFile("swp;bin"));
const DONOR: Field = field("Donor project", "Проект-донор", OpenFile("swp;bin"));
const MANIFEST: Field = field("Manifest TOML", "Манифест TOML", OpenFile("toml"));
const OUTPUT: Field = field("New output file", "Новый выходной файл", SaveFile(""));
const MODULE: Field = field("Module / reference name", "Имя модуля / ссылки", Text);
const SOURCE: Field = field("Source file", "Исходный код", OpenFile("bas;cls;txt"));
const CLS: Field = field("Class source", "Исходник класса", OpenFile("cls"));
const FRM: Field = field("FRM file", "Файл FRM", OpenFile("frm"));
const FRX: Field = field("FRX file", "Файл FRX", OpenFile("frx"));
const CP: Field = field("Code page", "Кодовая страница", Text);
const DIR: Field = field("Existing directory", "Существующая папка", OpenDirectory);
const NEW_DIR: Field = field("New directory", "Новая папка", NewDirectory("VBA-output"));
const TOML: Field = field("TOML file", "Файл TOML", OpenFile("toml"));
const NEW_TOML: Field = field("New local TOML", "Новый локальный TOML", SaveFile("toml"));
const NEW_BIN: Field = field("New BIN file", "Новый файл BIN", SaveFile("bin"));
const NEW_SWP: Field = field("New SWP file", "Новый файл SWP", SaveFile("swp"));
const NEW_CLS: Field = field("New CLS file", "Новый файл CLS", SaveFile("cls"));
macro_rules! op {
    ($en:literal,$ru:literal,$verb:literal,[$($field:expr),+]) => { Operation{en:$en,ru:$ru,verb:$verb,fields:&[$($field),+],native:false} };
    ($en:literal,$ru:literal,$verb:literal,[$($field:expr),+],native) => { Operation{en:$en,ru:$ru,verb:$verb,fields:&[$($field),+],native:true} };
}

pub const OPERATIONS: &[Operation] = &[
    op!(
        "Inspect VBA project",
        "Просмотр проекта VBA",
        "inspect",
        [PROJECT]
    ),
    op!(
        "Validate project",
        "Проверка проекта",
        "validate",
        [PROJECT]
    ),
    op!(
        "Create SWP from sources",
        "Создать SWP из исходников",
        "create-swp",
        [MANIFEST, NEW_SWP]
    ),
    op!(
        "Create raw VBA project",
        "Создать чистый проект BIN",
        "create-project",
        [MANIFEST, NEW_BIN]
    ),
    op!(
        "Export project sources",
        "Экспорт проекта с манифестом",
        "export-project",
        [TEMPLATE, NEW_DIR]
    ),
    op!(
        "Export project with FRM / FRX",
        "Полный экспорт проекта с FRM / FRX",
        "export-project-full",
        [TEMPLATE, NEW_DIR]
    ),
    op!(
        "Rebuild from sources",
        "Сборка проекта из исходников",
        "build-project",
        [TEMPLATE, DIR, OUTPUT]
    ),
    op!(
        "Import FRM / FRX",
        "Импорт формы FRM / FRX",
        "add-vbe-form",
        [TEMPLATE, FRM, FRX, CP, OUTPUT]
    ),
    op!(
        "Inspect Office project",
        "Просмотр VBA в Office",
        "office-inspect",
        [OFFICE]
    ),
    op!(
        "Extract Office VBA",
        "Извлечь VBA из Office",
        "office-extract",
        [OFFICE, NEW_BIN]
    ),
    op!(
        "Replace Office code",
        "Заменить код в Office",
        "office-replace",
        [OFFICE, MODULE, SOURCE, OUTPUT]
    ),
    op!(
        "Audit registered libraries",
        "Аудит зарегистрированных библиотек",
        "audit-references",
        [ANY_PROJECT]
    ),
    op!(
        "Plan library paths",
        "План восстановления путей библиотек",
        "plan-reference-paths",
        [PROJECT, NEW_TOML]
    ),
    op!(
        "Apply library path plan",
        "Применить план путей библиотек",
        "apply-reference-paths",
        [PROJECT, TOML, OUTPUT]
    ),
    op!(
        "Diagnostic report",
        "Диагностический отчёт",
        "diagnose",
        [ANY_PROJECT, NEW_TOML]
    ),
    op!(
        "Compare VBA projects",
        "Сравнить проекты VBA",
        "compare-projects",
        [
            field("First project", "Первый проект", ANY_PROJECT.kind),
            field("Second project", "Второй проект", ANY_PROJECT.kind)
        ]
    ),
    op!(
        "Verify repeated build",
        "Проверить повторяемость сборки",
        "verify-build",
        [
            MANIFEST,
            field("Format: swp or bin", "Формат: swp или bin", Text)
        ]
    ),
    op!(
        "Batch validate",
        "Пакетная проверка",
        "batch-validate",
        [DIR]
    ),
    op!(
        "Batch create SWP",
        "Пакетное создание SWP",
        "batch-create-swp",
        [DIR, NEW_DIR]
    ),
    op!(
        "Create host test kit",
        "Создать комплект испытаний",
        "make-host-kit",
        [field(
            "New kit directory",
            "Новая папка испытаний",
            NewDirectory("VBA-host-kit")
        )]
    ),
    op!(
        "Create SWP differential probe",
        "Создать комплект диагностики SWP",
        "make-rebuild-probe",
        [TEMPLATE, NEW_DIR]
    ),
    op!(
        "Check SWP differential probe",
        "Проверить комплект диагностики SWP",
        "check-rebuild-probe",
        [DIR]
    ),
    op!(
        "Check host test report",
        "Проверить отчёт испытаний",
        "check-host-report",
        [TOML, ANY_PROJECT]
    ),
    op!(
        "List references",
        "Список зависимостей",
        "list-references",
        [PROJECT]
    ),
    op!(
        "Add registered reference",
        "Добавить зарегистрированную ссылку",
        "add-reference",
        [TEMPLATE, TOML, OUTPUT]
    ),
    op!(
        "Remove reference",
        "Удалить ссылку",
        "remove-reference",
        [TEMPLATE, MODULE, OUTPUT]
    ),
    op!(
        "Copy references",
        "Скопировать зависимости",
        "copy-references",
        [TEMPLATE, DONOR, OUTPUT]
    ),
    op!(
        "Extract code (flat)",
        "Извлечь код без манифеста",
        "extract",
        [PROJECT, NEW_DIR]
    ),
    op!(
        "Replace module code",
        "Заменить код модуля",
        "replace",
        [TEMPLATE, MODULE, SOURCE, OUTPUT]
    ),
    op!(
        "Rebuild flat export",
        "Собрать из плоского экспорта",
        "build",
        [TEMPLATE, DIR, OUTPUT]
    ),
    op!(
        "Add module",
        "Добавить стандартный модуль",
        "add-module",
        [TEMPLATE, MODULE, SOURCE, OUTPUT]
    ),
    op!(
        "Remove module",
        "Удалить модуль",
        "remove-module",
        [TEMPLATE, MODULE, OUTPUT]
    ),
    op!(
        "Rename module",
        "Переименовать модуль",
        "rename-module",
        [
            TEMPLATE,
            field("Old name", "Старое имя", Text),
            field("New name", "Новое имя", Text),
            OUTPUT
        ]
    ),
    op!(
        "Remove form",
        "Удалить форму",
        "remove-form",
        [TEMPLATE, MODULE, OUTPUT]
    ),
    op!(
        "Copy form from donor",
        "Скопировать форму из донора",
        "add-form",
        [TEMPLATE, DONOR, MODULE, OUTPUT]
    ),
    op!(
        "Export class (UTF-8)",
        "Экспорт класса (UTF-8)",
        "export-class",
        [TEMPLATE, MODULE, NEW_CLS]
    ),
    op!(
        "Export class (native encoding)",
        "Экспорт класса (родная кодировка)",
        "export-class",
        [TEMPLATE, MODULE, NEW_CLS],
        native
    ),
    op!(
        "Add class (UTF-8)",
        "Добавить класс (UTF-8)",
        "add-class",
        [TEMPLATE, MODULE, CLS, OUTPUT]
    ),
    op!(
        "Add class (native encoding)",
        "Добавить класс (родная кодировка)",
        "add-class",
        [TEMPLATE, MODULE, CLS, OUTPUT],
        native
    ),
    op!(
        "Replace class (UTF-8)",
        "Заменить класс (UTF-8)",
        "replace-class",
        [TEMPLATE, MODULE, CLS, OUTPUT]
    ),
    op!(
        "Replace class (native encoding)",
        "Заменить класс (родная кодировка)",
        "replace-class",
        [TEMPLATE, MODULE, CLS, OUTPUT],
        native
    ),
    op!(
        "Inspect form layout",
        "Просмотр свойств формы",
        "preview-form",
        [TEMPLATE, MODULE]
    ),
    op!(
        "Inspect native form pair layout",
        "Просмотр свойств пары FRM / FRX",
        "preview-vbe-form",
        [FRM, FRX, CP]
    ),
    op!(
        "Export form snapshot",
        "Экспорт снимка формы",
        "export-form",
        [TEMPLATE, MODULE, NEW_DIR]
    ),
    op!(
        "Verify form snapshot",
        "Проверить снимок формы",
        "verify-form",
        [TEMPLATE, MODULE, DIR]
    ),
    op!(
        "Export native form pair",
        "Экспорт пары FRM / FRX",
        "export-vbe-form",
        [TEMPLATE, MODULE, NEW_DIR]
    ),
    op!(
        "Verify native form pair",
        "Проверить пару FRM / FRX",
        "verify-vbe-form",
        [FRM, FRX, CP]
    ),
    op!(
        "Extract form code",
        "Извлечь код формы",
        "extract-vbe-form-code",
        [
            FRM,
            FRX,
            CP,
            field("New code file", "Новый файл кода", SaveFile("txt"))
        ]
    ),
    op!(
        "Replace form from pair",
        "Заменить форму из FRM / FRX",
        "replace-vbe-form",
        [TEMPLATE, MODULE, FRM, FRX, OUTPUT]
    ),
];

pub fn args(index: usize, values: &[OsString]) -> Result<Vec<OsString>, &'static str> {
    let op = OPERATIONS.get(index).ok_or("Select an operation.")?;
    if values.len() != op.fields.len()
        || values.iter().any(|v| v.to_string_lossy().trim().is_empty())
    {
        return Err("Complete all required fields.");
    }
    let mut result = vec![OsString::from(op.verb)];
    result.extend(values.iter().cloned());
    if op.native {
        result.push(OsString::from("--native"));
    }
    Ok(result)
}
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
pub fn scale(n: i32, dpi: u32) -> i32 {
    (i64::from(n) * i64::from(dpi.clamp(48, 768)) / 96) as i32
}
pub fn sibling_cli(gui: &Path) -> Result<std::path::PathBuf, &'static str> {
    let folder = gui.parent().ok_or("GUI installation directory missing.")?;
    Ok(folder.join(if cfg!(windows) {
        "vba-builder.exe"
    } else {
        "vba-builder"
    }))
}

/// Existing folder selection never creates an output directory.
pub fn next_output_folder(parent: &Path, leaf: &str) -> Option<std::path::PathBuf> {
    // Treat any error other than NotFound as unsafe, including a broken symlink.
    for i in 0..1000 {
        let path = parent.join(if i == 0 {
            leaf.to_owned()
        } else {
            format!("{leaf}-{i}")
        });
        match std::fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(path),
            Ok(_) => continue,
            Err(_) => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_operations_have_localized_fields_and_literal_arguments() {
        let mut unique = std::collections::BTreeSet::new();
        for (i, op) in OPERATIONS.iter().enumerate() {
            assert!(unique.insert((op.verb, op.native)));
            assert!(
                !op.title(Language::English).is_empty() && !op.title(Language::Russian).is_empty()
            );
            assert!(!op.fields.is_empty() && op.fields.len() <= 5);
            for f in op.fields {
                assert!(!f.label(Language::Russian).is_empty());
                match f.kind {
                    Text | OpenDirectory => {}
                    OpenFile(e) | NewDirectory(e) => assert!(!e.is_empty()),
                    SaveFile(_) => {}
                }
            }
            let values = vec![OsString::from("C:\\literal ; & имя"); op.fields.len()];
            let a = args(i, &values).unwrap();
            assert_eq!(a[0], op.verb);
            assert_eq!(&a[1..1 + values.len()], &values);
            assert_eq!(a.len(), 1 + values.len() + usize::from(op.native));
            if op.native {
                assert_eq!(a.last().unwrap(), "--native");
            }
            assert!(args(i, &[]).is_err());
        }
        // Every CLI verb in its published help is represented.
        let cli = include_str!("../../vba-cli/src/main.rs");
        let help = cli
            .split("Experimental standalone VBA serialization;")
            .next()
            .unwrap();
        let verbs: std::collections::BTreeSet<_> = help
            .split(r"\n  vba-builder ")
            .skip(1)
            .filter_map(|s| s.split_ascii_whitespace().next())
            .collect();
        let gui: std::collections::BTreeSet<_> = OPERATIONS.iter().map(|o| o.verb).collect();
        assert_eq!(gui, verbs);
        assert!(args(usize::MAX, &[]).is_err());
        assert_eq!(
            sibling_cli(Path::new("folder/gui.exe")).unwrap(),
            Path::new(if cfg!(windows) {
                "folder/vba-builder.exe"
            } else {
                "folder/vba-builder"
            })
        );
    }
    #[test]
    fn dpi_geometry_scales_at_common_windows_settings() {
        for (dpi, expected) in [(96, 100), (120, 125), (144, 150), (192, 200), (288, 300)] {
            assert_eq!(scale(100, dpi), expected);
            assert!(scale(740, dpi) > scale(634 + 86, dpi));
            assert!(scale(600, dpi) > scale(370 + 210, dpi));
        }
    }

    #[test]
    fn new_folder_is_not_created_or_overwritten() {
        let parent =
            std::env::temp_dir().join(format!("vba-gui-folder-test-{}", std::process::id()));
        std::fs::create_dir(&parent).unwrap();
        std::fs::create_dir(parent.join("VBA-output")).unwrap();
        let result = next_output_folder(&parent, "VBA-output").unwrap();
        assert_eq!(result, parent.join("VBA-output-1"));
        assert!(!result.exists());
        std::fs::remove_dir_all(parent).unwrap();
    }
}
