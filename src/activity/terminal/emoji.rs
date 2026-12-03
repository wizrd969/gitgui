use super::TERMINAL_FACES;
use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle, TextureOptions, Ui};
use std::{cmp::Reverse, collections::HashMap, sync::OnceLock};
use ttf_parser::{Face, GlyphId};

// Each line lists the Unicode spellings of one bitmap glyph, in font order.
fn sequences() -> &'static HashMap<char, Vec<(&'static str, GlyphId)>> {
    static SEQUENCES: OnceLock<HashMap<char, Vec<(&str, GlyphId)>>> = OnceLock::new();
    SEQUENCES.get_or_init(|| {
        let mut groups = HashMap::<_, Vec<_>>::new();
        for (index, line) in include_str!("../../../resources/terminal/emoji.txt")
            .lines()
            .enumerate()
        {
            for sequence in line.split_ascii_whitespace() {
                groups
                    .entry(sequence.chars().next().unwrap())
                    .or_default()
                    .push((sequence, GlyphId(index as u16 + 1)));
            }
        }
        for group in groups.values_mut() {
            group.sort_by_key(|(sequence, _)| Reverse(sequence.len()));
        }
        groups
    })
}

pub(super) fn at(text: &str, first: char) -> Option<(usize, GlyphId)> {
    for &(sequence, glyph) in sequences().get(&first)? {
        if let Some(rest) = text.strip_prefix(sequence) {
            if rest.starts_with('\u{fe0e}') {
                return None;
            }
            let tail = rest.strip_prefix('\u{fe0f}').unwrap_or(rest);
            return Some((text.len() - tail.len(), glyph));
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn system_emoji(sequence: &str) -> Option<ColorImage> {
    use objc2::{runtime::AnyObject, AnyThread};
    use objc2_app_kit::{
        NSBitmapImageRep, NSDeviceRGBColorSpace, NSFont, NSFontAttributeName, NSGraphicsContext,
        NSStringDrawing,
    };
    use objc2_foundation::{NSDictionary, NSPoint, NSString};

    const SIDE: usize = 48;
    let font = NSFont::fontWithName_size(&NSString::from_str("AppleColorEmoji"), 42.)?;
    if !font
        .coveredCharacterSet()
        .longCharacterIsMember(sequence.chars().next()? as u32)
    {
        return None;
    }
    let text = NSString::from_str(sequence);
    // AppKit owns a 48 × 48 premultiplied RGBA buffer. NSFontAttributeName takes an NSFont.
    unsafe {
        let bitmap = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), SIDE as isize, SIDE as isize,
            8, 4, true, false, NSDeviceRGBColorSpace, (SIDE * 4) as isize, 32,
        )?;
        let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap)?;
        let ptr = std::ptr::NonNull::new(bitmap.bitmapData())?;
        std::ptr::write_bytes(ptr.as_ptr(), 0, SIDE * SIDE * 4);
        let attributes =
            NSDictionary::<NSString, AnyObject>::from_slices(&[NSFontAttributeName], &[&font]);
        let size = text.sizeWithAttributes(Some(&attributes));
        if size.width > SIDE as f64 {
            return None;
        }
        let origin = NSPoint::new(
            (SIDE as f64 - size.width) / 2.,
            (SIDE as f64 - size.height) / 2.,
        );
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&context));
        text.drawAtPoint_withAttributes(origin, Some(&attributes));
        NSGraphicsContext::restoreGraphicsState_class();
        let rgba = std::slice::from_raw_parts(ptr.as_ptr(), SIDE * SIDE * 4);
        rgba.as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[3] != 0)
            .then(|| ColorImage::from_rgba_premultiplied([SIDE, SIDE], rgba))
    }
}

fn bundled_emoji(glyph: GlyphId) -> ColorImage {
    static FACE: OnceLock<Face<'static>> = OnceLock::new();
    let face = FACE.get_or_init(|| Face::parse(TERMINAL_FACES, 0).expect("bundled emoji font"));
    let bitmap = face
        .glyph_raster_image(glyph, 36)
        .expect("bundled emoji glyph");
    let rgba = image::load_from_memory_with_format(bitmap.data, image::ImageFormat::Png)
        .expect("bundled emoji bitmap")
        .into_rgba8();
    ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], &rgba)
}

pub(super) fn paint(ui: &Ui, glyph: GlyphId, _sequence: &str, rect: Rect) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let key = egui::Id::new(("terminal-emoji", glyph.0));
    let texture = ui
        .ctx()
        .data(|d| d.get_temp::<TextureHandle>(key))
        .unwrap_or_else(|| {
            #[cfg(target_os = "macos")]
            let pixels = system_emoji(_sequence).unwrap_or_else(|| bundled_emoji(glyph));
            #[cfg(not(target_os = "macos"))]
            let pixels = bundled_emoji(glyph);
            let texture = ui.ctx().load_texture(
                format!("terminal-emoji-{}", glyph.0),
                pixels,
                TextureOptions::LINEAR,
            );
            ui.ctx().data_mut(|d| d.insert_temp(key, texture.clone()));
            texture
        });
    ui.painter().image(
        texture.id(),
        rect,
        Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
        Color32::WHITE,
    );
}
