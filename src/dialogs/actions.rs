use super::prompt::{Buttons, Field, COMMIT, DELETE};
use crate::paint::{Negative, Neutral, Positive};
use crate::{
    activity::notification::Operation,
    git::{self, Change, RecordKind},
    operations::{self, Action, Done, Form},
    workspace::{OpenIn, Workspace},
};
use std::path::PathBuf;

impl Workspace {
    pub(crate) fn stash_working_changes(&mut self) {
        let mut message = self.draft.title.clone();
        if !self.draft.body.is_empty() {
            message.push_str("\n\n");
            message.push_str(&self.draft.body);
        }
        self.submit(Form {
            action: Action::Stash,
            values: [message, String::new(), String::new()],
            mode: 0,
            flag: true,
        });
    }

    pub(crate) fn ask_ref_name(&mut self, mut form: Form) {
        const SUBMIT: Buttons = &[("Submit", Positive), ("Cancel", Neutral)];
        let rename = form.action == Action::RenameBranch;
        let (message, field) = if rename {
            (
                format!("Rename '{}' to:", form.values[0]),
                Field::Text("new branch name", form.values[0].clone()),
            )
        } else {
            (
                "Enter a name for the new tag:".into(),
                Field::Text("tag name", String::new()),
            )
        };
        self.ask_with(message, SUBMIT, field, move |app, _, input| {
            let Field::Text(_, name) = input else { return };
            form.values[usize::from(rename)] = name.trim().into();
            if form.action == Action::AnnotatedTag {
                app.ask_with(
                    "Message:",
                    SUBMIT,
                    Field::Text("Annotation message", String::new()),
                    move |app, _, input| {
                        if let Field::Text(_, text) = input {
                            form.values[2] = text;
                            app.run_form(form);
                        }
                    },
                );
            } else {
                app.run_form(form);
            }
        });
    }

    pub(crate) fn ask_upstream(&mut self, local: String, after: Option<(Action, usize)>) {
        let tracking = self.repo.upstream(&local).unwrap_or_default();
        let (remote, suggestion) = self.repo.remote_branch(&tracking).unwrap_or((
            self.repo
                .remotes
                .first()
                .map(String::as_str)
                .unwrap_or_default(),
            &local,
        ));
        let field = Field::Upstream {
            remotes: self.repo.remotes.clone(),
            remote: remote.into(),
            branch: String::new(),
            suggestion: suggestion.into(),
        };
        self.ask_with(
            format!("What remote/branch should \"{local}\" push to and pull from?"),
            &[("Submit", Positive), ("Cancel", Neutral)],
            field,
            move |app, _, input| {
                let Field::Upstream {
                    remote,
                    branch,
                    suggestion,
                    ..
                } = input
                else {
                    return;
                };
                let branch = if branch.trim().is_empty() {
                    suggestion
                } else {
                    branch.trim().to_owned()
                };
                let tracking = Form {
                    action: Action::Upstream,
                    values: [local.clone(), branch.clone(), remote.clone()],
                    mode: 0,
                    flag: false,
                };
                if let Some((action, mode)) = after {
                    let form = Form {
                        action,
                        values: [remote, branch, format!("refs/heads/{local}")],
                        mode,
                        flag: false,
                    };
                    app.task(
                        Operation::for_form(&tracking, &app.repo),
                        tracking.kind(),
                        false,
                        move |root| {
                            let mut done = tracking.run(root)?;
                            done.push = Some(form);
                            Ok(done)
                        },
                    );
                } else {
                    app.run_form(tracking);
                }
            },
        );
    }

