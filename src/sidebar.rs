use crate::{
    git::{self, RefType, Reference, Repo},
    menu,
    operations::Action,
    paint::*,
    workspace::{OpenIn, Workspace},
};
use eframe::egui::{self, pos2, vec2, Align2, Color32, Frame, Margin, Rect, Sense, TextEdit, Ui};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::PathBuf};

pub(crate) const FILTER_HINT: &str = if cfg!(target_os = "macos") {
    "Filter (⌘ + Option + F)"
} else {
    "Filter (Ctrl + Alt + F)"
};
pub(super) const HEADER_HEIGHT: f32 = 30.;
const ROW_HEIGHT: f32 = 24.;
const STATUS_X: f32 = 8.;
const ICON_X: f32 = 28.;
const LABEL_X: f32 = 40.;
const LEVEL_INDENT: f32 = 15.;
const RIGHT_GUTTER: f32 = 12.;
const LOCAL_BOTTOM_SPACE: f32 = 108.;

pub(super) fn section_title(
    p: &egui::Painter,
    rect: Rect,
    expanded: bool,
    icon: &str,
    name: &str,
) -> Rect {
    let left = rect.left_center();
    glyph(
        p,
        left + vec2(STATUS_X, 0.),
        if expanded {
            "section-chev"
        } else {
            "section-right"
        },
        18.,
        DIM,
    );
    glyph(p, left + vec2(ICON_X, 0.), icon, 15., MUTED);
    let mut title = egui::text::LayoutJob::simple_singleline(
        name.to_ascii_uppercase(),
        section_font(12.),
        MUTED,
    );
    title.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - LABEL_X).max(0.));
    let title = p.layout_job(title);
    let bounds = Align2::LEFT_CENTER.anchor_size(left + vec2(LABEL_X, 0.), title.size());
    p.galley(bounds.min, title, MUTED);
    bounds
}

