use crate::workspace::Workspace;
use eframe::egui::{
    self,
    epaint::{Primitive, Vertex},
    Color32, ImageData, Pos2, Rect, TextureId,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

pub const WINDOW_SIZE: [f32; 2] = [1251., 800.];

pub fn save_window(
    path: &Path,
    _frame: &eframe::Frame,
    pixels: &mut image::RgbaImage,
) -> image::ImageResult<()> {
    #[cfg(target_os = "macos")]
    capture_window_buttons(_frame, pixels);
    pixels.save_with_format(path, image::ImageFormat::Png)
}

// AppKit composites the title-bar buttons above the framebuffer captured by egui.
#[cfg(target_os = "macos")]
fn capture_window_buttons(frame: &eframe::Frame, pixels: &mut image::RgbaImage) {
    use objc2_app_kit::{NSBitmapImageFileType, NSView, NSWindowButton};
    use objc2_foundation::NSDictionary;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = frame.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    // The frame owns this NSView for the duration of update on the main thread.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let Some(window) = view.window() else { return };
    for kind in [
        NSWindowButton::CloseButton,
        NSWindowButton::MiniaturizeButton,
        NSWindowButton::ZoomButton,
    ] {
        let Some(button) = window.standardWindowButton(kind) else {
            continue;
        };
        if button.isHiddenOrHasHiddenAncestor() {
            continue;
        }
        let bounds = button.bounds();
        let Some(bitmap) = button.bitmapImageRepForCachingDisplayInRect(bounds) else {
            continue;
        };
        button.cacheDisplayInRect_toBitmapImageRep(bounds, &bitmap);
        // An empty dictionary uses AppKit's default PNG encoding.
        let Some(png) = (unsafe {
            bitmap.representationUsingType_properties(
                NSBitmapImageFileType::PNG,
                &NSDictionary::new(),
            )
        }) else {
            continue;
        };
        let Ok(button_image) =
            image::load_from_memory_with_format(&png.to_vec(), image::ImageFormat::Png)
        else {
            continue;
        };
        let rect = window.convertRectToBacking(button.convertRect_toView(bounds, None));
        let top = f64::from(pixels.height()) - rect.origin.y - rect.size.height;
        image::imageops::overlay(
            pixels,
            &button_image.to_rgba8(),
            rect.origin.x.round() as i64,
            top.round() as i64,
        );
    }
}

pub fn has_display() -> bool {
    #[cfg(target_os = "macos")]
    {
        #[link(name = "CoreGraphics", kind = "framework")]
        extern "C" {
            fn CGMainDisplayID() -> u32;
        }
        // CoreGraphics returns zero when no WindowServer display is accessible.
        unsafe { CGMainDisplayID() != 0 }
    }
    #[cfg(target_os = "windows")]
    {
        true
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some()
    }
}
struct Texture {
    width: usize,
    height: usize,
    data: Vec<Color32>,
    nearest: bool,
}
impl Texture {
    fn pixel(&self, u: f32, v: f32) -> [f32; 4] {
        let x = (u * self.width as f32 - 0.5).clamp(0., (self.width - 1) as f32);
        let y = (v * self.height as f32 - 0.5).clamp(0., (self.height - 1) as f32);
        let (ix, iy) = (x as usize, y as usize);
        let (fx, fy) = (x - ix as f32, y - iy as f32);
        let get = |x: usize, y: usize| {
            self.data[y.min(self.height - 1) * self.width + x.min(self.width - 1)].to_array()
        };
        if self.nearest {
            return get(x.round() as usize, y.round() as usize)
                .map(|channel| f32::from(channel) / 255.);
        }
        let (a, b, c, d) = (
            get(ix, iy),
            get(ix + 1, iy),
            get(ix, iy + 1),
            get(ix + 1, iy + 1),
        );
        std::array::from_fn(|i| {
            ((a[i] as f32 * (1. - fx) + b[i] as f32 * fx) * (1. - fy)
                + (c[i] as f32 * (1. - fx) + d[i] as f32 * fx) * fy)
                / 255.
        })
    }
}
fn edge(a: Pos2, b: Pos2, p: Pos2) -> f32 {
    (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)
}
fn triangle(pixels: &mut [u8], stride: usize, clip: Rect, tex: &Texture, vertices: [Vertex; 3]) {
    let [a, b, c] = vertices;
    let area = edge(a.pos, b.pos, c.pos);
    if area.abs() < 0.0001 {
        return;
    }
    let bounds = Rect::from_min_max(a.pos.min(b.pos).min(c.pos), a.pos.max(b.pos).max(c.pos))
        .intersect(clip);
    let ca = a.color.to_array();
    let cb = b.color.to_array();
    let cc = c.color.to_array();
    for y in bounds.min.y.floor().max(0.) as usize..bounds.max.y.ceil().max(0.) as usize {
        for x in bounds.min.x.floor().max(0.) as usize..bounds.max.x.ceil().max(0.) as usize {
            let p = egui::pos2(x as f32 + 0.5, y as f32 + 0.5);
            if !clip.contains(p) {
                continue;
            }
            let wa = edge(b.pos, c.pos, p) / area;
            let wb = edge(c.pos, a.pos, p) / area;
            let wc = 1. - wa - wb;
            if wa < -0.00001 || wb < -0.00001 || wc < -0.00001 {
                continue;
            }
            let uv = tex.pixel(
                wa * a.uv.x + wb * b.uv.x + wc * c.uv.x,
                wa * a.uv.y + wb * b.uv.y + wc * c.uv.y,
            );
            let src: [f32; 4] = std::array::from_fn(|i| {
                uv[i] * (wa * ca[i] as f32 + wb * cb[i] as f32 + wc * cc[i] as f32)
            });
            let at = 4 * (y * stride + x);
            let alpha = 1. - src[3] / 255.;
            for i in 0..3 {
                pixels[at + i] = (src[i] + pixels[at + i] as f32 * alpha)
                    .clamp(0., 255.)
                    .round() as u8;
            }
            pixels[at + 3] = 255;
        }
    }
}
pub fn render_offscreen(output: &Path, repo: Option<PathBuf>) -> Result<(), String> {
    // The desktop path captures the native framebuffer. A displayless host uses
    // the same frame, font atlas and clipped triangle meshes as that window.
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, repo, Some(output.into()));
    render_workspace(
        output,
        &ctx,
        &mut app,
        egui::RawInput {
            focused: false,
            ..Default::default()
        },
    )
}