    pub fn submit(&mut self, mut form: Form) {
        use Action::*;
        self.dialog = None;
        let [name, source, _] = &form.values;
        match form.action {
            DeleteBranch | DeleteRemoteBranch | DeleteTag => {
                let label = if form.action == DeleteRemoteBranch {
                    format!("{name}/{}", git::display_ref(source))
                } else {
                    name.clone()
                };
                if form.action == DeleteTag {
                    let full = format!("refs/tags/{name}");
                    match git::git(&self.repo.root, &["show-ref", "--verify", "--hash", &full]) {
                        Ok(id) => form.values[1] = id,
                        Err(e) => return self.report_error("Delete tag", e),
                    }
                }
                let flow_branch = form.action == DeleteBranch
                    && git::git(
                        &self.repo.root,
                        &[
                            "config",
                            "--get-regexp",
                            "^gitflow\\.branch\\.(master|develop)$",
                        ],
                    )
                    .is_ok_and(|lines| {
                        lines
                            .lines()
                            .any(|line| line.split_once(' ').is_some_and(|(_, v)| v == label))
                    });
                let message = if flow_branch {
                    format!("This branch is required for Gitflow, are you sure you want to delete \"{label}\"?")
                } else {
                    format!("This is a destructive operation, are you sure you want to delete \"{label}\"?")
                };
                self.ask(message, DELETE, move |app, _| app.run_form(form));
            }
            Ignore => {
                let pattern = name.clone();
                let path = if source.is_empty() {
                    pattern.trim_start_matches('/').to_owned()
                } else {
                    source.clone()
                };
                let file = std::path::Path::new(&path);
                if file.file_name().is_some_and(|name| name == ".gitignore") {
                    return;
                }
                let indexed = git::execute(
                    &self.repo.root,
                    &git::with_path(&["ls-files", "--stage"], file),
                    None,
                )
                .unwrap_or_default();
                let tracked = !indexed.is_empty()
                    && !self.repo.changes.iter().any(|f| {
                        f.path == file && (f.conflict() || matches!(f.x, 'A' | 'D') || f.y == 'D')
                    });
                let buttons = if tracked {
                    &[
                        ("Ignore", Neutral),
                        ("Ignore and Stop Tracking", Negative),
                        ("Cancel", Neutral),
                    ][..]
                } else {
                    &[("Ignore", Neutral), ("Cancel", Neutral)][..]
                };
                let label = if source.is_empty() { &pattern } else { &path };
                let message = format!("Ignore '{label}'?");
                form.values[1] = path;
                form.values[2] = git::txt(&indexed);
                self.ask(message, buttons, move |app, choice| {
                    form.flag = choice == "Ignore and Stop Tracking";
                    app.run_form(form);
                });
            }
            ApplyStash | Pop | DropStash => {
                let Some(stash) = self.repo.stashes.iter().find(|s| &s.selector == name) else {
                    return self.report_error(form.action.spec().title, "Stash not found.");
                };
                let message = &stash.message;
                form.values[1] = stash.id.clone();
                if form.action == DropStash {
                    self.ask(format!("This is a destructive operation, are you sure you want to delete stash with message \"{message}\"?"),
                        DELETE, move |app, _| app.run_form(form));
                } else if self.repo.changes.iter().any(|f| f.staged() || f.conflict()) {
                    self.report_error(form.action.spec().title, "Cannot apply stash while anything is staged. Stash, commit, or unstage first.");
                } else if self.repo.changes.iter().any(Change::unstaged) {
                    form.values[2] = "dirty".into();
                    let buttons = if form.action == Pop {
                        &[("Pop Stash", Negative), ("Cancel", Neutral)]
                    } else {
                        &[("Apply Stash", Negative), ("Cancel", Neutral)]
                    };
                    self.ask("You have uncommitted changes. Are you sure you want to apply the stash on top of your changes?",
                        buttons, move |app, _| app.run_form(form));
                } else {
                    self.run_form(form);
                }
            }
            Pick | Revert => {
                let id = match operations::revision(&self.repo.root, name) {
                    Ok(id) => id,
                    Err(e) => return self.report_error(form.action.spec().title, e),
                };
                self.ask_commits(form.action, vec![id], source.clone(), None);
            }
            Push if form.mode == 1 && !self.prefs.skip_force_push_prompt => {
                self.ask_with(
                    "Force push is a destructive action and cannot be undone. Are you sure?",
                    &[("Force Push", Negative), ("Cancel", Neutral)],
                    Field::DontAskAgain(false),
                    move |app, _, field| {
                        app.prefs.skip_force_push_prompt =
                            matches!(field, Field::DontAskAgain(true));
                        app.save();
                        app.run_form(form);
                    },
                );
            }
            Reset if form.mode == 2 => self.confirm_submodule_reset(move |app, modules| {
                app.task(
                    Operation::for_form(&form, &app.repo),
                    form.kind(),
                    false,
                    move |root| form.reset(root, &modules).map(Done::text),
                );
            }),
            _ => self.run_form(form),
        }
    }

