use eframe::egui::{self, scroll_area::ScrollBarVisibility, Id, InnerResponse, ScrollArea, Ui};
use std::{hash::Hash, time::Duration};

const HIDE_DELAY_SECS: f64 = 0.35;
const FADE_SECS: f64 = 0.45;

fn area(ui: &mut Ui, salt: impl Hash, area: ScrollArea) -> ScrollArea {
    // ScrollArea stores its final, clamped offset under this persistent ID.
    let id = ui.make_persistent_id(Id::new(&salt));
    let area = area.id_salt(salt);
    let Some(state) = egui::scroll_area::State::load(ui.ctx(), id) else {
        return area.scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
    };
    let offset = state.offset;
    let now = ui.input(|i| i.time);
    let holding_bar = (0..2_usize).any(|axis| {
        ui.ctx()
            .read_response(id.with(axis))
            .is_some_and(|r| r.is_pointer_button_down_on())
    });
    let until = ui.data_mut(|data| {
        let (previous, until) =
            data.get_temp_mut_or_insert_with(id, || (offset, f64::NEG_INFINITY));
        if *previous != offset || holding_bar {
            *previous = offset;
            *until = now + HIDE_DELAY_SECS;
        }
        *until
    });
    let remaining = ((until + FADE_SECS - now) / FADE_SECS).clamp(0., 1.) as f32;
    let opacity = egui::emath::easing::quadratic_in_out(remaining);
    if until > now {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(until - now));
    } else if opacity > 0. {
        ui.ctx().request_repaint();
    }

    // Use the theme's opacity so adjacent and nested areas fade independently.
    let base = ui.ctx().style().spacing.scroll;
    let scroll = &mut ui.spacing_mut().scroll;
    scroll.dormant_handle_opacity = base.dormant_handle_opacity * opacity;
    scroll.active_handle_opacity = base.active_handle_opacity * opacity;
    scroll.interact_handle_opacity = base.interact_handle_opacity * opacity;
    scroll.dormant_background_opacity = base.dormant_background_opacity * opacity;
    scroll.active_background_opacity = base.active_background_opacity * opacity;
    scroll.interact_background_opacity = base.interact_background_opacity * opacity;

    let visibility = if opacity > 0. {
        ScrollBarVisibility::VisibleWhenNeeded
    } else {
        ScrollBarVisibility::AlwaysHidden
    };
    area.scroll_bar_visibility(visibility)
}

pub fn vertical(ui: &mut Ui, salt: impl Hash) -> ScrollArea {
    area(ui, salt, ScrollArea::vertical())
}

pub fn horizontal(ui: &mut Ui, salt: impl Hash) -> ScrollArea {
    area(ui, salt, ScrollArea::horizontal())
}

pub fn both(ui: &mut Ui, salt: impl Hash) -> ScrollArea {
    area(ui, salt, ScrollArea::both())
}

pub trait ComboBoxExt {
    fn show_menu<R>(
        self,
        ui: &mut Ui,
        items: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<Option<R>>;
}

impl ComboBoxExt for egui::ComboBox {
    fn show_menu<R>(
        self,
        ui: &mut Ui,
        items: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<Option<R>> {
        let height = ui.spacing().combo_height;
        self.height(f32::INFINITY).show_ui(ui, |ui| {
            vertical(ui, "choices")
                .max_height(height)
                .show(ui, items)
                .inner
        })
    }
}

#[test]
fn bars_follow_movement_and_stay_hidden_at_rest_or_without_overflow() {
    use egui::{pos2, vec2, CentralPanel, Event, Pos2, RawInput, Rect, Shape, Vec2};

    for axis in 0..2 {
        let ctx = egui::Context::default();
        super::configure(&ctx);
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut start = Vec2::ZERO;
        start[axis] = 5.;
        let mut initial_offset = Some(start);
        let mut draw = |time: f64, wheel: f32, length: f32| {
            let mut delta = Vec2::ZERO;
            delta[axis] = wheel;
            let mut events = vec![Event::PointerMoved(pos2(40., 40.))];
            if wheel != 0. {
                events.push(Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta,
                    modifiers: Default::default(),
                });
            }
            let mut offset = 0.;
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(200., 160.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let mut area = if axis == 0 {
                            horizontal(ui, "test")
                        } else {
                            vertical(ui, "test")
                        };
                        if let Some(offset) = initial_offset.take() {
                            area = area.scroll_offset(offset);
                        }
                        let mut size = Vec2::splat(30.);
                        size[axis] = length;
                        offset = area
                            .auto_shrink([false, false])
                            .show(ui, |ui| ui.set_min_size(size))
                            .state
                            .offset[axis];
                    });
                },
            );
            let mut bars = output.shapes.iter().filter_map(|s| match &s.shape {
                Shape::Rect(r) if r.rect.size()[1 - axis] <= 10. && r.rect.size()[axis] > 12. => {
                    Some(r.fill.a())
                }
                _ => None,
            });
            let track = bars.next().unwrap_or(0);
            let handle = bars.next().unwrap_or(0);
            (offset, [track, handle])
        };
        assert_eq!(draw(0., 0., 500.), (5., [0, 0]));
        assert_eq!(draw(0.1, 0., 500.), (5., [0, 0]));
        assert_eq!(draw(0.2, 5., 500.).0, 0.);
        let (offset, full) = draw(0.22, 0., 500.);
        assert_eq!(offset, 0.);
        assert_eq!(draw(0.50, 0., 500.).1, full);
        let early = draw(0.68, 0., 500.).1;
        let late = draw(0.86, 0., 500.).1;
        for i in 0..2 {
            assert!(full[i] > early[i] && early[i] > late[i] && late[i] > 0);
        }
        assert_eq!(draw(0.88, -5., 500.).0, 5.);
        assert_eq!(draw(0.90, 0., 500.), (5., full));
        assert_eq!(draw(1.75, 0., 500.), (5., [0, 0]));
        assert_eq!(draw(1.80, 5., 500.).0, 0.);
        assert_eq!(draw(1.82, 0., 500.), (0., full));
        assert_eq!(draw(2.70, 5., 500.), (0., [0, 0]));
        assert_eq!(draw(2.72, -5., 500.).0, 5.);
        assert_eq!(draw(2.74, 0., 500.), (5., full));
        assert_eq!(draw(2.80, 0., 50.).0, 0.);
        assert_eq!(draw(2.82, -5., 50.), (0., [0, 0]));
    }
}
