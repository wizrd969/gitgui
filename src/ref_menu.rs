use crate::{
    activity::notification::Operation,
    comparison::ComparisonKind,
    git::{self, RefType, Reference},
    menu::{self, item, label, separator},
    operations::{remote_branch_source, revision, Action, Done, Form},
    workspace::{OpenIn, Workspace},
};
use eframe::egui::{self, menu::MenuRoot, Pos2, Response, Ui};

use std::path::PathBuf;

pub struct RefMenu {
    pub reference: String,
    head: String,
    tip: String,
    merge_base: Option<String>,
    can_edit_rebase: bool,
    trigger: Response,
    root: MenuRoot,
}

impl RefMenu {
    pub fn on_row(&self, row: &Response) -> bool {
        self.trigger.id == row.id
    }
}

impl Workspace {
    pub fn open_ref_menu(&mut self, trigger: &Response, at: Pos2, reference: &Reference) {
        let merge_base = if reference.kind == RefType::Remote
            && reference.id != self.repo.head
            && !self.repo.head.is_empty()
            && !self.repo.bare
            && self.repo.op.is_empty()
        {
            git::git(
                &self.repo.root,
                &["merge-base", &self.repo.head, &reference.id],
            )
            .ok()
        } else {
            None
        };
        let can_edit_rebase = merge_base.as_ref().is_some_and(|base| {
            base != &self.repo.head
                && git::git(
                    &self.repo.root,
                    &[
                        "rev-list",
                        "-1",
                        "--no-merges",
                        &self.repo.head,
                        "--not",
                        &reference.id,
                    ],
                )
                .is_ok_and(|id| !id.is_empty())
        });
        self.ref_menu = Some(RefMenu {
            reference: reference.full.clone(),
            head: self.repo.head.clone(),
            tip: reference.id.clone(),
            merge_base,
            can_edit_rebase,
            trigger: trigger.clone(),
            root: MenuRoot::new(at, trigger.id),
        });
    }