fn ref_menu_button_rect(row: Rect) -> Rect {
    // Extend the hit target into the gutter to keep the ellipsis close to the row edge.
    Rect::from_center_size(
        row.right_center() - vec2(RIGHT_GUTTER / 2., 0.),
        vec2(ROW_HEIGHT, ROW_HEIGHT),
    )
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
enum Section {
    Local,
    Remote,
    Tags,
    Stashes,
    Worktrees,
    Submodules,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct SectionPane {
    kind: Section,
    height: Option<f32>,
    expanded: bool,
}

impl SectionPane {
    fn preferred_height(self) -> Option<f32> {
        self.height.filter(|_| self.expanded)
    }
}

pub fn default_sections() -> Vec<SectionPane> {
    use Section::*;
    [Local, Remote, Tags, Stashes, Worktrees, Submodules]
        .into_iter()
        .map(|kind| SectionPane {
            kind,
            height: None,
            expanded: matches!(kind, Local | Remote),
        })
        .collect()
}

impl Section {
    fn spec(self) -> (&'static str, &'static str, Action) {
        match self {
            Self::Local => ("Local", "section-computer", Action::Branch),
            Self::Remote => ("Remote", "section-remote", Action::AddRemote),
            Self::Tags => ("Tags", "section-tag", Action::Tag),
            Self::Stashes => ("Stashes", "section-stash", Action::Stash),
            Self::Worktrees => ("Worktrees", "section-worktree", Action::Worktree),
            Self::Submodules => ("Submodules", "section-module", Action::Submodule),
        }
    }

    fn count(self, repo: &Repo) -> usize {
        match self {
            Self::Local => repo
                .refs
                .iter()
                .filter(|r| r.kind == RefType::Branch)
                .count(),
            Self::Remote => repo.remotes.len(),
            Self::Tags => repo.refs.iter().filter(|r| r.kind == RefType::Tag).count(),
            Self::Stashes => repo.stashes.len(),
            Self::Worktrees => repo.worktrees.len(),
            Self::Submodules => repo.modules.len(),
        }
    }

    fn rows(self, app: &Workspace, query: &str) -> Vec<Row> {
        let repo = &app.repo;
        let matches = |label: &str| query.is_empty() || label.to_lowercase().contains(query);
        match self {
            Self::Local => branch_rows(app, "refs/heads/", 0, query),
            Self::Tags => repo
                .refs
                .iter()
                .rev()
                .filter(|r| r.kind == RefType::Tag && matches(&r.label))
                .cloned()
                .map(|r| Row::Reference(r, 0))
                .collect(),
            Self::Remote => {
                let mut rows = Vec::new();
                for remote in &repo.remotes {
                    let open =
                        !query.is_empty() || !app.folded.contains(&format!("remote/{remote}"));
                    rows.push(Row::Remote(remote.clone(), open));
                    if open {
                        rows.extend(branch_rows(
                            app,
                            &format!("refs/remotes/{remote}/"),
                            1,
                            query,
                        ));
                    }
                }
                rows
            }
            Self::Stashes => repo
                .stashes
                .iter()
                .filter(|s| matches(&s.message))
                .cloned()
                .map(Row::Stash)
                .collect(),
            Self::Worktrees => repo.worktrees.iter().cloned().map(Row::Worktree).collect(),
            Self::Submodules => repo.modules.iter().cloned().map(Row::Submodule).collect(),
        }
    }
}

enum Row {
    Reference(Reference, usize),
    Folder(String, usize, bool),
    Remote(String, bool),
    Stash(git::Stash),
    Worktree(PathBuf),
    Submodule(PathBuf),
}

fn branch_rows(app: &Workspace, prefix: &str, base_depth: usize, query: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut pinned = 0;
    let mut folders = HashSet::new();
    'branches: for reference in &app.repo.refs {
        let Some(name) = reference.full.strip_prefix(prefix) else {
            continue;
        };
        if reference.kind == RefType::Remote
            && app
                .repo
                .remote_branch(&reference.label)
                .is_some_and(|(_, branch)| branch != name)
        {
            continue;
        }
        if !query.is_empty() && !reference.label.to_lowercase().contains(query) {
            continue;
        }
        let mut depth = base_depth;
        for (slash, _) in name.match_indices('/') {
            let path = &reference.full[..prefix.len() + slash];
            let open = !query.is_empty() || !app.folded.contains(path);
            if folders.insert(path) {
                rows.push(Row::Folder(path.to_owned(), depth, open));
            }
            if !open {
                continue 'branches;
            }
            depth += 1;
        }
        let row = Row::Reference(reference.clone(), depth);
        if matches!(name, "main" | "master") {
            rows.insert(pinned, row);
            pinned += 1;
        } else {
            rows.push(row);
        }
    }
    rows
}

fn fit_sections(panes: &[SectionPane], heights: &mut [f32], available: f32) -> f32 {
    // Leave one row for every open list, then honor remembered sizes before automatic ones.
    let mut spare = (available - heights.len() as f32 * ROW_HEIGHT).max(0.);
    for remembered in [true, false] {
        let mut group: Vec<_> = (0..panes.len())
            .filter(|&i| panes[i].preferred_height().is_some() == remembered)
            .collect();
        group.sort_by(|&a, &b| heights[a].total_cmp(&heights[b]));
        for (position, &i) in group.iter().enumerate() {
            let share = spare / (group.len() - position) as f32;
            let extra = (heights[i] - ROW_HEIGHT).min(share);
            heights[i] = ROW_HEIGHT + extra;
            spare -= extra;
        }
    }
    spare
}

fn take_height<'a>(donors: impl Iterator<Item = &'a mut f32>, amount: f32) -> f32 {
    let mut remaining = amount;
    for height in donors {
        let take = remaining.min((*height - ROW_HEIGHT).max(0.));
        *height -= take;
        remaining -= take;
        if remaining == 0. {
            break;
        }
    }
    amount - remaining
}

