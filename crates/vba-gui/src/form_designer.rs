//! Focus form geometry editor; never creates a native ActiveX control.
use crate::{
    ide_icons::{self, Icon},
    operations::Language,
};
use eframe::egui::{self, Color32, RichText};
use std::{
    collections::{BTreeSet, VecDeque},
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
};
use vba_core::{
    form_preview::{
        ControlClipboard, FormPreview, GeometryEdit, StructureEdit, StyleProperties, TextProperty,
        ToolboxControl, editable, valid_geometry,
    },
    vbeform::{ContainerPreview, ContainerTarget, LayoutSession, NestedEdit},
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

// Store only geometry, not control captions, values or source data.
type Snapshot = Vec<GeometryEdit>;
fn snapshot(model: &FormPreview) -> Snapshot {
    model
        .controls
        .iter()
        .enumerate()
        .filter_map(|(index, c)| {
            editable(c).then_some(GeometryEdit {
                index,
                position: c.position?,
                size: c.size?,
            })
        })
        .collect()
}
fn restore(model: &mut FormPreview, geometry: &Snapshot) {
    for edit in geometry {
        if let Some(c) = model.controls.get_mut(edit.index).filter(|c| editable(c)) {
            c.position = Some(edit.position);
            c.size = Some(edit.size);
        }
    }
}
#[derive(Default)]
struct History {
    undo: VecDeque<Snapshot>,
    redo: VecDeque<Snapshot>,
}
impl History {
    fn record(&mut self, before: Snapshot) {
        if self.undo.len() == 100 {
            self.undo.pop_front();
        }
        self.undo.push_back(before);
        self.redo.clear();
    }
    fn undo(&mut self, model: &mut FormPreview) -> bool {
        if let Some(before) = self.undo.pop_back() {
            self.redo.push_back(snapshot(model));
            restore(model, &before);
            true
        } else {
            false
        }
    }
    fn redo(&mut self, model: &mut FormPreview) -> bool {
        if let Some(after) = self.redo.pop_back() {
            self.undo.push_back(snapshot(model));
            restore(model, &after);
            true
        } else {
            false
        }
    }
}
#[derive(Clone, Copy)]
enum Align {
    Left,
    Right,
    Top,
    Bottom,
    CenterX,
    CenterY,
    Width,
    Height,
}
fn align(
    model: &mut FormPreview,
    anchor: usize,
    group: &BTreeSet<usize>,
    op: Align,
) -> Result<bool, &'static str> {
    let a = model
        .controls
        .get(anchor)
        .filter(|c| editable(c))
        .ok_or("Anchor is not editable")?;
    let ap = a.position.ok_or("Missing anchor position")?;
    let az = a.size.ok_or("Missing anchor size")?;
    let mut changes = Vec::new();
    for &index in group {
        if index == anchor {
            continue;
        }
        let c = model
            .controls
            .get(index)
            .filter(|c| editable(c))
            .ok_or("Group contains read-only control")?;
        let mut p = c.position.ok_or("Missing position")?;
        let mut z = c.size.ok_or("Missing size")?;
        // Wide arithmetic avoids overflow for arbitrary input coordinates.
        let right = |axis: usize| i64::from(ap[axis]) + i64::from(az[axis]) - i64::from(z[axis]);
        let center =
            |axis: usize| i64::from(ap[axis]) + (i64::from(az[axis]) - i64::from(z[axis])) / 2;
        let checked = |n: i64| i32::try_from(n).map_err(|_| "Alignment exceeds coordinate range");
        match op {
            Align::Left => p[0] = ap[0],
            Align::Right => p[0] = checked(right(0))?,
            Align::Top => p[1] = ap[1],
            Align::Bottom => p[1] = checked(right(1))?,
            Align::CenterX => p[0] = checked(center(0))?,
            Align::CenterY => p[1] = checked(center(1))?,
            Align::Width => z[0] = az[0],
            Align::Height => z[1] = az[1],
        }
        if !valid_geometry(p, z) {
            return Err("Alignment exceeds geometry limits");
        }
        if c.position != Some(p) || c.size != Some(z) {
            changes.push(GeometryEdit {
                index,
                position: p,
                size: z,
            });
        }
    }
    let changed = !changes.is_empty();
    restore(model, &changes);
    Ok(changed)
}
fn grid_step(pt: u32) -> i32 {
    (f64::from(pt.clamp(2, 24)) * 2540. / 72.).round() as i32
}
fn snap(value: f64, step: i32) -> i32 {
    ((value / f64::from(step)).round() * f64::from(step)).round() as i32
}
struct DragGesture {
    index: usize,
    origin: [i32; 2],
    delta: [f64; 2],
    recorded: bool,
    resize: bool,
}
impl DragGesture {
    fn new(index: usize, origin: [i32; 2]) -> Self {
        Self {
            index,
            origin,
            delta: [0.; 2],
            recorded: false,
            resize: false,
        }
    }
    fn resizing(index: usize, size: [i32; 2]) -> Self {
        Self {
            resize: true,
            ..Self::new(index, size)
        }
    }
    fn advance(&mut self, delta: [f64; 2], grid: Option<i32>) -> [i32; 2] {
        for (sum, d) in self.delta.iter_mut().zip(delta) {
            *sum += d;
        }
        std::array::from_fn(|i| {
            let n = f64::from(self.origin[i]) + self.delta[i];
            let value = if let Some(step) = grid {
                snap(n, step)
            } else {
                n.round() as i32
            };
            if self.resize {
                value.clamp(1, 1_000_000)
            } else {
                value
            }
        })
    }

    fn geometry(
        &mut self,
        delta: egui::Vec2,
        grid: Option<i32>,
        position: [i32; 2],
        size: [i32; 2],
    ) -> Option<([i32; 2], [i32; 2])> {
        let next = self.advance([f64::from(delta.x), f64::from(delta.y)], grid);
        let (position, size) = if self.resize {
            (position, next)
        } else {
            (next, size)
        };
        valid_geometry(position, size).then_some((position, size))
    }
}

fn resize_handle(bounds: egui::Rect, clip: egui::Rect) -> Option<egui::Rect> {
    if !bounds.is_positive() || !clip.contains(bounds.max) {
        return None;
    }
    let extent = 7_f32.min(bounds.width()).min(bounds.height());
    let handle = egui::Rect::from_min_max(bounds.max - egui::vec2(extent, extent), bounds.max);
    let handle = handle.intersect(clip);
    handle.is_positive().then_some(handle)
}

fn paint_resize_handle(painter: &egui::Painter, handle: egui::Rect) {
    painter.rect_filled(handle, 1., Color32::from_rgb(25, 92, 198));
}

fn canvas_height(viewport_height: f32) -> f32 {
    (viewport_height * 0.55).clamp(230., 720.)
}

fn fit_zoom(client_twips: [i32; 2], screen: egui::Vec2, available_width: f32) -> f32 {
    let width = (client_twips[0] as f32 / 15.).max(1.);
    let height = (client_twips[1] as f32 / 15.).max(1.);
    ((available_width - 24.) / width)
        .min((canvas_height(screen.y) - 48.) / height)
        .clamp(0.25, 2.)
}

fn rgb_color(raw: u32) -> Option<Color32> {
    (raw <= 0xffffff).then(|| Color32::from_rgb(raw as u8, (raw >> 8) as u8, (raw >> 16) as u8))
}
fn color_property(
    ui: &mut egui::Ui,
    name: &str,
    value: &mut Option<u32>,
    default_rgb: u32,
    lang: Language,
) {
    let t = |en, ru| lang.text(en, ru);
    ui.horizontal_wrapped(|ui| {
        ui.label(name);
        if let Some(raw) = *value {
            if let Some(color) = rgb_color(raw) {
                let mut rgb = [color.r(), color.g(), color.b()];
                if ui.color_edit_button_srgb(&mut rgb).changed() {
                    *value = Some(
                        u32::from(rgb[0]) | (u32::from(rgb[1]) << 8) | (u32::from(rgb[2]) << 16),
                    );
                }
            } else {
                ui.label(format!("OLE 0x{raw:08X}"));
                if ui.button(t("RGB", "RGB")).clicked() {
                    *value = Some(default_rgb);
                }
            }
            if ui.button(t("Default", "По умолчанию")).clicked() {
                *value = None;
            }
        } else {
            ui.label(t("Host default", "По умолчанию хоста"));
            if ui.button("RGB").clicked() {
                *value = Some(default_rgb);
            }
        }
    });
}

enum WorkAction {
    Apply,
    Save,
    Commit,
    Structure(StructureEdit),
    TabOrder(Vec<usize>),
    Nested(ContainerTarget, Vec<NestedEdit>),
}
struct Staged {
    session: Arc<LayoutSession>,
    selected: Option<String>,
    saved: bool,
    committed: bool,
}
fn text_changed(session: &LayoutSession, draft: &Option<(usize, String)>) -> bool {
    draft.as_ref().is_some_and(|(i, value)| {
        session
            .preview()
            .controls
            .get(*i)
            .and_then(|c| match session.text_property(*i)? {
                TextProperty::Caption => Some(c.caption.as_deref().unwrap_or("")),
                TextProperty::Value => Some(c.value.as_deref().unwrap_or("")),
            })
            .is_some_and(|old| old != value)
    })
}
fn style_changed(session: &LayoutSession, draft: &Option<(usize, StyleProperties)>) -> bool {
    draft
        .as_ref()
        .is_some_and(|(i, value)| session.style(*i).is_some_and(|old| old != value))
}
fn next_control(
    m: &FormPreview,
    session: Option<&LayoutSession>,
    kind: ToolboxControl,
    position: [i32; 2],
) -> Option<StructureEdit> {
    let name = (1..=2049)
        .map(|i| format!("{}{}", kind.name(), i))
        .find(|name| {
            !m.controls.iter().any(|c| c.name.eq_ignore_ascii_case(name))
                && !session.is_some_and(|s| s.contains_control_name(name))
        })?;
    Some(StructureEdit::Add {
        kind,
        name,
        position,
        size: match kind {
            ToolboxControl::ListBox => [2600, 1800],
            ToolboxControl::ComboBox => [2400, 500],
            ToolboxControl::CheckBox | ToolboxControl::OptionButton => [2200, 500],
            ToolboxControl::Image | ToolboxControl::TabStrip => [3200, 1800],
            ToolboxControl::Frame | ToolboxControl::MultiPage => [3200, 2400],
            ToolboxControl::ScrollBar => [500, 2200],
            ToolboxControl::SpinButton => [500, 1000],
            _ => [1600, 500],
        },
    })
}

fn tab_order_panel<'a>(
    ui: &mut egui::Ui,
    lang: Language,
    order: &[usize],
    name: impl Fn(usize) -> &'a str,
    allow: bool,
) -> Option<Vec<usize>> {
    let mut next = None;
    if order.is_empty() {
        return None;
    }
    egui::CollapsingHeader::new(lang.text("Tab order", "Порядок TabIndex")).show(ui, |ui| {
        ui.label(lang.text(
            "Stored order; TabStop is unchanged.",
            "Порядок элементов; TabStop не меняется.",
        ));
        egui::ScrollArea::vertical()
            .max_height(180.)
            .show(ui, |ui| {
                for (rank, &index) in order.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("{rank}. {}", name(index)));
                        for (enabled, button, target) in [
                            (rank > 0, "↑", rank.saturating_sub(1)),
                            (rank + 1 < order.len(), "↓", rank + 1),
                        ] {
                            if ui
                                .add_enabled(allow && enabled, egui::Button::new(button))
                                .clicked()
                            {
                                let mut updated = order.to_vec();
                                updated.swap(rank, target);
                                next = Some(updated);
                            }
                        }
                    });
                }
            });
    });
    next
}

fn duplicate_control(
    session: &LayoutSession,
    index: usize,
    control: &vba_core::form_preview::Control,
) -> Option<StructureEdit> {
    if !editable(control) {
        return None;
    }
    let kind = ToolboxControl::ALL
        .into_iter()
        .find(|k| k.name() == control.kind())?;
    let pos = control.position?;
    let size = control.size?;
    let position = pos.map(|n| n.saturating_add(200).min(1_000_000));
    if !valid_geometry(position, size) {
        return None;
    }
    let StructureEdit::Add { name, .. } =
        next_control(session.preview(), Some(session), kind, position)?
    else {
        return None;
    };
    Some(StructureEdit::Duplicate {
        index,
        name,
        position,
    })
}

/// Application-local clipboard: shared by designers, never sent to the OS or saved.
fn clipboard_id() -> egui::Id {
    egui::Id::new("form_control_clipboard")
}

fn copy_to_clipboard(
    ctx: &egui::Context,
    session: &LayoutSession,
    target: Option<ContainerTarget>,
    index: usize,
) -> Result<(), String> {
    let id = clipboard_id();
    match session.copy_control(target, index) {
        Ok(value) => {
            ctx.data_mut(|d| {
                d.insert_temp(id, Arc::new(value));
                d.remove::<String>(id.with("error"));
            });
            Ok(())
        }
        Err(error) => {
            let error = error.to_string();
            ctx.data_mut(|d| d.insert_temp(id.with("error"), error.clone()));
            Err(error)
        }
    }
}

