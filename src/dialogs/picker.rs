use crate::{
    paint::{hint, scroll},
    shortcuts::take,
};
use eframe::egui::{vec2, Key, Modifiers, Rect, Response, TextEdit, Ui};

#[derive(Default)]
pub struct Picker {
    pub query: String,
    index: usize,
    started: bool,
}

impl Picker {
    pub(super) fn show<T>(
        &mut self,
        ui: &mut Ui,
        placeholder: &str,
        items: &[T],
        row_height: f32,
        matches: impl Fn(&T, &str) -> bool,
        mut row: impl FnMut(&mut Ui, &T, bool) -> Response,
    ) -> Option<usize> {
        let id = ui.make_persistent_id(placeholder);
        let focused = !self.started || ui.memory(|m| m.has_focus(id));
        let key = |k| focused && take(ui.ctx(), Modifiers::NONE, k);
        let (up, down, enter) = (key(Key::ArrowUp), key(Key::ArrowDown), key(Key::Enter));
        let input = ui.add_sized(
            [ui.available_width(), 29.],
            TextEdit::singleline(&mut self.query)
                .id(id)
                .hint_text(hint(placeholder)),
        );
        if !self.started {
            self.started = true;
            input.request_focus();
        }
        if input.changed() {
            self.index = 0;
        }
        let query = self.query.trim().to_lowercase();
        let choices: Vec<_> = items
            .iter()
            .enumerate()
            .filter(|(_, item)| query.is_empty() || matches(item, &query))
            .collect();
        self.index = (self.index + usize::from(down))
            .saturating_sub(usize::from(up))
            .min(choices.len().saturating_sub(1));
        let mut choice = if enter {
            choices.get(self.index).map(|(i, _)| *i)
        } else {
            None
        };
        let pitch = row_height + ui.spacing().item_spacing.y;
        scroll::vertical(ui, placeholder)
            .max_height(355.)
            .show_rows(ui, row_height, choices.len(), |ui, range| {
                if up || down || input.changed() {
                    let at = ui.next_widget_position()
                        + vec2(0., (self.index as f32 - range.start as f32) * pitch);
                    ui.scroll_to_rect(Rect::from_min_size(at, vec2(1., row_height)), None);
                }
                for i in range {
                    let (item_index, item) = choices[i];
                    if row(ui, item, i == self.index).clicked() {
                        choice = Some(item_index);
                    }
                }
            });
        choice
    }
}