fn resize_sections(heights: &mut [f32], split: usize, delta: f32, spare: f32) -> bool {
    let (above, below) = heights.split_at_mut(split);
    if delta > 0. {
        let taken = take_height(below.iter_mut(), delta);
        let growth = taken + (delta - taken).min(spare);
        above[split - 1] += growth;
        growth > 0.
    } else {
        let taken = take_height(above.iter_mut().rev(), -delta);
        below[0] += taken;
        taken > 0.
    }
}

impl Workspace {
    pub(super) fn sidebar(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(0., 0.);
        Frame::NONE
            .inner_margin(Margin {
                left: 6,
                right: 10,
                top: 8,
                bottom: 10,
            })
            .show(ui, |ui| {
                let filter = ui.add_sized(
                    [ui.available_width(), 24.],
                    TextEdit::singleline(&mut self.refs_filter)
                        .hint_text(hint(FILTER_HINT))
                        .margin(Margin {
                            left: 8,
                            right: 25,
                            top: 4,
                            bottom: 4,
                        }),
                );
                glyph(
                    ui.painter(),
                    filter.interact_rect.right_center() - vec2(13., 0.),
                    "search",
                    13.,
                    DIM,
                );
                if self.focus_refs {
                    filter.request_focus();
                    self.focus_refs = false;
                }
            });
        let query = self.refs_filter.to_lowercase();
        let collapsed = |pane: &SectionPane| !pane.expanded && query.is_empty();
        // Older sessions may have stored a custom order. Both groups follow the section order.
        self.prefs.sections.sort_by_key(|p| (collapsed(p), p.kind));
        let panes = self.prefs.sections.clone();
        let open_count = panes.partition_point(|p| !collapsed(p));
        let (open, folded) = panes.split_at(open_count);
        let available = ui.available_height();
        let min_open = if open.is_empty() {
            0.
        } else {
            HEADER_HEIGHT + ROW_HEIGHT
        };
        let headers_height = folded.len() as f32 * HEADER_HEIGHT;
        let folded_height = headers_height.min((available - min_open).max(0.));
        let open_height = available - folded_height;
        // Keep the full separator stroke visible at each group's edge.
        ui.visuals_mut().clip_rect_margin = 0.5;
        if open.is_empty() {
            ui.add_space(open_height);
        } else {
            scroll::vertical(ui, "side-scroll")
                .auto_shrink([false, false])
                .min_scrolled_height(0.)
                .max_height(open_height)
                .show_viewport(ui, |ui, viewport| {
                    self.expanded_sections(ui, open, &query, viewport.height());
                });
        }
        if !folded.is_empty() {
            let mut headers = |ui: &mut Ui| {
                for (i, pane) in folded.iter().enumerate() {
                    ui.push_id(pane.kind, |ui| self.side_header(ui, open_count + i, None));
                }
            };
            if folded_height < headers_height {
                egui::ScrollArea::vertical()
                    .id_salt("folded-sections")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .min_scrolled_height(0.)
                    .max_height(folded_height)
                    .show(ui, headers);
            } else {
                headers(ui);
            }
        }
    }

