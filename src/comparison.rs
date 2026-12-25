use crate::{
    diff::{Diff, Side},
    file_list::{FileList, FileStatus, MERGE_ROWS},
    git::{self, Change, Result},
    operations::revision,
    paint::*,
    workspace::{View, Workspace},
};
use eframe::egui::{self, vec2, Align, Frame, Layout, Margin, RichText, Ui};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub enum ComparisonKind {
    Branches,
    Revisions,
    WorkingDirectory,
}

impl ComparisonKind {
    fn title(self) -> &'static str {
        match self {
            Self::Branches => "Compare branches",
            Self::Revisions => "Compare revisions",
            Self::WorkingDirectory => "Compare with working directory",
        }
    }
}

struct Changes {
    files: Vec<Change>,
    side: Side,
    selection: Option<(PathBuf, Result<Diff>)>,
    _worktree_index: Option<tempfile::TempDir>,
}

impl Changes {
    fn load(root: &Path, kind: ComparisonKind, pair: &[String; 2]) -> Result<Self> {
        let left = revision(root, &pair[0])?;
        let (mut files, side, index) = match kind {
            ComparisonKind::WorkingDirectory => {
                let (files, index) = git::changed_in_worktree(root, &left)?;
                let side = Side::WorkingDirectory {
                    base: left,
                    index: index.path().join("index"),
                };
                (files, side, Some(index))
            }
            ComparisonKind::Branches | ComparisonKind::Revisions => {
                let right = revision(root, &pair[1])?;
                // A merge request shows what the source changed since the branches diverged.
                let (base, tip) = if matches!(kind, ComparisonKind::Branches) {
                    let base = git::git(root, &["merge-base", &right, &left])
                        .map_err(|e| format!("Could not find a common ancestor.\n{e}"))?;
                    (base, left)
                } else {
                    (left, right)
                };
                (
                    git::changed_between(root, &base, &tip)?,
                    Side::Compare(base, tip),
                    None,
                )
            }
        };
        files.sort_by(|a, b| a.path.cmp(&b.path));
        let mut changes = Self {
            files,
            side,
            selection: None,
            _worktree_index: index,
        };
        if let Some(first) = changes.files.first().cloned() {
            changes.select(root, first);
        }
        Ok(changes)
    }

    fn select(&mut self, root: &Path, file: Change) {
        self.selection = Some((file.path.clone(), Diff::load(root, file, self.side.clone())));
    }

    fn tree_id(&self, root: &Path) -> egui::Id {
        egui::Id::new(("comparison-tree", root, &self.side))
    }

    fn tree(&mut self, ui: &mut Ui, root: &Path) {
        let mut clicked = None;
        FileList::TREE.show(
            ui,
            self.tree_id(root),
            &self.files,
            MERGE_ROWS,
            |f| (&f.path, FileStatus::from_change(f, f.x)),
            |ui, f, status| {
                let selected = self
                    .selection
                    .as_ref()
                    .is_some_and(|(path, _)| *path == f.path);
                if FileList::TREE
                    .row(ui, &f.path, MERGE_ROWS, selected, status)
                    .clicked()
                {
                    clicked = Some(f.clone());
                }
            },
        );
        if let Some(file) = clicked {
            self.select(root, file);
        }
    }
}

pub struct Comparison {
    kind: ComparisonKind,
    pair: [String; 2],
    input: [String; 2],
    changes: Result<Changes>,
    split: bool,
}

fn revision_picker(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    input: &mut String,
    refs: &[git::Reference],
    width: f32,
) -> bool {
    let mut changed = false;
    combo_box(label)
        .selected_text(if value.is_empty() {
            "Choose revision"
        } else {
            git::display_ref(value)
        })
        .width(width)
        .truncate()
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_menu(ui, |ui| {
            let field = ui.add(
                egui::TextEdit::singleline(input)
                    .hint_text(hint("Branch, tag or commit"))
                    .desired_width(ui.available_width()),
            );
            if field.lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                && !input.trim().is_empty()
            {
                *value = input.trim().to_owned();
                input.clear();
                changed = true;
            }
            for reference in refs {
                if ui
                    .selectable_label(*value == reference.full, git::display_ref(&reference.full))
                    .on_hover_text(&reference.full)
                    .clicked()
                {
                    value.clone_from(&reference.full);
                    input.clear();
                    changed = true;
                }
            }
        })
        .response
        .on_hover_text(value.as_str());
    if changed {
        ui.memory_mut(|m| m.close_popup());
    }
    changed
}

