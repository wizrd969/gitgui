use crate::{
    activity::notification::Operation,
    git::{self, Commit, RefType, Reference},
    menu::{self, item, separator},
    operations::{Action, Form},
    rebase::{BlockAction, CommitAction, CommitEdit, SelectedHistory},
    workspace::{Dialog, Workspace},
};
use eframe::egui::{Color32, Response, Ui};

impl Workspace {
    pub(crate) fn stash_menu(&mut self, row: &Response, stash: &git::Stash) {
        menu::context(row, |ui| {
            for action in [Action::ApplyStash, Action::Pop, Action::DropStash] {
                if action == Action::DropStash {
                    separator(ui);
                }
                if item(ui, action.spec().title) {
                    self.form(action, Some(&stash.selector));
                }
            }
            separator(ui);
            let hidden = self
                .prefs
                .graph_refs
                .get(&self.repo.root)
                .is_some_and(|v| v.hidden.contains(&stash.id));
            if item(
                ui,
                if hidden {
                    "Show in graph"
                } else {
                    "Hide from graph"
                },
            ) {
                self.toggle_graph_visibility(&stash.id);
            }
        });
    }

    pub(super) fn commit_menu(&mut self, row: &Response, commit: &Commit) {
        if !row.secondary_clicked() && !row.context_menu_opened() {
            return;
        }
        menu::with_style(&row.ctx, || {
            row.ctx
                .style_mut(|s| s.visuals.window_fill = Color32::from_rgb(53, 55, 61));
            row.context_menu(|ui| {
                menu::contents(ui, 277.5, |ui| {
                    if self.multi.is_some() {
                        self.selected_commit_actions(ui);
                    } else {
                        self.commit_menu_items(ui, commit);
                    }
                })
            });
        });
    }

    pub(crate) fn selected_commit_actions(&mut self, ui: &mut Ui) {
        let Some(group) = &self.multi else { return };
        let n = group.ids.len();
        if n == 2 {
            let label = if group.compares_pair() {
                "Show changes from both commits"
            } else {
                "Compare the two commits"
            };
            if item(ui, label) {
                self.toggle_pair_comparison();
                return;
            }
            separator(ui);
        }
        if !self.repo.bare
            && !self.repo.head.is_empty()
            && self.repo.op.is_empty()
            && !group.contains_merge
        {
            for (verb, action) in [("Cherry pick", Action::Pick), ("Revert", Action::Revert)] {
                if item(ui, format!("{verb} {n} commits")) {
                    let mut ids = group.ids.clone();
                    if action == Action::Pick {
                        ids.reverse();
                    }
                    self.ask_commits(action, ids, String::new(), None);
                    return;
                }
            }
            separator(ui);
        }
        if let Some(history) = SelectedHistory::selected(&self.repo, &group.ids) {
            for (action, label, available) in history.actions() {
                if available && item(ui, &label) {
                    match history.plan(&self.repo, action) {
                        Ok(plan) => match action {
                            BlockAction::Drop => self.ask_drop_plan(plan, n),
                            BlockAction::Squash => self.dialog = Some(Dialog::Plan(plan, 0)),
                            _ => self.run_plan(plan),
                        },
                        Err(error) => self.report_error(&label, error),
                    }
                    return;
                }
            }
            separator(ui);
        }
        if item(ui, "Copy commit SHAs") {
            ui.ctx().copy_text(group.ids.join("\n"));
        }
        if let Some((base, tip)) = &group.range {
            if item(ui, "Create patch from commits") {
                self.dialog = Some(Dialog::Form(Form {
                    action: Action::ExportRange,
                    values: [String::new(), base.clone(), tip.clone()],
                    flag: false,
                    mode: 0,
                }));
            }
        }
    }

