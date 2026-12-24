pub(crate) mod loading;
pub(crate) mod notification;
pub(crate) mod terminal;

use crate::{git, operations::Action, paint::*, workspace::Workspace};
use eframe::egui::{
    self, text::LayoutJob, vec2, Align, Align2, Color32, Frame, Label, Layout, Margin, RichText, Ui,
};
use std::{
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const LOGS_TITLE: &str = "Logs";

#[derive(Clone)]
pub struct LogEntry {
    pub header: LayoutJob,
    pub details: LayoutJob,
    pub error_summary: Option<String>,
    author_repo: Option<PathBuf>,
}

impl LogEntry {
    pub fn new(root: &Path, action: &str, text: &str, failed: bool) -> Self {
        let details = terminal::output(text);
        let error_summary = failed.then(|| {
            let reason = failure_reason(&details.text);
            if git::is_hook_failure(reason) {
                return reason.to_owned();
            }
            format!("{action} failed · {reason}")
        });
        let author_repo = (failed
            && ["identity", "who you are", "email address"]
                .iter()
                .any(|s| details.text.contains(s)))
        .then(|| root.to_owned());
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let mut header = LayoutJob::default();
        terminal::append(
            &mut header,
            &format!(
                "[{:02}:{:02}:{:02}Z]  ",
                now / 3600 % 24,
                now / 60 % 60,
                now % 60
            ),
            &terminal::format(DIM),
        );
        let (mark, status, color) = if failed {
            ("✖", " ERROR  ", RED)
        } else {
            ("✓", " OK     ", GREEN)
        };
        let style = terminal::format(color);
        header.append(
            mark,
            0.,
            egui::TextFormat {
                font_id: icon_font(style.font_id.size),
                ..style.clone()
            },
        );
        header.append(status, 0., style);
        if !root.as_os_str().is_empty() {
            terminal::append(
                &mut header,
                &format!("{}  ", git::name(root)),
                &terminal::format(CYAN),
            );
        }
        terminal::append(&mut header, action, &terminal::format(BRIGHT));
        Self {
            header,
            details,
            error_summary,
            author_repo,
        }
    }

    fn plain_text(&self) -> String {
        if self.details.text.is_empty() {
            self.header.text.clone()
        } else {
            format!("{}\n{}", self.header.text, self.details.text)
        }
    }
}

fn failure_reason(text: &str) -> &str {
    let first = text
        .lines()
        .find(|s| !s.trim().is_empty())
        .unwrap_or("Action failed");
    if git::is_hook_failure(first) {
        return first;
    }
    text.lines()
        .find(|s| {
            s.starts_with("fatal: ") || s.starts_with("error: ") || s.starts_with("CONFLICT ")
        })
        .unwrap_or(first)
}

impl Workspace {
    pub fn record_log(&mut self, entry: LogEntry) {
        self.logs.push(entry);
        self.ctx.request_repaint();
    }

    pub fn record_result(
        &mut self,
        operation: impl Into<notification::Operation>,
        entry: LogEntry,
    ) {
        let operation = operation.into();
        let stash_conflict = self.repo.stash_restore.is_some()
            && matches!(
                operation,
                notification::Operation::Git(Action::ApplyStash | Action::Pop, _)
            )
            && entry.error_summary.is_some();
        if entry.error_summary.is_some()
            && !stash_conflict
            && !(self.repo.revert_head.is_some() && operation.revert_conflict(&entry))
        {
            self.error = Some(self.logs.len());
        }
        self.notifications
            .push(&self.ctx, operation, &entry, stash_conflict);
        self.record_log(entry);
    }

    pub fn log_activity(&mut self, title: &str, details: &str) {
        self.record_log(LogEntry::new(&self.repo.root, title, details, false));
    }

    pub fn report_success(&mut self, action: &str, details: &str) {
        self.record_result(
            action,
            LogEntry::new(&self.repo.root, action, details, false),
        );
    }

    pub fn report_error(&mut self, action: &str, details: impl AsRef<str>) {
        self.record_result(
            action,
            LogEntry::new(&self.repo.root, action, details.as_ref(), true),
        );
    }

    pub fn error_banner(&mut self, ui: &mut Ui) {
        let Some(index) = self.error else { return };
        let Some(summary) = &self.logs[index].error_summary else {
            return;
        };
        let red = Color32::from_rgb(147, 57, 58);
        egui::TopBottomPanel::bottom("error-banner")
            .exact_height(27.)
            .show_separator_line(false)
            .frame(Frame::NONE.inner_margin(Margin::symmetric(7, 0)))
            .show_inside(ui, |ui| {
                Frame::NONE
                    .fill(red)
                    .corner_radius(3)
                    .inner_margin(Margin::symmetric(7, 3))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.;
                            for label in ["Dismiss", "View Log"] {
                                let button = Neutral.button(RichText::new(label).size(11.5));
                                if ui.add(button).clicked() {
                                    if label == "Dismiss" {
                                        self.error = None;
                                    } else {
                                        self.logs_open = true;
                                        self.scroll_to_log = Some(index);
                                    }
                                }
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                let (rect, _) = frame(ui, vec2(15., 18.), egui::Sense::hover());
                                glyph(ui.painter(), rect.center(), "terminal", 15., TEXT);
                                ui.add(
                                    Label::new(
                                        RichText::new(summary)
                                            .monospace()
                                            .size(12.)
                                            .color(Color32::WHITE),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(summary);
                            });
                        });
                    });
            });
    }

    pub fn activity_window(&mut self, ctx: &egui::Context) {
        if !self.logs_open {
            return;
        }
        let console = Color32::from_rgb(19, 20, 24);
        let screen = ctx.screen_rect().size();
        let size = screen * vec2(0.955, 0.88);
        let mut close = false;
        let mut set_author = false;
        let id = "activity-logs".into();
        let modal = egui::Modal::new(id)
            .area(
                egui::Modal::default_area(id)
                    .anchor(Align2::CENTER_CENTER, vec2(0., screen.y * 0.02)),
            )
            .frame(Frame::NONE.fill(console))
            .backdrop_color(Color32::from_black_alpha(130))
            .show(ctx, |ui| {
                ui.set_min_size(size);
                ui.set_max_size(size);
                ui.spacing_mut().item_spacing = vec2(0., 0.);
                Frame::NONE
                    .fill(Color32::from_rgb(60, 65, 76))
                    .inner_margin(Margin::symmetric(16, 7))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.set_min_height(30.);
                            ui.label(RichText::new(LOGS_TITLE).size(17.).color(TEXT));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                close = icon(ui, "x", "Close Logs").clicked();
                                if icon(ui, "copy", "Copy log").clicked() {
                                    ctx.copy_text(
                                        self.logs
                                            .iter()
                                            .map(LogEntry::plain_text)
                                            .collect::<Vec<_>>()
                                            .join("\n\n"),
                                    );
                                }
                                if self.logs.iter().any(|entry| {
                                    entry.author_repo.as_ref() == Some(&self.repo.root)
                                }) && ui.add(Neutral.button("Set commit author")).clicked()
                                {
                                    set_author = true;
                                }
                            });
                        });
                    });
                Frame::NONE
                    .inner_margin(Margin::symmetric(8, 8))
                    .show(ui, |ui| {
                        let target = self.scroll_to_log.take();
                        scroll::both(ui, "activity-output")
                            .stick_to_bottom(target.is_none())
                            .animated(false)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                if self.logs.is_empty() {
                                    ui.label(
                                        RichText::new("No activity yet").monospace().color(MUTED),
                                    );
                                }
                                for (index, entry) in self.logs.iter().enumerate() {
                                    if index > 0 {
                                        ui.add_space(8.);
                                    }
                                    let header = terminal::label(ui, &entry.header);
                                    if target == Some(index) {
                                        header.scroll_to_me(Some(Align::Min));
                                    }
                                    if !entry.details.text.is_empty() {
                                        terminal::label(ui, &entry.details);
                                    }
                                }
                            });
                    });
            });
        self.logs_open = !close && !set_author && !modal.should_close();
        if set_author {
            self.form(Action::Identity, None);
        }
    }
}
