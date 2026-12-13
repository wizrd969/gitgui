use crate::{screenshot::WINDOW_SIZE, workspace::Workspace};
use eframe::egui::{self, pos2, vec2, RawInput, Rect, Vec2, ViewportBuilder, ViewportCommand};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

#[cfg(target_os = "macos")]
pub mod tab_strip;

const MIN_SIZE: Vec2 = vec2(740., 470.);

fn valid_size(size: &Vec2) -> bool {
    size.is_finite() && size.x > 0. && size.y > 0.
}

pub fn viewport(saved: Option<[f32; 2]>) -> ViewportBuilder {
    let size = saved
        .map(Vec2::from)
        .filter(valid_size)
        .unwrap_or(WINDOW_SIZE.into());
    ViewportBuilder::default()
        .with_inner_size(size)
        .with_title(crate::APP_NAME)
        .with_app_id("gitgui")
}

impl Workspace {
    pub fn track_window(&mut self, ctx: &egui::Context, input: &RawInput) {
        let view = input.viewport();
        if view.minimized == Some(true) {
            return;
        }
        // Raw input still uses the zoom at which winit measured this frame.
        let zoom = ctx.zoom_factor();
        let Some(mut size) = input
            .screen_rect
            .map(|r| r.size() * zoom)
            .filter(valid_size)
        else {
            return;
        };
        if let Some(pixels) = self.initial_work_area_pixels.take() {
            let work_area = pixels / view.native_pixels_per_point.unwrap_or(1.);
            let monitor = view.monitor_size.map(|s| s * zoom).filter(valid_size);
            let area = work_area.size().min(monitor.unwrap_or(Vec2::INFINITY));
            let border = view
                .outer_rect
                .zip(view.inner_rect)
                .map_or(Vec2::ZERO, |(outer, inner)| {
                    (outer.size() - inner.size()).max(Vec2::ZERO) * zoom
                });
            let fitted = size.min((area - border).max(Vec2::splat(1.)));
            // These commands run after egui applies the session's zoom for the first frame.
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(
                MIN_SIZE.min(fitted) / self.prefs.zoom,
            ));
            if fitted != size {
                size = fitted;
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(size / self.prefs.zoom));
            }
            if let Some(outer) = view.outer_rect {
                let pos = outer.min * zoom;
                let last = (work_area.max - size - border).max(work_area.min);
                let fitted = pos.clamp(work_area.min, last);
                if fitted != pos {
                    ctx.send_viewport_cmd(ViewportCommand::OuterPosition(fitted / self.prefs.zoom));
                }
            }
        }
        self.prefs.window_size = Some(size.into());
    }
}

#[cfg(target_os = "macos")]
pub fn work_area_pixels(cc: &eframe::CreationContext<'_>) -> Option<Rect> {
    use objc2_app_kit::{NSScreen, NSView};
    let RawWindowHandle::AppKit(handle) = cc.window_handle().ok()?.as_raw() else {
        return None;
    };
    // The creation context owns the view, and the window is still hidden on the main thread.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let window = view.window()?;
    let main_thread = objc2::MainThreadMarker::new()?;
    let screen = window
        .screen()
        .or_else(|| NSScreen::mainScreen(main_thread))?;
    let area = screen.visibleFrame();
    // AppKit measures upwards from the primary display. Winit measures downwards.
    let top = NSScreen::screens(main_thread)
        .firstObject()?
        .frame()
        .size
        .height;
    Some(
        Rect::from_min_size(
            pos2(
                area.origin.x as f32,
                (top - area.origin.y - area.size.height) as f32,
            ),
            vec2(area.size.width as f32, area.size.height as f32),
        ) * screen.backingScaleFactor() as f32,
    )
}

#[cfg(target_os = "windows")]
pub fn work_area_pixels(cc: &eframe::CreationContext<'_>) -> Option<Rect> {
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    let RawWindowHandle::Win32(handle) = cc.window_handle().ok()?.as_raw() else {
        return None;
    };
    let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    let monitor = unsafe { MonitorFromWindow(handle.hwnd.get(), MONITOR_DEFAULTTONEAREST) };
    if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        return None;
    }
    let area = info.rcWork;
    Some(Rect::from_min_max(
        pos2(area.left as f32, area.top as f32),
        pos2(area.right as f32, area.bottom as f32),
    ))
}

#[cfg(target_os = "linux")]
pub fn work_area_pixels(cc: &eframe::CreationContext<'_>) -> Option<Rect> {
    use x11rb::protocol::{
        randr::ConnectionExt as _,
        xproto::{AtomEnum, ConnectionExt as _},
    };

    let window = match cc.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(h) => h.window as u32,
        RawWindowHandle::Xcb(h) => h.window.get(),
        // Wayland supplies the available bounds through the compositor's window configuration.
        _ => return None,
    };
    let (conn, _) = x11rb::connect(None).ok()?;
    let geometry = conn.get_geometry(window).ok()?.reply().ok()?;
    let root = geometry.root;
    let property = |name: &[u8], offset, count| {
        let atom = conn.intern_atom(true, name).ok()?.reply().ok()?.atom;
        conn.get_property(false, root, atom, AtomEnum::CARDINAL, offset, count)
            .ok()?
            .reply()
            .ok()
    };
    let desktop = property(b"_NET_CURRENT_DESKTOP", 0, 1)?.value32()?.next()?;
    let reply = property(b"_NET_WORKAREA", desktop.checked_mul(4)?, 4)?;
    let mut values = reply.value32()?;
    let origin = pos2(values.next()? as i32 as f32, values.next()? as i32 as f32);
    let area = Rect::from_min_size(origin, vec2(values.next()? as f32, values.next()? as f32));
    let pos = conn
        .translate_coordinates(window, root, 0, 0)
        .ok()?
        .reply()
        .ok()?;
    let frame = Rect::from_min_size(
        pos2(pos.dst_x as f32, pos.dst_y as f32),
        vec2(geometry.width as f32, geometry.height as f32),
    );
    let monitor = conn
        .randr_get_monitors(root, true)
        .ok()
        .and_then(|r| r.reply().ok())
        .and_then(|r| {
            r.monitors
                .iter()
                .map(|m| {
                    Rect::from_min_size(
                        pos2(m.x as f32, m.y as f32),
                        vec2(m.width as f32, m.height as f32),
                    )
                })
                .max_by(|a, b| {
                    let overlap = |r: Rect| {
                        let size = r.intersect(frame).size().max(Vec2::ZERO);
                        size.x * size.y
                    };
                    overlap(*a).total_cmp(&overlap(*b))
                })
        });
    Some(monitor.map_or(area, |m| area.intersect(m)))
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub fn work_area_pixels(_: &eframe::CreationContext<'_>) -> Option<Rect> {
    None
}
