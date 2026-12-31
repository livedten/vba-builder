//! Focus form geometry editor; never creates a native ActiveX control.
use crate::operations::Language;
use eframe::egui::{self, Color32, RichText};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
};
use vba_core::{
    form_preview::{FormPreview, GeometryEdit, editable, valid_geometry},
    vbeform::LayoutSession,
};

struct Loaded {
    model: FormPreview,
    session: Option<Arc<LayoutSession>>,
    notice: String,
}

fn pending(model: &FormPreview, original: &FormPreview) -> Vec<GeometryEdit> {
    model
        .controls
        .iter()
        .zip(&original.controls)
        .enumerate()
        .filter_map(|(index, (c, old))| {
            if !editable(old) || (c.position == old.position && c.size == old.size) {
                return None;
            }
            Some(GeometryEdit {
                index,
                position: c.position?,
                size: c.size?,
            })
        })
        .collect()
}

pub struct Designer {
    path: String,
    form: String,
    cp: String,
    pair: bool,
    model: Option<FormPreview>,
    selected: Option<usize>,
    error: String,
    rx: Option<Receiver<Result<Loaded, String>>>,
    session: Option<Arc<LayoutSession>>,
    notice: String,
    output: String,
    save_rx: Option<Receiver<Result<(), String>>>,
    saved: bool,
    zoom: f32,
}
impl Default for Designer {
    fn default() -> Self {
        Self {
            path: String::new(),
            form: String::new(),
            cp: "1251".into(),
            pair: false,
            model: None,
            selected: None,
            error: String::new(),
            rx: None,
            session: None,
            notice: String::new(),
            output: String::new(),
            save_rx: None,
            saved: false,
            zoom: 1.0,
        }
    }
}
impl Designer {
    pub fn ui(&mut self, ui: &mut egui::Ui, lang: Language) {
        let t = |en, ru| lang.text(en, ru);
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(result) => {
                    self.rx = None;
                    match result {
                        Ok(m) => {
                            self.model = Some(m.model);
                            self.session = m.session;
                            self.notice = m.notice;
                            self.selected = None;
                        }
                        Err(e) => self.error = e,
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.rx = None;
                    self.error = "Preview worker disconnected".into();
                }
                Err(TryRecvError::Empty) => ui
                    .ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100)),
            }
        }
        if let Some(rx) = &self.save_rx {
            match rx.try_recv() {
                Ok(result) => {
                    self.save_rx = None;
                    match result {
                        Ok(()) => self.saved = true,
                        Err(e) => self.error = e,
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.save_rx = None;
                    self.error = "Save worker disconnected".into();
                }
                Err(TryRecvError::Empty) => ui
                    .ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100)),
            }
        }
        let dirty = self
            .model
            .as_ref()
            .zip(self.session.as_ref())
            .is_some_and(|(m, s)| !pending(m, s.preview()).is_empty());
        let saving = self.save_rx.is_some();
        ui.heading(t("Form Designer", "Конструктор форм"));
        ui.label(t(
            "Experimental geometry editor · new FRM/FRX only · no VBA execution",
            "Экспериментальный редактор геометрии · новая пара FRM/FRX · без VBA",
        ));
        ui.add_enabled_ui(self.rx.is_none() && !dirty && !saving, |ui| {
            let prev = (
                self.path.clone(),
                self.form.clone(),
                self.cp.clone(),
                self.pair,
            );
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(
                    &mut self.pair,
                    false,
                    t("VBA project (.swp/.bin)", "Проект VBA (.swp/.bin)"),
                );
                ui.selectable_value(&mut self.pair, true, "FRM + FRX");
            });
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.path)
                        .desired_width((ui.available_width() - 100.).max(60.))
                        .hint_text(t("Local file", "Локальный файл")),
                );
                if ui.button(t("Browse…", "Обзор…")).clicked() {
                    let dialog = rfd::FileDialog::new();
                    let p = if self.pair {
                        dialog.add_filter("VBE Form", &["frm"]).pick_file()
                    } else {
                        dialog.add_filter("VBA", &["swp", "bin", "swb"]).pick_file()
                    };
                    if let Some(p) = p {
                        self.path = p.to_string_lossy().into_owned();
                    }
                }
            });
            if self.pair {
                ui.label(t(
                    "Adjacent .frx must have the same name. Select original code page.",
                    "Рядом необходим одноимённый .frx. Укажите кодовую страницу.",
                ));
                ui.horizontal(|ui| {
                    ui.label(t("Code page", "Кодировка"));
                    ui.text_edit_singleline(&mut self.cp);
                });
            } else {
                ui.horizontal(|ui| {
                    ui.label(t("UserForm name", "Имя UserForm"));
                    ui.text_edit_singleline(&mut self.form);
                });
            }
            if prev
                != (
                    self.path.clone(),
                    self.form.clone(),
                    self.cp.clone(),
                    self.pair,
                )
            {
                self.model = None;
                self.session = None;
                self.notice.clear();
                self.saved = false;
                self.selected = None;
                self.error.clear();
            }
            if ui
                .add_enabled(
                    !self.path.trim().is_empty() && (self.pair || !self.form.trim().is_empty()),
                    egui::Button::new(t("Open preview", "Открыть предпросмотр")),
                )
                .clicked()
            {
                self.model = None;
                self.session = None;
                self.notice.clear();
                self.saved = false;
                self.error.clear();
                self.selected = None;
                let path = PathBuf::from(&self.path);
                let name = self.form.clone();
                let cp = self.cp.parse::<u16>();
                let pair = self.pair;
                let (tx, rx) = mpsc::channel();
                match std::thread::Builder::new().spawn(move || {
                    let result = if pair {
                        cp.map_err(|e| e.to_string()).and_then(|cp| {
                            let frx = path.with_extension("frx");
                            match LayoutSession::from_pair(&path, &frx, cp) {
                                Ok(s) => Ok(Loaded {
                                    model: s.preview().clone(),
                                    session: Some(Arc::new(s)),
                                    notice: String::new(),
                                }),
                                Err(e) => vba_core::vbeform::preview_pair(&path, &frx, cp)
                                    .map(|model| Loaded {
                                        model,
                                        session: None,
                                        notice: e.to_string(),
                                    })
                                    .map_err(|e| e.to_string()),
                            }
                        })
                    } else {
                        match LayoutSession::from_project(&path, &name) {
                            Ok(s) => Ok(Loaded {
                                model: s.preview().clone(),
                                session: Some(Arc::new(s)),
                                notice: String::new(),
                            }),
                            Err(e) => vba_core::vbeform::preview_project(&path, &name)
                                .map(|model| Loaded {
                                    model,
                                    session: None,
                                    notice: e.to_string(),
                                })
                                .map_err(|e| e.to_string()),
                        }
                    };
                    let _ = tx.send(result);
                }) {
                    Ok(_) => self.rx = Some(rx),
                    Err(e) => self.error = e.to_string(),
                }
            }
        });
        if self.rx.is_some() {
            ui.spinner();
        }
        if !self.error.is_empty() {
            ui.colored_label(Color32::LIGHT_RED, &self.error);
        }
        if !self.notice.is_empty() {
            ui.label(format!(
                "{}: {}",
                t("Read-only", "Только чтение"),
                self.notice
            ));
        }
        let can_edit = self.session.is_some() && !saving;
        let Some(m) = &mut self.model else {
            return;
        };
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&m.name).strong());
            ui.label(format!(
                "{} {}",
                m.controls.len(),
                t("controls", "элементов")
            ));
            ui.add(egui::Slider::new(&mut self.zoom, 0.5..=2.0).text(t("Zoom", "Масштаб")));
        });
        ui.label(t("Drag supported controls, or edit geometry below. Visual style is approximate. Nested/unknown controls stay read-only.","Перетаскивайте поддерживаемые элементы или меняйте геометрию снизу. Стиль приблизительный. Вложенные/неизвестные элементы только для чтения."));
        if let Some(s) = &self.session {
            let edits = pending(m, s.preview());
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "{}: {}",
                    t("Changed controls", "Изменено элементов"),
                    edits.len()
                ));
                if ui
                    .add_enabled(
                        !saving && !edits.is_empty(),
                        egui::Button::new(t("Reset all", "Сбросить всё")),
                    )
                    .clicked()
                {
                    *m = s.preview().clone();
                    self.saved = false;
                }
            });
            let edits = pending(m, s.preview());
            ui.horizontal(|ui| {
                ui.label(t("New folder", "Новая папка"));
                ui.add_enabled(
                    !saving,
                    egui::TextEdit::singleline(&mut self.output)
                        .desired_width((ui.available_width() - 100.).max(60.)),
                );
                if ui
                    .add_enabled(!saving, egui::Button::new(t("Parent…", "Родитель…")))
                    .clicked()
                {
                    if let Some(parent) = rfd::FileDialog::new().pick_folder() {
                        self.output = parent
                            .join(format!("{}-edited", m.name))
                            .to_string_lossy()
                            .into_owned();
                    }
                }
            });
            if ui
                .add_enabled(
                    !saving && !edits.is_empty() && !self.output.trim().is_empty(),
                    egui::Button::new(t("Save new FRM + FRX", "Сохранить новые FRM + FRX")),
                )
                .clicked()
            {
                let source = Arc::clone(s);
                let out = PathBuf::from(&self.output);
                let (tx, rx) = mpsc::channel();
                self.error.clear();
                self.saved = false;
                match std::thread::Builder::new().spawn(move || {
                    let _ = tx.send(source.save(&edits, &out).map_err(|e| e.to_string()));
                }) {
                    Ok(_) => self.save_rx = Some(rx),
                    Err(e) => self.error = e.to_string(),
                }
            }
            if saving || self.save_rx.is_some() {
                ui.spinner();
            }
            if self.saved {
                ui.label(t(
                    "New pair saved. Original preserved. Host testing required.",
                    "Новая пара сохранена. Оригинал сохранён. Требуется проверка в VBA-хосте.",
                ));
            }
        }
        let width = (m.client_twips[0] as f32 / 15.).max(1.);
        let height = (m.client_twips[1] as f32 / 15.).max(1.);
        let scale = self.zoom.min(2000. / width).min(2000. / height);
        egui::ScrollArea::both()
            .id_salt("form_canvas")
            .max_height(380.)
            .show(ui, |ui| {
                let (r, _) = ui.allocate_exact_size(
                    egui::vec2(width * scale, height * scale + 26.),
                    egui::Sense::hover(),
                );
                let body = egui::Rect::from_min_max(r.min + egui::vec2(0., 26.), r.max);
                let painter = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                painter.rect_filled(r, 4., Color32::from_rgb(224, 228, 234));
                painter.rect_filled(
                    egui::Rect::from_min_size(r.min, egui::vec2(r.width(), 26.)),
                    4.,
                    Color32::from_rgb(57, 77, 105),
                );
                painter.text(
                    r.min + egui::vec2(8., 13.),
                    egui::Align2::LEFT_CENTER,
                    &m.caption,
                    egui::FontId::proportional(14.),
                    Color32::WHITE,
                );
                for (i, c) in m.controls.iter_mut().enumerate() {
                    let (Some(pos), Some(size)) = (c.position, c.size) else {
                        continue;
                    };
                    if c.depth != 0 {
                        continue;
                    }
                    let factor = 96. / 2540. * scale;
                    let cr = egui::Rect::from_min_size(
                        body.min + egui::vec2(pos[0] as f32, pos[1] as f32) * factor,
                        egui::vec2(size[0] as f32, size[1] as f32) * factor,
                    )
                    .intersect(body);
                    if !cr.is_positive() {
                        continue;
                    }
                    let resp = ui.interact(
                        cr,
                        ui.id().with(("preview_control", i)),
                        if can_edit && self.save_rx.is_none() && editable(c) {
                            egui::Sense::click_and_drag()
                        } else {
                            egui::Sense::click()
                        },
                    );
                    if resp.clicked() || resp.dragged() {
                        self.selected = Some(i);
                    }
                    if resp.dragged() && can_edit && self.save_rx.is_none() && editable(c) {
                        let d = resp.drag_delta() / factor;
                        let next = [
                            pos[0].saturating_add(d.x.round() as i32),
                            pos[1].saturating_add(d.y.round() as i32),
                        ];
                        if valid_geometry(next, size) {
                            c.position = Some(next);
                            self.saved = false;
                        }
                    }
                    let p = painter.with_clip_rect(cr.intersect(painter.clip_rect()));
                    let label = c.kind() == "Label";
                    let fill = match c.kind() {
                        "TextBox" | "ComboBox" | "ListBox" => Color32::WHITE,
                        "Label" => Color32::from_rgb(224, 228, 234),
                        _ => Color32::from_rgb(209, 217, 228),
                    };
                    p.rect_filled(cr, if label { 0. } else { 3. }, fill);
                    if !label || self.selected == Some(i) {
                        p.rect_stroke(
                            cr,
                            3.,
                            egui::Stroke::new(
                                if self.selected == Some(i) {
                                    2.0_f32
                                } else {
                                    1.0_f32
                                },
                                if self.selected == Some(i) {
                                    Color32::from_rgb(25, 92, 198)
                                } else {
                                    Color32::GRAY
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let fallback = if matches!(c.kind(), "TextBox" | "ComboBox" | "ListBox") {
                        ""
                    } else {
                        &c.name
                    };
                    let title = c
                        .caption
                        .as_deref()
                        .or(c.value.as_deref())
                        .unwrap_or(fallback);
                    p.text(
                        cr.left_center() + egui::vec2(4., 0.),
                        egui::Align2::LEFT_CENTER,
                        title,
                        egui::FontId::proportional((12. * scale).clamp(7., 24.)),
                        Color32::from_rgb(29, 35, 43),
                    );
                    if c.kind() == "ComboBox" {
                        p.text(
                            cr.right_center() - egui::vec2(3., 0.),
                            egui::Align2::RIGHT_CENTER,
                            "▾",
                            egui::FontId::proportional(12.),
                            Color32::DARK_GRAY,
                        );
                    }
                }
            });
        ui.columns(2, |cols| {
            cols[0].heading(t("Controls", "Компоненты"));
            egui::ScrollArea::vertical()
                .id_salt("form_tree")
                .max_height(240.)
                .show(&mut cols[0], |ui| {
                    for (i, c) in m.controls.iter().enumerate() {
                        if ui
                            .selectable_label(
                                self.selected == Some(i),
                                format!(
                                    "{}{}  [{}]{}",
                                    "  ".repeat(usize::from(c.depth.min(8))),
                                    c.name,
                                    c.kind(),
                                    if c.size.is_none() { " *" } else { "" }
                                ),
                            )
                            .clicked()
                        {
                            self.selected = Some(i);
                        }
                    }
                });
            cols[1].heading(t("Properties", "Свойства"));
            if let Some(c) = self.selected.and_then(|i| m.controls.get_mut(i)) {
                cols[1].label(format!("Name: {}", c.name));
                cols[1].label(format!("Type: {}", c.kind()));
                let edit_enabled = can_edit && self.save_rx.is_none() && editable(c);
                if let (Some(pos), Some(size)) = (c.position, c.size) {
                    let mut values = [pos[0], pos[1], size[0], size[1]];
                    let original = values;
                    cols[1].add_enabled_ui(edit_enabled, |ui| {
                        for (i, label) in ["Left", "Top", "Width", "Height"].into_iter().enumerate()
                        {
                            let mut pt = f64::from(values[i]) * 72. / 2540.;
                            ui.horizontal(|ui| {
                                ui.label(label);
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut pt)
                                            .speed(0.5)
                                            .max_decimals(2)
                                            .suffix(" pt")
                                            .range(if i < 2 {
                                                -28346.0..=28346.0
                                            } else {
                                                0.03..=28346.0
                                            }),
                                    )
                                    .changed()
                                {
                                    values[i] = (pt * 2540. / 72.).round() as i32;
                                }
                            });
                        }
                    });
                    if values != original
                        && valid_geometry([values[0], values[1]], [values[2], values[3]])
                    {
                        c.position = Some([values[0], values[1]]);
                        c.size = Some([values[2], values[3]]);
                        self.saved = false;
                    }
                    if !edit_enabled {
                        cols[1].label(t("Read-only geometry", "Геометрия только для чтения"));
                    }
                }
                if let Some(caption) = &c.caption {
                    cols[1].label(format!("Caption: {caption}"));
                }
                if let Some(w) = &c.detail_warning {
                    cols[1].label(w);
                }
            } else {
                cols[1].label(t("Select a control", "Выберите элемент"));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn read_only_preview_renders_bilingual() {
        let ctx = egui::Context::default();
        let mut state = Designer {
            model: Some(FormPreview {
                name: "Demo".into(),
                caption: "Пример".into(),
                client_twips: [4800, 3000],
                controls: vec![vba_core::form_preview::Control {
                    name: "Run".into(),
                    class_index: 17,
                    depth: 0,
                    position: Some([200, 200]),
                    size: Some([2000, 600]),
                    caption: Some("Пуск".into()),
                    value: None,
                    detail_warning: None,
                }],
            }),
            ..Default::default()
        };
        for lang in [Language::Russian, Language::English] {
            let frame = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(850., 650.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| state.ui(ui, lang));
                },
            );
            assert!(!frame.shapes.is_empty());
            assert_eq!(state.model.as_ref().unwrap().controls.len(), 1);
        }
    }
}