pub fn render_workspace(
    output: &Path,
    ctx: &egui::Context,
    app: &mut Workspace,
    input: egui::RawInput,
) -> Result<(), String> {
    render_with_events(output, ctx, app, input, |_| Vec::new())
}

pub fn render_with_events(
    output: &Path,
    ctx: &egui::Context,
    app: &mut Workspace,
    mut input: egui::RawInput,
    events: impl Fn(usize) -> Vec<egui::Event>,
) -> Result<(), String> {
    let screen = input
        .screen_rect
        .unwrap_or_else(|| Rect::from_min_size(Pos2::ZERO, WINDOW_SIZE.into()));
    let mut textures: HashMap<TextureId, Texture> = HashMap::new();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    for frame in 0.. {
        if frame < 120 {
            input.events.extend(events(frame));
        }
        input.screen_rect = Some(screen);
        input.time = Some(frame as f64 / 60.);
        let out = ctx.run(input.take(), |ctx| app.tick(ctx));
        for (id, delta) in out.textures_delta.set {
            let [w, h] = delta.image.size();
            let nearest = delta.options.magnification == egui::TextureFilter::Nearest;
            let data: Vec<_> = match &delta.image {
                ImageData::Color(im) => im.pixels.clone(),
                ImageData::Font(im) => im.srgba_pixels(None).collect(),
            };
            if let Some([x, y]) = delta.pos {
                let t = textures.get_mut(&id).ok_or("Missing egui texture")?;
                t.nearest = nearest;
                for row in 0..h {
                    let offset = (y + row) * t.width + x;
                    t.data[offset..offset + w].copy_from_slice(&data[row * w..row * w + w]);
                }
            } else {
                textures.insert(
                    id,
                    Texture {
                        width: w,
                        height: h,
                        data,
                        nearest,
                    },
                );
            }
        }
        if frame >= 119 && (!app.avatars.loading() || std::time::Instant::now() >= deadline) {
            let viewport = ctx.screen_rect();
            let size = (viewport.size() * out.pixels_per_point).round();
            let (width, height) = (size.x as usize, size.y as usize);
            let to_pixels = egui::emath::RectTransform::from_to(
                viewport,
                Rect::from_min_size(Pos2::ZERO, size),
            );
            let mut pixels = vec![0; 4 * width * height];
            for mesh in ctx.tessellate(out.shapes, out.pixels_per_point) {
                if let Primitive::Mesh(mut m) = mesh.primitive {
                    let tex = textures
                        .get(&m.texture_id)
                        .ok_or("Window texture not found")?;
                    let clip = to_pixels.transform_rect(mesh.clip_rect.intersect(viewport));
                    for vertex in &mut m.vertices {
                        vertex.pos = to_pixels * vertex.pos;
                    }
                    for face in m.indices.as_chunks::<3>().0 {
                        triangle(
                            &mut pixels,
                            width,
                            clip,
                            tex,
                            [
                                m.vertices[face[0] as usize],
                                m.vertices[face[1] as usize],
                                m.vertices[face[2] as usize],
                            ],
                        );
                    }
                }
            }
            image::save_buffer(
                output,
                &pixels,
                width as u32,
                height as u32,
                image::ColorType::Rgba8,
            )
            .map_err(|e| e.to_string())?;
            break;
        }
        for id in out.textures_delta.free {
            textures.remove(&id);
        }
        if frame >= 119 {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    Ok(())
}
