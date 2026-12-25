mod lucide;
pub(crate) mod scroll;
pub(crate) use lucide::glyph_char;
pub use lucide::{icon_font, rotating_glyph};
pub(crate) use scroll::ComboBoxExt;

use eframe::egui::{
    self, pos2, vec2, Align2, Color32 as C, FontId, Painter, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};
use std::sync::Arc;
// Window surfaces sampled from the reference after converting Display P3 to sRGB.
pub const CANVAS: C = C::from_rgb(28, 30, 36);
pub const PANEL: C = C::from_rgb(39, 42, 50);
pub const TAB_BAR: C = C::from_rgb(43, 45, 53);
pub const TOOLBAR: C = C::from_rgb(51, 55, 63);
pub const INPUT: C = C::from_rgb(31, 34, 39);
pub const ACTIVE_REF: C = C::from_rgb(57, 85, 63);
pub const HOVER: C = C::from_rgb(44, 49, 58);
pub const ROW_HOVER: C = C::from_rgb(45, 51, 69);
pub const CONTROL_HOVER: C = C::from_rgb(50, 56, 66);
pub const LINE: C = C::from_rgb(57, 59, 66);
pub const BUTTON: C = C::from_rgb(64, 71, 84);
pub const TEXT: C = C::from_rgb(201, 205, 214);
pub const BRIGHT: C = C::from_rgb(237, 239, 243);
pub const MUTED: C = C::from_rgb(171, 178, 191);
pub const DIM: C = C::from_rgb(142, 149, 163);
pub const ACCENT: C = C::from_rgb(97, 175, 239);
pub const FOCUS_BLUE: C = C::from_rgb(82, 139, 255);
pub const GREEN: C = C::from_rgb(152, 195, 121);
pub const AMBER: C = C::from_rgb(229, 192, 123);
pub const ORANGE: C = C::from_rgb(209, 154, 102);
pub const RED: C = C::from_rgb(224, 108, 117);
pub const WARNING: C = C::from_rgb(219, 165, 82);
pub const MERGE_BANNER: C = C::from_rgb(138, 107, 64);
pub const PURPLE: C = C::from_rgb(198, 120, 221);
pub const CYAN: C = C::from_rgb(86, 182, 194);
pub const PALETTE: [C; 10] = [
    CYAN,
    ACCENT,
    PURPLE,
    GREEN,
    AMBER,
    RED,
    ORANGE,
    FOCUS_BLUE,
    C::from_rgb(190, 80, 70),
    TEXT,
];
pub const ACTION_CURSOR: egui::CursorIcon = egui::CursorIcon::PointingHand;
pub fn mix(a: C, b: C, k: f32) -> C {
    let l = |x: u8, y: u8| (x as f32 * (1. - k) + y as f32 * k).round() as u8;
    C::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}
