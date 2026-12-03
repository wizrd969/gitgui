use super::{Diff, DiffTab, FileReport, Side};
use crate::{
    code_editor::{FileContents, LINE_NUMBER, TEXT_SELECTION},
    file_list::FileStatus,
    git::{self, RecordKind},
    operations::Done,
    paint::*,
    syntax::{Language, ROW_HEIGHT},
    workspace::Workspace,
};
use eframe::egui::{
    self, pos2, text::LayoutJob, vec2, Align, Align2, Color32, Frame, Layout, Margin, Rect,
    Response, RichText, Sense, Stroke, TextFormat, Ui,
};
use std::{collections::HashMap, ops::Range, path::Path, sync::Arc};

const ADDED: Color32 = Color32::from_rgb(44, 59, 47);
const REMOVED: Color32 = Color32::from_rgb(54, 38, 42);

#[derive(Clone, Copy)]
enum Row {
    Space,
    Header(usize),
    Code([Option<usize>; 2]),
}

struct Rows {
    lines: Vec<Row>,
    headers: Vec<usize>,
}

impl Rows {
    fn new(diff: &Diff, split: bool) -> Self {
        let mut lines = Vec::new();
        let mut headers = Vec::new();
        for (hunk, &(lo, hi)) in diff.hunks.iter().enumerate() {
            lines.push(Row::Space);
            if hunk > 0 {
                lines.push(Row::Space);
            }
            headers.push(lines.len());
            lines.push(Row::Header(hunk));
            let mut i = lo + 1;
            while i < hi {
                if split && diff.lines[i].starts_with(['-', '+']) {
                    let first = i;
                    while i < hi && diff.lines[i].starts_with('-') {
                        i += 1;
                    }
                    let added = i;
                    while i < hi && diff.lines[i].starts_with('+') {
                        i += 1;
                    }
                    for n in 0..(added - first).max(i - added) {
                        lines.push(Row::Code([
                            (first + n < added).then_some(first + n),
                            (added + n < i).then_some(added + n),
                        ]));
                    }
                } else {
                    lines.push(Row::Code([Some(i), split.then_some(i)]));
                    i += 1;
                }
            }
        }
        Self { lines, headers }
    }
}

pub(super) struct PatchLayout {
    jobs: Vec<LayoutJob>,
    old_context: HashMap<usize, LayoutJob>,
    modes: [Rows; 2],
    columns: usize,
}

impl PatchLayout {
    fn new(diff: &Diff, root: &Path) -> Self {
        let mut jobs = vec![LayoutJob::default(); diff.lines.len()];
        let mut old_context = HashMap::new();
        for before in [false, true] {
            let mut needed = diff
                .numbers
                .iter()
                .enumerate()
                .filter_map(|(i, &(old, new))| {
                    let number = if before { old } else { new };
                    number.map(|n| (i, n as usize))
                })
                .peekable();
            if needed.peek().is_none() {
                continue;
            }
            let language = Language::for_path(diff.source_path(before));
            let source = diff
                .source(root, before)
                .and_then(super::text_blob)
                .unwrap_or_default();
            // Start at the beginning of the snapshot to preserve multiline syntax across hunks.
            let mut document = language.lines(&source).enumerate();
            for (i, number) in needed {
                let text = diff.lines[i][1..].trim_end_matches('\r');
                let job = document
                    .find(|(n, _)| n + 1 == number)
                    .map(|(_, job)| job)
                    .filter(|job| job.text == text)
                    .unwrap_or_else(|| language.layout(text));
                if before && diff.numbers[i].1.is_some() {
                    if job != jobs[i] {
                        old_context.insert(i, job);
                    }
                } else {
                    jobs[i] = job;
                }
            }
        }
        let modes = [Rows::new(diff, false), Rows::new(diff, true)];
        for row in &modes[1].lines {
            if let Row::Code([Some(left), Some(right)]) = *row {
                if left != right {
                    let [a, b] = changed_text(&jobs[left].text, &jobs[right].text);
                    emphasize(&mut jobs[left], a, Color32::from_rgb(79, 48, 53));
                    emphasize(&mut jobs[right], b, Color32::from_rgb(55, 78, 56));
                }
            }
        }
        let columns = jobs
            .iter()
            .map(|j| j.text.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum())
            .max()
            .unwrap_or(0);
        Self {
            jobs,
            old_context,
            modes,
            columns,
        }
    }
}

