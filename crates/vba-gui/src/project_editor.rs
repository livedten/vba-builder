//! Focus multi-component workspace. Source and drafts stay local and in memory.
use crate::{code_editor::highlight, operations::Language};
use eframe::egui::{self, FontId, RichText};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
};
use vba_core::{Kind, manifest::Workspace};

const LIMIT: usize = 512 * 1024;

enum JobResult {
    Open(Arc<Workspace>),
    Saved(String),
}

#[derive(Default)]
pub struct ProjectEditor {
    input: String,
    output: String,
    work: Option<Arc<Workspace>>,
    drafts: BTreeMap<usize, String>,
    tabs: Vec<usize>,
    selected: Option<usize>,
    query: String,
    replacement: String,
    full: bool,
    worker: Option<Receiver<Result<JobResult, String>>>,
    message: String,
    confirm_discard: bool,
}

impl ProjectEditor {
    fn open_tab(&mut self, i: usize) {
        if !self.tabs.contains(&i) {
            self.tabs.push(i);
        }
        self.selected = Some(i);
    }

    fn start(&mut self, job: impl FnOnce() -> Result<JobResult, String> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        match std::thread::Builder::new().spawn(move || {
            let _ = tx.send(job());
        }) {
            Ok(_) => {
                self.worker = Some(rx);
                self.message.clear();
            }
            Err(e) => self.message = e.to_string(),
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, lang: Language) {
        let t = |en, ru| lang.text(en, ru);
        if let Some(rx) = &self.worker {
            match rx.try_recv() {
                Ok(result) => {
                    self.worker = None;
                    match result {
                        Ok(JobResult::Open(work)) => {
                            self.work = Some(work);
                            self.drafts.clear();
                            self.tabs.clear();
                            self.selected = None;
                            self.full = true;
                            self.confirm_discard = false;
                            if self
                                .work
                                .as_ref()
                                .is_some_and(|w| !w.components().is_empty())
                            {
                                self.open_tab(0);
                            }
                            self.message =
                                t("Project opened in memory.", "Проект открыт в памяти.").into();
                        }
                        Ok(JobResult::Saved(message)) => self.message = message,
                        Err(e) => self.message = e,
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.worker = None;
                    self.message = t("Worker disconnected.", "Фоновый процесс прерван.").into();
                }
                Err(TryRecvError::Empty) => ui
                    .ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100)),
            }
        }
        let busy = self.worker.is_some();
        ui.heading(t("Project workspace", "Рабочая область проекта"));
        ui.label(t(
            "Standalone VBA / SWP · original remains unchanged · no execution",
            "Автономный VBA / SWP · оригинал неизменен · без выполнения",
        ));
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.input)
                        .hint_text(t("Original project", "Исходный проект"))
                        .desired_width((ui.available_width() - 100.).max(60.)),
                );
                if ui.button(t("Browse…", "Обзор…")).clicked()
                    && let Some(p) = rfd::FileDialog::new().pick_file()
                {
                    self.input = p.to_string_lossy().into_owned();
                }
            });
            if !self.drafts.is_empty() {
                ui.checkbox(
                    &mut self.confirm_discard,
                    t(
                        "Discard drafts when opening another project",
                        "Отбросить черновики при открытии другого проекта",
                    ),
                );
            }
            if ui
                .add_enabled(
                    !self.input.trim().is_empty()
                        && (self.drafts.is_empty() || self.confirm_discard),
                    egui::Button::new(t("Open project", "Открыть проект")),
                )
                .clicked()
            {
                let path = PathBuf::from(&self.input);
                self.start(move || {
                    Workspace::open(&path)
                        .map(|w| JobResult::Open(Arc::new(w)))
                        .map_err(|e| e.to_string())
                });
            }
        });
        if busy {
            ui.spinner();
        }
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        let Some(work) = self.work.clone() else {
            return;
        };
        ui.label(format!(
            "{} · CP {} · {} {}",
            work.name(),
            work.code_page(),
            self.drafts.len(),
            t("changed", "изменено")
        ));
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(t("Search project", "Поиск по проекту"));
                ui.add(egui::TextEdit::singleline(&mut self.query).desired_width(140.));
                ui.label(t("Replace with", "Заменить на"));
                ui.add(egui::TextEdit::singleline(&mut self.replacement).desired_width(140.));
                if ui
                    .add_enabled(
                        !self.query.is_empty(),
                        egui::Button::new(t(
                            "Replace in editable components",
                            "Заменить в редактируемых компонентах",
                        )),
                    )
                    .clicked()
                {
                    match replace_all(&work, &self.drafts, &self.query, &self.replacement) {
                        Ok(next) => {
                            self.drafts = next;
                            self.message.clear();
                        }
                        Err(e) => self.message = e,
                    }
                }
            });
            let mut select = None;
            egui::ScrollArea::vertical()
                .id_salt("workspace_tree")
                .max_height(200.)
                .show(ui, |ui| {
                    for (kind, label) in [
                        (Kind::Standard, t("Modules", "Модули")),
                        (Kind::Class, t("Classes", "Классы")),
                        (Kind::Form, t("Forms (code)", "Формы (код)")),
                        (Kind::Document, t("Documents", "Документы")),
                        (Kind::Other, t("Other", "Прочее")),
                    ] {
                        if !work.components().iter().any(|c| c.kind == kind) {
                            continue;
                        }
                        egui::CollapsingHeader::new(label)
                            .default_open(true)
                            .show(ui, |ui| {
                                for (i, c) in work
                                    .components()
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, c)| c.kind == kind)
                                {
                                    let body = self.drafts.get(&i).unwrap_or(&c.body);
                                    let count = if self.query.is_empty() {
                                        0
                                    } else {
                                        body.matches(&self.query).count()
                                    };
                                    let mut label = c.name.clone();
                                    if self.drafts.contains_key(&i) {
                                        label.push_str(" *");
                                    }
                                    if !c.editable {
                                        label.push_str(" 🔒");
                                    }
                                    if !self.query.is_empty() {
                                        label.push_str(&format!(" ({count})"));
                                    }
                                    if ui
                                        .selectable_label(self.selected == Some(i), label)
                                        .clicked()
                                    {
                                        select = Some(i);
                                    }
                                }
                            });
                    }
                });
            if let Some(i) = select {
                self.open_tab(i);
            }
            let mut close = None;
            ui.horizontal_wrapped(|ui| {
                for &i in &self.tabs {
                    let c = &work.components()[i];
                    let label = format!(
                        "{}{}",
                        c.name,
                        if self.drafts.contains_key(&i) {
                            " *"
                        } else {
                            ""
                        }
                    );
                    if ui
                        .selectable_label(self.selected == Some(i), label)
                        .clicked()
                    {
                        self.selected = Some(i);
                    }
                    if ui
                        .small_button("×")
                        .on_hover_text(t(
                            "Close tab; retain draft",
                            "Закрыть вкладку, сохранив черновик",
                        ))
                        .clicked()
                    {
                        close = Some(i);
                    }
                }
            });
            if let Some(i) = close {
                self.tabs.retain(|&j| j != i);
                if self.selected == Some(i) {
                    self.selected = self.tabs.last().copied();
                }
            }
            if let Some(i) = self.selected {
                let c = &work.components()[i];
                ui.label(RichText::new(format!("{} — {}", c.name, c.kind)).strong());
                if !c.editable {
                    ui.label(t("Read-only component", "Компонент только для чтения"));
                    let mut preview: String = c.body.chars().take(32_768).collect();
                    egui::ScrollArea::both()
                        .id_salt("workspace_read_only")
                        .max_height(260.)
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut preview)
                                    .interactive(false)
                                    .font(FontId::monospace(13.))
                                    .desired_width(600.),
                            );
                        });
                } else {
                    if ui
                        .add_enabled(
                            self.drafts.contains_key(&i),
                            egui::Button::new(t("Reset component", "Сбросить компонент")),
                        )
                        .clicked()
                    {
                        self.drafts.remove(&i);
                    }
                    let mut body = self.drafts.get(&i).unwrap_or(&c.body).clone();
                    let color = ui.visuals().text_color();
                    let dark = ui.visuals().dark_mode;
                    let mut layouter = |ui: &egui::Ui, text: &str, _: f32| {
                        let mut job = highlight(text, color, dark);
                        job.wrap.max_width = f32::INFINITY;
                        ui.fonts(|f| f.layout_job(job))
                    };
                    egui::ScrollArea::both()
                        .id_salt(("workspace_code", i))
                        .max_height(360.)
                        .show(ui, |ui| {
                            ui.horizontal_top(|ui| {
                                let lines = body.bytes().filter(|b| *b == b'\n').count() + 1;
                                let numbers = (1..=lines)
                                    .map(|n| n.to_string())
                                    .collect::<Vec<_>>()
                                    .join("\n");
                                ui.label(
                                    RichText::new(numbers).font(FontId::monospace(13.)).weak(),
                                );
                                ui.add(
                                    egui::TextEdit::multiline(&mut body)
                                        .id_salt(("component", i))
                                        .code_editor()
                                        .font(FontId::monospace(13.))
                                        .desired_width(600.)
                                        .desired_rows(12)
                                        .layouter(&mut layouter),
                                );
                            });
                        });
                    if body.len() <= LIMIT {
                        if body == c.body {
                            self.drafts.remove(&i);
                        } else {
                            self.drafts.insert(i, body);
                        }
                    } else {
                        self.message =
                            t("Draft size limit exceeded.", "Превышен лимит черновика.").into();
                    }
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.output)
                        .hint_text(t("New output folder or file", "Новая папка или файл"))
                        .desired_width((ui.available_width() - 100.).max(60.)),
                );
                if ui.button(t("Parent…", "Родитель…")).clicked()
                    && let Some(p) = rfd::FileDialog::new().pick_folder()
                {
                    self.output = p.join("workspace-edited").to_string_lossy().into_owned();
                }
            });
            ui.checkbox(
                &mut self.full,
                t(
                    "Native FRM/FRX export (fail if unsupported)",
                    "Экспорт FRM/FRX (отказ при неподдерживаемой форме)",
                ),
            );
            let mut action = None;
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(t("Validate drafts", "Проверить черновики"))
                    .clicked()
                {
                    action = Some(0);
                }
                if ui
                    .add_enabled(
                        !self.output.trim().is_empty(),
                        egui::Button::new(t("Save source tree", "Сохранить дерево исходников")),
                    )
                    .clicked()
                {
                    action = Some(1);
                }
                if ui
                    .add_enabled(
                        !self.output.trim().is_empty(),
                        egui::Button::new(t("Rebuild to new file", "Пересобрать в новый файл")),
                    )
                    .clicked()
                {
                    action = Some(2);
                }
            });
            if let Some(action) = action {
                let drafts = self.drafts.clone();
                let output = PathBuf::from(&self.output);
                let full = self.full;
                let ru = lang == Language::Russian;
                self.start(move || {
                    let message = match action {
                        0 => work.validate_drafts(&drafts).map(|n| {
                            format!(
                                "{n} {}",
                                if ru {
                                    "черновиков: идентичность и кодировка проверены (не компиляция)"
                                } else {
                                    "drafts: identity and encoding verified (not compilation)"
                                }
                            )
                        }),
                        1 => work.write_sources(&drafts, &output, full).map(|m| {
                            format!(
                                "{}: {}",
                                if ru {
                                    "Сохранено компонентов"
                                } else {
                                    "Components saved"
                                },
                                m.components.len()
                            )
                        }),
                        _ => work.build(&drafts, &output).map(|r| {
                            format!(
                                "{}: {} · {} bytes · {}",
                                if ru {
                                    "Изменено компонентов"
                                } else {
                                    "Changed components"
                                },
                                r.changed,
                                r.bytes,
                                if ru {
                                    "проверка в хосте обязательна"
                                } else {
                                    "host testing required"
                                }
                            )
                        }),
                    };
                    message.map(JobResult::Saved).map_err(|e| e.to_string())
                });
            }
        });
    }
}