pub fn highlighted_ref_fill(color: C) -> C {
    mix(CANVAS, color, 0.55)
}
pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}
const SEMIBOLD: &str = "Open Sans SemiBold";
const BOLD: &str = "Open Sans Bold";
pub const MONO_BOLD: &str = "Monospace Bold";
pub fn section_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name(SEMIBOLD.into()))
}
pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name(BOLD.into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}
pub fn hint(label: &str) -> egui::RichText {
    egui::RichText::new(label).color(DIM)
}
pub fn text(p: &Painter, at: Pos2, align: Align2, s: &str, size: f32, c: C) {
    p.text(at, align, s, font(size), c);
}
pub fn code(p: &Painter, at: Pos2, align: Align2, s: &str, size: f32, c: C) {
    p.text(at, align, s, mono(size), c);
}
pub fn tracking_counts(p: &Painter, directions: [(usize, char); 2]) -> Option<Arc<egui::Galley>> {
    let mut label = egui::text::LayoutJob::default();
    let number = egui::TextFormat::simple(font(11.), C::PLACEHOLDER);
    let symbol = egui::TextFormat::simple(icon_font(11.), C::PLACEHOLDER);
    for (count, arrow) in directions.into_iter().filter(|(count, _)| *count > 0) {
        let gap = if label.is_empty() { "" } else { "  " };
        let cap = if count > 99 { "+" } else { "" };
        label.append(&format!("{gap}{}{cap} ", count.min(99)), 0., number.clone());
        label.append(&arrow.to_string(), 0., symbol.clone());
    }
    (!label.is_empty()).then(|| p.layout_job(label))
}
pub fn tracking_badge_size(counts: &egui::Galley) -> Vec2 {
    vec2(counts.size().x + 8., 16.)
}
pub fn paint_tracking_badge(
    p: &Painter,
    right_center: Pos2,
    counts: Arc<egui::Galley>,
    ink: C,
    fill: C,
) -> Rect {
    let badge = Align2::RIGHT_CENTER.anchor_size(right_center, tracking_badge_size(&counts));
    p.rect_filled(badge, 6., fill);
    p.galley(badge.center() - counts.size() / 2., counts, ink);
    badge
}
pub fn slab(fill: C) -> egui::Frame {
    egui::Frame::NONE.fill(fill)
}
// egui paints the resize edge with its parent UI's widget foreground.
pub fn style_panel_edge(style: &mut egui::Style) {
    style.visuals.widgets.hovered.fg_stroke.color = BUTTON;
    style.visuals.widgets.active.fg_stroke.color = mix(BUTTON, DIM, 0.35);
}
pub fn line(p: &Painter, a: Pos2, b: Pos2, c: C) {
    p.line_segment([a, b], Stroke::new(1.0_f32, c));
}
pub fn selection_line(p: &Painter, rect: Rect) {
    let inset = rect.shrink2(vec2(4., 2.));
    p.hline(inset.x_range(), inset.bottom(), (1.5, ACCENT));
}
pub fn frame(ui: &mut Ui, size: Vec2, sense: Sense) -> (Rect, Response) {
    let (rect, response) = ui.allocate_exact_size(size, sense);
    if sense.senses_click() && response.hovered() && !response.dragged() {
        ui.ctx().set_cursor_icon(ACTION_CURSOR);
    }
    (rect, response)
}
pub fn button_at(ui: &Ui, rect: Rect, id: egui::Id) -> Response {
    ui.interact(rect, id, Sense::click())
        .on_hover_cursor(ACTION_CURSOR)
}
pub fn checkbox(checked: &mut bool, text: impl Into<egui::WidgetText>) -> impl egui::Widget + '_ {
    let text = text.into();
    move |ui: &mut Ui| {
        let spacing = ui.spacing();
        let inset = spacing.icon_width + spacing.icon_spacing;
        let label = text.into_galley(
            ui,
            None,
            ui.available_width() - inset,
            egui::TextStyle::Button,
        );
        let size = vec2(
            inset + label.size().x,
            spacing.icon_width.max(label.size().y),
        )
        .max(spacing.interact_size);
        let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
        if response.clicked() {
            *checked = !*checked;
            response.mark_changed();
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::Checkbox,
                ui.is_enabled(),
                *checked,
                label.text(),
            )
        });
        if ui.is_rect_visible(rect) {
            let visuals = ui.style().interact(&response);
            let (_, mark) = ui.spacing().icon_rectangles(rect);
            ui.painter().rect(
                mark.expand(visuals.expansion),
                visuals.corner_radius,
                visuals.bg_fill,
                visuals.bg_stroke,
                StrokeKind::Inside,
            );
            if *checked {
                glyph(
                    ui.painter(),
                    mark.center(),
                    "check",
                    mark.width(),
                    visuals.fg_stroke.color,
                );
            }
            ui.painter().galley(
                pos2(rect.left() + inset, rect.center().y - label.size().y / 2.),
                label,
                visuals.text_color(),
            );
        }
        response.on_hover_cursor(ACTION_CURSOR)
    }
}

pub fn combo_box(id: impl std::hash::Hash) -> egui::ComboBox {
    egui::ComboBox::from_id_salt(id).icon(|ui, rect, visuals, _, placement| {
        let name = match placement {
            egui::AboveOrBelow::Above => "chevron-up",
            egui::AboveOrBelow::Below => "chev",
        };
        glyph(
            ui.painter(),
            rect.center(),
            name,
            rect.width(),
            visuals.fg_stroke.color,
        );
    })
}
#[derive(Clone, Copy)]
pub enum ButtonRole {
    Positive,
    Negative,
    Neutral,
    Toggle(bool),
}
pub use ButtonRole::{Negative, Neutral, Positive, Toggle};