    pub(crate) fn ask_commits(
        &mut self,
        action: Action,
        ids: Vec<String>,
        parent: String,
        destination: Option<String>,
    ) {
        let message = if action == Action::Pick {
            "Do you want to immediately commit the cherry picked changes?"
        } else {
            "Do you want to immediately commit the reverted changes?"
        };
        let field = if ids.len() == 1
            && self
                .repo
                .commit(&ids[0])
                .is_some_and(|c| c.parents.len() > 1)
        {
            Field::Text(
                "Mainline parent",
                if parent.is_empty() {
                    "1".into()
                } else {
                    parent
                },
            )
        } else {
            Field::None
        };
        let head = self.repo.head.clone();
        let branch = self.repo.branch.clone();
        let destination = destination.filter(|other| other != &branch);
        let target = if let Some(name) = &destination {
            match operations::revision(&self.repo.root, &format!("refs/heads/{name}")) {
                Ok(id) => Some(id),
                Err(e) => return self.report_error("Cherry-pick commit", e),
            }
        } else {
            None
        };
        self.ask_with(message, COMMIT, field, move |app, choice, field| {
            let operation = Operation::Git(
                action,
                if ids.len() == 1 {
                    git::short(&ids[0]).into()
                } else {
                    format!("{} commits", ids.len())
                },
            );
            app.task(
                operation,
                if destination.is_some() {
                    RecordKind::None
                } else {
                    RecordKind::Move
                },
                false,
                move |root| {
                    if operations::revision(root, "HEAD")? != head
                        || git::git(root, &["branch", "--show-current"])? != branch
                    {
                        return Err(
                            "The checked-out branch or HEAD changed. Reopen the commit menu."
                                .into(),
                        );
                    }
                    let parent = match &field {
                        Field::Text(_, v) => {
                            let count = git::git(root, &["rev-list", "--parents", "-n1", &ids[0]])?
                                .split_whitespace()
                                .count()
                                - 1;
                            if !v
                                .trim()
                                .parse::<usize>()
                                .is_ok_and(|n| (1..=count).contains(&n))
                            {
                                return Err(format!("Enter a parent number from 1 to {count}."));
                            }
                            Some(v.trim())
                        }
                        _ => None,
                    };
                    if let Some((name, id)) = destination.zip(target) {
                        if operations::revision(root, &format!("refs/heads/{name}"))? != id {
                            return Err(
                                "The destination branch changed. Reopen the commit menu.".into()
                            );
                        }
                        git::git(root, &["switch", "--", &name])?;
                    }
                    operations::apply_commits(root, action, &ids, parent, choice == "No")
                        .map(Done::text)
                },
            );
        });
    }

    pub(crate) fn ask_discard(&mut self, file: Change) {
        let path = file.path.display();
        let (message, buttons) = if file.x == '?' {
            (
                format!("This will delete the \"{path}\". Are you sure you want to continue?"),
                DELETE,
            )
        } else {
            (format!("This will permanently discard unstaged changes to \"{path}\". Are you sure you want to continue?"),
                &[("Discard Unstaged Changes", Negative), ("Cancel", Neutral)][..])
        };
        self.ask(message, buttons, move |app, _| {
            let args = if file.x == '?' {
                &["clean", "-f"][..]
            } else {
                &["restore", "--worktree"][..]
            };
            app.command(
                "Discard changes",
                RecordKind::None,
                git::with_path(args, &file.path),
            );
        });
    }

