//! Local VBA body editor. No macro execution, parsing claims or external services.
use crate::operations::Language;
use eframe::egui::{self, Color32, FontId, text::LayoutJob};
use vba_core::{form_preview::Control, vbeform::LayoutSession};

const LIMIT: usize = 512 * 1024;

#[derive(Default)]
pub struct CodeEditor {
    baseline: String,
    pub draft: String,
    query: String,
    replacement: String,
    available: bool,
    message: String,
    event_form: bool,
    event: String,
    event_control: Option<String>,
}
impl CodeEditor {
    pub fn load(&mut self, session: Option<&LayoutSession>) {
        *self = Self::default();
        if let Some(Ok(code)) = session.map(LayoutSession::code_body)
            && code.len() <= LIMIT
        {
            self.baseline = code.clone();
            self.draft = code;
            self.available = true;
        }
    }
    pub fn dirty(&self) -> bool {
        self.available && self.draft != self.baseline
    }
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        lang: Language,
        enabled: bool,
        control: Option<&Control>,
    ) {
        let t = |en, ru| lang.text(en, ru);
        if !self.available {
            ui.label(t(
                "Code unavailable or larger than 512 KiB.",
                "Код недоступен или больше 512 КиБ.",
            ));
            return;
        }
        ui.add_enabled_ui(enabled, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(t("Find", "Найти"));
                ui.add(egui::TextEdit::singleline(&mut self.query).desired_width(140.));
                ui.label(t("Replace", "Заменить"));
                ui.add(egui::TextEdit::singleline(&mut self.replacement).desired_width(140.));
                let count = if self.query.is_empty() {
                    0
                } else {
                    self.draft.matches(&self.query).count()
                };
                ui.label(format!("{count}"));
                if ui
                    .add_enabled(
                        count > 0,
                        egui::Button::new(t("Replace all", "Заменить всё")),
                    )
                    .clicked()
                {
                    let len = self
                        .draft
                        .len()
                        .saturating_sub(count.saturating_mul(self.query.len()))
                        .saturating_add(count.saturating_mul(self.replacement.len()));
                    if len <= LIMIT {
                        self.draft = self.draft.replace(&self.query, &self.replacement);
                        self.message.clear();
                    } else {
                        self.message = t("Size limit exceeded.", "Превышен лимит размера.").into();
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                let control = control.filter(|c| !control_events(c.class_index).is_empty());
                let selected_name = control.map(|c| c.name.as_str());
                if self.event_control.as_deref() != selected_name {
                    self.event_control = selected_name.map(str::to_owned);
                    self.event_form = control.is_none();
                } else if control.is_none() {
                    self.event_form = true;
                }
                egui::ComboBox::from_id_salt("form_event_object")
                    .selected_text(if self.event_form {
                        "UserForm"
                    } else {
                        control.map_or("UserForm", |c| c.name.as_str())
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.event_form, true, "UserForm");
                        if let Some(c) = control {
                            ui.selectable_value(&mut self.event_form, false, &c.name);
                        }
                    });
                let (name, events) = if self.event_form {
                    ("UserForm", FORM_EVENTS)
                } else {
                    control.map_or(("UserForm", FORM_EVENTS), |c| {
                        (c.name.as_str(), control_events(c.class_index))
                    })
                };
                if !events.contains(&self.event.as_str()) {
                    self.event = events.first().copied().unwrap_or("").into();
                }
                egui::ComboBox::from_id_salt("form_event_name")
                    .selected_text(&self.event)
                    .show_ui(ui, |ui| {
                        for event in events {
                            ui.selectable_value(&mut self.event, (*event).to_owned(), *event);
                        }
                    });
                let procedure = format!("{name}_{}", self.event);
                if ui
                    .add_enabled(
                        !self.event.is_empty(),
                        egui::Button::new(t("Generate handler", "Создать обработчик")),
                    )
                    .clicked()
                {
                    let class = if self.event_form {
                        None
                    } else {
                        control.map(|c| c.class_index)
                    };
                    let parameters = event_parameters(class, &self.event);
                    match append_handler(&self.draft, &procedure, parameters) {
                        Some(next) => {
                            self.draft = next;
                            self.message.clear();
                        }
                        None => {
                            self.message = t(
                                "Invalid or existing name or size limit; no change.",
                                "Недопустимое или существующее имя либо превышен лимит; без изменений.",
                            ).into();
                        }
                    }
                }
                if ui
                    .add_enabled(
                        self.dirty(),
                        egui::Button::new(t("Reset code draft", "Сбросить черновик кода")),
                    )
                    .clicked()
                {
                    self.draft = self.baseline.clone();
                }
            });
            if !self.message.is_empty() {
                ui.label(&self.message);
            }
            let old = self.draft.clone();
            let color = ui.visuals().text_color();
            let dark = ui.visuals().dark_mode;
            let mut layouter = |ui: &egui::Ui, text: &str, _width: f32| {
                let mut job = highlight(text, color, dark);
                job.wrap.max_width = f32::INFINITY;
                ui.fonts(|f| f.layout_job(job))
            };
            egui::ScrollArea::both()
                .id_salt("form_code_scroll")
                .max_height(380.)
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        let lines = self.draft.bytes().filter(|b| *b == b'\n').count() + 1;
                        let numbers = (1..=lines)
                            .map(|n| n.to_string())
                            .collect::<Vec<_>>()
                            .join("\n");
                        ui.add_space(3.);
                        ui.label(
                            egui::RichText::new(numbers)
                                .font(FontId::monospace(13.))
                                .weak(),
                        );
                        ui.add(
                            egui::TextEdit::multiline(&mut self.draft)
                                .font(FontId::monospace(13.))
                                .code_editor()
                                .desired_width(600.)
                                .desired_rows(12)
                                .layouter(&mut layouter),
                        );
                    });
                });
            if self.draft.len() > LIMIT {
                self.draft = old;
                self.message = t("Size limit exceeded.", "Превышен лимит размера.").into();
            }
        });
        ui.label(t(
            "Literal case-sensitive search · immutable module attributes · no VBA compilation",
            "Точный поиск с учётом регистра · атрибуты модуля защищены · без компиляции VBA",
        ));
    }
}

