use crate::{
    git::{RefType, Reference},
    paint::*,
    workspace::Workspace,
};
use eframe::egui::{self, pos2, vec2, Align2, Color32, Pos2, Rect, Response, Sense, Stroke, Ui};
use std::sync::Arc;

const HEIGHT: f32 = 22.;
const PAIRED_ICON_GAP: f32 = 4.5;

fn extra_refs(ui: &Ui, extra: usize) -> (Option<Arc<egui::Galley>>, f32) {
    let label = (extra > 0).then(|| {
        ui.painter()
            .layout_no_wrap(format!("+{extra}"), font(12.), Color32::PLACEHOLDER)
    });
    let space = label.as_ref().map_or(0., |g| g.size().x + 10.);
    (label, space)
}

struct RefIcons<'a> {
    reference: &'a Reference,
    paired: bool,
    counts: Option<Arc<egui::Galley>>,
}

impl<'a> RefIcons<'a> {
    fn new(ui: &Ui, r: &'a Reference, paired: bool) -> Self {
        Self {
            reference: r,
            paired,
            counts: tracking_counts(ui.painter(), [(r.behind, '↓'), (r.ahead, '↑')]),
        }
    }

    fn width(&self) -> f32 {
        let icons = if self.paired {
            33. + PAIRED_ICON_GAP
        } else {
            21.
        };
        icons
            + self
                .counts
                .as_ref()
                .map_or(0., |g| tracking_badge_size(g).x + 5.)
    }

    fn paint(
        &self,
        app: &mut Workspace,
        ui: &Ui,
        row: &Response,
        tag: Rect,
        ink: Color32,
        badge_fill: Color32,
    ) -> Option<Rect> {
        let p = ui.painter_at(tag.intersect(row.rect));
        let symbol = match self.reference.kind {
            RefType::Tag => "tag",
            RefType::Remote => "remote",
            RefType::Branch => "computer",
        };
        let at = tag.right_center() - vec2(self.width() - 10., 0.);
        if self.reference.kind != RefType::Remote {
            glyph(&p, at, symbol, 14., ink);
        }
        let mut remote_icon = None;
        if self.paired || self.reference.kind == RefType::Remote {
            let (label, at) = if self.paired {
                (
                    &self.reference.upstream,
                    at + vec2(14. + PAIRED_ICON_GAP, 0.),
                )
            } else {
                (&self.reference.label, at)
            };
            let target = app.repo.remote_branch(label);
            let remote = target.and_then(|(name, _)| app.repo.avatar_remote(name));
            app.avatars.paint_branch_remote(&p, at, 13., remote, ink);
            let hit = Rect::from_center_size(at, vec2(14., tag.height()));
            remote_icon = Some(hit);
            if ui
                .ctx()
                .pointer_hover_pos()
                .is_some_and(|p| hit.contains(p))
            {
                let hint = match target {
                    Some((remote, branch)) => format!("{remote} -> {branch} (Remote Branch)"),
                    None => format!("{label} (Remote Branch)"),
                };
                row.clone().on_hover_text_at_pointer(hint);
            }
        }
        if let Some(counts) = &self.counts {
            let badge = paint_tracking_badge(
                &p,
                tag.right_center() - vec2(2., 0.),
                counts.clone(),
                ink,
                badge_fill,
            );
            if ui.rect_contains_pointer(badge) {
                row.clone().on_hover_text(self.reference.tracking_hint());
            }
        }
        remote_icon
    }
}

impl Workspace {
    pub(super) fn ref_column_width(&self, ui: &Ui, preferred: f32) -> f32 {
        let mut width = preferred;
        for r in &self.repo.refs {
            let Some(items) = self.repo.labels.get(&r.id) else {
                continue;
            };
            if r.ahead == 0 && r.behind == 0 && (items.len() == 1 || r.kind != RefType::Branch) {
                continue;
            }
            let leading = if r.label == self.repo.branch { 19. } else { 5. };
            let (_, extra) = extra_refs(ui, items.len() - 1);
            let fixed = 9. + leading + RefIcons::new(ui, r, false).width() + extra;
            let name = ui
                .painter()
                .layout_no_wrap(r.label.clone(), font(12.), BRIGHT);
            width = width
                .max((fixed + name.size().x).min(220.))
                .max(fixed + 20.);
        }
        width
    }

