use super::*;
use crate::{
    code_editor::{GUTTER, LINE_NUMBER, TEXT_SELECTION},
    merge_lines::Source,
    syntax::ROW_HEIGHT,
};
use egui::StrokeKind;
const EDGE: [Color32; 2] = [
    Color32::from_rgb(74, 158, 188),
    Color32::from_rgb(236, 204, 84),
];
const BAND: [Color32; 2] = [Color32::from_rgb(40, 62, 73), Color32::from_rgb(80, 74, 47)];

fn source_pane(
    ui: &mut Ui,
    model: &LineMerge,
    side: usize,
    scroll: f32,
    selection: &mut SourceSelection,
) -> (Option<usize>, f32) {
    let Source { lines, columns, .. } = &model.sources[side];
    let char_width = ui.fonts(|f| f.glyph_width(&mono(12.), ' '));
    let width = ui
        .available_width()
        .max(GUTTER + *columns as f32 * char_width + 9.);
    let mut clicked = None;
    let scroll = scroll::both(ui, ("source-code", side))
        .auto_shrink([false, false])
        .vertical_scroll_offset(scroll)
        .show_rows(ui, ROW_HEIGHT, model.rows.len(), |ui, visible| {
            let clip = ui.clip_rect();
            selection.begin(ui, clip);
            ui.set_min_width(width);
            for n in visible {
                let row = &model.rows[n];
                let (r, _) = frame(ui, vec2(width, ROW_HEIGHT), Sense::hover());
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let p = ui.painter_at(r);
                let left = clip.left();
                let Some(i) = row.line[side] else {
                    if row.hunk.is_some_and(|index| {
                        let h = &model.hunks[index];
                        h.rows.start == n && h.sides[side].is_empty()
                    }) {
                        let response = button_at(
                            ui,
                            r.intersect(clip),
                            ui.id().with(("take-deletion", side, n)),
                        );
                        p.rect_filled(r, 0., BAND[side]);
                        text(
                            &p,
                            pos2(left + GUTTER, r.center().y),
                            Align2::LEFT_CENTER,
                            "Take deletion",
                            12.,
                            EDGE[side],
                        );
                        if response.clicked() {
                            clicked = Some(n);
                        }
                    }
                    continue;
                };
                if row.hunk.is_some() {
                    let selected = row.taken[side];
                    p.rect_filled(r, 0., BAND[side]);
                    p.rect_filled(
                        Rect::from_min_size(pos2(left, r.top()), vec2(3., ROW_HEIGHT)),
                        0.,
                        EDGE[side],
                    );
                    let center = pos2(left + GUTTER - 10., r.center().y);
                    if ui.rect_contains_pointer(r.intersect(clip)) {
                        p.circle_filled(center, 6., if selected { RED } else { GREEN });
                        glyph(
                            &p,
                            center,
                            if selected { "minus" } else { "plus" },
                            11.,
                            CANVAS,
                        );
                    } else {
                        let box_rect = Rect::from_center_size(center, vec2(10., 10.));
                        p.rect_filled(box_rect, 1., if selected { EDGE[side] } else { CANVAS });
                        p.rect_stroke(
                            box_rect,
                            1.,
                            Stroke::new(0.8_f32, if selected { EDGE[side] } else { DIM }),
                            StrokeKind::Inside,
                        );
                        if selected {
                            glyph(&p, center, "check", 10., CANVAS);
                        }
                    }
                }
                code(
                    &p,
                    pos2(left + GUTTER - 21., r.center().y),
                    Align2::RIGHT_CENTER,
                    &(i + 1).to_string(),
                    12.,
                    LINE_NUMBER,
                );
                let text_clip = Rect::from_min_max(pos2(left + GUTTER, r.top()), r.max);
                let origin = pos2(r.left() + GUTTER, r.top());
                let label = selection.line(
                    ui,
                    (i, side),
                    r.intersect(clip),
                    origin,
                    text_clip,
                    &lines[i],
                );
                if row.hunk.is_some() {
                    let selected = row.taken[side];
                    let action = label.interact(Sense::click()).on_hover_text(if selected {
                        "Remove this line"
                    } else {
                        "Take this line"
                    });
                    if action.hover_pos().is_some_and(|p| p.x < text_clip.left()) {
                        ui.ctx().set_cursor_icon(ACTION_CURSOR);
                    }
                    action.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::Checkbox,
                            ui.is_enabled(),
                            selected,
                            format!("Line {}", i + 1),
                        )
                    });
                    if selection.clicked(&action) {
                        clicked = Some(n);
                    }
                }
            }
            selection.copy(ui, |i| lines.get(i).map(|line| line.text.as_str()));
        });
    (clicked, scroll.state.offset.y)
}

