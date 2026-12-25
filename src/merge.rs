mod editor;
use crate::{
    code_editor::{CodeEditor, SourceSelection},
    diff::Side,
    edit,
    file_list::{FileStatus, MERGE_ROWS},
    git::{self, Change, RecordKind},
    menu,
    merge_lines::LineMerge,
    operations::Done,
    paint::*,
    syntax::Language,
    workspace::Workspace,
};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, Frame, Layout, Margin, Rect, RichText, Sense, Stroke,
    TopBottomPanel, Ui,
};
use std::path::{Path, PathBuf};

pub struct Conflict {
    pub path: PathBuf,
    original: Option<Vec<u8>>,
    ancestor: Option<Vec<u8>>,
    stages: Vec<u8>,
    ours: Option<Vec<u8>>,
    theirs: Option<Vec<u8>>,
    pub text: Option<String>,
    chosen: Option<usize>,
    lines: Option<Box<LineMerge>>,
    source_selection: [SourceSelection; 2],
    editor: CodeEditor,
}

impl Conflict {
    pub fn load(root: &Path, path: PathBuf) -> git::Result<Self> {
        let original = edit::read_working_file(root, &path)?;
        let stages = git::execute(
            root,
            &git::with_path(&["ls-files", "--unmerged", "-z"], &path),
            None,
        )?;
        if stages.is_empty() {
            return Err("This file is already resolved.".into());
        }
        let mut base = None;
        let mut ours = None;
        let mut theirs = None;
        for entry in stages.split(|b| *b == 0).filter(|v| !v.is_empty()) {
            let header = entry.split(|b| *b == b'\t').next().unwrap_or_default();
            let fields = std::str::from_utf8(header).map_err(|e| e.to_string())?;
            let mut fields = fields.split(' ');
            let (_, Some(oid), stage) = (fields.next(), fields.next(), fields.next()) else {
                return Err("Could not read conflict stages from Git.".into());
            };
            let side = match stage {
                Some("1") => &mut base,
                Some("2") => &mut ours,
                Some("3") => &mut theirs,
                _ => continue,
            };
            *side = Some(git::execute(root, &["cat-file", "blob", oid], None)?);
        }
        let mut text = original
            .as_deref()
            .and_then(version_text)
            .map(str::to_owned);
        let mut lines = None;
        let versions =
            [&ours, &theirs, &base].map(|v| version_text(v.as_deref().unwrap_or_default()));
        if let [Some(left), Some(right), Some(base)] = versions {
            if original.is_none() || text.is_some() {
                let working = text.as_deref().unwrap_or_default();
                let marker_size = if working.lines().any(|l| l.starts_with('<')) {
                    let attr = git::execute(
                        root,
                        &git::with_path(&["check-attr", "-z", "conflict-marker-size"], &path),
                        None,
                    )?;
                    attr.split(|b| *b == 0)
                        .nth(2)
                        .and_then(|v| std::str::from_utf8(v).ok())
                        .and_then(|s| s.parse::<usize>().ok())
                        .filter(|n| *n > 0)
                        .unwrap_or(7)
                } else {
                    7
                };
                let (merge, output) = LineMerge::load(
                    root,
                    Language::for_path(&path),
                    [left, right],
                    base,
                    working,
                    marker_size,
                )?;
                lines = Some(Box::new(merge));
                if text.is_some() {
                    text = Some(output);
                }
            }
        }
        Ok(Self {
            path,
            original,
            stages,
            ancestor: base,
            ours,
            theirs,
            text,
            chosen: None,
            lines,
            source_selection: Default::default(),
            editor: CodeEditor::default(),
        })
    }

    fn result(&self) -> Option<&[u8]> {
        self.text
            .as_ref()
            .map(|s| s.as_bytes())
            .or(match self.chosen {
                Some(0) => self.ours.as_deref(),
                Some(1) => self.theirs.as_deref(),
                Some(2) => self.ancestor.as_deref(),
                _ => None,
            })
    }

    fn save(
        &self,
        contents: Option<&[u8]>,
    ) -> impl FnOnce(&Path) -> git::Result<Done> + Send + 'static {
        let path = self.path.clone();
        let original = self.original.clone();
        let result = contents.or_else(|| self.result());
        let checkout = match self.chosen {
            Some(0) if self.ours.is_some() && result == self.ours.as_deref() => {
                Some(&["checkout", "--ours"][..])
            }
            Some(1) if self.theirs.is_some() && result == self.theirs.as_deref() => {
                Some(&["checkout", "--theirs"][..])
            }
            Some(2) if self.ancestor.is_some() && result == self.ancestor.as_deref() => {
                Some(&["checkout-index", "--force", "--stage=1"][..])
            }
            _ => None,
        };
        let result = result.filter(|_| checkout.is_none()).map(<[u8]>::to_vec);
        let stages = self.stages.clone();
        move |root| {
            let current = git::execute(
                root,
                &git::with_path(&["ls-files", "--unmerged", "-z"], &path),
                None,
            )?;
            if current != stages {
                return Err("The conflict has changed. Reopen the file to continue.".into());
            }
            if let Some(side) = checkout {
                if edit::read_working_file(root, &path)? != original {
                    return Err("The file has changed on disk. Reopen it to continue.".into());
                }
                git::execute(root, &git::with_path(side, &path), None)?;
            } else {
                edit::write_working_file(root, &path, original.as_deref(), result.as_deref())?;
            }
            git::execute(root, &git::with_path(&["add", "-A"], &path), None)?;
            Ok(Done::text(String::new()))
        }
    }
}