    pub fn show_ref_menu(&mut self, ctx: &egui::Context) {
        let Some(menu) = self.ref_menu.take() else {
            return;
        };
        if self.dialog.is_some() || self.logs_open || self.busy() {
            return;
        }
        if ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|pos| !menu.root.menu_state.read().area_contains(pos))
        }) {
            return;
        }
        let Some(reference) = self
            .repo
            .refs
            .iter()
            .find(|r| r.full == menu.reference)
            .cloned()
        else {
            return;
        };
        if reference.id != menu.tip || self.repo.head != menu.head {
            return;
        }
        let head = if self.repo.branch.is_empty() {
            "HEAD"
        } else {
            &self.repo.branch
        }
        .to_owned();
        let (response, _) = menu::with_style(ctx, || {
            menu.root.show(&menu.trigger, |ui| {
                let longest = format!("Interactive Rebase {head} onto {}", reference.label);
                let text_width = egui::WidgetText::from(label(longest))
                    .into_galley(
                        ui,
                        Some(egui::TextWrapMode::Extend),
                        f32::INFINITY,
                        egui::TextStyle::Button,
                    )
                    .size()
                    .x;
                menu::contents(ui, (text_width + 22.).max(menu::MIN_WIDTH), |ui| {
                    self.ref_menu_items(ui, &reference, &head, &menu)
                });
            })
        });
        if !response.is_close() {
            self.ref_menu = Some(menu);
        }
    }

    fn ref_menu_items(&mut self, ui: &mut Ui, r: &Reference, head: &str, menu: &RefMenu) {
        use Action::*;
        let name = &r.label;
        let local = r.kind == RefType::Branch;
        let remote = r.kind == RefType::Remote;
        let current = local && *name == self.repo.branch;
        let run =
            |app: &mut Self, ui: &mut Ui, label: String, a| app.menu_action(ui, label, a, &r.full);
        if local {
            self.branch_transfer_items(ui, r);
            separator(ui);
        }
        if remote {
            if let Some(base) = menu.merge_base.as_deref() {
                for (show, label, mode) in [
                    (
                        base == self.repo.head,
                        format!("Fast-forward {head} to {name}"),
                        2,
                    ),
                    (base != r.id, format!("Merge {name} into {head}"), 1),
                ] {
                    if show && item(ui, label) {
                        self.submit(Form {
                            action: Merge,
                            values: [
                                r.full.clone(),
                                self.repo.head.clone(),
                                self.repo.branch.clone(),
                            ],
                            mode,
                            flag: false,
                        });
                    }
                }
                run(self, ui, format!("Rebase {head} onto {name}"), Rebase);
                if menu.can_edit_rebase {
                    run(
                        self,
                        ui,
                        format!("Interactive Rebase {head} onto {name}"),
                        RebasePlan,
                    );
                }
                separator(ui);
            }
        } else if !current {
            run(self, ui, format!("Merge {name} into {head}"), Merge);
            run(self, ui, format!("Rebase {head} onto {name}"), Rebase);
            run(
                self,
                ui,
                format!("Interactive Rebase {head} onto {name}"),
                RebasePlan,
            );
            separator(ui);
        }
        if !current && !(remote && self.repo.bare) {
            run(self, ui, format!("Checkout {name}"), Checkout);
            separator(ui);
        }
        run(self, ui, format!("Create worktree from {name}"), Worktree);
        separator(ui);
        self.menu_action(ui, "Create branch here", Branch, &r.id);
        if r.kind == RefType::Tag {
            self.menu_action(ui, "Cherry pick commit", Pick, &r.id);
        }
        if !remote || !self.repo.bare && !self.repo.head.is_empty() {
            self.reset_menu_item(ui, head, &r.id);
        }
        if r.kind == RefType::Tag {
            self.menu_action(ui, "Revert commit", Revert, &r.id);
        }
        separator(ui);
        let compare = if current {
            format!("Compare {name} with another revision")
        } else {
            format!("Compare {head} with {name}")
        };
        if (!remote || !self.repo.head.is_empty()) && item(ui, compare) {
            let head_ref = if self.repo.branch.is_empty() {
                "HEAD".into()
            } else {
                format!("refs/heads/{head}")
            };
            if r.kind == RefType::Tag {
                self.open_comparison(ComparisonKind::Revisions, &r.full, &head_ref);
            } else {
                self.open_comparison(ComparisonKind::Branches, &head_ref, &r.full);
            }
        }
        if remote
            && !self.repo.changes.is_empty()
            && item(ui, "Compare commit against working directory")
        {
            self.open_comparison(
                ComparisonKind::WorkingDirectory,
                &r.full,
                "Working directory",
            );
        }
        if local {
            separator(ui);
            run(self, ui, format!("Rename {name}"), RenameBranch);
            ui.add_enabled_ui(!current && !r.checked_out, |ui| {
                run(self, ui, format!("Delete {name}"), DeleteBranch)
            });
        } else if r.kind == RefType::Tag {
            separator(ui);
            run(self, ui, format!("Delete {name}"), DeleteTag);
        } else if let Some((remote, _)) = self.repo.remote_branch(name) {
            separator(ui);
            if item(ui, format!("Delete {name}")) {
                match remote_branch_source(&self.repo.root, remote, &r.full) {
                    Ok(source) => self.submit(Form {
                        action: DeleteRemoteBranch,
                        values: [remote.into(), source, r.id.clone()],
                        mode: 0,
                        flag: false,
                    }),
                    Err(error) => self.report_error("Delete remote branch", error),
                }
            }
        }
        separator(ui);
        self.copy_ref_name(ui, r);
        if r.kind == RefType::Tag && item(ui, "Copy commit sha") {
            ui.ctx().copy_text(r.id.clone());
        }
        separator(ui);
        self.tag_menu_items(ui, &r.id);
    }

    pub(super) fn menu_action(
        &mut self,
        ui: &mut Ui,
        label: impl Into<String>,
        a: Action,
        target: &str,
    ) {
        if item(ui, label) {
            self.form(a, Some(target));
        }
    }

    pub(super) fn branch_transfer_items(&mut self, ui: &mut Ui, r: &Reference) {
        let pull = if r.label == self.repo.branch {
            Action::Pull
        } else {
            Action::FastForwardBranch
        };
        for (label, action) in [
            ("Pull (fast-forward if possible)", pull),
            ("Push", Action::Push),
        ] {
            if item(ui, label) {
                self.transfer_from(action, Some(&r.full));
            }
        }
        self.menu_action(ui, "Set Upstream", Action::Upstream, &r.full);
    }

    pub(super) fn copy_ref_name(&self, ui: &mut Ui, r: &Reference) {
        let label = if r.kind == RefType::Tag {
            "Copy tag name"
        } else {
            "Copy branch name"
        };
        if item(ui, label) {
            let name = if r.kind == RefType::Remote {
                self.repo
                    .remote_branch(&r.label)
                    .map(|(_, branch)| branch)
                    .unwrap_or(&r.label)
            } else {
                &r.label
            };
            ui.ctx().copy_text(name.to_owned());
        }
    }

    pub(super) fn reset_menu_item(&mut self, ui: &mut Ui, head: &str, id: &str) {
        menu::submenu(ui, format!("Reset {head} to this commit"), |ui| {
            for (mode, label) in Action::Reset.spec().modes.iter().enumerate() {
                if item(ui, *label) {
                    self.submit(Form {
                        action: Action::Reset,
                        values: [id.into(), self.repo.head.clone(), self.repo.branch.clone()],
                        mode,
                        flag: false,
                    });
                }
            }
        });
    }

    pub(super) fn tag_menu_items(&mut self, ui: &mut Ui, id: &str) {
        self.menu_action(ui, "Create tag here", Action::Tag, id);
        self.menu_action(ui, "Create annotated tag here", Action::AnnotatedTag, id);
    }

    pub fn toggle_graph_visibility(&mut self, key: &str) {
        let view = self
            .prefs
            .graph_refs
            .entry(self.repo.root.clone())
            .or_default();
        if !view.hidden.remove(key) {
            view.hidden.insert(key.to_owned());
            if view.pinned.as_deref() == Some(key) {
                view.pinned = None;
            }
        }
        self.restore_ref_layout();
    }

    pub(crate) fn linked_checkout(&self, name: &str) -> Option<PathBuf> {
        let local = self.repo.refs.iter().find(|r| {
            r.kind == RefType::Branch
                && r.checked_out
                && r.label != self.repo.branch
                && (r.full == name || r.label == name)
        })?;
        self.repo
            .worktrees
            .iter()
            .find(|path| {
                **path != self.repo.root
                    && git::git(path, &["symbolic-ref", "-q", "HEAD"]).as_deref()
                        == Ok(local.full.as_str())
            })
            .cloned()
    }

    pub(super) fn checkout_remote_branch(&mut self, full: &str) {
        let Some(remote) = self.repo.refs.iter().find(|r| r.full == full).cloned() else {
            self.report_error("Checkout", "The selected remote branch no longer exists.");
            return;
        };
        let Some((_, name)) = self.repo.remote_branch(&remote.label) else {
            self.report_error(
                "Checkout",
                "The remote for this branch is no longer configured.",
            );
            return;
        };
        let name = name.to_owned();
        let local = self
            .repo
            .refs
            .iter()
            .find(|r| r.kind == RefType::Branch && r.label == name)
            .cloned();
        let worktree = self.linked_checkout(&name);
        if let Some(local) = &local {
            let tracking = local.upstream == remote.label
                && local.ahead == 0
                && (local.id == remote.id || local.behind > 0);
            if !tracking && (worktree.is_some() || local.id != remote.id) {
                use crate::dialogs::prompt::Field;
                use crate::paint::{Negative, Neutral, Positive};
                let local = local.clone();
                let (message, buttons) = if worktree.is_some() {
                    (
                        format!("A local '{}' already exists in a worktree.", local.label),
                        &[
                            ("Open Worktree and create Branch Here", Positive),
                            ("Open Worktree and reset Local to Here", Negative),
                            ("Cancel", Neutral),
                        ][..],
                    )
                } else {
                    (
                        format!("A local '{}' already exists.", local.label),
                        &[
                            ("Create Branch Here", Positive),
                            ("Reset Local to Here", Negative),
                            ("Cancel", Neutral),
                        ][..],
                    )
                };
                self.ask_with(
                    message,
                    buttons,
                    Field::Text("branch name", String::new()),
                    move |app, answer, field| {
                        if answer == buttons[1].0 {
                            app.switch_to_remote(remote, Some(local), name, worktree);
                        } else if let Field::Text(_, new_name) = field {
                            app.switch_to_remote(remote, None, new_name.trim().into(), worktree);
                        }
                    },
                );
                return;
            }
        }
        self.switch_to_remote(remote, local, name, worktree);
    }

    fn switch_to_remote(
        &mut self,
        remote: Reference,
        local: Option<Reference>,
        name: String,
        worktree: Option<PathBuf>,
    ) {
        if let Some(path) = worktree {
            let Some((_, branch)) = self.repo.remote_branch(&remote.label) else {
                return;
            };
            if self.linked_checkout(branch).as_ref() != Some(&path) {
                self.report_error("Checkout", "The worktree changed. Reopen the branch menu.");
                return;
            }
            self.open(&path, OpenIn::NewTab);
            if self.repo.root != path {
                return;
            }
        }
        let kind = if local
            .as_ref()
            .is_some_and(|r| r.label == self.repo.branch && r.id != remote.id)
        {
            git::RecordKind::Move
        } else {
            git::RecordKind::Switch
        };
        self.task(
            Operation::Git(Action::Checkout, remote.label),
            kind,
            false,
            move |root| {
                if revision(root, &remote.full)? != remote.id {
                    return Err("The remote branch changed. Reopen its menu.".into());
                }
                let args = if let Some(local) = &local {
                    if revision(root, &local.full)? != local.id {
                        return Err(
                            "The local branch changed. Reopen the remote branch menu.".into()
                        );
                    }
                    if local.id == remote.id {
                        vec!["switch", "--", &local.label]
                    } else {
                        vec![
                            "switch",
                            "--no-overwrite-ignore",
                            "-C",
                            &local.label,
                            &remote.id,
                        ]
                    }
                } else {
                    vec![
                        "switch",
                        "--no-overwrite-ignore",
                        "--track",
                        "-c",
                        &name,
                        "--",
                        &remote.full,
                    ]
                };
                git::console_output(root, &args, None).map(Done::text)
            },
        );
    }
}
