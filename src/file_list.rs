use crate::{git, paint::*};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, Id, Painter, Pos2, Response, Sense, Stroke, Ui,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    ffi::OsStr,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialOrd, Ord, PartialEq, Eq)]
pub enum FileStatus {
    Modified,
    Added,
    Deleted,
    Renamed,
    Copied,
    Conflicted,
    Resolved,
}

pub const FILE_ADDED: Color32 = Color32::from_rgb(116, 182, 103);
pub const FILE_DELETED: Color32 = Color32::from_rgb(201, 77, 68);
pub const FILE_TEXT: Color32 = Color32::from_rgb(201, 202, 203);

impl FileStatus {
    pub fn from_change(file: &git::Change, flag: char) -> Self {
        if file.conflict() {
            return Self::Conflicted;
        }
        match flag {
            'A' | '?' => Self::Added,
            'D' => Self::Deleted,
            'R' => Self::Renamed,
            'C' => Self::Copied,
            _ => Self::Modified,
        }
    }

    pub fn paint(self, p: &Painter, center: Pos2) {
        let (symbol, color) = match self {
            Self::Modified => ("modified", Color32::from_rgb(212, 158, 84)),
            Self::Added => ("added", FILE_ADDED),
            Self::Deleted => ("deleted", FILE_DELETED),
            Self::Renamed => ("rename", ACCENT),
            Self::Copied => ("copy", GREEN),
            Self::Conflicted => ("warning", WARNING),
            Self::Resolved => ("check", GREEN),
        };
        glyph(p, center, symbol, 11.5, color);
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Modified => "modified",
            Self::Added => "added",
            Self::Deleted => "deleted",
            Self::Renamed => "renamed",
            Self::Copied => "copied",
            Self::Conflicted => "conflicted",
            Self::Resolved => "resolved",
        }
    }

    pub fn counts(statuses: impl Iterator<Item = Self>) -> BTreeMap<Self, usize> {
        let mut counts = BTreeMap::new();
        for status in statuses {
            *counts.entry(status).or_default() += 1;
        }
        counts
    }

    pub fn working_counts(files: &[git::Change]) -> BTreeMap<Self, usize> {
        Self::counts(files.chunk_by(|a, b| a.path == b.path).map(|same_path| {
            let file = &same_path[0];
            // Git reports a staged deletion followed by a recreated working file as two entries.
            if same_path.len() > 1 {
                Self::Modified
            } else {
                let flag = if file.staged() && file.y != 'D' {
                    file.x
                } else {
                    file.y
                };
                Self::from_change(file, flag)
            }
        }))
    }
}

#[derive(Clone, Copy)]
pub struct FileRows {
    height: f32,
    text_size: f32,
    start_folded: bool,
}

pub const CHANGE_ROWS: FileRows = FileRows {
    height: 32.,
    text_size: 14.,
    start_folded: true,
};
pub const WORKING_ROWS: FileRows = FileRows {
    height: 29.,
    ..CHANGE_ROWS
};
pub const MERGE_ROWS: FileRows = FileRows {
    height: 27.,
    text_size: 13.,
    start_folded: false,
};

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct FileList {
    pub tree: bool,
}

impl FileList {
    pub const TREE: Self = Self { tree: true };

