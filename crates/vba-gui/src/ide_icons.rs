//! Shared, font-independent outline icons drawn in logical egui points.
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, StrokeKind, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Icon {
    Pointer,
    Label,
    TextBox,
    ComboBox,
    ListBox,
    CheckBox,
    OptionButton,
    ToggleButton,
    Frame,
    CommandButton,
    TabStrip,
    MultiPage,
    ScrollBar,
    SpinButton,
    Image,
    RefEdit,
    Explorer,
    Search,
    Project,
    Ai,
    Properties,
    Folder,
    Save,
    Undo,
    Redo,
    Validate,
    Build,
    Code,
    Form,
    Class,
    Reference,
    File,
    Plus,
    Problems,
    Output,
}

pub(crate) const TOOLBOX: [(Icon, &str, &str); 15] = [
    (Icon::Label, "Label", "Надпись"),
    (Icon::TextBox, "TextBox", "Текстовое поле"),
    (Icon::ComboBox, "ComboBox", "Выпадающий список"),
    (Icon::ListBox, "ListBox", "Список"),
    (Icon::CheckBox, "CheckBox", "Флажок"),
    (Icon::OptionButton, "OptionButton", "Переключатель"),
    (Icon::ToggleButton, "ToggleButton", "Кнопка-переключатель"),
    (Icon::Frame, "Frame", "Группа элементов"),
    (Icon::CommandButton, "CommandButton", "Кнопка"),
    (Icon::TabStrip, "TabStrip", "Вкладки"),
    (Icon::MultiPage, "MultiPage", "Многостраничная форма"),
    (Icon::ScrollBar, "ScrollBar", "Полоса прокрутки"),
    (Icon::SpinButton, "SpinButton", "Счётчик"),
    (Icon::Image, "Image", "Изображение"),
    (Icon::RefEdit, "RefEdit", "Выбор диапазона (Excel)"),
];

