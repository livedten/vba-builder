//! Focus multi-component workspace. Checkpoints are explicit local files.
use crate::ide_icons::{self, Icon};
use crate::{code_editor::highlight, form_designer::Designer, navigation, operations::Language};
use eframe::egui::{self, FontId, RichText};
use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
};
use vba_core::{
    Kind,
    manifest::{
        Workspace, WorkspaceEdit,
        session::{self, SessionState},
    },
    references::WorkspaceReferenceEdit,
};

fn activity_icon(ui: &mut egui::Ui, active: bool, icon: Icon) -> egui::Response {
    let tint = active.then(|| ui.visuals().selection.stroke.color);
    ide_icons::button(ui, icon, "", active, tint)
}

const LIMIT: usize = 512 * 1024;

const HISTORY_COUNT: usize = 32;
const HISTORY_BYTES: usize = 128 * 1024 * 1024;

struct Revision {
    work: Arc<Workspace>,
    drafts: BTreeMap<usize, String>,
    tabs: Vec<usize>,
    selected: Option<usize>,
    bytes: usize,
}

fn keep_revision(history: &mut VecDeque<Revision>, revision: Revision) {
    if revision.bytes > HISTORY_BYTES {
        history.clear();
        return;
    }
    while history.len() >= HISTORY_COUNT
        || history.iter().map(|r| r.bytes).sum::<usize>() + revision.bytes > HISTORY_BYTES
    {
        history.pop_front();
    }
    history.push_back(revision);
}

enum JobResult {
    Open(Arc<Workspace>),
    Restore(Box<session::Session>),
    Stage(Arc<Workspace>, Option<String>),
    Design(usize, Arc<vba_core::vbeform::LayoutSession>),
    Saved(String),
}

#[derive(Default)]
pub struct ProjectEditor {
    new_project_requested: bool,
    file_panel: bool,
    management_panel: bool,
    search_panel: bool,
    build_panel: bool,
    output_panel: bool,
    problems_panel: bool,
    explorer_hidden: bool,
    explorer_width: f32,
    structure_requested: bool,
    properties_open: bool,
    ai_sidebar: bool,
    explorer_filter: String,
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
    new_name: String,
    new_cp: String,
    raw_project: bool,
    component_name: String,
    confirm_remove: bool,
    generation: u64,
    jump: Option<std::ops::Range<usize>>,
    completion: bool,
    designer: Option<(usize, Designer)>,
    designer_layout: crate::focus_model::DesignerLayout,
    baseline: Option<Arc<Workspace>>,
    undo: VecDeque<Revision>,
    redo: VecDeque<Revision>,
    source_dir: String,
    source_template: String,
    bundle_template: bool,
    session_path: String,
    reference_remove: String,
    confirm_reference_remove: bool,
    ai: crate::ai_panel::AiPanel,
}

impl ProjectEditor {
    pub fn layout(&self) -> crate::focus_model::WorkspaceLayout {
        crate::focus_model::WorkspaceLayout {
            explorer_width: if self.explorer_width <= 0. {
                240
            } else {
                self.explorer_width.round() as u16
            },
            explorer_hidden: self.explorer_hidden,
            properties_open: self.properties_open,
            ai_sidebar: self.ai_sidebar,
            output_panel: self.output_panel,
            problems_panel: self.problems_panel,
            designer: self
                .designer
                .as_ref()
                .map_or(self.designer_layout, |(_, d)| d.layout()),
        }
        .bounded()
    }

    pub fn apply_layout(&mut self, layout: crate::focus_model::WorkspaceLayout) {
        let layout = layout.bounded();
        self.explorer_width = f32::from(layout.explorer_width);
        self.explorer_hidden = layout.explorer_hidden;
        self.properties_open = layout.properties_open;
        self.ai_sidebar = layout.ai_sidebar;
        self.output_panel = layout.output_panel;
        self.problems_panel = layout.problems_panel;
        self.designer_layout = layout.designer;
        if let Some((_, designer)) = &mut self.designer {
            designer.apply_layout(layout.designer);
        }
    }

    pub fn request_new_project(&mut self) {
        self.new_project_requested = true;
    }

    fn revision(&self) -> Option<Revision> {
        let work = self.work.clone()?;
        let bytes = work
            .history_bytes()
            .saturating_add(self.drafts.values().map(String::len).sum::<usize>());
        Some(Revision {
            work,
            drafts: self.drafts.clone(),
            tabs: self.tabs.clone(),
            selected: self.selected,
            bytes,
        })
    }

    fn record_revision(&mut self) {
        self.confirm_discard = false;
        self.confirm_reference_remove = false;
        self.redo.clear();
        if let Some(revision) = self.revision() {
            keep_revision(&mut self.undo, revision);
        }
    }

    fn restore_revision(&mut self, redo: bool) -> bool {
        let previous = if redo {
            self.redo.pop_back()
        } else {
            self.undo.pop_back()
        };
        let Some(previous) = previous else {
            return false;
        };
        if let Some(current) = self.revision() {
            keep_revision(if redo { &mut self.undo } else { &mut self.redo }, current);
        }
        self.work = Some(previous.work);
        self.drafts = previous.drafts;
        self.tabs = previous.tabs;
        self.selected = previous.selected;
        self.generation = self.generation.wrapping_add(1);
        self.jump = None;
        self.completion = false;
        self.confirm_remove = false;
        self.confirm_reference_remove = false;
        self.confirm_discard = false;
        self.designer = None;
        true
    }

    fn open_tab(&mut self, i: usize) {
        if !self.tabs.contains(&i) {
            self.tabs.push(i);
        }
        if self.selected != Some(i) {
            self.confirm_remove = false;
        }
        self.selected = Some(i);
    }

    fn navigate(&mut self, i: usize, span: std::ops::Range<usize>) {
        self.open_tab(i);
        self.jump = Some(span);
    }

