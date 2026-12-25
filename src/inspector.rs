use crate::{
    activity::loading::{self, Indicator},
    diff::Side,
    file_list::{FileStatus, CHANGE_ROWS, FILE_TEXT, WORKING_ROWS},
    git::{self, Change},
    menu,
    operations::Action,
    paint::*,
    rebase::{CommitAction, CommitEdit},
    sidebar::{section_title, HEADER_HEIGHT},
    workspace::Workspace,
};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Frame, Layout, Margin, Rect, RichText, Sense, Stroke,
    TextEdit, Ui,
};

mod file_menu;
pub(crate) use file_menu::open_in_desktop;

const UNSTAGED_FILES: &str = "Unstaged Files";
const STAGED_FILES: &str = "Staged Files";
const WORKING_FILES_MARGIN: Margin = Margin::symmetric(9, 0);
const COMMIT_MESSAGE_HEIGHT: f32 = 150.;
const EDIT_FIELDS: [&str; 2] = ["edit-commit-message", "edit-commit-description"];

pub(crate) struct MessageEdit {
    change: CommitEdit,
    title: String,
    body: String,
}

fn message_parts(message: &str) -> (&str, &str) {
    let (title, body) = message.split_once('\n').unwrap_or((message, ""));
    (
        title.trim_end_matches('\r'),
        body.strip_prefix("\r\n")
            .or_else(|| body.strip_prefix('\n'))
            .unwrap_or(body),
    )
}

fn card_date(date: &str) -> String {
    let parts: Vec<_> = date.split(['-', ' ', ':']).take(5).collect();
    if let [year, month, day, hour, minute] = parts.as_slice() {
        if let Ok(hour) = hour.parse::<u8>() {
            let period = if hour < 12 { "AM" } else { "PM" };
            return format!(
                "{month}/{day}/{year} @ {}:{minute} {period}",
                (hour + 11) % 12 + 1
            );
        }
    }
    date.to_owned()
}

impl Workspace {
    pub fn inspector(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(0., 0.);
        if self.repo.resolving_conflicts() {
            self.merge_inspector(ui);
            return;
        }
        if !self.selected.is_empty() {
            self.commit_details(ui);
            return;
        }
        self.working_inspector(ui);
    }