pub(crate) fn paint(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let side = rect.width().min(rect.height());
    let origin = rect.center() - Vec2::splat(side / 2.);
    let scale = side / 24.;
    let pt = |x, y| origin + egui::vec2(x * scale, y * scale);
    let stroke = Stroke::new(1.75 * scale, color);
    let path = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::line(
            points.iter().map(|&(x, y)| pt(x, y)).collect(),
            stroke,
        ));
    };
    let box_ = |x1, y1, x2, y2, radius: f32| {
        painter.rect_stroke(
            Rect::from_min_max(pt(x1, y1), pt(x2, y2)),
            radius * scale,
            stroke,
            StrokeKind::Inside,
        );
    };
    let circle = |x, y, r: f32| {
        painter.circle_stroke(pt(x, y), r * scale, stroke);
    };
    let dot = |x, y, r: f32| {
        painter.circle_filled(pt(x, y), r * scale, color);
    };
    match icon {
        Icon::Pointer => path(&[(4., 3.), (20., 10.), (13., 13.), (10., 21.), (4., 3.)]),
        Icon::Label => {
            path(&[(4., 7.), (4., 4.), (20., 4.), (20., 7.)]);
            path(&[(12., 4.), (12., 20.)]);
            path(&[(8., 20.), (16., 20.)]);
        }
        Icon::TextBox => {
            path(&[(9., 7.), (3., 7.), (3., 17.), (9., 17.)]);
            path(&[(15., 7.), (21., 7.), (21., 17.), (15., 17.)]);
            path(&[(9., 3.), (12., 3.), (12., 21.), (9., 21.)]);
            path(&[(12., 3.), (15., 3.)]);
            path(&[(12., 21.), (15., 21.)]);
        }
        Icon::ComboBox => {
            box_(3., 5., 21., 19., 2.);
            path(&[(15., 5.), (15., 19.)]);
            path(&[(16.5, 11.), (18., 13.), (19.5, 11.)]);
            path(&[(6., 12.), (11., 12.)]);
        }
        Icon::ListBox => {
            for y in [5., 12., 19.] {
                dot(4., y, 1.2);
                path(&[(8., y), (21., y)]);
            }
        }
        Icon::CheckBox => {
            box_(3., 3., 21., 21., 3.);
            path(&[(7., 12.), (11., 16.), (17., 8.)]);
        }
        Icon::OptionButton => {
            circle(12., 12., 9.);
            dot(12., 12., 5.);
        }
        Icon::ToggleButton => {
            box_(2., 6., 22., 18., 6.);
            circle(8., 12., 3.);
        }
        Icon::Frame => {
            for (a, b) in [(3., 7.), (10., 14.), (17., 21.)] {
                path(&[(a, 3.), (b, 3.)]);
                path(&[(a, 21.), (b, 21.)]);
                path(&[(3., a), (3., b)]);
                path(&[(21., a), (21., b)]);
            }
        }
        Icon::CommandButton => box_(2., 6., 22., 18., 4.),
        Icon::TabStrip => {
            box_(2., 5., 22., 20., 2.);
            path(&[(2., 10.), (22., 10.)]);
            path(&[(10., 5.), (10., 10.)]);
            path(&[(16., 5.), (16., 10.)]);
        }
        Icon::MultiPage => {
            path(&[(2., 8.), (6., 4.), (18., 4.), (22., 8.), (2., 8.)]);
            path(&[(3., 13.), (21., 13.)]);
            path(&[(5., 18.), (19., 18.)]);
        }
        Icon::ScrollBar => {
            path(&[(7., 20.), (7., 4.), (3., 8.)]);
            path(&[(7., 4.), (11., 8.)]);
            path(&[(17., 4.), (17., 20.), (13., 16.)]);
            path(&[(17., 20.), (21., 16.)]);
        }
        Icon::SpinButton => {
            path(&[(6., 9.), (12., 3.), (18., 9.)]);
            path(&[(6., 15.), (12., 21.), (18., 15.)]);
        }
        Icon::Image => {
            box_(3., 3., 21., 21., 2.);
            circle(15., 8., 2.);
            path(&[(3., 17.), (9., 11.), (16., 19.), (19., 15.), (21., 17.)]);
        }
        Icon::RefEdit => {
            path(&[
                (13., 21.),
                (4., 21.),
                (3., 20.),
                (3., 4.),
                (4., 3.),
                (20., 3.),
                (21., 4.),
                (21., 13.),
            ]);
            path(&[(18., 15.), (18., 23.)]);
            path(&[(14., 19.), (22., 19.)]);
        }
        Icon::Explorer => {
            box_(3., 8., 16., 22., 2.);
            path(&[(8., 5.), (8., 3.), (21., 3.), (21., 17.), (19., 17.)]);
        }
        Icon::Search => {
            circle(10., 10., 6.5);
            path(&[(15., 15.), (21., 21.)]);
        }
        Icon::Project => {
            box_(3., 3., 9., 9., 2.);
            box_(15., 15., 21., 21., 2.);
            path(&[(6., 9.), (6., 17.), (8., 18.), (15., 18.)]);
            circle(18., 6., 3.);
            path(&[(18., 9.), (18., 15.)]);
        }
        Icon::Ai => {
            path(&[
                (12., 3.),
                (15., 9.),
                (21., 12.),
                (15., 15.),
                (12., 21.),
                (9., 15.),
                (3., 12.),
                (9., 9.),
                (12., 3.),
            ]);
            path(&[(20., 2.), (20., 6.)]);
            path(&[(18., 4.), (22., 4.)]);
        }
        Icon::Properties => {
            for (x, y) in [(8., 5.), (16., 12.), (10., 19.)] {
                path(&[(3., y), (x - 2.5, y)]);
                circle(x, y, 2.5);
                path(&[(x + 2.5, y), (21., y)]);
            }
        }
        Icon::Folder => {
            path(&[
                (3., 19.),
                (3., 5.),
                (10., 5.),
                (12., 8.),
                (21., 8.),
                (21., 19.),
                (3., 19.),
            ]);
            path(&[(3., 19.), (6., 11.), (23., 11.), (21., 19.)]);
        }
        Icon::Save => {
            path(&[
                (3., 3.),
                (17., 3.),
                (21., 7.),
                (21., 21.),
                (3., 21.),
                (3., 3.),
            ]);
            box_(7., 3., 16., 10., 0.);
            box_(7., 14., 17., 21., 1.);
        }
        Icon::Undo => {
            path(&[(9., 5.), (3., 11.), (9., 17.)]);
            path(&[(3., 11.), (15., 11.), (19., 13.), (21., 17.)]);
        }
        Icon::Redo => {
            path(&[(15., 5.), (21., 11.), (15., 17.)]);
            path(&[(21., 11.), (9., 11.), (5., 13.), (3., 17.)]);
        }
        Icon::Validate => {
            circle(12., 12., 9.);
            path(&[(7., 12.), (11., 16.), (17., 8.)]);
        }
        Icon::Build => {
            path(&[
                (5., 3.),
                (10., 3.),
                (20., 11.),
                (16., 15.),
                (12., 11.),
                (5., 21.),
                (2., 18.),
                (10., 8.),
                (5., 3.),
            ]);
        }
        Icon::Code => {
            path(&[(8., 6.), (3., 12.), (8., 18.)]);
            path(&[(16., 6.), (21., 12.), (16., 18.)]);
            path(&[(14., 4.), (10., 20.)]);
        }
        Icon::Form => {
            box_(3., 4., 21., 20., 3.);
            path(&[(3., 9.), (21., 9.)]);
        }
        Icon::Class => {
            path(&[
                (12., 2.),
                (21., 7.),
                (21., 17.),
                (12., 22.),
                (3., 17.),
                (3., 7.),
                (12., 2.),
            ]);
            path(&[(3., 7.), (12., 12.), (21., 7.)]);
            path(&[(12., 12.), (12., 22.)]);
        }
        Icon::Reference => {
            path(&[(4., 4.), (4., 20.)]);
            path(&[(9., 4.), (9., 20.)]);
            path(&[(14., 4.), (20., 20.)]);
        }
        Icon::File => {
            path(&[
                (5., 2.),
                (14., 2.),
                (20., 8.),
                (20., 22.),
                (5., 22.),
                (5., 2.),
            ]);
            path(&[(14., 2.), (14., 8.), (20., 8.)]);
        }
        Icon::Plus => {
            path(&[(12., 4.), (12., 20.)]);
            path(&[(4., 12.), (20., 12.)]);
        }
        Icon::Problems => {
            path(&[(12., 3.), (22., 21.), (2., 21.), (12., 3.)]);
            path(&[(12., 9.), (12., 14.)]);
            dot(12., 17.5, 1.);
        }
        Icon::Output => {
            box_(2., 4., 22., 20., 2.);
            path(&[(5., 8.), (9., 12.), (5., 16.)]);
            path(&[(12., 16.), (18., 16.)]);
        }
    }
}