fn changed_text(a: &str, b: &str) -> [Range<usize>; 2] {
    let prefix: usize = a
        .chars()
        .zip(b.chars())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum();
    let suffix: usize = a[prefix..]
        .chars()
        .rev()
        .zip(b[prefix..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum();
    [prefix..a.len() - suffix, prefix..b.len() - suffix]
}

fn emphasize(job: &mut LayoutJob, range: Range<usize>, background: Color32) {
    if range.is_empty() || range.len() == job.text.len() {
        return;
    }
    for part in std::mem::take(&mut job.sections) {
        let a = part.byte_range.start;
        let b = part.byte_range.end;
        let lo = range.start.clamp(a, b);
        let hi = range.end.clamp(a, b);
        for (bytes, highlighted) in [(a..lo, false), (lo..hi, true), (hi..b, false)] {
            if !bytes.is_empty() {
                let mut section = part.clone();
                section.byte_range = bytes;
                if highlighted {
                    section.format.background = background;
                }
                job.sections.push(section);
            }
        }
    }
}

fn tool_icon(ui: &mut Ui, kind: &str, label: &str, role: ButtonRole) -> Response {
    let (rect, _) = frame(ui, vec2(27., 21.), Sense::hover());
    let res = button_at(ui, rect, ui.layer_id().id.with(("file-viewer-tool", kind)));
    role.icon_at(ui, &res, kind, 14.);
    role.widget_info(&res, label);
    res.on_hover_text(label)
}

fn file_heading(ui: &mut Ui, diff: &Diff, controls: impl FnOnce(&mut Ui)) {
    Frame::NONE
        .fill(PANEL)
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(25.);
                let (icon_rect, _) = frame(ui, vec2(17., 18.), Sense::hover());
                FileStatus::from_change(&diff.file, diff.status())
                    .paint(ui.painter(), icon_rect.center());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    controls(ui);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let path = diff.file.path.to_string_lossy();
                        let name = diff
                            .file
                            .path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy();
                        let mut title = LayoutJob::default();
                        title.append(
                            path.strip_suffix(name.as_ref()).unwrap_or_default(),
                            0.,
                            TextFormat::simple(font(14.), DIM),
                        );
                        title.append(&name, 0., TextFormat::simple(font(14.), BRIGHT));
                        ui.add(egui::Label::new(title).truncate())
                            .on_hover_text(path);
                    });
                });
            });
        });
    divider(ui);
}

fn patch_summary(ui: &mut Ui, diff: &Diff) {
    let body = if diff.lines.is_empty() {
        "No changes to display.".into()
    } else {
        diff.lines.join("\n")
    };
    Frame::NONE
        .inner_margin(10)
        .show(ui, |ui| ui.monospace(body));
}

impl Workspace {
    pub(crate) fn diff_view(&mut self, ui: &mut Ui, diff: &mut Diff) -> bool {
        let key = egui::Id::new((&self.repo.root, &diff.file.path, &diff.side));
        ui.push_id(key, |ui| self.file_viewer(ui, diff)).inner
    }

