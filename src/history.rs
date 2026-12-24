use crate::{
    code_editor::FileContents,
    diff,
    file_list::FileStatus,
    git::{self, RefType},
    menu,
    paint::*,
    workspace::{View, Workspace, BRANCH_NAME_FIELD},
};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, Frame, Margin, Painter, Pos2, Rect, RichText, Sense,
    Stroke, TextEdit, Ui,
};

mod commit_menu;
mod refs;
mod selection;
pub use selection::CommitSelection;

const GRAPH_ROW_HEIGHT: f32 = 22.;
pub(super) const GRAPH_ROW_PITCH: f32 = 28.;
const LANE_SPACING: f32 = 22.;
const GRAPH_GUTTER: f32 = 28.;
const GRAPH_PADDING: f32 = 3.;
const MIN_GRAPH_WIDTH: f32 = LANE_SPACING + GRAPH_GUTTER + 2. * GRAPH_PADDING;
const REF_ICON_THRESHOLD: f32 = 55.;
const DATE_WIDTH: f32 = 76.;
const AVATAR_RADIUS: f32 = 10.8;

fn dragged_column_width(ui: &Ui, id: egui::Id, left: f32) -> Option<f32> {
    let primary = egui::PointerButton::Primary;
    let handle = [id, id.with("rows")]
        .into_iter()
        .filter_map(|id| ui.ctx().read_response(id))
        .find(|r| r.dragged_by(primary) || r.drag_stopped_by(primary))?;
    let grab = ui.data(|data| data.get_temp::<f32>(id)).unwrap_or(0.);
    Some(handle.interact_pointer_pos()?.x - grab - left)
}

fn graph_edge(p: &Painter, node: Pos2, boundary: Pos2, stroke: Stroke, dashed: bool) {
    if node.x == boundary.x && !dashed {
        p.line_segment([node, boundary], stroke);
        return;
    }
    let mut path = vec![node];
    if node.x != boundary.x {
        const RADIUS: f32 = 8.;
        let dx = (boundary.x - node.x).signum();
        let dy = (boundary.y - node.y).signum();
        let center = pos2(boundary.x - dx * RADIUS, node.y + dy * RADIUS);
        egui::epaint::tessellator::path::add_circle_quadrant(&mut path, Pos2::ZERO, RADIUS, 3.);
        for point in &mut path[1..] {
            *point = center + vec2(dx * point.x, dy * point.y);
        }
    }
    path.push(boundary);
    if dashed {
        p.extend(egui::Shape::dashed_line(&path, stroke, 2., 2.));
    } else {
        p.add(egui::Shape::line(path, stroke));
    }
}

