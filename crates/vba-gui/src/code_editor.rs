//! Local VBA body editor. No macro execution, parsing claims or external services.
use crate::operations::Language;
use eframe::egui::{self, Color32, FontId, text::LayoutJob};
use vba_core::vbeform::LayoutSession;

const LIMIT: usize = 512 * 1024;

#[derive(Default)]
pub struct CodeEditor {
    baseline: String,
    pub draft: String,
    query: String,
    replacement: String,
    available: bool,
    message: String,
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
    pub fn ui(&mut self, ui: &mut egui::Ui, lang: Language, enabled: bool, button: Option<&str>) {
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
                for (label, proc) in [
                    (
                        t("Initialize event", "Событие Initialize"),
                        Some("UserForm_Initialize".to_owned()),
                    ),
                    (
                        t("Selected button Click", "Click выбранной кнопки"),
                        button.map(|n| format!("{n}_Click")),
                    ),
                ] {
                    if ui
                        .add_enabled(proc.is_some(), egui::Button::new(label))
                        .clicked()
                        && let Some(proc) = proc
                    {
                        match append_handler(&self.draft, &proc) {
                            Some(next) => {
                                self.draft = next;
                                self.message.clear();
                            }
                            None => {
                                self.message = t(
                                    "Existing name or size limit; no change.",
                                    "Имя уже встречается или превышен лимит; без изменений.",
                                )
                                .into()
                            }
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

fn append_handler(body: &str, name: &str) -> Option<String> {
    if !name.is_ascii()
        || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        || body
            .to_ascii_lowercase()
            .contains(&name.to_ascii_lowercase())
    {
        return None;
    }
    let next = format!("{body}\n\nPrivate Sub {name}()\n    \nEnd Sub\n");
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
        let code = append_handler("Option Explicit\n", "UserForm_Initialize").unwrap();
        assert!(code.contains("Private Sub UserForm_Initialize()"));
        assert!(append_handler(&code, "userform_initialize").is_none());
        assert!(append_handler("", "bad name").is_none());
        assert!(append_handler(&"a".repeat(LIMIT), "Button_Click").is_none());
    }
    #[test]
    fn highlighting_preserves_every_character() {
        let text = "Private Sub X()\n  MsgBox \"Привет\" 'comment\nEnd Sub\n";
        let job = highlight(text, Color32::WHITE, true);
        assert_eq!(job.text, text);
        assert!(job.sections.len() > 5);
    }
}
