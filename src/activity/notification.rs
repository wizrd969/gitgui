use super::{failure_reason, LogEntry};
use crate::{
    git::{display_ref, is_hook_failure, Repo},
    operations::{Action, Form},
    paint::{
        bold_font, font, glyph, Negative, Neutral, Positive, ACTION_CURSOR, BRIGHT, BUTTON, MUTED,
        PANEL, TEXT,
    },
};
use eframe::egui::{self, pos2, vec2, Align2, Color32, Frame, Label, Margin, Rect, Sense};
use std::time::Duration;

pub enum Operation {
    Named(String),
    Git(Action, String),
}

impl From<&str> for Operation {
    fn from(name: &str) -> Self {
        Self::Named(name.into())
    }
}

impl Operation {
    pub(super) fn revert_conflict(&self, entry: &LogEntry) -> bool {
        matches!(self, Self::Git(Action::Revert, _))
            && entry.error_summary.is_some()
            && entry
                .details
                .text
                .lines()
                .any(|line| line.starts_with("CONFLICT "))
    }

    pub fn label(&self) -> &str {
        match self {
            Self::Named(name) => name,
            Self::Git(action, _) => action.spec().title,
        }
    }

    pub fn for_form(form: &Form, repo: &Repo) -> Self {
        use Action::*;
        let current = repo.current();
        let [a, b, c] = form.values.each_ref().map(|s| s.trim());
        let detail = match form.action {
            Checkout if a.starts_with("refs/tags/") => {
                format!("Checked out the commit referenced by {}", display_ref(a))
            }
            Merge => format!("{} into {current}", display_ref(a)),
            Rebase => format!("{current} onto {}", display_ref(a)),
            Push => {
                let source = if c.is_empty() {
                    current
                } else {
                    display_ref(c)
                };
                if repo.remotes.iter().any(|name| name == a) {
                    format!("{source} to {a}")
                } else {
                    source.into()
                }
            }
            Fetch if repo.remotes.iter().any(|name| name == a) => a.into(),
            DeleteRemoteBranch => format!("{a}/{}", display_ref(b)),
            RenameBranch | RenameRemote => format!("{a} to {b}"),
            Checkout | Branch | Tag | AnnotatedTag | DeleteTag | DeleteBranch | AddRemote
            | DeleteRemote | Pick | Revert | Reset => display_ref(a).into(),
            _ => String::new(),
        };
        Self::Git(form.action, detail)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Success,
    Error,
    Info,
}

struct Notification {
    id: usize,
    kind: Kind,
    stash_conflict: bool,
    title: String,
    detail: String,
    started: f64,
    expires: f64,
    paused: Option<f64>,
}

#[derive(Default)]
pub struct Notifications {
    items: Vec<Notification>,
}

impl Notifications {
    pub(super) fn push(
        &mut self,
        ctx: &egui::Context,
        operation: Operation,
        entry: &LogEntry,
        stash_conflict: bool,
    ) {
        use Action::*;
        let label = operation.label();
        let (action, context) = match &operation {
            Operation::Named(_) => (None, ""),
            Operation::Git(action, detail) => (Some(*action), detail.as_str()),
        };
        let output = entry.details.text.trim();
        let (kind, title, detail, seconds) = if entry.error_summary.is_some() {
            let name = match action {
                Some(Checkout) => "Checkout",
                Some(Merge) => "Merge",
                Some(Rebase) => "Rebase",
                Some(Revert) => "Revert",
                _ => label,
            };
            let reason = failure_reason(output);
            let applying_stash = matches!(action, Some(ApplyStash | Pop));
            let detail = if stash_conflict || operation.revert_conflict(entry) {
                "There are merge conflicts that need to be resolved".into()
            } else if applying_stash
                && reason.starts_with("error: Your local changes to the following files")
            {
                // Git refused to start the merge. There are no conflict stages to resolve.
                let count = output
                    .lines()
                    .skip_while(|line| *line != reason)
                    .skip(1)
                    .take_while(|line| line.starts_with('\t'))
                    .count();
                match count {
                    0 => "Commit or stash your local changes first.".into(),
                    1 => "1 conflict prevents stash application. Commit or stash your local changes first.".into(),
                    n => format!("{n} conflicts prevent stash application. Commit or stash your local changes first."),
                }
            } else if reason.ends_with(':') {
                output
                    .split_once(reason)
                    .and_then(|(_, rest)| rest.trim_start().lines().next())
                    .map(|line| format!("{reason}\n{line}"))
                    .unwrap_or_else(|| reason.into())
            } else {
                reason.into()
            };
            let title = if applying_stash {
                "Error Applying Stash".into()
            } else {
                format!("{name} Failed")
            };
            (Kind::Error, title, detail, 10.)
        } else if let Some(hook) = output.lines().last().filter(|line| is_hook_failure(line)) {
            (Kind::Info, format!("{label} completed"), hook.into(), 10.)
        } else if action == Some(Merge)
            && output.lines().any(|l| l.starts_with("Already up to date."))
        {
            (Kind::Info, "Already Up-to-Date".into(), context.into(), 5.)
        } else if action == Some(Stash) && output == "No local changes to save" {
            (Kind::Info, output.into(), String::new(), 5.)
        } else {
            let heading = match action {
                Some(Checkout) => "Checkout Successful",
                Some(Push) => "Pushed Successfully",
                Some(Pull | FastForwardBranch) => "Pulled Successfully",
                Some(Merge) if output.lines().any(|l| l.starts_with("Squash commit")) => {
                    "Squash Merged Successfully"
                }
                Some(Merge) => "Merged",
                Some(Rebase) => "Rebase Successful",
                Some(Branch | Tag) => "Created Successfully",
                Some(AnnotatedTag) => "Annotated Successfully",
                Some(RenameBranch | RenameRemote) => "Rename Successful",
                Some(Pick) => "Cherry pick Successful",
                Some(Revert) => "Revert Successful",
                Some(Stash) => "Changes Stashed",
                Some(ApplyPatch) => "Patch Apply Successful",
                Some(Fetch) => "Fetch Complete",
                _ if label == "Commit" => "Commit Successful",
                _ => label,
            };
            let detail = if !context.is_empty() {
                context
            } else if heading == label {
                output.lines().next().unwrap_or("Completed successfully.")
            } else {
                ""
            };
            let seconds = if matches!(action, Some(Checkout | Push | Branch | Tag)) {
                3.
            } else {
                5.
            };
            (Kind::Success, heading.into(), detail.into(), seconds)
        };
        let now = ctx.input(|i| i.time);
        // Reuse egui's remembered areas within the original toaster's 20-card limit.
        let id = (0..20)
            .find(|id| self.items.iter().all(|n| n.id != *id))
            .unwrap_or_else(|| self.items.remove(0).id);
        self.items.push(Notification {
            id,
            kind,
            stash_conflict,
            title,
            detail,
            started: now,
            expires: now + seconds,
            paused: None,
        });
    }