fn paste_position(value: &ControlClipboard) -> Option<[i32; 2]> {
    let position = value
        .position()
        .map(|n| n.saturating_add(200).min(1_000_000));
    valid_geometry(position, value.size()).then_some(position)
}

fn paste_control(session: &LayoutSession, value: &ControlClipboard) -> Option<StructureEdit> {
    let position = paste_position(value)?;
    let StructureEdit::Add { name, .. } =
        next_control(session.preview(), Some(session), value.kind(), position)?
    else {
        return None;
    };
    Some(StructureEdit::Paste {
        clipboard: value.clone(),
        name,
        position,
    })
}

fn clipboard_panel(
    ui: &mut egui::Ui,
    lang: Language,
    session: &LayoutSession,
    target: Option<ContainerTarget>,
    selected: Option<usize>,
    allow: bool,
) -> Option<StructureEdit> {
    let t = |en, ru| lang.text(en, ru);
    let id = clipboard_id();
    let mut action = None;
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(
                allow && selected.is_some(),
                egui::Button::new(t("Copy control", "Копировать элемент")),
            )
            .clicked()
            && let Some(index) = selected
        {
            let _ = copy_to_clipboard(ui.ctx(), session, target, index);
        }
        if let Some(value) = ui.ctx().data(|d| d.get_temp::<Arc<ControlClipboard>>(id)) {
            if ui
                .add_enabled(
                    allow && paste_position(&value).is_some(),
                    egui::Button::new(t("Paste control", "Вставить элемент")),
                )
                .clicked()
            {
                action = paste_control(session, &value);
            }
            ui.label(value.kind().name());
            if ui.small_button(t("Clear", "Очистить")).clicked() {
                ui.ctx().data_mut(|d| {
                    d.remove::<Arc<ControlClipboard>>(id);
                    d.remove::<String>(id.with("error"));
                });
            }
        } else {
            ui.label(t("Clipboard empty", "Буфер пуст"));
        }
    });
    if let Some(error) = ui.ctx().data(|d| d.get_temp::<String>(id.with("error"))) {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
    action
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CanvasCommand {
    Copy,
    Paste,
    Duplicate,
}

/// Consume only designer-specific commands, once per frame. Native copy/paste
/// events can accompany key events; the canvas uses its internal clipboard only.
fn consume_canvas_command(events: &mut Vec<egui::Event>) -> Option<CanvasCommand> {
    let mut command = None;
    events.retain(|event| {
        let next = match event {
            egui::Event::Copy => Some(CanvasCommand::Copy),
            egui::Event::Paste(_) => Some(CanvasCommand::Paste),
            egui::Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers,
                ..
            } if (modifiers.command || modifiers.ctrl) && !modifiers.shift && !modifiers.alt => {
                let key = match key {
                    egui::Key::C => Some(CanvasCommand::Copy),
                    egui::Key::V => Some(CanvasCommand::Paste),
                    egui::Key::D => Some(CanvasCommand::Duplicate),
                    _ => None,
                };
                if *repeat && key.is_some() {
                    return false;
                }
                key
            }
            _ => None,
        };
        if let Some(next) = next {
            command.get_or_insert(next);
            false
        } else {
            true
        }
    });
    command
}

fn canvas_commands(
    ui: &mut egui::Ui,
    lang: Language,
    response: &egui::Response,
    session: &LayoutSession,
    target: Option<ContainerTarget>,
    selected: Option<usize>,
    allow: bool,
) -> Result<Option<WorkAction>, String> {
    let t = |en, ru| lang.text(en, ru);
    let control = selected.and_then(|index| match target {
        Some(target) => session
            .nested_surface(target)?
            .children
            .get(index)
            .map(|child| &child.control),
        None => session.preview().controls.get(index),
    });
    let selected = selected.filter(|_| control.is_some_and(editable));
    let clipboard = ui
        .ctx()
        .data(|d| d.get_temp::<Arc<ControlClipboard>>(clipboard_id()));
    let mut command = if response.has_focus() && allow {
        ui.input_mut(|input| consume_canvas_command(&mut input.events))
    } else {
        None
    };
    if allow {
        response.context_menu(|ui| {
            for (enabled, action, label) in [
                (
                    selected.is_some(),
                    CanvasCommand::Copy,
                    t("Copy control  Ctrl+C", "Копировать  Ctrl+C"),
                ),
                (
                    clipboard.as_deref().and_then(paste_position).is_some(),
                    CanvasCommand::Paste,
                    t("Paste control  Ctrl+V", "Вставить  Ctrl+V"),
                ),
                (
                    selected.is_some(),
                    CanvasCommand::Duplicate,
                    t("Duplicate  Ctrl+D", "Дублировать  Ctrl+D"),
                ),
            ] {
                if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                    command = Some(action);
                    ui.close_menu();
                }
            }
        });
    }
    let edit = match command {
        Some(CanvasCommand::Copy) => {
            if let Some(index) = selected {
                copy_to_clipboard(ui.ctx(), session, target, index)?;
            }
            None
        }
        Some(CanvasCommand::Paste) => clipboard
            .as_deref()
            .and_then(|value| paste_control(session, value)),
        Some(CanvasCommand::Duplicate) => selected
            .zip(control)
            .and_then(|(index, control)| duplicate_control(session, index, control)),
        None => None,
    };
    Ok(edit.map(|edit| match target {
        Some(target) => WorkAction::Nested(target, vec![NestedEdit::Structure(edit)]),
        None => WorkAction::Structure(edit),
    }))
}

const PAGE_HEADER: f32 = 18.;

fn page_tabs(painter: &egui::Painter, rect: egui::Rect, labels: &[String]) -> Vec<egui::Rect> {
    let font = egui::FontId::proportional(11.);
    let mut x = rect.left();
    let mut tabs = Vec::new();
    for label in labels {
        let width = painter
            .layout_no_wrap(label.clone(), font.clone(), Color32::DARK_GRAY)
            .size()
            .x
            + 12.;
        tabs.push(egui::Rect::from_min_size(
            egui::pos2(x, rect.top()),
            egui::vec2(width, PAGE_HEADER),
        ));
        x += width;
        if x >= rect.right() {
            break;
        }
    }
    tabs
}

fn displayed_children(
    data: &ContainerPreview,
    page: usize,
) -> &[vba_core::vbeform::ContainerChild] {
    if data.page_labels.is_empty() {
        &data.children
    } else {
        data.children
            .get(page)
            .and_then(|c| c.container.as_ref())
            .map_or(&[], |page| page.children.as_slice())
    }
}

fn child_bounds(
    child: &vba_core::vbeform::ContainerChild,
    rect: egui::Rect,
    factor: f32,
    has_tabs: bool,
    draft: Option<&NestedDraft>,
) -> Option<(egui::Rect, egui::Rect)> {
    let pos = child.control.position?;
    let size = child
        .control
        .size
        .or_else(|| child.container.as_ref().map(|c| c.size))?;
    let [x, y, w, h] = draft.map_or([pos[0], pos[1], size[0], size[1]], |d| d.geometry);
    let offset = if has_tabs { PAGE_HEADER } else { 0. };
    let surface = egui::Rect::from_min_max(rect.min + egui::vec2(0., offset), rect.max);
    let bounds = egui::Rect::from_min_size(
        surface.min + egui::vec2(x as f32, y as f32) * factor,
        egui::vec2(w as f32, h as f32) * factor,
    );
    Some((bounds, surface))
}

