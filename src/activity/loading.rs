use crate::paint::{bold_font, glyph, rotating_glyph, BRIGHT};
use eframe::egui::{self, vec2, Color32, Painter, Pos2, Sense};
use std::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Indicator<'a> {
    Toolbar(&'static str),
    FileGroups,
    Overlay(&'a str),
}

pub(crate) fn notch(p: &Painter, center: Pos2, size: f32, ink: Color32, elapsed: f32) {
    rotating_glyph(
        p,
        center,
        "loader-circle",
        size * 1.15,
        ink,
        TAU * elapsed * 0.5,
    );
    p.ctx().request_repaint();
}

pub(crate) fn rings(p: &Painter, center: Pos2, size: f32, elapsed: f32) {
    let ink = Color32::from_rgba_unmultiplied(25, 148, 137, 179);
    let rotation = TAU * (elapsed - 0.25).max(0.).fract();
    rotating_glyph(p, center, "loader-circle-thin", size * 1.25, ink, rotation);
    rotating_glyph(
        p,
        center,
        "loader-circle-thin",
        size * 1.04,
        ink,
        -rotation + TAU * 0.5,
    );
    glyph(p, center, "branch", size * 0.54, ink);
    p.ctx().request_repaint();
}

pub(crate) fn overlay(ctx: &egui::Context, message: &str, elapsed: f32) {
    let opacity = (elapsed / 0.2).clamp(0., 1.);
    let screen = ctx.screen_rect();
    // A running command intercepts the pointer without taking focus from a field that may need a retry.
    let area = egui::Area::new("operation-progress".into())
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .sense(Sense::hover())
        .fade_in(false);
    ctx.move_to_top(area.layer());
    area.show(ctx, |ui| {
        let (rect, response) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
        ui.multiply_opacity(opacity);
        let p = ui.painter();
        p.rect_filled(rect, 0., Color32::from_black_alpha(128));
        let caption = p.layout(
            message.into(),
            bold_font(14.),
            BRIGHT,
            (rect.width() - 24.).max(1.),
        );
        let center = rect.center() - vec2(0., (caption.size().y + 8.) / 2.);
        rings(p, center, 100., elapsed);
        p.galley(center + vec2(-caption.size().x / 2., 58.), caption, BRIGHT);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::ProgressIndicator, true, message)
        });
    });
}