    pub(super) fn graph_ref_badges(
        &mut self,
        ui: &mut Ui,
        row: &Response,
        index: usize,
        node: Option<Pos2>,
        column: f32,
        color: Color32,
    ) -> Option<String> {
        let commit = &self.repo.commits[index].id;
        let highlighted = row.hovered() || self.multi.is_none() && self.selected == *commit;
        let (mut items, inherited) = match self.repo.labels.get(commit) {
            Some(items) => (items.clone(), false),
            None if highlighted => {
                let tip = self.repo.graph[index].branch_tip?;
                let branches = self.repo.labels[&self.repo.commits[tip].id]
                    .iter()
                    .copied()
                    .filter(|&i| self.repo.refs[i].kind != RefType::Tag)
                    .collect();
                (branches, true)
            }
            None => return None,
        };
        items.sort_by_key(|&i| {
            let r = &self.repo.refs[i];
            match r.kind {
                RefType::Branch if r.label == self.repo.branch => 0,
                RefType::Branch => 1,
                RefType::Remote => 2,
                RefType::Tag => 3,
            }
        });
        let reference = self.repo.refs[items[0]].clone();
        let current = reference.kind == RefType::Branch && reference.label == self.repo.branch;
        let checked = current && !inherited;
        let ink = mix(color, Color32::WHITE, 0.75);
        let ink = if inherited {
            mix(CANVAS, ink, 0.5)
        } else {
            ink
        };
        let fill = if inherited {
            mix(CANVAS, color, 0.125)
        } else if highlighted || current {
            highlighted_ref_fill(color)
        } else {
            mix(CANVAS, color, 0.25)
        };
        let p = ui.painter_at(row.rect);
        let tracking_pair = items.len() == 2 && {
            let other = &self.repo.refs[items[1]];
            other.kind == RefType::Remote && other.label == reference.upstream
        };
        let (count, count_space) = extra_refs(ui, if tracking_pair { 0 } else { items.len() - 1 });
        let leading = if checked { 19. } else { 5. };
        let mut icons = RefIcons::new(ui, &reference, tracking_pair);
        if inherited {
            icons.counts = None;
        }
        let trailing = icons.width();
        let compact = column <= super::REF_ICON_THRESHOLD;
        let name = egui::WidgetText::from(if compact { "" } else { &reference.label }).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            (column - 9. - leading - trailing - count_space).max(1.),
            font(12.),
        );
        let name_hidden = compact || name.elided;
        let width = name.size().x + leading + trailing;
        // Keep the trailing counts inside the branch column when even the truncated name cannot fit.
        let left = row.rect.left() + (column - width - count_space).min(9.);
        let y = row.rect.center().y;
        let tag = Rect::from_min_size(pos2(left, y - HEIGHT / 2.), vec2(width, HEIGHT));
        if let Some(node) = node.filter(|_| !inherited) {
            p.line_segment(
                [tag.right_center(), node],
                Stroke::new(1.0_f32, if highlighted || current { color } else { fill }),
            );
        }
        p.rect_filled(tag, 2., fill);
        if checked {
            glyph(&p, tag.left_center() + vec2(10., 0.), "check", 13., ink);
        }
        let stack = ui.make_persistent_id(("branch-stack", &self.repo.root, commit));
        let remote_icon = icons.paint(
            self,
            ui,
            row,
            tag,
            ink,
            mix(
                CANVAS,
                color,
                if highlighted || current { 0.25 } else { 0.45 },
            ),
        );
        p.galley_with_override_text_color(
            pos2(tag.left() + leading, y - name.size().y / 2.),
            name,
            ink,
        );
        let bounds = if let Some(count) = count {
            let extra = Rect::from_min_size(
                tag.right_top() + vec2(4., 0.),
                vec2(count.size().x + 6., HEIGHT),
            );
            p.rect_filled(extra, 2., fill);
            p.galley(extra.center() - count.size() * 0.5, count, ink);
            tag.union(extra)
        } else {
            tag
        }
        .intersect(row.rect);
        if inherited {
            return None;
        }
        let badge_ref = |at| {
            if tracking_pair && remote_icon.is_some_and(|icon| icon.contains(at)) {
                items[1]
            } else {
                items[0]
            }
        };
        // The badge and commit share a row. Use the press point before the pointer moves away.
        if row.drag_started() {
            let origin = ui.input(|i| i.pointer.press_origin())?;
            if reference.kind != RefType::Tag && tag.contains(origin) {
                return Some(self.repo.refs[badge_ref(origin)].full.clone());
            }
        }

