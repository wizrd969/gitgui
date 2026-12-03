use super::{blame::Blame, Diff, FileReport, Side};
use crate::{
    file_list::{FILE_ADDED, FILE_DELETED},
    git::{self, Change, Commit, Repo, Result},
    paint::*,
    workspace::Workspace,
};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, Frame, Layout, Margin, Rect, RichText, Ui,
};
use std::path::{Path, PathBuf};

struct Revision {
    commit: Option<Commit>,
    file: Change,
    bottom: f32,
}

impl Revision {
    fn status(&self) -> Option<(&'static str, Color32)> {
        self.commit.as_ref()?;
        match self.file.x {
            'A' => Some(("ADDED", FILE_ADDED)),
            'D' => Some(("DELETED", FILE_DELETED)),
            'R' => Some(("RENAMED", ACCENT)),
            'C' => Some(("COPIED", ACCENT)),
            _ => None,
        }
    }

    fn diff(&self, root: &Path, origin: &Side) -> Result<Diff> {
        let side = self
            .commit
            .as_ref()
            .map_or_else(|| origin.clone(), |c| Side::Commit(c.id.clone()));
        Diff::load(root, self.file.clone(), side)
    }
}

pub struct FileHistory {
    path: PathBuf,
    origin: Side,
    revisions: Vec<Revision>,
    selected: usize,
    preview: Result<Diff>,
    file_view: bool,
    details: bool,
    blame: Option<Result<Blame>>,
    reveal: bool,
}

impl FileHistory {
    pub fn load(repo: &Repo, file: &Change, side: &Side, mode: FileReport) -> Result<Self> {
        let (revision, working) = match side {
            Side::Commit(id) | Side::Compare(_, id) => (id.as_str(), false),
            _ => (repo.head.as_str(), true),
        };
        let history_path = if working {
            file.old.as_ref().unwrap_or(&file.path)
        } else {
            &file.path
        };
        let mut revisions = Vec::new();
        if working {
            revisions.push(Revision {
                commit: None,
                file: file.clone(),
                bottom: 0.,
            });
        }
        if !revision.is_empty() {
            revisions.extend(
                git::file_history(&repo.root, revision, history_path)?
                    .into_iter()
                    .map(|(commit, file)| Revision {
                        commit: Some(commit),
                        file,
                        bottom: 0.,
                    }),
            );
        }
        let mut bottom = 0.;
        for r in &mut revisions {
            bottom += if r.status().is_some() { 66. } else { 44. };
            r.bottom = bottom;
        }
        let selected = usize::from(working && mode == FileReport::History && revisions.len() > 1);
        let preview = match revisions.get(selected) {
            Some(r) => r.diff(&repo.root, side),
            None => Err("No commits for this file.".into()),
        };
        let file_view = mode == FileReport::Blame;
        // A comparison can show an earlier snapshot than the parent of the deletion.
        let blame = if file_view && preview.as_ref().is_ok_and(|d| &d.side != side) {
            let snapshot = Diff::load(&repo.root, file.clone(), side.clone())?;
            Some(Blame::load(repo, &snapshot))
        } else {
            None
        };
        Ok(Self {
            path: file.path.clone(),
            origin: side.clone(),
            revisions,
            selected,
            preview,
            file_view,
            details: file_view,
            blame,
            reveal: false,
        })
    }

    fn select(&mut self, root: &Path, index: usize) {
        if index != self.selected {
            self.preview = self.revisions[index].diff(root, &self.origin);
            self.selected = index;
            self.blame = None;
        }
    }

