use super::{dialog_button, info, modal};
use crate::{
    edit::{Confirmation, Editor},
    paint::{Negative, Neutral, Positive, CANVAS},
    workspace::Workspace,
};
use eframe::egui::{self, vec2};

impl Workspace {
    pub(super) fn editor_dialog(&mut self, ctx: &egui::Context, editor: &mut Editor) -> bool {
        let quitting = ctx.input(|i| i.viewport().close_requested());
        editor.quit_on_close |= quitting;
        let confirming = editor.confirmation.is_some();
        let mut open = true;
        let mut close = false;
        let mut save = false;
        let mut discard = false;
        if confirming {
            let overwrite = matches!(editor.confirmation, Some(Confirmation::Overwrite(_)));
            let title = if overwrite {
                "Overwrite file?"
            } else {
                "Save changes?"
            };
            modal(ctx, title, 510., &mut open, |ui| {
                ui.label(editor.path.display().to_string());
                if overwrite {
                    info(
                        ui,
                        "This file changed on disk. Saving will replace those changes.",
                    );
                } else {
                    info(ui, "This file has unsaved changes.");
                }
                ui.add_space(8.);
                ui.horizontal(|ui| {
                    save = if overwrite {
                        dialog_button(ui, "Save and overwrite", Negative)
                    } else {
                        dialog_button(ui, "Save", Positive)
                    };
                    if !overwrite {
                        discard = dialog_button(ui, "Don't Save", Negative);
                    }
                    close = dialog_button(ui, "Cancel", Neutral);
                });
            });
            if !open || close {
                editor.confirmation = None;
                editor.quit_on_close = false;
            }
        } else {
            modal(ctx, "File editor", 734., &mut open, |ui| {
                ui.monospace(editor.path.display().to_string());
                let size = vec2(
                    ui.available_width(),
                    (ctx.screen_rect().height() * 0.52).min(510.),
                );
                egui::Frame::NONE.fill(CANVAS).show(ui, |ui| {
                    ui.allocate_ui(size, |ui| {
                        editor.editor.show(ui, &editor.path, &mut editor.text)
                    });
                });
                ui.horizontal(|ui| {
                    save = dialog_button(ui, "Save", Positive)
                        || crate::shortcuts::take(ctx, egui::Modifiers::COMMAND, egui::Key::S);
                    close = dialog_button(ui, "Close", Neutral)
                        || crate::shortcuts::take(ctx, egui::Modifiers::COMMAND, egui::Key::W);
                });
            });
        }
        let done = if save {
            match editor.save_from_editor(&self.repo.root) {
                Ok(true) => {
                    self.report_success("Save file", &editor.path.display().to_string());
                    true
                }
                Ok(false) => false,
                Err(error) => {
                    editor.quit_on_close = false;
                    self.report_error("Save file", error);
                    false
                }
            }
        } else {
            discard || (!confirming && (!open || close || quitting) && editor.request_close())
        };
        if done {
            self.refresh(save);
            if editor.quit_on_close && !quitting {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        } else if quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        !done
    }
}