fn child_rect(
    child: &vba_core::vbeform::ContainerChild,
    rect: egui::Rect,
    factor: f32,
    has_tabs: bool,
    draft: Option<&NestedDraft>,
) -> Option<egui::Rect> {
    let (bounds, surface) = child_bounds(child, rect, factor, has_tabs, draft)?;
    let clipped = bounds.intersect(surface);
    clipped.is_positive().then_some(clipped)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ContainerHit {
    Page(usize),
    Child(usize),
    Resize(usize),
    Background,
}

fn container_hit(
    painter: &egui::Painter,
    rect: egui::Rect,
    data: &ContainerPreview,
    factor: f32,
    state: &NestedPanel,
    point: egui::Pos2,
) -> ContainerHit {
    if !rect.contains(point) {
        return ContainerHit::Background;
    }
    for (i, tab) in page_tabs(painter, rect, &data.page_labels)
        .iter()
        .enumerate()
    {
        if tab.contains(point) {
            return ContainerHit::Page(i);
        }
    }
    if let Some(index) = state.selected
        && let Some(child) = displayed_children(data, state.page).get(index)
        && editable(&child.control)
        && let Some((bounds, surface)) = child_bounds(
            child,
            rect,
            factor,
            !data.page_labels.is_empty(),
            state.draft.as_ref().filter(|d| d.index == index),
        )
        && resize_handle(bounds, surface).is_some_and(|handle| handle.contains(point))
    {
        return ContainerHit::Resize(index);
    }
    for (i, child) in displayed_children(data, state.page)
        .iter()
        .enumerate()
        .rev()
    {
        if child_rect(
            child,
            rect,
            factor,
            !data.page_labels.is_empty(),
            state.draft.as_ref().filter(|d| d.index == i),
        )
        .is_some_and(|r| r.contains(point))
        {
            return ContainerHit::Child(i);
        }
    }
    ContainerHit::Background
}

fn paint_container(
    painter: &egui::Painter,
    rect: egui::Rect,
    data: &ContainerPreview,
    factor: f32,
    depth: usize,
    state: Option<&NestedPanel>,
    can_resize: bool,
) {
    if depth >= 8 || !rect.is_positive() {
        return;
    }
    let p = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    p.rect_filled(rect, 2., Color32::from_rgb(225, 228, 233));
    p.rect_stroke(
        rect,
        2.,
        egui::Stroke::new(1_f32, Color32::GRAY),
        egui::StrokeKind::Inside,
    );
    let font = egui::FontId::proportional(11.);
    let active_page = state.map_or(0, |s| s.page);
    if data.page_labels.is_empty() {
        if let Some(caption) = &data.caption {
            p.text(
                rect.left_top() + egui::vec2(4., 1.),
                egui::Align2::LEFT_TOP,
                caption,
                font.clone(),
                Color32::DARK_GRAY,
            );
        }
    } else {
        for (i, tab) in page_tabs(&p, rect, &data.page_labels)
            .into_iter()
            .enumerate()
        {
            let label = &data.page_labels[i];
            p.rect_filled(
                tab,
                2.,
                if i == active_page {
                    Color32::WHITE
                } else {
                    Color32::LIGHT_GRAY
                },
            );
            p.rect_stroke(
                tab,
                2.,
                egui::Stroke::new(1_f32, Color32::GRAY),
                egui::StrokeKind::Inside,
            );
            p.text(
                tab.center(),
                egui::Align2::CENTER_CENTER,
                label,
                font.clone(),
                Color32::DARK_GRAY,
            );
        }
    }
    for (index, child) in displayed_children(data, active_page).iter().enumerate() {
        let draft = state
            .and_then(|s| s.draft.as_ref())
            .filter(|d| d.index == index);
        let Some(cr) = child_rect(child, rect, factor, !data.page_labels.is_empty(), draft) else {
            continue;
        };
        if let Some(container) = &child.container {
            paint_container(&p, cr, container, factor, depth + 1, None, false);
        } else {
            let q = p.with_clip_rect(cr.intersect(p.clip_rect()));
            let style = draft
                .and_then(|d| d.style.as_ref())
                .or(child.style.as_ref());
            let fg = style
                .and_then(|s| s.fore_color)
                .and_then(rgb_color)
                .unwrap_or(Color32::DARK_GRAY);
            let back = style.and_then(|s| s.back_color).and_then(rgb_color);
            let child_font = style.and_then(|s| s.font.as_ref()).map_or_else(
                || font.clone(),
                |f| {
                    egui::FontId::proportional(
                        (f.height_twips as f32 * 2540. / 1440. * factor).clamp(7., 72.),
                    )
                },
            );
            let label = draft
                .filter(|_| child.text_property.is_some())
                .map(|d| d.text.as_str())
                .or(child.control.caption.as_deref())
                .or(child.control.value.as_deref())
                .unwrap_or("");
            if child.control.kind() != "Label" || back.is_some() {
                q.rect_filled(cr, 2., back.unwrap_or(Color32::WHITE));
                if child.control.kind() != "Label" {
                    q.rect_stroke(
                        cr,
                        2.,
                        egui::Stroke::new(1_f32, Color32::GRAY),
                        egui::StrokeKind::Inside,
                    );
                }
            }
            if let Some(labels) = &child.tab_labels {
                let mut x = cr.left();
                for label in labels {
                    let width = q
                        .layout_no_wrap(label.clone(), child_font.clone(), fg)
                        .size()
                        .x
                        + 12.;
                    let tab =
                        egui::Rect::from_min_size(egui::pos2(x, cr.top()), egui::vec2(width, 18.));
                    q.rect_filled(tab, 2., Color32::LIGHT_GRAY);
                    q.rect_stroke(
                        tab,
                        2.,
                        egui::Stroke::new(1_f32, Color32::GRAY),
                        egui::StrokeKind::Inside,
                    );
                    q.text(
                        tab.center(),
                        egui::Align2::CENTER_CENTER,
                        label,
                        child_font.clone(),
                        fg,
                    );
                    x += width;
                    if x >= cr.right() {
                        break;
                    }
                }
            } else {
                q.text(
                    cr.left_center() + egui::vec2(3., 0.),
                    egui::Align2::LEFT_CENTER,
                    label,
                    child_font,
                    fg,
                );
            }
        }
        if state.is_some_and(|s| s.selected == Some(index)) {
            p.rect_stroke(
                cr,
                2.,
                egui::Stroke::new(2_f32, Color32::from_rgb(25, 92, 198)),
                egui::StrokeKind::Inside,
            );
        }
    }
    if can_resize
        && let Some(state) = state
        && let Some(index) = state.selected
        && let Some(child) = displayed_children(data, active_page).get(index)
        && editable(&child.control)
        && let Some((bounds, surface)) = child_bounds(
            child,
            rect,
            factor,
            !data.page_labels.is_empty(),
            state.draft.as_ref().filter(|d| d.index == index),
        )
        && let Some(handle) = resize_handle(bounds, surface)
    {
        paint_resize_handle(&p, handle);
    }
}

#[derive(Default)]
struct NestedPanel {
    root_name: String,
    page: usize,
    selected: Option<usize>,
    draft: Option<NestedDraft>,
    confirm_remove: bool,
    drag: Option<DragGesture>,
}
struct NestedDraft {
    index: usize,
    geometry: [i32; 4],
    text: String,
    style: Option<StyleProperties>,
}

impl NestedPanel {
    fn bind(&mut self, name: &str) {
        if self.root_name != name {
            *self = Self {
                root_name: name.to_owned(),
                ..Default::default()
            };
        }
    }

    fn select_hit(&mut self, hit: ContainerHit, pending: bool) {
        if pending {
            return;
        }
        let (page, selected) = match hit {
            ContainerHit::Page(page) => (page, None),
            ContainerHit::Child(index) | ContainerHit::Resize(index) => (self.page, Some(index)),
            ContainerHit::Background => (self.page, None),
        };
        if self.page != page || self.selected != selected {
            self.page = page;
            self.selected = selected;
            self.draft = None;
            self.confirm_remove = false;
        }
    }

    fn start_drag(&mut self, data: &ContainerPreview, index: usize, resize: bool) {
        self.drag = None;
        let Some(child) = displayed_children(data, self.page).get(index) else {
            return;
        };
        if !editable(&child.control) {
            return;
        }
        if self.draft.as_ref().is_none_or(|d| d.index != index) {
            let (Some(pos), Some(size)) = (child.control.position, child.control.size) else {
                return;
            };
            let text = match child.text_property {
                Some(TextProperty::Caption) => child.control.caption.as_deref(),
                Some(TextProperty::Value) => child.control.value.as_deref(),
                None => None,
            };
            self.draft = Some(NestedDraft {
                index,
                geometry: [pos[0], pos[1], size[0], size[1]],
                text: text.unwrap_or("").to_owned(),
                style: child.style.clone(),
            });
        }
        if let Some(d) = &self.draft {
            self.drag = Some(if resize {
                DragGesture::resizing(index, [d.geometry[2], d.geometry[3]])
            } else {
                DragGesture::new(index, [d.geometry[0], d.geometry[1]])
            });
        }
    }

    fn advance_drag(&mut self, delta: egui::Vec2, grid: Option<i32>) -> bool {
        let (Some(gesture), Some(draft)) = (&mut self.drag, &mut self.draft) else {
            return false;
        };
        if gesture.index != draft.index {
            return false;
        }
        let [x, y, w, h] = draft.geometry;
        let Some((pos, size)) = gesture.geometry(delta, grid, [x, y], [w, h]) else {
            return false;
        };
        let next = [pos[0], pos[1], size[0], size[1]];
        let changed = draft.geometry != next;
        draft.geometry = next;
        changed
    }

    fn pending(
        &self,
        session: &LayoutSession,
        root: usize,
    ) -> Option<(ContainerTarget, Vec<NestedEdit>)> {
        if session.preview().controls.get(root)?.name != self.root_name {
            return None;
        }
        let target = ContainerTarget {
            root,
            page: (!session.container(root)?.page_labels.is_empty()).then_some(self.page),
        };
        let draft = self.draft.as_ref()?;
        let child = session.nested_surface(target)?.children.get(draft.index)?;
        let pos = child.control.position?;
        let size = child.control.size?;
        let mut edits = Vec::new();
        if draft.geometry != [pos[0], pos[1], size[0], size[1]] {
            edits.push(NestedEdit::Geometry(GeometryEdit {
                index: draft.index,
                position: [draft.geometry[0], draft.geometry[1]],
                size: [draft.geometry[2], draft.geometry[3]],
            }));
        }
        let old_text = match child.text_property {
            Some(TextProperty::Caption) => child.control.caption.as_deref(),
            Some(TextProperty::Value) => child.control.value.as_deref(),
            None => None,
        }
        .unwrap_or("");
        if let Some(property) = child.text_property.filter(|_| draft.text != old_text) {
            edits.push(NestedEdit::Text {
                index: draft.index,
                property,
                value: draft.text.clone(),
            });
        }
        if let Some(style) = draft
            .style
            .as_ref()
            .filter(|style| Some(*style) != child.style.as_ref())
        {
            edits.push(NestedEdit::Style {
                index: draft.index,
                style: style.clone(),
            });
        }
        (!edits.is_empty()).then_some((target, edits))
    }
}

fn nested_panel(
    ui: &mut egui::Ui,
    lang: Language,
    session: &LayoutSession,
    root: usize,
    state: &mut NestedPanel,
    kind: &mut ToolboxControl,
    allow: bool,
) -> Option<WorkAction> {
    let t = |en, ru| lang.text(en, ru);
    let data = session.container(root)?;
    let name = &session.preview().controls.get(root)?.name;
    state.bind(name);
    let pending = state.pending(session, root).is_some();
    ui.strong(t("Container", "Контейнер"));
    if !data.page_labels.is_empty() {
        let old_page = state.page;
        state.page = state.page.min(data.page_labels.len() - 1);
        ui.add_enabled_ui(allow && !pending, |ui| {
            egui::ComboBox::from_id_salt("nested_page")
                .selected_text(&data.page_labels[state.page])
                .show_ui(ui, |ui| {
                    for (page, label) in data.page_labels.iter().enumerate() {
                        ui.selectable_value(&mut state.page, page, label);
                    }
                });
        });
        if state.page != old_page {
            state.selected = None;
            state.draft = None;
            state.confirm_remove = false;
        }
    }
    let target = ContainerTarget {
        root,
        page: (!data.page_labels.is_empty()).then_some(state.page),
    };
    let surface = session.nested_surface(target)?;
    let can_edit = allow && session.structure_supported();
    if !session.structure_supported() {
        ui.label(t(
            "Native container is read-only",
            "Нативный контейнер только для чтения",
        ));
    }
    ui.label(format!(
        "{} × {} pt",
        (surface.size[0] as f32 * 72. / 2540.).round(),
        (surface.size[1] as f32 * 72. / 2540.).round()
    ));
    let mut action = None;
    let order = ui
        .push_id("nested_tab_order", |ui| {
            tab_order_panel(
                ui,
                lang,
                &surface.tab_order,
                |index| {
                    surface
                        .children
                        .get(index)
                        .map_or("?", |child| child.control.name.as_str())
                },
                can_edit && !pending,
            )
        })
        .inner;
    if let Some(order) = order {
        action = Some(WorkAction::Nested(
            target,
            vec![NestedEdit::TabOrder(order)],
        ));
    }

    ui.add_enabled_ui(can_edit && !pending, |ui| {
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("nested_kind")
                .selected_text(kind.name())
                .show_ui(ui, |ui| {
                    for candidate in ToolboxControl::ALL
                        .into_iter()
                        .filter(|c| !matches!(c, ToolboxControl::Frame | ToolboxControl::MultiPage))
                    {
                        ui.selectable_value(kind, candidate, candidate.name());
                    }
                });
            if ui
                .add_enabled(
                    !matches!(*kind, ToolboxControl::Frame | ToolboxControl::MultiPage),
                    egui::Button::new(t("Add", "Добавить")),
                )
                .clicked()
            {
                if let Some(edit) =
                    next_control(session.preview(), Some(session), *kind, [200, 200])
                {
                    action = Some(WorkAction::Nested(
                        target,
                        vec![NestedEdit::Structure(edit)],
                    ));
                }
            }
        });
    });
    if let Some(edit) = clipboard_panel(
        ui,
        lang,
        session,
        Some(target),
        state.selected.filter(|&index| {
            surface
                .children
                .get(index)
                .is_some_and(|child| editable(&child.control))
        }),
        can_edit && !pending && action.is_none(),
    ) {
        action = Some(WorkAction::Nested(
            target,
            vec![NestedEdit::Structure(edit)],
        ));
    }
    let old = state.selected;
    egui::ScrollArea::vertical()
        .id_salt("nested_children")
        .max_height(120.)
        .show(ui, |ui| {
            for (index, child) in surface.children.iter().enumerate() {
                if ui
                    .add_enabled_ui(allow && (!pending || state.selected == Some(index)), |ui| {
                        ui.selectable_label(
                            state.selected == Some(index),
                            format!("{} · {}", child.control.name, child.control.kind()),
                        )
                    })
                    .inner
                    .clicked()
                {
                    state.selected = Some(index);
                }
            }
        });
    if state.selected != old {
        state.draft = None;
        state.confirm_remove = false;
    }
    let Some(index) = state.selected else {
        return action;
    };
    let Some(child) = surface.children.get(index) else {
        state.selected = None;
        state.draft = None;
        return action;
    };
    let (Some(pos), Some(size)) = (child.control.position, child.control.size) else {
        return action;
    };
    let original = [pos[0], pos[1], size[0], size[1]];
    let original_text = match child.text_property {
        Some(TextProperty::Caption) => child.control.caption.as_deref(),
        Some(TextProperty::Value) => child.control.value.as_deref(),
        None => None,
    }
    .unwrap_or("");
    if state.draft.as_ref().is_none_or(|d| d.index != index) {
        state.draft = Some(NestedDraft {
            index,
            geometry: original,
            text: original_text.into(),
            style: child.style.clone(),
        });
    }
    let draft = state.draft.as_mut().unwrap();
    ui.add_enabled_ui(can_edit, |ui| {
        for (i, label) in ["Left", "Top", "Width", "Height"].into_iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(label);
                let mut pt = f64::from(draft.geometry[i]) * 72. / 2540.;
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
                    draft.geometry[i] = (pt * 2540. / 72.).round() as i32;
                }
            });
        }
        if let Some(property) = child.text_property {
            ui.label(match property {
                TextProperty::Caption => "Caption",
                TextProperty::Value => "Value",
            });
            ui.add(egui::TextEdit::singleline(&mut draft.text).char_limit(1024));
        }
        if let Some(style) = &mut draft.style {
            egui::CollapsingHeader::new(t(
                "Appearance and tab order",
                "Оформление и порядок перехода",
            ))
            .show(ui, |ui| {
                color_property(ui, "ForeColor", &mut style.fore_color, 0, lang);
                color_property(ui, "BackColor", &mut style.back_color, 0xffffff, lang);
                if let Some(width) = &mut style.list_width {
                    ui.horizontal(|ui| {
                        ui.label("ListWidth");
                        let mut pt = f64::from(*width) * 72. / 2540.;
                        if ui
                            .add(
                                egui::DragValue::new(&mut pt)
                                    .speed(1.)
                                    .max_decimals(2)
                                    .suffix(" pt")
                                    .range(0.0..=28346.0),
                            )
                            .changed()
                        {
                            *width = (pt * 2540. / 72.).round() as u32;
                        }
                    });
                }
                ui.horizontal(|ui| {
                    ui.label("TabIndex");
                    ui.add(
                        egui::DragValue::new(&mut style.tab_index)
                            .range(0..=surface.children.len().saturating_sub(1) as i16),
                    );
                });
                if let Some(f) = &mut style.font {
                    ui.label("Font");
                    ui.add(egui::TextEdit::singleline(&mut f.name).char_limit(128));
                    ui.horizontal(|ui| {
                        ui.label(t("Size", "Размер"));
                        let mut pt = f64::from(f.height_twips) / 20.;
                        if ui
                            .add(
                                egui::DragValue::new(&mut pt)
                                    .speed(0.25)
                                    .max_decimals(2)
                                    .suffix(" pt")
                                    .range(1.0..=72.0),
                            )
                            .changed()
                        {
                            f.height_twips = (pt * 20.).round() as u32;
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        for (bit, label) in [
                            (1, t("Bold", "Жирный")),
                            (2, t("Italic", "Курсив")),
                            (4, t("Underline", "Подчёркнутый")),
                            (8, t("Strikeout", "Зачёркнутый")),
                        ] {
                            let mut on = f.effects & bit != 0;
                            if ui.checkbox(&mut on, label).changed() {
                                if on {
                                    f.effects |= bit;
                                } else {
                                    f.effects &= !bit;
                                }
                            }
                        }
                    });
                }
            });
        }
        let mut edits = Vec::new();
        if draft.geometry != original {
            edits.push(NestedEdit::Geometry(GeometryEdit {
                index,
                position: [draft.geometry[0], draft.geometry[1]],
                size: [draft.geometry[2], draft.geometry[3]],
            }));
        }
        if let Some(property) = child.text_property.filter(|_| draft.text != original_text) {
            edits.push(NestedEdit::Text {
                index,
                property,
                value: draft.text.clone(),
            });
        }
        if let Some(style) = draft
            .style
            .as_ref()
            .filter(|style| Some(*style) != child.style.as_ref())
        {
            edits.push(NestedEdit::Style {
                index,
                style: style.clone(),
            });
        }
        if ui
            .add_enabled(
                !edits.is_empty()
                    && valid_geometry(
                        [draft.geometry[0], draft.geometry[1]],
                        [draft.geometry[2], draft.geometry[3]],
                    ),
                egui::Button::new(t("Apply child properties", "Применить свойства элемента")),
            )
            .clicked()
        {
            action = Some(WorkAction::Nested(target, edits));
        }
        if ui
            .button(t("Reset child draft", "Сбросить свойства элемента"))
            .clicked()
        {
            draft.geometry = original;
            draft.text = original_text.to_owned();
            draft.style = child.style.clone();
        }
        if let Some(copy) = duplicate_control(session, index, &child.control)
            && ui
                .add_enabled(
                    !pending,
                    egui::Button::new(t("Duplicate child", "Дублировать элемент")),
                )
                .clicked()
        {
            action = Some(WorkAction::Nested(
                target,
                vec![NestedEdit::Structure(copy)],
            ));
        }
        ui.checkbox(
            &mut state.confirm_remove,
            t("References reviewed", "Ссылки проверены"),
        );
        if ui
            .add_enabled(
                state.confirm_remove && !pending,
                egui::Button::new(t("Remove child", "Удалить элемент")),
            )
            .clicked()
        {
            action = Some(WorkAction::Nested(
                target,
                vec![NestedEdit::Structure(StructureEdit::Remove { index })],
            ));
        }
    });
    action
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
    save_rx: Option<Receiver<Result<Staged, String>>>,
    saved: bool,
    zoom: f32,
    grid: bool,
    snap_grid: bool,
    grid_pt: u32,
    group: BTreeSet<usize>,
    history: History,
    drag: Option<DragGesture>,
    toolbox_kind: ToolboxControl,
    confirm_remove: bool,
    text_draft: Option<(usize, String)>,
    style_draft: Option<(usize, StyleProperties)>,
    origin: Option<Arc<LayoutSession>>,
    unsaved: bool,
    new_blank: bool,
    blank_name: String,
    blank_caption: String,
    blank_size: [i32; 2],
    blank_modal: bool,
    placing: bool,
    inspector_width: f32,
    code: crate::code_editor::CodeEditor,
    workspace_mode: bool,
    ready: Option<Arc<LayoutSession>>,
    nested: NestedPanel,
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
            grid: true,
            snap_grid: false,
            grid_pt: 6,
            group: BTreeSet::new(),
            history: History::default(),
            drag: None,
            toolbox_kind: ToolboxControl::Label,
            confirm_remove: false,
            text_draft: None,
            style_draft: None,
            origin: None,
            unsaved: false,
            new_blank: false,
            blank_name: "UserForm1".into(),
            blank_caption: "UserForm1".into(),
            blank_size: [300, 200],
            blank_modal: false,
            placing: false,
            inspector_width: 245.,
            code: Default::default(),
            workspace_mode: false,
            ready: None,
            nested: NestedPanel::default(),
        }
    }
}
impl Designer {
    pub fn layout(&self) -> crate::focus_model::DesignerLayout {
        crate::focus_model::DesignerLayout {
            inspector_width: self.inspector_width.round() as u16,
            zoom_percent: (self.zoom * 100.).round() as u16,
            grid: self.grid,
            snap: self.snap_grid,
            grid_points: self.grid_pt,
        }
        .bounded()
    }