fn output_editor(ui: &mut Ui, file: &mut Conflict, jump: bool) {
    let Some(output) = &mut file.text else {
        let label = match file
            .chosen
            .map(|s| if s == 0 { &file.ours } else { &file.theirs })
        {
            Some(None) => "This file will be deleted.",
            Some(Some(_)) => "The selected version will be saved.",
            None => "Choose the version to keep.",
        };
        Frame::NONE.inner_margin(9).show(ui, |ui| {
            ui.label(label);
        });
        return;
    };
    if file
        .editor
        .show_with_conflicts(ui, &file.path, output, file.lines.as_deref_mut(), jump)
    {
        file.chosen = None;
    }
}

fn navigation_button(ui: &mut Ui, up: bool) -> bool {
    let (r, _) = frame(ui, vec2(22., 20.), Sense::hover());
    let response = button_at(ui, r, egui::Id::new(("conflict-navigation", up)));
    let label = if up {
        "Previous conflict"
    } else {
        "Next conflict"
    };
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    Neutral.icon_at(ui, &response, if up { "chevron-up" } else { "chev" }, 12.);
    response.on_hover_text(label).clicked()
}

impl Workspace {
    pub fn conflict_editor(&mut self, ui: &mut Ui, file: &mut Conflict) -> bool {
        let mut back = false;
        let ready = file.text.is_some() || file.chosen.is_some() || file.ancestor.is_some();
        let save_key = ready
            && ui.is_enabled()
            && self.dialog.is_none()
            && !self.logs_open
            && self.ref_menu.is_none()
            && !ui.memory(|m| m.any_popup_open())
            && crate::shortcuts::take(ui.ctx(), egui::Modifiers::COMMAND, egui::Key::S);
        Frame::NONE
            .fill(PANEL)
            .inner_margin(Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    back = icon(ui, "back", "Back to graph").clicked();
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(ready, Positive.button("Save and stage result"))
                            .on_disabled_hover_text(
                                "Choose lines or keep the output for each conflict",
                            )
                            .clicked()
                            || save_key
                        {
                            if let Some(lines) = file.lines.as_ref().filter(|m| m.hunks.iter().any(|h| !h.reviewed)) {
                                let original = file.original.as_deref().and_then(version_text).unwrap_or_default();
                                let marked = lines.with_conflict_markers(file.text.as_deref().unwrap_or_default(), original);
                                let save = file.save(None);
                                let chunks = file.save(Some(marked.as_bytes()));
                                self.ask("You have unresolved conflicts. How would you like to proceed?",
                                    &[("Save Output", Positive), ("Create Conflict Chunks", Negative), ("Cancel", Neutral)],
                                    move |app, choice| app.task("Resolve conflict", RecordKind::None, false,
                                        if choice == "Save Output" { save } else { chunks }));
                            } else if file.text.is_none() && file.chosen.is_none() {
                                let save = file.save(file.ancestor.as_deref());
                                self.ask("You did not pick A or B. Would you like to save your ancestor?",
                                    &[("Save Ancestor", Negative), ("Cancel", Neutral)],
                                    move |app, _| app.task("Resolve conflict", RecordKind::None, false, save));
                            } else {
                                self.task("Resolve conflict", RecordKind::None, false, file.save(None));
                            }
                        }
                        if self.repo.stash_restore.is_some() {
                            self.abort_stash_button(ui, egui::Vec2::ZERO);
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(file.path.display().to_string())
                                        .color(BRIGHT)
                                        .strong(),
                                )
                                .truncate(),
                            );
                        });
                    });
                });
            });
        if back {
            return false;
        }
        divider(ui);
        ui.push_id(("merge-file", &self.repo.root, file.path.clone()), |ui| {
            ui.visuals_mut().clip_rect_margin = 0.;
            let jump = file
                .lines
                .as_mut()
                .is_some_and(|m| std::mem::take(&mut m.jump));
            let (rect, _) = frame(
                ui,
                vec2(
                    ui.available_width(),
                    ((ui.available_height() - 30.) * 0.5).floor(),
                ),
                Sense::hover(),
            );
            let mut versions = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            versions.set_clip_rect(rect.intersect(ui.clip_rect()));
            versions.spacing_mut().item_spacing.x = 1.;
            let raw = [file.ours.as_deref(), file.theirs.as_deref()];
            let values = raw.map(|v| v.and_then(version_text));
            let (mut take, mut click) = (None, None);
            let mut offsets = [0.; 2];
            let mut scroll = file.lines.as_ref().map_or(0., |m| m.scroll_y);
            versions.columns(2, |columns| {
                for (side, column) in columns.iter_mut().enumerate() {
                    column.spacing_mut().item_spacing = vec2(0., 0.);
                    let (name, action) = if side == 0 {
                        ("Current (ours)", "Use ours")
                    } else if self.repo.stash_restore.is_some() {
                        ("Stashed changes", "Use stash")
                    } else {
                        ("Incoming (theirs)", "Use theirs")
                    };
                    Frame::NONE
                        .fill(PANEL)
                        .inner_margin(Margin::symmetric(8, 3))
                        .show(column, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(name).color(EDGE[side]).strong());
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().button_padding.y = 0.;
                                    if ui
                                        .add(Positive.button(action))
                                        .on_hover_text("Use this entire version of the file")
                                        .clicked()
                                    {
                                        take = Some(side);
                                    }
                                });
                            });
                        });
                    column.visuals_mut().selection.bg_fill = TEXT_SELECTION;
                    if let Some(model) = &file.lines {
                        if jump {
                            if let Some(h) = model.hunks.get(model.active) {
                                scroll = (h.rows.start as f32 * ROW_HEIGHT
                                    - column.available_height() * 0.43)
                                    .max(0.);
                            }
                        }
                        let (row, offset) = source_pane(
                            column,
                            model,
                            side,
                            scroll,
                            &mut file.source_selection[side],
                        );
                        offsets[side] = offset;
                        if let Some(row) = row {
                            if raw[side].is_none() {
                                take = Some(side);
                            } else {
                                click = Some((row, side));
                            }
                        }
                        if raw[side].is_none() {
                            text(
                                column.painter(),
                                column.max_rect().center(),
                                Align2::CENTER_CENTER,
                                "File deleted",
                                13.,
                                DIM,
                            );
                        }
                    } else {
                        scroll::both(column, "source-file")
                            .auto_shrink([false, false])
                            .show(column, |ui| {
                                Frame::NONE.inner_margin(8).show(ui, |ui| {
                                    if let Some(v) = values[side] {
                                        ui.with_layout(
                                            Layout::top_down_justified(Align::Min),
                                            |ui| {
                                                ui.add(
                                                    egui::Label::new(
                                                        Language::for_path(&file.path).layout(v),
                                                    )
                                                    .extend()
                                                    .selectable(true),
                                                )
                                            },
                                        );
                                    } else {
                                        ui.label(if raw[side].is_none() {
                                            "File deleted"
                                        } else {
                                            "Binary or non-UTF-8 file"
                                        });
                                    }
                                });
                            });
                    }
                }
            });
            line(ui.painter(), rect.center_top(), rect.center_bottom(), LINE);
            let mut jump_output = jump;
            if let Some(model) = &mut file.lines {
                model.scroll_y = offsets
                    .into_iter()
                    .find(|y| (y - scroll).abs() > 0.01)
                    .unwrap_or(scroll);
                if let Some((row, side)) = click {
                    jump_output |= model.rows[row].hunk != Some(model.active);
                    model.toggle(
                        row,
                        side,
                        values.map(Option::unwrap_or_default),
                        file.text.get_or_insert_with(String::new),
                    );
                    file.chosen = None;
                }
            }
            if let Some(side) = take {
                file.chosen = Some(side);
                file.text = values[side].map(str::to_owned);
                if let Some(model) = &mut file.lines {
                    model.take_side(side);
                }
                jump_output = true;
            }
            let (bar, _) = frame(ui, vec2(ui.available_width(), 30.), Sense::hover());
            ui.painter().rect_filled(bar, 0., PANEL);
            line(ui.painter(), bar.left_top(), bar.right_top(), LINE);
            line(ui.painter(), bar.left_bottom(), bar.right_bottom(), LINE);
            text(
                ui.painter(),
                pos2(bar.left() + 8., bar.center().y),
                Align2::LEFT_CENTER,
                "Output",
                15.,
                TEXT,
            );
            if let Some(model) = file.lines.as_mut().filter(|m| !m.hunks.is_empty()) {
                let here = model.active;
                let count = model.hunks.len();
                let center = Rect::from_center_size(bar.center(), vec2(162., bar.height()));
                let mut nav = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(center)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                nav.spacing_mut().item_spacing.x = 6.;
                nav.label(
                    RichText::new(format!("conflict {} of {}", here + 1, count))
                        .size(12.)
                        .color(EDGE[0]),
                );
                for up in [true, false] {
                    if navigation_button(&mut nav, up) {
                        model.active = if up {
                            (here + count - 1) % count
                        } else {
                            (here + 1) % count
                        };
                        model.jump = true;
                    }
                }
                if !model.hunks[here].reviewed {
                    let mut review = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(bar.shrink2(vec2(9., 0.)))
                            .layout(Layout::right_to_left(Align::Center)),
                    );
                    review.spacing_mut().button_padding.y = 0.;
                    if review
                        .add(Positive.button("Keep output"))
                        .on_hover_text("Keep the displayed output for this conflict")
                        .clicked()
                    {
                        model.hunks[here].reviewed = true;
                    }
                }
            }
            output_editor(ui, file, jump_output);
        });
        true
    }
}