/// A real egui button supplies hover, keyboard focus, disabled state and click handling.
/// Text buttons use an icon alongside their label; compact buttons have a hover label.
pub(crate) fn button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    active: bool,
    tint: Option<Color32>,
) -> egui::Response {
    let compact = label.is_empty();
    let font = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, ui.visuals().text_color());
    let width = if compact {
        32.
    } else {
        (28. + galley.size().x + 8.).min(ui.available_width().max(32.))
    };
    let height = 28_f32.max(galley.size().y + 6.);
    // Use a standard button for interaction, then paint its contents without glyph dependencies.
    let response = ui.add_sized(
        [width, height],
        egui::Button::new("")
            .selected(active)
            .frame(compact || active),
    );
    let visual = ui.style().interact(&response);
    let color = if ui.is_enabled() {
        tint.unwrap_or(visual.fg_stroke.color)
    } else {
        visual.fg_stroke.color
    };
    let icon_rect = Rect::from_center_size(
        if compact {
            response.rect.center()
        } else {
            Pos2::new(response.rect.left() + 14., response.rect.center().y)
        },
        Vec2::splat(18.),
    );
    paint(ui.painter(), icon_rect, icon, color);
    if !compact {
        ui.painter()
            .with_clip_rect(response.rect.intersect(ui.clip_rect()))
            .text(
                Pos2::new(response.rect.left() + 27., response.rect.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                egui::TextStyle::Button.resolve(ui.style()),
                visual.fg_stroke.color,
            );
    }
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            ui.is_enabled(),
            if compact {
                format!("{icon:?}")
            } else {
                label.to_owned()
            },
        )
    });
    response
}

pub(crate) fn label(ui: &mut egui::Ui, icon: Icon, label: &str, tint: Color32) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.), egui::Sense::hover());
        paint(ui.painter(), rect, icon, tint);
        ui.label(label);
    });
}

pub(crate) fn component(kind: &vba_core::Kind, dark: bool) -> (Icon, Color32) {
    match kind {
        vba_core::Kind::Standard => (
            Icon::Code,
            if dark {
                Color32::from_rgb(125, 177, 245)
            } else {
                Color32::from_rgb(27, 95, 170)
            },
        ),
        vba_core::Kind::Class => (
            Icon::Class,
            if dark {
                Color32::from_rgb(235, 192, 112)
            } else {
                Color32::from_rgb(150, 92, 20)
            },
        ),
        vba_core::Kind::Form => (
            Icon::Form,
            if dark {
                Color32::from_rgb(203, 158, 240)
            } else {
                Color32::from_rgb(125, 63, 170)
            },
        ),
        _ => (
            Icon::File,
            if dark {
                Color32::LIGHT_GRAY
            } else {
                Color32::DARK_GRAY
            },
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn icons_render_in_both_themes() {
        let ctx = egui::Context::default();
        for visuals in [egui::Visuals::light(), egui::Visuals::dark()] {
            ctx.set_visuals(visuals);
            let frame = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for &(icon, name, _) in &TOOLBOX {
                            let _ = button(ui, icon, name, false, None);
                        }
                        ui.add_enabled_ui(false, |ui| {
                            let _ = button(ui, Icon::Pointer, "", true, None);
                        });
                    });
                });
            });
            assert!(!frame.shapes.is_empty());
        }
    }

    #[test]
    fn toolbox_has_unique_names_and_all_editable_types() {
        let names: std::collections::BTreeSet<_> =
            TOOLBOX.iter().map(|(_, name, _)| *name).collect();
        assert_eq!(names.len(), TOOLBOX.len());
        for control in vba_core::form_preview::ToolboxControl::ALL {
            assert!(names.contains(control.name()));
        }
        assert_eq!(TOOLBOX.len(), 15);
    }
}