// Documented MSForms event signatures, not generic ActiveX events.
// https://learn.microsoft.com/en-us/office/vba/language/reference/user-interface-help/queryclose-event
// https://learn.microsoft.com/en-us/office/vba/language/reference/user-interface-help/click-event
// https://learn.microsoft.com/en-us/office/vba/language/reference/user-interface-help/keypress-event
// https://learn.microsoft.com/en-us/office/vba/language/reference/user-interface-help/beforeupdate-event
const FORM_EVENTS: &[&str] = &[
    "Initialize",
    "Activate",
    "Deactivate",
    "Terminate",
    "Click",
    "QueryClose",
];

fn control_events(class: u16) -> &'static [&'static str] {
    match class {
        12 | 14 | 17 | 21 => &["Click"],
        23 => &["Change", "KeyPress", "BeforeUpdate", "AfterUpdate"],
        18 | 57 => &["Change", "Click"],
        24..=28 => &["Change", "Click"],
        16 => &["Change", "Click", "SpinUp", "SpinDown"],
        47 => &["Change", "Click", "Scroll"],
        _ => &[],
    }
}

fn event_parameters(class: Option<u16>, event: &str) -> &'static str {
    match (class, event) {
        (None, "QueryClose") => "Cancel As Integer, CloseMode As Integer",
        (Some(18 | 57), "Click") => "ByVal Index As Long",
        (Some(23), "KeyPress") => "ByVal KeyANSI As MSForms.ReturnInteger",
        (Some(23), "BeforeUpdate") => "ByVal Cancel As MSForms.ReturnBoolean",
        _ => "",
    }
}

fn append_handler(body: &str, name: &str, parameters: &str) -> Option<String> {
    if !name.is_ascii()
        || name.len() > 255
        || !name.bytes().next().is_some_and(|b| b.is_ascii_alphabetic())
        || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        || body
            .to_ascii_lowercase()
            .contains(&name.to_ascii_lowercase())
    {
        return None;
    }
    let next = format!("{body}\n\nPrivate Sub {name}({parameters})\n    \nEnd Sub\n");
    (next.len() <= LIMIT).then_some(next)
}