    pub(super) fn working_inspector(&mut self, ui: &mut Ui) {
        if self.repo.root.as_os_str().is_empty() {
            return;
        }
        self.working_header(ui);
        divider(ui);
        let reverting = self.repo.revert_head.is_some();
        if !self.repo.op.is_empty() && !reverting {
            let op = self.repo.op.clone();
            Frame::NONE
                .fill(mix(PANEL, AMBER, 0.09))
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.label(RichText::new(format!("Operation in progress · {op}")).color(AMBER));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().button_padding.y = 0.;
                        if op == "bisect" {
                            for (s, l, role) in [
                                ("good", "Good", Positive),
                                ("bad", "Bad", Negative),
                                ("skip", "Skip", Neutral),
                                ("reset", "Finish", Positive),
                            ] {
                                if ui.add(role.button(l)).clicked() {
                                    self.sequence(s);
                                }
                            }
                        } else {
                            if ui.add(Positive.button("Continue")).clicked() {
                                self.sequence("continue");
                            }
                            if ui.add(Neutral.button("Skip")).clicked() {
                                self.sequence("skip");
                            }
                            if ui.add(Negative.button("Abort")).clicked() {
                                self.sequence("abort");
                            }
                        }
                    });
                });
        }
        let unstaged: Vec<_> = self
            .repo
            .changes
            .iter()
            .filter(|f| f.unstaged() || f.conflict())
            .cloned()
            .collect();
        let staged: Vec<_> = self
            .repo
            .changes
            .iter()
            .filter(|f| f.staged())
            .cloned()
            .collect();
        if !reverting {
            self.commit_button(ui, staged.len());
        }
        self.commit_composer(ui);
        let height = ui.available_height();
        scroll::vertical(ui, "working-file-groups")
            .min_scrolled_height(0.)
            .show(ui, |ui| {
                let bottom = ui.cursor().top() + height;
                ui.add_space(12.);
                Frame::NONE
                    .inner_margin(WORKING_FILES_MARGIN)
                    .show(ui, |ui| self.prefs.working_files.controls(ui));
                let groups = (bottom - ui.cursor().top()).max(2. * HEADER_HEIGHT);
                let first = if self.folded.contains(UNSTAGED_FILES) {
                    HEADER_HEIGHT
                } else if self.folded.contains(STAGED_FILES) {
                    groups - HEADER_HEIGHT
                } else {
                    groups * 0.5
                };
                self.file_group(ui, false, &unstaged, first);
                self.file_group(ui, true, &staged, groups - first);
            });
    }

    pub(super) fn commit_composer(&mut self, ui: &mut Ui) {
        let controls_height = 45.;
        let height = (COMMIT_MESSAGE_HEIGHT + controls_height).min(ui.available_height() * 0.56);
        let editor_height = (height - controls_height).max(64.);
        egui::TopBottomPanel::bottom("commit-composer")
            .exact_height(height)
            .show_separator_line(false)
            .frame(Frame::NONE.inner_margin(Margin {
                top: 10,
                ..Margin::symmetric(10, 0)
            }))
            .show_inside(ui, |ui| {
                scroll::vertical(ui, "compose-scroll")
                    .min_scrolled_height(0.)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(4., 5.);
                        ui.horizontal(|ui| {
                            let (r, _) = frame(ui, vec2(17., 24.), Sense::hover());
                            glyph(ui.painter(), r.center(), "section-commit", 16., BRIGHT);
                            ui.label(
                                RichText::new("Commit")
                                    .color(BRIGHT)
                                    .font(section_font(14.)),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                self.commit_options(ui);
                            });
                        });
                        divider(ui);
                        let title = Self::commit_inputs(
                            ui,
                            editor_height,
                            ["commit-summary", "commit-description"],
                            &mut self.draft.title,
                            &mut self.draft.body,
                        );
                        if std::mem::take(&mut self.focus_message) {
                            title.request_focus();
                        }
                    });
            });
    }

    fn commit_options(&mut self, ui: &mut Ui) {
        let can_amend = !self.repo.head.is_empty()
            && !self.repo.resolving_conflicts()
            && self.repo.op != "cherry-pick";
        let mut amend = can_amend && self.draft.amend;
        let default = self.repo.identity.signing.effective;
        let mut sign = self.draft.signing_override.unwrap_or(default);
        let tip = if amend || sign {
            "Commit options (active)"
        } else {
            "Commit options"
        };
        let options = icon(ui, "settings", tip);
        menu::anchored(&options, |ui| {
            ui.spacing_mut().icon_spacing = 7.;
            let widgets = &mut ui.visuals_mut().widgets;
            widgets.inactive.bg_stroke = Stroke::new(1.0_f32, DIM);
            widgets.hovered = widgets.inactive;
            widgets.hovered.bg_stroke.color = ACCENT;
            widgets.active = widgets.hovered;
            if ui
                .add_enabled(
                    can_amend,
                    checkbox(&mut amend, menu::label("Amend previous commit")),
                )
                .changed()
            {
                self.draft.amend = amend;
                if amend && self.draft.title.is_empty() {
                    match git::git(
                        &self.repo.root,
                        &["log", "--no-show-signature", "-1", "--format=%s%x00%b"],
                    ) {
                        Ok(message) => {
                            let (title, body) = message.split_once('\0').unwrap_or((&message, ""));
                            self.draft.title = title.into();
                            self.draft.body = body.into();
                        }
                        Err(e) => self.report_error("Read previous commit", e),
                    }
                }
            }
            if ui
                .add(checkbox(&mut sign, menu::label("Sign this commit")))
                .changed()
            {
                self.draft.signing_override = (sign != default).then_some(sign);
            }
        });
        if amend || sign {
            let corner = options.rect.right_top() + vec2(-4., 4.);
            ui.painter()
                .circle(corner, 3.5, FOCUS_BLUE, Stroke::new(1.0_f32, PANEL));
        }
    }

    fn commit_button(&mut self, ui: &mut Ui, staged: usize) {
        egui::TopBottomPanel::bottom("commit-actions")
            .exact_height(60.)
            .show_separator_line(false)
            .frame(Frame::NONE.inner_margin(10))
            .show_inside(ui, |ui| {
                let has_message = !self.draft.title.trim().is_empty();
                let can = has_message
                    && (self.draft.amend || staged > 0)
                    && !self.repo.changes.iter().any(|f| f.conflict());
                let caption = self.commit_caption(staged);
                let size = vec2(ui.available_width(), 40.);
                let button = Positive
                    .button(RichText::new(caption).size(11.5))
                    .icon("commit", 15.)
                    .min_size(size)
                    .wrap_mode(egui::TextWrapMode::Truncate);
                if ui
                    .add_enabled(can, button)
                    .on_hover_text("Commit staged changes · ⌘↵")
                    .clicked()
                {
                    self.commit(false);
                }
            });
    }

    fn working_header(&mut self, ui: &mut Ui) {
        let (r, _) = frame(ui, vec2(ui.available_width(), 35.), Sense::hover());
        let trash = Rect::from_center_size(r.right_center() - vec2(19., 0.), vec2(19., 17.));
        let count = self.repo.changes.chunk_by(|a, b| a.path == b.path).count();
        if count > 0 {
            let button = button_at(ui, trash, ui.id().with("discard-all"));
            Negative.icon_at(ui, &button, "trash", 13.);
            button.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    ui.is_enabled(),
                    "Discard all changes",
                )
            });
            if button.on_hover_text("Discard all changes").clicked() {
                self.ask_discard_all();
            }
        }
        let area = r.shrink2(vec2(32., 0.));
        let p = ui.painter_at(area.intersect(ui.clip_rect()));
        let label = if r.width() < 235. {
            format!("{count} on")
        } else {
            format!(
                "{count} file change{} on",
                if count == 1 { "" } else { "s" }
            )
        };
        let label = p.layout_no_wrap(label, font(12.), BRIGHT);
        let mut job = egui::text::LayoutJob::simple_singleline(
            self.repo.current().to_owned(),
            font(12.),
            BRIGHT,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(
            (area.width() - label.size().x - 15.).max(1.),
        );
        let branch = p.layout_job(job);
        let left = area.center().x - (label.size().x + branch.size().x + 13.) / 2.;
        let chip = Rect::from_min_size(
            pos2(left + label.size().x + 5., r.center().y - 8.),
            vec2(branch.size().x + 8., 16.),
        );
        p.rect_filled(chip, 2., mix(PANEL, PALETTE[0], 0.43));
        p.galley(
            pos2(left, r.center().y - label.size().y / 2.),
            label,
            BRIGHT,
        );
        p.galley(chip.center() - branch.size() / 2., branch, BRIGHT);
    }

    pub(super) fn commit_caption(&self, staged: usize) -> String {
        if self.draft.title.trim().is_empty() {
            "Type a Message to Commit".into()
        } else if self.draft.amend {
            "Amend Previous Commit".into()
        } else if staged == 0 {
            "Stage Changes to Commit".into()
        } else {
            format!(
                "Commit Changes to {staged} File{}",
                if staged == 1 { "" } else { "s" }
            )
        }
    }

    fn commit_inputs(
        ui: &mut Ui,
        height: f32,
        ids: [&str; 2],
        summary: &mut String,
        description: &mut String,
    ) -> egui::Response {
        let field = Frame::NONE
            .fill(INPUT)
            .stroke(Stroke::new(0.7_f32, LINE))
            .corner_radius(3)
            .inner_margin(2)
            .outer_margin(Margin {
                top: 5,
                ..Margin::ZERO
            });
        let title_height = 30.;
        let body_height = (height - field.total_margin().sum().y - title_height).max(0.);
        let inputs = field.show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0., 0.);
            let counter = |ui: &Ui, value: &str| {
                let remaining = 72 - value.chars().count() as i64;
                let ink = if remaining < 0 { WARNING } else { DIM };
                let label = ui
                    .painter()
                    .layout_no_wrap(remaining.to_string(), font(14.), ink);
                (label, ink)
            };
            let (mut count, mut ink) = counter(ui, summary);
            // TextEdit's response excludes its margins. Keep the count in the right margin.
            let padding = 7.;
            let gap = 8.;
            let right = ui.available_rect_before_wrap().right() - padding;
            let margin = (count.size().x + gap + padding).ceil().max(37.);
            let title = ui.add_sized(
                [ui.available_width(), title_height],
                TextEdit::singleline(summary)
                    .id(egui::Id::new(ids[0]))
                    .font(font(15.))
                    .frame(false)
                    .hint_text(hint("Commit summary"))
                    .margin(Margin {
                        right: margin as i8,
                        ..Margin::symmetric(7, 5)
                    }),
            );
            if title.changed() {
                (count, ink) = counter(ui, summary);
                if count.size().x + gap + padding > margin {
                    ui.ctx().request_discard("Commit counter needs more space");
                }
            }
            let anchor = pos2(right, title.rect.center().y);
            let pos = Align2::RIGHT_CENTER.anchor_size(anchor, count.size()).min;
            ui.painter().galley(pos, count, ink);
            scroll::vertical(ui, "commit-description-scroll")
                .max_height(body_height)
                .min_scrolled_height(0.)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_sized(
                        [ui.available_width(), body_height],
                        TextEdit::multiline(description)
                            .id(egui::Id::new(ids[1]))
                            .desired_rows(2)
                            .frame(false)
                            .hint_text(hint("Description"))
                            .margin(Margin::symmetric(7, 5)),
                    );
                });
            title
        });
        inputs.inner
    }

    fn file_group(&mut self, ui: &mut Ui, staged: bool, files: &[Change], height: f32) {
        let name = if staged { STAGED_FILES } else { UNSTAGED_FILES };
        let label = if staged {
            "Unstage All Changes"
        } else {
            "Stage All Changes"
        };
        let role = if staged { Negative } else { Positive };
        let width = ui.available_width();
        let (r, _) = frame(ui, vec2(width, HEADER_HEIGHT), Sense::hover());
        if ui.rect_contains_pointer(r) {
            ui.painter().rect_filled(r, 0., HOVER);
        }
        line(ui.painter(), r.left_top(), r.right_top(), LINE);
        let button_text = if width >= 275. {
            RichText::new(label).size(11.2)
        } else if staged {
            RichText::new("−").font(icon_font(11.2))
        } else {
            RichText::new("+").font(icon_font(11.2))
        };
        let content = r.shrink2(vec2(12., 0.));
        let mut heading = r;
        let list = self.prefs.working_files;
        let id = egui::Id::new(("working-files", &self.repo.root, staged));
        if !files.is_empty() {
            let mut actions = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(content)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            actions.spacing_mut().button_padding = vec2(5.5, 1.);
            actions.spacing_mut().item_spacing.x = 3.;
            let all = actions.add(role.button(button_text).min_size(vec2(21., 19.)));
            heading.max.x = all.rect.left() - 3.;
            all.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, all.enabled(), label)
            });
            if all.on_hover_text(label).clicked() {
                self.stage_all(!staged);
            }
            if !self.folded.contains(name) {
                if let Some(button) = list.folder_button(
                    &mut actions,
                    id,
                    WORKING_ROWS,
                    files.iter().map(|f| f.path.as_path()),
                ) {
                    heading.max.x = button.rect.left() - 3.;
                }
            }
        }
        let toggle = button_at(ui, heading, ui.id().with(name));
        if toggle.clicked() && !self.folded.remove(name) {
            self.folded.insert(name.into());
        }
        let closed = self.folded.contains(name);
        let p = ui.painter_at(heading.intersect(ui.clip_rect()));
        let spinner = self.progress().and_then(|(indicator, elapsed)| {
            (indicator == Indicator::FileGroups && elapsed >= 1.).then_some(elapsed - 1.)
        });
        let reserved = if spinner.is_some() { 22. } else { 0. };
        let count = p.layout_no_wrap(format!("({})", files.len()), font(12.), ACCENT);
        let mut title_area = heading;
        title_area.min.x = content.left();
        title_area.max.x -= count.size().x + 4. + reserved;
        let icon = if staged {
            "section-staged-changes"
        } else {
            "section-changes"
        };
        let title = section_title(&p, title_area, !closed, icon, name);
        let count_rect =
            Align2::LEFT_CENTER.anchor_size(title.right_center() + vec2(4., 0.), count.size());
        p.galley(count_rect.min, count, ACCENT);
        if let Some(elapsed) = spinner {
            let x = (count_rect.right() + 13.).min(heading.right() - 9.);
            loading::rings(&p, pos2(x, heading.center().y), 16., elapsed);
        }
        toggle.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::CollapsingHeader,
                ui.is_enabled(),
                !closed,
                format!("{name} ({})", files.len()),
            )
        });
        toggle.on_hover_text(if closed {
            "Expand section"
        } else {
            "Collapse section"
        });
        if closed {
            return;
        }
        Frame::NONE
            .inner_margin(WORKING_FILES_MARGIN)
            .show(ui, |ui| {
                ui.set_height((height - HEADER_HEIGHT).max(0.));
                if files.is_empty() {
                    return;
                }
                list.show(
                    ui,
                    id,
                    files,
                    WORKING_ROWS,
                    |f| {
                        (
                            &f.path,
                            FileStatus::from_change(f, if staged { f.x } else { f.y }),
                        )
                    },
                    |ui, f, status| self.working_file_row(ui, f, status, staged),
                );
            });
    }

    fn working_file_row(&mut self, ui: &mut Ui, f: &Change, status: FileStatus, staged: bool) {
        let side = if staged { Side::Index } else { Side::Work };
        let selected = self
            .selected_file
            .as_ref()
            .is_some_and(|(file, s)| file.path == f.path && *s == side);
        let row = self
            .prefs
            .working_files
            .row(ui, &f.path, WORKING_ROWS, selected, status);
        let rect = Rect::from_center_size(row.rect.right_center() - vec2(15., 0.), vec2(24., 22.));
        let action = button_at(ui, rect, row.id.with("index"));
        let label = if staged { "Unstage file" } else { "Stage file" };
        if row.contains_pointer() || row.has_focus() || action.hovered() || action.has_focus() {
            let role = if staged { Negative } else { Positive };
            role.icon_at(ui, &action, if staged { "minus" } else { "plus" }, 14.);
        }
        action.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
        });
        if action.on_hover_text(label).clicked() || row.double_clicked() && !f.conflict() {
            self.stage(f, !staged);
        } else if row.clicked() {
            if f.conflict() {
                self.resolve(f.path.clone())
            } else {
                self.show_diff(f.clone(), side.clone())
            }
        }
        file_menu::context(&row, |ui| {
            if menu::item(ui, "Show changes") {
                self.show_diff(f.clone(), side.clone());
            }
            menu::separator(ui);
            if menu::item(ui, if staged { "Unstage file" } else { "Stage" }) {
                self.stage(f, !staged);
            }
            if f.conflict() && menu::item(ui, "Resolve conflict") {
                self.resolve(f.path.clone());
            }
            if !staged && !f.conflict() && menu::item(ui, "Discard changes") {
                self.ask_discard(f.clone());
            }
            if !f.conflict()
                && f.path.file_name().is_some_and(|name| name != ".gitignore")
                && menu::item(ui, "Add to .gitignore")
            {
                let path = f.path.to_string_lossy().into_owned();
                let mut pattern = String::from("/");
                for ch in path.chars() {
                    if matches!(ch, '*' | '?' | '[' | ' ' | '\\') {
                        pattern.push('\\');
                    }
                    pattern.push(ch);
                }
                self.submit(crate::operations::Form {
                    action: Action::Ignore,
                    values: [pattern, path, String::new()],
                    mode: 0,
                    flag: false,
                });
            }
            menu::separator(ui);
            self.file_actions(ui, f, &side);
        });
    }
    fn parent_link(&mut self, ui: &mut Ui, id: &str) {
        if ui
            .link(RichText::new(git::short(id)).monospace().size(11.))
            .on_hover_text(id)
            .clicked()
        {
            self.follow_commit(id);
        }
    }

    pub(crate) fn edit_message(&mut self, change: CommitEdit) {
        let (title, body) = message_parts(&change.plan.rows[0].message);
        self.message_edit = Some(MessageEdit {
            title: title.into(),
            body: body.into(),
            change,
        });
        self.prefs.right = true;
        self.ctx.memory_mut(|m| {
            for id in EDIT_FIELDS {
                m.data.remove::<egui::text_edit::TextEditState>(id.into());
            }
            m.request_focus(EDIT_FIELDS[0].into());
        });
    }

    pub(crate) fn update_message(&mut self) {
        let Some(edit) = &self.message_edit else {
            return;
        };
        if edit.title.trim().is_empty() {
            return;
        }
        if message_parts(&edit.change.plan.rows[0].message)
            == (edit.title.as_str(), edit.body.as_str())
        {
            self.message_edit = None;
            return;
        }
        let mut change = edit.change.clone();
        let message = &mut change.plan.rows[0].message;
        message.clone_from(&edit.title);
        if !edit.body.is_empty() {
            message.push_str("\n\n");
            message.push_str(&edit.body);
        }
        self.apply_commit_edit(change);
    }

    fn commit_message_card(&mut self, ui: &mut Ui, c: &git::Commit) {
        if let Some(edit) = &mut self.message_edit {
            Self::commit_inputs(ui, 104., EDIT_FIELDS, &mut edit.title, &mut edit.body);
            let cancel = if edit.change.select_depth == 0 {
                "Cancel Amend"
            } else {
                ui.label(format!(
                    "Updating this message will rebase {} commits.",
                    edit.change.plan.rows.len()
                ));
                "Cancel Reword"
            };
            let (save, cancel) = ui.columns(2, |cols| {
                let size = vec2(cols[0].available_width(), 30.);
                if edit.title.trim().is_empty() {
                    cols[0].disable();
                }
                let save = cols[0].add_sized(
                    size,
                    Positive
                        .button("Update Message")
                        .wrap_mode(egui::TextWrapMode::Wrap),
                );
                let cancel = cols[1].add_sized(
                    size,
                    Neutral.button(cancel).wrap_mode(egui::TextWrapMode::Wrap),
                );
                (save.clicked(), cancel.clicked())
            });
            if save {
                self.update_message();
            } else if cancel {
                self.message_edit = None;
            }
            return;
        }

        let editable = c.stash.is_none()
            && self.repo.can_edit_history()
            && (c.id == self.repo.head || {
                let history = self.repo.linear_history();
                history
                    .iter()
                    .position(|node| node.id == c.id)
                    .is_some_and(|depth| CommitAction::Reword.available(&history, depth))
            });
        let sense = if editable {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, card) = frame(ui, vec2(ui.available_width(), 134.), sense);
        let highlight =
            editable && ui.is_enabled() && (ui.rect_contains_pointer(rect) || card.has_focus());
        ui.painter().rect(
            rect,
            4.,
            INPUT,
            Stroke::new(0.7_f32, if highlight { FOCUS_BLUE } else { LINE }),
            egui::StrokeKind::Inside,
        );
        let mut contents = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(11.)));
        let text_clicked = scroll::vertical(&mut contents, ("commit-message-card", &c.id))
            .min_scrolled_height(0.)
            .auto_shrink([false, false])
            .show(&mut contents, |ui| {
                let title = ui.add(
                    egui::Label::new(RichText::new(&c.subject).size(16.).color(FILE_TEXT))
                        .wrap()
                        .selectable(true),
                );
                let body_clicked = !self.message.trim().is_empty()
                    && ui
                        .add(egui::Label::new(&self.message).wrap().selectable(true))
                        .clicked();
                title.clicked() || body_clicked
            })
            .inner;
        if editable {
            let label = CommitAction::Reword.label();
            card.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
            });
            if card.on_hover_text(label).clicked() || text_clicked {
                self.edit_commit(&c.id, CommitAction::Reword);
            }
        }
    }

    pub(super) fn commit_details(&mut self, ui: &mut Ui) {
        if self.multi.is_some() {
            self.multi_commit_details(ui);
            return;
        }
        let header_margin = Margin::symmetric(10, 4);
        let Some(c) = self.repo.commit(&self.selected).cloned() else {
            Frame::NONE.inner_margin(header_margin).show(ui, |ui| {
                ui.label("This commit is outside the loaded history.");
                if ui.add(Neutral.button("Open working tree")).clicked() {
                    self.select("");
                }
            });
            return;
        };
        Frame::NONE.inner_margin(header_margin).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(26.);
                ui.spacing_mut().item_spacing.x = 5.;
                if ui.available_width() >= 165. {
                    ui.label(
                        RichText::new(if c.stash.is_some() { "Stash" } else { "Commit" })
                            .size(12.)
                            .color(MUTED),
                    );
                }
                if link_button(ui, git::short(&c.id))
                    .on_hover_text(format!("Copy commit hash\n{}", c.id))
                    .clicked()
                {
                    ui.ctx().copy_text(c.id.clone());
                }
            });
        });
        divider(ui);
        scroll::vertical(ui, ("commit-summary", &c.id))
            .max_height((ui.available_height() - 100.).max(0.))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let margin = Margin {
                    bottom: 6,
                    ..Margin::same(10)
                };
                Frame::NONE.inner_margin(margin).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(6., 7.);
                    self.commit_message_card(ui, &c);
                    let inline_parent = ui.available_width() >= 245. && c.parents.len() == 1;
                    ui.add_space(10.);
                    ui.horizontal_top(|ui| {
                        let (r, response) = frame(ui, vec2(40., 40.), Sense::hover());
                        self.avatars.paint(ui.painter(), r, 4, &self.repo, Some(&c));
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Image,
                                ui.is_enabled(),
                                format!("Avatar for {}", c.author),
                            )
                        });
                        response.on_hover_text(&c.email);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.;
                            ui.horizontal(|ui| {
                                let name_width =
                                    ui.available_width() - if inline_parent { 97. } else { 0. };
                                ui.allocate_ui(vec2(name_width.max(24.), 18.), |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&c.author).size(15.).color(BRIGHT),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(format!("{} <{}>", c.author, c.email));
                                });
                                if inline_parent {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        self.parent_link(ui, &c.parents[0]);
                                        ui.label(RichText::new("Parent").size(11.).color(DIM));
                                    });
                                }
                            });
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "Authored {}",
                                        c.date.get(..16).unwrap_or(&c.date)
                                    ))
                                    .size(11.)
                                    .color(MUTED),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&c.date);
                        });
                    });
                    if let Some(verified) = &self.signature_verified {
                        ui.horizontal_wrapped(|ui| {
                            Frame::NONE
                                .fill(TOOLBAR)
                                .corner_radius(3)
                                .inner_margin(Margin::symmetric(6, 2))
                                .show(ui, |ui| {
                                    ui.label(RichText::new("Signed").size(11.).color(BRIGHT))
                                });
                            if verified.get() == Some(&true) {
                                ui.label(
                                    RichText::new("Signature verified").size(11.).color(GREEN),
                                );
                            }
                        });
                    }
                    if !inline_parent && !c.parents.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(if c.parents.len() == 1 {
                                    "Parent"
                                } else {
                                    "Parents"
                                })
                                .size(11.)
                                .color(DIM),
                            );
                            for id in &c.parents {
                                self.parent_link(ui, id);
                            }
                        });
                    }
                    ui.add_space(24.);
                    self.changed_file_counts(ui);
                });
            });
        self.commit_file_list(ui);
    }

    fn multi_commit_details(&mut self, ui: &mut Ui) {
        let count = self.multi.as_ref().unwrap().ids.len();
        Frame::NONE
            .inner_margin(Margin::symmetric(10, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(28.);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let actions = if ui.available_width() < 196. {
                            icon(ui, "chev", "Selected commit actions")
                        } else {
                            ui.add(Neutral.button(RichText::new("Actions ▾").font(icon_font(12.))))
                                .on_hover_text("Selected commit actions")
                        };
                        menu::anchored(&actions, |ui| self.selected_commit_actions(ui));
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 26.),
                            Layout::centered_and_justified(egui::Direction::LeftToRight),
                            |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!("{count} commits selected"))
                                            .size(12.5)
                                            .color(TEXT),
                                    )
                                    .truncate(),
                                );
                            },
                        );
                    });
                });
            });
        divider(ui);
        let mut chosen = None;
        Frame::NONE.inner_margin(10).show(ui, |ui| {
            let Some(group) = &self.multi else { return };
            let heading = if group.compares_pair() {
                "Viewing diff between 2 commits".into()
            } else if group.range.is_some() {
                format!("Viewing diff of {count} commits")
            } else {
                format!("Files changed in {count} commits")
            };
            ui.label(RichText::new(heading).size(16.).color(TEXT));
            ui.add_space(10.);
            ui.spacing_mut().item_spacing = vec2(6., 4.);
            let height = ((ui.available_height() - 75.) * 0.5).clamp(46., 248.);
            scroll::vertical(ui, "selected-commit-cards")
                .max_height(height)
                .min_scrolled_height(0.)
                .auto_shrink([false, true])
                .show_rows(ui, 44., count, |ui, rows| {
                    for i in rows {
                        let Some(c) = self.repo.commit(&group.ids[i]) else {
                            continue;
                        };
                        let (r, response) = frame(
                            ui,
                            vec2((ui.available_width() - 8.).max(1.), 44.),
                            Sense::click(),
                        );
                        let p = ui.painter_at(r);
                        p.rect_filled(
                            r,
                            0.,
                            if response.hovered() {
                                CONTROL_HOVER
                            } else {
                                egui::Color32::from_rgb(61, 65, 75)
                            },
                        );
                        let avatar =
                            Rect::from_center_size(r.left_center() + vec2(21., 0.), vec2(30., 30.));
                        self.avatars.paint(&p, avatar, 2, &self.repo, Some(c));
                        let left = r.left() + 42.;
                        let hash = p.layout_no_wrap(
                            c.id.get(..6).unwrap_or(&c.id).into(),
                            font(13.5),
                            BRIGHT,
                        );
                        let hash_pos = pos2(r.right() - hash.size().x - 8., r.top() + 5.);
                        let title = p.with_clip_rect(
                            Rect::from_min_max(
                                pos2(left, r.top()),
                                pos2(hash_pos.x - 6., r.bottom()),
                            )
                            .intersect(p.clip_rect()),
                        );
                        text(
                            &title,
                            pos2(left, r.top() + 6.),
                            Align2::LEFT_TOP,
                            &c.subject,
                            13.,
                            TEXT,
                        );
                        p.galley(hash_pos, hash, BRIGHT);
                        text(
                            &p,
                            pos2(left, r.top() + 25.),
                            Align2::LEFT_TOP,
                            &format!("{} by {}", card_date(&c.date), c.author),
                            10.5,
                            MUTED,
                        );
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                ui.is_enabled(),
                                &c.subject,
                            )
                        });
                        if response
                            .on_hover_text(format!("{}\n{}\n{}", c.subject, c.author, c.id))
                            .clicked()
                        {
                            chosen = Some(c.id.clone());
                        }
                    }
                });
            ui.add_space(16.);
            self.changed_file_counts(ui);
        });
        if let Some(id) = chosen {
            self.select(&id);
            self.jump = Some(id);
        }
        self.commit_file_list(ui);
    }

    fn changed_file_counts(&self, ui: &mut Ui) {
        let summary = ui.horizontal_wrapped(|ui| {
            for (status, count) in
                FileStatus::counts(self.details.iter().map(|f| FileStatus::from_change(f, f.x)))
            {
                let (r, _) = frame(ui, vec2(12., 16.), Sense::hover());
                status.paint(ui.painter(), r.center());
                ui.label(
                    RichText::new(format!("{count} {}", status.label()))
                        .color(TEXT)
                        .size(13.),
                );
            }
            if self.details.is_empty() {
                ui.label(RichText::new("No files changed").color(MUTED));
            }
        });
        if !self.stats.trim().is_empty() {
            summary.response.on_hover_text(self.stats.trim());
        }
    }

    pub(crate) fn commit_file_sides(&self) -> (Option<Side>, Option<Side>) {
        let side = match &self.multi {
            None => Some(Side::Commit(self.selected.clone())),
            Some(group) => group
                .range
                .as_ref()
                .map(|(a, b)| Side::Compare(a.clone(), b.clone())),
        };
        let untracked = self
            .repo
            .commit(&self.selected)
            .and_then(|c| c.stash)
            .and_then(|i| self.repo.stashes[i].untracked.as_ref())
            .map(|id| Side::Commit(id.clone()));
        (side, untracked)
    }

    fn commit_file_list(&mut self, ui: &mut Ui) {
        let id = egui::Id::new((
            "commit-files",
            &self.repo.root,
            &self.selected,
            self.multi.as_ref().map(|s| &s.ids),
        ));
        Frame::NONE
            .inner_margin(Margin::symmetric(9, 0))
            .show(ui, |ui| {
                let list = ui
                    .allocate_ui_with_layout(
                        vec2(ui.available_width(), 32.),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            self.prefs.commit_files.folder_button(
                                ui,
                                id,
                                CHANGE_ROWS,
                                self.details.iter().map(|f| f.path.as_path()),
                            );
                            self.prefs.commit_files.controls(ui)
                        },
                    )
                    .inner;
                divider(ui);
                ui.visuals_mut().widgets.inactive.bg_fill = BUTTON;
                let mut open_file = None;
                let mut context_file = None;
                let (side, untracked) = self.commit_file_sides();
                list.show(
                    ui,
                    id,
                    &self.details,
                    CHANGE_ROWS,
                    |f| (&f.path, FileStatus::from_change(f, f.x)),
                    |ui, f, status| {
                        let selected = self
                            .selected_file
                            .as_ref()
                            .is_some_and(|(file, _)| file.path == f.path);
                        let row = list.row(ui, &f.path, CHANGE_ROWS, selected, status);
                        let file_side = if f.x == '?' {
                            untracked.as_ref()
                        } else {
                            side.as_ref()
                        };
                        if row.secondary_clicked() || row.context_menu_opened() {
                            context_file = Some((row.clone(), f.clone(), file_side.cloned()));
                        }
                        if let Some(side) = file_side {
                            if row.clicked() {
                                open_file = Some((f.clone(), side.clone()));
                            }
                        } else if let Some(edits) =
                            self.multi.as_ref().and_then(|s| s.by_path.get(&f.path))
                        {
                            if let [(id, change)] = edits.as_slice() {
                                if row.clicked() {
                                    open_file = Some((change.clone(), Side::Commit(id.clone())));
                                }
                            } else {
                                menu::anchored(
                                    &row.on_hover_text("Choose a commit to view its changes"),
                                    |ui| {
                                        for (id, change) in edits {
                                            if let Some(c) = self.repo.commit(id) {
                                                if menu::item(
                                                    ui,
                                                    format!("{}  {}", git::short(id), c.subject),
                                                ) {
                                                    open_file = Some((
                                                        change.clone(),
                                                        Side::Commit(id.clone()),
                                                    ));
                                                }
                                            }
                                        }
                                    },
                                );
                            }
                        }
                    },
                );
                if let Some((file, side)) = open_file {
                    self.show_diff(file, side);
                }
                if let Some((row, file, side)) = context_file {
                    file_menu::context(&row, |ui| {
                        if let Some(side) = &side {
                            self.file_actions(ui, &file, side);
                        } else if let Some((id, change)) = self
                            .multi
                            .as_ref()
                            .and_then(|s| s.by_path.get(&file.path))
                            .and_then(|edits| {
                                edits
                                    .iter()
                                    .find(|(id, _)| id == &self.selected)
                                    .or(edits.first())
                            })
                            .cloned()
                        {
                            self.file_actions(ui, &change, &Side::Commit(id));
                        }
                    });
                }
            });
    }
}
