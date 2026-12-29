use crate::{
    activity::{
        loading::{self, Indicator},
        LOGS_TITLE,
    },
    git, menu,
    operations::Action,
    paint::*,
    workspace::{Dialog, OpenIn, View, Workspace},
};
use eframe::egui::{self, panel::Side, pos2, vec2, Align, Align2, Layout, Rect, Sense, Ui};
use std::{
    ops::RangeInclusive,
    path::{Path, PathBuf},
    sync::Arc,
};

struct TabDrag {
    tab_id: egui::Id,
    grab_offset: egui::Vec2,
}

struct RepositoryTab {
    path: PathBuf,
    active: bool,
    label: Arc<egui::Galley>,
    body: egui::Response,
    close: egui::Response,
}

impl RepositoryTab {
    const CORNERS: egui::CornerRadius = egui::CornerRadius {
        nw: 5,
        ne: 5,
        sw: 0,
        se: 0,
    };

    fn surface(rect: Rect) -> Rect {
        Rect::from_min_max(rect.min + vec2(1., 4.), rect.max)
    }

    fn close_rect(rect: Rect) -> Rect {
        Rect::from_center_size(rect.right_center() - vec2(12., 0.), vec2(21., 25.))
    }

    fn allocate(ui: &mut Ui, path: &Path, active: bool) -> Self {
        let ink = if active { BRIGHT } else { MUTED };
        let label = ui
            .painter()
            .layout_no_wrap(git::name(path), bold_font(14.), ink);
        let width = (label.size().x + 62.).clamp(98., 185.);
        let (rect, _) = frame(ui, vec2(width, 34.), Sense::hover());
        let body = ui
            .interact(
                rect,
                ui.id().with(("repository-tab", path)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(ACTION_CURSOR);
        let close = ui
            .interact(
                Self::close_rect(rect),
                body.id.with("close"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(ACTION_CURSOR);
        if body.drag_started_by(egui::PointerButton::Primary)
            || close.drag_started_by(egui::PointerButton::Primary)
        {
            if let Some(origin) = ui.input(|i| i.pointer.press_origin()) {
                egui::DragAndDrop::set_payload(
                    ui.ctx(),
                    TabDrag {
                        tab_id: body.id,
                        grab_offset: origin - rect.min,
                    },
                );
            }
        }
        Self {
            path: path.to_owned(),
            active,
            label,
            body,
            close,
        }
    }

    fn paint(&self, p: &egui::Painter, rect: Rect, lifted: bool) {
        let tab = Self::surface(rect);
        if lifted {
            let shadow = egui::epaint::Shadow {
                offset: [0, 3],
                blur: 8,
                spread: 0,
                color: egui::Color32::from_black_alpha(100),
            };
            p.add(shadow.as_shape(tab, 5));
            p.rect(
                tab,
                5.,
                BUTTON,
                (1., mix(BUTTON, ACCENT, 0.5)),
                egui::StrokeKind::Inside,
            );
        } else if self.active {
            let fill = p.ctx().style().visuals.selection.bg_fill;
            p.rect_filled(tab, Self::CORNERS, fill);
            selection_line(p, tab);
        } else if self.body.hovered() {
            p.rect_filled(tab, Self::CORNERS, HOVER);
        }
        glyph(
            p,
            rect.left_center() + vec2(17., 1.),
            "branch",
            14.,
            if self.active { ACCENT } else { DIM },
        );
        let clip = Rect::from_min_max(
            pos2(rect.left() + 31., rect.top()),
            pos2(rect.right() - 21., rect.bottom()),
        );
        let at = clip.left_center() + vec2(0., 1. - self.label.size().y / 2.);
        p.with_clip_rect(clip).galley(
            at,
            self.label.clone(),
            if self.active { BRIGHT } else { MUTED },
        );
        if lifted || self.active || self.body.hovered() || self.close.hovered() {
            glyph(p, Self::close_rect(rect).center(), "x", 11., DIM);
        }
    }
}

impl Workspace {
    pub fn interface(&mut self, ctx: &egui::Context) {
        let idle = !self.busy();
        let repo_enabled = idle && !self.repo.root.as_os_str().is_empty();
        egui::TopBottomPanel::top("tabs")
            .frame(slab(PANEL))
            .exact_height(34.)
            .show(ctx, |ui| {
                let gap = ui
                    .with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(8.);
                        ui.add_enabled_ui(idle && self.dialog.is_none() && !self.logs_open, |ui| {
                            self.git_user_button(ui)
                        });
                        ui.add_enabled_ui(idle, |ui| self.repository_tabs(ui)).inner
                    })
                    .inner;
                if cfg!(target_os = "macos") && idle && self.dialog.is_none() && !self.logs_open {
                    let titlebar =
                        ui.interact(gap, ui.id().with("window-drag"), Sense::click_and_drag());
                    if titlebar.drag_started_by(egui::PointerButton::Primary) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    } else if titlebar.double_clicked() {
                        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                    }
                }
            });
        egui::TopBottomPanel::top("toolbar")
            .frame(slab(PANEL))
            .exact_height(48.)
            .show(ctx, |ui| {
                ui.add_enabled_ui(repo_enabled, |ui| self.toolbar(ui));
            });
        egui::TopBottomPanel::bottom("status-bar")
            .frame(slab(PANEL))
            .exact_height(26.)
            .show(ctx, |ui| {
                ui.add_enabled_ui(self.dialog.is_none() && !self.logs_open && idle, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(8.);
                        self.zoom_button(ui);
                        if icon(ui, "keyboard", "Keyboard shortcuts").clicked() {
                            self.dialog = Some(Dialog::Help);
                        }
                        if icon(ui, "logs", LOGS_TITLE).clicked() {
                            self.logs_open = true;
                        }
                    });
                });
            });
        if self.view.shows_history_panels() {
            let width = ctx.screen_rect().width();
            let max_left = (width * if width < 1000. { 0.22 } else { 0.34 }).max(155.);
            let left = self.side_panel(ctx, Side::Left, 120.0..=max_left, repo_enabled);
            let max_right = (width - left - (width * 0.41).min(365.))
                .max(160.)
                .min(width * 0.52);
            self.side_panel(ctx, Side::Right, 155.0..=max_right.max(155.), repo_enabled);
        }
        egui::CentralPanel::default()
            .frame(slab(CANVAS))
            .show(ctx, |ui| {
                self.error_banner(ui);
                ui.add_enabled_ui(idle, |ui| self.center(ui));
            });
        if self.show_sign_in(ctx) {
            return;
        }
        self.show_ref_menu(ctx);
        self.dialogs(ctx);
        self.activity_window(ctx);
        self.notifications
            .show(ctx, self.repo.stash_restore.is_some());
        if let Some((Indicator::Overlay(message), elapsed)) = self.progress() {
            loading::overlay(ctx, message, elapsed);
        }
    }

    fn zoom_button(&mut self, ui: &mut Ui) {
        let percent = (ui.ctx().zoom_factor() * 100.).round() as i32;
        let (rect, button) = frame(ui, vec2(62., 24.), Sense::click());
        let popup = button.id.with("zoom");
        if button.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup));
        }
        if button.hovered() || button.has_focus() || ui.memory(|m| m.is_popup_open(popup)) {
            ui.painter().rect_filled(rect, 4., HOVER);
        }
        let left = rect.left_center();
        glyph(ui.painter(), left + vec2(12., 0.), "zoom", 16., MUTED);
        text(
            ui.painter(),
            left + vec2(23., 0.),
            Align2::LEFT_CENTER,
            &format!("{percent}%"),
            13.,
            TEXT,
        );
        button.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::ComboBox,
                ui.is_enabled(),
                format!("Zoom {percent}%"),
            )
        });
        egui::popup_above_or_below_widget(
            ui,
            popup,
            &button.on_hover_text("Change zoom"),
            egui::AboveOrBelow::Above,
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                for n in [80, 90, 100, 110, 125, 150] {
                    if ui
                        .selectable_label(percent == n, format!("{n}%"))
                        .on_hover_cursor(ACTION_CURSOR)
                        .clicked()
                    {
                        self.prefs.zoom = n as f32 / 100.;
                        ui.ctx().set_zoom_factor(self.prefs.zoom);
                        ui.memory_mut(|m| m.close_popup());
                        self.save();
                    }
                }
            },
        );
    }

    fn side_panel(
        &mut self,
        ctx: &egui::Context,
        side: Side,
        widths: RangeInclusive<f32>,
        repo_enabled: bool,
    ) -> f32 {
        let width = ctx.screen_rect().width();
        let (name, open, default_width) = match side {
            Side::Left => (
                "references",
                self.prefs.left,
                self.prefs.left_width.unwrap_or(width * 0.218),
            ),
            Side::Right => (
                "inspector",
                self.prefs.right,
                self.prefs.right_width.unwrap_or(width * 0.248),
            ),
        };
        if !open {
            return 0.;
        }
        let content_style = ctx.style();
        ctx.style_mut(style_panel_edge);
        let response = egui::SidePanel::new(side, name)
            .default_width(default_width)
            .width_range(widths)
            .frame(slab(PANEL))
            .show(ctx, |ui| {
                ctx.set_style(content_style);
                ui.reset_style();
                ui.add_enabled_ui(repo_enabled, |ui| match side {
                    Side::Left => self.sidebar(ui),
                    Side::Right => self.inspector(ui),
                });
            });
        let actual = response.response.rect.width();
        match side {
            Side::Left => self.prefs.left_width = Some(actual),
            Side::Right => self.prefs.right_width = Some(actual),
        }
        actual
    }

    fn git_user_button(&mut self, ui: &mut Ui) {
        let identity = &self.repo.identity;
        let name = identity.name.trim();
        let email = identity.email.trim();
        let label = if name.is_empty() {
            "Set Git user"
        } else {
            name
        };
        let mut job = egui::text::LayoutJob::simple_singleline(label.into(), font(13.), BRIGHT);
        job.wrap = egui::text::TextWrapping::truncate_at_width(150.);
        let galley = ui.painter().layout_job(job);
        let (rect, button) = frame(ui, vec2(galley.size().x + 31., 26.), Sense::click());
        let popup = button.id.with("commit-signature");
        if button.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup));
        }
        let p = ui.painter();
        if button.hovered() || button.has_focus() || ui.memory(|m| m.is_popup_open(popup)) {
            p.rect_filled(rect, 4., CONTROL_HOVER);
        }
        let y = rect.center().y;
        let avatar = Rect::from_center_size(pos2(rect.left() + 13., y), vec2(18., 18.));
        self.avatars.paint(p, avatar, 2, &self.repo, None);
        p.galley(
            pos2(avatar.right() + 5., y - galley.size().y / 2.),
            galley,
            BRIGHT,
        );
        button.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
        });
        let edit = egui::popup_below_widget(
            ui,
            popup,
            &button.on_hover_text("Profile menu"),
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_width(235.);
                egui::Frame::NONE.inner_margin(8).show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Commit signature")
                            .strong()
                            .color(BRIGHT),
                    );
                    ui.add_space(5.);
                    ui.horizontal_top(|ui| {
                        let (avatar, _) = ui.allocate_exact_size(vec2(30., 30.), Sense::hover());
                        self.avatars
                            .paint(ui.painter(), avatar, 3, &self.repo, None);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.;
                            ui.label(
                                egui::RichText::new(if name.is_empty() {
                                    "Name not set"
                                } else {
                                    name
                                })
                                .color(BRIGHT),
                            );
                            ui.label(
                                egui::RichText::new(if email.is_empty() {
                                    "Email not set"
                                } else {
                                    email
                                })
                                .color(MUTED),
                            );
                        });
                    });
                });
                ui.separator();
                ui.add(Neutral.button("Edit Git configuration")).clicked()
            },
        );
        if edit == Some(true) {
            ui.memory_mut(|m| m.close_popup());
            self.form(Action::Identity, None);
        }
    }

    fn repository_tabs(&mut self, ui: &mut Ui) -> Rect {
        ui.spacing_mut().item_spacing = vec2(0., 0.);
        ui.style_mut().always_scroll_the_only_direction = true;
        ui.visuals_mut().clip_rect_margin = 0.;
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            if cfg!(target_os = "macos") && !ui.input(|i| i.viewport().fullscreen.unwrap_or(false))
            {
                // AppKit lays out the native window buttons in points, independent of app zoom.
                ui.add_space(74. / ui.ctx().zoom_factor());
            }
            // Leave room for the plus and a draggable gap after the tabs.
            let strip = ui.available_rect_before_wrap();
            let room = (strip.width() - 61.).max(0.);
            scroll::horizontal(ui, "tab-overflow")
                .max_width(room)
                .min_scrolled_width(0.)
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| self.repository_tab_row(ui));
                });
            if icon(ui, "plus", "Open a repository tab").clicked() {
                self.dialog = Some(Dialog::Library { focus_row: Some(0) })
            }
            let gap = ui.available_rect_before_wrap();
            #[cfg(target_os = "macos")]
            if let Some(native) = &self.native_tab_strip {
                native.cover(
                    Rect::from_min_max(strip.min, gap.left_bottom()),
                    ui.ctx().zoom_factor(),
                );
            }
            gap
        })
        .inner
    }

    fn repository_tab_row(&mut self, ui: &mut Ui) {
        let reveal = std::mem::take(&mut self.reveal_active_tab);
        // Keep hit rectangles in session order while painting the prospective order.
        let mut tabs: Vec<_> = self
            .prefs
            .tabs
            .iter()
            .map(|path| {
                let tab = RepositoryTab::allocate(ui, path, *path == self.repo.root);
                if tab.active && reveal {
                    tab.body.scroll_to_me(None);
                }
                tab
            })
            .collect();
        let Some(first) = tabs.first() else { return };
        let mut left = first.body.rect.left();
        let slot = self.repository_tab_drop(ui, &mut tabs);
        let active = tabs.iter().position(|tab| tab.active);
        for (index, tab) in tabs.into_iter().enumerate() {
            let rect = Rect::from_min_size(pos2(left, tab.body.rect.top()), tab.body.rect.size());
            left = rect.right();
            if slot == Some(index) {
                ui.painter().rect(
                    RepositoryTab::surface(rect),
                    RepositoryTab::CORNERS,
                    mix(TAB_BAR, ACCENT, 0.15),
                    (1., ACCENT),
                    egui::StrokeKind::Inside,
                );
            } else {
                tab.paint(ui.painter(), rect, false);
                if !tab.active && active != Some(index + 1) && !tab.body.hovered() {
                    let edge = RepositoryTab::surface(rect).shrink2(vec2(0., 5.));
                    line(ui.painter(), edge.right_top(), edge.right_bottom(), LINE);
                }
            }
            if slot.is_some() {
                continue;
            }
            if tab.close.middle_clicked()
                || tab.close.on_hover_text("Close tab").clicked()
                || tab.body.middle_clicked()
            {
                self.close_tab(&tab.path);
            } else if tab
                .body
                .on_hover_text(tab.path.display().to_string())
                .clicked()
                && !tab.active
            {
                self.open(&tab.path, OpenIn::CurrentTab);
            }
        }
    }

    fn repository_tab_drop(&mut self, ui: &Ui, tabs: &mut Vec<RepositoryTab>) -> Option<usize> {
        let drag = egui::DragAndDrop::payload::<TabDrag>(ui.ctx())?;
        if !ui.is_enabled() || !ui.input(|i| i.focused) {
            egui::DragAndDrop::clear_payload(ui.ctx());
            return None;
        }
        let pointer = ui.ctx().pointer_interact_pos()?;
        let source = tabs.iter().position(|tab| tab.body.id == drag.tab_id)?;
        let hit = tabs
            .iter()
            .position(|tab| tab.body.contains_pointer() || tab.close.contains_pointer());
        if hit.is_some() {
            // Moving the pointer to a strip edge reveals tabs beyond the viewport.
            ui.scroll_to_rect(Rect::from_center_size(pointer, vec2(48., 1.)), None);
        }
        let target = hit.unwrap_or(source);
        let moved = tabs.remove(source);
        tabs.insert(target, moved);
        if ui.input(|i| i.pointer.primary_released()) {
            egui::DragAndDrop::clear_payload(ui.ctx());
            if source != target {
                let moved = self.prefs.tabs.remove(source);
                self.prefs.tabs.insert(target, moved);
                self.save();
                ui.ctx().request_repaint();
            }
            return None;
        }
        let tab = &tabs[target];
        let ghost = Rect::from_min_size(
            pointer - drag.grab_offset + vec2(0., 4.),
            tab.body.rect.size(),
        );
        let layer = egui::LayerId::new(egui::Order::Tooltip, tab.body.id);
        let mut painter = ui.ctx().layer_painter(layer);
        painter.set_opacity(0.86);
        tab.paint(&painter, ghost, true);
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        Some(target)
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(0., 0.);
        ui.horizontal(|ui| {
            let width = ui.available_width();
            let labels = [
                ("undo", "Undo"),
                ("redo", "Redo"),
                ("pull", "Pull"),
                ("push", "Push"),
                ("branch", "Branch"),
                ("stash", "Stash"),
                ("pop", "Pop"),
            ];
            let active_button = match self.progress() {
                Some((Indicator::Toolbar(action), elapsed)) => Some((action, elapsed)),
                _ => None,
            };
            let action_width = if width < 700. { 26. } else { 48. };
            let group_width = labels.len() as f32 * action_width + 2. * 7. + 14.;
            ui.add_space(((width - group_width) / 2.).max(4.));
            let stashes = &self.repo.stashes;
            let selected_stash = stashes.iter().position(|s| s.id == self.selected);
            let pop_target = selected_stash.or_else(|| {
                stashes
                    .iter()
                    .position(|s| !s.branch.is_empty() && s.branch == self.repo.branch)
            });
            for (i, (k, caption)) in labels.into_iter().enumerate() {
                if matches!(i, 2 | 4) {
                    let (r, _) = frame(ui, vec2(7., 36.), Sense::hover());
                    line(
                        ui.painter(),
                        pos2(r.center().x, r.top() + 6.),
                        pos2(r.center().x, r.bottom() - 6.),
                        LINE,
                    );
                }
                let enabled = match i {
                    0 => !self.undo.is_empty(),
                    1 => !self.redo.is_empty(),
                    5 => !self.repo.changes.is_empty() && !self.repo.head.is_empty(),
                    6 => pop_target.is_some(),
                    _ => !self.repo.root.as_os_str().is_empty(),
                };
                let (caption, spin) = match active_button {
                    Some((action, elapsed))
                        if action == caption || (k == "pull" && action == "Fetch") =>
                    {
                        (action, Some(elapsed))
                    }
                    _ => (caption, None),
                };
                let b = ui
                    .add_enabled_ui(enabled, |ui| {
                        toolbar_button(
                            ui,
                            k,
                            caption,
                            action_width,
                            i == 4 && matches!(self.dialog, Some(Dialog::CreateBranch(_))),
                            spin,
                        )
                    })
                    .inner;
                let tip = match i {
                    0 => self
                        .undo
                        .last()
                        .map(|u| format!("Undo · {}", u.title))
                        .unwrap_or_else(|| "Undo the last operation".into()),
                    1 => "Redo the last operation".into(),
                    2 => "Pull from the remote".into(),
                    3 => "Push the current branch".into(),
                    4 if !self.repo.bare => {
                        "Create and check out a branch at the selected commit".into()
                    }
                    4 => "Create a branch at the selected commit".into(),
                    5 => "Stash working changes".into(),
                    _ if selected_stash.is_some() => "Apply and remove the selected stash".into(),
                    _ => "Apply and remove the latest stash on this branch".into(),
                };
                let disabled_tip = if i == 6 && !enabled && !self.repo.stashes.is_empty() {
                    "Pop · Select a stash first. None were saved on this branch."
                } else {
                    caption
                };
                if b.on_hover_text(tip)
                    .on_disabled_hover_text(disabled_tip)
                    .clicked()
                {
                    match i {
                        0 => self.undo_redo(false),
                        1 => self.undo_redo(true),
                        2 => self.transfer(Action::Pull),
                        3 => self.transfer(Action::Push),
                        4 => self.form(Action::Branch, None),
                        5 => self.stash_working_changes(),
                        _ => {
                            if let Some(index) = pop_target {
                                let selector = self.repo.stashes[index].selector.clone();
                                self.form(Action::Pop, Some(&selector));
                            }
                        }
                    }
                }
                if i == 2 {
                    let (rect, button) = frame(ui, vec2(14., 46.), Sense::click());
                    if button.hovered() {
                        ui.painter()
                            .rect_filled(rect.shrink2(vec2(0., 3.)), 3., CONTROL_HOVER);
                    }
                    glyph(ui.painter(), rect.center(), "chev", 13., MUTED);
                    menu::anchored(&button, |ui| {
                        if menu::item(ui, "Fetch remote refs") {
                            self.transfer(Action::Fetch);
                        }
                        menu::separator(ui);
                        for (mode, label) in
                            ["Pull with merge", "Pull with rebase", "Fast-forward only"]
                                .into_iter()
                                .enumerate()
                        {
                            if menu::item(ui, label) {
                                self.transfer_mode(Action::Pull, None, mode);
                            }
                        }
                    });
                }
            }
        });
    }
    pub fn start_search(&mut self) {
        self.search.get_or_insert_with(String::new);
        self.view = View::Graph;
        self.focus_search = true;
    }
}