impl ButtonRole {
    pub fn button(self, label: impl Into<egui::RichText>) -> ActionButton {
        ActionButton {
            role: self,
            label: label.into(),
            icon: None,
            min_size: Vec2::ZERO,
            wrap: None,
        }
    }

    pub fn color(self) -> C {
        match self {
            Positive => C::from_rgb(43, 125, 73),
            Negative => C::from_rgb(181, 63, 66),
            Neutral => C::from_rgb(99, 106, 117),
            Toggle(false) => BUTTON,
            Toggle(true) => C::from_rgb(62, 92, 146),
        }
    }

    pub fn paint(self, ui: &Ui, response: &Response) -> Painter {
        let opacity = if !response.enabled() {
            0.28
        } else if response.hovered() || response.has_focus() || response.is_pointer_button_down_on()
        {
            1.0
        } else {
            0.75
        };
        let painter = ui.painter_at(response.rect);
        // Only the fill has its own disabled opacity. Keep egui's tint on the content.
        let mut background = painter.clone();
        if !response.enabled() && background.is_visible() {
            background.set_fade_to_color(None);
        }
        // Keep the original role colors for notification badges.
        let fill = match self {
            Positive | Negative => mix(self.color(), Neutral.color(), 0.30),
            _ => self.color(),
        };
        background.rect_filled(response.rect, 2., fill.gamma_multiply(opacity));
        if matches!(self, Toggle(true)) {
            selection_line(&painter, response.rect);
        }
        if matches!(self, Toggle(_)) && response.has_focus() {
            painter.rect_stroke(response.rect, 2., (1., ACCENT), StrokeKind::Inside);
        }
        painter
    }

    pub fn widget_info(self, response: &Response, label: &str) {
        response.widget_info(|| match self {
            Toggle(selected) => egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                response.enabled(),
                selected,
                label,
            ),
            _ => egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label),
        });
    }

    pub fn icon_at(self, ui: &Ui, response: &Response, name: &str, size: f32) {
        glyph(
            &self.paint(ui, response),
            response.rect.center(),
            name,
            size,
            C::WHITE,
        );
    }
}

pub struct ActionButton {
    role: ButtonRole,
    label: egui::RichText,
    icon: Option<(&'static str, f32)>,
    min_size: Vec2,
    wrap: Option<egui::TextWrapMode>,
}

impl ActionButton {
    pub fn icon(mut self, name: &'static str, size: f32) -> Self {
        self.icon = Some((name, size));
        self
    }

    pub fn min_size(mut self, size: Vec2) -> Self {
        self.min_size = size;
        self
    }

