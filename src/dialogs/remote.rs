use super::{form_options, modal};
use crate::{operations::RemoteForm, paint::*};
use eframe::egui::{self, vec2, Align, Key, RichText, TextEdit, Ui};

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