    pub fn controls(&mut self, ui: &mut Ui) -> Self {
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 32.),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                if !ui.is_enabled() {
                    // Dim the whole selector, including the white lettering of disabled buttons.
                    ui.multiply_opacity(0.5);
                }
                ui.set_min_height(32.);
                ui.spacing_mut().item_spacing.x = 2.;
                ui.spacing_mut().button_padding = vec2(4., 2.);
                let width = ((ui.available_width() - 2.) * 0.5).clamp(0., 56.);
                for (tree, label, icon) in [(false, "Path", "list"), (true, "Tree", "tree")] {
                    let button = Toggle(self.tree == tree)
                        .button(egui::RichText::new(label).size(13.))
                        .icon(icon, 13.)
                        .min_size(vec2(width, 21.));
                    if ui.add(button).clicked() {
                        self.tree = tree;
                    }
                }
            },
        );
        *self
    }

    pub fn folder_button<'a>(
        self,
        ui: &mut Ui,
        id: Id,
        style: FileRows,
        paths: impl Iterator<Item = &'a Path> + Clone,
    ) -> Option<Response> {
        if !self.tree {
            return None;
        }
        let folders = || folder_paths(paths.clone());
        folders().next()?;
        let expand = ui.data_mut(|d| {
            let folded = d.get_temp_mut_or_insert_with(id, || style.initial_folds(paths.clone()));
            !folded.is_empty() && folders().any(|dir| folded.contains(dir))
        });
        let (symbol, tip) = if expand {
            ("expand-all", "Expand all folders")
        } else {
            ("collapse-all", "Collapse all folders")
        };
        let button = icon(ui, symbol, tip);
        if button.clicked() {
            let folded = if expand {
                HashSet::new()
            } else {
                folders().map(Path::to_owned).collect::<HashSet<_>>()
            };
            ui.data_mut(|d| d.insert_temp(id, folded));
        }
        Some(button)
    }

    /// Tree mode expects the contents of each directory to be contiguous.
    pub fn show<T>(
        self,
        ui: &mut Ui,
        id: Id,
        items: &[T],
        style: FileRows,
        entry: impl Fn(&T) -> (&Path, FileStatus) + Copy,
        mut row: impl FnMut(&mut Ui, &T, FileStatus),
    ) {
        ui.push_id(id, |ui| {
            let area = scroll::vertical(ui, self.tree)
                .min_scrolled_height(0.)
                .auto_shrink([false, false]);
            if self.tree {
                let mut folded = ui
                    .data_mut(|d| d.remove_temp::<HashSet<PathBuf>>(id))
                    .unwrap_or_else(|| style.initial_folds(items.iter().map(|item| entry(item).0)));
                area.show(ui, |ui| {
                    ui.style_mut()
                        .text_styles
                        .insert(egui::TextStyle::Body, font(style.text_size));
                    Self::tree_rows(ui, items, 0, entry, &mut row, &mut folded);
                });
                ui.data_mut(|d| d.insert_temp(id, folded));
            } else {
                area.show_rows(ui, style.height, items.len(), |ui, rows| {
                    for item in &items[rows] {
                        row(ui, item, entry(item).1);
                    }
                });
            }
        });
    }

    fn tree_rows<T>(
        ui: &mut Ui,
        items: &[T],
        depth: usize,
        entry: impl Fn(&T) -> (&Path, FileStatus) + Copy,
        row: &mut impl FnMut(&mut Ui, &T, FileStatus),
        folded: &mut HashSet<PathBuf>,
    ) {
        let (mut folders, mut files): (Vec<_>, Vec<_>) = items
            .chunk_by(|a, b| tree_part(entry(a).0, depth) == tree_part(entry(b).0, depth))
            .partition(|group| tree_part(entry(&group[0]).0, depth).1);
        for siblings in [&mut folders, &mut files] {
            siblings.sort_by_cached_key(|g| {
                tree_part(entry(&g[0]).0, depth)
                    .0
                    .to_string_lossy()
                    .to_lowercase()
            });
        }
        for group in folders {
            let dir: PathBuf = entry(&group[0]).0.iter().take(depth + 1).collect();
            let mut closed = folded.contains(&dir);
            let counts = if closed {
                FileStatus::counts(group.iter().map(|item| entry(item).1))
            } else {
                BTreeMap::new()
            };
            let response = folder_row(ui, &dir, closed, &counts);
            if response.clicked() {
                if closed {
                    folded.remove(&dir);
                } else {
                    folded.insert(dir.clone());
                }
                closed = !closed;
            }
            if !closed {
                Self::tree_rows(ui, group, depth + 1, entry, row, folded);
            }
        }
        for group in files {
            for item in group {
                row(ui, item, entry(item).1);
            }
        }
    }

    pub fn row(
        self,
        ui: &mut Ui,
        path: &Path,
        style: FileRows,
        selected: bool,
        status: FileStatus,
    ) -> Response {
        let (r, _) = frame(ui, vec2(ui.available_width(), style.height), Sense::hover());
        let response = button_at(ui, r, ui.id().with(("file", path)));
        let menu_open = response.context_menu_opened() || response.secondary_clicked();
        if ui.is_rect_visible(r) {
            let p = ui.painter_at(r.intersect(ui.clip_rect()));
            if selected || menu_open || response.hovered() || response.has_focus() {
                p.rect_filled(
                    r,
                    0.,
                    if selected || menu_open {
                        mix(PANEL, FOCUS_BLUE, 0.09)
                    } else {
                        ROW_HOVER
                    },
                );
            }
            let y = r.center().y;
            let icon_x = if self.tree {
                tree_icon_x(path, r)
            } else {
                r.left() + 15.
            };
            status.paint(&p, pos2(icon_x, y));
            let mut x = icon_x + 10.;
            let width = (r.right() - x - 5.).max(1.);
            let ink = if selected { BRIGHT } else { FILE_TEXT };
            let label = |s: String, ink, width| {
                let mut job =
                    egui::text::LayoutJob::simple_singleline(s, font(style.text_size), ink);
                job.wrap = egui::text::TextWrapping::truncate_at_width(width);
                p.layout_job(job)
            };
            let name = label(git::name(path), ink, width);
            if !self.tree {
                if let Some(dir) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                    let muted = mix(PANEL, TEXT, 0.52);
                    let slash = p.layout_no_wrap("/".into(), font(style.text_size), muted);
                    let remaining = width - name.size().x - slash.size().x;
                    if remaining >= 12. {
                        let dir = label(dir.display().to_string(), muted, remaining);
                        for part in [dir, slash] {
                            let size = part.size();
                            p.galley(pos2(x, y - size.y * 0.5), part, muted);
                            x += size.x;
                        }
                    }
                }
            }
            p.galley(pos2(x, y - name.size().y * 0.5), name, ink);
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                ui.is_enabled(),
                selected,
                path.to_string_lossy(),
            )
        });
        if menu_open {
            response
        } else {
            row_tooltip(response, |ui| {
                ui.label(path.display().to_string());
            })
        }
    }
}