    pub fn apply_layout(&mut self, layout: crate::focus_model::DesignerLayout) {
        let layout = layout.bounded();
        self.inspector_width = f32::from(layout.inspector_width);
        self.zoom = f32::from(layout.zoom_percent) / 100.;
        self.grid = layout.grid;
        self.snap_grid = layout.snap;
        self.grid_pt = layout.grid_points;
    }

    /// Isolated editor for a form already captured by the project workspace.
    pub fn for_workspace(session: Arc<LayoutSession>) -> Self {
        let mut editor = Self {
            workspace_mode: true,
            model: Some(session.preview().clone()),
            session: Some(session.clone()),
            origin: Some(session),
            ..Default::default()
        };
        editor.code.load(editor.session.as_deref());
        editor
    }

    pub fn busy(&self) -> bool {
        self.rx.is_some() || self.save_rx.is_some()
    }

    pub fn take_ready(&mut self) -> Option<Arc<LayoutSession>> {
        self.ready.take()
    }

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
                            self.code.load(self.session.as_deref());
                            self.origin = self.session.clone();
                            self.unsaved = false;
                            self.new_blank = false;
                            self.placing = false;
                            self.notice = m.notice;
                            self.nested = NestedPanel::default();
                            self.selected = None;
                            self.text_draft = None;
                            self.style_draft = None;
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
                        Ok(result) => {
                            self.selected = result.selected.as_ref().and_then(|name| {
                                result
                                    .session
                                    .preview()
                                    .controls
                                    .iter()
                                    .position(|c| &c.name == name)
                            });
                            self.model = Some(result.session.preview().clone());
                            if result.committed {
                                self.ready = Some(result.session.clone());
                            }
                            self.session = Some(result.session);
                            self.nested.draft = None;
                            self.nested.selected = None;
                            self.nested.confirm_remove = false;
                            self.nested.drag = None;
                            self.code.load(self.session.as_deref());
                            self.saved = result.saved;
                            self.unsaved = !result.saved;
                            self.history = History::default();
                            self.group.clear();
                            self.drag = None;
                            self.text_draft = None;
                            self.style_draft = None;
                            self.placing = false;
                        }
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
        let draft_dirty = self.session.as_ref().is_some_and(|s| {
            text_changed(s, &self.text_draft)
                || style_changed(s, &self.style_draft)
                || self
                    .selected
                    .is_some_and(|root| self.nested.pending(s, root).is_some())
        });
        let dirty = self.code.dirty()
            || self.unsaved
            || draft_dirty
            || self
                .model
                .as_ref()
                .zip(self.session.as_ref())
                .is_some_and(|(m, s)| !pending(m, s.preview()).is_empty());
        let saving = self.save_rx.is_some();
        let mut requested: Option<WorkAction> = None;
        ui.heading(t("Form Designer", "Конструктор форм"));
        ui.label(if self.workspace_mode {
            t(
                "Project form · code and designer staged together · no VBA execution",
                "Форма проекта · код и ресурсы применяются вместе · без выполнения VBA",
            )
        } else {
            t(
                "Experimental form editor · new FRM/FRX only · no VBA execution",
                "Экспериментальный редактор форм · новая пара FRM/FRX · без VBA",
            )
        });
        if !self.workspace_mode {
            ui.add_enabled_ui(self.rx.is_none() && !dirty && !saving, |ui| {
                egui::CollapsingHeader::new(t("New blank UserForm", "Новая пустая UserForm")).show(
                    ui,
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Name");
                            ui.text_edit_singleline(&mut self.blank_name);
                        });
                        ui.horizontal(|ui| {
                            ui.label("Caption");
                            ui.text_edit_singleline(&mut self.blank_caption);
                        });
                        ui.horizontal_wrapped(|ui| {
                            for (i, key) in ["Width", "Height"].into_iter().enumerate() {
                                ui.label(key);
                                ui.add(
                                    egui::DragValue::new(&mut self.blank_size[i])
                                        .range(15..=1500)
                                        .suffix(" pt"),
                                );
                            }
                            ui.checkbox(&mut self.blank_modal, "ShowModal");
                        });
                        ui.horizontal(|ui| {
                            ui.label(t("Code page", "Кодировка"));
                            ui.text_edit_singleline(&mut self.cp);
                        });
                        if ui
                            .button(t("Create in memory", "Создать в памяти"))
                            .clicked()
                        {
                            let result = self
                                .cp
                                .parse::<u16>()
                                .map_err(|e| e.to_string())
                                .and_then(|cp| {
                                    LayoutSession::blank(
                                        &self.blank_name,
                                        &self.blank_caption,
                                        self.blank_size.map(|v| v * 20),
                                        self.blank_modal,
                                        cp,
                                    )
                                    .map_err(|e| e.to_string())
                                });
                            match result {
                                Ok(s) => {
                                    let s = Arc::new(s);
                                    self.model = Some(s.preview().clone());
                                    self.session = Some(Arc::clone(&s));
                                    self.code.load(self.session.as_deref());
                                    self.origin = Some(s);
                                    self.new_blank = true;
                                    self.unsaved = true;
                                    self.saved = false;
                                    self.selected = None;
                                    self.history = History::default();
                                    self.group.clear();
                                    self.drag = None;
                                    self.text_draft = None;
                                    self.style_draft = None;
                                    self.placing = false;
                                    self.error.clear();
                                    self.notice.clear();
                                }
                                Err(e) => self.error = e,
                            }
                        }
                    },
                );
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
                    self.code.load(self.session.as_deref());
                    self.origin = None;
                    self.unsaved = false;
                    self.new_blank = false;
                    self.placing = false;
                    self.notice.clear();
                    self.saved = false;
                    self.selected = None;
                    self.group.clear();
                    self.confirm_remove = false;
                    self.text_draft = None;
                    self.style_draft = None;
                    self.history = History::default();
                    self.drag = None;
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
                    self.code.load(self.session.as_deref());
                    self.origin = None;
                    self.unsaved = false;
                    self.new_blank = false;
                    self.placing = false;
                    self.notice.clear();
                    self.saved = false;
                    self.error.clear();
                    self.selected = None;
                    self.group.clear();
                    self.confirm_remove = false;
                    self.text_draft = None;
                    self.style_draft = None;
                    self.history = History::default();
                    self.drag = None;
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
        }
        if self.rx.is_some() || saving {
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
        egui::CollapsingHeader::new(t("VBA code", "Код VBA")).show(ui, |ui| {
            let control = self.selected.and_then(|root| {
                let parent = m.controls.get(root)?;
                let selected_child = (self.nested.root_name == parent.name)
                    .then_some(self.nested.selected)
                    .flatten();
                let child = selected_child.and_then(|index| {
                    let session = self.session.as_deref()?;
                    let target = ContainerTarget {
                        root,
                        page: (!session.container(root)?.page_labels.is_empty())
                            .then_some(self.nested.page),
                    };
                    session
                        .nested_surface(target)?
                        .children
                        .get(index)
                        .map(|child| &child.control)
                });
                child.or(Some(parent))
            });
            self.code.ui(ui, lang, can_edit, control);
        });
        let dirty = dirty || self.code.dirty();
        if self.code.dirty() {
            self.saved = false;
        }
        // A gesture is committed on its first effective movement; releasing outside
        // the panel must not merge a subsequent drag into the same undo entry.
        if !ui.input(|i| i.pointer.primary_down()) {
            self.drag = None;
            self.nested.drag = None;
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&m.name).strong());
            ui.label(format!(
                "{} {}",
                m.controls.len(),
                t("controls", "элементов")
            ));
            ui.add(egui::Slider::new(&mut self.zoom, 0.25..=2.0).text(t("Zoom", "Масштаб")));
            if ui.button(t("Fit", "Вписать")).clicked() {
                self.zoom = fit_zoom(
                    m.client_twips,
                    ui.ctx().screen_rect().size(),
                    ui.max_rect().width(),
                );
            }
            if ui.button("100%").clicked() {
                self.zoom = 1.;
            }
            if let Some(value) = ui
                .ctx()
                .data(|d| d.get_temp::<Arc<ControlClipboard>>(clipboard_id()))
            {
                ui.label(format!(
                    "{}: {}",
                    t("Clipboard", "Буфер"),
                    value.kind().name()
                ));
            }
        });
        ui.label(t(
            "Preview is approximate; images and nested controls may be missing.",
            "Предпросмотр приблизительный: изображения и вложенные элементы могут отсутствовать.",
        ));
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.grid, t("Grid", "Сетка"));
            ui.add_enabled_ui(can_edit, |ui| {
                ui.checkbox(
                    &mut self.snap_grid,
                    t("Snap when dragging", "Привязка при перетаскивании"),
                );
            });
            ui.add(
                egui::DragValue::new(&mut self.grid_pt)
                    .range(2..=24)
                    .suffix(" pt"),
            );
        });
        let width = (m.client_twips[0] as f32 / 15.).max(1.);
        let height = (m.client_twips[1] as f32 / 15.).max(1.);
        let scale = self.zoom.min(2000. / width).min(2000. / height);
        let before_canvas = snapshot(m);
        let geometry_dirty = self
            .session
            .as_ref()
            .is_some_and(|s| !pending(m, s.preview()).is_empty());
        let mut record_drag = false;
        ui.horizontal_top(|ui| {
            let structure_supported = self.session.as_ref().is_some_and(|session| session.structure_supported());
            let can_place = can_edit && !saving && structure_supported;
            if !can_place || ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                self.placing = false;
            }
            ui.vertical(|ui| {
                ui.set_width(76.);
                ui.strong("Toolbox");
                egui::Grid::new("designer_toolbox_icons").spacing([3., 3.]).show(ui, |ui| {
                    if ide_icons::button(ui, Icon::Pointer, "", !self.placing, None)
                        .on_hover_text(t("Pointer — select controls (Esc)", "Pointer — выделение элементов (Esc)"))
                        .clicked() {
                        self.placing = false;
                    }
                    for (index, &(icon, name, explanation)) in ide_icons::TOOLBOX.iter().enumerate() {
                        let kind = ToolboxControl::ALL.into_iter().find(|kind| kind.name() == name);
                        let enabled = can_place && kind.is_some();
                        let selected = self.placing && kind == Some(self.toolbox_kind);
                        let hint = if name == "RefEdit" {
                            t("RefEdit — Excel only; not a standard SOLIDWORKS control", "RefEdit — только Excel; не стандартный элемент SOLIDWORKS").to_owned()
                        } else if kind.is_none() {
                            format!("{name} — {}", t("insertion not implemented", "вставка пока не реализована"))
                        } else if !can_place {
                            format!("{name} — {}", t("insertion unavailable for this form", "вставка недоступна для этой формы"))
                        } else if lang == Language::Russian {
                            format!("{name} — {explanation}")
                        } else {
                            name.to_owned()
                        };
                        let response = ui.add_enabled_ui(enabled, |ui| {
                            ide_icons::button(ui, icon, "", selected, None)
                        }).inner;
                        if response.on_hover_text(hint.as_str()).on_disabled_hover_text(hint.as_str()).clicked()
                            && let Some(kind) = kind {
                            self.toolbox_kind = kind;
                            self.placing = true;
                        }
                        if index % 2 == 0 { ui.end_row(); }
                    }
                });
            });
            ui.separator();
            let inspector_width = self.inspector_width.clamp(180., (ui.available_width() * 0.45).max(180.));
            egui::ScrollArea::both()
                .max_width((ui.available_width() - inspector_width - 24.).max(100.))
                .id_salt("form_canvas")
                .max_height(canvas_height(ui.ctx().screen_rect().height()))
                .show(ui, |ui| {
                    let (r, placement_response) = ui.allocate_exact_size(
                        egui::vec2(width * scale, height * scale + 26.),
                        if !saving {
                            egui::Sense::click()
                        } else {
                            egui::Sense::hover()
                        },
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
                    let factor = 96. / 2540. * scale;
                    if self.placing && requested.is_none() && placement_response.clicked() {
                        if let Some(pos) = placement_response
                            .interact_pointer_pos()
                            .filter(|p| body.contains(*p))
                        {
                            let offset = (pos - body.min) / factor;
                            if let Some(edit) = next_control(
                                m,
                                self.session.as_deref(),
                                self.toolbox_kind,
                                [offset.x.round() as i32, offset.y.round() as i32],
                            ) {
                                requested = Some(WorkAction::Structure(edit));
                                self.placing = false;
                            }
                        }
                    }
                    // Background focus explicitly targets the root form, not a selected container.
                    if !self.placing && !saving && !draft_dirty
                        && (placement_response.clicked() || placement_response.secondary_clicked()) {
                        self.selected = None;
                        placement_response.request_focus();
                    }
                    if !self.placing && let Some(session) = self.session.as_deref() {
                        match canvas_commands(ui, lang, &placement_response, session, None, None,
                            can_place && !draft_dirty && !geometry_dirty && requested.is_none()) {
                            Ok(Some(action)) => requested = Some(action),
                            Ok(None) => {}
                            Err(error) => self.error = error,
                        }
                    }
                    if self.grid && grid_step(self.grid_pt) as f32 * factor >= 4. {
                        let step = grid_step(self.grid_pt) as f32 * factor;
                        let grid_painter =
                            painter.with_clip_rect(body.intersect(painter.clip_rect()));
                        let stroke = egui::Stroke::new(0.5_f32, Color32::from_rgb(196, 204, 216));
                        for i in 1..=((body.width() / step) as usize).min(500) {
                            let x = body.left() + i as f32 * step;
                            grid_painter.line_segment(
                                [egui::pos2(x, body.top()), egui::pos2(x, body.bottom())],
                                stroke,
                            );
                        }
                        for i in 1..=((body.height() / step) as usize).min(500) {
                            let y = body.top() + i as f32 * step;
                            grid_painter.line_segment(
                                [egui::pos2(body.left(), y), egui::pos2(body.right(), y)],
                                stroke,
                            );
                        }
                    }
                    for (i, c) in m.controls.iter_mut().enumerate() {
                        let container = self.session.as_ref().and_then(|s| s.container(i));
                        let (Some(pos), Some(size)) = (
                            c.position,
                            c.size.or_else(|| container.map(|data| data.size)),
                        ) else {
                            continue;
                        };
                        if c.depth != 0 {
                            continue;
                        }
                        let bounds = egui::Rect::from_min_size(
                            body.min + egui::vec2(pos[0] as f32, pos[1] as f32) * factor,
                            egui::vec2(size[0] as f32, size[1] as f32) * factor,
                        );
                        let cr = bounds.intersect(body);
                        let was_selected = self.selected == Some(i);
                        let handle = (was_selected && can_edit && !self.placing && container.is_none() && editable(c))
                            .then(|| resize_handle(bounds, body)).flatten();
                        if !cr.is_positive() {
                            continue;
                        }
                        let resp = ui
                            .interact(
                                cr,
                                ui.id().with(("preview_control", i)),
                                if self.placing || saving {
                                    egui::Sense::hover()
                                } else if can_edit && (editable(c) || (container.is_some() && structure_supported)) {
                                    egui::Sense::click_and_drag()
                                } else {
                                    egui::Sense::click()
                                },
                            )
                            .on_hover_text(format!("{} ({})", c.name, c.kind()));
                        if let Some(container) = container {
                            if !saving && !self.placing && (!draft_dirty || self.selected == Some(i)) {
                                if resp.clicked() || resp.secondary_clicked() || resp.drag_started() {
                                    self.selected = Some(i);
                                    resp.request_focus();
                                    self.nested.bind(&c.name);
                                    let point = if resp.drag_started() {
                                        ui.input(|input| input.pointer.press_origin())
                                    } else {
                                        resp.interact_pointer_pos()
                                    };
                                    if let Some(point) = point {
                                        let hit = container_hit(&painter, cr, container, factor, &self.nested, point);
                                        let pending = self.session.as_deref().is_some_and(|s| self.nested.pending(s, i).is_some());
                                        if resp.clicked() || resp.secondary_clicked() {
                                            self.nested.select_hit(hit, pending);
                                        } else if structure_supported && let ContainerHit::Child(index) | ContainerHit::Resize(index) = hit {
                                            self.nested.select_hit(hit, pending);
                                            if self.nested.selected == Some(index) {
                                                self.nested.start_drag(container, index, matches!(hit, ContainerHit::Resize(_)));
                                            }
                                        }
                                    }
                                }
                                if resp.dragged() && structure_supported && self.selected == Some(i) && self.nested.root_name == c.name {
                                    let delta = if resp.drag_started() {
                                        ui.input(|input| input.pointer.press_origin().zip(input.pointer.interact_pos()))
                                            .map_or(resp.drag_delta(), |(start, end)| end - start)
                                    } else {
                                        resp.drag_delta()
                                    };
                                    if self.nested.advance_drag(delta / factor, self.snap_grid.then(|| grid_step(self.grid_pt))) {
                                        self.saved = false;
                                    }
                                }
                            }
                            if !self.placing && self.selected == Some(i)
                                && let Some(session) = self.session.as_deref() {
                                let target = ContainerTarget {
                                    root: i,
                                    page: (!container.page_labels.is_empty()).then_some(self.nested.page),
                                };
                                match canvas_commands(ui, lang, &resp, session, Some(target), self.nested.selected,
                                    can_place && !draft_dirty && !geometry_dirty && requested.is_none()
                                        && self.nested.pending(session, i).is_none()) {
                                    Ok(Some(action)) => requested = Some(action),
                                    Ok(None) => {}
                                    Err(error) => self.error = error,
                                }
                            }
                            let state = (self.selected == Some(i) && self.nested.root_name == c.name).then_some(&self.nested);
                            if structure_supported && !saving && !self.placing && resp.hovered()
                                && let Some(state) = state
                                && let Some(point) = resp.hover_pos()
                                && matches!(container_hit(&painter, cr, container, factor, state, point), ContainerHit::Resize(_)) {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
                            }
                            paint_container(&painter, cr, container, factor, 0, state, structure_supported && !saving && !self.placing);
                            if self.selected == Some(i) {
                                painter.rect_stroke(cr, 2., egui::Stroke::new(2_f32, Color32::from_rgb(25, 92, 198)), egui::StrokeKind::Inside);
                            }
                            continue;
                        }
                        if (resp.clicked() || resp.secondary_clicked() || resp.dragged())
                            && (!draft_dirty || self.selected == Some(i))
                        {
                            self.selected = Some(i);
                            resp.request_focus();
                        }
                        if !self.placing && self.selected == Some(i)
                            && let Some(session) = self.session.as_deref() {
                            match canvas_commands(ui, lang, &resp, session, None, Some(i),
                                can_place && !draft_dirty && !geometry_dirty && requested.is_none()) {
                                Ok(Some(action)) => requested = Some(action),
                                Ok(None) => {}
                                Err(error) => self.error = error,
                            }
                        }
                        if resp.dragged()
                            && can_edit
                            && editable(c)
                            && (!draft_dirty || self.selected == Some(i))
                        {
                            if resp.drag_started()
                                || self.drag.as_ref().is_none_or(|d| d.index != i)
                            {
                                let resize = handle.is_some_and(|h| ui.input(|input| input.pointer.press_origin()).is_some_and(|p| h.contains(p)));
                                self.drag = Some(if resize { DragGesture::resizing(i, size) } else { DragGesture::new(i, pos) });
                            }
                            if let Some(gesture) = &mut self.drag {
                                let d = if resp.drag_started() {
                                    ui.input(|input| input.pointer.press_origin().zip(input.pointer.interact_pos()))
                                        .map_or(resp.drag_delta(), |(start, end)| end - start)
                                } else { resp.drag_delta() };
                                if let Some((next_pos, next_size)) = gesture.geometry(d / factor, self.snap_grid.then(|| grid_step(self.grid_pt)), pos, size)
                                    && (next_pos != pos || next_size != size) {
                                    c.position = Some(next_pos);
                                    c.size = Some(next_size);
                                    if !gesture.recorded {
                                        record_drag = true;
                                        gesture.recorded = true;
                                    }
                                    self.saved = false;
                                }
                            }
                        }
                        let p = painter.with_clip_rect(cr.intersect(painter.clip_rect()));
                        let label = c.kind() == "Label";
                        let fill = match c.kind() {
                            "TextBox" | "ComboBox" | "ListBox" => Color32::WHITE,
                            "Label" | "CheckBox" | "OptionButton" => Color32::from_rgb(224, 228, 234),
                            "ToggleButton" if c.value.as_deref() == Some("1") => {
                                Color32::from_rgb(173, 191, 215)
                            }
                            _ => Color32::from_rgb(209, 217, 228),
                        };
                        let style = self
                            .style_draft
                            .as_ref()
                            .filter(|(index, _)| *index == i && self.selected == Some(i))
                            .map(|(_, s)| s)
                            .or_else(|| self.session.as_ref().and_then(|s| s.style(i)));
                        let fill = style
                            .and_then(|s| s.back_color)
                            .and_then(rgb_color)
                            .unwrap_or(fill);
                        p.rect_filled(cr, if label { 0. } else { 3. }, fill);
                        if !label || self.selected == Some(i) || self.group.contains(&i) {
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
                                    } else if self.group.contains(&i) {
                                        Color32::from_rgb(30, 134, 108)
                                    } else {
                                        Color32::GRAY
                                    },
                                ),
                                egui::StrokeKind::Inside,
                            );
                        }
                        if c.kind() == "TabStrip" {
                            if let Some(tabs) = self.session.as_ref().and_then(|s| s.tab_labels(i)) {
                                let mut x = cr.left() + 2.;
                                for (index, label) in tabs.iter().enumerate() {
                                    let font = egui::FontId::proportional((12. * scale).clamp(7., 24.));
                                    let galley = p.layout_no_wrap(label.clone(), font.clone(), Color32::DARK_GRAY);
                                    let w = galley.size().x + 14.;
                                    let tab = egui::Rect::from_min_size(
                                        egui::pos2(x, cr.top() + 2.),
                                        egui::vec2(w, (18. * scale).max(10.)),
                                    );
                                    p.rect_filled(tab, 2., if index == 0 { Color32::WHITE } else { Color32::LIGHT_GRAY });
                                    p.rect_stroke(tab, 2., egui::Stroke::new(1_f32, Color32::GRAY), egui::StrokeKind::Inside);
                                    p.text(tab.center(), egui::Align2::CENTER_CENTER, label, font, Color32::DARK_GRAY);
                                    x += w;
                                    if x >= cr.right() { break; }
                                }
                            } else {
                                ide_icons::paint(&p, egui::Rect::from_center_size(cr.center(), egui::Vec2::splat(22.)), Icon::TabStrip, Color32::DARK_GRAY);
                            }
                            continue;
                        }
                        if matches!(c.kind(), "Image" | "ScrollBar" | "SpinButton") {
                            let icon = match c.kind() {
                                "Image" => Icon::Image,
                                "ScrollBar" => Icon::ScrollBar,
                                _ => Icon::SpinButton,
                            };
                            // Placeholder only: no image decoding or native control execution.
                            let side = cr.width().min(cr.height()).clamp(4., 24.);
                            ide_icons::paint(
                                &p,
                                egui::Rect::from_center_size(cr.center(), egui::Vec2::splat(side)),
                                icon,
                                Color32::DARK_GRAY,
                            );
                            continue;
                        }
                        let fallback = if matches!(
                            c.kind(),
                            "TextBox"
                                | "ComboBox"
                                | "ListBox"
                                | "Label"
                                | "CommandButton"
                                | "CheckBox"
                                | "OptionButton"
                                | "ToggleButton"
                        ) {
                            ""
                        } else {
                            &c.name
                        };
                        let title = c
                            .caption
                            .as_deref()
                            .or_else(|| {
                                matches!(c.kind(), "TextBox" | "ComboBox" | "ListBox")
                                    .then_some(c.value.as_deref())
                                    .flatten()
                            })
                            .unwrap_or(fallback);
                        let title = if title.is_empty() && c.kind() == "CommandButton" {
                            &c.name
                        } else {
                            title
                        };
                        let title = self
                            .text_draft
                            .as_ref()
                            .filter(|(index, _)| *index == i && self.selected == Some(i))
                            .map_or(title, |(_, s)| s.as_str());
                        let font_px = style
                            .and_then(|s| s.font.as_ref())
                            .map_or(12., |f| f.height_twips as f32 / 15.);
                        let fg = style
                            .and_then(|s| s.fore_color)
                            .and_then(rgb_color)
                            .unwrap_or(Color32::from_rgb(29, 35, 43));
                        let centered = matches!(c.kind(), "CommandButton" | "ToggleButton");
                        let indicator = matches!(c.kind(), "CheckBox" | "OptionButton");
                        let indicator_size = (cr.height() - 6.).clamp(5., 14.);
                        if indicator {
                            let rect = egui::Rect::from_center_size(
                                cr.left_center() + egui::vec2(4. + indicator_size / 2., 0.),
                                egui::Vec2::splat(indicator_size),
                            );
                            let stroke = egui::Stroke::new(1_f32, fg);
                            if c.kind() == "CheckBox" {
                                p.rect_filled(rect, 1., Color32::WHITE);
                                p.rect_stroke(rect, 1., stroke, egui::StrokeKind::Inside);
                                if c.value.as_deref() == Some("1") {
                                    p.add(egui::Shape::line(
                                        vec![
                                            rect.left_center() + egui::vec2(2., 0.),
                                            rect.center() + egui::vec2(-1., 3.),
                                            rect.right_top() + egui::vec2(-2., 2.),
                                        ],
                                        stroke,
                                    ));
                                }
                            } else {
                                p.circle_filled(rect.center(), indicator_size / 2., Color32::WHITE);
                                p.circle_stroke(rect.center(), indicator_size / 2., stroke);
                                if c.value.as_deref() == Some("1") {
                                    p.circle_filled(rect.center(), indicator_size / 4., fg);
                                }
                            }
                        }
                        p.text(
                            if centered {
                                cr.center()
                            } else if indicator {
                                cr.left_center() + egui::vec2(indicator_size + 8., 0.)
                            } else if c.kind() == "ListBox" {
                                cr.left_top() + egui::vec2(4., 4.)
                            } else {
                                cr.left_center() + egui::vec2(4., 0.)
                            },
                            if centered {
                                egui::Align2::CENTER_CENTER
                            } else if c.kind() == "ListBox" {
                                egui::Align2::LEFT_TOP
                            } else {
                                egui::Align2::LEFT_CENTER
                            },
                            title,
                            egui::FontId::proportional((font_px * scale).clamp(7., 72.)),
                            fg,
                        );
                        if c.kind() == "ComboBox" {
                            let center = cr.right_center() - egui::vec2(8., 0.);
                            p.add(egui::Shape::line(
                                vec![
                                    center + egui::vec2(-4., -2.),
                                    center + egui::vec2(0., 2.),
                                    center + egui::vec2(4., -2.),
                                ],
                                egui::Stroke::new(1.2_f32, Color32::DARK_GRAY),
                            ));
                        }
                        if self.selected == Some(i) && can_edit && !self.placing && editable(c)
                            && let Some(handle) = resize_handle(bounds, body) {
                            paint_resize_handle(&painter, handle);
                            if resp.hovered() && resp.hover_pos().is_some_and(|point| handle.contains(point)) {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
                            }
                        }
                    }
                });
            if record_drag {
                self.history.record(before_canvas);
            }
            let handle = ui.allocate_response(egui::vec2(6., canvas_height(ui.ctx().screen_rect().height())), egui::Sense::drag());
            if handle.dragged() {
                self.inspector_width = (inspector_width - ui.input(|input| input.pointer.delta().x)).clamp(180., 480.);
            }
            handle.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            ui.vertical(|ui| {
                ui.set_width(inspector_width);
                let before_properties = snapshot(m);
                let mut record_property = false;
                egui::ScrollArea::vertical()
                    .id_salt("form_property_inspector")
                    .max_height(canvas_height(ui.ctx().screen_rect().height()))
                    .show(ui, |ui| {
                if let (Some(index), Some(session)) = (self.selected, self.session.as_deref())
                    && let Some(action) = nested_panel(ui, lang, session, index, &mut self.nested, &mut self.toolbox_kind, !saving && requested.is_none()) {
                    requested = Some(action);
                }

                let can_save_text = !saving && requested.is_none();
            ui.heading(t("Properties", "Свойства"));
            if let Some(c) = self.selected.and_then(|i| m.controls.get_mut(i)) {
                ui.label(format!("Name: {}", c.name));
                ui.label(format!("Type: {}", c.kind()));
                let edit_enabled = can_edit && self.save_rx.is_none() && editable(c);
                if let (Some(pos), Some(size)) = (c.position, c.size) {
                    let mut values = [pos[0], pos[1], size[0], size[1]];
                    let original = values;
                    ui.add_enabled_ui(edit_enabled, |ui| {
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
                        record_property = true;
                        self.saved = false;
                    }
                    if !edit_enabled {
                        ui.label(t("Read-only geometry", "Геометрия только для чтения"));
                    }
                }
                let index = self.selected.unwrap();
                if let Some(property) = self.session.as_ref().and_then(|s|s.text_property(index)) {
                    let original = match property {
                        TextProperty::Caption => c.caption.as_deref(),
                        TextProperty::Value => c.value.as_deref(),
                    }.unwrap_or("");
                    if self.text_draft.as_ref().is_none_or(|(i, _)| *i != index) {
                        self.text_draft = Some((index, original.into()));
                    }
                    let (_, draft) = self.text_draft.as_mut().unwrap();
                    ui.label(match property { TextProperty::Caption=>"Caption", TextProperty::Value=>"Value" });
                    ui.add_enabled(self.save_rx.is_none(), egui::TextEdit::singleline(draft).char_limit(1024));
                    if ui.add_enabled(can_save_text && draft!=original,egui::Button::new(t("Apply properties in memory","Применить свойства в памяти"))).clicked(){
                        requested=Some(WorkAction::Apply);
                    }
                } else {
                    if let Some(caption) = &c.caption {
                        ui.label(format!("Caption: {caption}"));
                    }
                    if let Some(value) = &c.value {
                        ui.label(format!("Value: {value}"));
                    }
                    ui.label(t("Text properties are read-only", "Текстовые свойства только для чтения"));
                }
                if let Some((session, original))=self.session.as_ref().and_then(|s|s.style(index).map(|p|(s,p))) {
                    if self.style_draft.as_ref().is_none_or(|(i,_)|*i!=index) {
                        self.style_draft=Some((index,original.clone()));
                    }
                    let (_,draft)=self.style_draft.as_mut().unwrap();
                    ui.separator();
                    ui.heading(t("Appearance and tab order","Оформление и порядок перехода"));
                    ui.add_enabled_ui(self.save_rx.is_none(),|ui| {
                        color_property(ui,"ForeColor",&mut draft.fore_color,0,lang);
                        color_property(ui,"BackColor",&mut draft.back_color,0xffffff,lang);
                        if let Some(width)=&mut draft.list_width {
                            let mut pt=f64::from(*width)*72./2540.;
                            ui.horizontal(|ui| {
                                ui.label("ListWidth");
                                if ui.add(egui::DragValue::new(&mut pt).speed(1.).max_decimals(2).suffix(" pt").range(0.0..=28346.0)).changed() {
                                    *width=(pt*2540./72.).round() as u32;
                                }
                            });
                            ui.label(t("0 = automatic width","0 = автоматическая ширина"));
                        }
                        ui.horizontal(|ui| {
                            ui.label("TabIndex");
                            ui.add(egui::DragValue::new(&mut draft.tab_index).range(0..=session.preview().controls.len().saturating_sub(1) as i16));
                        });
                        if let Some(font)=&mut draft.font {
                            ui.label("Font");
                            ui.add(egui::TextEdit::singleline(&mut font.name).char_limit(128));
                            let mut pt=f64::from(font.height_twips)/20.;
                            ui.horizontal(|ui| {
                                ui.label(t("Size","Размер"));
                                if ui.add(egui::DragValue::new(&mut pt).speed(0.25).max_decimals(2).suffix(" pt").range(1.0..=72.0)).changed() {
                                    font.height_twips=(pt*20.).round() as u32;
                                }
                            });
                            ui.horizontal_wrapped(|ui| {
                                for (bit,label) in [(1,t("Bold","Жирный")),(2,t("Italic","Курсив")),(4,t("Underline","Подчёркнутый")),(8,t("Strikeout","Зачёркнутый"))] {
                                    let mut on=font.effects&bit!=0;
                                    if ui.checkbox(&mut on,label).changed() {
                                        if on {font.effects|=bit;} else {font.effects&=!bit;}
                                    }
                                }
                            });
                        } else {ui.label(t("Font record is read-only","Запись шрифта только для чтения"));}
                        ui.label(t("Approximate preview: RGB and font size only; no native font rendering.","Условный просмотр: RGB и размер шрифта; без нативного отображения шрифтов."));
                        if ui.button(t("Reset appearance draft","Сбросить изменения оформления")).clicked() {*draft=original.clone();}
                    });
                    if ui.add_enabled(can_save_text && draft!=original,egui::Button::new(t("Apply appearance in memory","Применить оформление в памяти"))).clicked(){
                        requested=Some(WorkAction::Apply);
                    }
                }
                if let Some(w) = &c.detail_warning {
                    ui.label(w);
                }
            } else {
                ui.label(t("Select a control", "Выберите элемент"));
            }

                    });
                if record_property {
                    self.history.record(before_properties);
                }
            });
        });
        if let Some(s) = &self.session {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        can_edit && !self.history.undo.is_empty(),
                        egui::Button::new(t("Undo", "Отменить")),
                    )
                    .clicked()
                    && self.history.undo(m)
                {
                    self.saved = false;
                    self.drag = None;
                }
                if ui
                    .add_enabled(
                        can_edit && !self.history.redo.is_empty(),
                        egui::Button::new(t("Redo", "Повторить")),
                    )
                    .clicked()
                    && self.history.redo(m)
                {
                    self.saved = false;
                    self.drag = None;
                }
                if ui
                    .add_enabled(
                        !self.group.is_empty(),
                        egui::Button::new(t("Clear group", "Очистить группу")),
                    )
                    .clicked()
                {
                    self.group.clear();
                }
            });
            ui.label(t(
                "Select an anchor; check other controls in the component list to align them.",
                "Выберите опорный элемент, отметьте остальные в списке компонентов.",
            ));
            let anchor = self
                .selected
                .filter(|i| m.controls.get(*i).is_some_and(editable));
            let allow_align =
                can_edit && anchor.is_some_and(|a| self.group.iter().any(|i| *i != a));
            ui.add_enabled_ui(allow_align, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (op, name) in [
                        (Align::Left, t("Left", "Слева")),
                        (Align::Right, t("Right", "Справа")),
                        (Align::Top, t("Top", "Сверху")),
                        (Align::Bottom, t("Bottom", "Снизу")),
                        (Align::CenterX, t("Center X", "Центр X")),
                        (Align::CenterY, t("Center Y", "Центр Y")),
                        (Align::Width, t("Same width", "Равная ширина")),
                        (Align::Height, t("Same height", "Равная высота")),
                    ] {
                        if let (true, Some(a)) = (ui.button(name).clicked(), anchor) {
                            let before = snapshot(m);
                            match align(m, a, &self.group, op) {
                                Ok(true) => {
                                    self.history.record(before);
                                    self.saved = false;
                                    self.error.clear();
                                }
                                Ok(false) => {}
                                Err(e) => self.error = e.into(),
                            }
                        }
                    }
                });
            });
            let edits = pending(m, s.preview());
            let mut reset = false;
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "{}: {}",
                    t("Pending geometry", "Изменена геометрия"),
                    edits.len()
                ));
                if self.unsaved {
                    ui.label(t("Staged changes", "Есть изменения в памяти"));
                }
                if ui
                    .add_enabled(
                        !saving && requested.is_none() && !edits.is_empty(),
                        egui::Button::new(t("Apply geometry", "Применить геометрию")),
                    )
                    .clicked()
                {
                    requested = Some(WorkAction::Apply);
                }
                if ui
                    .add_enabled(
                        !saving && (dirty || self.saved),
                        egui::Button::new(t("Reset to original", "Сбросить к исходной форме")),
                    )
                    .clicked()
                {
                    reset = true;
                }
            });
            if reset {
                if let Some(origin) = &self.origin {
                    self.model = Some(origin.preview().clone());
                    self.session = Some(Arc::clone(origin));
                    self.code.load(self.session.as_deref());
                }
                self.unsaved = self.new_blank;
                self.saved = false;
                self.history = History::default();
                self.drag = None;
                self.selected = None;
                self.nested = NestedPanel::default();
                self.group.clear();
                self.text_draft = None;
                self.style_draft = None;
                self.placing = false;
                return;
            }
            if self.workspace_mode {
                if ui
                    .add_enabled(
                        !saving,
                        egui::Button::new(t(
                            "Apply code and form to project",
                            "Применить код и форму к проекту",
                        )),
                    )
                    .clicked()
                {
                    requested = Some(WorkAction::Commit);
                }
            } else {
                ui.label(t("New folder", "Новая папка"));
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !saving,
                            egui::TextEdit::singleline(&mut self.output)
                                .desired_width((ui.available_width() - 120.).max(60.)),
                        )
                        .changed()
                    {
                        self.saved = false;
                    }
                    if ui
                        .add_enabled(!saving, egui::Button::new(t("Parent…", "Родитель…")))
                        .clicked()
                    {
                        if let Some(parent) = rfd::FileDialog::new().pick_folder() {
                            self.saved = false;
                            self.output = parent
                                .join(format!("{}-edited", m.name))
                                .to_string_lossy()
                                .into_owned();
                        }
                    }
                });
                if ui
                    .add_enabled(
                        !saving
                            && (dirty || !edits.is_empty() || self.saved)
                            && !self.output.trim().is_empty(),
                        egui::Button::new(t(
                            "Save all to new FRM + FRX",
                            "Сохранить всё в новые FRM + FRX",
                        )),
                    )
                    .clicked()
                {
                    requested = Some(WorkAction::Save);
                }
            }
            if let Some(order) = ui
                .push_id("root_tab_order", |ui| {
                    tab_order_panel(
                        ui,
                        lang,
                        s.tab_order(),
                        |index| m.controls.get(index).map_or("?", |c| c.name.as_str()),
                        !saving && requested.is_none() && !draft_dirty,
                    )
                })
                .inner
            {
                requested = Some(WorkAction::TabOrder(order));
            }
            egui::CollapsingHeader::new(t("Toolbox — add/remove controls", "Toolbox — добавить/удалить элементы"))
                .id_salt("structure_toolbox")
                .show(ui, |ui| {
                    if !s.structure_supported() {
                        ui.label(t("Unavailable: requires verified controls with explicit IDs and tab order.", "Недоступно: нужна проверенная форма с ID и порядком TabIndex."));
                        return;
                    }
                    ui.label(t("Edits accumulate in memory until Save all.","Изменения накапливаются в памяти до сохранения."));
                    let allow = !saving && requested.is_none();
                    let mut action = None;
                    ui.horizontal_wrapped(|ui| {
                        egui::ComboBox::from_id_salt("toolbox_kind").selected_text(self.toolbox_kind.name()).show_ui(ui, |ui| {
                            for kind in ToolboxControl::ALL { ui.selectable_value(&mut self.toolbox_kind,kind,kind.name()); }
                        });
                        if ui.add_enabled(allow,egui::Button::new(t("Add control","Добавить элемент"))).clicked() {
                            action = next_control(m, Some(s), self.toolbox_kind, [200, 200]);
                        }
                        if ui.add_enabled(allow,egui::Button::new(if self.placing {t("Cancel placement","Отменить размещение")} else {t("Place on canvas","Разместить на форме")})).clicked(){self.placing = !self.placing;}
                    });
                    if self.placing {ui.label(t("Click the form body to place the control.","Щёлкните в рабочей области формы."));}
                    ui.label(t("Right-click the canvas or use Ctrl+C / Ctrl+V / Ctrl+D after selecting it. Apply pending geometry and properties first.",
                        "ПКМ на форме или Ctrl+C / Ctrl+V / Ctrl+D после выделения. Сначала примените изменения геометрии и свойств."));
                    if let Some(edit) = clipboard_panel(
                        ui, lang, s, None,
                        self.selected.filter(|&index| m.controls.get(index).is_some_and(editable)),
                        allow && !draft_dirty && edits.is_empty() && action.is_none(),
                    ) {
                        action = Some(edit);
                    }
                    if let Some(copy) = self.selected.and_then(|index| duplicate_control(s, index, m.controls.get(index)?))
                        && ui.add_enabled(allow && !draft_dirty, egui::Button::new(t("Duplicate selected", "Дублировать выбранный"))).clicked() {
                        action = Some(copy);
                    }
                    ui.label(t("Duplicate preserves a verified leaf object, not VBA event handlers.", "Копируется проверенный элемент, без обработчиков событий VBA."));
                    ui.label(t("Removal keeps VBA source unchanged. Review all project references and handlers before using the output.", "Удаление не меняет VBA-код. Проверьте ссылки и обработчики во всём проекте перед использованием."));
                    ui.checkbox(&mut self.confirm_remove,t("I have reviewed references","Я проверил ссылки"));
                    if ui.add_enabled(allow && self.confirm_remove && self.selected.is_some_and(|i| m.controls.get(i).is_some_and(|c| !matches!(c.class_index, 14 | 57))),egui::Button::new(t("Remove selected","Удалить выбранный"))).clicked() {
                        if let Some(index)=self.selected { action=Some(StructureEdit::Remove{index}); }
                    }
                    if let Some(edit)=action {
                        self.confirm_remove=false;
                        requested=Some(WorkAction::Structure(edit));
                    }
                });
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
        if draft_dirty {
            ui.label(t(
                "Apply selected changes before selecting another control, or Save all.",
                "Примените свойства перед выбором другого элемента или сохраните всё.",
            ));
        }
        ui.collapsing(
            t("Control hierarchy", "Дерево элементов"),
            |ui| {
                ui.heading(t("Controls", "Компоненты"));
                egui::ScrollArea::vertical()
                    .id_salt("form_tree")
                    .max_height(240.)
                    .show(ui, |ui| {
                        for (i, c) in m.controls.iter().enumerate() {
                            ui.horizontal(|ui| {
                                if can_edit && editable(c) {
                                    let mut checked = self.group.contains(&i);
                                    if ui
                                        .checkbox(&mut checked, "")
                                        .on_hover_text(t(
                                            "Include in alignment group",
                                            "Включить в группу выравнивания",
                                        ))
                                        .changed()
                                    {
                                        if checked {
                                            self.group.insert(i);
                                        } else {
                                            self.group.remove(&i);
                                        }
                                    }
                                }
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
                                    && (!draft_dirty || self.selected == Some(i))
                                    && !saving
                                {
                                    self.selected = Some(i);
                                }
                            });
                        }
                    });
            },
        );
        if self
            .text_draft
            .as_ref()
            .is_some_and(|(i, _)| self.selected != Some(*i))
        {
            self.text_draft = None;
        }
        if self
            .style_draft
            .as_ref()
            .is_some_and(|(i, _)| self.selected != Some(*i))
        {
            self.style_draft = None;
        }
        if let (Some(action), Some(source)) = (requested, self.session.as_ref()) {
            let source = Arc::clone(source);
            let edits = pending(m, source.preview());
            let text = self
                .text_draft
                .clone()
                .filter(|_| text_changed(&source, &self.text_draft));
            let style = self
                .style_draft
                .clone()
                .filter(|_| style_changed(&source, &self.style_draft));
            let code = self.code.dirty().then(|| self.code.draft.clone());
            let nested = if matches!(&action, WorkAction::Nested(..)) {
                None
            } else {
                self.selected
                    .and_then(|root| self.nested.pending(&source, root))
            };
            let mut selected = self
                .selected
                .and_then(|i| m.controls.get(i).map(|c| c.name.clone()));
            let output = PathBuf::from(&self.output);
            let (tx, rx) = mpsc::channel();
            self.error.clear();
            self.saved = false;
            match std::thread::Builder::new().spawn(move || {
                let result = (|| -> Result<Staged, String> {
                    let mut current = source;
                    if !edits.is_empty() {
                        current =
                            Arc::new(current.stage_geometry(&edits).map_err(|e| e.to_string())?);
                    }
                    if let Some((i, value)) = text {
                        let p = current
                            .text_property(i)
                            .ok_or_else(|| "unavailable text property".to_owned())?;
                        current = Arc::new(
                            current
                                .stage_text(i, p, &value)
                                .map_err(|e| e.to_string())?,
                        );
                    }
                    if let Some((i, value)) = style {
                        current =
                            Arc::new(current.stage_style(i, &value).map_err(|e| e.to_string())?);
                    }
                    let saved = matches!(&action, WorkAction::Save);
                    let committed = matches!(&action, WorkAction::Commit);
                    if let Some(code) = code {
                        current = Arc::new(current.stage_code(&code).map_err(|e| e.to_string())?);
                    }
                    if let Some((target, edits)) = nested {
                        for edit in edits {
                            current = Arc::new(
                                current
                                    .stage_nested(target, &edit)
                                    .map_err(|e| e.to_string())?,
                            );
                        }
                    }
                    match action {
                        WorkAction::Structure(edit) => {
                            selected = match &edit {
                                StructureEdit::Add { name, .. }
                                | StructureEdit::Duplicate { name, .. }
                                | StructureEdit::Paste { name, .. } => Some(name.clone()),
                                StructureEdit::Remove { .. } => None,
                            };
                            current = Arc::new(
                                current.stage_structure(&edit).map_err(|e| e.to_string())?,
                            );
                        }
                        WorkAction::TabOrder(order) => {
                            current = Arc::new(
                                current.stage_tab_order(&order).map_err(|e| e.to_string())?,
                            );
                        }
                        WorkAction::Nested(target, edits) => {
                            for edit in edits {
                                current = Arc::new(
                                    current
                                        .stage_nested(target, &edit)
                                        .map_err(|e| e.to_string())?,
                                );
                            }
                        }
                        _ => {}
                    }
                    if saved {
                        current.write_new(&output).map_err(|e| e.to_string())?;
                    }
                    Ok(Staged {
                        session: current,
                        selected,
                        saved,
                        committed,
                    })
                })()
                .map_err(|e| e.to_string());
                let _ = tx.send(result);
            }) {
                Ok(_) => self.save_rx = Some(rx),
                Err(e) => self.error = e.to_string(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn demo() -> FormPreview {
        let control = |name: &str, position, size, depth| vba_core::form_preview::Control {
            name: name.into(),
            class_index: 17,
            depth,
            position: Some(position),
            size: Some(size),
            caption: Some("Пример".into()),
            value: None,
            detail_warning: None,
        };
        FormPreview {
            name: "Demo".into(),
            caption: "Demo".into(),
            client_twips: [4800, 3000],
            controls: vec![
                control("Anchor", [100, 200], [600, 400], 0),
                control("Target", [1000, 1200], [200, 100], 0),
                control("Nested", [900, 800], [100, 100], 1),
                control("Other", [400, 500], [300, 250], 0),
            ],
        }
    }

    #[test]
    fn alignment_operations_are_exact_and_keep_other_properties() {
        let base = demo();
        let group = BTreeSet::from([0, 1]);
        for (op, p, z) in [
            (Align::Left, [100, 1200], [200, 100]),
            (Align::Right, [500, 1200], [200, 100]),
            (Align::Top, [1000, 200], [200, 100]),
            (Align::Bottom, [1000, 500], [200, 100]),
            (Align::CenterX, [300, 1200], [200, 100]),
            (Align::CenterY, [1000, 350], [200, 100]),
            (Align::Width, [1000, 1200], [600, 100]),
            (Align::Height, [1000, 1200], [200, 400]),
        ] {
            let mut m = base.clone();
            assert!(align(&mut m, 0, &group, op).unwrap());
            let mut expected = base.clone();
            expected.controls[1].position = Some(p);
            expected.controls[1].size = Some(z);
            assert_eq!(m, expected);
            assert!(!align(&mut m, 0, &group, op).unwrap());
            assert_eq!(pending(&m, &base).len(), 1);
        }
    }

    #[test]
    fn alignment_rejects_whole_group_before_changing_anything() {
        let mut m = demo();
        let before = m.clone();
        assert!(align(&mut m, 0, &BTreeSet::from([1, 2]), Align::Left).is_err());
        assert_eq!(m, before);
        assert!(align(&mut m, 2, &BTreeSet::from([1]), Align::Left).is_err());
        assert!(align(&mut m, 0, &BTreeSet::from([1, 99]), Align::Left).is_err());
        m.controls[0].position = Some([i32::MAX, 0]);
        let before = m.clone();
        assert!(align(&mut m, 0, &BTreeSet::from([1, 3]), Align::Right).is_err());
        assert_eq!(m, before);
    }

    #[test]
    fn history_undo_redo_and_branch_are_geometry_only() {
        let mut m = demo();
        let original = m.clone();
        let mut history = History::default();
        let before = snapshot(&m);
        align(&mut m, 0, &BTreeSet::from([1, 3]), Align::Left).unwrap();
        history.record(before);
        let aligned = m.clone();
        assert!(history.undo(&mut m));
        assert_eq!(m, original);
        assert!(pending(&m, &original).is_empty());
        assert!(history.redo(&mut m));
        assert_eq!(m, aligned);
        assert!(history.undo(&mut m));
        history.record(snapshot(&m));
        m.controls[1].size = Some([800, 900]);
        assert!(!history.redo(&mut m));
        assert!(history.undo(&mut m));
        assert_eq!(m, original);
        for _ in 0..110 {
            history.record(snapshot(&m));
        }
        assert_eq!(history.undo.len(), 100);
    }

    #[test]
    fn canvas_shortcuts_consume_native_duplicates_but_preserve_other_input() {
        let key = |key, modifiers, repeat| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers,
        };
        let shifted = egui::Modifiers {
            shift: true,
            ..egui::Modifiers::COMMAND
        };
        let mut events = vec![
            egui::Event::Copy,
            key(egui::Key::C, egui::Modifiers::COMMAND, false),
            key(egui::Key::D, shifted, false),
            egui::Event::Text("Other text".into()),
        ];
        assert_eq!(
            consume_canvas_command(&mut events),
            Some(CanvasCommand::Copy)
        );
        assert_eq!(events.len(), 2);
        assert!(consume_canvas_command(&mut events).is_none());
        assert_eq!(events.len(), 2);
        let mut events = vec![
            key(egui::Key::V, egui::Modifiers::COMMAND, false),
            egui::Event::Paste("external clipboard is not imported".into()),
        ];
        assert_eq!(
            consume_canvas_command(&mut events),
            Some(CanvasCommand::Paste)
        );
        assert!(events.is_empty());
        let mut events = vec![key(egui::Key::D, egui::Modifiers::COMMAND, true)];
        assert!(consume_canvas_command(&mut events).is_none());
        assert!(events.is_empty());
        let mut events = vec![key(egui::Key::D, egui::Modifiers::COMMAND, false)];
        assert_eq!(
            consume_canvas_command(&mut events),
            Some(CanvasCommand::Duplicate)
        );
        assert!(events.is_empty());
    }

    #[test]
    fn canvas_does_not_consume_text_copy_without_focus() {
        let session = LayoutSession::blank("Demo", "Demo", [6000, 4000], false, 1251).unwrap();
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            events: vec![egui::Event::Copy],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let response = ui.allocate_response(egui::vec2(80., 40.), egui::Sense::click());
                assert!(!response.has_focus());
                assert!(
                    canvas_commands(ui, Language::English, &response, &session, None, None, true)
                        .unwrap()
                        .is_none()
                );
                assert!(
                    ui.input(|input| input.events.iter().any(|e| matches!(e, egui::Event::Copy)))
                );
            });
        });
    }

    #[test]
    fn canvas_clipboard_uses_destination_names_and_keeps_source_unchanged() {
        let source = LayoutSession::blank("SourceForm", "Source", [6000, 4000], false, 1251)
            .unwrap()
            .stage_structure(&StructureEdit::Add {
                kind: ToolboxControl::Label,
                name: "Label1".into(),
                position: [100, 100],
                size: [1000, 400],
            })
            .unwrap();
        let ctx = egui::Context::default();
        copy_to_clipboard(&ctx, &source, None, 0).unwrap();
        let clipboard = ctx
            .data(|d| d.get_temp::<Arc<ControlClipboard>>(clipboard_id()))
            .unwrap();
        let edit = paste_control(&source, &clipboard).unwrap();
        let destination = source.stage_structure(&edit).unwrap();
        assert_eq!(destination.preview().controls[1].name, "Label2");
        assert_eq!(destination.preview().controls[1].position, Some([300, 300]));
        assert_eq!(source.preview().controls.len(), 1);
    }

    #[test]
    fn snap_accumulates_small_drag_movements_without_rounding_drift() {
        let mut d = DragGesture::new(0, [0, 0]);
        for _ in 0..4 {
            assert_eq!(d.advance([10., -10.], Some(100)), [0, 0]);
        }
        assert_eq!(d.advance([10., -10.], Some(100)), [100, -100]);
        assert_eq!(d.advance([60., -60.], Some(100)), [100, -100]);
        assert_eq!(d.advance([-110., 110.], Some(100)), [0, 0]);
        let mut raw = DragGesture::new(0, [0, 0]);
        assert_eq!(raw.advance([0.3, -0.3], None), [0, 0]);
        assert_eq!(raw.advance([0.3, -0.3], None), [1, -1]);
        assert_eq!(grid_step(6), 212);
        assert_eq!(snap(-318., 212), -424);
    }

    #[test]
    fn fit_zoom_respects_canvas_and_zoom_limits() {
        let screen = egui::vec2(1024., 720.);
        assert_eq!(fit_zoom([150, 150], screen, 600.), 2.);
        let scale = fit_zoom([9000, 9000], screen, 600.);
        assert!(scale < 1.);
        assert!(600. * scale + 26. <= canvas_height(screen.y));
        assert_eq!(fit_zoom([100_000, 100_000], screen, 320.), 0.25);
    }

    #[test]
    fn resize_keeps_position_snaps_size_and_rejects_clipped_corner() {
        let bounds = egui::Rect::from_min_size(egui::pos2(10., 10.), egui::vec2(80., 30.));
        assert!(resize_handle(bounds, bounds).unwrap().contains(bounds.max));
        let clip = egui::Rect::from_min_max(bounds.min, egui::pos2(80., 35.));
        assert!(resize_handle(bounds, clip).is_none());
        let mut drag = DragGesture::resizing(0, [800, 400]);
        assert_eq!(
            drag.geometry(egui::vec2(160., 35.), Some(100), [100, 100], [800, 400]),
            Some(([100, 100], [1000, 400]))
        );
        assert_eq!(
            drag.geometry(egui::vec2(-2000., -2000.), None, [100, 100], [1000, 400]),
            Some(([100, 100], [1, 1]))
        );
    }

    #[test]
    fn canvas_selects_pages_and_moves_child_in_container_coordinates() {
        let session = LayoutSession::blank("Demo", "Demo", [6000, 4000], false, 1251)
            .unwrap()
            .stage_structure(&StructureEdit::Add {
                kind: ToolboxControl::MultiPage,
                name: "MultiPage1".into(),
                position: [100, 100],
                size: [3200, 2400],
            })
            .unwrap();
        let target = ContainerTarget {
            root: 0,
            page: Some(1),
        };
        let session = session
            .stage_nested(
                target,
                &NestedEdit::Structure(StructureEdit::Add {
                    kind: ToolboxControl::Label,
                    name: "Label1".into(),
                    position: [100, 100],
                    size: [1000, 400],
                }),
            )
            .unwrap();
        let data = session.container(0).unwrap();
        let mut state = NestedPanel::default();
        state.bind("MultiPage1");
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let rect = egui::Rect::from_min_size(egui::pos2(20., 20.), egui::vec2(320., 240.));
                let tabs = page_tabs(ui.painter(), rect, &data.page_labels);
                let hit = container_hit(ui.painter(), rect, data, 0.1, &state, tabs[1].center());
                assert_eq!(hit, ContainerHit::Page(1));
                state.select_hit(hit, false);
                let hit =
                    container_hit(ui.painter(), rect, data, 0.1, &state, egui::pos2(40., 50.));
                assert_eq!(hit, ContainerHit::Child(0));
                state.select_hit(hit, false);
                state.start_drag(data, 0, false);
                assert!(state.advance_drag(egui::vec2(74., 34.), Some(100)));
                let (actual, edits) = state.pending(&session, 0).unwrap();
                assert_eq!(actual, target);
                state.select_hit(ContainerHit::Page(0), true);
                assert_eq!(state.page, 1);
                let stage = session.stage_nested(actual, &edits[0]).unwrap();
                assert_eq!(
                    stage.nested_surface(target).unwrap().children[0]
                        .control
                        .position,
                    Some([200, 100])
                );
                assert_eq!(
                    session.nested_surface(target).unwrap().children[0]
                        .control
                        .position,
                    Some([100, 100])
                );
                state.start_drag(data, 0, true);
                assert!(state.advance_drag(egui::vec2(200., 100.), None));
                let (_, edits) = state.pending(&session, 0).unwrap();
                let resized = session.stage_nested(target, &edits[0]).unwrap();
                let child = &resized.nested_surface(target).unwrap().children[0].control;
                assert_eq!(child.position, Some([200, 100]));
                assert_eq!(child.size, Some([1200, 500]));
            });
        });
    }

    #[test]
    fn nested_inspector_tracks_page_drafts_and_renders_in_both_languages() {
        let session = LayoutSession::blank("Demo", "Demo", [6000, 4000], false, 1251)
            .unwrap()
            .stage_structure(&StructureEdit::Add {
                kind: ToolboxControl::MultiPage,
                name: "MultiPage1".into(),
                position: [100, 100],
                size: [3200, 2400],
            })
            .unwrap()
            .stage_nested(
                ContainerTarget {
                    root: 0,
                    page: Some(1),
                },
                &NestedEdit::Structure(StructureEdit::Add {
                    kind: ToolboxControl::Label,
                    name: "Label1".into(),
                    position: [100, 100],
                    size: [1000, 400],
                }),
            )
            .unwrap();
        let mut editor = Designer::for_workspace(Arc::new(session));
        editor.selected = Some(0);
        editor.nested = NestedPanel {
            root_name: "MultiPage1".into(),
            page: 1,
            selected: Some(0),
            draft: Some(NestedDraft {
                index: 0,
                geometry: [100, 100, 1000, 400],
                text: "Changed".into(),
                style: None,
            }),
            confirm_remove: false,
            drag: None,
        };
        let (target, edits) = editor
            .nested
            .pending(editor.session.as_deref().unwrap(), 0)
            .unwrap();
        assert_eq!(target.page, Some(1));
        assert_eq!(edits.len(), 1);
        assert!(matches!(edits[0], NestedEdit::Text { .. }));
        let ctx = egui::Context::default();
        for lang in [Language::Russian, Language::English] {
            let frame = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| editor.ui(ui, lang));
            });
            assert!(!frame.shapes.is_empty());
        }
    }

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
    #[test]
    fn embedded_designer_hands_verified_session_back_once_without_disk_output() {
        let session =
            Arc::new(LayoutSession::blank("Demo", "Пример", [6000, 4000], false, 1251).unwrap());
        let mut editor = Designer::for_workspace(session.clone());
        assert!(editor.workspace_mode);
        assert!(editor.output.is_empty());
        assert!(editor.take_ready().is_none());
        let staged = Arc::new(session.stage_code("Option Explicit\n' updated\n").unwrap());
        let (tx, rx) = mpsc::channel();
        editor.save_rx = Some(rx);
        tx.send(Ok(Staged {
            session: staged.clone(),
            selected: None,
            saved: false,
            committed: true,
        }))
        .unwrap();
        let ctx = egui::Context::default();
        for lang in [Language::Russian, Language::English] {
            let frame = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| editor.ui(ui, lang));
            });
            assert!(!frame.shapes.is_empty());
        }
        let ready = editor.take_ready().unwrap();
        assert_eq!(ready.code_body().unwrap(), staged.code_body().unwrap());
        assert!(editor.take_ready().is_none());
        assert!(!editor.saved);
        assert!(!editor.busy());
    }
}
