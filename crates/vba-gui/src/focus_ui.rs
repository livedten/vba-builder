//! Focus Design: native egui renderer, shared safe command catalogue, no webview.
use crate::{
    focus_model::{self as model, CATEGORIES, Category, Preferences, Theme},
    operations::{self, FieldKind, Language, OPERATIONS},
};
use eframe::egui::{self, Color32, RichText};
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Duration,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Ready,
    Running,
    Success,
    Error,
}
struct ResultLog {
    ok: bool,
    text: String,
}
struct Focus {
    lang: Language,
    project_first: bool,
    prefs: Preferences,
    settings: Option<PathBuf>,
    cat: Category,
    query: String,
    selected: Option<usize>,
    values: BTreeMap<usize, Vec<String>>,
    log: String,
    log_operation: Option<usize>,
    status: Status,
    worker: Option<Receiver<ResultLog>>,
    smoke_window: bool,
    settings_warning: bool,
    designer: crate::form_designer::Designer,
    project_editor: crate::project_editor::ProjectEditor,
}
impl Focus {
    fn new(requested: Option<Language>, settings: Option<PathBuf>, smoke_window: bool) -> Self {
        let mut prefs = settings
            .as_deref()
            .map(Preferences::read)
            .unwrap_or_default();
        let lang = requested.unwrap_or_else(|| match prefs.language.as_str() {
            "ru" => Language::Russian,
            "en" => Language::English,
            _ => {
                let locale = std::env::var("LANG").unwrap_or_default();
                if locale.starts_with("ru") || locale.starts_with("be") {
                    Language::Russian
                } else {
                    Language::English
                }
            }
        });
        prefs.language = lang.text("en", "ru").into();
        let mut app = Self {
            lang,
            project_first: true,
            prefs,
            settings,
            cat: Category::Build,
            query: String::new(),
            selected: None,
            values: BTreeMap::new(),
            log: lang
                .text(
                    "Choose an operation and local files.",
                    "Выберите операцию и локальные файлы.",
                )
                .into(),
            log_operation: None,
            status: Status::Ready,
            worker: None,
            smoke_window,
            settings_warning: false,
            designer: Default::default(),
            project_editor: Default::default(),
        };
        app.project_editor.apply_layout(app.prefs.workspace_layout);
        app.designer.apply_layout(app.prefs.standalone_designer);
        app.select(OPERATIONS.iter().position(|op| op.verb == "create-swp"));
        app
    }
    fn t(&self, en: &'static str, ru: &'static str) -> &'static str {
        self.lang.text(en, ru)
    }
    fn select(&mut self, i: Option<usize>) {
        self.selected = i;
        if let Some(i) = i {
            self.values.entry(i).or_insert_with(|| self.prefs.fields(i));
        }
    }
    fn save(&mut self) {
        self.prefs.workspace_layout = self.project_editor.layout();
        self.prefs.standalone_designer = self.designer.layout();
        if let Some(path) = &self.settings {
            self.settings_warning = self.prefs.write(path).is_err();
        }
    }
    fn remember(&mut self) {
        for (&i, v) in &self.values {
            self.prefs.remember_fields(i, v);
        }
        self.save();
    }
    fn fail(&mut self, txt: String) {
        self.log_operation = self.selected;
        self.status = Status::Error;
        self.log = txt;
    }
    fn start(&mut self) {
        if self.worker.is_some() {
            return;
        }
        let Some(i) = self.selected else { return };
        self.log_operation = Some(i);
        let values: Vec<_> = self.values[&i].iter().map(OsString::from).collect();
        let args = match operations::args(i, &values) {
            Ok(v) => v,
            Err(_) => {
                self.fail(
                    self.t(
                        "Complete all required fields.",
                        "Заполните все обязательные поля.",
                    )
                    .into(),
                );
                return;
            }
        };
        let Some(cli) = std::env::current_exe()
            .ok()
            .and_then(|p| operations::sibling_cli(&p).ok())
            .filter(|p| p.is_file())
        else {
            self.fail(
                self.t(
                    "Place the CLI next to the GUI.",
                    "CLI должен находиться рядом с GUI.",
                )
                .into(),
            );
            return;
        };
        self.remember();
        let lang = self.lang;
        let (tx, rx) = mpsc::channel();
        match std::thread::Builder::new().spawn(move || {
            let _ = tx.send(execute(&cli, &args, lang));
        }) {
            Ok(_) => {
                self.worker = Some(rx);
                self.status = Status::Running;
                self.log = self
                    .t(
                        "Running local operation…",
                        "Выполняется локальная операция…",
                    )
                    .into()
            }
            Err(e) => self.fail(e.to_string()),
        }
    }
    fn poll(&mut self) {
        if let Some(rx) = &self.worker {
            match rx.try_recv() {
                Ok(r) => {
                    self.worker = None;
                    self.status = if r.ok { Status::Success } else { Status::Error };
                    self.log = r.text
                }
                Err(TryRecvError::Disconnected) => {
                    self.worker = None;
                    self.fail(
                        self.t("Worker disconnected.", "Рабочий поток отключён.")
                            .into(),
                    )
                }
                Err(TryRecvError::Empty) => {}
            }
        }
    }
    fn apply_theme(&self, ctx: &egui::Context) {
        ctx.set_theme(match self.prefs.theme {
            Theme::System => egui::ThemePreference::System,
            Theme::Light => egui::ThemePreference::Light,
            Theme::Dark => egui::ThemePreference::Dark,
        });
    }
    fn show(&mut self, ctx: &egui::Context) {
        self.poll();
        self.apply_theme(ctx);
        let busy = self.worker.is_some();
        let wide = ctx.screen_rect().width() > 760.0;
        if busy {
            ctx.request_repaint_after(Duration::from_millis(100));
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        }
        egui::TopBottomPanel::top("focus_header").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(22., 22.), egui::Sense::hover());
                let p = ui.painter();
                p.rect_filled(r, 4., Color32::from_rgb(25, 92, 198));
                p.text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    "V",
                    egui::FontId::proportional(16.),
                    Color32::WHITE,
                );
                ui.strong("VBA Builder");
                ui.label(RichText::new(env!("CARGO_PKG_VERSION")).weak());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        let mut theme = self.prefs.theme;
                        egui::ComboBox::from_id_salt("theme")
                            .selected_text(match theme {
                                Theme::System => self.t("System", "Система"),
                                Theme::Light => self.t("Light", "Светлая"),
                                Theme::Dark => self.t("Dark", "Тёмная"),
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut theme,
                                    Theme::System,
                                    self.t("System", "Система"),
                                );
                                ui.selectable_value(
                                    &mut theme,
                                    Theme::Light,
                                    self.t("Light", "Светлая"),
                                );
                                ui.selectable_value(
                                    &mut theme,
                                    Theme::Dark,
                                    self.t("Dark", "Тёмная"),
                                );
                            });
                        if theme != self.prefs.theme {
                            self.prefs.theme = theme;
                            self.save();
                        }
                        let mut lang = self.lang;
                        egui::ComboBox::from_id_salt("lang")
                            .selected_text(self.t("EN", "RU"))
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut lang, Language::English, "English");
                                ui.selectable_value(&mut lang, Language::Russian, "Русский");
                            });
                        if lang != self.lang {
                            self.lang = lang;
                            self.prefs.language = self.t("en", "ru").into();
                            self.save();
                        }
                    });
                });
            });
        });
        egui::TopBottomPanel::bottom("focus_status").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                let (txt, color) = match self.status {
                    Status::Ready => (self.t("Ready", "Готово"), Color32::from_rgb(81, 160, 119)),
                    Status::Running => (
                        self.t("Running", "Выполняется"),
                        Color32::from_rgb(220, 154, 54),
                    ),
                    Status::Success => (
                        self.t("Last operation completed", "Последняя операция завершена"),
                        Color32::from_rgb(81, 160, 119),
                    ),
                    Status::Error => (
                        self.t("Last operation failed", "Ошибка последней операции"),
                        Color32::from_rgb(220, 95, 95),
                    ),
                };
                let (dot, _) = ui.allocate_exact_size(egui::vec2(10., 10.), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 4., color);
                ui.label(txt);
                ui.separator();
                ui.label(self.t(
                    "Local files · No VBA execution · Experimental",
                    "Локальные файлы · Без запуска VBA · Alpha",
                ));
                if self.settings_warning {
                    ui.label(
                        RichText::new(self.t("Settings not saved", "Настройки не сохранены"))
                            .color(Color32::from_rgb(220, 154, 54)),
                    );
                }
            });
        });
        egui::TopBottomPanel::top("workspace_mode").show(ctx, |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let lang = self.lang;
                    ui.selectable_value(
                        &mut self.project_first,
                        true,
                        lang.text("Project editor", "Редактор проекта"),
                    );
                    if ui.button(lang.text("Create SWP", "Создать SWP")).clicked() {
                        self.project_first = true;
                        self.project_editor.request_new_project();
                    }
                    ui.selectable_value(
                        &mut self.project_first,
                        false,
                        lang.text("Advanced tools", "Дополнительные инструменты"),
                    );
                });
            });
        });
        if wide && !self.project_first {
            egui::SidePanel::left("focus_nav")
                .resizable(false)
                .exact_width(197.)
                .show(ctx, |ui| {
                    ui.add_space(12.);
                    ui.label(RichText::new(self.t("TOOLS", "ИНСТРУМЕНТЫ")).small().weak());
                    ui.add_space(8.);
                    ui.add_enabled_ui(!busy, |ui| {
                        for &cat in CATEGORIES {
                            let text = cat.label(self.lang);
                            if ui
                                .add_sized(
                                    [ui.available_width(), 34.],
                                    egui::Button::new(text).selected(self.cat == cat),
                                )
                                .clicked()
                            {
                                self.cat = cat;
                                self.query.clear();
                                self.select(model::filtered(cat, "").first().copied());
                            }
                        }
                    });
                    ui.separator();
                    self.preference_ui(ui, busy);
                });
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if self.project_first {
                        ui.add_enabled_ui(!busy, |ui| self.project_editor.ui(ui, self.lang));
                    } else {
                        self.workspace_ui(ui, ctx, busy, wide);
                    }
                });
        });
        if self.smoke_window {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
    fn workspace_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, busy: bool, wide: bool) {
        ui.add_space(8.);
        ui.heading(self.cat.label(self.lang));
        ui.label(
            RichText::new(self.t(
                "Inspect, export and assemble VBA projects locally.",
                "Просмотр, экспорт и сборка VBA-проектов локально.",
            ))
            .weak(),
        );
        ui.add_space(12.);
        if !wide {
            ui.add_enabled_ui(!busy, |ui| {
                let mut cat = self.cat;
                egui::ComboBox::from_id_salt("compact_cat")
                    .selected_text(cat.label(self.lang))
                    .show_ui(ui, |ui| {
                        for &c in CATEGORIES {
                            ui.selectable_value(&mut cat, c, c.label(self.lang));
                        }
                    });
                if cat != self.cat {
                    self.cat = cat;
                    self.query.clear();
                    self.select(model::filtered(cat, "").first().copied());
                }
            });
        }
        if self.cat == Category::Modules {
            egui::CollapsingHeader::new(self.t("Project workspace", "Рабочая область проекта"))
                .default_open(true)
                .show(ui, |ui| self.project_editor.ui(ui, self.lang));
            ui.separator();
        }
        if self.cat == Category::Forms {
            egui::CollapsingHeader::new(self.t("Visual form preview", "Визуальный просмотр форм"))
                .default_open(true)
                .show(ui, |ui| self.designer.ui(ui, self.lang));
            ui.separator();
        }
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal(|ui| {
                let hint = self.t("Search all operations…", "Поиск по всем операциям…");
                ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text(hint)
                        .desired_width((ui.available_width() - 85.).max(60.)),
                );
                if ui.button(self.t("Clear", "Сброс")).clicked() {
                    self.query.clear();
                }
            });
        });
        let matches = model::filtered(self.cat, &self.query);
        if !matches.iter().any(|i| Some(*i) == self.selected) {
            self.select(matches.first().copied());
        }
        ui.add_space(10.);
        egui::Frame::group(ui.style())
            .inner_margin(16)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.add_enabled_ui(!busy, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(self.t("Operation", "Операция"));
                        ui.weak(format!("{} / {}", matches.len(), OPERATIONS.len()));
                    });
                    let mut sel = self.selected;
                    egui::ComboBox::from_id_salt(("op", self.cat as u8, self.query.as_str()))
                        .width(ui.available_width())
                        .height(operation_menu_height(ctx.screen_rect().height()))
                        .selected_text(
                            sel.map(|i| model::title(i, self.lang))
                                .unwrap_or(self.t("No matches", "Ничего не найдено")),
                        )
                        .show_ui(ui, |ui| {
                            for i in matches {
                                ui.selectable_value(&mut sel, Some(i), model::title(i, self.lang));
                            }
                        });
                    if sel != self.selected {
                        self.select(sel);
                    }
                    if let Some(i) = self.selected {
                        self.fields_ui(ui, i);
                    }
                });
                ui.add_space(12.);
                ui.horizontal_wrapped(|ui| {
                    let label = self.t("Run operation", "Выполнить");
                    let button =
                        egui::Button::new(RichText::new(label).color(Color32::WHITE).strong())
                            .fill(Color32::from_rgb(25, 92, 198))
                            .min_size(egui::vec2(154., 36.));
                    if ui
                        .add_enabled(!busy && self.selected.is_some(), button)
                        .clicked()
                    {
                        self.start();
                    }
                    if busy {
                        ui.spinner();
                    }
                    if let Some(i) = self.selected {
                        let note = if has_output(i) {
                            self.t("New output files only", "Только новые выходные файлы")
                        } else {
                            self.t("Read-only operation", "Только чтение")
                        };
                        ui.label(RichText::new(note).weak());
                    }
                });
            });
        ui.add_space(12.);
        egui::Frame::group(ui.style())
            .inner_margin(12)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.strong(self.t("Operation log", "Журнал операций"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(self.t("Copy", "Копировать")).clicked() {
                            let text = if let Some(i) = self.log_operation {
                                format!("{}\n\n{}", model::title(i, self.lang), self.log)
                            } else {
                                self.log.clone()
                            };
                            ctx.copy_text(text);
                        }
                    });
                });
                ui.separator();
                if let Some(i) = self.log_operation {
                    let prefix = if Some(i) == self.selected {
                        self.t("Operation", "Операция")
                    } else {
                        self.t("Previous operation", "Предыдущая операция")
                    };
                    ui.label(
                        RichText::new(format!("{prefix}: {}", model::title(i, self.lang))).strong(),
                    );
                    ui.weak(self.t(
                        "Original CLI output / local status",
                        "Исходный вывод CLI / локальный статус",
                    ));
                }
                egui::ScrollArea::vertical()
                    .id_salt("log")
                    .max_height((ctx.screen_rect().height() * 0.35).clamp(150., 420.))
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut self.log.as_str())
                                .font(egui::TextStyle::Monospace)
                                .desired_width(f32::INFINITY)
                                .desired_rows(5),
                        );
                    });
            });
        if !wide {
            self.preference_ui(ui, busy);
        }
    }
    fn fields_ui(&mut self, ui: &mut egui::Ui, i: usize) {
        let op = &OPERATIONS[i];
        if op.verb == "create-swp" {
            ui.label(
                RichText::new(self.t(
                    "No existing SWP needed. Experimental source-only creation.",
                    "Исходный SWP не нужен. Экспериментальная сборка с нуля.",
                ))
                .weak(),
            );
        } else if op.verb == "build-project" {
            ui.label(
                RichText::new(self.t(
                    "Uses the existing SWP as a template. Original is preserved.",
                    "Использует существующий SWP как шаблон. Оригинал сохраняется.",
                ))
                .weak(),
            );
        }
        let lang = self.lang;
        let mut error = None;
        let v = self.values.get_mut(&i).expect("selected fields");
        for (n, f) in op.fields.iter().enumerate() {
            ui.add_space(8.);
            ui.label(f.label(lang));
            ui.horizontal(|ui| {
                let w = if f.kind == FieldKind::Text {
                    ui.available_width()
                } else {
                    (ui.available_width() - 100.).max(55.)
                };
                ui.add(egui::TextEdit::singleline(&mut v[n]).desired_width(w));
                if f.kind != FieldKind::Text && ui.button(lang.text("Browse…", "Обзор…")).clicked()
                {
                    match choose(f.kind, &v[n], lang) {
                        Ok(Some(p)) => v[n] = p,
                        Ok(None) => {}
                        Err(e) => error = Some(e),
                    }
                }
            });
        }
        if let Some(e) = error {
            self.fail(e);
        }
    }
    fn preference_ui(&mut self, ui: &mut egui::Ui, busy: bool) {
        ui.add_enabled_ui(!busy, |ui| {
            let mut remember = self.prefs.remember;
            if ui
                .checkbox(
                    &mut remember,
                    self.t("Remember input paths", "Запоминать пути"),
                )
                .changed()
            {
                self.prefs.remember = remember;
                if !remember {
                    self.prefs.forget();
                }
                self.save();
            }
            if ui
                .button(self.t("Forget saved paths", "Очистить историю"))
                .clicked()
            {
                self.prefs.forget();
                self.prefs.remember = false;
                self.save();
            }
            if ui
                .button(self.t("Save IDE layout", "Сохранить компоновку IDE"))
                .clicked()
            {
                self.save();
            }
            if ui
                .button(self.t("Reset IDE layout", "Сбросить компоновку IDE"))
                .clicked()
            {
                self.project_editor
                    .apply_layout(model::WorkspaceLayout::default());
                self.designer
                    .apply_layout(model::DesignerLayout::default());
                self.save();
            }
            ui.label(
                RichText::new(self.t(
                    "Saved on this device only.",
                    "Хранится только на устройстве.",
                ))
                .small()
                .weak(),
            );
        });
    }
}
impl eframe::App for Focus {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.show(ctx)
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.remember();
    }
}
fn choose(kind: FieldKind, current: &str, lang: Language) -> Result<Option<String>, String> {
    let mut dlg = rfd::FileDialog::new();
    let path = Path::new(current);
    if let Some(parent) = if path.is_dir() {
        Some(path)
    } else {
        path.parent().filter(|p| p.is_dir())
    } {
        dlg = dlg.set_directory(parent);
    }
    let out = match kind {
        FieldKind::OpenFile(ext) => dlg
            .add_filter(
                lang.text("Supported files", "Поддерживаемые файлы"),
                &ext.split(';').collect::<Vec<_>>(),
            )
            .pick_file(),
        FieldKind::SaveFile(ext) => {
            if !ext.is_empty() {
                dlg = dlg.add_filter(ext, &[ext]);
            }
            dlg.set_title(lang.text("Choose a NEW file", "Выберите НОВЫЙ файл"))
                .save_file()
        }
        FieldKind::OpenDirectory => dlg.pick_folder(),
        FieldKind::NewDirectory(leaf) => match dlg
            .set_title(lang.text("Choose parent folder", "Выберите родительскую папку"))
            .pick_folder()
        {
            Some(p) => Some(operations::next_output_folder(&p, leaf).ok_or_else(|| {
                lang.text(
                    "No unused output folder name.",
                    "Нет свободного имени папки.",
                )
                .to_string()
            })?),
            None => None,
        },
        FieldKind::Text => None,
    };
    out.map(|p| {
        p.into_os_string().into_string().map_err(|_| {
            lang.text(
                "Non-Unicode path: use CLI.",
                "Путь не Unicode: используйте CLI.",
            )
            .into()
        })
    })
    .transpose()
}
fn execute(cli: &Path, args: &[OsString], lang: Language) -> ResultLog {
    let mut cmd = Command::new(cli);
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    match cmd.output() {
        Ok(out) => {
            let code = out
                .status
                .code()
                .map_or_else(|| out.status.to_string(), |code| code.to_string());
            let label = lang.text("Exit status", "Код завершения");
            let mut text = format!("{label}: {code}\n\n");
            for data in [&out.stdout, &out.stderr] {
                let n = data.len().min(120_000);
                text.push_str(&String::from_utf8_lossy(&data[..n]));
                if n < data.len() {
                    text.push_str("\n[Display truncated / Журнал сокращён]\n");
                }
            }
            ResultLog {
                ok: out.status.success(),
                text,
            }
        }
        Err(e) => ResultLog {
            ok: false,
            text: e.to_string(),
        },
    }
}
fn operation_menu_height(viewport_height: f32) -> f32 {
    (viewport_height * 0.56).clamp(210., 520.)
}