    fn file_viewer(&mut self, ui: &mut Ui, diff: &mut Diff) -> bool {
        let mut keep = true;
        ui.visuals_mut().widgets.inactive.weak_bg_fill = CANVAS;
        file_heading(ui, diff, |ui| {
            if icon(ui, "x", "Close file viewer").clicked() {
                keep = false;
            }
            let utf8 = match &diff.tab {
                DiffTab::File(contents) => matches!(contents, FileContents::Text(..)),
                _ => diff.utf8 && !diff.hunks.is_empty(),
            };
            if utf8 {
                ui.label(RichText::new("UTF-8").size(10.).color(DIM));
                ui.add_space(8.);
            }
        });
        let mut tools = (None, None);
        Frame::NONE
            .inner_margin(Margin::symmetric(9, 6))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(3., 4.);
                ui.spacing_mut().button_padding = vec2(8., 2.);
                let compact = ui.available_width() < 640.;
                let file_view = matches!(diff.tab, DiffTab::File(_));
                ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() * 0.5 - 60.).max(0.));
                    if ui.add(Toggle(file_view).button("File View")).clicked() {
                        match diff.source(&self.repo.root, diff.status() == 'D') {
                            Ok(data) => diff.tab = DiffTab::File(FileContents::from_bytes(data)),
                            Err(e) => self.report_error("Open file", e),
                        }
                    }
                    if ui.add(Toggle(!file_view).button("Diff View")).clicked() {
                        diff.tab = DiffTab::Diff;
                    }
                    if !compact {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            tools = self.file_tools(ui, diff);
                        });
                    }
                });
                if compact {
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 21.),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            tools = self.file_tools(ui, diff);
                        },
                    );
                }
            });
        let (jump, report) = tools;
        if let Some(report) = report {
            if self.open_file_history(&diff.file, &diff.side, report) {
                return false;
            }
        }
        match &mut diff.tab {
            DiffTab::File(contents) => contents.show(ui, &diff.file.path),
            DiffTab::Diff if diff.hunks.is_empty() => patch_summary(ui, diff),
            DiffTab::Diff => self.patch_editor(ui, diff, jump),
        }
        keep
    }

    fn file_tools(&mut self, ui: &mut Ui, diff: &Diff) -> (Option<usize>, Option<FileReport>) {
        let jump = diff.patch_tools(ui, &mut self.split_diff);
        let history = ui.add(Neutral.button("History")).clicked();
        let blame = ui.add(Neutral.button("Blame")).clicked();
        (
            jump,
            history
                .then_some(FileReport::History)
                .or(blame.then_some(FileReport::Blame)),
        )
    }

    fn apply_selection(&mut self, diff: &Diff, hunk: Option<usize>) {
        let mut patch = diff.clone();
        if let Some(hunk) = hunk {
            patch.selected = diff.hunk_changes(hunk).collect();
        }
        self.task(
            "Apply selected lines",
            RecordKind::Index,
            false,
            move |root| patch.apply(root).map(Done::text),
        );
    }

    fn patch_editor(&mut self, ui: &mut Ui, diff: &mut Diff, jump: Option<usize>) {
        let staging = matches!(diff.side, Side::Work | Side::Index);
        if staging && !diff.selected.is_empty() {
            Frame::NONE
                .inner_margin(Margin::symmetric(9, 3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let n = diff.selected.len();
                        ui.label(
                            RichText::new(format!("{n} lines selected"))
                                .size(11.)
                                .color(MUTED),
                        );
                        ui.add_space(6.);
                        let (action, role) = if diff.side == Side::Work {
                            ("Stage selection", Positive)
                        } else {
                            ("Unstage selection", Negative)
                        };
                        if ui.add(role.button(action)).clicked() {
                            self.apply_selection(diff, None);
                        }
                        if ui.add(Neutral.button("Clear selection")).clicked() {
                            diff.selected.clear();
                        }
                    });
                });
        }

        let layout = diff.patch_layout(&self.repo.root);
        patch_rows(
            ui,
            diff,
            &layout,
            self.split_diff,
            jump,
            |ui, rect, diff, hunk| self.hunk_actions(ui, rect, diff, hunk, staging),
        );
    }
}

impl Diff {
    pub(super) fn patch_tools(&self, ui: &mut Ui, split: &mut bool) -> Option<usize> {
        if !matches!(self.tab, DiffTab::Diff) || self.hunks.is_empty() {
            return None;
        }
        let mut jump = None;
        if tool_icon(ui, "panel-left", "Side by side", Toggle(*split)).clicked() {
            *split = true;
            jump = Some(self.active_hunk);
        }
        if tool_icon(ui, "changes", "Unified diff", Toggle(!*split)).clicked() {
            *split = false;
            jump = Some(self.active_hunk);
        }
        ui.add_space(7.);
        let count = self.hunks.len();
        ui.add_enabled_ui(count > 1, |ui| {
            if tool_icon(ui, "down", "Next hunk", Neutral).clicked() {
                jump = Some((self.active_hunk + 1) % count);
            }
            if tool_icon(ui, "up", "Previous hunk", Neutral).clicked() {
                jump = Some((self.active_hunk + count - 1) % count);
            }
        });
        ui.add_space(7.);
        jump
    }

    fn patch_layout(&mut self, root: &Path) -> Arc<PatchLayout> {
        if let Some(layout) = &self.layout {
            return Arc::clone(layout);
        }
        let layout = Arc::new(PatchLayout::new(self, root));
        self.layout = Some(Arc::clone(&layout));
        layout
    }