    fn commit_menu_items(&mut self, ui: &mut Ui, c: &Commit) {
        use Action::*;
        use CommitAction::{Drop, MoveDown, MoveUp, Reword};
        let head = if self.repo.branch.is_empty() {
            "HEAD"
        } else {
            &self.repo.branch
        }
        .to_owned();
        let at_head = c.id == self.repo.head;
        let refs: Vec<_> = self
            .repo
            .labels
            .get(&c.id)
            .into_iter()
            .flatten()
            .map(|&i| &self.repo.refs[i])
            .collect();
        let refs: Vec<_> = refs
            .iter()
            .filter(|r| {
                r.kind != RefType::Remote
                    || !refs
                        .iter()
                        .any(|local| local.kind == RefType::Branch && local.upstream == r.label)
            })
            .map(|r| (*r).clone())
            .collect();
        let history = self.repo.linear_history();
        let depth = self
            .repo
            .can_edit_history()
            .then(|| history.iter().position(|node| node.id == c.id))
            .flatten();
        let [reword, drop, up, down] = [Reword, Drop, MoveUp, MoveDown]
            .map(|action| depth.is_some_and(|i| action.available(&history, i)));

        if let [r] = refs.as_slice() {
            self.commit_branch_items(ui, r, &head);
        } else {
            for r in &refs {
                menu::submenu(ui, &r.label, |ui| {
                    self.commit_branch_items(ui, r, &head);
                    self.copy_ref_name(ui, r);
                });
            }
            if !refs.is_empty() {
                separator(ui);
            }
        }
        let alternatives: Vec<_> = refs.iter().filter(|r| !r.checked_out).collect();
        if !self.repo.bare {
            if alternatives.is_empty() {
                self.checkout_commit_item(ui, "Checkout this commit", &c.id);
            } else {
                menu::submenu(ui, "Checkout", |ui| {
                    for r in &alternatives {
                        self.menu_action(ui, &r.label, Checkout, &r.full);
                    }
                    self.checkout_commit_item(ui, "this commit", &c.id);
                });
            }
            separator(ui);
        }
        if alternatives.is_empty() {
            self.menu_action(ui, "Create worktree from this commit", Worktree, &c.id);
        } else {
            menu::submenu(ui, "Create worktree from", |ui| {
                for r in &alternatives {
                    self.menu_action(ui, &r.label, Worktree, &r.full);
                }
                self.menu_action(ui, "this commit", Worktree, &c.id);
            });
        }
        separator(ui);
        self.menu_action(ui, "Create branch here", Branch, &c.id);
        if !self.repo.bare {
            if !at_head {
                self.menu_action(ui, "Cherry pick commit", Pick, &c.id);
                if refs.is_empty() && self.repo.op.is_empty() {
                    self.menu_action(ui, format!("Rebase {head} onto this commit"), Rebase, &c.id);
                }
            }
            self.reset_menu_item(ui, &head, &c.id);
            if at_head && reword && item(ui, Reword.label()) {
                self.edit_commit(&c.id, Reword);
            }
            self.menu_action(ui, "Revert commit", Revert, &c.id);
        }
        if depth.is_some_and(|d| d > 0) || drop || up || down {
            separator(ui);
            if let Some(n) = depth.filter(|d| *d > 0) {
                if item(
                    ui,
                    format!("Interactive Rebase {n} children of {}", git::short(&c.id)),
                ) {
                    match crate::rebase::Plan::load(&self.repo.root, Some(&c.id)) {
                        Ok(plan) => self.dialog = Some(Dialog::Plan(plan, 0)),
                        Err(e) => self.report_error("Interactive rebase", e),
                    }
                }
            }
            for (show, action) in [
                (reword && !at_head, Reword),
                (drop, Drop),
                (up, MoveUp),
                (down, MoveDown),
            ] {
                if show && item(ui, action.label()) {
                    self.edit_commit(&c.id, action);
                }
            }
        }
        separator(ui);
        if let [r] = refs.as_slice() {
            self.copy_ref_name(ui, r);
        }
        if item(ui, "Copy commit sha") {
            ui.ctx().copy_text(c.id.clone());
        }
        self.menu_action(ui, "Create patch from commit", ExportPatch, &c.id);
        separator(ui);
        self.tag_menu_items(ui, &c.id);
    }

    fn commit_branch_items(&mut self, ui: &mut Ui, r: &Reference, head: &str) {
        if r.kind == RefType::Branch && !self.repo.remotes.is_empty() {
            self.branch_transfer_items(ui, r);
            separator(ui);
        }
        if r.kind != RefType::Tag
            && r.id != self.repo.head
            && !self.repo.bare
            && self.repo.op.is_empty()
        {
            self.menu_action(
                ui,
                format!("Merge {} into {head}", r.label),
                Action::Merge,
                &r.full,
            );
            self.menu_action(
                ui,
                format!("Rebase {head} onto {}", r.label),
                Action::Rebase,
                &r.full,
            );
            self.menu_action(
                ui,
                format!("Interactive Rebase {head} onto {}", r.label),
                Action::RebasePlan,
                &r.full,
            );
            separator(ui);
        }
    }

    fn checkout_commit_item(&mut self, ui: &mut Ui, label: &str, id: &str) {
        if item(ui, label) {
            self.command(
                Operation::Git(Action::Checkout, git::short(id).into()),
                git::RecordKind::Switch,
                git::args(&["switch", "--detach", id]),
            );
        }
    }

    pub(crate) fn edit_commit(&mut self, id: &str, action: CommitAction) {
        match CommitEdit::new(&self.repo, id, action) {
            Ok(edit) => match action {
                CommitAction::Reword => self.edit_message(edit),
                CommitAction::Drop => self.ask(
                    "Are you sure you want to drop 1 commit?",
                    &[
                        ("Drop commit", crate::paint::Negative),
                        ("Cancel", crate::paint::Neutral),
                    ],
                    move |app, _| app.apply_commit_edit(edit),
                ),
                _ => self.apply_commit_edit(edit),
            },
            Err(e) => self.report_error(action.label(), e),
        }
    }
}