impl Workspace {
    pub(crate) fn open_conflict(&mut self, mut file: Conflict) {
        self.selected_file = None;
        if file.ours.is_some() == file.theirs.is_some() {
            self.view = crate::workspace::View::Conflict(file);
            return;
        }
        let ours = file.ours.is_some();
        let current = self.repo.current();
        let incoming =
            self.repo
                .merge_parents
                .get(1)
                .and_then(|id| {
                    self.repo.refs.iter().find(|r| {
                        r.kind == git::RefType::Branch && &r.id == id && r.label != current
                    })
                })
                .map(|r| r.label.as_str())
                .or(self.repo.stash_restore.as_ref().map(|_| "the stash"));
        let (modified, deleted) = if ours {
            (current, incoming.unwrap_or("the other"))
        } else {
            (incoming.unwrap_or("one branch"), current)
        };
        let (message, buttons) = if file.ancestor.is_some() {
            (
                format!(
                    "{} has been modified on {modified}, but deleted on {deleted}.",
                    file.path.display()
                ),
                &[
                    ("Keep Modified Version", Positive),
                    ("Delete The File", Negative),
                    ("Keep Base Version", Neutral),
                    ("Cancel", Neutral),
                ][..],
            )
        } else {
            (
                format!(
                    "{} was unable to determine whether to keep {}, would you like to keep it?",
                    crate::APP_NAME,
                    file.path.display()
                ),
                &[
                    ("Keep New Version", Positive),
                    ("Delete The File", Negative),
                    ("Cancel", Neutral),
                ][..],
            )
        };
        file.text = None;
        self.ask(message, buttons, move |app, choice| {
            file.chosen = match choice {
                "Keep Base Version" => Some(2),
                "Delete The File" => None,
                _ => Some(usize::from(!ours)),
            };
            app.task("Resolve conflict", RecordKind::None, false, file.save(None));
        });
    }

    fn abort_stash_button(&mut self, ui: &mut Ui, size: egui::Vec2) {
        const LABEL: &str = "Abort Stash Restore";
        if ui
            .add(Negative.button(LABEL).min_size(size))
            .on_hover_text(
                "Undo changes from this stash, including resolved files. Keep the stash.",
            )
            .clicked()
        {
            if let Some(restore) = self.repo.stash_restore.clone() {
                self.task(LABEL, RecordKind::None, false, move |root| {
                    Ok(Done {
                        aborted_stash: true,
                        ..Done::text(restore.abort(root)?)
                    })
                });
            }
        }
    }

