use crate::{
    paint::{checkbox, combo_box, ButtonRole, ComboBoxExt, Negative, Neutral, Positive, TEXT},
    workspace::{Dialog, Workspace},
};
use eframe::egui::{self, vec2, Key, RichText, TextEdit, Ui};

pub(crate) type Buttons = &'static [(&'static str, ButtonRole)];
pub(crate) const DELETE: Buttons = &[("Delete", Negative), ("Cancel", Neutral)];
pub(crate) const COMMIT: Buttons = &[("Yes", Positive), ("No", Neutral), ("Cancel", Neutral)];

pub(crate) enum Field {
    None,
    Text(&'static str, String),
    Upstream {
        remotes: Vec<String>,
        remote: String,
        branch: String,
        suggestion: String,
    },
    DontAskAgain(bool),
}

type Answer = Box<dyn FnOnce(&mut Workspace, &'static str, Field)>;

pub struct Prompt {
    message: String,
    buttons: Buttons,
    field: Field,
    focus: bool,
    answer: Answer,
}

impl Workspace {
    pub(crate) fn ask(
        &mut self,
        message: impl Into<String>,
        buttons: Buttons,
        answer: impl FnOnce(&mut Self, &'static str) + 'static,
    ) {
        self.ask_with(message, buttons, Field::None, move |app, label, _| {
            answer(app, label)
        });
    }

    pub(crate) fn ask_with(
        &mut self,
        message: impl Into<String>,
        buttons: Buttons,
        field: Field,
        answer: impl FnOnce(&mut Self, &'static str, Field) + 'static,
    ) {
        self.dialog = Some(Dialog::Prompt(Prompt {
            message: message.into(),
            buttons,
            field,
            focus: true,
            answer: Box::new(answer),
        }));
    }
}

impl Prompt {
    pub(super) fn show(mut self, ctx: &egui::Context, app: &mut Workspace) {
        let title = match self.field {
            Field::Upstream { .. } => "Set Upstream",
            _ => "Confirm action",
        };
        let mut open = true;
        let mut choice = None;
        super::modal(ctx, title, 510., &mut open, |ui| {
            choice = self.contents(ui);
        });
        if open {
            match choice {
                None => app.dialog = Some(Dialog::Prompt(self)),
                Some("Cancel") => {}
                Some(label) => (self.answer)(app, label, self.field),
            }
        }
    }

    fn contents(&mut self, ui: &mut Ui) -> Option<&'static str> {
        if !self.message.is_empty() {
            ui.add(egui::Label::new(RichText::new(&self.message).size(14.).color(TEXT)).wrap());
            ui.add_space(5.);
        }
        let first = !ui.is_sizing_pass() && std::mem::take(&mut self.focus);
        let mut submit_text = false;
        match &mut self.field {
            Field::Text(hint, value) => {
                let input = ui.add(
                    TextEdit::singleline(value)
                        .hint_text(*hint)
                        .desired_width(f32::INFINITY),
                );
                if first {
                    input.request_focus();
                }
                submit_text = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            }
            Field::Upstream {
                remotes,
                remote,
                branch,
                suggestion,
            } => {
                ui.horizontal(|ui| {
                    let picker = combo_box("upstream-remote")
                        .width(ui.available_width() * 0.4)
                        .truncate()
                        .selected_text(remote.as_str())
                        .show_menu(ui, |ui| {
                            for name in remotes {
                                ui.selectable_value(remote, name.clone(), name.as_str());
                            }
                        });
                    if first {
                        picker.response.request_focus();
                    }
                    ui.label("/");
                    let input = ui.add(
                        TextEdit::singleline(branch)
                            .hint_text(suggestion.as_str())
                            .desired_width(f32::INFINITY),
                    );
                    submit_text = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                });
            }
            Field::DontAskAgain(checked) => {
                ui.add(checkbox(checked, "Don't ask again"));
            }
            Field::None => {}
        }

        let ready = match &self.field {
            Field::Text(_, value) => !value.trim().is_empty(),
            Field::Upstream { remote, .. } => !remote.is_empty(),
            _ => true,
        };
        let cancel = self
            .buttons
            .iter()
            .position(|(label, _)| *label == "Cancel")
            .unwrap_or(self.buttons.len() - 1);
        let mut choice = None;
        ui.add_space(6.);
        ui.horizontal_wrapped(|ui| {
            for (i, &(label, role)) in self.buttons.iter().enumerate() {
                let button = role.button(label).min_size(vec2(62., 28.));
                let response = ui.add_enabled(i != 0 || ready, button);
                if first
                    && i == cancel
                    && !matches!(self.field, Field::Text(..) | Field::Upstream { .. })
                {
                    response.request_focus();
                }
                if response.clicked() || i == 0 && ready && submit_text {
                    choice = Some(label);
                }
            }
        });
        choice
    }
}