impl Workspace {
    pub fn center(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(0., 0.);
        if self.repo.root.as_os_str().is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(65.);
                ui.label("Use the + button above to open a repository.");
            });
            return;
        }
        match std::mem::replace(&mut self.view, View::Graph) {
            View::Graph => self.graph_view(ui),
            View::Compare(mut comparison) => {
                if comparison.show(ui, &self.repo) {
                    self.view = View::Compare(comparison);
                }
            }
            View::Conflict(mut file) => {
                if self.conflict_editor(ui, &mut file) {
                    self.view = View::Conflict(file);
                }
            }
            View::Diff(mut d) => {
                let keep = self.diff_view(ui, &mut d);
                if keep {
                    self.view = View::Diff(d)
                }
            }
            View::FileHistory(mut history) => {
                if history.show(ui, self) {
                    self.view = View::FileHistory(history);
                }
            }
            View::Tree {
                revision,
                paths,
                mut filter,
                mut chosen,
            } => {
                let mut back = false;
                Frame::NONE
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            back = icon(ui, "back", "Back to history").clicked();
                            ui.label(
                                RichText::new(format!("File tree   {}", git::short(&revision)))
                                    .strong(),
                            );
                        });
                        ui.add(
                            TextEdit::singleline(&mut filter)
                                .hint_text(hint("Find a file"))
                                .desired_width(f32::INFINITY),
                        );
                    });
                divider(ui);
                scroll::vertical(ui, "tree-list")
                    .max_height((ui.available_height() * 0.42).max(70.))
                    .show(ui, |ui| {
                        for p in paths.iter().filter(|p| {
                            p.to_string_lossy()
                                .to_lowercase()
                                .contains(&filter.to_lowercase())
                        }) {
                            if ui
                                .selectable_label(
                                    chosen.as_ref().is_some_and(|(path, _)| path == p),
                                    p.to_string_lossy(),
                                )
                                .on_hover_cursor(ACTION_CURSOR)
                                .clicked()
                            {
                                match diff::blob(&self.repo.root, &revision, p) {
                                    Ok(bytes) => {
                                        chosen = Some((p.clone(), FileContents::from_bytes(bytes)))
                                    }
                                    Err(e) => self.report_error("Open file", e),
                                }
                            }
                        }
                    });
                divider(ui);
                if let Some((path, contents)) = &mut chosen {
                    contents.show(ui, path);
                }
                if !back {
                    self.view = View::Tree {
                        revision,
                        paths,
                        filter,
                        chosen,
                    }
                }
            }
        }
    }
    pub fn working_row_visible(&self) -> bool {
        self.repo.resolving_conflicts()
            || !self.repo.changes.is_empty()
                && self.search.as_deref().unwrap_or("").trim().is_empty()
    }
    fn history_search(&mut self, ui: &mut Ui) {
        let Some(query) = &mut self.search else {
            return;
        };
        let close = Frame::NONE
            .fill(PANEL)
            .inner_margin(Margin::symmetric(8, 5))
            .show(ui, |ui| {
                let placeholder = if ui.available_width() >= 325. {
                    "Search by message, author, hash, or branch"
                } else {
                    "Search commits"
                };
                let field = ui.add(
                    TextEdit::singleline(query)
                        .id_salt("commit-search")
                        .hint_text(hint(placeholder))
                        .desired_width(f32::INFINITY)
                        .min_size(vec2(0., 28.))
                        .vertical_align(Align::Center)
                        .margin(Margin {
                            left: 29,
                            right: 30,
                            top: 0,
                            bottom: 0,
                        }),
                );
                if self.focus_search {
                    field.request_focus();
                    self.focus_search = false;
                }
                glyph(
                    ui.painter(),
                    field.interact_rect.left_center() + vec2(14., 0.),
                    "search",
                    15.,
                    DIM,
                );
                let close_rect = Rect::from_center_size(
                    field.interact_rect.right_center() - vec2(15., 0.),
                    vec2(24., 22.),
                );
                let close = button_at(ui, close_rect, field.id.with("close"));
                if close.hovered() || close.has_focus() {
                    ui.painter().rect_filled(close_rect, 4., CONTROL_HOVER);
                }
                glyph(ui.painter(), close_rect.center(), "x", 14., MUTED);
                close.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        ui.is_enabled(),
                        "Close search",
                    )
                });
                close.on_hover_text("Close search").clicked()
            })
            .inner;
        if close {
            self.search = None;
        }
        divider(ui);
    }
    fn graph_view(&mut self, ui: &mut Ui) {
        self.history_search(ui);
        if let Some(error) = self
            .branch_edit
            .as_ref()
            .and_then(|edit| edit.error.as_ref())
        {
            Frame::NONE
                .inner_margin(Margin::symmetric(7, 4))
                .show(ui, |ui| {
                    ui.colored_label(RED, error);
                });
        }
        self.graph_table(ui);
    }
    fn column_menu(&mut self, ui: &Ui, rect: Rect) {
        let label = "Show or hide columns";
        let button = button_at(ui, rect, ui.id().with("graph-columns")).on_hover_text(label);
        Neutral.widget_info(&button, label);
        glyph(
            ui.painter(),
            rect.right_center() - vec2(9., 0.),
            "table",
            13.,
            if button.hovered() || button.has_focus() {
                TEXT
            } else {
                Color32::from_rgb(126, 127, 131)
            },
        );
        menu::anchored(&button, |ui| {
            let mut changed = false;
            for (name, visible) in [
                ("Branch / Tag", &mut self.prefs.show_refs),
                ("Graph", &mut self.prefs.show_graph),
                ("Commit Message", &mut self.prefs.show_message),
                ("Date", &mut self.prefs.show_date),
                ("Hash", &mut self.prefs.sha),
            ] {
                changed |= menu::checkbox(ui, visible, name);
            }
            if changed {
                self.save();
            }
        });
    }
    fn graph_table(&mut self, ui: &mut Ui) {
        let viewport = ui.available_width();
        let selection = ui.visuals().selection.bg_fill;
        let (hdr, _) = frame(ui, vec2(viewport, 22.), Sense::hover());
        let options_rect = hdr.with_min_x((hdr.right() - 26.).max(hdr.left()));
        ui.painter().rect_filled(hdr, 0., PANEL);
        line(ui.painter(), hdr.left_bottom(), hdr.right_bottom(), LINE);
        self.column_menu(ui, options_rect);

        if self.branch_edit.is_some() && !self.prefs.show_refs {
            let (field, _) = frame(ui, vec2(viewport, GRAPH_ROW_PITCH), Sense::hover());
            self.branch_input(ui, field.shrink2(vec2(7., 2.)));
        }
        let dw = if self.prefs.show_date { DATE_WIDTH } else { 0. };
        let sw = if self.prefs.sha { 62. } else { 0. };
        let show_message = self.prefs.show_message;
        if !self.prefs.show_refs && !self.prefs.show_graph && !show_message && dw + sw == 0. {
            Frame::NONE.inner_margin(16).show(ui, |ui| {
                ui.label("Choose a column above to show commit history.");
            });
            return;
        }
        let message_min = if show_message { 50. } else { 0. };
        let trailing_min =
            (message_min + dw + sw).max(options_rect.width()) + ui.spacing().scroll.bar_width;
        let graph_min = if self.prefs.show_graph {
            MIN_GRAPH_WIDTH
        } else {
            0.
        };
        let left = hdr.left();
        let ref_id = ui.id().with(("ref-column-width", &self.repo.root));
        let graph_id = ui.id().with(("graph-column-width", &self.repo.root));
        let layout = self.prefs.graph_refs.get(&self.repo.root);
        let refw = if self.prefs.show_refs {
            dragged_column_width(ui, ref_id, left)
                .or_else(|| layout.and_then(|v| v.ref_width))
                .unwrap_or_else(|| {
                    let min = (viewport * 0.24).clamp(72., 128.);
                    self.ref_column_width(ui, (viewport * 0.138).clamp(min, 220.))
                })
                .max(if self.branch_edit.is_some() {
                    140.
                } else {
                    32.
                })
                .min((viewport - graph_min - trailing_min).clamp(0., 300.))
        } else {
            0.
        };
        let last_lane = self.repo.graph_lanes.saturating_sub(1);
        let content_width =
            last_lane.max(1) as f32 * LANE_SPACING + 2. * (GRAPH_GUTTER + GRAPH_PADDING);
        let graph_left = left + refw;
        let gwidth = if self.prefs.show_graph {
            let max_width = content_width
                .min(viewport - refw - trailing_min)
                .max(MIN_GRAPH_WIDTH);
            dragged_column_width(ui, graph_id, graph_left)
                .or_else(|| layout.and_then(|v| v.width))
                .unwrap_or(150.)
                .clamp(MIN_GRAPH_WIDTH, max_width)
        } else {
            0.
        };
        let graph_right = graph_left + gwidth;
        let date_x = if show_message {
            (hdr.right() - dw - sw).max(graph_right)
        } else {
            graph_right
        };
        let hash_x = date_x + dw;
        let p = ui.painter();
        for (left, right, label) in [
            (left, graph_left, "BRANCH / TAG"),
            (graph_left, graph_right, "GRAPH"),
            (graph_right, date_x, "COMMIT MESSAGE"),
            (date_x, hash_x, "DATE"),
            (hash_x, hash_x + sw, "HASH"),
        ] {
            let right = right.min(options_rect.left());
            if right <= left {
                continue;
            }
            let cell = Rect::from_min_max(pos2(left, hdr.top()), pos2(right, hdr.bottom()));
            let icon = match label {
                "BRANCH / TAG" if refw <= REF_ICON_THRESHOLD => Some(("branch", "Branch / Tag")),
                "GRAPH" if gwidth <= MIN_GRAPH_WIDTH => Some(("graph", "Graph")),
                _ => None,
            };
            let cell_painter = p.with_clip_rect(cell.intersect(p.clip_rect()));
            if let Some((symbol, hint)) = icon {
                glyph(
                    &cell_painter,
                    cell.left_center() + vec2(13., 0.),
                    symbol,
                    14.,
                    DIM,
                );
                ui.interact(
                    cell.shrink2(vec2(10., 0.)),
                    ui.id().with(("column-icon", label)),
                    Sense::hover(),
                )
                .on_hover_text(hint);
                continue;
            }
            let (inset, size) = if matches!(label, "DATE" | "HASH") {
                (4., 10.)
            } else {
                (6., 10.5)
            };
            code(
                &cell_painter,
                pos2(left + inset, hdr.center().y),
                Align2::LEFT_CENTER,
                label,
                size,
                DIM,
            );
        }
        if self.search.as_ref().is_some_and(|s| !s.trim().is_empty())
            && self.repo.more
            && link_button(ui, "Search the full history").clicked()
        {
            self.search_full_history();
        }
        let term = self.search.as_deref().unwrap_or("").trim().to_lowercase();
        let mut rows = Vec::new();
        if self.working_row_visible() {
            rows.push(None);
        }
        rows.extend(self.visible_commits(&term).map(Some));
        let jump = self.jump.take();
        let jump_pos = jump.as_ref().and_then(|s| {
            rows.iter()
                .position(|i| i.is_some_and(|n| self.repo.commits[n].id == *s))
        });
        let mut area =
            scroll::vertical(ui, ("history", &self.repo.root)).auto_shrink([false, false]);
        let bounds = ui.available_rect_before_wrap();
        let lane_scroll = if gwidth > 0. {
            let column = bounds.with_min_x(graph_left).with_max_x(graph_right);
            let mut lanes = ui.new_child(egui::UiBuilder::new().max_rect(column));
            let lane_area = scroll::horizontal(&mut lanes, ("graph-lanes", &self.repo.root))
                .min_scrolled_width(0.)
                .auto_shrink([false, false])
                .drag_to_scroll(false)
                .show(&mut lanes, |ui| ui.set_min_width(content_width));
            if content_width > gwidth {
                area =
                    area.max_height((bounds.height() - lanes.spacing().scroll.bar_width).max(0.));
            }
            lane_area.state.offset.x
        } else {
            0.
        };
        let single_column = if last_lane == 1 {
            0.
        } else {
            (1. - (gwidth - 2. * GRAPH_GUTTER - GRAPH_PADDING) / LANE_SPACING).clamp(0., 1.)
        };
        let min_node =
            egui::lerp(2. * GRAPH_PADDING..=GRAPH_GUTTER, single_column) + LANE_SPACING / 2.;
        let max_node = egui::lerp(
            gwidth + GRAPH_PADDING - GRAPH_GUTTER..=GRAPH_GUTTER,
            single_column,
        ) + LANE_SPACING / 2.;
        if let Some(i) = jump_pos {
            area = area.vertical_scroll_offset(
                (i as f32 * GRAPH_ROW_PITCH - ui.available_height() / 2.).max(0.),
            )
        }
        if self.scroll_to_wip {
            area = area.vertical_scroll_offset(0.);
            self.scroll_to_wip = false;
        }
        let count = rows.len();
        if count == 0 {
            Frame::NONE.inner_margin(16).show(ui, |ui| {
                ui.label(if self.repo.commits.is_empty() {
                    "History will appear after the first commit."
                } else {
                    "No matching commits."
                });
            });
        }
        let scroll = area.show_rows(ui, GRAPH_ROW_PITCH, count, |ui, range| {
            ui.spacing_mut().item_spacing = vec2(0., 0.);
            for &index in &rows[range] {
                let (_, r) = ui.allocate_space(vec2(ui.available_width(), GRAPH_ROW_PITCH));
                let commit_id = index.map(|i| self.repo.commits[i].id.as_str());
                let resp = ui
                    .interact(
                        r,
                        ui.id().with((&self.repo.root, commit_id)),
                        Sense::click_and_drag(),
                    )
                    .on_hover_cursor(ACTION_CURSOR);
                let p = ui.painter_at(r.intersect(ui.clip_rect()));
                let gy = r.center().y;
                let body = Rect::from_center_size(r.center(), vec2(r.width(), GRAPH_ROW_HEIGHT));
                let lane_x = |lane: usize| GRAPH_GUTTER + (lane as f32 + 0.5) * LANE_SPACING - lane_scroll;
                let xx = |lane| graph_left + lane_x(lane);
                let node_x = |lane| graph_left + lane_x(lane).clamp(min_node, max_node);
                let msgx = graph_right + 8.;
                let highlight = if show_message { body.with_min_x(graph_right) } else { body };
                let gr = r.with_min_x(graph_left).with_max_x(graph_right);
                let gp = p.with_clip_rect(gr.intersect(p.clip_rect()));
                if let Some(index) = index {
                    let c = self.repo.commits[index].clone();
                    let graph = &self.repo.graph[index];
                    let color = PALETTE[graph.color % PALETTE.len()];
                    let sel = self.commit_selected(&c.id);
                    let highlighted = sel || resp.hovered();
                    if highlighted {
                        p.rect_filled(highlight, 0., if sel { selection } else { ROW_HOVER });
                    }
                    let node = (gwidth > 0.).then(|| pos2(node_x(graph.lane), gy));
                    let junction = pos2(xx(graph.lane), gy);
                    if let Some(node) = node {
                        gp.rect_filled(
                            Rect::from_min_max(
                                pos2(node.x, body.top()),
                                pos2(gr.right(), body.bottom()),
                            ),
                            0.,
                            mix(CANVAS, color, if highlighted { 0.5 } else { 0.1 }),
                        );
                        gp.rect_filled(
                            Rect::from_min_max(
                                pos2(gr.right() - 2., body.top()),
                                pos2(gr.right(), body.bottom()),
                            ),
                            0.,
                            color,
                        );
                        if term.is_empty() {
                            for edge in &graph.incoming {
                                let x = xx(edge.lane);
                                graph_edge(
                                    &gp,
                                    if edge.ends_here { junction } else { pos2(x, r.bottom() + 1.) },
                                    pos2(x, r.top() - 1.),
                                    Stroke::new(2.0_f32, PALETTE[edge.color % PALETTE.len()]),
                                    edge.pending,
                                );
                            }
                            for &(lane, color) in &graph.outgoing {
                                graph_edge(
                                    &gp,
                                    junction,
                                    pos2(xx(lane), r.bottom() + 1.),
                                    Stroke::new(2.0_f32, PALETTE[color % PALETTE.len()]),
                                    c.stash.is_some(),
                                );
                            }
                        }
                    }
                    let mut dragged_ref = None;
                    if refw > 0. && self.branch_edit.is_some() && self.selected == c.id {
                        let field = Rect::from_min_max(
                            pos2(r.left() + 7., r.top()),
                            pos2(r.left() + refw - 4., r.bottom()),
                        );
                        if let Some(node) = node {
                            p.line_segment([field.right_center(), node], Stroke::new(1.4_f32, color));
                        }
                        self.branch_input(ui, field);
                    } else if refw > 0. {
                        dragged_ref = self.graph_ref_badges(ui, &resp, index, node, refw, color);
                    }
                    if let Some(node) = node {
                        let mut icon = gp.clone();
                        if node != junction {
                            icon.set_opacity(0.5 + 0.5 * single_column);
                        }
                        if c.stash.is_some() {
                            let tile = Rect::from_center_size(node, vec2(20., 20.));
                            icon.rect_filled(tile, 0., PANEL);
                            icon.extend(egui::Shape::dotted_line(
                                &[tile.left_top(), tile.right_top(), tile.right_bottom(), tile.left_bottom(), tile.left_top()],
                                color, 4., 1.,
                            ));
                            glyph(&icon, node, "stash", 15., color);
                            if resp.hover_pos().is_some_and(|at| tile.contains(at)) {
                                resp.clone().on_hover_text_at_pointer("Stash");
                            }
                        } else if c.parents.len() > 1 {
                            icon.circle_filled(node, 5.5, color);
                        } else {
                            let avatar = Rect::from_center_size(node, vec2(18., 18.));
                            icon.circle_filled(node, AVATAR_RADIUS, color);
                            self.avatars.paint(&icon, avatar, 9, &self.repo, Some(&c));
                            if resp.hover_pos().is_some_and(|at| at.distance(node) <= AVATAR_RADIUS) {
                                resp.clone().on_hover_text_at_pointer(
                                    format!("{} <{}>", c.author, c.email),
                                );
                            }
                        }
                    }
                    if show_message {
                        let clip = Rect::from_min_max(
                            pos2(msgx, r.top()),
                            pos2((date_x - 4.).max(msgx), r.bottom()),
                        );
                        let ink = if c.id == self.repo.head || sel { BRIGHT } else if c.stash.is_some() { MUTED } else { TEXT };
                        let mut job = egui::text::LayoutJob::simple_singleline(c.subject.clone(), font(12.), ink);
                        job.sections[0].format.italics = c.stash.is_some();
                        let message = p.layout_job(job);
                        p.with_clip_rect(clip.intersect(p.clip_rect())).galley(
                            clip.left_center() - vec2(0., message.size().y / 2.), message, ink,
                        );
                    }
                    if dw > 0. {
                        let iso_date = c.date.split(' ').next().unwrap_or_default();
                        let date = iso_date.rsplit('-').collect::<Vec<_>>().join("-");
                        code(
                            &p,
                            pos2(date_x + 3., gy),
                            Align2::LEFT_CENTER,
                            &date,
                            10.,
                            DIM,
                        );
                    }
                    if sw > 0. {
                        code(
                            &p,
                            pos2(hash_x + 3., gy),
                            Align2::LEFT_CENTER,
                            git::short(&c.id),
                            10.,
                            DIM,
                        )
                    }
                    if c.stash.is_none() && (self.multi.is_none() || !sel) {
                        resp.dnd_set_drag_payload(dragged_ref.unwrap_or_else(|| c.id.clone()));
                    }
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, ui.is_enabled(), sel, &c.subject));
                    if resp.clicked() {
                        self.select_graph_commit(index, ui.input(|i| i.modifiers));
                    } else if resp.secondary_clicked() && self.ref_menu.is_none() && !sel {
                        self.select(&c.id);
                    }
                    if let Some(i) = c.stash {
                        self.stash_menu(&resp, &self.repo.stashes[i].clone());
                        continue;
                    }
                    if let Some(source) = resp.dnd_release_payload::<String>() {
                        let target = self
                            .repo
                            .labels
                            .get(&c.id)
                            .into_iter()
                            .flatten()
                            .map(|i| &self.repo.refs[*i])
                            .find(|r| r.kind == RefType::Branch)
                            .map(|r| r.full.clone())
                            .unwrap_or_else(|| c.id.clone());
                        self.dropped_ref(&source, &target);
                    }
                    if self.ref_menu.is_none() {
                        self.commit_menu(&resp, &c);
                    }
                } else {
                    let sel = self.selected.is_empty();
                    let count = self.repo.changes.iter().filter(|f| f.conflict()).count();
                    if self.repo.op == "merge" || self.repo.resolving_conflicts() && count > 0 {
                        p.rect_filled(
                            highlight,
                            0.,
                            if count > 0 { MERGE_BANNER } else { ACTIVE_REF },
                        );
                        if gwidth > 0. {
                            let parents = self
                                .repo
                                .graph
                                .iter()
                                .find(|g| !g.hidden)
                                .map(|g| g.incoming.as_slice())
                                .unwrap_or_default();
                            let lanes = parents.iter().map(|edge| edge.lane);
                            let x = lanes.clone().min().zip(lanes.max())
                                .map_or(node_x(0), |(a, b)| (node_x(a) + node_x(b)) / 2.);
                            let node = pos2(x, gy);
                            gp.rect_filled(
                                Rect::from_min_max(pos2(x, body.top()), pos2(msgx - 8., body.bottom())),
                                0.,
                                mix(CANVAS, FOCUS_BLUE, 0.43),
                            );
                            for edge in parents {
                                graph_edge(
                                    &gp,
                                    node,
                                    pos2(xx(edge.lane), r.bottom()),
                                    Stroke::new(1.8_f32, PALETTE[edge.color % PALETTE.len()]),
                                    true,
                                );
                            }
                            gp.circle_filled(node, 5., CANVAS);
                            let ring: Vec<_> = (0..=24)
                                .map(|i| {
                                    node + egui::Vec2::angled(std::f32::consts::TAU * i as f32 / 24.)
                                        * 5.
                                })
                                .collect();
                            gp.extend(egui::Shape::dotted_line(&ring, FOCUS_BLUE, 3., 0.95));
                        }
                        let target = self.repo.current();
                        let message = match count {
                            0 => format!("Ready to finish merging into {target}"),
                            1 => format!(
                                "A file conflict was found when attempting to merge into {target}"
                            ),
                            _ => format!(
                                "{count} file conflicts were found when attempting to merge into {target}"
                            ),
                        };
                        if show_message {
                            glyph(
                                &p,
                                pos2(msgx + 8., gy),
                                if count > 0 { "warning" } else { "check" },
                                14.,
                                BRIGHT,
                            );
                            text(
                                &p.with_clip_rect(highlight.intersect(p.clip_rect())),
                                pos2(msgx + 22., gy),
                                Align2::LEFT_CENTER,
                                &message,
                                12.7,
                                Color32::WHITE,
                            );
                        }
                        resp.clone().on_hover_text(message);
                    } else {
                        let highlighted = sel || resp.hovered();
                        if highlighted {
                            p.rect_filled(highlight, 0., if sel { selection } else { ROW_HOVER });
                        }
                        if gwidth > 0. {
                            let parent = self
                                .repo
                                .graph
                                .iter()
                                .find(|g| !g.hidden)
                                .and_then(|g| g.incoming.first());
                            let (lane, color) = parent.map_or((0, 0), |edge| (edge.lane, edge.color));
                            let color = PALETTE[color % PALETTE.len()];
                            let node = pos2(node_x(lane), gy);
                            gp.rect_filled(
                                Rect::from_min_max(
                                    pos2(node.x, body.top()),
                                    pos2(graph_right, body.bottom()),
                                ),
                                0.,
                                mix(CANVAS, color, if highlighted { 0.5 } else { 0.1 }),
                            );
                            if parent.is_some() {
                                gp.extend(egui::Shape::dashed_line(
                                    &[node, pos2(node.x, r.bottom() + 1.)],
                                    Stroke::new(1.8_f32, color),
                                    2.,
                                    2.,
                                ));
                            }
                            gp.circle_filled(node, 9., CANVAS);
                            let ring: Vec<_> = (0..=40)
                                .map(|i| {
                                    node + egui::Vec2::angled(std::f32::consts::TAU * i as f32 / 40.)
                                        * 9.
                                })
                                .collect();
                            gp.extend(egui::Shape::dashed_line(
                                &ring,
                                Stroke::new(1.7_f32, color),
                                2.4,
                                1.8,
                            ));
                        }
                        let label = "// Uncommited changes";
                        let counts = FileStatus::working_counts(&self.repo.changes);
                        if show_message {
                            let p = p.with_clip_rect(highlight.with_max_x(date_x));
                            let badges: Vec<_> = counts
                                .iter()
                                .map(|(kind, n)| {
                                    (*kind, p.layout_no_wrap(n.to_string(), font(12.), BRIGHT))
                                })
                                .collect();
                            let badge_width: f32 = badges.iter().map(|(_, n)| 18. + n.size().x).sum();
                            let ink = if sel { BRIGHT } else { TEXT };
                            let mut job =
                                egui::text::LayoutJob::simple_singleline(label.into(), bold_font(12.), ink);
                            job.wrap = egui::text::TextWrapping::truncate_at_width(
                                (date_x - msgx - badge_width - 12.).max(1.),
                            );
                            let galley = p.layout_job(job);
                            let mut x = msgx + galley.size().x + 12.;
                            p.galley(pos2(msgx, gy - galley.size().y / 2.), galley, ink);
                            for (status, n) in badges {
                                status.paint(&p, pos2(x + 5., gy));
                                let size = n.size();
                                p.galley(pos2(x + 14., gy - size.y / 2.), n, BRIGHT);
                                x += 18. + size.x;
                            }
                        }
                        resp.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::SelectableLabel,
                                ui.is_enabled(),
                                sel,
                                label,
                            )
                        });
                        resp.clone().on_hover_ui(|ui| {
                            ui.label(label);
                            for (status, n) in counts {
                                ui.label(format!("{n} {}", status.label()));
                            }
                        });
                    }
                    if resp.clicked() {
                        self.select("");
                        self.prefs.right = true;
                    }
                }
            }
        });
        self.scroll_history(
            scroll.state.offset.y,
            scroll.inner_rect.height(),
            scroll.content_size.y,
        );
        for (column_id, width, right, hint) in [
            (ref_id, refw, graph_left, "Drag to resize Branch / Tag"),
            (graph_id, gwidth, graph_right, "Drag to resize Graph"),
        ] {
            if width <= 0. {
                continue;
            }
            let grip = hdr
                .with_min_x(right - 10.)
                .with_max_x(right.min(options_rect.left()));
            let body_grip = Rect::from_min_max(
                pos2(right - 5., hdr.bottom()),
                pos2(right + 5., scroll.inner_rect.bottom()),
            );
            let mut color = LINE;
            for (rect, id) in [(grip, column_id), (body_grip, column_id.with("rows"))] {
                let handle = ui
                    .interact(rect, id, Sense::click_and_drag())
                    .on_hover_and_drag_cursor(egui::CursorIcon::ResizeHorizontal)
                    .on_hover_text(hint);
                if handle.hovered() || handle.dragged() {
                    color = DIM;
                }
                if handle.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()) {
                    if let Some(at) = handle.interact_pointer_pos() {
                        ui.data_mut(|data| data.insert_temp(column_id, at.x - right));
                    }
                }
                if handle.drag_stopped_by(egui::PointerButton::Primary) {
                    let layout = self
                        .prefs
                        .graph_refs
                        .entry(self.repo.root.clone())
                        .or_default();
                    if column_id == ref_id {
                        layout.ref_width = Some(refw);
                    } else {
                        layout.width = Some(gwidth);
                    }
                    self.save();
                }
            }
            line(
                ui.painter(),
                pos2(right, hdr.top()),
                pos2(right, hdr.bottom()),
                color,
            );
        }
    }
    fn branch_input(&mut self, ui: &mut Ui, rect: Rect) {
        let edit = self.branch_edit.as_mut().unwrap();
        let mut cell = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        let field = cell.add(
            TextEdit::singleline(&mut edit.name)
                .id(BRANCH_NAME_FIELD.into())
                .hint_text(hint("enter branch name"))
                .margin(Margin::symmetric(10, 2))
                .min_size(rect.size())
                .vertical_align(Align::Center)
                .background_color(mix(CANVAS, Color32::BLACK, 0.2)),
        );
        if field.changed() {
            edit.error = None;
        }
        if field.lost_focus() {
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.submit_branch();
            } else {
                self.branch_edit = None;
            }
        }
    }
}