    fn confirm_submodule_reset(
        &mut self,
        apply: impl FnOnce(&mut Self, Vec<git::DirtySubmodule>) + 'static,
    ) {
        match self.repo.dirty_submodules() {
            Err(error) => self.report_error("Read submodules", error),
            Ok(modules) if modules.is_empty() => apply(self, modules),
            Ok(modules) => self.ask("There might be uncommitted changes in submodules that will be lost and will not be undoable. Do you want to continue?",
                &[("Continue", Negative), ("Cancel", Neutral)], move |app, _| apply(app, modules)),
        }
    }

    pub(crate) fn ask_discard_all(&mut self) {
        let head = self.repo.head.clone();
        let branch = self.repo.branch.clone();
        let files = self.repo.changes.clone();
        self.ask("This will discard all staged and unstaged changes, including new untracked files. Are you sure you want to discard all changes?",
            &[("Reset All", Negative), ("Cancel", Neutral)], move |app, _| {
                app.confirm_submodule_reset(move |app, modules| {
                    app.task("Discard all changes", RecordKind::None, false, move |root| {
                        git::discard_all(root, &head, &branch, &files, &modules)?;
                        Ok(Done::text(String::new()))
                    });
                });
            });
    }

    pub(crate) fn ask_restore(&mut self, path: PathBuf, id: String) {
        if self.prefs.skip_restore_prompt {
            self.apply_file_change(&path, Some(&id));
            return;
        }
        self.ask_with(format!("Restoring {} will overwrite your local changes. Are you sure you want to continue?", path.display()),
            &[("Submit", Positive), ("Cancel", Neutral)], Field::DontAskAgain(false), move |app, _, field| {
                app.prefs.skip_restore_prompt = matches!(field, Field::DontAskAgain(true));
                app.save();
                app.apply_file_change(&path, Some(&id));
            });
    }

    pub(crate) fn run_plan(&mut self, plan: crate::rebase::Plan) {
        self.task("Interactive rebase", RecordKind::Move, false, move |root| {
            plan.start(root).map(Done::text)
        });
    }

    pub(crate) fn ask_drop_plan(&mut self, plan: crate::rebase::Plan, count: usize) {
        self.ask(
            format!("Are you sure you want to drop {count} commits?"),
            &[("Drop commits", Negative), ("Cancel", Neutral)],
            move |app, _| app.run_plan(plan),
        );
    }

    pub(crate) fn ask_open_worktree(&mut self, path: PathBuf, name: &str) {
        self.ask(
            format!("Do you want to open Worktree \"{name}\" now?"),
            &[
                ("Open Now", Neutral),
                ("Open in New Tab", Neutral),
                ("Cancel", Neutral),
            ],
            move |app, choice| {
                app.open(
                    &path,
                    if choice == "Open Now" {
                        OpenIn::CurrentTab
                    } else {
                        OpenIn::NewTab
                    },
                );
            },
        );
    }