    pub fn wrap_mode(mut self, mode: egui::TextWrapMode) -> Self {
        self.wrap = Some(mode);
        self
    }
}

impl egui::Widget for ActionButton {
    fn ui(self, ui: &mut Ui) -> Response {
        let padding = ui.spacing().button_padding;
        let icon_width = self
            .icon
            .map_or(0., |(_, size)| size + ui.spacing().icon_spacing);
        let label = self.label.color(C::WHITE);
        let label = egui::WidgetText::from(label).into_galley(
            ui,
            self.wrap,
            (ui.available_width() - 2. * padding.x - icon_width).max(0.),
            egui::TextStyle::Button,
        );
        let width = icon_width + label.size().x;
        let height = label.size().y.max(self.icon.map_or(0., |(_, size)| size));
        let size = (vec2(width, height) + 2. * padding)
            .max(self.min_size)
            .max(vec2(0., ui.spacing().interact_size.y));
        let (rect, response) = ui.allocate_at_least(size, Sense::click());
        self.role.widget_info(&response, label.text());
        if ui.is_rect_visible(rect) {
            let painter = self.role.paint(ui, &response);
            let left = rect.center().x - width / 2.;
            if let Some((name, size)) = self.icon {
                glyph(
                    &painter,
                    pos2(left + size / 2., rect.center().y),
                    name,
                    size,
                    C::WHITE,
                );
            }
            painter.galley(
                pos2(left + icon_width, rect.center().y - label.size().y / 2.),
                label,
                C::WHITE,
            );
        }
        response.on_hover_cursor(ACTION_CURSOR)
    }
}
pub fn disclosure(p: &Painter, center: Pos2, closed: bool) {
    glyph(p, center, if closed { "right" } else { "chev" }, 14., TEXT);
}
pub fn link_button(ui: &mut Ui, label: &str) -> Response {
    ui.add(egui::Button::new(egui::RichText::new(label).color(ACCENT).size(12.)).frame(false))
}
pub fn glyph(p: &Painter, center: Pos2, name: &str, size: f32, ink: C) {
    if name == "branch" {
        let point = |x: f32, y: f32| center + vec2((x - 10.) * size / 20., (y - 10.) * size / 20.);
        let stroke = Stroke::new((size / 13.).clamp(1., 1.9), ink);
        for (x, y) in [(5., 4.), (5., 16.), (15., 5.)] {
            p.circle_stroke(point(x, y), size / 10., stroke);
        }
        p.add(egui::Shape::line(
            vec![point(5., 6.), point(5., 14.)],
            stroke,
        ));
        p.add(egui::Shape::line(
            vec![
                point(15., 7.),
                point(15., 9.),
                point(13., 11.),
                point(9., 12.),
                point(5., 12.),
            ],
            stroke,
        ));
    } else if name == "table" {
        let rect = Rect::from_center_size(center, vec2(size, size * 0.8));
        let stroke = Stroke::new(size / 11., ink);
        p.rect_stroke(rect, 1.5, stroke, StrokeKind::Inside);
        let header = rect.top() + rect.height() / 3.;
        p.hline(rect.x_range(), header, stroke);
        for column in [1., 2.] {
            p.vline(
                rect.left() + size * column / 3.,
                header..=rect.bottom(),
                stroke,
            );
        }
    } else if matches!(name, "expand-all" | "collapse-all") {
        let (top, bottom) = if name == "expand-all" {
            ("chevron-up", "chev")
        } else {
            ("chev", "chevron-up")
        };
        let offset = vec2(0., size * 0.23);
        glyph(p, center - offset, top, size * 0.84, ink);
        glyph(p, center + offset, bottom, size * 0.84, ink);
    } else {
        p.text(
            center,
            Align2::CENTER_CENTER,
            glyph_char(name),
            icon_font(size),
            ink,
        );
    }
}
pub fn icon(ui: &mut Ui, k: &str, tip: &str) -> Response {
    let (r, res) = frame(ui, vec2(26., 24.), Sense::click());
    let highlighted = res.hovered() || res.has_focus();
    if highlighted {
        ui.painter().rect_filled(r, 4., HOVER);
    }
    glyph(
        ui.painter(),
        r.center(),
        k,
        16.,
        if highlighted { TEXT } else { MUTED },
    );
    res.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), tip));
    res.on_hover_text(tip)
}
pub fn divider(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.), Sense::hover());
    ui.painter().rect_filled(r, 0., LINE);
}
pub fn toolbar_button(
    ui: &mut Ui,
    k: &str,
    caption: &str,
    width: f32,
    active: bool,
    spin: Option<f32>,
) -> Response {
    let (r, res) = frame(ui, vec2(width, 46.), Sense::click());
    if active {
        ui.painter().rect_filled(r, 0., TAB_BAR);
    } else if res.hovered() {
        ui.painter()
            .rect_filled(r.shrink2(vec2(1., 3.)), 4., CONTROL_HOVER);
    }
    let highlighted = active || res.hovered();
    let ink = if highlighted { BRIGHT } else { TEXT };
    let center = r.center();
    let size = if width < 48. { 16. } else { 18.5 };
    if let Some(elapsed) = spin {
        crate::activity::loading::notch(ui.painter(), center, size, ink, elapsed);
        res.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::ProgressIndicator, true, caption)
        });
    } else {
        glyph(ui.painter(), center, k, size, ink);
        res.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), caption)
        });
    }
    res
}
pub fn configure(ctx: &egui::Context) {
    use egui::FontFamily::{Monospace, Name, Proportional};

    ctx.set_theme(egui::Theme::Dark);
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(egui::SystemTheme::Dark));
    let mut fonts = egui::FontDefinitions::default();
    if let Some(bytes) = [
        "/System/Library/Fonts/Monaco.ttf",
        "C:/Windows/Fonts/Monaco.ttf",
        "/usr/local/share/fonts/Monaco.ttf",
        "/usr/share/fonts/truetype/monaco/Monaco.ttf",
    ]
    .into_iter()
    .find_map(|path| std::fs::read(path).ok())
    {
        fonts
            .font_data
            .insert("Monaco".into(), egui::FontData::from_owned(bytes).into());
    }
    let fallbacks = fonts.families.clone();
    for (family, base, name, bytes) in [
        (
            Proportional,
            Proportional,
            "Open Sans",
            include_bytes!("../resources/open-sans/OpenSans-Regular.ttf").as_slice(),
        ),
        (
            Name(SEMIBOLD.into()),
            Proportional,
            SEMIBOLD,
            include_bytes!("../resources/open-sans/OpenSans-SemiBold.ttf").as_slice(),
        ),
        (
            Name(BOLD.into()),
            Proportional,
            BOLD,
            include_bytes!("../resources/open-sans/OpenSans-Bold.ttf").as_slice(),
        ),
        (
            Monospace,
            Monospace,
            "Ubuntu Mono",
            include_bytes!("../resources/terminal/UbuntuMono-R.ttf").as_slice(),
        ),
        (
            Name(MONO_BOLD.into()),
            Monospace,
            "Ubuntu Mono Bold",
            include_bytes!("../resources/terminal/UbuntuMono-B.ttf").as_slice(),
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), egui::FontData::from_static(bytes).into());
        let mut faces = vec![name.to_owned()];
        if base == Monospace && fonts.font_data.contains_key("Monaco") {
            faces.insert(0, "Monaco".into());
        }
        faces.extend(fallbacks[&base].iter().cloned());
        if base == Proportional {
            faces.push("Hack".into());
        }
        fonts.families.insert(family, faces);
    }
    lucide::configure(&mut fonts);
    crate::activity::terminal::configure_fonts(&mut fonts);
    ctx.set_fonts(fonts);
    let mut st = (*ctx.style_of(egui::Theme::Dark)).clone();
    let mut v = egui::Visuals::dark();
    v.interact_cursor = Some(ACTION_CURSOR);
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = INPUT;
    v.faint_bg_color = C::from_rgb(44, 49, 60);
    v.code_bg_color = CANVAS;
    v.warn_fg_color = ORANGE;
    v.error_fg_color = RED;
    v.text_cursor.stroke.color = FOCUS_BLUE;
    for (state, fill, border, ink) in [
        (&mut v.widgets.noninteractive, PANEL, LINE, TEXT),
        (&mut v.widgets.inactive, C::from_rgb(48, 51, 61), LINE, TEXT),
        (&mut v.widgets.hovered, BUTTON, DIM, BRIGHT),
        (&mut v.widgets.active, BUTTON, FOCUS_BLUE, BRIGHT),
        (&mut v.widgets.open, BUTTON, FOCUS_BLUE, BRIGHT),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke.color = border;
        state.fg_stroke.color = ink;
    }
    v.selection.bg_fill = C::from_rgb(37, 51, 79);
    v.selection.stroke.color = FOCUS_BLUE;
    v.hyperlink_color = ACCENT;
    v.window_stroke = Stroke::new(1.0_f32, LINE);
    v.window_corner_radius = egui::CornerRadius::same(7);
    st.visuals = v;
    st.spacing.scroll = egui::style::ScrollStyle {
        floating_width: 6.,
        dormant_handle_opacity: 0.2,
        active_handle_opacity: 0.2,
        interact_handle_opacity: 0.2,
        ..egui::style::ScrollStyle::floating()
    };
    st.spacing.item_spacing = vec2(6., 4.);
    st.spacing.button_padding = vec2(8., 4.);
    st.text_styles.insert(egui::TextStyle::Body, font(13.));
    st.text_styles.insert(egui::TextStyle::Button, font(12.));
    st.text_styles.insert(egui::TextStyle::Monospace, mono(12.));
    ctx.set_style(st);
}
