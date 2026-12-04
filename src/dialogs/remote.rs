use super::{form_options, modal};
use crate::{operations::RemoteForm, paint::*};
use eframe::egui::{self, vec2, Align, Key, RichText, TextEdit, Ui};

impl crate::credentials::Request {
    pub(crate) fn show(&mut self, ctx: &egui::Context) -> Option<bool> {
        let mut open = true;
        let mut submit = false;
        let mut cancel = false;
        let user_id = egui::Id::new("https-username");
        let pass_id = egui::Id::new("https-password");
        modal(ctx, "HTTPS sign-in", 420., &mut open, |ui| {
            ui.label(format!("Sign in to {}", self.origin));
            ui.add_space(6.);
            let first = !ui.is_sizing_pass() && std::mem::take(&mut self.focus);
            let label = ui.label("Username");
            let user = ui
                .add(
                    TextEdit::singleline(&mut self.username)
                        .id(user_id)
                        .desired_width(f32::INFINITY),
                )
                .labelled_by(label.id);
            let label = ui.label("Password or access token");
            let pass = ui
                .add(
                    TextEdit::singleline(&mut self.password)
                        .id(pass_id)
                        .password(true)
                        .desired_width(f32::INFINITY),
                )
                .labelled_by(label.id);
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            if first && self.username.is_empty() {
                user.request_focus();
            } else if first || user.lost_focus() && enter {
                pass.request_focus();
            }
            ui.add_space(6.);
            ui.horizontal(|ui| {
                let ready = self.ready();
                let button = Positive.button("Sign in").min_size(vec2(72., 28.));
                submit =
                    ui.add_enabled(ready, button).clicked() || ready && pass.lost_focus() && enter;
                cancel = super::dialog_button(ui, "Cancel", Neutral);
            });
        });
        if !open || cancel || submit {
            // egui's text undo history can otherwise outlive the password field.
            ctx.data_mut(|data| data.remove::<egui::text_edit::TextEditState>(pass_id));
            Some(open && !cancel && submit)
        } else {
            None
        }
    }
}

fn field(ui: &mut Ui, label: &str, value: &mut String, hint: &str) -> bool {
    let caption = ui.label(RichText::new(label).font(bold_font(14.)));
    let id = egui::Id::new(("add-remote", label));
    let focus_name = label == "Name" && ui.ctx().read_response(id).is_none_or(|r| !r.enabled());
    let entry = ui
        .add_sized(
            [ui.available_width(), 28.],
            TextEdit::singleline(value)
                .id(id)
                .hint_text(hint)
                .min_size(vec2(0., 28.))
                .vertical_align(Align::Center),
        )
        .labelled_by(caption.id);
    if focus_name && entry.enabled() {
        entry.request_focus();
    }
    ui.add_space(6.);
    entry.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

pub(super) fn remote_dialog(
    ctx: &egui::Context,
    form: &mut RemoteForm,
    open: &mut bool,
    busy: bool,
) -> bool {
    let mut submit = false;
    modal(ctx, "Add Remote", 510., open, |ui| {
        if busy {
            ui.disable();
        }
        let [name, branch, source] = &mut form.target.values;
        let mut enter = field(ui, "Name", name, "");
        let hint = if form.push_after { "" } else { "Optional" };
        enter |= field(ui, "Branch name", branch, hint);
        if let Some(local) = source.strip_prefix("refs/heads/") {
            let details = if form.push_after {
                format!("Push from local branch {local}.")
            } else {
                format!("Upstream for local branch {local} (optional).")
            };
            super::info(ui, &details);
            ui.add_space(4.);
        }
        enter |= field(ui, "Push URL", &mut form.push_url, &form.pull_url);
        enter |= field(ui, "Pull URL", &mut form.pull_url, &form.push_url);
        let ready = !name.trim().is_empty()
            && (!form.push_after || !branch.trim().is_empty())
            && !(form.push_url.trim().is_empty() && form.pull_url.trim().is_empty());
        let label = if form.push_after {
            form_options(ui, &mut form.target);
            ui.add_space(6.);
            "Add Remote and Push"
        } else {
            "Add Remote"
        };
        let button = Positive
            .button(label)
            .min_size(vec2(ui.available_width(), 30.));
        submit = ui
            .vertical_centered(|ui| ui.add_enabled(ready, button))
            .inner
            .clicked()
            || (ready && enter);
    });
    submit
}