fn folder_paths<'a>(paths: impl Iterator<Item = &'a Path>) -> impl Iterator<Item = &'a Path> {
    paths
        .flat_map(|path| path.ancestors().skip(1))
        .filter(|dir| !dir.as_os_str().is_empty())
}

impl FileRows {
    fn initial_folds<'a>(self, paths: impl Iterator<Item = &'a Path>) -> HashSet<PathBuf> {
        if self.start_folded {
            folder_paths(paths).map(Path::to_owned).collect()
        } else {
            HashSet::new()
        }
    }
}

// Indent the row's contents while its background and click target span the list.
fn tree_icon_x(path: &Path, row: egui::Rect) -> f32 {
    let indent = path.iter().skip(1).count() as f32 * 15.;
    row.left() + 26. + indent.min((row.width() - 110.).max(0.))
}

// A commit can replace a file with a directory bearing the same name.
fn tree_part(path: &Path, depth: usize) -> (&OsStr, bool) {
    let mut parts = path.iter();
    let name = parts.nth(depth).unwrap_or_default();
    (name, parts.next().is_some())
}

fn folder_row(
    ui: &mut Ui,
    dir: &Path,
    closed: bool,
    counts: &BTreeMap<FileStatus, usize>,
) -> Response {
    let (r, _) = frame(ui, vec2(ui.available_width(), 25.), Sense::hover());
    let response = button_at(ui, r, ui.id().with(("folder", dir)));
    if ui.is_rect_visible(r) {
        let p = ui.painter_at(r.intersect(ui.clip_rect()));
        if response.hovered() || response.has_focus() {
            p.rect_filled(r, 0., ROW_HOVER);
        }
        let y = r.center().y;
        let icon_x = tree_icon_x(dir, r);
        disclosure(&p, pos2(icon_x - 15., y), closed);
        let (symbol, color) = if closed {
            ("folder", MUTED)
        } else {
            ("folder-open", ACCENT)
        };
        glyph(&p, pos2(icon_x, y), symbol, 16., color);

        let badges: Vec<_> = counts
            .iter()
            .map(|(&status, n)| (status, p.layout_no_wrap(n.to_string(), font(13.), TEXT)))
            .collect();
        let badge_width: f32 = badges.iter().map(|(_, n)| 18. + n.size().x + 5.).sum();
        let gap = if badges.is_empty() { 0. } else { 20. };
        let left = icon_x + 10.;
        let width = (r.right() - left - 3.).max(1.);
        let name_width = (width - badge_width - gap).max(20.).min(width);
        let ink = Color32::from_rgb(126, 127, 131);
        let mut job = egui::text::LayoutJob::simple_singleline(
            git::name(dir),
            egui::TextStyle::Body.resolve(ui.style()),
            ink,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(name_width);
        let name = p.layout_job(job);
        let mut x = left + name.size().x + gap;
        p.galley(pos2(left, y - name.size().y * 0.5), name, ink);
        for (status, n) in badges {
            status.paint(&p, pos2(x + 6., y));
            x += 18.;
            let size = n.size();
            p.galley(pos2(x, y - size.y * 0.5), n, TEXT);
            x += size.x + 5.;
        }
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::CollapsingHeader,
            ui.is_enabled(),
            !closed,
            dir.to_string_lossy(),
        )
    });
    row_tooltip(response, |ui| {
        ui.label(dir.display().to_string());
        for (status, n) in counts {
            ui.label(format!("{n} {}", status.label()));
        }
    })
}