    pub fn merge_inspector(&mut self, ui: &mut Ui) {
        let conflicts: Vec<_> = self
            .repo
            .changes
            .iter()
            .filter(|f| f.conflict())
            .map(|f| f.path.clone())
            .collect();
        let browsing = !self.selected.is_empty();
        let reverting = self.repo.revert_head.is_some();
        let restoring = self.repo.stash_restore.is_some();
        let staged = self.repo.changes.iter().filter(|f| f.staged()).count();
        let skip = reverting && conflicts.is_empty() && staged == 0;
        let ready =
            conflicts.is_empty() && (!reverting || skip || !self.draft.title.trim().is_empty());
        let op = self.repo.op.clone();
        let abort = if reverting {
            "Abort Revert"
        } else {
            "Abort Merge"
        };
        let label = if browsing {
            format!("Return to {op}")
        } else if restoring {
            "Resolve Conflicts".into()
        } else if skip {
            "Skip Commit".into()
        } else if reverting {
            self.commit_caption(staged)
        } else if conflicts.is_empty() {
            "Commit Merge".into()
        } else {
            "No Changes to Merge".into()
        };
        let compact = ui.available_width()
            < if restoring {
                328.
            } else if reverting {
                300.
            } else {
                232.
            };
        TopBottomPanel::bottom("merge-actions")
            .exact_height(if compact { 73. } else { 60. })
            .show_separator_line(false)
            .frame(
                Frame::NONE
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(10, if compact { 8 } else { 10 })),
            )
            .show_inside(ui, |ui| {
                let layout = if compact {
                    Layout::top_down(Align::Min)
                } else {
                    Layout::left_to_right(Align::Center)
                };
                ui.with_layout(layout, |ui| {
                    ui.spacing_mut().item_spacing = vec2(5., 4.);
                    let w = if compact {
                        ui.available_width()
                    } else {
                        (ui.available_width() - 5.) / 2.
                    };
                    let size = vec2(w, if compact { 26. } else { 40. });
                    let role = if browsing || skip { Neutral } else { Positive };
                    let finish = ui.add_enabled(
                        browsing || restoring || ready,
                        role.button(label).min_size(size),
                    );
                    if finish.clicked() {
                        if browsing {
                            self.select("");
                            self.scroll_to_wip = true;
                        } else if restoring {
                            if let Some(path) = conflicts.first() {
                                self.resolve(path.clone());
                            }
                        } else if skip {
                            self.sequence("skip");
                        } else {
                            self.commit(false);
                        }
                    }
                    if restoring {
                        self.abort_stash_button(ui, size);
                    } else if ui.add(Negative.button(abort).min_size(size)).clicked() {
                        if let Some(target) = self.repo.revert_head.clone() {
                            self.task(abort, RecordKind::None, false, move |root| {
                                git::verify_revert(root, &target)?;
                                git::console_output(root, &["revert", "--abort"], None)
                                    .map(Done::text)
                            });
                        } else {
                            self.command(abort, RecordKind::None, git::args(&[&op, "--abort"]));
                        }
                    }
                });
            });
        if browsing {
            self.commit_details(ui);
            return;
        }
        if reverting && conflicts.is_empty() {
            self.working_inspector(ui);
            return;
        }
        let resolved = self.repo.resolved_files.clone();
        let title = if !conflicts.is_empty() {
            "Merge conflicts detected"
        } else if !resolved.is_empty() {
            "All conflicts resolved"
        } else {
            "Merge in progress"
        };
        let (header, _) = frame(ui, vec2(ui.available_width(), 35.), Sense::hover());
        let p = ui.painter_at(header.intersect(ui.clip_rect()));
        let text = egui::WidgetText::from(RichText::new(title).color(BRIGHT).size(13.).strong())
            .into_galley(
                ui,
                Some(egui::TextWrapMode::Truncate),
                header.width() - 28.,
                egui::TextStyle::Body,
            );
        let start = header.center().x - (text.size().x + 22.) * 0.5;
        let (symbol, color) = if conflicts.is_empty() {
            ("merge", GREEN)
        } else {
            ("warning", WARNING)
        };
        glyph(&p, pos2(start + 8., header.center().y), symbol, 15., color);
        p.galley(
            pos2(start + 22., header.center().y - text.size().y * 0.5),
            text,
            BRIGHT,
        );
        divider(ui);