fn has_output(i: usize) -> bool {
    OPERATIONS[i]
        .fields
        .iter()
        .any(|f| matches!(f.kind, FieldKind::SaveFile(_) | FieldKind::NewDirectory(_)))
}

fn configure_style(ctx: &egui::Context) {
    for (theme, mut visuals) in [
        (egui::Theme::Light, egui::Visuals::light()),
        (egui::Theme::Dark, egui::Visuals::dark()),
    ] {
        let dark = theme == egui::Theme::Dark;
        visuals.panel_fill = if dark {
            Color32::from_rgb(25, 32, 44)
        } else {
            Color32::from_rgb(243, 246, 251)
        };
        visuals.window_fill = if dark {
            Color32::from_rgb(32, 40, 54)
        } else {
            Color32::WHITE
        };
        visuals.selection.bg_fill = if dark {
            Color32::from_rgb(41, 67, 103)
        } else {
            Color32::from_rgb(207, 227, 255)
        };
        visuals.selection.stroke.color = if dark {
            Color32::from_rgb(216, 233, 255)
        } else {
            Color32::from_rgb(23, 66, 133)
        };
        visuals.extreme_bg_color = if dark {
            Color32::from_rgb(19, 25, 35)
        } else {
            Color32::WHITE
        };
        let (idle, hover, active, border, foreground) = if dark {
            (
                Color32::from_rgb(39, 49, 64),
                Color32::from_rgb(51, 65, 84),
                Color32::from_rgb(46, 77, 116),
                Color32::from_rgb(75, 89, 108),
                Color32::from_rgb(232, 238, 246),
            )
        } else {
            (
                Color32::from_rgb(230, 235, 243),
                Color32::from_rgb(218, 228, 243),
                Color32::from_rgb(197, 218, 245),
                Color32::from_rgb(153, 170, 192),
                Color32::from_rgb(29, 42, 61),
            )
        };
        for (widget, fill) in [
            (&mut visuals.widgets.inactive, idle),
            (&mut visuals.widgets.hovered, hover),
            (&mut visuals.widgets.active, active),
            (&mut visuals.widgets.open, active),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke.color = border;
            widget.fg_stroke.color = foreground;
            widget.corner_radius = egui::CornerRadius::same(6);
        }
        ctx.set_visuals_of(theme, visuals);
    }
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8., 7.);
        style.spacing.button_padding = egui::vec2(10., 6.);
        style.spacing.interact_size.y = 30.;
        style.spacing.combo_height = 420.;
    });
}
fn icon() -> egui::IconData {
    egui::IconData {
        rgba: crate::icon_asset::rgba(64),
        width: 64,
        height: 64,
    }
}
pub fn run(lang: Option<Language>, smoke_window: bool) -> eframe::Result {
    let settings = if smoke_window {
        None
    } else {
        model::settings_path()
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1024., 720.])
            .with_min_inner_size([580., 480.])
            .with_icon(icon()),
        ..Default::default()
    };
    eframe::run_native(
        "VBA Builder",
        options,
        Box::new(move |cc| {
            configure_style(&cc.egui_ctx);
            Ok(Box::new(Focus::new(lang, settings, smoke_window)))
        }),
    )
}
pub fn smoke(manifest: Option<&OsStr>) -> bool {
    let ctx = egui::Context::default();
    configure_style(&ctx);
    let mut f = Focus::new(Some(Language::English), None, false);
    for theme in [Theme::Light, Theme::Dark, Theme::System] {
        f.prefs.theme = theme;
        for lang in [Language::English, Language::Russian] {
            f.lang = lang;
            for i in 0..OPERATIONS.len() {
                f.cat = Category::All;
                f.select(Some(i));
                let o = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            if i % 2 == 0 {
                                egui::vec2(1024., 720.)
                            } else {
                                egui::vec2(580., 480.)
                            },
                        )),
                        ..Default::default()
                    },
                    |ctx| f.show(ctx),
                );
                if o.shapes.is_empty() {
                    return false;
                }
            }
        }
    }
    for category in [Category::Modules, Category::Forms] {
        f.cat = category;
        f.select(model::filtered(category, "").first().copied());
        let output = ctx.run(egui::RawInput::default(), |ctx| f.show(ctx));
        if output.shapes.is_empty() {
            return false;
        }
    }
    for (scale, logical) in [
        (1.0, egui::vec2(1920., 1080.)),
        (1.5, egui::vec2(1706., 960.)),
        (2.0, egui::vec2(1920., 1080.)),
    ] {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, logical)),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .expect("root viewport")
            .native_pixels_per_point = Some(scale);
        let output = ctx.run(input, |ctx| f.show(ctx));
        if output.shapes.is_empty() || (ctx.pixels_per_point() - scale).abs() > 0.01 {
            return false;
        }
    }
    if let Some(m) = manifest {
        let Ok(gui) = std::env::current_exe() else {
            return false;
        };
        let Ok(cli) = operations::sibling_cli(&gui) else {
            return false;
        };
        let result = execute(
            &cli,
            &["verify-build".into(), m.into(), "swp".into()],
            Language::English,
        );
        if !result.ok {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operation_menu_scales_with_viewport() {
        assert_eq!(operation_menu_height(200.), 210.);
        assert!(operation_menu_height(720.) > 400.);
        assert_eq!(operation_menu_height(1440.), 520.);
    }

    #[test]
    fn log_belongs_to_executed_operation_after_navigation() {
        let mut f = Focus::new(Some(Language::English), None, false);
        let inspect = OPERATIONS
            .iter()
            .position(|op| op.verb == "inspect")
            .unwrap();
        let create = OPERATIONS
            .iter()
            .position(|op| op.verb == "create-swp")
            .unwrap();
        f.select(Some(inspect));
        f.fail("synthetic result".into());
        f.select(Some(create));
        assert_eq!(f.log_operation, Some(inspect));
        assert_eq!(f.log, "synthetic result");
        assert!(!has_output(inspect));
        assert!(has_output(create));
    }
}
