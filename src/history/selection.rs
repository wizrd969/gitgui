use crate::{
    git::{self, Change, Commit, Result},
    workspace::{View, Workspace},
};
use eframe::egui::Modifiers;
use std::{collections::HashSet, path::Path};

pub struct CommitSelection {
    pub ids: Vec<String>, // Graph order, newest descendants first.
    anchor: String,
    pub contains_merge: bool,
    pub range: Option<(String, String)>,
    pub by_path: git::ChangesByPath,
}

impl CommitSelection {
    pub fn compares_pair(&self) -> bool {
        self.ids.len() == 2 && self.range.as_ref().is_some_and(|(a, _)| *a == self.ids[1])
    }

    fn load_files(
        &mut self,
        root: &Path,
        commits: &[&Commit],
        compare_pair: bool,
    ) -> Result<Vec<Change>> {
        let newest = commits[0];
        let oldest = commits[commits.len() - 1];
        let base = if compare_pair && commits.len() == 2 {
            Some(oldest.id.clone())
        } else if commits
            .windows(2)
            .all(|pair| pair[0].parents.first() == Some(&pair[1].id))
        {
            Some(match oldest.parents.first() {
                Some(parent) => parent.clone(),
                None => git::txt(&git::execute(
                    root,
                    &["hash-object", "-t", "tree", "--stdin"],
                    Some(&[]),
                )?)
                .trim()
                .to_owned(),
            })
        } else {
            None
        };
        if let Some(base) = base {
            let files = git::changed_between(root, &base, &newest.id)?;
            self.range = Some((base, newest.id.clone()));
            return Ok(files);
        }
        self.by_path = git::changes_by_commit(root, &self.ids)?;
        Ok(self
            .by_path
            .values()
            .map(|edits| {
                let mut file = edits[0].1.clone();
                if edits
                    .iter()
                    .any(|(_, f)| f.x != file.x || f.old != file.old)
                {
                    file.x = 'M';
                    file.old = None;
                }
                file
            })
            .collect())
    }
}

impl Workspace {
    pub(crate) fn visible_commits<'a>(
        &'a self,
        term: &'a str,
    ) -> impl DoubleEndedIterator<Item = usize> + 'a {
        self.repo
            .commits
            .iter()
            .enumerate()
            .filter_map(move |(i, c)| {
                let matches =
                    self.branch_edit.is_some() && c.id == self.selected
                        || !self.repo.graph[i].hidden
                            && (term.is_empty()
                                || c.id.starts_with(term)
                                || c.subject.to_lowercase().contains(term)
                                || c.author.to_lowercase().contains(term)
                                || c.email.to_lowercase().contains(term)
                                || self.repo.labels.get(&c.id).into_iter().flatten().any(|&r| {
                                    self.repo.refs[r].label.to_lowercase().contains(term)
                                }));
                matches.then_some(i)
            })
    }

    pub(crate) fn commit_selected(&self, id: &str) -> bool {
        self.selected == id
            || self
                .multi
                .as_ref()
                .is_some_and(|group| group.ids.iter().any(|s| s == id))
    }

    pub(crate) fn select_graph_commit(&mut self, index: usize, modifiers: Modifiers) {
        let id = self.repo.commits[index].id.clone();
        let toggle = modifiers.command || modifiers.ctrl;
        if self.selected.is_empty()
            || !modifiers.shift && !toggle
            || self.repo.commits[index].stash.is_some()
            || self
                .repo
                .commit(&self.selected)
                .is_some_and(|c| c.stash.is_some())
        {
            self.select(&id);
            return;
        }
        let mut anchor = self
            .multi
            .as_ref()
            .map_or(&self.selected, |s| &s.anchor)
            .clone();
        let mut ids: HashSet<String> = if toggle {
            self.multi.as_ref().map_or_else(
                || HashSet::from([self.selected.clone()]),
                |s| s.ids.iter().cloned().collect(),
            )
        } else {
            HashSet::new()
        };
        if modifiers.shift {
            let term = self.search.as_deref().unwrap_or("").trim().to_lowercase();
            let Some(start) = self
                .visible_commits(&term)
                .find(|&i| self.repo.commits[i].id == anchor)
            else {
                self.select(&id);
                return;
            };
            let span = start.min(index)..=start.max(index);
            ids.extend(
                self.visible_commits(&term)
                    .filter(|i| span.contains(i) && self.repo.commits[*i].stash.is_none())
                    .map(|i| self.repo.commits[i].id.clone()),
            );
        } else {
            if ids.len() == 1 && ids.contains(&id) {
                return;
            }
            if !ids.remove(&id) {
                ids.insert(id.clone());
            }
            anchor = id.clone();
        }
        self.set_commit_selection(&ids, &anchor, &id, true);
    }

    pub(crate) fn toggle_pair_comparison(&mut self) {
        if let Some(group) = &self.multi {
            let ids = group.ids.iter().cloned().collect();
            self.set_commit_selection(
                &ids,
                &group.anchor.clone(),
                &self.selected.clone(),
                !group.compares_pair(),
            );
        }
    }

    fn set_commit_selection(
        &mut self,
        ids: &HashSet<String>,
        anchor: &str,
        focus: &str,
        compare_pair: bool,
    ) {
        let commits: Vec<_> = self
            .repo
            .commits
            .iter()
            .filter(|c| ids.contains(&c.id))
            .collect();
        match commits.as_slice() {
            [] => self.select_default(),
            [c] => self.select(&c.id.clone()),
            _ => {
                let focus = if commits.iter().any(|c| c.id == focus) {
                    focus
                } else {
                    &commits[0].id
                };
                let anchor = if commits.iter().any(|c| c.id == anchor) {
                    anchor
                } else {
                    focus
                };
                let mut group = CommitSelection {
                    ids: commits.iter().map(|c| c.id.clone()).collect(),
                    anchor: anchor.to_owned(),
                    contains_merge: commits.iter().any(|c| c.parents.len() > 1),
                    range: None,
                    by_path: Default::default(),
                };
                let files = group.load_files(&self.repo.root, &commits, compare_pair);
                self.selected = focus.to_owned();
                self.multi = Some(group);
                self.selected_file = None;
                self.branch_edit = None;
                self.message_edit = None;
                self.message.clear();
                self.stats.clear();
                self.view = View::Graph;
                match files {
                    Ok(mut files) => {
                        git::sort_changes(&mut files);
                        self.details = files;
                    }
                    Err(error) => {
                        self.details.clear();
                        self.report_error("Read selected commits", error);
                    }
                }
            }
        }
    }

    pub(crate) fn prune_commit_selection(&mut self) -> bool {
        let Some(group) = &self.multi else {
            return false;
        };
        let ids: HashSet<_> = group.ids.iter().cloned().collect();
        if self
            .repo
            .commits
            .iter()
            .filter(|c| ids.contains(&c.id))
            .count()
            == ids.len()
        {
            return false;
        }
        self.set_commit_selection(&ids, &group.anchor.clone(), &self.selected.clone(), true);
        true
    }
}