    fn start(&mut self, job: impl FnOnce() -> Result<JobResult, String> + Send + 'static) {
        if self.worker.is_some() {
            return;
        }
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
                            self.explorer_filter.clear();
                            self.file_panel = false;
                            self.reference_remove.clear();
                            self.confirm_reference_remove = false;
                            self.baseline = Some(work.clone());
                            self.undo.clear();
                            self.redo.clear();
                            self.generation = self.generation.wrapping_add(1);
                            self.jump = None;
                            self.completion = false;
                            self.designer = None;
                            self.work = Some(work);
                            self.drafts.clear();
                            self.tabs.clear();
                            self.selected = None;
                            self.full = true;
                            self.confirm_discard = false;
                            if let Some(index) = self.work.as_ref().and_then(|w| {
                                let components = w.components();
                                components
                                    .iter()
                                    .position(|c| c.editable && c.kind == Kind::Standard)
                                    .or_else(|| components.iter().position(|c| c.editable))
                                    .or_else(|| (!components.is_empty()).then_some(0))
                            }) {
                                self.open_tab(index);
                            }
                            self.message =
                                t("Project opened in memory.", "Проект открыт в памяти.").into();
                        }
                        Ok(JobResult::Restore(session)) => {
                            let session::Session {
                                work,
                                baseline,
                                state,
                            } = *session;
                            self.reference_remove.clear();
                            self.confirm_reference_remove = false;
                            self.work = Some(Arc::new(work));
                            self.baseline = Some(Arc::new(baseline));
                            self.drafts = state.drafts;
                            self.tabs = state.tabs;
                            self.selected = state.selected;
                            self.full = state.full;
                            self.bundle_template = state.bundle_template;
                            self.undo.clear();
                            self.redo.clear();
                            self.generation = self.generation.wrapping_add(1);
                            self.jump = None;
                            self.completion = false;
                            self.designer = None;
                            self.confirm_discard = false;
                            self.confirm_remove = false;
                            self.output.clear();
                            self.message = t(
                                "Local session restored. Undo history starts empty.",
                                "Локальная сессия восстановлена. История отмены начинается заново.",
                            )
                            .into();
                        }
                        Ok(JobResult::Stage(work, selected)) => {
                            self.record_revision();
                            let index = selected.as_ref().and_then(|name| {
                                work.components().iter().position(|c| &c.name == name)
                            });
                            self.generation = self.generation.wrapping_add(1);
                            self.jump = None;
                            self.completion = false;
                            self.designer = None;
                            self.work = Some(work);
                            self.drafts.clear();
                            self.tabs.clear();
                            self.selected = None;
                            self.confirm_discard = false;
                            self.confirm_remove = false;
                            if let Some(i) = index {
                                self.open_tab(i);
                            }
                            self.message = t("Project changes and pending code staged in memory. Save a new file to keep them.", "Изменения проекта и черновики кода сохранены в памяти. Запишите новый файл.").into();
                        }
                        Ok(JobResult::Design(index, session)) => {
                            let mut designer = Designer::for_workspace(session);
                            designer.apply_layout(self.designer_layout);
                            self.designer = Some((index, designer));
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
        let show_file = self.work.is_none();
        if self.new_project_requested && !show_file {
            self.file_panel = true;
        }
        if show_file {
            ui.add_enabled_ui(!busy, |ui| {
                let mut picked_project = false;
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
                        picked_project = true;
                    }
                });
                let unsaved = !self.drafts.is_empty() || self.work.as_ref().is_some_and(|w| w.staged());
                if unsaved {
                    ui.checkbox(
                        &mut self.confirm_discard,
                        t(
                            "Discard drafts when opening another project",
                            "Отбросить черновики при открытии другого проекта",
                        ),
                    );
                }
                if (ui
                    .add_enabled(
                        !self.input.trim().is_empty() && (!unsaved || self.confirm_discard),
                        egui::Button::new(t("Open project", "Открыть проект")),
                    )
                    .clicked() || picked_project)
                    && !self.input.trim().is_empty() && (!unsaved || self.confirm_discard)
                {
                    let path = PathBuf::from(&self.input);
                    self.start(move || {
                        Workspace::open(&path)
                            .map(|w| JobResult::Open(Arc::new(w)))
                            .map_err(|e| e.to_string())
                    });
                }
                if self.worker.is_some() { return; }
                egui::CollapsingHeader::new(t("Open source tree", "Открыть дерево исходников")).show(
                    ui,
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.source_dir)
                                    .hint_text(t(
                                        "Directory with vba-project.toml",
                                        "Папка с vba-project.toml",
                                    ))
                                    .desired_width((ui.available_width() - 100.).max(60.)),
                            );
                            if ui.button(t("Browse…", "Обзор…")).clicked()
                                && let Some(p) = rfd::FileDialog::new().pick_folder()
                            {
                                self.source_dir = p.to_string_lossy().into_owned();
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.source_template)
                                    .hint_text(t(
                                        "Exact template (optional if bundled)",
                                        "Точный шаблон (необязательно, если вложен)",
                                    ))
                                    .desired_width((ui.available_width() - 100.).max(60.)),
                            );
                            if ui.button(t("Browse…", "Обзор…")).clicked()
                                && let Some(p) = rfd::FileDialog::new().pick_file()
                            {
                                self.source_template = p.to_string_lossy().into_owned();
                            }
                        });
                        if ui
                            .add_enabled(
                                !self.source_dir.trim().is_empty()
                                    && (!unsaved || self.confirm_discard),
                                egui::Button::new(t(
                                    "Open sources in memory",
                                    "Открыть исходники в памяти",
                                )),
                            )
                            .clicked()
                        {
                            let folder = PathBuf::from(&self.source_dir);
                            let template = (!self.source_template.trim().is_empty())
                                .then(|| PathBuf::from(&self.source_template));
                            self.start(move || {
                                Workspace::open_sources(&folder, template.as_deref())
                                    .map(|w| JobResult::Open(Arc::new(w)))
                                    .map_err(|e| e.to_string())
                            });
                        }
                        ui.label(t(
                            "Uses the manifest and matching SHA-256; no files are created.",
                            "Манифест и совпадение SHA-256 обязательны; файлы не создаются.",
                        ));
                    },
                );
                egui::CollapsingHeader::new(t("Local session", "Локальная сессия")).show(ui, |ui| {
                    ui.label(t("A session holds both project snapshots and code drafts. Keep it private; no encryption or automatic saving.", "Сессия содержит оба снимка проекта и черновики кода. Храните локально: без шифрования и автосохранения."));
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.session_path)
                            .hint_text(t("Session file (.vbasession)", "Файл сессии (.vbasession)"))
                            .desired_width((ui.available_width() - 105.).max(60.)));
                        if ui.button(t("Open file…", "Выбрать…")).clicked()
                            && let Some(path) = rfd::FileDialog::new().add_filter("VBA session", &["vbasession"]).pick_file()
                        { self.session_path = path.to_string_lossy().into_owned(); }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui.add_enabled(!self.session_path.trim().is_empty() && (!unsaved || self.confirm_discard), egui::Button::new(t("Restore session", "Восстановить сессию"))).clicked() {
                            let path = PathBuf::from(&self.session_path);
                            self.start(move || session::open(&path).map(|s| JobResult::Restore(Box::new(s))).map_err(|e| e.to_string()));
                        }
                        if ui.add_enabled(self.work.is_some() && self.baseline.is_some(), egui::Button::new(t("Save new session…", "Сохранить новую сессию…"))).clicked()
                            && let Some(path) = rfd::FileDialog::new().add_filter("VBA session", &["vbasession"]).set_file_name("project.vbasession").save_file()
                            && let (Some(work), Some(baseline)) = (self.work.clone(), self.baseline.clone())
                        {
                            let state = SessionState { drafts: self.drafts.clone(), tabs: self.tabs.clone(), selected: self.selected, full: self.full, bundle_template: self.bundle_template };
                            self.session_path = path.to_string_lossy().into_owned();
                            let message = t("Session saved to a new local file.", "Сессия сохранена в новый локальный файл.").to_owned();
                            self.start(move || session::save(&path, &work, &baseline, &state).map(|()| JobResult::Saved(message)).map_err(|e| e.to_string()));
                        }
                    });
                });
                let requested = std::mem::take(&mut self.new_project_requested);
                egui::CollapsingHeader::new(t("New project", "Новый проект"))
                    .open(requested.then_some(true))
                    .default_open(self.work.is_none()).show(ui, |ui| {
                    if self.new_name.is_empty() {
                        self.new_name = "NewProject".into();
                    }
                    if self.new_cp.is_empty() {
                        self.new_cp = "1251".into();
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label(t("Project name", "Имя проекта"));
                        ui.add(egui::TextEdit::singleline(&mut self.new_name).desired_width(140.));
                        ui.label(t("Code page", "Кодовая страница"));
                        ui.add(egui::TextEdit::singleline(&mut self.new_cp).desired_width(55.));
                        ui.checkbox(
                            &mut self.raw_project,
                            t("Raw BIN instead of SWP", "BIN вместо SWP"),
                        );
                    });
                    if ui
                        .add_enabled(
                            !unsaved || self.confirm_discard,
                            egui::Button::new(t("Create in memory", "Создать в памяти")),
                        )
                        .clicked()
                    {
                        let name = self.new_name.clone();
                        let cp = self.new_cp.parse::<u16>();
                        let swp = !self.raw_project;
                        self.start(move || {
                            let cp = cp.map_err(|e| e.to_string())?;
                            let id = random_guid()?;
                            Workspace::blank(&name, &id, cp, swp)
                                .map(|w| JobResult::Open(Arc::new(w)))
                                .map_err(|e| e.to_string())
                        });
                    }
                    ui.label(t(
                        "New project starts with one standard module, no references.",
                        "Новый проект содержит один стандартный модуль, без ссылок.",
                    ));
                });
            });
        } else {
            ui.add_enabled_ui(self.designer.is_none() && !busy, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.menu_button(t("File", "Файл"), |ui| {
                        if ui.button(t("Open project…", "Открыть проект…")).clicked()
                        {
                            self.file_panel = true;
                            ui.close_menu();
                        }
                        if ui.button(t("New project…", "Новый проект…")).clicked() {
                            self.new_project_requested = true;
                            ui.close_menu();
                        }
                    });
                    ui.menu_button(t("View", "Вид"), |ui| {
                        ui.checkbox(&mut self.output_panel, t("Output", "Вывод"));
                        ui.checkbox(&mut self.problems_panel, t("Problems", "Проблемы"));
                        ui.checkbox(&mut self.ai_sidebar, t("AI assistant", "ИИ-ассистент"));
                        ui.checkbox(&mut self.properties_open, t("Properties", "Свойства"));
                    });
                    ui.menu_button(t("Project", "Проект"), |ui| {
                        if ui
                            .button(t("Components and references", "Компоненты и ссылки"))
                            .clicked()
                        {
                            self.management_panel = true;
                            ui.close_menu();
                        }
                    });
                    if ide_icons::button(ui, Icon::Folder, "", false, None)
                        .on_hover_text(t("Open project…", "Открыть проект…"))
                        .clicked()
                    {
                        self.file_panel = true;
                    }
                    if ide_icons::button(
                        ui,
                        Icon::Build,
                        t("Build", "Сборка"),
                        self.build_panel,
                        None,
                    )
                    .clicked()
                    {
                        self.build_panel = !self.build_panel;
                    }
                    if ide_icons::button(ui, Icon::Search, "", self.search_panel, None)
                        .on_hover_text(t("Search", "Поиск"))
                        .clicked()
                    {
                        self.search_panel = !self.search_panel;
                    }
                })
            });
            if self.file_panel && self.designer.is_none() {
                egui::Window::new(t("Project files", "Файлы проекта"))
                    .collapsible(false)
                    .show(ui.ctx(), |ui| {
                        if ui.button(t("Close", "Закрыть")).clicked() {
                            self.file_panel = false;
                        }
                        ui.add_enabled_ui(!busy, |ui| {
                            let mut picked_project = false;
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
                                    picked_project = true;
                                }
                            });
                            let unsaved = !self.drafts.is_empty() || self.work.as_ref().is_some_and(|w| w.staged());
                            if unsaved {
                                ui.checkbox(
                                    &mut self.confirm_discard,
                                    t(
                                        "Discard drafts when opening another project",
                                        "Отбросить черновики при открытии другого проекта",
                                    ),
                                );
                            }
                            if (ui
                                .add_enabled(
                                    !self.input.trim().is_empty() && (!unsaved || self.confirm_discard),
                                    egui::Button::new(t("Open project", "Открыть проект")),
                                )
                                .clicked() || picked_project)
                                && !self.input.trim().is_empty() && (!unsaved || self.confirm_discard)
                            {
                                let path = PathBuf::from(&self.input);
                                self.start(move || {
                                    Workspace::open(&path)
                                        .map(|w| JobResult::Open(Arc::new(w)))
                                        .map_err(|e| e.to_string())
                                });
                            }
                            if self.worker.is_some() { return; }
                            egui::CollapsingHeader::new(t("Open source tree", "Открыть дерево исходников")).show(
                                ui,
                                |ui| {
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.source_dir)
                                                .hint_text(t(
                                                    "Directory with vba-project.toml",
                                                    "Папка с vba-project.toml",
                                                ))
                                                .desired_width((ui.available_width() - 100.).max(60.)),
                                        );
                                        if ui.button(t("Browse…", "Обзор…")).clicked()
                                            && let Some(p) = rfd::FileDialog::new().pick_folder()
                                        {
                                            self.source_dir = p.to_string_lossy().into_owned();
                                        }
                                    });
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.source_template)
                                                .hint_text(t(
                                                    "Exact template (optional if bundled)",
                                                    "Точный шаблон (необязательно, если вложен)",
                                                ))
                                                .desired_width((ui.available_width() - 100.).max(60.)),
                                        );
                                        if ui.button(t("Browse…", "Обзор…")).clicked()
                                            && let Some(p) = rfd::FileDialog::new().pick_file()
                                        {
                                            self.source_template = p.to_string_lossy().into_owned();
                                        }
                                    });
                                    if ui
                                        .add_enabled(
                                            !self.source_dir.trim().is_empty()
                                                && (!unsaved || self.confirm_discard),
                                            egui::Button::new(t(
                                                "Open sources in memory",
                                                "Открыть исходники в памяти",
                                            )),
                                        )
                                        .clicked()
                                    {
                                        let folder = PathBuf::from(&self.source_dir);
                                        let template = (!self.source_template.trim().is_empty())
                                            .then(|| PathBuf::from(&self.source_template));
                                        self.start(move || {
                                            Workspace::open_sources(&folder, template.as_deref())
                                                .map(|w| JobResult::Open(Arc::new(w)))
                                                .map_err(|e| e.to_string())
                                        });
                                    }
                                    ui.label(t(
                                        "Uses the manifest and matching SHA-256; no files are created.",
                                        "Манифест и совпадение SHA-256 обязательны; файлы не создаются.",
                                    ));
                                },
                            );
                            egui::CollapsingHeader::new(t("Local session", "Локальная сессия")).show(ui, |ui| {
                                ui.label(t("A session holds both project snapshots and code drafts. Keep it private; no encryption or automatic saving.", "Сессия содержит оба снимка проекта и черновики кода. Храните локально: без шифрования и автосохранения."));
                                ui.horizontal(|ui| {
                                    ui.add(egui::TextEdit::singleline(&mut self.session_path)
                                        .hint_text(t("Session file (.vbasession)", "Файл сессии (.vbasession)"))
                                        .desired_width((ui.available_width() - 105.).max(60.)));
                                    if ui.button(t("Open file…", "Выбрать…")).clicked()
                                        && let Some(path) = rfd::FileDialog::new().add_filter("VBA session", &["vbasession"]).pick_file()
                                    { self.session_path = path.to_string_lossy().into_owned(); }
                                });
                                ui.horizontal_wrapped(|ui| {
                                    if ui.add_enabled(!self.session_path.trim().is_empty() && (!unsaved || self.confirm_discard), egui::Button::new(t("Restore session", "Восстановить сессию"))).clicked() {
                                        let path = PathBuf::from(&self.session_path);
                                        self.start(move || session::open(&path).map(|s| JobResult::Restore(Box::new(s))).map_err(|e| e.to_string()));
                                    }
                                    if ui.add_enabled(self.work.is_some() && self.baseline.is_some(), egui::Button::new(t("Save new session…", "Сохранить новую сессию…"))).clicked()
                                        && let Some(path) = rfd::FileDialog::new().add_filter("VBA session", &["vbasession"]).set_file_name("project.vbasession").save_file()
                                        && let (Some(work), Some(baseline)) = (self.work.clone(), self.baseline.clone())
                                    {
                                        let state = SessionState { drafts: self.drafts.clone(), tabs: self.tabs.clone(), selected: self.selected, full: self.full, bundle_template: self.bundle_template };
                                        self.session_path = path.to_string_lossy().into_owned();
                                        let message = t("Session saved to a new local file.", "Сессия сохранена в новый локальный файл.").to_owned();
                                        self.start(move || session::save(&path, &work, &baseline, &state).map(|()| JobResult::Saved(message)).map_err(|e| e.to_string()));
                                    }
                                });
                            });
                            let requested = std::mem::take(&mut self.new_project_requested);
                            egui::CollapsingHeader::new(t("New project", "Новый проект"))
                                .open(requested.then_some(true))
                                .default_open(self.work.is_none()).show(ui, |ui| {
                                if self.new_name.is_empty() {
                                    self.new_name = "NewProject".into();
                                }
                                if self.new_cp.is_empty() {
                                    self.new_cp = "1251".into();
                                }
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(t("Project name", "Имя проекта"));
                                    ui.add(egui::TextEdit::singleline(&mut self.new_name).desired_width(140.));
                                    ui.label(t("Code page", "Кодовая страница"));
                                    ui.add(egui::TextEdit::singleline(&mut self.new_cp).desired_width(55.));
                                    ui.checkbox(
                                        &mut self.raw_project,
                                        t("Raw BIN instead of SWP", "BIN вместо SWP"),
                                    );
                                });
                                if ui
                                    .add_enabled(
                                        !unsaved || self.confirm_discard,
                                        egui::Button::new(t("Create in memory", "Создать в памяти")),
                                    )
                                    .clicked()
                                {
                                    let name = self.new_name.clone();
                                    let cp = self.new_cp.parse::<u16>();
                                    let swp = !self.raw_project;
                                    self.start(move || {
                                        let cp = cp.map_err(|e| e.to_string())?;
                                        let id = random_guid()?;
                                        Workspace::blank(&name, &id, cp, swp)
                                            .map(|w| JobResult::Open(Arc::new(w)))
                                            .map_err(|e| e.to_string())
                                    });
                                }
                                ui.label(t(
                                    "New project starts with one standard module, no references.",
                                    "Новый проект содержит один стандартный модуль, без ссылок.",
                                ));
                            });
                        });

                    });
            }
        }
        if busy {
            ui.spinner();
        }
        if !self.message.is_empty() && !self.output_panel {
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
            if self.designer.is_none() && self.ai_sidebar && ui.available_width() < 1000. {
                if let Some(next) = self.ai.ui(ui, lang, &work, &self.drafts, self.selected, self.baseline.as_deref()) {
                    self.record_revision();
                    self.drafts = next;
                    self.message = t("Reviewed AI drafts applied; rebuild and host testing required.", "Проверенные черновики ИИ применены; требуется пересборка и проверка в хосте.").into();
                    return;
                }
            }
            let mut action = None;
            if self.designer.is_none() {
                if ui.input(|input| input.modifiers.command && input.key_pressed(egui::Key::F)) { self.search_panel = true; }
                ui.horizontal_wrapped(|ui| {
                    if ide_icons::button(ui, Icon::Validate, t("Validate", "Проверить"), false, None).on_hover_text("F7").clicked() || ui.input(|input| input.key_pressed(egui::Key::F7)) { action = Some(0); }
                    if (ide_icons::button(ui, Icon::Save, "", false, None).on_hover_text(t("Save SWP as… (Ctrl+Shift+S)", "Сохранить SWP как… (Ctrl+Shift+S)")).clicked() || ui.input(|input| input.modifiers.command && input.modifiers.shift && input.key_pressed(egui::Key::S))) && let Some(path) = rfd::FileDialog::new().add_filter("VBA project", &["swp"]).set_file_name("project-edited.swp").save_file() {
                        if path.exists() { self.message = t("Choose a new file; overwriting is disabled.", "Выберите новый файл: перезапись запрещена.").into(); }
                        else { self.output = path.to_string_lossy().into_owned(); action = Some(2); }
                    }
                });
            }
            if action.is_some() { self.output_panel = true; }
            let mut history_action = None;
            let designing = self.designer.is_some();
            let workspace_height = (ui.ctx().screen_rect().height() - if self.output_panel || self.problems_panel { 320. } else { 230. }).max(180.);
            if !designing && !ui.ctx().wants_keyboard_input() {
                if ui.input(|input| input.key_pressed(egui::Key::Z) && input.modifiers.command && !input.modifiers.shift) && !self.undo.is_empty() {
                    history_action = Some(false);
                }
                if ui.input(|input| input.modifiers.command && (input.key_pressed(egui::Key::Y) || (input.modifiers.shift && input.key_pressed(egui::Key::Z)))) && !self.redo.is_empty() {
                    history_action = Some(true);
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled_ui(!designing && !self.undo.is_empty(), |ui| ide_icons::button(ui, Icon::Undo, "", false, None)).inner.on_hover_text(format!("{} ({})", t("Undo", "Отменить"), self.undo.len())).clicked() { history_action = Some(false); }
                if ui.add_enabled_ui(!designing && !self.redo.is_empty(), |ui| ide_icons::button(ui, Icon::Redo, "", false, None)).inner.on_hover_text(format!("{} ({})", t("Redo", "Повторить"), self.redo.len())).clicked() { history_action = Some(true); }

            });
            if let Some(redo) = history_action {
                self.restore_revision(redo);
                self.message.clear();
                return;
            }
            if work.staged() { ui.label(t("Staged snapshot; source export includes its matching template.", "Изменённый снимок; экспорт исходников включает соответствующий шаблон.")); }
            if self.structure_requested { self.management_panel = true; }
            if self.management_panel && !designing {
                egui::Window::new(t("Project management", "Управление проектом"))
                    .default_width(560.)
                    .show(ui.ctx(), |ui| {
                        if ui.button(t("Close", "Закрыть")).clicked() { self.management_panel = false; }
            let structure_requested = std::mem::take(&mut self.structure_requested);
            egui::CollapsingHeader::new(t("Project structure", "Структура проекта"))
                .open(structure_requested.then_some(true)).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(t("New component name", "Имя нового компонента"));
                    ui.add(egui::TextEdit::singleline(&mut self.component_name).desired_width(150.));
                });
                let mut action = None;
                let name = self.component_name.trim().to_owned();
                let named = !name.is_empty();
                let forms = work.has_forms_reference();
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(named, egui::Button::new(t("Add module", "Добавить модуль"))).clicked() {
                        action = Some((WorkspaceEdit::AddModule { name: name.clone(), class: false }, Some(name.clone())));
                    }
                    if ui.add_enabled(named, egui::Button::new(t("Add class", "Добавить класс"))).clicked() {
                        action = Some((WorkspaceEdit::AddModule { name: name.clone(), class: true }, Some(name.clone())));
                    }
                    if ui.add_enabled(named && forms, egui::Button::new(t("Add blank form", "Добавить пустую форму"))).clicked() {
                        action = Some((WorkspaceEdit::AddBlankForm { name: name.clone(), caption: name.clone() }, Some(name.clone())));
                    }
                    if ui.add_enabled(forms, egui::Button::new(t("Import FRM/FRX", "Импорт FRM/FRX"))).clicked()
                        && let Some(frm) = rfd::FileDialog::new().add_filter("VBA form", &["frm"]).pick_file() {
                        let frx = frm.with_extension("frx");
                        let selected = frm.file_stem().and_then(|n| n.to_str()).map(str::to_owned);
                        action = Some((WorkspaceEdit::ImportForm { frm, frx }, selected));
                    }
                });
                if !forms { ui.label(t("Forms require the target's existing Microsoft Forms REFERENCECONTROL.", "Для форм нужна существующая ссылка Microsoft Forms REFERENCECONTROL.")); }
                if let Some(c) = self.selected.and_then(|i| work.components().get(i)) {
                    ui.label(format!("{}: {}", t("Selected", "Выбран"), c.name));
                    let rename = c.editable && matches!(c.kind, Kind::Standard | Kind::Class);
                    let remove = c.editable && matches!(c.kind, Kind::Standard | Kind::Class | Kind::Form);
                    ui.horizontal_wrapped(|ui| {
                        if ui.add_enabled(named && rename, egui::Button::new(t("Rename to entered name", "Переименовать в указанное имя"))).clicked() {
                            action = Some((WorkspaceEdit::Rename { old: c.name.clone(), new: name.clone() }, Some(name)));
                        }
                        ui.checkbox(&mut self.confirm_remove, t("Confirm removal of selected component", "Подтвердить удаление выбранного компонента"));
                        if ui.add_enabled(remove && self.confirm_remove && work.components().len() > 1, egui::Button::new(t("Remove selected", "Удалить выбранный"))).clicked() {
                            action = Some((WorkspaceEdit::Remove { name: c.name.clone() }, None));
                        }
                    });
                }
                ui.label(t("Stages all pending code; possible references block rename or removal. Form rename is unsupported.", "Применяет все черновики; возможные ссылки блокируют удаление и переименование. Переименование форм не поддерживается."));
                if let Some((edit, selected)) = action {
                    let work = work.clone();
                    let drafts = self.drafts.clone();
                    self.confirm_remove = false;
                    self.start(move || work.stage(&drafts, &edit).map(|w| JobResult::Stage(Arc::new(w), selected)).map_err(|e| e.to_string()));
                }
            });
            if self.worker.is_some() { return; }
            egui::CollapsingHeader::new(t("Project references", "Ссылки проекта")).show(ui, |ui| {
                ui.label(t("Registered libraries only for add/remove; copy requires an empty target. No library installation or native resolution.", "Добавление/удаление только зарегистрированных библиотек; копирование требует пустого списка. Без установки и разрешения библиотек."));
                egui::ScrollArea::vertical().id_salt("workspace_references").max_height(160.).show(ui, |ui| {
                    for reference in work.references() {
                        ui.horizontal_wrapped(|ui| {
                            let name = reference.name.as_deref().unwrap_or("(unnamed)");
                            ui.label(format!("{name} · {}", reference.kind));
                            if reference.kind == "registered" && reference.name.is_some() && ui.small_button(t("Select", "Выбрать")).clicked() {
                                self.reference_remove = name.to_owned();
                                self.confirm_reference_remove = false;
                            }
                        });
                    }
                });
                let mut action = None;
                ui.horizontal_wrapped(|ui| {
                    if ui.button(t("Add TOML reference…", "Добавить ссылку TOML…")).clicked()
                        && let Some(path) = rfd::FileDialog::new().add_filter("Reference TOML", &["toml"]).pick_file() {
                        action = Some(WorkspaceReferenceEdit::Add(path));
                    }
                    if ui.add_enabled(work.references().is_empty(), egui::Button::new(t("Copy from donor…", "Копировать из донора…"))).clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_file() {
                        action = Some(WorkspaceReferenceEdit::Copy(path));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("{}: {}", t("Removal target", "Удаляемая ссылка"), self.reference_remove));
                    ui.checkbox(&mut self.confirm_reference_remove, t("Confirm removal; dependencies may break", "Подтвердить удаление; зависимости могут нарушиться"));
                    if ui.add_enabled(!self.reference_remove.is_empty() && self.confirm_reference_remove, egui::Button::new(t("Remove registered reference", "Удалить зарегистрированную ссылку"))).clicked() {
                        action = Some(WorkspaceReferenceEdit::Remove(self.reference_remove.clone()));
                    }
                });
                if let Some(edit) = action {
                    let drafts = self.drafts.clone();
                    let work = work.clone();
                    let selected = self.selected.and_then(|i| work.components().get(i)).map(|c| c.name.clone());
                    self.confirm_reference_remove = false;
                    self.start(move || work.stage_reference(&drafts, &edit).map(|w| JobResult::Stage(Arc::new(w), selected)).map_err(|e| e.to_string()));
                }
            });

                    });
            }
            if self.search_panel && !designing {
                egui::Window::new(t("Search and replace", "Поиск и замена"))
                    .default_width(520.)
                    .show(ui.ctx(), |ui| {
                        if ui.button(t("Close", "Закрыть")).clicked() { self.search_panel = false; }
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
                            if next != self.drafts {
                                self.record_revision();
                                self.drafts = next;
                            }
                            self.message.clear();
                        }
                        Err(e) => self.message = e,
                    }
                }
            });
            if !self.query.is_empty() {
                let mut found = Vec::new();
                for (i, c) in work.components().iter().enumerate() {
                    let body = self.drafts.get(&i).unwrap_or(&c.body);
                    for hit in navigation::hits(body, &self.query, navigation::RESULTS_LIMIT - found.len()) {
                        found.push((i, hit));
                    }
                    if found.len() == navigation::RESULTS_LIMIT { break; }
                }
                egui::CollapsingHeader::new(format!("{} ({})", t("Search results", "Результаты поиска"), found.len()))
                    .id_salt("workspace_hits").default_open(true).show(ui, |ui| {
                        if found.len() == navigation::RESULTS_LIMIT {
                            ui.label(t("Showing first 100 matches.", "Показаны первые 100 совпадений."));
                        }
                        egui::ScrollArea::vertical().id_salt("workspace_hit_list").max_height(150.).show(ui, |ui| {
                            for (i, hit) in found {
                                let c = &work.components()[i];
                                let body = self.drafts.get(&i).unwrap_or(&c.body);
                                let visible = c.editable || hit.span.end <= 32_768.min(body.chars().count());
                                if ui.add_enabled(visible, egui::Button::new(format!("{}:{}  {}", c.name, hit.line, hit.preview)).frame(false)).clicked() {
                                    self.navigate(i, hit.span);
                                }
                            }
                        });
                    });
            }

                    });
            }
            if self.worker.is_some() { return; }
            ui.horizontal_top(|ui| {
                let wide_ai = !designing && self.ai_sidebar && ui.available_width() >= 1000.;
                let ai_width = if wide_ai { 300. } else { 0. };
                let inspector = !designing && self.properties_open && !wide_ai && ui.available_width() >= 700.;
                let inspector_width = if inspector { 210. } else { 0. };
                ui.vertical(|ui| {
                    ui.set_width(32.);
                    if activity_icon(ui, !self.explorer_hidden, Icon::Explorer).on_hover_text(t("Explorer", "Дерево проекта")).clicked() {
                        self.explorer_hidden = !self.explorer_hidden;
                    }
                    if activity_icon(ui, self.search_panel, Icon::Search).on_hover_text(t("Search", "Поиск")).clicked() {
                        self.search_panel = !self.search_panel;
                    }
                    if activity_icon(ui, self.management_panel, Icon::Project).on_hover_text(t("Project management", "Управление проектом")).clicked() {
                        self.management_panel = !self.management_panel;
                    }
                    if activity_icon(ui, self.ai_sidebar, Icon::Ai).on_hover_text(t("AI assistant", "ИИ-ассистент")).clicked() {
                        self.ai_sidebar = !self.ai_sidebar;
                    }
                    if activity_icon(ui, self.properties_open, Icon::Properties).on_hover_text(t("Properties", "Свойства")).clicked() {
                        self.properties_open = !self.properties_open;
                    }
                });
                ui.separator();
                if self.explorer_width <= 0. { self.explorer_width = 240.; }
                let tree_width = self.explorer_width.clamp(150., (ui.available_width() * 0.45).max(150.));
                if !self.explorer_hidden {
                ui.add_enabled_ui(!designing, |ui| ui.vertical(|ui| {
                    ui.set_width(tree_width);
                    ui.strong(t("Project explorer", "Дерево проекта"));
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.explorer_filter)
                            .hint_text(t("Filter components", "Фильтр компонентов"))
                            .desired_width((ui.available_width() - 28.).max(60.)));
                        if ui.small_button("×").on_hover_text(t("Clear filter", "Очистить фильтр")).clicked() {
                            self.explorer_filter.clear();
                        }
                    });
                    let explorer_filter = self.explorer_filter.trim().to_lowercase();

                    let tint = ui.visuals().text_color();
                    ide_icons::label(ui, Icon::Class, work.name(), tint);
                    ui.label(format!(
                        "{}: {}",
                        t("Components", "Компоненты"),
                        work.components().len()
                    ));
                    if !self.drafts.is_empty() {
                        ui.label(RichText::new(format!(
                            "{}: {}",
                            t("Unsaved code drafts", "Несохранённые черновики"),
                            self.drafts.len()
                        )).strong());
                    }
                    if work.staged() {
                        ui.label(t("Staged project changes", "Изменения структуры проекта"));
                    }

                    ui.horizontal_wrapped(|ui| {
                        if ide_icons::button(ui, Icon::Plus, "", false, None).on_hover_text(t("Add component", "Добавить компонент")).clicked() {
                            self.component_name.clear();
                            self.structure_requested = true;
                        }
                    });
                    let mut select = None;
                    let mut design = None;
                    egui::ScrollArea::vertical()
                        .id_salt("workspace_tree")
                        .max_height(workspace_height)
                        .show(ui, |ui| {
                            for (kind, label) in [
                                (Kind::Standard, t("Modules", "Модули")),
                                (Kind::Class, t("Classes", "Классы")),
                                (Kind::Form, t("UserForms", "Формы")),
                                (Kind::Document, t("Documents", "Документы")),
                                (Kind::Other, t("Other", "Прочее")),
                            ] {
                                if !work.components().iter().any(|c| c.kind == kind && (explorer_filter.is_empty() || c.name.to_lowercase().contains(&explorer_filter))) {
                                    continue;
                                }
                                egui::CollapsingHeader::new(label)
                                    .default_open(true)
                                    .show(ui, |ui| {
                                        for (i, c) in work
                                            .components()
                                            .iter()
                                            .enumerate()
                                            .filter(|(_, c)| c.kind == kind && (explorer_filter.is_empty() || c.name.to_lowercase().contains(&explorer_filter)))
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
                                                label.push_str(t(" [RO]", " [ЧТ]"));
                                            }
                                            if !self.query.is_empty() {
                                                label.push_str(&format!(" ({count})"));
                                            }
                                            let (icon, color) = ide_icons::component(&c.kind, ui.visuals().dark_mode);
                                            let response = ide_icons::button(ui, icon, &label, self.selected == Some(i), Some(color)).on_hover_text(label.as_str());
                                            if response.clicked() {
                                                select = Some(i);
                                            }
                                            if response.double_clicked() && c.kind == Kind::Form && c.editable {
                                                design = Some(i);
                                            }
                                            response.context_menu(|ui| {
                                                if ui.button(t("Open code", "Открыть код")).clicked() {
                                                    select = Some(i);
                                                    ui.close_menu();
                                                }
                                                if ui.button(t("Component properties", "Свойства компонента")).clicked() {
                                                    select = Some(i);
                                                    self.properties_open = true;
                                                    ui.close_menu();
                                                }
                                                if c.editable && ui.button(t("Manage component", "Управление компонентом")).clicked() {
                                                    select = Some(i);
                                                    self.component_name = c.name.clone();
                                                    self.structure_requested = true;
                                                    ui.close_menu();
                                                }
                                                if c.kind == Kind::Form && c.editable
                                                    && ui.button(t("Open designer", "Открыть конструктор")).clicked()
                                                {
                                                    design = Some(i);
                                                    ui.close_menu();
                                                }
                                            });
                                        }
                                    });
                            }
                        });
                    egui::CollapsingHeader::new(t("References", "Ссылки"))
                        .show(ui, |ui| {
                            for reference in work.references() {
                                let tint = ui.visuals().text_color();
                                ide_icons::label(ui, Icon::Reference, reference.name.as_deref().unwrap_or("(unnamed)"), tint);
                            }
                        });
                    if let Some(i) = select {
                        self.open_tab(i);
                    }
                    if let Some(i) = design {
                        self.open_tab(i);
                        let drafts = self.drafts.clone();
                        let work = work.clone();
                        self.start(move || {
                            work.validate_drafts(&drafts).map_err(|e| e.to_string())?;
                            work.edit_form(i, drafts.get(&i).map(String::as_str))
                                .map(|session| JobResult::Design(i, Arc::new(session)))
                                .map_err(|e| e.to_string())
                        });
                    }

                }));
                if self.worker.is_some() {
                    return;
                }
                ui.separator();
                }
                if !self.explorer_hidden {
                    let handle = ui.allocate_response(egui::vec2(6., workspace_height), egui::Sense::drag());
                    if handle.dragged() {
                        self.explorer_width = (self.explorer_width + ui.input(|input| input.pointer.delta().x)).clamp(150., 500.);
                    }
                    let handle = handle.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                    ui.painter().vline(handle.rect.center().x, handle.rect.y_range(), ui.visuals().widgets.noninteractive.bg_stroke);
                }
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - ai_width - inspector_width - if wide_ai || inspector { 16. } else { 0. }).max(200.));
        if let Some((index, designer)) = &mut self.designer {
            let index = *index;
            if ui
                .add_enabled(
                    !busy && !designer.busy(),
                    egui::Button::new(t(
                        "Code (discard this form session)",
                        "Код (отбросить изменения формы)",
                    )),
                )
                .clicked()
            {
                self.designer = None;
                return;
            }
            if !self.message.is_empty() {
                ui.label(&self.message);
            }
            if busy {
                ui.spinner();
            }
            ui.add_enabled_ui(!busy, |ui| {
                ui.push_id(("workspace_designer", self.generation, index), |ui| {
                    designer.ui(ui, lang)
                });
            });
            self.designer_layout = designer.layout();
            if !busy
                && let Some(session) = designer.take_ready()
                && let Some(work) = self.work.clone()
            {
                let mut others = self.drafts.clone();
                others.remove(&index);
                let name = session.preview().name.clone();
                self.start(move || {
                    work.stage_form(index, &session, &others)
                        .map(|w| JobResult::Stage(Arc::new(w), Some(name)))
                        .map_err(|e| e.to_string())
                });
            }
            return;
        }
                    if self.tabs.len() > 1 {
                        let direction = ui.input(|input| {
                            if input.modifiers.ctrl && input.key_pressed(egui::Key::Tab) {
                                if input.modifiers.shift { -1 } else { 1 }
                            } else {
                                0
                            }
                        });
                        if direction != 0 {
                            let current = self.tabs.iter().position(|i| Some(*i) == self.selected).unwrap_or(0);
                            let next = if direction < 0 {
                                (current + self.tabs.len() - 1) % self.tabs.len()
                            } else {
                                (current + 1) % self.tabs.len()
                            };
                            self.selected = Some(self.tabs[next]);
                            self.confirm_remove = false;
                        }
                    }
                    let mut close = None;
                    let mut close_others = false;
                    let mut close_all = false;
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button(t("Close others", "Закрыть остальные")).on_hover_text(t("Keep current tab and all drafts", "Оставить текущую вкладку и все черновики")).clicked() {
                            close_others = true;
                        }
                        if ui.small_button(t("Close all", "Закрыть все")).on_hover_text(t("Close tabs without discarding drafts", "Закрыть вкладки без удаления черновиков")).clicked() {
                            close_all = true;
                        }
                    });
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
                            let (icon, color) = ide_icons::component(&c.kind, ui.visuals().dark_mode);
                            if ide_icons::button(ui, icon, &label, self.selected == Some(i), Some(color)).clicked()
                            {
                                self.confirm_remove = false;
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
                    if close_all {
                        self.tabs.clear();
                        self.selected = None;
                    } else if close_others {
                        self.tabs.retain(|i| Some(*i) == self.selected);
                    }
                    if let Some(i) = close {
                        self.tabs.retain(|&j| j != i);
                        if self.selected == Some(i) {
                            self.selected = self.tabs.last().copied();
                        }
                    }
                    if let Some(i) = self.selected {
                        let c = &work.components()[i];
                        ui.label(RichText::new(format!("{} — {}", c.name, c.kind)).strong());
                        if c.kind == Kind::Form && c.editable
                            && ui.button(t("Designer", "Конструктор")).clicked()
                        {
                            let drafts = self.drafts.clone();
                            let work = work.clone();
                            self.start(move || {
                                work.validate_drafts(&drafts).map_err(|e| e.to_string())?;
                                work.edit_form(i, drafts.get(&i).map(String::as_str))
                                    .map(|session| JobResult::Design(i, Arc::new(session)))
                                    .map_err(|e| e.to_string())
                            });
                            return;
                        }
                        if !c.editable {
                            ui.label(t("Read-only component (first 32,768 characters)", "Только чтение (первые 32 768 символов)"));
                        } else if ui.add_enabled(self.drafts.contains_key(&i), egui::Button::new(t("Reset component", "Сбросить компонент"))).clicked() {
                            self.record_revision();
                            self.drafts.remove(&i);
                            self.jump = None;
                        }
                        let mut body = if c.editable {
                            self.drafts.get(&i).unwrap_or(&c.body).clone()
                        } else {
                            c.body.chars().take(32_768).collect()
                        };
                        let procs = navigation::procedures(&body);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!("{}: {}", t("Lines", "Строки"), body.lines().count()));
                            ui.label(format!("{}: {}", t("Characters", "Символы"), body.chars().count()));
                            ui.label(format!("{}: {}", t("Procedures found", "Найдено процедур"), procs.len()));
                            if ui.small_button(t("Copy code", "Копировать код")).clicked() {
                                ui.ctx().copy_text(body.clone());
                            }
                        });

                        ui.horizontal_wrapped(|ui| {
                            egui::ComboBox::from_id_salt(("procedure", self.generation, i))
                                .selected_text(t("Go to procedure…", "Перейти к процедуре…"))
                                .show_ui(ui, |ui| {
                                    if procs.len() == navigation::RESULTS_LIMIT { ui.label(t("First 100 declarations", "Первые 100 объявлений")); }
                                    for p in &procs {
                                        if ui.selectable_label(false, format!("{} {} · L{}", p.kind, p.name, p.line)).clicked() {
                                            self.jump = Some(p.span.clone());
                                        }
                                    }
                                });
                            if c.editable {
                                ui.checkbox(&mut self.completion, t("Completion", "Автодополнение"));
                            }
                        });
                        let color = ui.visuals().text_color();
                        let dark = ui.visuals().dark_mode;
                        let mut layouter = |ui: &egui::Ui, text: &str, _: f32| {
                            let mut job = highlight(text, color, dark);
                            job.wrap.max_width = f32::INFINITY;
                            ui.fonts(|f| f.layout_job(job))
                        };
                        let id = ui.make_persistent_id(("component", self.generation, i));
                        let jump = self.jump.take().filter(|r| r.end <= body.chars().count());
                        if let Some(span) = &jump {
                            set_selection(ui, id, span.clone());
                        }
                        let mut cursor = None;
                        egui::ScrollArea::both()
                            .id_salt(("workspace_code", self.generation, i))
                            .max_height(workspace_height)
                            .show(ui, |ui| {
                                ui.horizontal_top(|ui| {
                                    let lines = body.bytes().filter(|b| *b == b'\n').count() + 1;
                                    let numbers = (1..=lines).map(|n| n.to_string()).collect::<Vec<_>>().join("\n");
                                    ui.label(RichText::new(numbers).font(FontId::monospace(13.)).weak());
                                    let output = egui::TextEdit::multiline(&mut body)
                                        .id(id).interactive(c.editable).code_editor()
                                        .font(FontId::monospace(13.)).desired_width(ui.available_width().max(200.)).desired_rows(((workspace_height - 90.) / 17.).max(8.) as usize)
                                        .layouter(&mut layouter).show(ui);
                                    if let Some(span) = &jump {
                                        let pos = output.galley.pos_from_cursor(&output.galley.from_ccursor(egui::text::CCursor::new(span.start)));
                                        ui.scroll_to_rect(pos.translate(output.galley_pos.to_vec2()), Some(egui::Align::Center));
                                    }
                                    cursor = output.state.cursor.char_range().filter(|r| r.primary.index == r.secondary.index).map(|r| r.primary.index);
                                });
                            });
                        if c.editable {
                            if self.completion && let Some(cursor) = cursor
                                && let Some((span, word)) = navigation::prefix(&body, cursor)
                            {
                                let mut names = Vec::new();
                                for (j, component) in work.components().iter().enumerate() {
                                    if j == i { names.extend(procs.iter().map(|p| p.name.clone())); }
                                    else { names.extend(navigation::procedures(self.drafts.get(&j).unwrap_or(&component.body)).into_iter().map(|p| p.name)); }
                                }
                                let candidates = navigation::suggestions(word, names.iter().map(String::as_str));
                                let mut chosen = None;
                                if !candidates.is_empty() {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(t("Suggestions:", "Подсказки:"));
                                        for candidate in candidates {
                                            if ui.small_button(&candidate).clicked() { chosen = Some(candidate); }
                                        }
                                    });
                                }
                                if let Some(candidate) = chosen
                                    && let Some(next) = navigation::complete(&body, span.clone(), word, &candidate, LIMIT)
                                {
                                    let end = span.start + candidate.chars().count();
                                    body = next;
                                    set_selection(ui, id, end..end);
                                }
                            }
                            if body.len() <= LIMIT {
                                if &body != self.drafts.get(&i).unwrap_or(&c.body) {
                                    self.record_revision();
                                    if body == c.body { self.drafts.remove(&i); }
                                    else { self.drafts.insert(i, body); }
                                }
                            } else {
                                self.message = t("Draft size limit exceeded.", "Превышен лимит черновика.").into();
                            }
                        }
                    }

                });
                if inspector && self.worker.is_none() {
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.set_width(inspector_width);
                        ui.horizontal(|ui| {
                        ui.strong(t("Properties", "Свойства"));
                        if ui.small_button("×").clicked() { self.properties_open = false; }
                    });
                        if let Some(i) = self.selected {
                            let c = &work.components()[i];

                            egui::Grid::new(("component_properties", self.generation, i))
                                .num_columns(2)
                                .show(ui, |ui| {
                                    ui.label(t("Name", "Имя"));
                                    ui.label(&c.name);
                                    ui.end_row();
                                    ui.label(t("Type", "Тип"));
                                    ui.label(c.kind.to_string());
                                    ui.end_row();
                                    ui.label(t("Editable", "Редактирование"));
                                    ui.label(if c.editable { t("Allowed", "Разрешено") } else { t("Read only", "Только чтение") });
                                    ui.end_row();
                                    ui.label(t("Draft", "Черновик"));
                                    ui.label(if self.drafts.contains_key(&i) { t("Modified", "Изменён") } else { t("Unchanged", "Без изменений") });
                                    ui.end_row();
                                });

                        } else {
                            ui.label(t("Select a component", "Выберите компонент"));
                        }
                    });
                }
                if wide_ai && self.worker.is_none() {
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.set_width(ai_width);
                        ui.strong(t("AI assistant", "ИИ-ассистент"));
                        egui::ScrollArea::vertical().id_salt("workspace_ai_sidebar")
                            .max_height((ui.ctx().screen_rect().height() * 0.65).max(240.))
                            .show(ui, |ui| {
                                if let Some(next) = self.ai.ui(ui, lang, &work, &self.drafts, self.selected, self.baseline.as_deref()) {
                                    self.record_revision();
                                    self.drafts = next;
                                    self.message = t("Reviewed AI drafts applied; rebuild and host testing required.", "Проверенные черновики ИИ применены; требуется пересборка и проверка в хосте.").into();
                                }
                            });
                    });
                }
            });
            if self.worker.is_some() {
                return;
            }
            if self.build_panel && !designing {
                egui::Window::new(t("Build and export", "Сборка и экспорт"))
                    .open(&mut self.build_panel)
                    .default_width(620.)
                    .show(ui.ctx(), |ui| {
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
            ui.add_enabled_ui(!work.staged(), |ui| {
                ui.checkbox(&mut self.bundle_template, t("Bundle exact template with export (contains original VBA data)", "Вложить точный шаблон при экспорте (содержит исходные VBA-данные)"));
            });
            ui.horizontal_wrapped(|ui| {
                ui.strong(t("Build and export", "Сборка и экспорт"));
                if ui.button(t("Save SWP as…", "Сохранить SWP как…")).clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("VBA project", &["swp"])
                        .set_file_name("project-edited.swp")
                        .save_file()
                {
                    if path.exists() {
                        self.message = t("Choose a new file; overwriting is disabled.", "Выберите новый файл: перезапись запрещена.").into();
                    } else {
                        self.output = path.to_string_lossy().into_owned();
                        action = Some(2);
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(self.baseline.is_some(), egui::Button::new(t("Compare with opened project", "Сравнить с открытым проектом"))).clicked() {
                    action = Some(3);
                }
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
                    });
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ide_icons::button(ui, Icon::Problems, t("Problems", "Проблемы"), self.problems_panel, None).clicked() { self.problems_panel = !self.problems_panel; self.output_panel = false; }
                if ide_icons::button(ui, Icon::Output, t("Output", "Вывод"), self.output_panel, None).clicked() { self.output_panel = !self.output_panel; self.problems_panel = false; }
            });
            if self.problems_panel {
                ui.label(t("Structural validation only; native VBA compilation is not available.", "Только структурная проверка; компиляция в VBA недоступна."));
                if ui.add_enabled(!designing, egui::Button::new(t("Run validation", "Запустить проверку"))).clicked() { action = Some(0); }
            }
            if self.output_panel {
                egui::ScrollArea::vertical().id_salt("project_output").max_height(90.).show(ui, |ui| {
                    ui.label(&self.message);
                });
            }
            if let Some(action) = action {
                self.output_panel = true;
                self.problems_panel = false;
                let drafts = self.drafts.clone();
                let output = PathBuf::from(&self.output);
                let full = self.full;
                let bundle = self.bundle_template;
                let baseline = self.baseline.clone();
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
                        1 => work.write_sources_with_template(&drafts, &output, full, bundle).map(|m| {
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
                        3 => work.compare_details(&drafts, baseline.as_deref().ok_or_else(|| "No comparison baseline".to_owned())?).map(|r| {
                            let details = r;
                            let r = &details.summary;
                            let status = |equal| if ru { if equal { "совпадает" } else { "различается" } } else if equal { "equal" } else { "different" };
                            let mut report = if ru {
                                format!("Сравнение с открытым снимком: байты — {}; код модулей — {}; ссылки — {}; потоки и метаданные — {}; логическая структура — {}. Это не проверка в VBA-хосте.", status(r.artifact_equal),status(r.modules_equal),status(r.references_equal),status(r.inventory_equal),status(r.logical_equal))
                            } else {
                                format!("Opened snapshot comparison: bytes — {}; module sources — {}; references — {}; streams/metadata — {}; logical structure — {}. Not native host validation.", status(r.artifact_equal),status(r.modules_equal),status(r.references_equal),status(r.inventory_equal),status(r.logical_equal))
                            };
                            for (label, changes) in [
                                (if ru { "Модули" } else { "Modules" }, &details.modules),
                                (if ru { "Ссылки" } else { "References" }, &details.references),
                                (if ru { "Потоки/хранилища" } else { "Streams/storages" }, &details.entries),
                            ] {
                                report.push_str(&format!("\n{label}: +{} / -{} / ~{}", changes.added.len(), changes.removed.len(), changes.modified.len()));
                                for (prefix, items) in [("+", &changes.added), ("-", &changes.removed), ("~", &changes.modified)] {
                                    for name in items.iter().take(8) { report.push_str(&format!("\n{prefix} {name}")); }
                                    if items.len() > 8 { report.push_str(&format!("\n… +{}", items.len() - 8)); }
                                }
                            }
                            report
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

fn set_selection(ui: &egui::Ui, id: egui::Id, span: std::ops::Range<usize>) {
    let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::two(
            egui::text::CCursor::new(span.start),
            egui::text::CCursor::new(span.end),
        )));
    state.store(ui.ctx(), id);
    ui.memory_mut(|m| m.request_focus(id));
}

fn random_guid() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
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
    fn layout_applies_to_workspace_and_active_form_without_touching_code() {
        let session = Arc::new(
            vba_core::vbeform::LayoutSession::blank("Demo", "Demo", [6000, 4000], false, 1251)
                .unwrap(),
        );
        let mut editor = ProjectEditor {
            designer: Some((0, Designer::for_workspace(session))),
            ..Default::default()
        };
        let layout = crate::focus_model::WorkspaceLayout {
            explorer_width: 360,
            explorer_hidden: true,
            output_panel: true,
            designer: crate::focus_model::DesignerLayout {
                inspector_width: 310,
                zoom_percent: 125,
                snap: true,
                ..Default::default()
            },
            ..Default::default()
        };
        editor.apply_layout(layout);
        assert_eq!(editor.layout(), layout);
        assert!(editor.drafts.is_empty());
        assert_eq!(
            editor.designer.as_ref().unwrap().1.layout(),
            layout.designer
        );
        editor.apply_layout(crate::focus_model::WorkspaceLayout::default());
        assert_eq!(
            editor.layout(),
            crate::focus_model::WorkspaceLayout::default()
        );
        assert!(editor.designer.is_some());
    }

    #[test]
    fn session_restore_replaces_workspace_only_on_success() {
        let blank = |name| {
            Workspace::blank(name, "12345678-9abc-4def-8123-456789abcdef", 1251, true).unwrap()
        };
        let initial = Arc::new(blank("Existing"));
        let mut editor = ProjectEditor {
            work: Some(initial.clone()),
            baseline: Some(initial),
            ..Default::default()
        };
        editor.open_tab(0);
        editor.record_revision();
        editor.drafts.insert(0, "' old".into());
        let ctx = egui::Context::default();
        let (tx, rx) = mpsc::channel();
        editor.worker = Some(rx);
        tx.send(Err("corrupt session".into())).unwrap();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| editor.ui(ui, Language::English));
        });
        assert_eq!(editor.work.as_ref().unwrap().name(), "Existing");
        assert_eq!(editor.drafts[&0], "' old");
        assert_eq!(editor.undo.len(), 1);
        let (tx, rx) = mpsc::channel();
        editor.worker = Some(rx);
        tx.send(Ok(JobResult::Restore(Box::new(session::Session {
            work: blank("Restored"),
            baseline: blank("Original"),
            state: SessionState {
                drafts: BTreeMap::from([(0, "' новый 😀".into())]),
                tabs: vec![0],
                selected: Some(0),
                full: false,
                bundle_template: true,
            },
        }))))
        .unwrap();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| editor.ui(ui, Language::Russian));
        });
        assert_eq!(editor.work.as_ref().unwrap().name(), "Restored");
        assert_eq!(editor.baseline.as_ref().unwrap().name(), "Original");
        assert_eq!(editor.drafts[&0], "' новый 😀");
        assert_eq!(editor.tabs, [0]);
        assert_eq!(editor.selected, Some(0));
        assert!(editor.bundle_template && !editor.full);
        assert!(editor.undo.is_empty() && editor.redo.is_empty());
    }

    #[test]
    fn history_restores_drafts_structure_and_tabs() {
        let arc = Arc::new(
            Workspace::blank(
                "History",
                "12345678-9abc-4def-8123-456789abcdef",
                1251,
                true,
            )
            .unwrap(),
        );
        let mut editor = ProjectEditor {
            work: Some(arc.clone()),
            baseline: Some(arc.clone()),
            ..Default::default()
        };
        editor.open_tab(0);
        editor.confirm_discard = true;
        editor.record_revision();
        assert!(!editor.confirm_discard);
        editor
            .drafts
            .insert(0, "Option Explicit\n' checkpoint\n".into());
        editor.record_revision();
        editor.work = Some(Arc::new(
            arc.stage(
                &editor.drafts,
                &WorkspaceEdit::AddModule {
                    name: "Extra".into(),
                    class: false,
                },
            )
            .unwrap(),
        ));
        editor.drafts.clear();
        editor.tabs.clear();
        editor.open_tab(1);
        assert!(editor.restore_revision(false));
        assert_eq!(editor.work.as_ref().unwrap().components().len(), 1);
        assert_eq!(editor.tabs, [0]);
        assert!(editor.drafts[&0].contains("checkpoint"));
        assert!(editor.restore_revision(true));
        assert_eq!(editor.work.as_ref().unwrap().components().len(), 2);
        assert_eq!(editor.tabs, [1]);
        assert!(editor.drafts.is_empty());
        assert!(editor.restore_revision(false));
        editor.record_revision();
        assert!(editor.redo.is_empty());
        for _ in 0..40 {
            editor.record_revision();
        }
        assert_eq!(editor.undo.len(), HISTORY_COUNT);
        let mut oversized = editor.revision().unwrap();
        oversized.bytes = HISTORY_BYTES + 1;
        keep_revision(&mut editor.undo, oversized);
        assert!(editor.undo.is_empty());
    }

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
        let p = navigation::procedures(editor.drafts.get(&1).unwrap())
            .into_iter()
            .next();
        let target = p.map(|p| p.span).unwrap_or(0..1);
        editor.navigate(1, target);
        assert_eq!(editor.selected, Some(1));
        assert!(editor.jump.is_some());
        editor.query = "Option".into();
        editor.completion = true;
        let ctx = egui::Context::default();
        for lang in [Language::Russian, Language::English] {
            let frame = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| editor.ui(ui, lang));
            });
            assert!(!frame.shapes.is_empty());
            assert_eq!(editor.drafts.len(), 2);
            assert!(editor.jump.is_none());
        }
    }
}