impl Comparison {
    pub(crate) fn show(&mut self, ui: &mut Ui, repo: &git::Repo) -> bool {
        let mut back = false;
        ui.spacing_mut().item_spacing = vec2(0., 0.);
        Frame::NONE
            .fill(TOOLBAR)
            .inner_margin(Margin::symmetric(14, 8))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.set_min_width(ui.available_width());
                    ui.set_min_height(26.);
                    ui.spacing_mut().item_spacing = vec2(8., 4.);
                    back = ui
                        .add(Neutral.button("Back to history"))
                        .on_hover_text("Esc")
                        .clicked();
                    ui.label(RichText::new(self.kind.title()).strong().color(BRIGHT));
                    if ui.available_width() < 300. {
                        ui.end_row();
                    }
                    let labels = match self.kind {
                        ComparisonKind::Branches => ["Source", "Target"],
                        ComparisonKind::Revisions | ComparisonKind::WorkingDirectory => {
                            ["From", "To"]
                        }
                    };
                    let width = ((ui.available_width() - 145.) * 0.5).clamp(70., 225.);
                    let mut changed = false;
                    for (i, label) in labels.into_iter().enumerate() {
                        if i == 1 {
                            ui.label(RichText::new("→").font(icon_font(13.)).color(MUTED));
                        }
                        ui.label(RichText::new(label).color(MUTED));
                        if i == 1 && matches!(self.kind, ComparisonKind::WorkingDirectory) {
                            ui.label("Working directory");
                            continue;
                        }
                        changed |= ui
                            .allocate_ui_with_layout(
                                vec2(width, 26.),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    revision_picker(
                                        ui,
                                        label,
                                        &mut self.pair[i],
                                        &mut self.input[i],
                                        &repo.refs,
                                        width,
                                    )
                                },
                            )
                            .inner;
                    }
                    if changed {
                        self.changes = Changes::load(&repo.root, self.kind, &self.pair);
                    }
                });
            });
        divider(ui);
        let content_style = ui.style().clone();
        style_panel_edge(ui.style_mut());
        egui::SidePanel::left("comparison-files")
            .default_width(250.)
            .width_range(140.0..=(ui.available_width() * 0.45).max(140.))
            .frame(slab(PANEL))
            .show_inside(ui, |ui| {
                ui.set_style(content_style.clone());
                Frame::NONE
                    .inner_margin(Margin::symmetric(12, 3))
                    .show(ui, |ui| {
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 25.),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 4.;
                                if let Ok(changes) = &self.changes {
                                    FileList::TREE.folder_button(
                                        ui,
                                        changes.tree_id(&repo.root),
                                        MERGE_ROWS,
                                        changes.files.iter().map(|f| f.path.as_path()),
                                    );
                                    ui.label(
                                        RichText::new(changes.files.len().to_string()).color(MUTED),
                                    );
                                }
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new("Changed files")
                                                .font(section_font(13.))
                                                .color(BRIGHT),
                                        )
                                        .truncate(),
                                    );
                                });
                            },
                        );
                    });
                divider(ui);
                if let Ok(changes) = &mut self.changes {
                    changes.tree(ui, &repo.root);
                }
            });
        ui.set_style(content_style);
        egui::CentralPanel::default()
            .frame(slab(CANVAS))
            .show_inside(ui, |ui| {
                let (message, color) = match &mut self.changes {
                    Ok(changes) => match &mut changes.selection {
                        Some((_, Ok(diff))) => {
                            diff.review(ui, &repo.root, &mut self.split);
                            return;
                        }
                        Some((_, Err(e))) => (e.as_str(), RED),
                        None => ("No changed files between these revisions.", MUTED),
                    },
                    Err(_) if self.pair.iter().any(String::is_empty) => {
                        ("Choose two revisions to compare.", MUTED)
                    }
                    Err(e) => (e.as_str(), RED),
                };
                ui.centered_and_justified(|ui| ui.colored_label(color, message));
            });
        !back
    }
}

impl Workspace {
    pub(crate) fn open_comparison(&mut self, kind: ComparisonKind, left: &str, right: &str) {
        let pair = [left.to_owned(), right.to_owned()];
        let changes = Changes::load(&self.repo.root, kind, &pair);
        self.log_activity(
            kind.title(),
            &format!("{} → {}", git::display_ref(left), git::display_ref(right)),
        );
        self.view = View::Compare(Comparison {
            kind,
            pair,
            input: Default::default(),
            changes,
            split: false,
        });
    }
}