    fn expanded_sections(&mut self, ui: &mut Ui, panes: &[SectionPane], query: &str, height: f32) {
        let rows: Vec<_> = panes
            .iter()
            .map(|pane| pane.kind.rows(self, query))
            .collect();
        let mut heights: Vec<_> = panes
            .iter()
            .zip(&rows)
            .map(|(pane, rows)| {
                pane.preferred_height()
                    .unwrap_or(rows.len() as f32 * ROW_HEIGHT)
                    .max(ROW_HEIGHT)
            })
            .collect();
        let room = height - panes.len() as f32 * HEADER_HEIGHT;
        let mut spare = fit_sections(panes, &mut heights, room);
        // Leave space below the local tree only after the visible lists have been fitted.
        if let Some(i) = panes
            .iter()
            .position(|p| query.is_empty() && p.kind == Section::Local && p.height.is_none())
        {
            let space = spare.min(LOCAL_BOTTOM_SPACE);
            heights[i] += space;
            spare -= space;
        }
        let fill = panes
            .iter()
            .position(|p| query.is_empty() && p.kind == Section::Remote && p.height.is_none());
        if let Some(i) = fill {
            heights[i] += spare;
            spare = 0.;
        }

        let mut resizable = Vec::with_capacity(panes.len());
        for (i, pane) in panes.iter().enumerate() {
            let body = ui
                .push_id(pane.kind, |ui| {
                    self.side_header(ui, i, Some(heights[i]));
                    ui.visuals_mut().clip_rect_margin = 0.;
                    scroll::vertical(ui, "rows")
                        .auto_shrink([false, false])
                        .min_scrolled_height(heights[i])
                        .max_height(heights[i])
                        .show_rows(ui, ROW_HEIGHT, rows[i].len(), |ui, visible| {
                            for row in &rows[i][visible] {
                                self.section_row(ui, row);
                            }
                        })
                        .inner_rect
                })
                .inner;
            // Filtering also shows rows for sections the user left folded.
            if pane.expanded {
                resizable.push((i, body));
            }
        }
        for (divider, pair) in resizable.windows(2).enumerate() {
            let (pane_index, rect) = pair[0];
            if pair[1].0 != pane_index + 1 {
                continue;
            }
            let hit = Rect::from_center_size(rect.center_bottom(), vec2(rect.width(), 8.))
                .intersect(
                    ui.clip_rect()
                        .shrink2(vec2(0., ui.visuals().clip_rect_margin + 0.5)),
                );
            if !hit.is_positive() {
                continue;
            }
            let handle = ui
                .interact(
                    hit,
                    ui.id().with(("resize", panes[pane_index].kind)),
                    Sense::drag(),
                )
                .on_hover_and_drag_cursor(egui::CursorIcon::ResizeVertical);
            let released = handle.drag_stopped_by(egui::PointerButton::Primary);
            if handle.dragged_by(egui::PointerButton::Primary) || released {
                let delta = ui.input(|input| input.pointer.delta().y);
                let mut open_heights: Vec<_> =
                    resizable.iter().map(|&(index, _)| heights[index]).collect();
                if delta != 0. && resize_sections(&mut open_heights, divider + 1, delta, spare) {
                    for (&(index, _), height) in resizable.iter().zip(open_heights) {
                        let pane = &mut self.prefs.sections[index];
                        if height != heights[index] || Some(index) == fill {
                            pane.height = Some(height);
                        }
                    }
                    ui.ctx().request_repaint();
                }
                if released {
                    self.save();
                }
            }
        }
    }