pub(crate) fn highlight(text: &str, normal: Color32, dark: bool) -> LayoutJob {
    let mut job = LayoutJob::default();
    let font_id = FontId::monospace(13.);
    let keyword = if dark {
        Color32::from_rgb(122, 176, 255)
    } else {
        Color32::from_rgb(0, 68, 160)
    };
    let comment = if dark {
        Color32::from_rgb(141, 190, 133)
    } else {
        Color32::from_rgb(40, 115, 50)
    };
    let string = if dark {
        Color32::from_rgb(238, 170, 114)
    } else {
        Color32::from_rgb(160, 68, 24)
    };
    let mut remaining = text;
    while !remaining.is_empty() {
        let first = remaining.chars().next().unwrap();
        let (end, color) = if first == '\'' {
            (remaining.find('\n').unwrap_or(remaining.len()), comment)
        } else if first == '"' {
            let tail = &remaining[1..];
            let end = tail.find(['"', '\n']).map_or(remaining.len(), |i| {
                1 + i + usize::from(tail.as_bytes()[i] == b'"')
            });
            (end, string)
        } else if first.is_alphabetic() || first == '_' {
            let end = remaining
                .find(|c: char| !c.is_alphanumeric() && c != '_')
                .unwrap_or(remaining.len());
            let word = remaining[..end].to_ascii_lowercase();
            let color = match word.as_str() {
                "rem" => comment,
                "option" | "explicit" | "private" | "public" | "sub" | "function" | "end"
                | "dim" | "as" | "if" | "then" | "else" | "elseif" | "for" | "each" | "next"
                | "do" | "loop" | "while" | "wend" | "select" | "case" | "set" | "nothing"
                | "true" | "false" | "byval" | "byref" | "const" | "on" | "error" | "goto"
                | "exit" | "with" | "property" | "get" | "let" | "integer" | "long" | "string"
                | "boolean" | "object" | "variant" | "double" | "new" => keyword,
                _ => normal,
            };
            (
                if word == "rem" {
                    remaining.find('\n').unwrap_or(remaining.len())
                } else {
                    end
                },
                color,
            )
        } else {
            (first.len_utf8(), normal)
        };
        job.append(
            &remaining[..end],
            0.,
            egui::TextFormat {
                font_id: font_id.clone(),
                color,
                ..Default::default()
            },
        );
        remaining = &remaining[end..];
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handlers_are_bounded_and_do_not_duplicate_names() {
        let code = append_handler("Option Explicit\n", "UserForm_Initialize", "").unwrap();
        assert!(code.contains("Private Sub UserForm_Initialize()"));
        assert!(append_handler(&code, "userform_initialize", "").is_none());
        assert!(append_handler("", "bad name", "").is_none());
        assert!(append_handler("", "1bad", "").is_none());
        assert!(append_handler("", "", "").is_none());
        assert!(append_handler(&"a".repeat(LIMIT), "Button_Click", "").is_none());
    }
    #[test]
    fn catalog_offers_only_known_events() {
        assert_eq!(control_events(17), ["Click"]);
        assert!(control_events(23).contains(&"BeforeUpdate"));
        assert_eq!(control_events(57), ["Change", "Click"]);
        assert_eq!(control_events(18), ["Change", "Click"]);
        assert!(control_events(16).contains(&"SpinDown"));
        assert!(control_events(47).contains(&"Scroll"));
        assert!(control_events(0x7fff).is_empty());
        for event in control_events(16) {
            assert!(
                append_handler("Option Explicit", &format!("SpinButton1_{event}"), "").is_some()
            );
        }
    }
    #[test]
    fn signatures_distinguish_form_tabs_and_text_controls() {
        for (class, name, event, parameters) in [
            (
                None,
                "UserForm",
                "QueryClose",
                "Cancel As Integer, CloseMode As Integer",
            ),
            (Some(57), "MultiPage1", "Click", "ByVal Index As Long"),
            (Some(18), "TabStrip1", "Click", "ByVal Index As Long"),
            (
                Some(23),
                "TextBox1",
                "KeyPress",
                "ByVal KeyANSI As MSForms.ReturnInteger",
            ),
            (
                Some(23),
                "TextBox1",
                "BeforeUpdate",
                "ByVal Cancel As MSForms.ReturnBoolean",
            ),
            (Some(17), "CommandButton1", "Click", ""),
        ] {
            let handler = format!("{name}_{event}");
            assert_eq!(event_parameters(class, event), parameters);
            assert!(
                append_handler("", &handler, parameters)
                    .unwrap()
                    .contains(&format!("Private Sub {handler}({parameters})"))
            );
        }
    }

    #[test]
    fn event_picker_follows_selected_control() {
        let session = LayoutSession::blank("Demo", "Demo", [6000, 4000], false, 1251)
            .unwrap()
            .stage_structure(&vba_core::form_preview::StructureEdit::Add {
                kind: vba_core::form_preview::ToolboxControl::TextBox,
                name: "TextBox1".into(),
                position: [100, 100],
                size: [1000, 400],
            })
            .unwrap();
        let mut editor = CodeEditor::default();
        editor.load(Some(&session));
        let ctx = egui::Context::default();
        let frame = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                editor.ui(
                    ui,
                    Language::English,
                    true,
                    session.preview().controls.first(),
                );
            });
        });
        assert!(!frame.shapes.is_empty());
        assert_eq!(editor.event_control.as_deref(), Some("TextBox1"));
        assert!(!editor.event_form);
        assert_eq!(editor.event, "Change");
        assert!(!editor.dirty());
    }

    #[test]
    fn highlighting_preserves_every_character() {
        let text = "Private Sub X()\n  MsgBox \"Привет\" 'comment\nEnd Sub\n";
        let job = highlight(text, Color32::WHITE, true);
        assert_eq!(job.text, text);
        assert!(job.sections.len() > 5);
    }
}