    pub fn show(&mut self, ui: &mut Ui, app: &mut Workspace) -> bool {
        let mut keep = true;
        Frame::NONE
            .fill(PANEL)
            .inner_margin(Margin::symmetric(10, 0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(35.);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        keep = !icon(ui, "x", "Close file history").clicked();
                        if self.preview.as_ref().is_ok_and(|d| d.utf8) {
                            ui.label(RichText::new("UTF-8").size(10.).color(DIM));
                            ui.add_space(8.);
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let title = format!("File History: {}", self.path.display());
                            ui.add(
                                egui::Label::new(RichText::new(&title).size(14.).color(BRIGHT))
                                    .truncate(),
                            )
                            .on_hover_text(title);
                        });
                    });
                });
            });
        divider(ui);
        let width = ui.available_width();
        let max_width = (width * 0.44).clamp(1., 450.);
        egui::SidePanel::left(ui.id().with("file-history-list"))
            .default_width(300.)
            .width_range(300_f32.min(max_width)..=max_width)
            .frame(slab(PANEL).inner_margin(10))
            .show_inside(ui, |ui| {
                if let Some(target) = self.commit_list(ui, app) {
                    app.follow_commit(&target);
                    keep = false;
                }
            });
        egui::CentralPanel::default()
            .frame(slab(CANVAS))
            .show_inside(ui, |ui| {
                let key = ui.id().with((&app.repo.root, &self.path, self.selected));
                ui.push_id(key, |ui| self.content(ui, app));
            });
        keep
    }

    fn commit_list(&mut self, ui: &mut Ui, app: &mut Workspace) -> Option<String> {
        let mut pick = self.selected;
        let mut graph = None;
        let mut area = scroll::vertical(ui, ("file-commits", &app.repo.root, &self.path))
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.reveal) {
            area = area.vertical_scroll_offset(
                (self.revisions[pick].bottom - ui.available_height() * 0.5).max(0.),
            );
        }
        area.show_viewport(ui, |ui, viewport| {
            let end = self.revisions.last().map_or(0., |r| r.bottom);
            ui.set_min_height(end + 30.);
            let origin = ui.max_rect().min;
            let width = ui.available_width();
            let first = self
                .revisions
                .partition_point(|r| r.bottom <= viewport.top());
            let mut top = if first == 0 {
                0.
            } else {
                self.revisions[first - 1].bottom
            };
            for (i, rev) in self.revisions.iter().enumerate().skip(first) {
                if top > viewport.bottom() {
                    break;
                }
                let r = Rect::from_min_size(origin + vec2(0., top), vec2(width, rev.bottom - top));
                top = rev.bottom;
                let response = button_at(ui, r, ui.id().with(i));
                let selected = self.selected == i;
                let p = ui.painter_at(r);
                if selected || response.hovered() {
                    p.rect_filled(
                        r,
                        0.,
                        if selected {
                            ui.visuals().selection.bg_fill
                        } else {
                            ROW_HOVER
                        },
                    );
                }
                let commit = rev.commit.as_ref();
                let subject = commit.map_or(
                    if self.origin == Side::Index {
                        "Staged changes"
                    } else {
                        "Working directory"
                    },
                    |c| c.subject.as_str(),
                );
                let author = commit.map_or(app.repo.identity.name.as_str(), |c| &c.author);
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        true,
                        selected,
                        subject,
                    )
                });
                if response.on_hover_text(subject).clicked() {
                    pick = i;
                }
                let avatar = Rect::from_min_size(r.min + vec2(6., 6.), vec2(30., 30.));
                app.avatars.paint(&p, avatar, 2, &app.repo, commit);
                let body = Rect::from_min_max(
                    pos2(avatar.right() + 6., r.top()),
                    pos2((r.right() - 61.).max(avatar.right() + 6.), r.top() + 43.),
                );
                let ink = if selected { BRIGHT } else { TEXT };
                let middle = p.with_clip_rect(body.intersect(p.clip_rect()));
                text(
                    &middle,
                    body.min + vec2(0., 5.),
                    Align2::LEFT_TOP,
                    subject,
                    12.,
                    ink,
                );
                let byline = commit.map_or_else(
                    || author.to_owned(),
                    |c| {
                        format!(
                            "{} by {author}",
                            crate::timeline::history_date(c.committed_at)
                        )
                    },
                );
                text(
                    &middle,
                    body.min + vec2(0., 23.),
                    Align2::LEFT_TOP,
                    &byline,
                    10.,
                    MUTED,
                );
                if let Some(c) = commit {
                    let sha = git::short(&c.id);
                    let box_ = Rect::from_min_max(
                        pos2(body.right(), r.top() + 3.),
                        pos2(r.right(), r.top() + 24.),
                    );
                    let link = button_at(ui, box_, ui.id().with(("sha", i)))
                        .on_hover_text(format!("View {sha} on graph"));
                    code(
                        &p,
                        box_.right_center() - vec2(5., 0.),
                        Align2::RIGHT_CENTER,
                        sha,
                        11.,
                        if link.hovered() { BRIGHT } else { DIM },
                    );
                    if link.clicked() {
                        graph = Some(c.id.clone());
                    }
                }
                if let Some((label, color)) = rev.status() {
                    let status = Rect::from_min_max(pos2(r.left(), r.top() + 44.), r.max);
                    p.hline(status.x_range(), status.top(), (1., color));
                    let name = rev.file.old.as_ref().map_or_else(
                        || rev.file.path.display().to_string(),
                        |old| format!("from {}", old.display()),
                    );
                    let start = p
                        .layout_no_wrap(label.to_owned(), font(10.), color)
                        .size()
                        .x;
                    text(
                        &p,
                        status.left_center() + vec2(6., 0.),
                        Align2::LEFT_CENTER,
                        label,
                        10.,
                        color,
                    );
                    text(
                        &p,
                        status.left_center() + vec2(start + 14., 0.),
                        Align2::LEFT_CENTER,
                        &name,
                        10.,
                        DIM,
                    );
                }
                p.hline(r.x_range(), r.bottom() - 0.5, (1., LINE));
            }
            text(
                ui.painter(),
                origin + vec2(width * 0.5, end + 16.),
                Align2::CENTER_CENTER,
                "End of History",
                12.,
                MUTED,
            );
        });
        self.select(&app.repo.root, pick);
        graph
    }

    fn content(&mut self, ui: &mut Ui, app: &mut Workspace) {
        let diff = match &mut self.preview {
            Ok(diff) => diff,
            Err(message) => {
                ui.centered_and_justified(|ui| ui.colored_label(DIM, message.as_str()));
                return;
            }
        };
        let mut jump = None;
        ui.visuals_mut().widgets.inactive.weak_bg_fill = CANVAS;
        Frame::NONE
            .inner_margin(Margin::symmetric(9, 6))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(3., 4.);
                ui.spacing_mut().button_padding = vec2(8., 2.);
                let compact = ui.available_width() < 450.;
                let mut controls = |ui: &mut Ui, file_view: bool| {
                    if !file_view {
                        jump = diff.patch_tools(ui, &mut app.split_diff);
                    } else if ui
                        .add(Toggle(self.details).button("Blame"))
                        .on_hover_text("Show blame details")
                        .clicked()
                    {
                        self.details = !self.details;
                    }
                };
                ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() * 0.5 - 60.).max(0.));
                    if ui.add(Toggle(self.file_view).button("File View")).clicked() {
                        self.file_view = true;
                    }
                    if ui
                        .add(Toggle(!self.file_view).button("Diff View"))
                        .clicked()
                    {
                        self.file_view = false;
                    }
                    if !compact {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            controls(ui, self.file_view)
                        });
                    }
                });
                if compact {
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 21.),
                        Layout::right_to_left(Align::Center),
                        |ui| controls(ui, self.file_view),
                    );
                }
            });
        if !self.file_view {
            if diff.hunks.is_empty() {
                let message = if diff.lines.first().is_some_and(|s| s == "Binary file") {
                    "Binary file."
                } else {
                    "No text changes in this revision."
                };
                ui.centered_and_justified(|ui| ui.colored_label(DIM, message));
            } else {
                diff.review_rows(ui, &app.repo.root, app.split_diff, jump);
            }
            return;
        }
        match self
            .blame
            .get_or_insert_with(|| Blame::load(&app.repo, diff))
        {
            Ok(blame) => {
                if let Some(id) = blame.show(ui, app, self.details) {
                    let index = self
                        .revisions
                        .iter()
                        .position(|r| r.commit.as_ref().map_or(id.is_empty(), |c| c.id == id));
                    if let Some(index) = index {
                        self.select(&app.repo.root, index);
                        self.reveal = true;
                    }
                }
            }
            Err(message) => {
                ui.centered_and_justified(|ui| ui.colored_label(DIM, message.as_str()));
            }
        }
    }
}