        let over_remote = remote_icon.is_some_and(|icon| ui.rect_contains_pointer(icon));
        let over_tag = ui.rect_contains_pointer(bounds);
        if let Some(at) = row
            .interact_pointer_pos()
            .filter(|_| over_tag && row.secondary_clicked())
        {
            let selected = self.repo.refs[badge_ref(at)].clone();
            self.open_ref_menu(row, at, &selected);
        }
        if items.len() == 1 {
            if name_hidden && over_tag && !over_remote {
                row.clone().on_hover_text_at_pointer(&reference.label);
            }
            return None;
        }
        if over_remote || self.ref_menu.is_some() || !ui.is_enabled() || !ui.is_rect_visible(bounds)
        {
            return None;
        }
        let layer = egui::LayerId::new(egui::Order::Foreground, stack);
        let over_stack = ui
            .ctx()
            .pointer_hover_pos()
            .and_then(|pos| ui.ctx().layer_id_at(pos))
            == Some(layer);
        if row.hovered() && over_tag || over_stack {
            self.expanded_ref_badges(ui, stack, bounds, &mut items, color);
        }
        None
    }

    fn expanded_ref_badges(
        &mut self,
        ui: &Ui,
        id: egui::Id,
        tag: Rect,
        items: &mut [usize],
        lane_color: Color32,
    ) {
        let bounds = ui.clip_rect();
        let width = items
            .iter()
            .map(|&i| {
                let r = &self.repo.refs[i];
                let checked = r.kind == RefType::Branch && r.label == self.repo.branch;
                let name = ui
                    .painter()
                    .layout_no_wrap(r.label.clone(), font(12.), BRIGHT);
                name.size().x
                    + (if checked { 22. } else { 6. })
                    + RefIcons::new(ui, r, false).width()
            })
            .fold(tag.width(), f32::max)
            .ceil()
            .min(bounds.width());
        let below = bounds.bottom() - tag.top();
        let above = tag.bottom() - bounds.top();
        let upward = items.len() as f32 * HEIGHT > below && above > below;
        let (anchor, pivot, room) = if upward {
            items.reverse();
            (tag.left_bottom(), Align2::LEFT_BOTTOM, above)
        } else {
            (tag.left_top(), Align2::LEFT_TOP, below)
        };
        egui::Area::new(id)
            .order(egui::Order::Foreground)
            .pivot(pivot)
            .fixed_pos(anchor)
            .constrain_to(bounds)
            .default_width(width)
            .fade_in(false)
            .show(ui.ctx(), |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = vec2(0., 0.);
                scroll::vertical(ui, "extra-refs")
                    .max_height(room)
                    .stick_to_bottom(upward)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for &i in items.iter() {
                            self.expanded_ref_badge(ui, i, lane_color);
                        }
                    });
            });
    }

    fn expanded_ref_badge(&mut self, ui: &mut Ui, index: usize, color: Color32) {
        let r = self.repo.refs[index].clone();
        let checked = r.kind == RefType::Branch && r.label == self.repo.branch;
        let left = if checked { 21. } else { 5. };
        let ink = mix(color, Color32::WHITE, 0.8);
        let width = ui.available_width();
        let icons = RefIcons::new(ui, &r, false);
        let name = ui.painter().layout(
            r.label.clone(),
            font(12.),
            ink,
            (width - left - icons.width()).max(1.),
        );
        let (rect, response) = frame(
            ui,
            vec2(width, HEIGHT.max(name.size().y + 4.)),
            Sense::click_and_drag(),
        );
        let p = ui.painter();
        p.rect_filled(
            rect,
            2.,
            if checked || response.hovered() {
                highlighted_ref_fill(color)
            } else {
                mix(CANVAS, color, 0.32)
            },
        );
        if checked {
            glyph(p, rect.left_center() + vec2(10., 0.), "check", 13., ink);
        }
        icons.paint(
            self,
            ui,
            &response,
            rect,
            ink,
            mix(
                CANVAS,
                color,
                if checked || response.hovered() {
                    0.25
                } else {
                    0.45
                },
            ),
        );
        p.galley(
            rect.left_center() + vec2(left, -name.size().y / 2.),
            name,
            ink,
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), &r.label)
        });
        response.dnd_set_drag_payload(r.full.clone());
        if let Some(source) = response.dnd_release_payload::<String>() {
            self.dropped_ref(&source, &r.full);
        }
        if let Some(at) = response
            .interact_pointer_pos()
            .filter(|_| response.secondary_clicked())
        {
            self.open_ref_menu(&response, at, &r);
        } else if response.clicked() {
            self.select(&r.id);
        }
    }
}
