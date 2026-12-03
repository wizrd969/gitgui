use crate::{
    diff,
    merge_lines::LineMerge,
    paint::*,
    syntax::{Language, ROW_HEIGHT},
};
use eframe::egui::{
    self, pos2,
    text::{CCursor, LayoutJob},
    text_selection::{
        text_cursor_state::slice_char_range, visuals::paint_text_selection, CursorRange,
        TextCursorState,
    },
    vec2, Align2, Color32, Galley, Margin, Pos2, Rect, Response, Sense, Shape, Stroke, TextBuffer,
    TextEdit, Ui,
};
use std::{cmp::Ordering, path::Path, sync::Arc};

pub const GUTTER: f32 = 66.;
pub const LINE_NUMBER: Color32 = Color32::from_gray(133);
pub const TEXT_SELECTION: Color32 = Color32::from_rgb(48, 78, 117);
const OUTPUT_BAND: Color32 = Color32::from_rgb(66, 34, 71);
const OUTPUT_EDGE: Color32 = Color32::from_rgb(181, 46, 177);

#[derive(Clone)]
struct TextLayout {
    galley: Arc<Galley>,
    density: f32,
    starts: Vec<usize>,
}

#[derive(Default, Clone)]
pub struct CodeEditor {
    layout: Option<TextLayout>,
}

fn guides(p: &egui::Painter, origin: egui::Pos2, source: &str, char_width: f32) {
    let columns: usize = source
        .chars()
        .take_while(|c| matches!(c, ' ' | '\t'))
        .map(|c| if c == '\t' { 4 } else { 1 })
        .sum();
    for n in (0..columns).step_by(4) {
        let x = origin.x + char_width * n as f32;
        p.vline(
            x,
            origin.y..=origin.y + ROW_HEIGHT,
            Stroke::new(0.7_f32, Color32::from_gray(64)),
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct TextPosition {
    row: usize,
    column: usize,
}

impl TextPosition {
    fn column_on(self, row: usize) -> usize {
        match self.row.cmp(&row) {
            Ordering::Less => 0,
            Ordering::Equal => self.column,
            Ordering::Greater => usize::MAX,
        }
    }
}

#[derive(Clone, Copy)]
struct TextRange {
    anchor: TextPosition,
    head: TextPosition,
}

impl TextRange {
    fn on_row(self, row: usize, galley: &Galley) -> CursorRange {
        let cursor = |pos: TextPosition| galley.from_ccursor(CCursor::new(pos.column_on(row)));
        CursorRange {
            primary: cursor(self.head),
            secondary: cursor(self.anchor),
        }
    }
}

// Keep endpoints in source rows so layout gaps and the adjacent version never enter the clipboard.
#[derive(Clone, Copy, Default)]
pub struct SourceSelection {
    range: Option<TextRange>,
    dragging: bool,
}

impl SourceSelection {
    pub fn begin(&mut self, ui: &Ui, pane: Rect) {
        ui.input(|i| {
            if i.pointer.any_pressed() || !i.pointer.primary_down() && !i.pointer.primary_released()
            {
                self.dragging = false;
            }
            let extend =
                i.modifiers.shift && i.pointer.interact_pos().is_some_and(|p| pane.contains(p));
            if i.key_pressed(egui::Key::Escape) || i.pointer.any_pressed() && !extend {
                self.range = None;
            }
        });
    }

    pub fn line(
        &mut self,
        ui: &Ui,
        (row, side): (usize, usize),
        area: Rect,
        origin: Pos2,
        text_clip: Rect,
        job: &LayoutJob,
    ) -> Response {
        let id = ui.make_persistent_id(("source-line", side, row));
        let response = ui.interact(area, id, Sense::click_and_drag() - Sense::FOCUSABLE);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), &job.text)
        });
        let painter = ui.painter_at(text_clip);
        let mut galley = painter.layout_job(job.clone());
        let char_width = ui.fonts(|f| f.glyph_width(&mono(12.), ' '));
        guides(&painter, origin, &job.text, char_width);
        let cursor_at = |pos: Pos2| {
            if pos.x < text_clip.left() {
                galley.begin()
            } else {
                galley.cursor_from_pos(pos2(pos.x.min(area.right()), pos.y) - origin)
            }
        };
        let position = |column| TextPosition { row, column };
        if response.is_pointer_button_down_on() || response.clicked() {
            if let Some(press) = ui.input(|i| {
                i.pointer
                    .press_origin()
                    .filter(|_| i.pointer.primary_pressed())
            }) {
                let head = position(cursor_at(press).ccursor.index);
                let anchor = self
                    .range
                    .filter(|_| ui.input(|i| i.modifiers.shift))
                    .map_or(head, |r| r.anchor);
                self.range = Some(TextRange { anchor, head });
                self.dragging = true;
            }
        }
        if let Some(pos) = ui.ctx().pointer_interact_pos() {
            if response.double_clicked() || response.triple_clicked() {
                self.dragging = false;
                let mut word_or_line = TextCursorState::default();
                word_or_line.pointer_interaction(ui, &response, cursor_at(pos), &galley, false);
                self.range = word_or_line.char_range().map(|r| TextRange {
                    anchor: position(r.secondary.index),
                    head: position(r.primary.index),
                });
            } else if self.dragging && area.y_range().contains(pos.y) {
                if let Some(range) = &mut self.range {
                    range.head = position(cursor_at(pos).ccursor.index);
                }
            }
        }
        if let Some(range) = &mut self.range {
            let mut local = range.on_row(row, &galley);
            if range.head.row == row {
                let os = ui.ctx().os();
                ui.input(|i| {
                    for event in &i.events {
                        if local.on_event(os, event, &galley, id) {
                            range.head.column = local.primary.ccursor.index;
                            if !i.modifiers.shift || range.anchor.row == row {
                                range.anchor = position(local.secondary.ccursor.index);
                            }
                        }
                    }
                });
            }
            paint_text_selection(&mut galley, ui.visuals(), &local, None);
            if (range.anchor.row.min(range.head.row)..range.anchor.row.max(range.head.row))
                .contains(&row)
            {
                let end = origin + vec2(galley.size().x, 0.);
                painter.rect_filled(
                    Rect::from_min_size(end, vec2(char_width, ROW_HEIGHT)),
                    0.,
                    TEXT_SELECTION,
                );
            }
        }
        painter.galley(origin, galley, TEXT);
        response.on_hover_cursor(egui::CursorIcon::Text)
    }

    pub fn clicked(&self, response: &Response) -> bool {
        response.clicked() && (!self.dragging || self.range.is_none_or(|r| r.anchor == r.head))
    }

    pub fn copy<'a>(&self, ui: &Ui, line: impl Fn(usize) -> Option<&'a str>) {
        let Some(range) = self.range else { return };
        if !ui.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::Copy | egui::Event::Cut))
        }) {
            return;
        }
        let (start, end) = (range.anchor.min(range.head), range.anchor.max(range.head));
        let lines: Vec<_> = (start.row..=end.row)
            .filter_map(|row| {
                let text = line(row)?;
                Some(if start == end {
                    text
                } else {
                    slice_char_range(text, start.column_on(row)..end.column_on(row))
                })
            })
            .collect();
        ui.ctx().copy_text(lines.join("\n"));
    }
}

