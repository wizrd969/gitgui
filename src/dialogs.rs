mod actions;
mod editor;
mod picker;
pub use picker::Picker;
pub(crate) mod prompt;
mod remote;

use crate::{
    activity::{notification::Operation, LOGS_TITLE},
    git::{self, RecordKind as R},
    operations::{Action, Form, ACTIONS},
    paint::*,
    workspace::{BranchEdit, Dialog, OpenIn, Workspace, BRANCH_NAME_FIELD},
};
use eframe::egui::{
    self, vec2, Align, Color32, Frame, Key, Layout, Margin, RichText, TextEdit, Ui,
};
use std::path::PathBuf;

fn pick_dir() -> Option<PathBuf> {
    rfd::FileDialog::new().pick_folder()
}
fn dialog_button(ui: &mut Ui, label: &str, role: ButtonRole) -> bool {
    ui.add(role.button(label).min_size(vec2(62., 28.)))
        .clicked()
}
fn repository_button(ui: &mut Ui, label: &str, symbol: &'static str) -> bool {
    ui.add(
        Neutral
            .button(label)
            .icon(symbol, 16.)
            .min_size(vec2(80., 28.)),
    )
    .clicked()
}
fn info(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).color(MUTED).size(12.));
}
fn modal(
    ctx: &egui::Context,
    title: &str,
    width: f32,
    open: &mut bool,
    body: impl FnOnce(&mut Ui),
) {
    let id = egui::Id::new("main-dialog");
    let screen = ctx.screen_rect();
    let dialog = egui::Modal::new(id)
        .backdrop_color(Color32::from_black_alpha(128))
        .frame(
            Frame::NONE
                .fill(PANEL)
                .corner_radius(8)
                .stroke((1., LINE))
                .shadow(ctx.style().visuals.window_shadow),
        )
        .show(ctx, |ui| {
            ui.set_width(width.min((screen.width() - 24.).max(1.)));
            ui.spacing_mut().item_spacing.y = 0.;
            Frame::NONE
                .fill(TOOLBAR)
                .corner_radius(egui::CornerRadius {
                    nw: 7,
                    ne: 7,
                    ..Default::default()
                })
                .inner_margin(Margin::symmetric(16, 7))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.heading(RichText::new(title).font(bold_font(16.)).color(BRIGHT));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon(ui, "x", "Close dialog").clicked() {
                                *open = false;
                            }
                        });
                    });
                });
            divider(ui);
            Frame::NONE
                .inner_margin(Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 5.;
                    ui.set_max_height((screen.height() - 96.).max(1.));
                    scroll::vertical(ui, title)
                        .auto_shrink([false, true])
                        .show(ui, body);
                });
        });
    if dialog.response.rect.center().distance(screen.center()) > 1. {
        ctx.request_discard("Center the measured dialog");
    }
    if dialog.is_top_modal
        && !dialog.any_popup_open
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
    {
        *open = false;
    }
}
fn form_options(ui: &mut Ui, form: &mut Form) {
    let spec = form.action.spec();
    if !spec.modes.is_empty() {
        combo_box("mode")
            .selected_text(spec.modes[form.mode])
            .width(ui.available_width())
            .show_menu(ui, |ui| {
                for (i, opt) in spec.modes.iter().enumerate() {
                    ui.selectable_value(&mut form.mode, i, *opt)
                        .on_hover_cursor(ACTION_CURSOR);
                }
            })
            .response
            .on_hover_cursor(ACTION_CURSOR);
    }
    if !spec.flag.is_empty() && !matches!(form.action, Action::Pick | Action::Revert) {
        ui.add(checkbox(&mut form.flag, spec.flag));
    }
}
impl BranchEdit {
    fn show(&mut self, ctx: &egui::Context, app: &mut Workspace) -> bool {
        let busy = app.busy();
        let mut open = true;
        let mut submit = false;
        let mut cancel = false;
        modal(ctx, Action::Branch.spec().title, 440., &mut open, |ui| {
            if busy {
                ui.disable();
            }
            let caption = ui.label(RichText::new("Branch name").font(bold_font(14.)));
            let input = ui
                .add(
                    TextEdit::singleline(&mut self.name)
                        .id(BRANCH_NAME_FIELD.into())
                        .hint_text(hint("feature/my-branch"))
                        .desired_width(f32::INFINITY)
                        .min_size(vec2(0., 28.))
                        .vertical_align(Align::Center),
                )
                .labelled_by(caption.id);
            if input.changed() {
                self.error = None;
            }
            let ready = !self.name.trim().is_empty();
            let enter = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if !ui.is_sizing_pass() && (std::mem::take(&mut self.focus) || enter && !ready) {
                input.request_focus();
            }
            if let Some(error) = &self.error {
                ui.colored_label(RED, error);
            }
            let mut source = format!("From {}", git::short(&self.base));
            if let Some(commit) = app.repo.commit(&self.base) {
                source.push_str(" · ");
                source.push_str(&commit.subject);
            }
            ui.add(egui::Label::new(RichText::new(source).color(MUTED).size(12.)).truncate());
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                let label = if app.repo.bare {
                    "Create"
                } else {
                    "Create and check out"
                };
                let button = Positive.button(label).min_size(vec2(72., 28.));
                submit = ui.add_enabled(ready, button).clicked() || ready && enter;
                cancel = dialog_button(ui, "Cancel", Neutral);
            });
        });
        if open && !cancel && submit && !busy {
            app.submit(Form {
                action: Action::Branch,
                values: [self.name.trim().into(), self.base.clone(), String::new()],
                mode: 0,
                flag: !app.repo.bare,
            });
        }
        // Keep the draft until Git succeeds, so a failed checkout can be retried.
        busy || open && !cancel
    }
}
impl Workspace {
    fn identity_scope(&mut self, ui: &mut Ui, form: &mut Form) {
        if self.repo.root.as_os_str().is_empty() {
            return;
        }
        let mut global = form.flag;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            ui.spacing_mut().button_padding.x = 17.5;
            for (is_global, label) in [(false, "This repository"), (true, "Global defaults")] {
                let tab = Toggle(form.flag == is_global)
                    .button(RichText::new(label).size(14.))
                    .min_size(vec2(0., 26.));
                if ui.add(tab).clicked() {
                    global = is_global;
                }
            }
        });
        if global != form.flag {
            match Form::identity(&self.repo.root, global) {
                Ok(scoped) => *form = scoped,
                Err(error) => self.report_error("Read Git configuration", error),
            }
        }
        ui.add_space(5.);
    }

    pub fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.dialog.take() else {
            return;
        };
        let mut open = true;
        let mut stay = true;
        match d {
            Dialog::Prompt(prompt) => return prompt.show(ctx, self),
            Dialog::CreateBranch(ref mut edit) => stay = edit.show(ctx, self),
            Dialog::EditFile(ref mut editor) => stay = self.editor_dialog(ctx, editor),
            Dialog::Drop(ref mut target) => {
                modal(ctx, "History actions", 510., &mut open, |ui| {
                    if self.drop_dialog(ui, target) {
                        stay = false
                    }
                });
            }
            Dialog::Remote(ref mut form) => {
                if remote::remote_dialog(ctx, form, &mut open, self.busy()) {
                    let operation =
                        Operation::Git(Action::AddRemote, form.target.values[0].trim().into());
                    let form = form.clone();
                    self.task(operation, R::None, false, move |root| form.run(root));
                }
            }
            Dialog::ChooseBranchToDelete => {
                modal(
                    ctx,
                    "Choose a local branch to delete",
                    510.,
                    &mut open,
                    |ui| {
                        scroll::vertical(ui, "branches")
                            .max_height(300.)
                            .show(ui, |ui| {
                                let mut branches = self
                                    .repo
                                    .refs
                                    .iter()
                                    .filter(|r| {
                                        r.kind == git::RefType::Branch
                                            && !r.checked_out
                                            && r.label != self.repo.branch
                                    })
                                    .peekable();
                                if branches.peek().is_none() {
                                    info(ui, "No local branches available to delete.");
                                }
                                if let Some(r) = branches
                                    .find(|r| ui.selectable_label(false, &r.label).clicked())
                                {
                                    let full = r.full.clone();
                                    self.form(Action::DeleteBranch, Some(&full));
                                    stay = false;
                                }
                            });
                        if dialog_button(ui, "Cancel", Neutral) {
                            stay = false;
                        }
                    },
                );
            }
            Dialog::Form(ref mut form) => {
                let spec = form.action.spec();
                let mut submit = false;
                let mut cancel = false;
                let title = if form.action == Action::Identity {
                    "Git configuration"
                } else {
                    spec.title
                };
                modal(ctx, title, 510., &mut open, |ui| {
                    ui.add_space(3.);
                    if form.action == Action::Identity {
                        self.identity_scope(ui, form);
                    }
                    for (i, label) in spec.fields.iter().enumerate() {
                        ui.label(RichText::new(*label).color(MUTED).size(12.));
                        ui.horizontal(|ui| {
                            let folder = matches!(
                                (form.action, i),
                                (Action::Init | Action::Worktree | Action::RemoveWorktree, 0)
                                    | (Action::Clone, 0 | 1)
                                    | (Action::Submodule | Action::EditRemote, 1)
                            ) || (form.action == Action::Submodule && i == 0);
                            let file = i == 0
                                && matches!(
                                    form.action,
                                    Action::ApplyPatch | Action::ExportPatch | Action::ExportRange
                                );
                            let width =
                                ui.available_width() - if folder || file { 32. } else { 0. };
                            ui.add_sized(
                                [width, 27.],
                                TextEdit::singleline(&mut form.values[i]).id_salt((
                                    "form-field",
                                    form.action as u32,
                                    i,
                                )),
                            );
                            if (file || folder) && icon(ui, "folder", "Choose a path").clicked() {
                                let path = if folder {
                                    pick_dir()
                                } else if form.action == Action::ApplyPatch {
                                    rfd::FileDialog::new().pick_file()
                                } else {
                                    rfd::FileDialog::new()
                                        .set_file_name("changes.patch")
                                        .save_file()
                                };
                                if let Some(p) = path {
                                    form.values[i] = p.display().to_string();
                                }
                            }
                        });
                        ui.add_space(4.);
                    }
                    form_options(ui, form);
                    if form.action == Action::Reset && form.mode == 2 {
                        ui.colored_label(
                            AMBER,
                            "This will overwrite staged and unstaged changes in tracked files.",
                        );
                    }
                    if matches!(
                        form.action,
                        Action::Pull | Action::FastForwardBranch | Action::Push
                    ) {
                        let name = form.values[2]
                            .strip_prefix("refs/heads/")
                            .unwrap_or("the current branch");
                        match form.action {
                        Action::FastForwardBranch => info(ui, &format!("Fast-forward {name} from the remote branch. Your checkout stays on {}.", self.repo.current())),
                        Action::Push => info(ui, &format!("Push {name} to the specified remote branch.")),
                        _ => info(ui, &format!("Pull the remote branch into {name}.")),
                    }
                    }
                    if form.action == Action::Identity {
                        let setting = &mut form.values[2];
                        let mut sign = setting.parse().unwrap_or(form.mode != 0);
                        if ui
                            .add(checkbox(&mut sign, "Sign commits by default"))
                            .changed()
                        {
                            *setting = sign.to_string();
                        }
                        if form.flag {
                            info(ui, "Repositories can override these defaults.");
                        } else if setting.is_empty() {
                            info(ui, "Commit signing uses the global default.");
                        } else if ui
                            .add(Neutral.button("Use global signing default"))
                            .clicked()
                        {
                            setting.clear();
                        }
                    }
                    if form.action == Action::RebasePlan {
                        info(
                            ui,
                            "In the next step you can reorder, reword, combine, or drop commits.",
                        );
                    }
                    if form.action == Action::Revert && !self.repo.changes.is_empty() {
                        info(
                            ui,
                            "Your local changes will be saved in a stash before the revert.",
                        );
                    }
                    ui.add_space(8.);
                    ui.horizontal(|ui| {
                        use Action::*;
                        let (label, role) = match form.action {
                            Identity | EditRemote | Upstream | ExportPatch | ExportRange => {
                                ("Save", Positive)
                            }
                            EditFile | Browse => ("Open", Neutral),
                            RebasePlan => ("Open plan", Neutral),
                            Compare => ("Compare", Neutral),
                            DeleteTag | DropStash | Pick | Revert => ("Select", Neutral),
                            DeleteRemote | RemoveWorktree => ("Remove", Negative),
                            Push if form.mode == 1 => ("Push", Negative),
                            Push => ("Push", Positive),
                            Pull | FastForwardBranch => ("Pull", Positive),
                            Clone => ("Clone", Positive),
                            Init | Tag | AnnotatedTag | Worktree => ("Create", Positive),
                            RenameBranch | RenameRemote => ("Rename", Positive),
                            Stash => ("Stash", Positive),
                            Pop => ("Pop Stash", Positive),
                            ApplyStash => ("Apply Stash", Positive),
                            Reset => ("Reset", Negative),
                            Merge => ("Merge", Positive),
                            Rebase => ("Start Rebase", Positive),
                            ApplyPatch => ("Apply Patch", Positive),
                            FlowStart | Bisect => ("Start", Positive),
                            FlowFinish => ("Finish", Positive),
                            DeleteBranch | DeleteRemoteBranch => (spec.title, Negative),
                            Checkout | LogRef | Fsck | Ignore => (spec.title, Neutral),
                            _ => (spec.title, Positive),
                        };
                        submit = dialog_button(ui, label, role);
                        cancel = dialog_button(ui, "Cancel", Neutral);
                    });
                });
                if cancel {
                    stay = false
                }
                if submit {
                    let f = form.clone();
                    stay = false;
                    match f.action {
                        Action::Identity => {
                            if let Err(e) = self.save_identity(&f) {
                                self.report_error("Save Git configuration", e);
                                stay = true;
                            }
                        }
                        Action::EditFile => {
                            self.edit_file(PathBuf::from(f.values[0].trim()));
                        }
                        Action::Browse => self.browse_revision(&f.values[0]),
                        _ => self.submit(f),
                    }
                }
            }
            Dialog::Library { ref mut focus_row } => {
                modal(ctx, "Repositories", 552., &mut open, |ui| {
                    ui.add_space(4.);
                    ui.horizontal_wrapped(|ui| {
                        if repository_button(ui, "Open", "folder") {
                            if let Some(path) = pick_dir() {
                                self.open(&path, OpenIn::NewTab);
                                stay = false;
                            }
                        }
                        if repository_button(ui, "Clone", "copy") {
                            self.form(Action::Clone, None);
                            stay = false;
                        }
                        if repository_button(ui, "Create", "plus") {
                            self.form(Action::Init, None);
                            stay = false;
                        }
                    });
                    let mut paths = self.prefs.recent.clone();
                    for p in &self.prefs.tabs {
                        if !paths.contains(p) {
                            paths.push(p.clone());
                        }
                    }
                    if paths.is_empty() {
                        return;
                    }
                    ui.add_space(8.);
                    divider(ui);
                    ui.add_space(5.);
                    scroll::vertical(ui, "recent-repositories")
                        .max_height(355.)
                        .show(ui, |ui| {
                            let target = focus_row.take_if(|_| !ui.is_sizing_pass());
                            let arrow =
                                |key| crate::shortcuts::take(ctx, egui::Modifiers::NONE, key);
                            for (i, path) in paths.iter().enumerate() {
                                if target == Some(i) {
                                    ui.memory_mut(|m| m.request_focus(ui.next_auto_id()));
                                }
                                let name = ui.add(egui::Button::new(git::name(path)).frame(false));
                                let location = ui.label(
                                    RichText::new(path.display().to_string())
                                        .color(DIM)
                                        .monospace()
                                        .size(10.5),
                                );
                                if name.gained_focus() {
                                    ui.scroll_to_rect(name.rect.union(location.rect), None);
                                }
                                if name.has_focus() {
                                    if arrow(Key::ArrowUp) {
                                        *focus_row = Some(i.saturating_sub(1));
                                    } else if arrow(Key::ArrowDown) {
                                        *focus_row = Some((i + 1).min(paths.len() - 1));
                                    }
                                }
                                if name.clicked() {
                                    self.open(path, OpenIn::NewTab);
                                    stay = false;
                                    break;
                                }
                            }
                            if focus_row.is_some() {
                                ctx.request_repaint();
                            }
                        });
                });
            }
            Dialog::Palette(ref mut picker) => {
                modal(ctx, "Git actions", 510., &mut open, |ui| {
                    let actions: Vec<_> = ACTIONS.iter().copied().map(Some).chain([None]).collect();
                    let title = |a: &Option<Action>| a.map_or(LOGS_TITLE, |a| a.spec().title);
                    let chosen = picker.show(
                        ui,
                        "Find a command",
                        &actions,
                        25.,
                        |a, q| format!("{} {a:?}", title(a)).to_lowercase().contains(q),
                        |ui, a, selected| {
                            ui.add_sized(
                                [ui.available_width(), 25.],
                                egui::Button::new(title(a)).selected(selected).frame(false),
                            )
                        },
                    );
                    if let Some(index) = chosen {
                        match actions[index] {
                            Some(a @ (Action::Pull | Action::Push | Action::Fetch)) => {
                                self.transfer(a)
                            }
                            Some(a) => self.form(a, None),
                            None => self.logs_open = true,
                        }
                        stay = false;
                    }
                });
            }
            Dialog::FileHistory(ref revision, ref paths, ref mut picker) => {
                modal(ctx, "File history", 510., &mut open, |ui| {
                    let chosen = picker.show(
                        ui,
                        "Find a file",
                        paths,
                        25.,
                        |p, q| p.to_string_lossy().to_lowercase().contains(q),
                        |ui, p, selected| {
                            ui.add_sized(
                                [ui.available_width(), 25.],
                                egui::Button::new(p.to_string_lossy())
                                    .selected(selected)
                                    .frame(false),
                            )
                        },
                    );
                    if let Some(index) = chosen {
                        let file = git::Change {
                            path: paths[index].clone(),
                            old: None,
                            x: 'M',
                            y: ' ',
                        };
                        self.open_file_history(
                            &file,
                            &crate::diff::Side::Commit(revision.clone()),
                            crate::diff::FileReport::History,
                        );
                        stay = false;
                    }
                });
            }
            Dialog::Output(ref title, ref body) => {
                modal(ctx, title, 660., &mut open, |ui| {
                    scroll::both(ui, "command-output")
                        .max_height(410.)
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(body.as_str()).monospace().size(12.),
                                )
                                .selectable(true)
                                .extend(),
                            );
                        });
                    ui.add_space(5.);
                    ui.horizontal(|ui| {
                        if dialog_button(ui, "Close", Neutral) {
                            stay = false
                        }
                        if dialog_button(ui, "Copy", Neutral) {
                            ctx.copy_text(body.clone());
                        }
                    });
                });
            }
            Dialog::Help => {
                modal(
                    ctx,
                    "Keyboard shortcuts",
                    510.,
                    &mut open,
                    crate::shortcuts::help,
                );
            }
            Dialog::Plan(ref mut plan, ref mut selected) => {
                modal(ctx, "Interactive rebase plan", 714., &mut open, |ui| {
                    info(
                        ui,
                        "Commits run from oldest to newest. Use the arrows to change their order.",
                    );
                    let mut swap = None;
                    let editing = crate::shortcuts::editing_text(ctx);
                    let keys = |m, k| {
                        !editing
                            && !ctx.memory(|m| m.any_popup_open())
                            && crate::shortcuts::take(ctx, m, k)
                    };
                    let last = plan.rows.len().saturating_sub(1);
                    let up = keys(egui::Modifiers::NONE, Key::ArrowUp)
                        || keys(egui::Modifiers::NONE, Key::K);
                    let down = keys(egui::Modifiers::NONE, Key::ArrowDown)
                        || keys(egui::Modifiers::NONE, Key::J);
                    *selected = (*selected + usize::from(down))
                        .saturating_sub(usize::from(up))
                        .min(last);
                    if keys(egui::Modifiers::COMMAND, Key::ArrowUp) && *selected > 0 {
                        swap = Some((*selected, *selected - 1));
                    } else if keys(egui::Modifiers::COMMAND, Key::ArrowDown) && *selected < last {
                        swap = Some((*selected, *selected + 1));
                    }
                    for (key, op) in [
                        (Key::P, "pick"),
                        (Key::R, "reword"),
                        (Key::D, "drop"),
                        (Key::S, "squash"),
                    ] {
                        if keys(egui::Modifiers::NONE, key) && (op != "squash" || *selected > 0) {
                            if let Some(row) = plan.rows.get_mut(*selected) {
                                row.op = op.into();
                            }
                        }
                    }
                    scroll::vertical(ui, "rebase-rows")
                        .max_height(365.)
                        .show(ui, |ui| {
                            let count = plan.rows.len();
                            for (i, row) in plan.rows.iter_mut().enumerate() {
                                ui.push_id(&row.id, |ui| {
                                    ui.horizontal(|ui| {
                                        if ui
                                            .add_enabled(
                                                i > 0,
                                                Neutral.button(
                                                    RichText::new("↑").font(icon_font(12.)),
                                                ),
                                            )
                                            .on_hover_text("Move commit up")
                                            .clicked()
                                        {
                                            swap = Some((i, i - 1))
                                        }
                                        if ui
                                            .add_enabled(
                                                i + 1 < count,
                                                Neutral.button(
                                                    RichText::new("↓").font(icon_font(12.)),
                                                ),
                                            )
                                            .on_hover_text("Move commit down")
                                            .clicked()
                                        {
                                            swap = Some((i, i + 1))
                                        }
                                        combo_box("op")
                                            .width(72.)
                                            .selected_text(&row.op)
                                            .show_menu(ui, |ui| {
                                                for op in [
                                                    "pick", "reword", "edit", "squash", "fixup",
                                                    "drop",
                                                ] {
                                                    if ui
                                                        .selectable_value(
                                                            &mut row.op,
                                                            op.into(),
                                                            op,
                                                        )
                                                        .on_hover_cursor(ACTION_CURSOR)
                                                        .clicked()
                                                    {
                                                        *selected = i;
                                                    }
                                                }
                                            })
                                            .response
                                            .on_hover_cursor(ACTION_CURSOR);
                                        ui.colored_label(ACCENT, git::short(&row.id));
                                        let entry = ui.selectable_label(
                                            *selected == i,
                                            row.message.lines().next().unwrap_or(""),
                                        );
                                        if entry.clicked() {
                                            *selected = i;
                                        }
                                        if (up || down) && *selected == i {
                                            entry.scroll_to_me(None);
                                        }
                                    });
                                    if row.op == "reword" {
                                        ui.add(
                                            TextEdit::multiline(&mut row.message)
                                                .desired_rows(2)
                                                .desired_width(f32::INFINITY),
                                        );
                                    }
                                });
                            }
                        });
                    if let Some((a, b)) = swap {
                        plan.rows.swap(a, b);
                        *selected = b;
                    }
                    ui.add_space(6.);
                    if dialog_button(ui, "Apply plan", Positive) {
                        self.run_plan(plan.clone());
                        stay = false;
                    }
                });
            }
        }
        if stay && open && self.dialog.is_none() {
            self.dialog = Some(d);
        }
    }
}