    pub(crate) fn retry_prompt(&mut self, mut form: Form, error: &str) -> bool {
        if error.lines().next().is_some_and(git::is_hook_failure) {
            return false;
        }
        let [name, destination, source] = &form.values;
        if form.action == Action::RemoveWorktree
            && !form.flag
            && [
                "contains modified or untracked files",
                "cannot remove a locked working tree",
                "working trees containing submodules cannot be moved or removed",
            ]
            .iter()
            .any(|reason| error.contains(reason))
        {
            let path = self.repo.root.join(name.trim());
            let (Ok(head), Ok(branch)) = (
                operations::revision(&path, "HEAD"),
                git::git(&path, &["branch", "--show-current"]),
            ) else {
                return false;
            };
            form.values[1] = head;
            form.values[2] = branch;
            form.flag = true;
            let warning = "Removing this worktree requires force, which is destructive and cannot be undone. Do you want to complete the removal?";
            let message = if error.contains("working trees containing submodules") {
                format!("The worktree contains submodules. {warning}")
            } else {
                warning.into()
            };
            self.ask(
                message,
                &[("Force Remove Worktree", Negative), ("Cancel", Neutral)],
                move |app, _| app.run_form(form),
            );
            return true;
        }
        if form.action == Action::Push && form.mode == 1 && error.contains("stale info") {
            let message = format!(
                "WARNING! '{name}/{destination}' has changed on the remote since the last fetch."
            );
            self.ask(message, &[("Fetch", Positive), ("Force Push Anyway", Negative), ("Cancel", Neutral)], move |app, choice| {
                if choice == "Fetch" {
                    app.form(Action::Fetch, Some(&form.values[0]));
                } else {
                    app.ask("Force push is a destructive action and cannot be undone. Are you sure?",
                        &[("Force Push", Negative), ("Cancel", Neutral)], move |app, _| {
                            form.mode = 2;
                            app.run_form(form);
                        });
                }
            });
            return true;
        }
        if form.action == Action::Push
            && form.mode == 0
            && error.contains("[rejected]")
            && (error.contains("non-fast-forward") || error.contains("fetch first"))
        {
            let local = source
                .strip_prefix("refs/heads/")
                .unwrap_or(&self.repo.branch)
                .to_owned();
            let message = format!(
                "'{local}' is behind '{name}/{destination}'. Update your branch by doing a Pull."
            );
            self.ask(
                message,
                &[
                    ("Pull", Positive),
                    ("Force Push", Negative),
                    ("Cancel", Neutral),
                ],
                move |app, choice| {
                    if choice == "Force Push" {
                        form.mode = 1;
                        app.submit(form);
                    } else {
                        let current = local == app.repo.branch;
                        let pull_and_retry = move |app: &mut Self, mode| {
                            let mut pull = form.clone();
                            pull.action = if current {
                                Action::Pull
                            } else {
                                Action::FastForwardBranch
                            };
                            pull.mode = mode;
                            pull.values[2] = format!("refs/heads/{local}");
                            app.task(
                                Operation::for_form(&pull, &app.repo),
                                pull.kind(),
                                false,
                                move |root| {
                                    let mut done = pull.run(root)?;
                                    done.push = Some(form);
                                    Ok(done)
                                },
                            );
                        };
                        if current {
                            app.ask(
                                "",
                                &[
                                    ("Pull (fast-forward if possible)", Positive),
                                    ("Pull (fast-forward only)", Positive),
                                    ("Pull (rebase)", Positive),
                                    ("Cancel", Neutral),
                                ],
                                move |app, choice| {
                                    pull_and_retry(
                                        app,
                                        match choice {
                                            "Pull (rebase)" => 1,
                                            "Pull (fast-forward only)" => 2,
                                            _ => 0,
                                        },
                                    )
                                },
                            );
                        } else {
                            pull_and_retry(app, 0);
                        }
                    }
                },
            );
            return true;
        }
        false
    }

    pub(crate) fn ask_delete_remote_tags(&mut self, tag: String, targets: Vec<(String, String)>) {
        self.ask(format!("The tag was deleted locally. Would you also like to delete tags named \"{tag}\" from your remote repos?"),
            &[("Delete all", Negative), ("Cancel", Neutral)], move |app, _| {
                app.task("Delete remote tags", RecordKind::None, false, move |root| {
                    let full = format!("refs/tags/{tag}");
                    let mut results = Vec::new();
                    for (remote, id) in targets {
                        let lease = format!("--force-with-lease={full}:{id}");
                        let result = git::console_output(root, &["push", "--no-follow-tags", &lease, "--delete", "--", &remote, &full], None);
                        results.push(result.map_err(|e| format!("{remote}: {e}")));
                    }
                    let errors: Vec<_> = results.into_iter().filter_map(Result::err).collect();
                    if errors.is_empty() { Ok(Done::text(String::new())) } else { Err(errors.join("\n")) }
                });
            });
    }
}