    pub fn show(&mut self, ctx: &egui::Context, restoring_stash: bool) {
        const SLIDE: f64 = 0.5;
        let now = ctx.input(|i| i.time);
        self.items.retain(|n| {
            (!n.stash_conflict || restoring_stash)
                && (n.paused.is_some() || now < n.expires + SLIDE)
        });
        let mut bottom = 32.;
        let width = 352_f32.min(ctx.screen_rect().width() - 32.);
        for item in self.items.iter_mut().rev() {
            let remaining = item.expires - item.paused.unwrap_or(now);
            let progress =
                ((now - item.started).min(remaining + SLIDE) / SLIDE).clamp(0., 1.) as f32;
            let eased = 1. - (1. - progress).powi(3);
            let area = egui::Area::new(egui::Id::new(("git-notification", item.id)))
                .order(egui::Order::Foreground)
                .anchor(Align2::LEFT_BOTTOM, vec2(16., -bottom))
                .constrain(false)
                .fade_in(false)
                .sense(if item.kind == Kind::Error {
                    Sense::hover()
                } else {
                    Sense::click()
                })
                .show(ctx, |ui| {
                    ui.multiply_opacity(eased);
                    item.card(ui, width)
                });
            let card = area.response.rect;
            let scale = 0.3 + 0.7 * eased;
            let slide = if remaining > 0. { 2. } else { 2.5 };
            let shift = vec2(-slide * width * scale * (1. - eased), 0.);
            ctx.set_transform_layer(
                area.response.layer_id,
                egui::emath::TSTransform::new(
                    card.center().to_vec2() * (1. - scale) + shift,
                    scale,
                ),
            );
            bottom += card.height() + 8.;
            let hovered = ctx.rect_contains_pointer(area.response.layer_id, card);
            if area.inner || (item.kind != Kind::Error && area.response.clicked()) {
                item.paused = None;
                item.expires = now;
            } else if hovered && remaining > 0. {
                item.paused.get_or_insert(now);
            } else if let Some(start) = item.paused.take() {
                item.expires += now - start;
            }
            if progress < 1. || now >= item.expires && item.paused.is_none() {
                ctx.request_repaint();
            } else if item.paused.is_none() {
                ctx.request_repaint_after(Duration::from_secs_f64(item.expires - now));
            }
        }
    }
}

impl Notification {
    fn card(&self, ui: &mut egui::Ui, width: f32) -> bool {
        let (role, icon) = match self.kind {
            Kind::Success => (Positive, "check"),
            Kind::Error => (Negative, "x"),
            Kind::Info => (Neutral, "info"),
        };
        let card = Frame::NONE
            .fill(PANEL)
            .stroke((1., BUTTON))
            .corner_radius(4)
            .shadow(egui::epaint::Shadow {
                offset: [0, 3],
                blur: 10,
                spread: 0,
                color: Color32::from_black_alpha(35),
            })
            .inner_margin(Margin::symmetric(12, 9))
            .show(ui, |ui| {
                ui.set_width((width - 26.).max(1.));
                ui.spacing_mut().item_spacing = vec2(8., 5.);
                ui.horizontal(|ui| {
                    ui.set_max_width((ui.available_width() - 24.).max(1.));
                    let (badge, _) = ui.allocate_exact_size(vec2(22., 22.), Sense::hover());
                    ui.painter().rect_filled(badge, 3., role.color());
                    glyph(ui.painter(), badge.center(), icon, 15., Color32::WHITE);
                    ui.add(
                        Label::new(
                            egui::RichText::new(&self.title)
                                .font(bold_font(14.))
                                .color(BRIGHT),
                        )
                        .wrap()
                        .selectable(false),
                    );
                });
                if !self.detail.is_empty() {
                    let mut job = egui::text::LayoutJob::simple(
                        self.detail.clone(),
                        font(13.),
                        TEXT,
                        ui.available_width(),
                    );
                    job.wrap.max_rows = 4;
                    ui.add(Label::new(job).wrap().selectable(false));
                }
            })
            .response
            .rect;
        let close = Rect::from_min_size(pos2(card.right() - 35., card.top() + 5.), vec2(28., 28.));
        let response = ui
            .interact(close, ui.id().with("dismiss"), Sense::click())
            .on_hover_cursor(ACTION_CURSOR);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Dismiss notification")
        });
        glyph(
            ui.painter(),
            close.center(),
            "x",
            15.,
            if response.hovered() {
                Color32::WHITE
            } else {
                MUTED
            },
        );
        response.on_hover_text("Dismiss notification").clicked()
    }
}