        if restoring {
            Frame::NONE
                .fill(mix(PANEL, AMBER, 0.09))
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(
                            "Your stash was kept. Resolve the conflicts or abort the restore.",
                        )
                        .color(BRIGHT),
                    );
                });
        }
        self.commit_composer(ui);

        let height = ui.available_height();
        scroll::vertical(ui, "merge-file-groups")
            .min_scrolled_height(0.)
            .show(ui, |ui| {
                let bottom = ui.cursor().top() + height;
                Frame::NONE
                    .inner_margin(Margin {
                        top: 12,
                        ..Margin::symmetric(9, 0)
                    })
                    .show(ui, |ui| {
                        self.merge_files.controls(ui);
                        let stack_actions = compact
                            || (self.merge_files.tree
                                && ui.available_width() < 280.
                                && conflicts.iter().any(|p| p.components().nth(1).is_some()));
                        let header = if stack_actions && !conflicts.is_empty() {
                            49.
                        } else {
                            30.
                        };
                        let height = (bottom - ui.cursor().top()).max(header + 30.);
                        let first = if self.folded.contains("Conflicted Files") {
                            header
                        } else if self.folded.contains("Resolved Files") {
                            height - 30.
                        } else {
                            height / 2.
                        };
                        self.merge_file_group(ui, false, conflicts, first, header);
                        self.merge_file_group(ui, true, resolved, height - first, 30.);
                    });
            });
    }

    fn merge_file_group(
        &mut self,
        ui: &mut Ui,
        resolved: bool,
        mut paths: Vec<PathBuf>,
        height: f32,
        header: f32,
    ) {
        let name = if resolved {
            "Resolved Files"
        } else {
            "Conflicted Files"
        };
        let (r, _) = frame(ui, vec2(ui.available_width(), header), Sense::hover());
        let title_row = Rect::from_min_size(r.min, vec2(r.width(), 28.));
        let mark = !resolved && !paths.is_empty();
        let action_size = vec2(118., 21.);
        let action_rect = if header > 30. {
            Rect::from_min_size(pos2(r.left() + 4., r.bottom() - 22.), action_size)
        } else {
            Rect::from_center_size(
                title_row.right_center() - vec2(action_size.x / 2. + 1., 0.),
                action_size,
            )
        };
        let right = if mark && header <= 30. {
            action_rect.left() - 2.
        } else {
            r.right()
        };
        let id = egui::Id::new(("merge-files", resolved, &self.repo.root));
        let mut heading = Rect::from_min_max(title_row.min, pos2(right, title_row.bottom()));
        if self.merge_files.tree && !self.folded.contains(name) {
            let mut actions = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(heading)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            if let Some(button) = self.merge_files.folder_button(
                &mut actions,
                id,
                MERGE_ROWS,
                paths.iter().map(PathBuf::as_path),
            ) {
                heading.max.x = button.rect.left() - 3.;
            }
        }
        let toggle = button_at(ui, heading, ui.id().with(name));
        if toggle.clicked() && !self.folded.remove(name) {
            self.folded.insert(name.into());
        }
        let folded = self.folded.contains(name);
        let p = ui.painter_at(heading.intersect(ui.clip_rect()));
        glyph(
            &p,
            pos2(heading.left() + 8., heading.center().y),
            if folded {
                "section-right"
            } else {
                "section-chev"
            },
            12.,
            TEXT,
        );
        let mut caption =
            egui::text::LayoutJob::simple_singleline(name.into(), section_font(13.5), TEXT);
        caption.append(
            &format!(" ({})", paths.len()),
            0.,
            egui::TextFormat::simple(font(13.5), TEXT),
        );
        let caption = p.layout_job(caption);
        let bounds = Align2::LEFT_CENTER.anchor_size(
            pos2(heading.left() + 18., heading.center().y),
            caption.size(),
        );
        toggle.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::CollapsingHeader, true, caption.text())
        });
        p.galley(bounds.min, caption, TEXT);
        if mark
            && ui
                .put(
                    action_rect,
                    Positive
                        .button("Mark All Resolved")
                        .wrap_mode(egui::TextWrapMode::Truncate),
                )
                .on_hover_text("Stage the current working copies of all conflicted files")
                .clicked()
        {
            self.mark_resolved(None);
        }
        divider(ui);
        if folded {
            return;
        }
        paths.sort();
        let h = (height - header - 1.).max(0.);
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), h),
            Layout::top_down(Align::Min),
            |ui| {
                let status = if resolved {
                    FileStatus::Resolved
                } else {
                    FileStatus::Conflicted
                };
                self.merge_files.show(
                    ui,
                    id,
                    &paths,
                    MERGE_ROWS,
                    |path| (path.as_path(), status),
                    |ui, path, status| {
                        self.merge_file_row(ui, path, status);
                    },
                );
            },
        );
    }

    fn merge_file_row(&mut self, ui: &mut Ui, path: &Path, status: FileStatus) {
        let selected = self
            .selected_file
            .as_ref()
            .is_some_and(|(f, _)| f.path == path);
        let resolved = status == FileStatus::Resolved;
        let response = self.merge_files.row(ui, path, MERGE_ROWS, selected, status);
        if response.clicked() {
            if resolved {
                let file = self
                    .repo
                    .changes
                    .iter()
                    .find(|f| f.path == path)
                    .cloned()
                    .unwrap_or_else(|| Change {
                        x: ' ',
                        y: ' ',
                        path: path.into(),
                        old: None,
                    });
                self.show_diff(file, Side::Index);
            } else {
                self.resolve(path.into());
            }
        }
        if !resolved {
            menu::context(&response, |ui| {
                if menu::item(ui, "Open conflict") {
                    self.resolve(path.into());
                }
                if menu::item(ui, "Mark Resolved") {
                    self.mark_resolved(Some(path));
                }
            });
        }
    }

    fn mark_resolved(&mut self, path: Option<&Path>) {
        let query = ["diff", "--name-only", "--diff-filter=U", "-z"];
        let args = path.map_or_else(|| git::args(&query), |p| git::with_path(&query, p));
        self.task("Mark resolved", RecordKind::None, false, move |root| {
            let files = git::execute(root, &args, None)?;
            if !files.is_empty() {
                git::execute(
                    root,
                    &[
                        "--literal-pathspecs",
                        "add",
                        "-A",
                        "--pathspec-from-file=-",
                        "--pathspec-file-nul",
                    ],
                    Some(&files),
                )?;
            }
            Ok(Done::text(String::new()))
        });
    }
}

fn version_text(bytes: &[u8]) -> Option<&str> {
    if bytes.contains(&0) {
        return None;
    }
    std::str::from_utf8(bytes).ok()
}