impl CodeEditor {
    pub fn show(&mut self, ui: &mut Ui, path: &Path, text: &mut dyn TextBuffer) {
        self.show_with_conflicts(ui, path, text, None, false);
    }

    pub fn show_with_conflicts(
        &mut self,
        ui: &mut Ui,
        path: &Path,
        output: &mut dyn TextBuffer,
        mut merge: Option<&mut LineMerge>,
        jump: bool,
    ) -> bool {
        let language = Language::for_path(path);
        let height = ui.available_height();
        let width = ui.available_width();
        let mut area = scroll::both(ui, ("code-scroll", path)).auto_shrink([false, false]);
        if jump {
            if let Some(h) = merge.as_deref().and_then(|m| m.hunks.get(m.active)) {
                let row = output.as_str()[..h.output.start]
                    .bytes()
                    .filter(|b| *b == b'\n')
                    .count();
                area =
                    area.vertical_scroll_offset((row as f32 * ROW_HEIGHT - height * 0.43).max(0.));
            }
        }
        area.show(ui, |ui| {
            ui.visuals_mut().selection.bg_fill = TEXT_SELECTION;
            let density = ui.ctx().pixels_per_point();
            let cache = &mut self.layout;
            let mut before = None;
            let mut layouter = |ui: &Ui, value: &str, _: f32| {
                if cache
                    .as_ref()
                    .is_none_or(|c| c.density != density || c.galley.text() != value)
                {
                    *cache = Some(TextLayout {
                        galley: ui.painter().layout_job(language.layout(value)),
                        starts: std::iter::once(0)
                            .chain(value.match_indices('\n').map(|(i, _)| i + 1))
                            .collect(),
                        density,
                    });
                }
                let galley = cache.as_ref().unwrap().galley.clone();
                before.get_or_insert_with(|| galley.clone());
                galley
            };
            let background = ui.painter().add(Shape::Noop);
            let edited = TextEdit::multiline(output)
                .id_salt(("code-text", path))
                .code_editor()
                .frame(false)
                .margin(Margin {
                    left: GUTTER as i8,
                    ..Margin::ZERO
                })
                .desired_width((width - GUTTER).max(1.))
                .min_size(vec2(width, height))
                .layouter(&mut layouter)
                .show(ui);
            if edited.response.changed() {
                if let (Some(model), Some(before)) = (merge.as_deref_mut(), before) {
                    model.edited(before.text(), output.as_str());
                }
            }
            let cache = self.layout.as_ref().unwrap();
            let output = output.as_str();
            let clip = ui.clip_rect();
            let origin = edited.galley_pos;
            let first = ((clip.top() - origin.y) / ROW_HEIGHT).floor().max(0.) as usize;
            let last = (((clip.bottom() - origin.y) / ROW_HEIGHT).ceil().max(0.) as usize)
                .min(cache.starts.len());
            let char_width = ui.fonts(|f| f.glyph_width(&mono(12.), ' '));
            let mut bands = Vec::new();
            let mut hunks = merge.iter().flat_map(|m| &m.hunks).peekable();
            let text_clip = Rect::from_min_max(pos2(clip.left() + GUTTER, clip.top()), clip.max);
            for i in first..last {
                let start = cache.starts[i];
                let end = cache.starts.get(i + 1).copied().unwrap_or(output.len());
                let top = origin.y + i as f32 * ROW_HEIGHT;
                let r = Rect::from_min_max(
                    pos2(clip.left(), top),
                    pos2(clip.right(), top + ROW_HEIGHT),
                );
                while hunks
                    .peek()
                    .is_some_and(|h| h.output.end <= start && h.output.start < start)
                {
                    hunks.next();
                }
                let hunk = hunks
                    .peek()
                    .filter(|h| h.output.start < end || h.output.start == start);
                let fill = if hunk.is_some() { OUTPUT_BAND } else { CANVAS };
                if let Some(h) = hunk {
                    let band = if h.output.is_empty() {
                        Rect::from_min_size(r.min, vec2(r.width(), 2.))
                    } else {
                        r
                    };
                    bands.push(Shape::rect_filled(band, 0., OUTPUT_BAND));
                    bands.push(Shape::rect_filled(
                        Rect::from_min_size(r.min, vec2(3., band.height())),
                        0.,
                        OUTPUT_EDGE,
                    ));
                }
                ui.painter().rect_filled(
                    Rect::from_min_size(r.min + vec2(3., 0.), vec2(GUTTER - 3., ROW_HEIGHT)),
                    0.,
                    fill,
                );
                code(
                    ui.painter(),
                    pos2(clip.left() + GUTTER - 21., r.center().y),
                    Align2::RIGHT_CENTER,
                    &(i + 1).to_string(),
                    12.,
                    LINE_NUMBER,
                );
                guides(
                    &ui.painter_at(text_clip),
                    pos2(origin.x, top),
                    &output[start..end],
                    char_width,
                );
            }
            ui.painter().set(background, Shape::Vec(bands));
            edited.response.changed()
        })
        .inner
    }
}

#[derive(Clone)]
pub enum FileContents {
    Text(String, CodeEditor),
    Message(String),
}

impl FileContents {
    pub fn from_bytes(data: Vec<u8>) -> Self {
        match diff::text_blob(data) {
            Ok(text) => Self::Text(text, CodeEditor::default()),
            Err(message) => Self::Message(message),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, path: &Path) {
        match self {
            Self::Text(text, editor) => editor.show(ui, path, &mut text.as_str()),
            Self::Message(message) => {
                egui::Frame::NONE
                    .inner_margin(9)
                    .show(ui, |ui| ui.label(message.as_str()));
            }
        }
    }
}