/// Literal replacement is atomic across all editable components.
fn replace_all(
    work: &Workspace,
    drafts: &BTreeMap<usize, String>,
    query: &str,
    replacement: &str,
) -> Result<BTreeMap<usize, String>, String> {
    let mut next = drafts.clone();
    if query.is_empty() {
        return Ok(next);
    }
    for (i, c) in work
        .components()
        .iter()
        .enumerate()
        .filter(|(_, c)| c.editable)
    {
        let body = next.get(&i).unwrap_or(&c.body);
        let count = body.matches(query).count();
        let size = body
            .len()
            .saturating_sub(count.saturating_mul(query.len()))
            .saturating_add(count.saturating_mul(replacement.len()));
        if size > LIMIT {
            return Err("Workspace replacement exceeds draft limit".into());
        }
        let body = body.replace(query, replacement);
        if body == c.body {
            next.remove(&i);
        } else {
            next.insert(i, body);
        }
    }
    work.validate_drafts(&next).map_err(|e| e.to_string())?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_tabs_and_replacement_are_independent() {
        let root =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/create/project.toml");
        let path = std::env::temp_dir().join(format!(
            "vba-workspace-ui-{}-{}.swp",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        vba_core::create::build_swp(&root, &path).unwrap();
        let work = Arc::new(Workspace::open(&path).unwrap());
        std::fs::remove_file(&path).unwrap();
        let drafts = replace_all(
            &work,
            &BTreeMap::new(),
            "Option Explicit",
            "Option Explicit\n' updated",
        )
        .unwrap();
        assert_eq!(drafts.len(), 2);
        assert!(replace_all(&work, &drafts, "updated", "😀").is_err());
        assert_eq!(drafts.len(), 2);
        let mut editor = ProjectEditor {
            work: Some(work),
            drafts,
            ..Default::default()
        };
        editor.open_tab(0);
        editor.open_tab(1);
        editor.open_tab(0);
        assert_eq!(editor.tabs, [0, 1]);
        assert_eq!(editor.selected, Some(0));
        let ctx = egui::Context::default();
        for lang in [Language::Russian, Language::English] {
            let frame = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| editor.ui(ui, lang));
            });
            assert!(!frame.shapes.is_empty());
            assert_eq!(editor.drafts.len(), 2);
        }
    }
}
