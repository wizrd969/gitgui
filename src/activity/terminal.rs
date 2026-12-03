mod emoji;

use crate::paint::{mix, mono, ACCENT, AMBER, CYAN, DIM, GREEN, MONO_BOLD, PURPLE, RED};
use eframe::egui::{
    self, text::LayoutJob, Color32, FontData, FontDefinitions, FontFamily, FontId, Label, Response,
    Stroke, TextFormat, Ui,
};

const SYMBOLS: &str = "Terminal Symbols";
const ICON: &str = "Terminal Emoji";
const JOIN: &str = "Terminal Emoji Continuation";
const TYPE_SIZE: f32 = 13.;
const ROW_HEIGHT: f32 = 16.;
const INK: Color32 = Color32::from_rgb(217, 222, 232);
const TERMINAL_FACES: &[u8] = include_bytes!("../../resources/terminal/terminal.ttc");

pub(crate) fn configure_fonts(fonts: &mut FontDefinitions) {
    for (name, index) in [(ICON, 0), (JOIN, 1), (SYMBOLS, 2)] {
        let mut data = FontData::from_static(TERMINAL_FACES);
        data.index = index;
        fonts.font_data.insert(name.into(), data.into());
        fonts
            .families
            .insert(FontFamily::Name(name.into()), vec![name.into()]);
    }
}

fn font(name: &'static str) -> FontId {
    FontId::new(TYPE_SIZE, FontFamily::Name(name.into()))
}

pub(super) fn format(color: Color32) -> TextFormat {
    TextFormat {
        font_id: mono(TYPE_SIZE),
        line_height: Some(ROW_HEIGHT),
        color,
        ..Default::default()
    }
}

fn palette(index: u8) -> Color32 {
    const BASIC: [Color32; 8] = [Color32::BLACK, RED, GREEN, AMBER, ACCENT, PURPLE, CYAN, INK];
    match index {
        0..=7 => BASIC[index as usize],
        8 => DIM,
        9..=15 => mix(BASIC[(index - 8) as usize], Color32::WHITE, 0.3),
        16..=231 => {
            let n = index - 16;
            let level = [0, 95, 135, 175, 215, 255];
            Color32::from_rgb(
                level[(n / 36) as usize],
                level[(n / 6 % 6) as usize],
                level[(n % 6) as usize],
            )
        }
        _ => Color32::from_gray(8 + (index - 232) * 10),
    }
}

