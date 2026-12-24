use crate::{
    activity::notification::Operation,
    comparison::ComparisonKind,
    git::{self, display_ref as display},
    operations::{merge, revision, Action, Done},
    paint::{Neutral, Positive},
    workspace::{Dialog, Workspace},
};
use eframe::egui::Ui;

#[derive(Clone)]
pub struct DropTarget {
    pub source: String,
    pub target: String,
}
fn local(s: &str) -> Option<&str> {
    s.strip_prefix("refs/heads/")
}
impl Workspace {
    fn compare_drop(&mut self, source: &str, target: &str) {
        let branch = |r: &str| local(r).is_some() || r.starts_with("refs/remotes/");
        let kind = if branch(source) && branch(target) {
            ComparisonKind::Branches
        } else {
            ComparisonKind::Revisions
        };
        self.open_comparison(kind, source, target);
    }

    pub fn dropped_ref(&mut self, source: &str, target: &str) {
        if source == target {
            return;
        }
        let target = if target == self.repo.head && !self.repo.branch.is_empty() {
            format!("refs/heads/{}", self.repo.branch)
        } else {
            target.to_owned()
        };
        if local(&target).is_none() && local(source).is_none() {
            self.compare_drop(source, &target);
            return;
        }
        self.dialog = Some(Dialog::Drop(DropTarget {
            source: source.into(),
            target,
        }));
    }

    pub fn drop_dialog(&mut self, ui: &mut Ui, d: &mut DropTarget) -> bool {
        if let Some(target) = local(&d.target) {
            let source = self.repo.merge_source(&d.source);
            if ui
                .add(Positive.button(format!("Merge {} into {target}", display(source))))
                .clicked()
            {
                d.source = source.to_owned();
                self.choose_drop(d, Action::Merge);
                return true;
            }
            if ui
                .add(Positive.button(format!("Cherry-pick the selected commit onto {target}")))
                .clicked()
            {
                match revision(&self.repo.root, &d.source) {
                    Ok(id) => {
                        self.ask_commits(Action::Pick, vec![id], String::new(), Some(target.into()))
                    }
                    Err(e) => self.report_error("Cherry-pick commit", e),
                }
                return true;
            }
        }
        if let Some(source) = local(&d.source) {
            if ui
                .add(Positive.button(format!("Rebase {source} onto {}", display(&d.target))))
                .clicked()
            {
                self.choose_drop(d, Action::Rebase);
                return true;
            }
        }
        if ui.add(Neutral.button("Compare changes")).clicked() {
            self.compare_drop(&d.source, &d.target);
            return true;
        }
        false
    }

    fn choose_drop(&mut self, d: &DropTarget, action: Action) {
        let merging = action == Action::Merge;
        let (branch, other) = if merging {
            (&d.target, &d.source)
        } else {
            (&d.source, &d.target)
        };
        let Some(branch) = local(branch).map(str::to_owned) else {
            return;
        };
        let head = self.repo.head.clone();
        let current = self.repo.branch.clone();
        let changing_branch = current != branch;
        let dirty = !self.repo.changes.is_empty();
        let detail = if merging {
            format!("{} into {branch}", display(other))
        } else {
            format!("{branch} onto {}", display(other))
        };
        let other = other.clone();
        let (Ok(tip), Ok(other_tip)) = (
            revision(&self.repo.root, &format!("refs/heads/{branch}")),
            revision(&self.repo.root, &other),
        ) else {
            self.report_error(
                action.spec().title,
                "The selected revision no longer exists.",
            );
            return;
        };
        let conflicts = merging
            && changing_branch
            && git::command(&self.repo.root)
                .args(["merge-tree", "--write-tree", &tip, &other_tip])
                .output()
                .is_ok_and(|out| out.status.code() == Some(1));
        let prompt = if conflicts {
            Some(format!("Merge conflicts detected. To proceed with the merge, you must stash any changes and checkout branch {branch}. Do you want to do this now?"))
        } else if !merging && changing_branch {
            let before = if dirty {
                "stash any changes and checkout"
            } else {
                "checkout"
            };
            Some(format!("To start the rebase, you must {before} branch \"{branch}\". Do you want to do this now?"))
        } else {
            None
        };
        let run = move |app: &mut Self| {
            app.task(
                Operation::Git(action, detail),
                git::RecordKind::None,
                false,
                move |root| {
                    if revision(root, "HEAD")? != head
                        || git::git(root, &["branch", "--show-current"])? != current
                        || revision(root, &format!("refs/heads/{branch}"))? != tip
                        || merging && revision(root, &other)? != other_tip
                    {
                        return Err("The selected branches changed. Repeat the drag.".into());
                    }
                    if changing_branch && (conflicts || !merging) {
                        let changes = git::git(root, &["status", "--porcelain"])?;
                        if !changes.is_empty() {
                            if !dirty && !conflicts {
                                return Err("The working tree changed. Repeat the drag.".into());
                            }
                            git::console_output(
                                root,
                                &[
                                    "stash",
                                    "push",
                                    "--include-untracked",
                                    "-m",
                                    &format!("Auto stash before checkout of {branch}"),
                                ],
                                None,
                            )?;
                        }
                    }
                    if changing_branch {
                        git::git(root, &["switch", "--", &branch])?;
                    }
                    let output = if merging {
                        merge(root, &other, 0)
                    } else {
                        git::console_output(root, &["rebase", "--autostash", &other_tip], None)
                    };
                    output.map(Done::text)
                },
            );
        };
        if let Some(message) = prompt {
            let buttons = if merging {
                &[("Yes", Positive), ("No", Neutral)]
            } else {
                &[("Start Rebase", Positive), ("No", Neutral)]
            };
            self.ask(message, buttons, move |app, answer| {
                if answer != "No" {
                    run(app);
                }
            });
        } else {
            run(self);
        }
    }
}