fn row_tooltip(response: Response, contents: impl FnOnce(&mut Ui)) -> Response {
    let ctx = &response.ctx;
    if !response.hovered() || ctx.is_using_pointer() {
        return response;
    }
    let idle = ctx.input(|i| {
        i.pointer
            .time_since_last_movement()
            .min(i.time_since_last_scroll())
    });
    if ctx.input(|i| !i.pointer.has_pointer() || i.pointer.time_since_last_click() < idle) {
        return response;
    }
    let delay = ctx.style().interaction.tooltip_delay;
    if idle < delay {
        ctx.request_repaint_after_secs(delay - idle);
        return response;
    }
    let screen = ctx.screen_rect();
    let (anchor, pivot, arrow) = if response.rect.center().x >= screen.center().x {
        (
            response.rect.left_center() - vec2(8., 0.),
            Align2::RIGHT_CENTER,
            1.,
        )
    } else {
        (
            response.rect.right_center() + vec2(8., 0.),
            Align2::LEFT_CENTER,
            -1.,
        )
    };
    egui::Area::new(response.id.with("path-tooltip"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .fixed_pos(anchor)
        .pivot(pivot)
        .show(ctx, |ui| {
            ui.set_max_width(ui.spacing().tooltip_width.min(screen.width()));
            ui.style_mut().interaction.selectable_labels = false;
            let fill = Color32::from_gray(5);
            let bubble = egui::Frame::NONE
                .fill(fill)
                .corner_radius(3)
                .inner_margin(egui::Margin::symmetric(6, 4))
                .show(ui, contents);
            let point = pivot.pos_in_rect(&bubble.response.rect);
            ui.painter().add(egui::Shape::convex_polygon(
                vec![
                    point + vec2(-1., -4.) * arrow,
                    point + vec2(4., 0.) * arrow,
                    point + vec2(-1., 4.) * arrow,
                ],
                fill,
                Stroke::NONE,
            ));
        });
    response
}
