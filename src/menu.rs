use crate::paint::{font, glyph, scroll};
use eframe::egui::{
    self, menu::BarState, pos2, vec2, Color32, Context, Margin, Response, RichText, Stroke, Ui,
};

pub const INK: Color32 = Color32::from_rgb(225, 226, 227);
pub const PADDING: egui::Vec2 = vec2(10.5, 0.);
pub const MIN_WIDTH: f32 = 259.;

// egui builds menu frames and submenus in fresh foreground areas using the context style.
pub fn with_style<R>(ctx: &Context, show: impl FnOnce() -> R) -> R {
    let previous = ctx.style();
    ctx.style_mut(|s| {
        s.animation_time = 0.;
        s.spacing.menu_margin = Margin::symmetric(5, 4);
        s.spacing.interact_size.y = 24.;
        s.spacing.item_spacing = vec2(0., 0.);
        s.visuals.menu_corner_radius = 12.into();
        s.visuals.window_stroke = Stroke::new(0.7_f32, Color32::from_rgb(82, 85, 93));
        s.visuals.popup_shadow = egui::epaint::Shadow {
            offset: [0, 5],
            blur: 18,
            spread: 1,
            color: Color32::from_black_alpha(90),
        };
        s.visuals.widgets.inactive.fg_stroke.color = INK;
        for state in [
            &mut s.visuals.widgets.hovered,
            &mut s.visuals.widgets.active,
            &mut s.visuals.widgets.open,
        ] {
            state.weak_bg_fill = Color32::from_rgb(53, 89, 155);
            state.fg_stroke.color = Color32::WHITE;
            state.corner_radius = 5.into();
            state.expansion = 0.;
        }
        s.text_styles.insert(egui::TextStyle::Button, font(14.));
    });
    let result = show();
    ctx.set_style(previous);
    result
}

pub fn contents(ui: &mut Ui, width: f32, items: impl FnOnce(&mut Ui)) {
    let screen = ui.ctx().screen_rect();
    ui.set_width(width.min(screen.width() - 16.));
    ui.set_max_height(screen.height() - 14.);
    ui.spacing_mut().button_padding = PADDING;
    scroll::vertical(ui, "menu-items")
        .auto_shrink([false, true])
        .show(ui, items);
}

pub fn context(trigger: &Response, items: impl FnOnce(&mut Ui)) {
    if trigger.secondary_clicked() || trigger.context_menu_opened() {
        with_style(&trigger.ctx, || {
            trigger.context_menu(|ui| contents(ui, MIN_WIDTH, items));
        });
    }
}

pub fn anchored(trigger: &Response, items: impl FnOnce(&mut Ui)) {
    let id = trigger.id.with("action-menu");
    let mut state = BarState::load(&trigger.ctx, id);
    if trigger.clicked() || state.is_some() {
        with_style(&trigger.ctx, || {
            state.bar_menu(trigger, |ui| contents(ui, MIN_WIDTH, items));
        });
        state.store(&trigger.ctx, id);
    }
}

pub fn label(text: impl Into<String>) -> RichText {
    RichText::new(text).extra_letter_spacing(0.25)
}

pub fn item(ui: &mut Ui, text: impl Into<String>) -> bool {
    let clicked = ui.button(label(text)).clicked();
    if clicked {
        ui.close_menu();
    }
    clicked
}

pub fn checkbox(ui: &mut Ui, checked: &mut bool, text: &str) -> bool {
    let mut row = ui.button(label(text));
    if row.clicked() {
        *checked = !*checked;
        row.mark_changed();
    }
    if *checked {
        let size = ui.spacing().icon_width;
        let center = row.rect.right_center() - vec2(ui.spacing().button_padding.x + size / 2., 0.);
        glyph(ui.painter(), center, "check", size, INK);
    }
    row.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *checked, text)
    });
    row.changed()
}

pub fn separator(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 11.), egui::Sense::hover());
    let y = rect.center().y;
    ui.painter().line_segment(
        [
            pos2(rect.left() + PADDING.x, y),
            pos2(rect.right() - 10., y),
        ],
        Stroke::new(1.0_f32, Color32::from_rgb(87, 90, 97)),
    );
}

pub fn submenu(ui: &mut Ui, title: impl Into<String>, items: impl FnOnce(&mut Ui)) {
    let row = ui
        .scope(|ui| {
            ui.visuals_mut().override_text_color = Some(Color32::TRANSPARENT);
            ui.menu_button(label(title).color(INK), |ui| {
                ui.spacing_mut().button_padding = PADDING;
                ui.visuals_mut().override_text_color = Some(INK);
                items(ui);
            })
            .response
            .on_hover_cursor(crate::paint::ACTION_CURSOR)
        })
        .inner;
    let arrow = row.rect.right_center() - vec2(16.5, 0.);
    glyph(ui.painter(), arrow, "right", 14., INK);
}