fn apply_style(format: &mut TextFormat, params: &str) {
    let mut codes = params.split(';').map(|s| {
        if s.is_empty() {
            Some(0)
        } else {
            s.parse::<u8>().ok()
        }
    });
    while let Some(code) = codes.next() {
        let Some(code) = code else { continue };
        match code {
            0 => *format = self::format(INK),
            1 => format.font_id = font(MONO_BOLD),
            2 if format.color == INK => format.color = DIM,
            22 => {
                format.font_id = mono(TYPE_SIZE);
                if format.color == DIM {
                    format.color = INK;
                }
            }
            3 | 23 => format.italics = code == 3,
            4 => format.underline = Stroke::new(1.0_f32, format.color),
            24 => format.underline = Stroke::NONE,
            30..=37 => format.color = palette(code - 30),
            90..=97 => format.color = palette(code - 90 + 8),
            39 => format.color = INK,
            40..=47 => format.background = palette(code - 40),
            100..=107 => format.background = palette(code - 100 + 8),
            49 => format.background = Color32::TRANSPARENT,
            38 | 48 => {
                let color = match codes.next().flatten() {
                    Some(5) => codes.next().flatten().map(palette),
                    Some(2) => match (
                        codes.next().flatten(),
                        codes.next().flatten(),
                        codes.next().flatten(),
                    ) {
                        (Some(r), Some(g), Some(b)) => Some(Color32::from_rgb(r, g, b)),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(color) = color {
                    if code == 38 {
                        format.color = color
                    } else {
                        format.background = color
                    }
                }
            }
            _ => {}
        }
    }
}

pub(super) fn append(job: &mut LayoutJob, text: &str, style: &TextFormat) {
    if text.is_ascii() {
        job.append(text, 0., style.clone());
        return;
    }
    static SYMBOL_FACE: std::sync::OnceLock<ttf_parser::Face<'static>> = std::sync::OnceLock::new();
    let symbols = SYMBOL_FACE.get_or_init(|| {
        ttf_parser::Face::parse(TERMINAL_FACES, 2).expect("bundled terminal symbols")
    });
    let mut plain = text;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let base_len = c.len_utf8();
        let (len, family) = if let Some((len, _)) = emoji::at(rest, c) {
            (len, ICON)
        } else if matches!(c, '\u{fe0e}' | '\u{fe0f}') {
            (base_len, JOIN)
        } else if symbols.glyph_index(c).is_some() {
            (base_len, SYMBOLS)
        } else {
            rest = &rest[base_len..];
            continue;
        };
        if plain.len() > rest.len() {
            job.append(&plain[..plain.len() - rest.len()], 0., style.clone());
        }
        let mut styled = style.clone();
        styled.font_id = font(family);
        job.append(&rest[..base_len], 0., styled.clone());
        if len > base_len {
            styled.font_id = font(JOIN);
            job.append(&rest[base_len..len], 0., styled);
        }
        rest = &rest[len..];
        plain = rest;
    }
    if !plain.is_empty() {
        job.append(plain, 0., style.clone());
    }
}

pub(super) fn label(ui: &mut Ui, job: &LayoutJob) -> Response {
    let mut job = job.clone();
    let icon_family = font(ICON).family;
    let symbol_family = font(SYMBOLS).family;
    let scale = ui.pixels_per_point();
    let space = ui.fonts(|f| f.glyph_width(&mono(TYPE_SIZE), ' '));
    // At this size half-em symbols occupy one rounded cell and full-em emoji occupy two.
    let width = 2. * (space * scale).round() / scale;
    let mut has_emoji = false;
    for section in &mut job.sections {
        if section.format.font_id.family == icon_family
            || section.format.font_id.family == symbol_family
        {
            section.format.font_id.size = width;
            has_emoji |= section.format.font_id.family == icon_family;
        }
    }
    if !has_emoji {
        return ui.add(Label::new(job).selectable(true).extend());
    }
    let galley = ui.fonts(|f| f.layout_job(job));
    let response = ui.add(Label::new(galley.clone()).selectable(true));
    let origin = response.rect.left_top().to_vec2();
    for row in &galley.rows {
        if !ui.is_rect_visible(row.rect.translate(origin)) {
            continue;
        }
        for glyph in &row.glyphs {
            let index = glyph.section_index as usize;
            let section = &galley.job.sections[index];
            if section.format.font_id.family != icon_family {
                continue;
            }
            let end = galley
                .job
                .sections
                .get(index + 1)
                .filter(|tail| tail.format.font_id.family == font(JOIN).family)
                .map_or(section.byte_range.end, |tail| tail.byte_range.end);
            let sequence = &galley.job.text[section.byte_range.start..end];
            if let Some((len, id)) = emoji::at(sequence, glyph.chr) {
                let center = egui::pos2(glyph.pos.x + width / 2., row.rect.center().y) + origin;
                emoji::paint(
                    ui,
                    id,
                    &sequence[..len],
                    egui::Rect::from_center_size(center, egui::Vec2::splat(width)),
                );
            }
        }
    }
    response
}

pub(super) fn output(mut text: &str) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut format = format(INK);
    while !text.is_empty() {
        let end = text
            .find(|c: char| c.is_control() && c != '\n' && c != '\t')
            .unwrap_or(text.len());
        if end > 0 {
            append(&mut job, &text[..end], &format);
            text = &text[end..];
        }
        let Some(control) = text.chars().next() else {
            break;
        };
        text = &text[control.len_utf8()..];
        match control {
            '\r' if !text.starts_with('\n') && !text.is_empty() => {
                job.append("\n", 0., format.clone())
            }
            '\x1b' => {
                if let Some(rest) = text.strip_prefix('[') {
                    let end = rest
                        .bytes()
                        .take_while(|b| (0x20..=0x3f).contains(b))
                        .count();
                    text = &rest[end..];
                    if let Some(code @ 0x40..=0x7e) = text.bytes().next() {
                        if code == b'm' {
                            apply_style(&mut format, &rest[..end]);
                        }
                        text = &text[1..];
                    }
                } else if let Some(rest) = text.strip_prefix(']') {
                    // OSC titles and hyperlink targets are metadata. Only their visible text belongs in a log.
                    text = rest.find(['\x07', '\x1b']).map_or("", |n| {
                        let tail = &rest[n + 1..];
                        if rest.as_bytes()[n] == 0x1b {
                            tail.strip_prefix('\\').unwrap_or(tail)
                        } else {
                            tail
                        }
                    });
                } else {
                    let end = text
                        .bytes()
                        .take_while(|b| (0x20..=0x2f).contains(b))
                        .count();
                    text = &text[end..];
                    if matches!(text.bytes().next(), Some(0x30..=0x7e)) {
                        text = &text[1..];
                    }
                }
            }
            _ => {}
        }
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_and_box_drawing_keep_the_terminal_grid_and_original_text() {
        let ctx = egui::Context::default();
        crate::paint::configure(&ctx);
        let text = "│  Z\n│🥊Z\n│✔️Z\n│👩🏽‍💻Z\n│🇷🇺Z\n│1️⃣Z\n│─✔Z";
        let job = output(text);
        for scale in [1., 1.25, 1.5, 1.6, 2.] {
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    label(ui, &job);
                });
            });
            let galley = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(s) if s.galley.text() == text => Some(&s.galley),
                    _ => None,
                })
                .unwrap();
            let last_column = galley.rows[0].glyphs.last().unwrap().pos.x;
            for row in &galley.rows {
                assert_eq!(
                    row.glyphs.last().unwrap().pos.x,
                    last_column,
                    "scale {scale} in {}",
                    row.text()
                );
                assert_eq!(row.rect.height(), (ROW_HEIGHT * scale).round() / scale);
            }
            assert_eq!(
                out.shapes
                    .iter()
                    .filter(|s| matches!(&s.shape, egui::Shape::Mesh(_)))
                    .count(),
                5
            );
        }
        let glove = emoji::at("🥊", '🥊').unwrap().1;
        let face = ttf_parser::Face::parse(TERMINAL_FACES, 0).unwrap();
        let bitmap = face.glyph_raster_image(glove, 36).unwrap();
        let pixels = image::load_from_memory(bitmap.data).unwrap().into_rgba8();
        assert!(pixels
            .pixels()
            .any(|p| p[3] > 200 && p[0] > 160 && p[1] < 80));
        assert!(emoji::at("✔ text", '✔').is_none());
        assert!(emoji::at("🥊︎", '🥊').is_none());
        let styled = output("\x1b[31;1mtest\x1b[22m plain");
        assert_eq!(styled.sections[0].format.font_id, font(MONO_BOLD));
        assert_eq!(styled.sections[1].format.font_id, mono(TYPE_SIZE));
        assert!(styled.sections.iter().all(|s| s.format.color == RED));
    }

    #[test]
    fn renders_terminal_styles_and_keeps_the_copyable_text() {
        let job = output("first\r\n\n  \x1b[31mошибка\x1b[0m\t123\r456\n\x1b]8;;file:///local\x07\x1b[4;38;2;5;9;13mfile\x1b]8;;\x1b\\\x1b[0m\x1b[2K");
        assert_eq!(job.text, "first\n\n  ошибка\t123\n456\nfile");
        let style = |s| {
            &job.sections
                .iter()
                .find(|part| &job.text[part.byte_range.clone()] == s)
                .unwrap()
                .format
        };
        assert_eq!(style("ошибка").color, RED);
        assert_eq!(style("\t123").color, INK);
        assert_eq!(style("file").color, Color32::from_rgb(5, 9, 13));
        assert_ne!(style("file").underline, Stroke::NONE);
        assert_eq!(
            output("\x1b[38;5;196mX\x1b[").sections[0].format.color,
            Color32::RED
        );
    }
}