    pub(crate) fn review(&mut self, ui: &mut Ui, root: &Path, split: &mut bool) {
        let key = egui::Id::new((root, &self.file.path, &self.side));
        ui.push_id(key, |ui| {
            let mut jump = None;
            file_heading(ui, self, |ui| jump = self.patch_tools(ui, split));
            self.review_rows(ui, root, *split, jump);
        });
    }

    pub(super) fn review_rows(
        &mut self,
        ui: &mut Ui,
        root: &Path,
        split: bool,
        jump: Option<usize>,
    ) {
        if self.hunks.is_empty() {
            patch_summary(ui, self);
        } else {
            let layout = self.patch_layout(root);
            patch_rows(ui, self, &layout, split, jump, |_, _, _, _| {});
        }
    }

    fn hunk_range(&self, hunk: usize) -> &str {
        let header = &self.lines[self.hunks[hunk].0];
        header.split_inclusive(" @@").next().unwrap_or(header)
    }
}

fn patch_rows(
    ui: &mut Ui,
    diff: &mut Diff,
    layout: &PatchLayout,
    split: bool,
    jump: Option<usize>,
    mut hunk_actions: impl FnMut(&mut Ui, Rect, &mut Diff, usize),
) {
    let rows = &layout.modes[usize::from(split)];
    let cols = if split { 2 } else { 1 };
    let width = ui.available_width();
    let pane_width = width / cols as f32;
    let char_width = ui.fonts(|f| f.glyph_width(&mono(12.), ' '));
    let gutter = if split { 48. } else { 78. };
    let overflow = (layout.columns as f32 * char_width + gutter + 12. - pane_width).max(0.);
    let mut area = scroll::both(ui, ("patch", split)).auto_shrink([false, false]);
    if let Some(hunk) = jump {
        diff.active_hunk = hunk;
        area =
            area.vertical_scroll_offset(rows.headers[hunk].saturating_sub(1) as f32 * ROW_HEIGHT);
    }
    ui.visuals_mut().clip_rect_margin = 0.;
    let shown = area.show_rows(ui, ROW_HEIGHT, rows.lines.len(), |ui, visible| {
        ui.visuals_mut().selection.bg_fill = TEXT_SELECTION;
        ui.spacing_mut().item_spacing = vec2(0., 0.);
        ui.set_min_width(width + overflow);
        let clip = ui.clip_rect();
        for (col, selection) in diff.text_selection.iter_mut().enumerate().take(cols) {
            let left = clip.left() + col as f32 * pane_width;
            selection.begin(
                ui,
                Rect::from_x_y_ranges(left..=left + pane_width, clip.y_range()),
            );
        }
        for row in visible {
            let (r, _) = frame(ui, vec2(width + overflow, ROW_HEIGHT), Sense::hover());
            if !ui.is_rect_visible(r) {
                continue;
            }
            match rows.lines[row] {
                Row::Space => {}
                Row::Header(hunk) => {
                    let rect = r.intersect(clip);
                    let p = ui.painter_at(rect);
                    p.hline(
                        rect.x_range(),
                        rect.bottom() - 0.5,
                        Stroke::new(0.8_f32, Color32::from_gray(75)),
                    );
                    code(
                        &p,
                        rect.left_center() + vec2(32., -1.),
                        Align2::LEFT_CENTER,
                        diff.hunk_range(hunk),
                        12.,
                        TEXT,
                    );
                    hunk_actions(ui, rect, diff, hunk);
                }
                Row::Code(indices) => {
                    for (col, index) in indices.into_iter().enumerate().take(cols) {
                        let left = clip.left() + col as f32 * pane_width;
                        let pane =
                            Rect::from_min_size(pos2(left, r.top()), vec2(pane_width, ROW_HEIGHT));
                        if split && col == 1 {
                            line(ui.painter(), pane.left_top(), pane.left_bottom(), LINE);
                        }
                        let Some(i) = index else { continue };
                        let (old, new) = diff.numbers[i];
                        let change_color = match (old, new) {
                            (None, Some(_)) => Some(ADDED),
                            (Some(_), None) => Some(REMOVED),
                            (None, None) => {
                                code(
                                    ui.painter(),
                                    pane.left_center() + vec2(gutter, 0.),
                                    Align2::LEFT_CENTER,
                                    &diff.lines[i],
                                    11.,
                                    DIM,
                                );
                                continue;
                            }
                            (Some(_), Some(_)) => None,
                        };
                        let p = ui.painter_at(pane);
                        let text_clip = Rect::from_min_max(pane.min + vec2(gutter, 0.), pane.max);
                        let selected = diff.selected.contains(&i);
                        if let Some(band) = change_color {
                            p.rect_filled(
                                text_clip,
                                0.,
                                if selected {
                                    mix(band, FOCUS_BLUE, 0.38)
                                } else {
                                    band
                                },
                            );
                        }
                        if !split {
                            if let Some(n) = old {
                                code(
                                    &p,
                                    pos2(left + 33., r.center().y),
                                    Align2::RIGHT_CENTER,
                                    &n.to_string(),
                                    12.,
                                    LINE_NUMBER,
                                );
                            }
                        }
                        let number = if split && col == 0 { old } else { new };
                        if let Some(n) = number {
                            code(
                                &p,
                                pos2(left + gutter - 10., r.center().y),
                                Align2::RIGHT_CENTER,
                                &n.to_string(),
                                12.,
                                LINE_NUMBER,
                            );
                        }
                        if selected {
                            glyph(
                                &p,
                                pos2(text_clip.left() - 6., r.center().y),
                                "check",
                                12.,
                                ACCENT,
                            );
                        }
                        let origin = pos2(r.left() + col as f32 * pane_width + gutter, r.top());
                        diff.text_selection[col].line(
                            ui,
                            (row, col),
                            pane,
                            origin,
                            text_clip,
                            if split && col == 0 {
                                layout.old_context.get(&i).unwrap_or(&layout.jobs[i])
                            } else {
                                &layout.jobs[i]
                            },
                        );
                    }
                }
            }
        }
        for (col, selection) in diff.text_selection.iter().enumerate().take(cols) {
            selection.copy(ui, |row| match rows.lines.get(row)? {
                Row::Code(indices) => {
                    let i = indices[col]?;
                    (diff.numbers[i] != (None, None)).then_some(layout.jobs[i].text.as_str())
                }
                _ => None,
            });
        }
    });
    let offset = shown.state.offset.y;
    if jump.is_none() && (offset - diff.scroll_y).abs() > 0.5 {
        let row = (offset / ROW_HEIGHT) as usize + 1;
        diff.active_hunk = rows
            .headers
            .partition_point(|h| *h <= row)
            .saturating_sub(1);
    }
    diff.scroll_y = offset;
}

