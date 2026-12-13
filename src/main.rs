mod activity;
mod avatar;
mod chrome;
mod code_editor;
mod comparison;
mod credentials;
mod dialogs;
mod diff;
mod drag;
mod edit;
mod file_list;
mod git;
mod history;
mod inspector;
mod menu;
mod merge;
mod merge_lines;
mod operations;
mod paint;
mod rebase;
mod ref_menu;
mod screenshot;
mod shortcuts;
mod sidebar;
mod syntax;
#[cfg(test)]
mod tests;
mod timeline;
mod window;
mod workspace;

use eframe::egui;
use std::{ffi::OsString, path::PathBuf};
use workspace::Workspace;

const APP_NAME: &str = env!("CARGO_BIN_NAME");

impl eframe::App for Workspace {
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if self.shot.is_none() && input.viewport_id == egui::ViewportId::ROOT {
            self.track_window(ctx, input);
        }
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.tick(ctx);
        if let Some(s) = self.shot.as_mut() {
            s.frame += 1;
            if s.frame >= 120
                && (!self.avatars.loading() || s.frame >= 300)
                && (!s.requested || s.frame % 45 == 0)
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                s.requested = true;
            }
            let pixels = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(image) = pixels {
                let mut pixels = image::RgbaImage::from_fn(
                    image.width() as u32,
                    image.height() as u32,
                    |x, y| image::Rgba(image[(x as usize, y as usize)].to_array()),
                );
                if let Err(e) = screenshot::save_window(&s.path, frame, &mut pixels) {
                    eprintln!("Could not save the screenshot: {e}");
                    std::process::exit(1);
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint();
        }
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.save();
    }
}
impl Workspace {
    fn tick(&mut self, ctx: &egui::Context) {
        self.poll_jobs();
        let dropped = ctx.input(|i| i.raw.dropped_files.iter().find_map(|f| f.path.clone()));
        if let Some(path) = dropped
            .filter(|_| self.dialog.is_none() && !self.logs_open && !self.prefs.tabs.is_empty())
        {
            let root = if path.is_dir() {
                path
            } else {
                path.parent().unwrap_or(&path).to_path_buf()
            };
            self.open(&root, workspace::OpenIn::CurrentTab);
        }
        self.shortcuts(ctx);
        self.interface(ctx);
    }
}
fn main() {
    let argv: Vec<OsString> = std::env::args_os().skip(1).collect();
    if argv.first().is_some_and(|s| s == "--credential-helper") {
        if argv.get(1).is_some_and(|s| s == "get") {
            if let Err(e) = credentials::helper() {
                eprintln!("Could not open HTTPS sign-in: {e}");
                println!("quit=true");
            }
        }
        return;
    }
    if let Some(mode) = argv
        .first()
        .and_then(|s| s.to_str())
        .filter(|s| matches!(*s, "--sequence-editor" | "--message-editor"))
    {
        if let Err(e) = rebase::editor(mode, &argv[1..]) {
            eprintln!("{e}");
            std::process::exit(1)
        }
        return;
    }
    let mut shot = None;
    let mut repo = None;
    let mut args = argv.into_iter();
    while let Some(s) = args.next() {
        if s == "--screenshot" {
            shot = Some(PathBuf::from(args.next().unwrap_or_else(|| {
                eprintln!("Specify a PNG file.");
                std::process::exit(2)
            })));
        } else if s == "--repo" {
            repo = args.next().map(PathBuf::from);
        } else if s == "--help" {
            println!("{APP_NAME} [--repo <folder>] [--screenshot <file.png>]");
            return;
        } else {
            repo = Some(PathBuf::from(s));
        }
    }
    if let Some(path) = shot.as_ref().filter(|_| !screenshot::has_display()) {
        if let Err(e) = screenshot::render_offscreen(path, repo) {
            eprintln!("{e}");
            std::process::exit(1)
        }
        return;
    }
    let prefs = workspace::Prefs::load(shot.is_some());
    let mut opts = eframe::NativeOptions {
        viewport: window::viewport(prefs.window_size),
        ..Default::default()
    };
    #[cfg(target_os = "macos")]
    {
        opts.viewport = opts
            .viewport
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false);
    }
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../resources/icon.png")) {
        opts.viewport = opts.viewport.with_icon(icon);
    }
    if shot.is_some() {
        opts.viewport = opts.viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            opts.viewport = opts
                .viewport
                .with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
        #[cfg(target_os = "macos")]
        {
            opts.event_loop_builder = Some(Box::new(|builder| {
                use winit::platform::macos::EventLoopBuilderExtMacOS;
                builder.with_activate_ignoring_other_apps(false);
            }));
        }
    }
    if let Err(e) = eframe::run_native(
        APP_NAME,
        opts,
        Box::new(move |cc| {
            let mut app = Workspace::with_prefs(&cc.egui_ctx, repo, shot, prefs);
            #[cfg(target_os = "macos")]
            {
                app.native_tab_strip = window::tab_strip::TabStrip::attach(cc);
            }
            if app.shot.is_none() {
                app.initial_work_area_pixels = Some(
                    window::work_area_pixels(cc)
                        .filter(|area| area.is_finite() && area.is_positive())
                        .unwrap_or(egui::Rect::EVERYTHING),
                );
            }
            Ok(Box::new(app))
        }),
    ) {
        eprintln!("{e}");
        std::process::exit(1)
    }
}