    fn section_row(&mut self, ui: &mut Ui, row: &Row) {
        match row {
            Row::Reference(r, depth) => self.ref_row(ui, r, *depth),
            Row::Folder(path, depth, open) => {
                let name = path.rsplit('/').next().unwrap_or(path);
                let row = self.side_row(ui, (Some("folder"), DIM), name, *depth, None, None);
                if row.hovered() || row.has_focus() {
                    glyph(
                        &ui.painter_at(row.rect.intersect(ui.clip_rect())),
                        row.rect.left_center() + vec2(STATUS_X + *depth as f32 * LEVEL_INDENT, 0.),
                        if *open { "chev" } else { "right" },
                        12.,
                        DIM,
                    );
                }
                if row.clicked() && self.refs_filter.is_empty() {
                    if *open {
                        self.folded.insert(path.clone());
                    } else {
                        self.folded.remove(path);
                    }
                }
            }
            Row::Remote(remote, expanded) => {
                let r = self.side_row(ui, (None, DIM), remote, 0, None, None);
                let p = ui.painter_at(r.rect);
                let at = r.rect.left_center() + vec2(ICON_X, 0.);
                let has_avatar =
                    self.avatars
                        .paint_owner(&p, at, 14., self.repo.avatar_remote(remote));
                let arrow = if *expanded { "chev" } else { "right" };
                if !has_avatar {
                    glyph(&p, at, arrow, 13., DIM);
                } else if r.hovered() || r.has_focus() {
                    glyph(
                        &p,
                        r.rect.left_center() + vec2(STATUS_X, 0.),
                        arrow,
                        12.,
                        DIM,
                    );
                }
                if r.clicked() {
                    let key = format!("remote/{remote}");
                    if *expanded {
                        self.folded.insert(key);
                    } else {
                        self.folded.remove(&key);
                    }
                }
                menu::context(&r, |ui| {
                    if menu::item(ui, Action::Fetch.spec().title) {
                        self.form(Action::Fetch, Some(remote));
                    }
                    menu::separator(ui);
                    for a in [
                        Action::EditRemote,
                        Action::RenameRemote,
                        Action::DeleteRemote,
                    ] {
                        if menu::item(ui, a.spec().title) {
                            self.form(a, Some(remote));
                        }
                    }
                });
            }
            Row::Stash(stash) => {
                let response = self.side_row(
                    ui,
                    (Some("stash"), AMBER),
                    &stash.message,
                    0,
                    (self.selected == stash.id).then_some(Section::Stashes),
                    None,
                );
                let hidden =
                    self.visibility_button(ui, &response, &stash.id, response.contains_pointer());
                if response.clicked() {
                    if hidden {
                        self.toggle_graph_visibility(&stash.id);
                    }
                    self.search = None;
                    self.follow_commit(&stash.id);
                }
                self.stash_menu(&response, stash);
            }
            Row::Worktree(path) => {
                let r = self.side_row(
                    ui,
                    (Some("folder"), DIM),
                    &git::name(path),
                    0,
                    (*path == self.repo.root).then_some(Section::Worktrees),
                    None,
                );
                if r.double_clicked() {
                    self.open(path, OpenIn::CurrentTab);
                }
                menu::context(&r, |ui| {
                    if menu::item(ui, "Open") {
                        self.open(path, OpenIn::CurrentTab);
                    }
                    menu::separator(ui);
                    if menu::item(ui, "Remove worktree") {
                        self.form(Action::RemoveWorktree, Some(&path.to_string_lossy()));
                    }
                });
            }
            Row::Submodule(path) => {
                let r = self.side_row(
                    ui,
                    (Some("module"), DIM),
                    &path.display().to_string(),
                    0,
                    None,
                    None,
                );
                if r.double_clicked() {
                    self.open(&self.repo.root.join(path), OpenIn::CurrentTab);
                }
            }
        }
    }
    fn side_header(&mut self, ui: &mut Ui, index: usize, body_height: Option<f32>) {
        let pane = self.prefs.sections[index];
        let can_toggle = self.refs_filter.is_empty();
        let expanded = pane.expanded || !can_toggle;
        let (name, k, a) = pane.kind.spec();
        let n = pane.kind.count(&self.repo);
        let (r, res) = ui.allocate_exact_size(
            vec2(ui.available_width(), HEADER_HEIGHT),
            if can_toggle {
                Sense::click()
            } else {
                // Keep pointer hits on a search result header out of the neighboring divider.
                Sense::CLICK
            },
        );
        res.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::CollapsingHeader,
                res.enabled() && can_toggle,
                name,
            )
        });
        let res = if can_toggle {
            res.on_hover_cursor(ACTION_CURSOR)
                .on_hover_text(if expanded {
                    "Collapse section"
                } else {
                    "Expand section"
                })
        } else {
            res
        };
        let p = ui.painter();
        if res.hovered() {
            p.rect_filled(r, 0., HOVER);
        }
        line(p, r.left_top(), r.right_top(), LINE);
        section_title(p, r, expanded, k, name);
        let plus = button_at(
            ui,
            Rect::from_center_size(pos2(r.right() - 14., r.center().y), vec2(23., 23.)),
            res.id.with("add"),
        );
        let show_add = ui.rect_contains_pointer(r) || res.has_focus() || plus.has_focus();
        let count_x = r.right() - if show_add { 32. } else { RIGHT_GUTTER };
        p.text(
            pos2(count_x, r.center().y),
            Align2::RIGHT_CENTER,
            n.to_string(),
            font(12.),
            ACCENT,
        );
        if show_add {
            Positive.icon_at(ui, &plus, "plus", 12.);
        }
        if plus.on_hover_text(a.spec().title).clicked() {
            self.form(a, None);
        } else if can_toggle && res.clicked() {
            let pane = &mut self.prefs.sections[index];
            pane.height = pane.height.or(body_height);
            pane.expanded = !expanded;
            self.save();
            ui.ctx().request_repaint();
        }
    }
    fn side_row(
        &self,
        ui: &mut Ui,
        (k, col): (Option<&str>, Color32),
        label: &str,
        depth: usize,
        selected: Option<Section>,
        reference: Option<&Reference>,
    ) -> egui::Response {
        let (r, res) = frame(
            ui,
            vec2(ui.available_width() - RIGHT_GUTTER, ROW_HEIGHT),
            Sense::click_and_drag(),
        );
        let indent = depth as f32 * LEVEL_INDENT;
        let p = ui.painter_at(r.intersect(ui.clip_rect()));
        let menu_target = self.ref_menu.as_ref().is_some_and(|m| m.on_row(&res));
        let active = selected.is_some();
        let (col, fill) = match (selected, self.ref_menu.is_some()) {
            (Some(Section::Local | Section::Worktrees), _) => {
                (GREEN, ui.visuals().selection.bg_fill)
            }
            (Some(_), true) => (col, Color32::from_rgb(49, 61, 87)),
            (Some(_), false) => (col, ACTIVE_REF),
            (None, true) => (col, Color32::from_rgb(45, 51, 68)),
            (None, false) => (col, HOVER),
        };
        if active || res.hovered() || menu_target {
            p.rect_filled(r, 0., fill);
        }
        if active {
            let mark =
                Rect::from_center_size(pos2(r.left() + STATUS_X, r.center().y), vec2(12., 12.));
            p.rect_filled(mark, 2., col);
            glyph(&p, mark.center(), "check", 10., CANVAS);
        }
        if let Some(k) = k {
            glyph(
                &p,
                pos2(r.left() + ICON_X + indent, r.center().y),
                k,
                13.,
                col,
            );
        }
        let start = r.left_center() + vec2(LABEL_X + indent, 0.);
        let ink = if active { BRIGHT } else { TEXT };
        if let Some((reference, counts)) = reference.and_then(|branch| {
            tracking_counts(&p, [(branch.ahead, '↑'), (branch.behind, '↓')])
                .map(|counts| (branch, counts))
        }) {
            let badge_right = ref_menu_button_rect(r).left_center();
            let available = badge_right.x - start.x;
            let name_width = available - tracking_badge_size(&counts).x - 4.;
            let layout_name = |width: f32| {
                egui::WidgetText::from(label).into_galley(
                    ui,
                    Some(egui::TextWrapMode::Truncate),
                    width.max(0.),
                    font(12.),
                )
            };
            let mut name = layout_name(name_width);
            let show_hint = if name.size().x <= name_width {
                let badge = paint_tracking_badge(
                    &p,
                    badge_right,
                    counts,
                    mix(CYAN, Color32::WHITE, 0.75),
                    mix(CANVAS, CYAN, 0.25),
                );
                name.elided || ui.rect_contains_pointer(badge)
            } else {
                name = layout_name(available);
                true
            };
            if name.size().x <= available {
                p.galley_with_override_text_color(start - vec2(0., name.size().y / 2.), name, ink);
            }
            res.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    res.enabled(),
                    reference.tracking_hint(),
                )
            });
            if !show_hint {
                return res;
            }
            res.on_hover_ui(|ui| {
                ui.label(reference.tracking_hint());
            })
        } else {
            let name = p.text(start, Align2::LEFT_CENTER, label, font(12.), ink);
            if reference.is_some_and(|branch| branch.kind != RefType::Tag)
                && name.right() <= ref_menu_button_rect(r).left()
            {
                res
            } else {
                res.on_hover_text(label)
            }
        }
    }
    fn ref_row(&mut self, ui: &mut Ui, r: &Reference, depth: usize) {
        let active = r.kind == RefType::Branch && r.label == self.repo.branch;
        let icon = match r.kind {
            RefType::Tag => (Some("tag"), AMBER),
            _ => (Some("branch"), DIM),
        };
        let label = if r.kind == RefType::Tag {
            &r.label
        } else {
            r.label.rsplit('/').next().unwrap_or(&r.label)
        };
        let resp = self.side_row(
            ui,
            icon,
            label,
            depth,
            active.then_some(Section::Local),
            Some(r),
        );
        resp.dnd_set_drag_payload(r.full.clone());
        if let Some(source) = resp.dnd_release_payload::<String>() {
            self.dropped_ref(&source, &r.full);
        }
        let more = button_at(
            ui,
            ref_menu_button_rect(resp.rect),
            resp.id.with("branch-actions"),
        );
        let menu_target = self
            .ref_menu
            .as_ref()
            .is_some_and(|m| m.reference == r.full);
        let highlighted = ui.rect_contains_pointer(resp.rect) || more.hovered() || menu_target;
        let hidden = !active && self.visibility_button(ui, &resp, &r.full, highlighted);
        if highlighted {
            let p = ui.painter_at(resp.rect.intersect(ui.clip_rect()));
            glyph(&p, more.rect.center(), "more-vertical", 14., MUTED);
        }
        if more.clicked() || more.secondary_clicked() {
            self.open_ref_menu(&resp, more.rect.left_bottom(), r);
        } else if let Some(at) = resp
            .interact_pointer_pos()
            .filter(|_| resp.secondary_clicked())
        {
            self.open_ref_menu(&resp, at, r);
        } else if resp.double_clicked() {
            self.form(Action::Checkout, Some(&r.full));
        } else if resp.clicked() {
            if hidden {
                self.toggle_graph_visibility(&r.full);
            }
            if active && !self.repo.changes.is_empty() {
                if !self.working_row_visible() {
                    self.search = None;
                }
                self.select_default();
            } else {
                self.follow_commit(&r.id);
            }
        }
    }

    fn visibility_button(
        &mut self,
        ui: &Ui,
        resp: &egui::Response,
        key: &str,
        highlighted: bool,
    ) -> bool {
        let hidden = self
            .prefs
            .graph_refs
            .get(&self.repo.root)
            .is_some_and(|v| v.hidden.contains(key));
        if highlighted || hidden {
            let eye = button_at(
                ui,
                Rect::from_center_size(
                    resp.rect.left_center() + vec2(STATUS_X, 0.),
                    vec2(16., 23.),
                ),
                resp.id.with("visibility"),
            );
            let p = ui.painter_at(resp.rect.intersect(ui.clip_rect()));
            glyph(
                &p,
                eye.rect.center(),
                if hidden { "eye-off" } else { "eye" },
                13.,
                if hidden { DIM } else { GREEN },
            );
            if eye
                .on_hover_text(if hidden {
                    "Show in graph"
                } else {
                    "Hide from graph"
                })
                .clicked()
            {
                self.toggle_graph_visibility(key);
            }
        }
        hidden
    }
}