impl Workspace {
    fn hunk_actions(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        diff: &mut Diff,
        hunk: usize,
        staging: bool,
    ) {
        if staging
            && button_at(ui, rect, ui.id().with(("select-hunk", hunk)))
                .on_hover_text("Select or deselect this hunk")
                .clicked()
        {
            let all = diff.hunk_changes(hunk).all(|i| diff.selected.contains(&i));
            for i in diff.hunk_changes(hunk).collect::<Vec<_>>() {
                if all {
                    diff.selected.remove(&i);
                } else {
                    diff.selected.insert(i);
                }
            }
        }
        let mut actions = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("hunk-actions", hunk))
                .max_rect(rect.shrink2(vec2(9., 0.)))
                .layout(Layout::right_to_left(Align::Center)),
        );
        actions.spacing_mut().item_spacing.x = 4.;
        actions.spacing_mut().interact_size.y = ROW_HEIGHT;
        actions.spacing_mut().button_padding = vec2(5., 0.);
        if !self.repo.bare
            && diff.status() == 'M'
            && diff.side != Side::Index
            && !diff.file.conflict()
            && actions.add(Negative.button("Revert Hunk")).clicked()
        {
            let patch = diff.content_patch(hunk);
            let target = self.repo.revert_head.clone();
            self.task("Revert hunk", git::RecordKind::None, false, move |root| {
                if let Some(target) = target {
                    git::verify_revert(root, &target)?;
                }
                git::console_output(
                    root,
                    &["apply", "--reverse", "--whitespace=nowarn", "-"],
                    Some(&patch),
                )
                .map(crate::operations::Done::text)
            });
        }
        if staging {
            let (label, role) = if diff.side == Side::Work {
                ("Stage Hunk", Positive)
            } else {
                ("Unstage Hunk", Negative)
            };
            if actions.add(role.button(label)).clicked() {
                self.apply_selection(diff, Some(hunk));
            }
        }
    }
}
