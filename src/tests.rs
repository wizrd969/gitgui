use super::*;
use crate::diff::{Diff, Side};
use crate::git::{git, RecordKind, Repo, Result};
use crate::operations::{Action, Form};
use std::{fs, path::Path};
fn temp() -> tempfile::TempDir {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/test-repos");
    fs::create_dir_all(&p).unwrap();
    tempfile::tempdir_in(p).unwrap()
}

fn lucide_shape<'a>(shape: &'a egui::Shape, name: &str) -> Option<&'a egui::epaint::TextShape> {
    let egui::Shape::Text(text) = shape else {
        return None;
    };
    (text.galley.text().chars().eq([paint::glyph_char(name)])
        && text.galley.job.sections[0].format.font_id.family == paint::icon_font(12.).family)
        .then_some(text)
}

fn glyph_center(text: &egui::epaint::TextShape) -> egui::Pos2 {
    text.pos + egui::emath::Rot2::from_angle(text.angle) * (text.galley.size() * 0.5)
}

#[test]
fn flat_buttons_keep_content_legible_and_mark_the_selected_mode() {
    use egui::{Color32, Event, Shape};
    use paint::{Negative, Neutral, Positive, Toggle};

    let ctx = egui::Context::default();
    paint::configure(&ctx);
    for role in [Positive, Negative, Neutral, Toggle(false), Toggle(true)] {
        let draw = |enabled, event| {
            let mut rect = egui::Rect::NOTHING;
            let input = egui::RawInput {
                events: vec![event],
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let button = ui.add_enabled(enabled, role.button("Action").icon("commit", 15.));
                    assert_eq!(button.enabled(), enabled);
                    rect = button.rect;
                });
            });
            let shapes = || out.shapes.iter().map(|s| &s.shape);
            let foreground = |color| {
                if enabled {
                    color
                } else {
                    egui::ecolor::tint_color_towards(color, ctx.style().visuals.fade_out_to_color())
                }
            };
            let underline = shapes().any(
                |s| matches!(s, Shape::LineSegment { stroke, .. } if stroke.color == foreground(paint::ACCENT)),
            );
            assert_eq!(underline, matches!(role, Toggle(true)));
            let fill = shapes()
                .find_map(|s| match s {
                    Shape::Rect(r) if r.rect == rect && r.stroke.is_empty() => Some(r.fill),
                    _ => None,
                })
                .unwrap();
            let ink = foreground(Color32::WHITE);
            assert_eq!(ink == Color32::WHITE, enabled);
            let icon = shapes().find_map(|s| lucide_shape(s, "commit")).unwrap();
            let label = shapes()
                .find_map(|s| match s {
                    Shape::Text(t) if t.galley.text() == "Action" => Some(t),
                    _ => None,
                })
                .unwrap();
            assert!(label
                .galley
                .job
                .sections
                .iter()
                .all(|section| section.format.font_id.family == egui::FontFamily::Proportional));
            for content in [icon, label] {
                assert_eq!(content.fallback_color, ink);
                assert!(content
                    .galley
                    .rows
                    .iter()
                    .flat_map(|row| &row.visuals.mesh.vertices)
                    .all(|v| v.color == ink));
            }
            (rect.center(), fill)
        };
        let (at, normal) = draw(true, Event::PointerGone);
        let (_, hover) = draw(true, Event::PointerMoved(at));
        let (_, disabled) = draw(false, Event::PointerMoved(at));
        assert!(disabled.a() < normal.a() && normal.a() < hover.a());
        let [r, g, b, _] = egui::Rgba::from(hover).to_array();
        let luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        assert!(1.05 / (luminance + 0.05) >= 4.5, "white text on {hover:?}");
        match role {
            Positive => assert!(hover.g() > hover.r().max(hover.b())),
            Negative => assert!(hover.r() > hover.g().max(hover.b())),
            Toggle(true) => assert!(hover.b() > hover.g() && hover.g() > hover.r()),
            Neutral | Toggle(false) => assert!(
                hover
                    .r()
                    .abs_diff(hover.g())
                    .max(hover.b().abs_diff(hover.g()))
                    < 20
            ),
        }
    }
}

#[test]
fn linux_launcher_matches_the_window_name_and_id() {
    let window = window::viewport(None);
    let id = window.app_id.unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("resources/linux/{id}.desktop"));
    let entry = fs::read_to_string(path).unwrap();
    let field = |key| entry.lines().find_map(|line| line.strip_prefix(key));
    assert_eq!(field("Name="), window.title.as_deref());
    assert_eq!(field("StartupWMClass="), Some(id.as_str()));
}

#[test]
fn window_restores_the_last_visible_size_and_fits_the_current_desktop() {
    use eframe::App;
    use egui::{pos2, vec2, RawInput, Rect, ViewportCommand, ViewportId};

    if std::env::var_os("GITGUI_WINDOW_SIZE_TEST").is_none() {
        let dir = temp();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::window_restores_the_last_visible_size_and_fits_the_current_desktop",
            ])
            .env("GITGUI_WINDOW_SIZE_TEST", "1")
            .env("GITGUI_DATA_DIR", dir.path())
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stdout)
        );
        return;
    }

    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, None, None);
    let initial = window::viewport(app.prefs.window_size);
    assert_eq!(initial.inner_size, Some(screenshot::WINDOW_SIZE.into()));
    app.prefs.zoom = 1.25;
    ctx.set_zoom_factor(app.prefs.zoom);
    let _ = ctx.run(RawInput::default(), |_| {});
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(800., 480.))),
        ..Default::default()
    };
    app.raw_input_hook(&ctx, &mut input);
    input
        .viewports
        .get_mut(&ViewportId::ROOT)
        .unwrap()
        .minimized = Some(true);
    input.screen_rect = Some(Rect::ZERO);
    app.raw_input_hook(&ctx, &mut input);
    app.on_exit(None);

    let ctx = egui::Context::default();
    let mut restored = Workspace::new(&ctx, None, None);
    let saved = window::viewport(restored.prefs.window_size)
        .inner_size
        .unwrap();
    assert_eq!(saved, vec2(1000., 600.));
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), saved)),
        ..Default::default()
    };
    let view = input.viewports.get_mut(&ViewportId::ROOT).unwrap();
    view.native_pixels_per_point = Some(2.);
    view.monitor_size = Some(vec2(700., 900.));
    view.inner_rect = input.screen_rect;
    view.outer_rect = Some(Rect::from_min_size(pos2(40., 200.), saved + vec2(8., 28.)));
    restored.initial_work_area_pixels =
        Some(Rect::from_min_size(pos2(40., 120.), vec2(1360., 1700.)));
    restored.raw_input_hook(&ctx, &mut input);
    let out = ctx.run(input, |_| {});
    let commands = &out.viewport_output[&ViewportId::ROOT].commands;
    assert!(commands.contains(&ViewportCommand::InnerSize(vec2(672., 600.) / 1.25)));
    assert!(commands.contains(&ViewportCommand::MinInnerSize(vec2(672., 470.) / 1.25)));
    assert!(commands.contains(&ViewportCommand::OuterPosition(pos2(20., 200.) / 1.25)));
    assert_eq!(restored.prefs.window_size, Some([672., 600.]));
    assert_eq!(workspace::Prefs::load(true).window_size, None);
}

fn init(p: &Path) {
    git(p, &["init", "-b", "main"]).unwrap();
    for (k, v) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgSign", "false"),
        ("tag.gpgSign", "false"),
    ] {
        git(p, &["config", k, v]).unwrap();
    }
}
fn change(p: &Path, f: &str, text: &str, msg: &str) {
    fs::write(p.join(f), text).unwrap();
    git(p, &["add", "--", f]).unwrap();
    git(p, &["commit", "-m", msg]).unwrap();
}
fn form(a: Action, v: &[&str]) -> Form {
    let mut fields = [String::new(), String::new(), String::new()];
    for (i, value) in v.iter().enumerate() {
        fields[i] = value.to_string();
    }
    Form {
        action: a,
        values: fields,
        mode: 0,
        flag: false,
    }
}
fn action(root: &Path, a: Action, v: &[&str]) -> Result<String> {
    form(a, v).run(root).map(|d| d.text)
}
fn wait_for_job(app: &mut Workspace) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while app.busy() {
        assert!(
            std::time::Instant::now() < deadline,
            "Git operation timed out"
        );
        app.poll_jobs();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn https_credentials_prompt_resumes_or_cancels_the_waiting_fetch() {
    let tmp = temp();
    let root = tmp.path().join("client");
    let server = tmp.path().join("server");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&server).unwrap();
    let root = root.as_path();
    init(root);
    init(&server);
    change(&server, "file", "content", "Remote commit");
    // Run Git's HTTPS credential exchange and serve a real fetch without a network or keychain.
    git(root, &["config", "credential.helper", ""]).unwrap();
    git(root, &["config", "protocol.ext.allow", "always"]).unwrap();
    let remote = "ext::sh .git/test-login %S";
    git(root, &["remote", "add", "origin", remote]).unwrap();
    let token = "test $'&= token";
    fs::write(root.join(".git/test-login"), format!(
        "set -eu\nreply=$(printf 'protocol=https\\nhost=login.example.invalid:8443\\n\\n' | git credential fill)\n\
         printf '%s\\n' \"$reply\" | grep -Fxq username=demo\n\
         printf '%s\\n' \"$reply\" | grep -Fxq {}\nexec \"$1\" {}\n",
        git::shell_quote(&format!("password={token}")), git::shell_quote(&server.to_string_lossy())
    )).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("preview.png")));
    for cancel in [false, true] {
        if cancel {
            git(root, &["config", "credential.username", "demo"]).unwrap();
            change(&server, "second", "content", "Next remote commit");
        }
        app.transfer(Action::Fetch);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while find_label(
            &frame(&mut app, &ctx, vec![]),
            ctx.screen_rect(),
            "Sign in to https://login.example.invalid:8443",
        )
        .is_none()
        {
            assert!(
                app.busy() && std::time::Instant::now() < deadline,
                "Missing HTTPS prompt"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        if cancel {
            assert!(ctx.memory(|m| m.has_focus("https-password".into())));
            send_key(&mut app, &ctx, egui::Key::Escape, egui::Modifiers::NONE);
        } else {
            assert!(ctx.memory(|m| m.has_focus("https-username".into())));
            frame(&mut app, &ctx, vec![egui::Event::Text("demo".into())]);
            frame(
                &mut app,
                &ctx,
                vec![egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
            assert!(ctx.memory(|m| m.has_focus("https-password".into())));
            let output = frame(&mut app, &ctx, vec![egui::Event::Text(token.into())]);
            assert!(!output
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.text().contains(token))));
            if let Some(path) = std::env::var_os("GITGUI_SIGN_IN_SCREENSHOT") {
                let preview = egui::Context::default();
                paint::configure(&preview);
                screenshot::render_workspace(
                    Path::new(&path),
                    &preview,
                    &mut app,
                    Default::default(),
                )
                .unwrap();
            }
            click_label(&mut app, &ctx, "Sign in");
        }
        wait_for_job(&mut app);
        let entry = app.logs.last().unwrap();
        assert_eq!(
            entry.error_summary.is_some(),
            cancel,
            "{}",
            entry.details.text
        );
        assert!(!entry.details.text.contains(token));
        assert_eq!(
            git(root, &["log", "-1", "--format=%s", "origin/main"]).unwrap(),
            "Remote commit"
        );
        assert_eq!(git(root, &["remote", "get-url", "origin"]).unwrap(), remote);
    }

    git(
        root,
        &[
            "config",
            "--add",
            "credential.helper",
            "store --file=.git/test-credentials",
        ],
    )
    .unwrap();
    git::execute(root, &["credential", "approve"], Some(
        format!("protocol=https\nhost=login.example.invalid:8443\nusername=demo\npassword={token}\n\n").as_bytes()
    )).unwrap();
    app.transfer(Action::Fetch);
    wait_for_job(&mut app);
    assert_eq!(
        git(root, &["log", "-1", "--format=%s", "origin/main"]).unwrap(),
        "Next remote commit"
    );
}

#[test]
fn interface_uses_open_sans_and_code_stays_monospaced() {
    let ctx = egui::Context::default();
    paint::configure(&ctx);
    let _ = ctx.run(Default::default(), |ctx| {
        ctx.fonts(|fonts| {
            let ui = paint::font(13.);
            let code = paint::mono(13.);
            assert!(fonts.glyph_width(&ui, 'W') > fonts.glyph_width(&ui, 'i'));
            assert!(fonts.has_glyphs(&ui, "↑↓"));
            assert_eq!(fonts.glyph_width(&code, 'W'), fonts.glyph_width(&code, 'i'));
            let fonts = fonts.lock();
            let definitions = fonts.fonts.definitions();
            assert_eq!(definitions.families[&ui.family][0], "Open Sans");
            let section = &definitions.families[&paint::section_font(12.).family][0];
            let face = ttf_parser::Face::parse(&definitions.font_data[section].font, 0).unwrap();
            assert_eq!(face.weight().to_number(), 600);
            assert_eq!(
                definitions.families[&paint::bold_font(13.).family][0],
                "Open Sans Bold"
            );
            #[cfg(target_os = "macos")]
            if Path::new("/System/Library/Fonts/Monaco.ttf").is_file() {
                assert_eq!(definitions.families[&code.family][0], "Monaco");
            }
        });
    });
}

#[test]
fn graph_pages_follow_the_scroll_and_keep_the_original_revision_order() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    let mut stream = String::new();
    for n in 1..=2_217 {
        use std::fmt::Write;
        let message = format!("Change {n}");
        writeln!(stream, "commit refs/heads/main\ncommitter Test <test@example.invalid> {} +0000\ndata {}\n{message}\n", 1_700_000_000 + n, message.len()).unwrap();
    }
    crate::git::execute(root, &["fast-import", "--quiet"], Some(stream.as_bytes())).unwrap();
    let expected = crate::git::lines(root, &["rev-list", "--topo-order", "--all", "HEAD"]);
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    frame(&mut app, &ctx, vec![]);
    assert_eq!(app.repo.commits.len(), 2_000);
    assert!(app.repo.more);
    let selected = app.selected.clone();
    // A ref moves after the first page, before the next repository refresh.
    git(root, &["commit", "--allow-empty", "-m", "New tip"]).unwrap();
    for end in [2_200, 2_217] {
        app.jump = Some(app.repo.commits.last().unwrap().id.clone());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.repo.commits.len() < end {
            frame(&mut app, &ctx, vec![]);
            assert!(
                std::time::Instant::now() < deadline,
                "Scrolling should load the next page"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(app.repo.commits.len(), end);
        assert_eq!(app.repo.graph.len(), end);
        assert!(app.repo.commits.iter().map(|c| &c.id).eq(&expected[..end]));
        assert_eq!(app.selected, selected);
    }
    assert!(!app.repo.more);
    app.open(root, workspace::OpenIn::CurrentTab);
    assert_eq!(app.repo.commits.len(), 2_000);
    assert_eq!(app.repo.commits[0].subject, "New tip");
    app.follow_commit(&expected[2_050]);
    assert_eq!(app.selected, expected[2_050]);
    assert_eq!(app.repo.commits.len(), 2_200);
    app.search = Some("Change 1".into());
    app.search_full_history();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.repo.more {
        frame(&mut app, &ctx, vec![]);
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(app.repo.commits.last().unwrap().subject, "Change 1");
    app.open(root, workspace::OpenIn::CurrentTab);
    press_with_modifiers(
        &mut app,
        &ctx,
        egui::Key::ArrowDown,
        egui::Modifiers::COMMAND,
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while &app.selected != expected.last().unwrap() {
        frame(&mut app, &ctx, vec![]);
        assert!(
            std::time::Instant::now() < deadline,
            "The shortcut should reach the oldest commit"
        );
        std::thread::yield_now();
    }
}

#[test]
fn switching_tabs_fetches_the_selected_repository_on_every_visit() {
    use std::time::{Duration, Instant};
    use workspace::OpenIn;
    let tmp = temp();
    let [upstream, one, two] =
        ["upstream", "first-repo", "second-repo"].map(|p| tmp.path().join(p));
    fs::create_dir(&upstream).unwrap();
    init(&upstream);
    change(&upstream, "file", "one", "first");
    for name in ["first-repo", "second-repo"] {
        git(tmp.path(), &["clone", "upstream", name]).unwrap();
    }
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(one.clone()), Some(tmp.path().join("frame.png")));
    let head = app.repo.head.clone();
    app.draft.title = "unfinished".into();
    app.open(&two, OpenIn::NewTab);
    app.shot = None; // Use normal background jobs with the isolated preview store.
    fs::write(one.join("file"), "local edit").unwrap();

    let wait_for_graph = |app: &mut Workspace, root: &Path| {
        let tip = git(&upstream, &["rev-parse", "main"]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !app
            .repo
            .refs
            .iter()
            .any(|r| r.label == "origin/main" && r.id == tip)
        {
            assert!(!app.busy());
            assert!(
                Instant::now() < deadline,
                "Missing remote update in {root:?}"
            );
            app.poll_jobs();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(app.repo.root, root.canonicalize().unwrap());
        assert_eq!(app.repo.head, head);
        assert!(app.repo.commit(&tip).is_some());
    };
    change(&upstream, "file", "two", "second");
    click_label(&mut app, &ctx, "first-repo");
    wait_for_graph(&mut app, &one);
    assert_eq!(git(&two, &["rev-parse", "origin/main"]).unwrap(), head);
    change(&upstream, "file", "three", "third");
    press_with_modifiers(&mut app, &ctx, egui::Key::Tab, egui::Modifiers::CTRL);
    wait_for_graph(&mut app, &two);

    // Switch away and back before the UI consumes the previous fetch result.
    app.open(&one, OpenIn::CurrentTab);
    let third = git(&upstream, &["rev-parse", "main"]).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while git(&one, &["rev-parse", "origin/main"]).unwrap() != third {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    change(&upstream, "file", "four", "fourth");
    app.open(&two, OpenIn::CurrentTab);
    app.open(&one, OpenIn::CurrentTab);
    wait_for_graph(&mut app, &one);
    assert_eq!(fs::read(one.join("file")).unwrap(), b"local edit");
    assert_eq!(app.draft.title, "unfinished");
    assert!(app.dialog.is_none() && app.error.is_none());
}

#[test]
fn minute_fetch_prunes_all_remotes_and_preserves_the_checkout() {
    use std::time::{Duration, Instant};
    let tmp = temp();
    let upstream = tmp.path().join("upstream");
    let local = tmp.path().join("local");
    fs::create_dir(&upstream).unwrap();
    init(&upstream);
    change(&upstream, "file", "one", "first");
    git(&upstream, &["branch", "retired"]).unwrap();
    git(tmp.path(), &["clone", "upstream", "local"]).unwrap();
    git(&local, &["branch", "retired"]).unwrap();
    git(
        &local,
        &["remote", "add", "mirror", upstream.to_str().unwrap()],
    )
    .unwrap();
    git(&local, &["fetch", "mirror"]).unwrap();
    let fetch_head = fs::read(local.join(".git/FETCH_HEAD")).unwrap();
    fs::write(local.join("file"), "local edit").unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(
        &ctx,
        Some(local.clone()),
        Some(tmp.path().join("frame.png")),
    );
    let start = Instant::now();
    let head = app.repo.head.clone();
    git(&upstream, &["branch", "-d", "retired"]).unwrap();
    change(&upstream, "file", "two", "second");
    app.draft.title = "unfinished".into();
    app.poll_auto_fetch(start + Duration::from_secs(59));
    for remote in ["origin", "mirror"] {
        assert!(git(
            &local,
            &["rev-parse", "--verify", &format!("{remote}/retired")]
        )
        .is_ok());
    }
    for (second, message) in [(60, "second"), (120, "third")] {
        let when = start + Duration::from_secs(second);
        let tip = git(&upstream, &["rev-parse", "main"]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !["origin/main", "mirror/main"].iter().all(|name| {
            app.repo
                .refs
                .iter()
                .any(|r| r.label == *name && r.id == tip)
        }) {
            app.poll_auto_fetch(when);
            assert!(!app.busy());
            app.poll_jobs();
            assert!(
                Instant::now() < deadline,
                "Auto-fetch should refresh both remotes"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(app.repo.commit(&tip).unwrap().subject, message);
        if second == 60 {
            change(&upstream, "file", "three", "third");
            app.poll_auto_fetch(start + Duration::from_secs(119));
            assert_eq!(git(&local, &["rev-parse", "origin/main"]).unwrap(), tip);
        }
    }
    assert!(app.repo.refs.iter().all(|r| !r.label.ends_with("/retired")));
    assert_eq!(
        git(&local, &["rev-parse", "refs/heads/retired"]).unwrap(),
        head
    );
    assert_eq!(app.repo.head, head);
    assert_eq!(fs::read(local.join(".git/FETCH_HEAD")).unwrap(), fetch_head);
    assert_eq!(fs::read(local.join("file")).unwrap(), b"local edit");
    assert_eq!(app.draft.title, "unfinished");
    assert!(app.dialog.is_none() && app.error.is_none());
}
#[test]
fn staged_tree_and_undo_on_unborn_branch() {
    let tmp = temp();
    let p = tmp.path();
    init(p);
    assert!(Repo::read(p, 100).unwrap().commits.is_empty());
    fs::write(p.join("a file"), "one\n").unwrap();
    let r = Repo::read(p, 50).unwrap();
    assert_eq!(r.changes[0].x, '?');
    let (_, undo) = crate::git::tracked(p, "stage", RecordKind::Index, || {
        crate::git::execute(p, &r.stage_args(&r.changes[0], true), None).map(|_| String::new())
    })
    .unwrap();
    let undo = undo.unwrap();
    assert_eq!(git(p, &["show", ":a file"]).unwrap(), "one");
    undo.apply(p, false, false).unwrap();
    assert!(git(p, &["show", ":a file"]).is_err());
    undo.apply(p, true, false).unwrap();
    let (_, u) = crate::git::tracked(p, "commit", RecordKind::Soft, || {
        git(p, &["commit", "-m", "first"])
    })
    .unwrap();
    let u = u.unwrap();
    let id = git(p, &["rev-parse", "HEAD"]).unwrap();
    u.apply(p, false, false).unwrap();
    assert!(git(p, &["rev-parse", "--verify", "HEAD"]).is_err());
    u.apply(p, true, false).unwrap();
    assert_eq!(id, git(p, &["rev-parse", "HEAD"]).unwrap());
    assert_eq!(
        crate::git::changed_at(p, &Repo::read(p, 2).unwrap().commits[0]).unwrap()[0].path,
        Path::new("a file")
    );
}
#[test]
fn partial_index_round_trip_and_stale_selection() {
    let tmp = temp();
    let p = tmp.path();
    init(p);
    change(p, "file", "alpha\nbeta\ngamma\n", "base");
    fs::write(p.join("file"), "alpha\nONE\nbeta\nTWO\ngamma\n").unwrap();
    let file = Repo::read(p, 30).unwrap().changes[0].clone();
    let mut diff = Diff::load(p, file.clone(), Side::Work).unwrap();
    diff.selected
        .insert(diff.lines.iter().position(|s| s == "+ONE").unwrap());
    diff.apply(p).unwrap();
    assert_eq!(
        git(p, &["show", ":file"]).unwrap(),
        "alpha\nONE\nbeta\ngamma"
    );
    assert!(diff.apply(p).is_err());
    let mut reverse = Diff::load(p, file, Side::Index).unwrap();
    reverse
        .selected
        .insert(reverse.lines.iter().position(|s| s == "+ONE").unwrap());
    reverse.apply(p).unwrap();
    assert_eq!(git(p, &["show", ":file"]).unwrap(), "alpha\nbeta\ngamma");
    assert!(fs::read_to_string(p.join("file")).unwrap().contains("TWO"));
    fs::write(p.join("a [new].md"), "first\nsecond\nthird\n").unwrap();
    let new = Repo::read(p, 30)
        .unwrap()
        .changes
        .into_iter()
        .find(|f| f.x == '?')
        .unwrap();
    let mut d = Diff::load(p, new.clone(), Side::Work).unwrap();
    d.selected
        .insert(d.lines.iter().position(|s| s == "+second").unwrap());
    d.apply(p).unwrap();
    assert_eq!(git(p, &["show", ":a [new].md"]).unwrap(), "second");
    git(p, &["add", "--", "a [new].md"]).unwrap();
    let mut u = Diff::load(p, new, Side::Index).unwrap();
    u.selected
        .insert(u.lines.iter().position(|s| s == "+second").unwrap());
    u.apply(p).unwrap();
    assert_eq!(git(p, &["show", ":a [new].md"]).unwrap(), "first\nthird");
}
#[test]
fn refs_worktrees_stash_clone_and_transfers() {
    let tmp = temp();
    let p = tmp.path().join("repo");
    form(Action::Init, &[p.to_str().unwrap()])
        .run(tmp.path())
        .unwrap();
    assert_eq!(git(&p, &["branch", "--show-current"]).unwrap(), "main");
    assert_eq!(Action::Init.spec().fields.len(), 1);
    assert!(Action::Fetch.spec().flag.is_empty());
    init(&p);
    change(&p, "a", "base", "one");
    let mut branch = form(Action::Branch, &["feature", "HEAD"]);
    branch.flag = true;
    let (_, u) = crate::git::tracked(&p, "create", branch.kind(), || {
        branch.run(&p).map(|r| r.text)
    })
    .unwrap();
    let u = u.unwrap();
    assert_eq!(git(&p, &["branch", "--show-current"]).unwrap(), "feature");
    u.apply(&p, false, false).unwrap();
    assert!(git(&p, &["show-ref", "--verify", "refs/heads/feature"]).is_err());
    u.apply(&p, true, false).unwrap();
    change(&p, "new.txt", "new", "feature work");
    action(&p, Action::Tag, &["v1", "HEAD", "release"]).unwrap();
    action(&p, Action::Checkout, &["main"]).unwrap();
    action(&p, Action::Merge, &["feature"]).unwrap();
    fs::write(p.join("new.txt"), "pending").unwrap();
    action(&p, Action::Stash, &["checkpoint"]).unwrap();
    assert_eq!(fs::read_to_string(p.join("new.txt")).unwrap(), "new");
    action(&p, Action::Pop, &["stash@{0}"]).unwrap();
    assert_eq!(fs::read_to_string(p.join("new.txt")).unwrap(), "pending");
    let tree = tmp.path().join("tree");
    action(
        &p,
        Action::Worktree,
        &[tree.to_str().unwrap(), "HEAD", "work"],
    )
    .unwrap();
    assert!(Repo::read(&p, 30).unwrap().worktrees.contains(&tree));
    action(&p, Action::RemoveWorktree, &[tree.to_str().unwrap()]).unwrap();
    let origin = tmp.path().join("origin.git");
    git(tmp.path(), &["init", "--bare", origin.to_str().unwrap()]).unwrap();
    action(&p, Action::AddRemote, &["origin", origin.to_str().unwrap()]).unwrap();
    assert!(git(&p, &["config", "--get", "remote.origin.pushurl"]).is_err());
    assert_eq!(
        git(&p, &["remote", "get-url", "--push", "origin"]).unwrap(),
        origin.to_str().unwrap()
    );
    action(&p, Action::Push, &["origin", "main"]).unwrap();
    git(&origin, &["symbolic-ref", "HEAD", "refs/heads/main"]).unwrap();
    let clone = tmp.path().join("clone");
    form(
        Action::Clone,
        &[origin.to_str().unwrap(), clone.to_str().unwrap()],
    )
    .run(&p)
    .unwrap();
    init(&clone);
    change(&clone, "later", "from mirror", "upstream change");
    action(&clone, Action::Push, &["origin", "main"]).unwrap();
    git(&p, &["update-ref", "refs/remotes/origin/stale", "HEAD"]).unwrap();
    git(&p, &["config", "remote.origin.prune", "false"]).unwrap();
    action(&p, Action::Fetch, &["origin"]).unwrap();
    assert!(git(&p, &["rev-parse", "--verify", "origin/stale"]).is_err());
    action(&p, Action::Pull, &["origin", "main"]).unwrap();
    assert!(p.join("later").is_file());
}

fn remote_field(ctx: &egui::Context, label: &str) -> egui::Rect {
    ctx.read_response(egui::Id::new(("add-remote", label)))
        .unwrap()
        .rect
}

fn fill_remote_field(app: &mut Workspace, ctx: &egui::Context, label: &str, value: &str) {
    // A centered egui window is positioned after its content has been measured.
    for _ in 0..3 {
        frame(app, ctx, vec![]);
    }
    let pos = remote_field(ctx, label).center();
    click(app, ctx, pos.x, pos.y);
    send_key(app, ctx, egui::Key::A, egui::Modifiers::COMMAND);
    if value.is_empty() {
        send_key(app, ctx, egui::Key::Backspace, egui::Modifiers::NONE);
    } else {
        frame(app, ctx, vec![egui::Event::Text(value.into())]);
    }
    let Some(workspace::Dialog::Remote(f)) = &app.dialog else {
        panic!("Closed while entering {label}")
    };
    let actual = match label {
        "Name" => &f.target.values[0],
        "Branch name" => &f.target.values[1],
        "Push URL" => &f.push_url,
        _ => &f.pull_url,
    };
    assert_eq!(
        actual,
        value,
        "{label} at {pos:?}, current {:?}, focus {:?}",
        remote_field(ctx, label),
        ctx.memory(|m| m.focused())
    );
}

#[test]
fn first_push_uses_the_push_url_for_pull_and_publishes_the_named_branch() {
    let tmp = temp();
    let local = tmp.path().join("work");
    fs::create_dir(&local).unwrap();
    init(&local);
    change(&local, "notes", "ready", "First revision");
    let dest = tmp.path().join("mirror.git");
    git(tmp.path(), &["init", "--bare", "mirror.git"]).unwrap();
    git(
        &local,
        &["push", "../mirror.git", "HEAD:refs/heads/already-there"],
    )
    .unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(
        &ctx,
        Some(local.clone()),
        Some(tmp.path().join("frame.png")),
    );
    click_toolbar(&mut app, &ctx, "push");
    click_label(&mut app, &ctx, "Yes");
    assert!(matches!(&app.dialog, Some(workspace::Dialog::Remote(f))
        if f.push_after && f.target.values == ["origin", "main", "refs/heads/main"]));
    let url = "../mirror.git";
    fill_remote_field(&mut app, &ctx, "Push URL", "../old.git");
    let pull = remote_field(&ctx, "Pull URL");
    assert!(find_label(&frame(&mut app, &ctx, vec![]), pull, "../old.git").is_some());
    fill_remote_field(&mut app, &ctx, "Pull URL", "../read.git");
    fill_remote_field(&mut app, &ctx, "Push URL", url);
    assert!(find_label(&frame(&mut app, &ctx, vec![]), pull, "../read.git").is_some());
    fill_remote_field(&mut app, &ctx, "Pull URL", "");
    assert!(find_label(&frame(&mut app, &ctx, vec![]), pull, url).is_some());
    assert!(matches!(&app.dialog, Some(workspace::Dialog::Remote(f)) if f.pull_url.is_empty()));
    fill_remote_field(&mut app, &ctx, "Branch name", "bad:branch");
    send_key(&mut app, &ctx, egui::Key::Enter, egui::Modifiers::NONE);
    assert!(app.error.is_some() && git(&local, &["remote"]).unwrap().is_empty());
    fill_remote_field(&mut app, &ctx, "Branch name", "publish/docs");
    click_label(&mut app, &ctx, "Add Remote and Push");
    wait_for_job(&mut app);
    assert!(app.dialog.is_none());
    assert!(app
        .repo
        .refs
        .iter()
        .any(|r| r.full == "refs/remotes/origin/already-there"));
    assert_eq!(git(&local, &["remote", "get-url", "origin"]).unwrap(), url);
    assert_eq!(
        git(&local, &["remote", "get-url", "--push", "origin"]).unwrap(),
        url
    );
    assert!(git(&local, &["config", "--get", "remote.origin.pushurl"]).is_err());
    assert_eq!(
        git(&dest, &["rev-parse", "publish/docs"]).unwrap(),
        app.repo.head
    );
    assert_eq!(
        git(&local, &["rev-parse", "--abbrev-ref", "@{u}"]).unwrap(),
        "origin/publish/docs"
    );

    app.form(Action::AddRemote, None);
    assert!(matches!(&app.dialog, Some(workspace::Dialog::Remote(f))
        if !f.push_after && f.target.values[1].is_empty()));
    frame(&mut app, &ctx, vec![]);
    fill_remote_field(&mut app, &ctx, "Name", "backup");
    fill_remote_field(&mut app, &ctx, "Push URL", "../backup.git");
    send_key(&mut app, &ctx, egui::Key::Enter, egui::Modifiers::NONE);
    wait_for_job(&mut app);
    assert!(app.dialog.is_none() && app.logs.last().unwrap().error_summary.is_some());
    assert!(app.logs.last().unwrap().header.text.ends_with("Fetch"));
    assert_eq!(
        git(&local, &["remote", "get-url", "backup"]).unwrap(),
        "../backup.git"
    );
    assert_eq!(
        git(&local, &["rev-parse", "--abbrev-ref", "@{u}"]).unwrap(),
        "origin/publish/docs"
    );
}

#[test]
fn first_push_retries_the_selected_local_branch_after_creating_the_remote() {
    let tmp = temp();
    let local = tmp.path().join("work");
    fs::create_dir(&local).unwrap();
    init(&local);
    change(&local, "notes", "topic content", "Topic tip");
    git(&local, &["branch", "topic"]).unwrap();
    change(&local, "notes", "main content", "Main tip");
    let ctx = egui::Context::default();
    let mut app = Workspace::new(
        &ctx,
        Some(local.clone()),
        Some(tmp.path().join("frame.png")),
    );
    app.transfer_from(Action::Push, Some("refs/heads/topic"));
    click_label(&mut app, &ctx, "Yes");
    frame(&mut app, &ctx, vec![]);
    fill_remote_field(&mut app, &ctx, "Push URL", "../offline.git");
    fill_remote_field(&mut app, &ctx, "Branch name", "release");
    click_label(&mut app, &ctx, "Add Remote and Push");
    wait_for_job(&mut app);
    assert_eq!(git(&local, &["remote"]).unwrap(), "origin");
    assert!(matches!(&app.dialog, Some(workspace::Dialog::Form(f))
        if f.action == Action::Push && f.values == ["origin", "release", "refs/heads/topic"]));
    git(tmp.path(), &["init", "--bare", "offline.git"]).unwrap();
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let view = frame(&mut app, &ctx, vec![]);
    let mut buttons = ctx.memory(|m| m.area_rect("main-dialog").unwrap());
    buttons.min.y = label_position(&view, buttons, "Set upstream branch").y;
    let button = label_position(&view, buttons, "Push");
    click(&mut app, &ctx, button.x, button.y);
    wait_for_job(&mut app);
    assert_eq!(
        git(&tmp.path().join("offline.git"), &["show", "release:notes"]).unwrap(),
        "topic content"
    );
    assert_eq!(
        git(&local, &["config", "branch.topic.merge"]).unwrap(),
        "refs/heads/release"
    );
    assert_eq!(git(&local, &["branch", "--show-current"]).unwrap(), "main");
}

#[test]
fn add_remote_from_sidebar_pulls_and_pushes_to_separate_repositories() {
    let tmp = temp();
    let local = tmp.path().join("work");
    let source = tmp.path().join("pull source");
    let destination = tmp.path().join("push target.git");
    for path in [&local, &source] {
        fs::create_dir(path).unwrap();
        init(path);
    }
    change(&source, "notes", "from upstream", "First revision");
    git(&source, &["branch", "-m", "release/docs"]).unwrap();
    git(tmp.path(), &["init", "--bare", "push target.git"]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(
        &ctx,
        Some(local.clone()),
        Some(tmp.path().join("frame.png")),
    );
    let drawn = frame(&mut app, &ctx, vec![]);
    let y = label_position(&drawn, egui::Rect::EVERYTHING, "REMOTE").y;
    let x = app.prefs.left_width.unwrap() - 14.;
    click(&mut app, &ctx, x, y);
    assert!(
        matches!(&app.dialog, Some(workspace::Dialog::Remote(f)) if !f.push_after),
        "Open from Remote header at {x}, {y}"
    );
    assert!(ctx.memory(|m| m.has_focus(egui::Id::new(("add-remote", "Name")))));
    fill_remote_field(&mut app, &ctx, "Name", "upstream");
    fill_remote_field(&mut app, &ctx, "Branch name", "release/docs");
    let input_width = remote_field(&ctx, "Name").width();
    for label in ["Push URL", "Pull URL"] {
        assert_eq!(remote_field(&ctx, label).width(), input_width, "{label}");
    }
    let pull = "../pull source";
    let push = "../push target.git";
    fill_remote_field(&mut app, &ctx, "Pull URL", pull);
    let push_rect = remote_field(&ctx, "Push URL");
    assert!(find_label(&frame(&mut app, &ctx, vec![]), push_rect, pull).is_some());
    fill_remote_field(&mut app, &ctx, "Push URL", push);
    if let Some(path) = std::env::var_os("GITGUI_ADD_REMOTE_SCREENSHOT") {
        let ctx = egui::Context::default();
        let path = PathBuf::from(path);
        let mut preview = Workspace::new(&ctx, Some(local.clone()), Some(path.clone()));
        preview.form(Action::AddRemote, None);
        let Some(workspace::Dialog::Remote(remote)) = &mut preview.dialog else {
            panic!()
        };
        remote.target.values[0] = "upstream".into();
        remote.target.values[1] = "main".into();
        remote.push_url = "git@example.org:team/atlas-guide.git".into();
        screenshot::render_workspace(&path, &ctx, &mut preview, Default::default()).unwrap();
    }

    let lock = local.join(".git/config.lock");
    fs::write(&lock, "").unwrap();
    send_key(&mut app, &ctx, egui::Key::Enter, egui::Modifiers::NONE);
    wait_for_job(&mut app);
    assert!(app.error.is_some() && git(&local, &["remote"]).unwrap().is_empty());
    assert!(
        matches!(&app.dialog, Some(workspace::Dialog::Remote(f)) if f.target.values == ["upstream", "release/docs", "refs/heads/main"] && f.pull_url == pull && f.push_url == push)
    );
    fs::remove_file(lock).unwrap();
    let below_inputs = egui::Rect::from_min_max(push_rect.left_bottom(), egui::pos2(1251., 800.));
    let button = label_position(&frame(&mut app, &ctx, vec![]), below_inputs, "Add Remote");
    click(&mut app, &ctx, button.x, button.y);
    wait_for_job(&mut app);
    assert!(app.dialog.is_none());
    assert_eq!(app.repo.remotes, ["upstream"]);
    assert!(app
        .repo
        .refs
        .iter()
        .any(|r| r.label == "upstream/release/docs"));
    assert!(app.repo.head.is_empty() && !local.join("notes").exists());
    assert!(git(&destination, &["for-each-ref"]).unwrap().is_empty());
    assert_eq!(
        git(&local, &["config", "branch.main.merge"]).unwrap(),
        "refs/heads/release/docs"
    );
    assert_eq!(
        git(&local, &["config", "branch.main.remote"]).unwrap(),
        "upstream"
    );
    assert!(action(&local, Action::AddRemote, &["upstream", push, pull]).is_err());
    assert_eq!(
        git(&local, &["remote", "get-url", "upstream"]).unwrap(),
        pull
    );
    assert_eq!(
        git(&local, &["remote", "get-url", "--push", "upstream"]).unwrap(),
        push
    );

    click_toolbar(&mut app, &ctx, "pull");
    wait_for_job(&mut app);
    assert_eq!(
        fs::read_to_string(local.join("notes")).unwrap(),
        "from upstream"
    );
    change(&local, "notes", "to destination", "Local revision");
    app.refresh(false);
    app.transfer(Action::Push);
    wait_for_job(&mut app);
    assert_eq!(
        git(&destination, &["show", "release/docs:notes"]).unwrap(),
        "to destination"
    );
    assert_eq!(
        git(&source, &["show", "release/docs:notes"]).unwrap(),
        "from upstream"
    );
}

#[test]
fn checkout_updates_nested_submodules_and_reports_local_edits_separately() {
    let tmp = temp();
    let leaf = tmp.path().join("leaf");
    let module = tmp.path().join("module");
    let root = tmp.path().join("parent");
    for path in [&leaf, &module, &root] {
        fs::create_dir(path).unwrap();
        init(path);
    }
    change(&leaf, "file", "old", "first leaf");
    let leaf_old = git(&leaf, &["rev-parse", "HEAD"]).unwrap();
    change(&leaf, "file", "new", "second leaf");
    let leaf_new = git(&leaf, &["rev-parse", "HEAD"]).unwrap();
    action(
        &module,
        Action::Submodule,
        &[leaf.to_str().unwrap(), "nested"],
    )
    .unwrap();
    git(&module.join("nested"), &["checkout", &leaf_old]).unwrap();
    git(&module, &["add", "nested"]).unwrap();
    git(&module, &["commit", "-m", "old nested pin"]).unwrap();
    let module_old = git(&module, &["rev-parse", "HEAD"]).unwrap();
    git(&module.join("nested"), &["checkout", &leaf_new]).unwrap();
    git(&module, &["commit", "-am", "new nested pin"]).unwrap();
    action(&root, Action::Submodule, &[module.to_str().unwrap(), "lib"]).unwrap();
    git(&root, &["commit", "-m", "new modules"]).unwrap();
    git(&root, &["switch", "-c", "previous"]).unwrap();
    let lib = root.join("lib");
    let nested = lib.join("nested");
    git(&lib, &["checkout", &module_old]).unwrap();
    git(&root, &["commit", "-am", "old modules"]).unwrap();
    // Cache the local test sources, then leave the submodules uninitialized.
    git(
        &root,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "update",
            "--init",
            "--recursive",
        ],
    )
    .unwrap();
    git(&root, &["submodule", "deinit", "-f", "--all"]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.clone()), Some(tmp.path().join("frame.png")));
    app.form(Action::Checkout, Some("main"));
    wait_for_job(&mut app);
    assert_eq!(app.repo.branch, "main");
    assert_eq!(git(&nested, &["rev-parse", "HEAD"]).unwrap(), leaf_new);
    assert!(app.error.is_none());
    app.undo_redo(false);
    wait_for_job(&mut app);
    assert_eq!(app.repo.branch, "previous");
    assert_eq!(git(&nested, &["rev-parse", "HEAD"]).unwrap(), leaf_old);
    fs::write(nested.join("file"), "keep my edits").unwrap();
    app.form(Action::Checkout, Some("main"));
    wait_for_job(&mut app);
    assert_eq!(app.repo.branch, "main");
    assert_eq!(fs::read(nested.join("file")).unwrap(), b"keep my edits");
    assert!(app.logs[app.error.unwrap()]
        .header
        .text
        .contains("Update submodules"));
    assert_eq!(app.undo.last().unwrap().title, "Check out");
}
#[test]
fn conflict_index_and_revision_operations() {
    let tmp = temp();
    let p = tmp.path();
    init(p);
    change(p, "a", "one\n", "root");
    git(p, &["switch", "-c", "feature"]).unwrap();
    change(p, "a", "two\n", "feature");
    git(p, &["switch", "main"]).unwrap();
    change(p, "a", "three\n", "main");
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(p.into()), Some(p.join("frame.png")));
    app.prefs.right = false;
    app.draft.title = "My next commit".into();
    app.form(Action::Merge, Some("refs/heads/feature"));
    wait_for_job(&mut app);
    assert_eq!(app.repo.op, "merge");
    assert_eq!(app.draft.title, "Merge branch 'feature'");
    assert!(app.draft.body.is_empty());
    assert!(app.repo.changes[0].conflict());
    assert!(app.selected.is_empty() && app.prefs.right);
    assert!(app.dialog.is_none() && app.error.is_some());
    assert!(app.logs[app.error.unwrap()]
        .details
        .text
        .contains("CONFLICT"));
    assert_eq!(diff::blob(p, ":2", Path::new("a")).unwrap(), b"three\n");
    assert_eq!(diff::blob(p, ":3", Path::new("a")).unwrap(), b"two\n");
    assert!(git(p, &["commit", "-m", "blocked"]).is_err());
    let before = git(p, &["ls-files", "--stage", "-z"]).unwrap();
    app.draft.title = "resolved".into();
    app.commit(true);
    wait_for_job(&mut app);
    assert!(
        app.error.is_some(),
        "commit all must reject unresolved conflicts"
    );
    assert_eq!(git(p, &["ls-files", "--stage", "-z"]).unwrap(), before);
    assert_eq!(git(p, &["log", "-1", "--format=%s"]).unwrap(), "main");
    assert_eq!(app.draft.title, "resolved");
    app.error = None;
    app.resolve("a".into());
    click_label(&mut app, &ctx, "one\n");
    frame(
        &mut app,
        &ctx,
        vec![
            egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            },
            egui::Event::Text("both\n".into()),
        ],
    );
    click_label(&mut app, &ctx, "Save and stage result");
    wait_for_job(&mut app);
    assert_eq!(git::execute(p, &["show", ":a"], None).unwrap(), b"both\n");
    app.commit(true);
    wait_for_job(&mut app);
    assert!(app.error.is_none(), "{:?}", app.error);
    let merge = git(p, &["rev-parse", "HEAD"]).unwrap();
    assert_eq!(git(p, &["log", "-1", "--format=%s"]).unwrap(), "resolved");
    assert_eq!(app.draft.title, "My next commit");
    let patch = p.join("merge.patch");
    action(p, Action::ExportPatch, &[patch.to_str().unwrap(), &merge]).unwrap();
    let exported = fs::read_to_string(patch).unwrap();
    assert!(exported.starts_with(&format!("From {merge} ")));
    assert!(exported.contains("-three\n+both\n"));
    assert!(action(p, Action::Revert, &[&merge, ""]).is_err());
    action(p, Action::Revert, &[&merge, "1"]).unwrap();
    assert_eq!(
        git(p, &["log", "-1", "--format=%s"]).unwrap(),
        "Revert \"resolved\""
    );
    assert_eq!(fs::read_to_string(p.join("a")).unwrap(), "three\n");
    let base = git(p, &["rev-parse", "HEAD"]).unwrap();
    git(p, &["switch", "-c", "source"]).unwrap();
    change(p, "b", "picked", "pick this");
    let pick = git(p, &["rev-parse", "HEAD"]).unwrap();
    git(p, &["switch", "main"]).unwrap();
    action(p, Action::Pick, &[&pick, ""]).unwrap();
    assert_eq!(fs::read_to_string(p.join("b")).unwrap(), "picked");
    let plan = rebase::Plan::load(p, Some(&base)).unwrap();
    assert_eq!(plan.rows.len(), 1);
    assert_eq!(plan.rows[0].message, "pick this");
}
#[test]
fn merge_screen_resolves_only_conflicts_and_commits_the_result() {
    let tmp = temp();
    let root = tmp.path().join("repo");
    fs::create_dir_all(root.join("docs")).unwrap();
    init(&root);
    for file in ["docs/a[1].txt", "second", "local"] {
        change(&root, file, "base\n", "Base");
    }
    git(&root, &["switch", "-c", "incoming"]).unwrap();
    for file in ["docs/a[1].txt", "second", "incoming-only"] {
        change(&root, file, "incoming\n", "Incoming");
    }
    let incoming = git(&root, &["rev-parse", "HEAD"]).unwrap();
    git(&root, &["switch", "main"]).unwrap();
    for file in ["docs/a[1].txt", "second"] {
        change(&root, file, "current\n", "Current");
    }
    let first_parent = git(&root, &["rev-parse", "HEAD"]).unwrap();
    let ctx = egui::Context::default();
    let shot = tmp.path().join("frame.png");
    let mut app = Workspace::new(&ctx, Some(root.clone()), Some(shot.clone()));
    app.prefs.right = false;
    assert!(git(&root, &["merge", "incoming"]).is_err());
    app.refresh(false);
    let message = app.draft.title.clone();
    assert!(message.starts_with("Merge branch 'incoming'"));
    assert!(app.selected.is_empty() && app.prefs.right);
    let output = frame(&mut app, &ctx, vec![]);
    for label in [
        "2 file conflicts were found when attempting to merge into main",
        "Merge conflicts detected",
        "Conflicted Files (2)",
        "Resolved Files (0)",
        "Abort Merge",
    ] {
        label_position(&output, egui::Rect::EVERYTHING, label);
    }
    click_label(&mut app, &ctx, "Tree");
    let tree = frame(&mut app, &ctx, vec![]);
    label_position(&tree, egui::Rect::EVERYTHING, "docs");
    assert!(folder_arrow(&tree, "Resolved Files (0)").is_none());
    click_folder_button(&mut app, &ctx, "Conflicted Files (2)", false);
    assert!(find_label(
        &frame(&mut app, &ctx, vec![]),
        egui::Rect::EVERYTHING,
        "a[1].txt"
    )
    .is_none());
    click_folder_button(&mut app, &ctx, "Conflicted Files (2)", true);
    click_label(&mut app, &ctx, "a[1].txt");
    assert!(
        matches!(&app.view, workspace::View::Conflict(f) if f.path == Path::new("docs/a[1].txt"))
    );
    click_label(&mut app, &ctx, "Use ours");
    click_label(&mut app, &ctx, "Save and stage result");
    wait_for_job(&mut app);
    assert!(app.error.is_none(), "{:?}", app.error);
    assert_eq!(app.repo.resolved_files, [Path::new("docs/a[1].txt")]);
    assert_eq!(
        fs::read_to_string(root.join("docs/a[1].txt")).unwrap(),
        "current\n"
    );
    assert!(matches!(app.view, workspace::View::Graph));

    let mut app = Workspace::new(&ctx, Some(root.clone()), Some(shot));
    let output = frame(&mut app, &ctx, vec![]);
    label_position(&output, egui::Rect::EVERYTHING, "Resolved Files (1)");
    fs::write(root.join("second"), "combined\n").unwrap();
    fs::write(root.join("local"), "work in progress\n").unwrap();
    fs::write(root.join("scratch"), "untracked\n").unwrap();
    click_label(&mut app, &ctx, "Mark All Resolved");
    wait_for_job(&mut app);
    let output = frame(&mut app, &ctx, vec![]);
    label_position(&output, egui::Rect::EVERYTHING, "All conflicts resolved");
    label_position(&output, egui::Rect::EVERYTHING, "Resolved Files (2)");
    assert_eq!(
        git(&root, &["diff", "--cached", "--name-only"]).unwrap(),
        "incoming-only\nsecond"
    );
    click_label(&mut app, &ctx, "Commit Merge");
    wait_for_job(&mut app);
    assert!(app.error.is_none(), "{:?}", app.error);
    assert!(app.repo.op.is_empty());
    assert_eq!(git(&root, &["log", "-1", "--format=%B"]).unwrap(), message);
    assert_eq!(
        app.repo.commit(&app.repo.head).unwrap().parents,
        [first_parent, incoming]
    );
    assert_eq!(git(&root, &["show", "HEAD:second"]).unwrap(), "combined");
    assert_eq!(
        git(&root, &["status", "--porcelain"]).unwrap(),
        " M local\n?? scratch"
    );
}

#[test]
fn squash_and_cherry_pick_use_their_own_editable_messages() {
    let tmp = temp();
    let p = tmp.path();
    init(p);
    change(p, "notes", "base", "Base");
    git(p, &["switch", "-c", "topic"]).unwrap();
    change(p, "notes", "topic", "Topic title\n\nTopic details");
    git(p, &["switch", "main"]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(p.into()), Some(p.join("frame.png")));
    app.draft.title = "Work in progress".into();
    let mut squash = form(Action::Merge, &["refs/heads/topic"]);
    squash.mode = 3;
    app.submit(squash);
    wait_for_job(&mut app);
    assert_eq!(app.draft.title, "Squashed commit of the following:");
    assert!(app.draft.body.contains("Topic title") && app.draft.body.contains("Topic details"));
    app.draft.title = "Combined changes".into();
    app.open(p, workspace::OpenIn::CurrentTab);
    assert_eq!(app.draft.title, "Combined changes");
    app.commit(false);
    wait_for_job(&mut app);
    assert_eq!(
        git(p, &["log", "-1", "--format=%s"]).unwrap(),
        "Combined changes"
    );
    assert_eq!(git(p, &["rev-list", "--count", "HEAD"]).unwrap(), "2");
    assert_eq!(app.draft.title, "Work in progress");

    git(p, &["switch", "-c", "conflict", "HEAD^"]).unwrap();
    change(p, "notes", "other", "Other title");
    app.refresh(false);
    app.form(Action::Pick, Some("topic"));
    frame(&mut app, &ctx, vec![]);
    click_label(&mut app, &ctx, "Yes");
    wait_for_job(&mut app);
    assert_eq!(app.draft.title, "Topic title");
    assert_eq!(app.draft.body, "Topic details");
    git(p, &["checkout", "--theirs", "--", "notes"]).unwrap();
    git(p, &["add", "notes"]).unwrap();
    app.draft.body = "Edited details".into();
    app.sequence("continue");
    wait_for_job(&mut app);
    assert_eq!(
        git(p, &["log", "-1", "--format=%B"]).unwrap(),
        "Topic title\n\nEdited details"
    );
    assert_eq!(app.draft.title, "Work in progress");
}

#[test]
fn merge_titles_distinguish_tags_commits_and_a_pulled_branch() {
    let tmp = temp();
    let p = tmp.path();
    init(p);
    change(p, "base", "base", "Base");
    let base = git(p, &["rev-parse", "HEAD"]).unwrap();
    git(p, &["switch", "-c", "topic"]).unwrap();
    change(p, "topic", "topic", "Topic work");
    let tip = git(p, &["rev-parse", "HEAD"]).unwrap();
    git(p, &["tag", "-a", "v1", "-m", "Release notes"]).unwrap();
    git(p, &["switch", "main"]).unwrap();
    let mut merge = form(Action::Merge, &["refs/tags/v1"]);
    merge.mode = 1;
    merge.run(p).unwrap();
    assert_eq!(
        git(p, &["log", "-1", "--format=%B"]).unwrap(),
        "Merge tag 'v1'\n\nRelease notes"
    );
    git(p, &["reset", "--hard", &base]).unwrap();
    merge.values[0] = tip.clone();
    merge.run(p).unwrap();
    assert_eq!(
        git(p, &["log", "-1", "--format=%s"]).unwrap(),
        format!("Merge commit '{tip}'")
    );

    let local = p.join("clone");
    git(
        p,
        &["clone", "-b", "main", "--", ".", local.to_str().unwrap()],
    )
    .unwrap();
    init(&local);
    change(&local, "local", "local", "Local work");
    change(p, "remote", "remote", "Remote work");
    action(&local, Action::Pull, &["origin", "main"]).unwrap();
    assert_eq!(
        git(&local, &["log", "-1", "--format=%s"]).unwrap(),
        "Merge remote-tracking branch 'origin/main'"
    );
    assert_eq!(
        git(&local, &["rev-parse", "HEAD^2"]).unwrap(),
        git(p, &["rev-parse", "HEAD"]).unwrap()
    );
    git(&local, &["reset", "--hard", "origin/main"]).unwrap();
    git(&local, &["config", "pull.ff", "false"]).unwrap();
    change(p, "remote", "next", "More remote work");
    action(&local, Action::Pull, &["origin", "main"]).unwrap();
    assert_eq!(
        git(&local, &["log", "-1", "--format=%s"]).unwrap(),
        "Merge remote-tracking branch 'origin/main'"
    );

    git(p, &["branch", "develop", &base]).unwrap();
    git(p, &["switch", "-c", "release/v2"]).unwrap();
    change(p, "version", "2", "Version 2");
    let mut finish = form(Action::FlowFinish, &["release/v2", "develop", "main"]);
    finish.mode = 1;
    finish.run(p).unwrap();
    for branch in ["main", "develop"] {
        assert_eq!(
            git(p, &["log", "-1", "--format=%s", branch]).unwrap(),
            format!("Merge branch 'release/v2' into {branch}")
        );
    }
}

#[test]
fn abort_merge_stays_available_after_the_last_resolution() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "notes", "base\n", "Base");
    git(root, &["switch", "-c", "incoming"]).unwrap();
    change(root, "notes", "incoming\n", "Incoming");
    git(root, &["switch", "main"]).unwrap();
    change(root, "notes", "current\n", "Current");
    let original = git(root, &["rev-parse", "HEAD"]).unwrap();
    assert!(git(root, &["merge", "incoming"]).is_err());
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    let small = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(740., 470.));
    let draw_small = |app: &mut Workspace, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(small),
                events,
                ..Default::default()
            },
            |ctx| app.tick(ctx),
        )
    };
    let small_frame = draw_small(&mut app, vec![]);
    let abort = label_position(&small_frame, small, "Abort Merge");
    draw_small(&mut app, vec![egui::Event::PointerMoved(abort)]);
    for pressed in [true, false] {
        draw_small(
            &mut app,
            vec![egui::Event::PointerButton {
                pos: abort,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            }],
        );
    }
    assert!(app.dialog.is_none());
    wait_for_job(&mut app);
    assert!(app.repo.op.is_empty());
    assert!(git(root, &["merge", "incoming"]).is_err());
    app.refresh(false);
    git(root, &["checkout", "--ours", "--", "notes"]).unwrap();
    click_label(&mut app, &ctx, "Mark All Resolved");
    wait_for_job(&mut app);
    assert!(app.repo.changes.is_empty() && app.working_row_visible());
    assert_eq!(app.repo.resolved_files, [Path::new("notes")]);
    app.select(&original);
    click_label(&mut app, &ctx, "Abort Merge");
    wait_for_job(&mut app);
    assert!(app.error.is_none(), "{:?}", app.error);
    assert!(app.repo.op.is_empty() && !app.working_row_visible());
    assert_eq!(app.repo.head, original);
    assert_eq!(fs::read_to_string(root.join("notes")).unwrap(), "current\n");
}

#[test]
fn revert_conflict_opens_the_resolver_and_commits_the_staged_result() {
    let tmp = temp();
    let root = tmp.path().join("repo");
    fs::create_dir(&root).unwrap();
    init(&root);
    change(&root, "notes", "base\n", "Base");
    fs::write(root.join("added"), "target\n").unwrap();
    git(&root, &["add", "added"]).unwrap();
    change(&root, "notes", "target\n", "Rewrite notes");
    let target = git(&root, &["rev-parse", "HEAD"]).unwrap();
    change(&root, "notes", "current\n", "Later edit");
    let head = git(&root, &["rev-parse", "HEAD"]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.clone()), Some(tmp.path().join("frame.png")));
    app.draft.title = "An unrelated draft".into();
    app.prefs.right = false;
    let row = label_position(
        &frame(&mut app, &ctx, vec![]),
        egui::Rect::EVERYTHING,
        "Rewrite notes",
    );
    pointer_click(&mut app, &ctx, row, egui::PointerButton::Secondary);
    click_label(&mut app, &ctx, "Revert commit");
    click_label(&mut app, &ctx, "Cancel");
    assert!(app.repo.op.is_empty() && !app.busy());
    app.form(Action::Revert, Some(&target));
    frame(&mut app, &ctx, vec![]);
    click_label(&mut app, &ctx, "Yes");
    wait_for_job(&mut app);
    assert_eq!(app.repo.revert_head.as_ref(), Some(&target));
    assert!(app.selected.is_empty() && app.prefs.right && app.working_row_visible());
    assert!(app.error.is_none());
    assert_eq!(app.draft.title, "Revert \"Rewrite notes\"");
    assert_eq!(app.draft.body, format!("This reverts commit {target}."));
    frame(&mut app, &ctx, vec![]);
    let shown = frame(&mut app, &ctx, vec![]);
    for label in [
        "A file conflict was found when attempting to merge into main",
        "Merge conflicts detected",
        "Conflicted Files (1)",
        "Resolved Files (1)",
        "Revert Failed",
        "There are merge conflicts that need to be resolved",
        "Abort Revert",
    ] {
        label_position(&shown, egui::Rect::EVERYTHING, label);
    }
    fs::write(root.join("unrelated"), "keep\n").unwrap();
    app.commit(true);
    wait_for_job(&mut app);
    assert_eq!(git(&root, &["rev-parse", "HEAD"]).unwrap(), head);
    assert!(!git(&root, &["ls-files", "-u"]).unwrap().is_empty());
    app.draft.title = "Undo the rewrite".into();
    app.open(&root, workspace::OpenIn::CurrentTab);
    assert_eq!(app.draft.title, "Undo the rewrite");
    click_label(&mut app, &ctx, "notes");
    click_label(&mut app, &ctx, "Use theirs");
    click_label(&mut app, &ctx, "Save and stage result");
    wait_for_job(&mut app);
    assert_eq!(git(&root, &["show", ":notes"]).unwrap(), "base");
    click_label(&mut app, &ctx, "Commit Changes to 2 Files");
    wait_for_job(&mut app);
    assert!(app.repo.op.is_empty());
    assert_eq!(git(&root, &["show", "-s", "--format=%P"]).unwrap(), head);
    assert_eq!(
        git(&root, &["show", "-s", "--format=%s"]).unwrap(),
        "Undo the rewrite"
    );
    assert_eq!(
        git(&root, &["status", "--porcelain"]).unwrap(),
        "?? unrelated"
    );
    assert_eq!(app.draft.title, "An unrelated draft");
}

#[test]
fn abort_revert_restores_head_before_or_after_resolving() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "notes", "base\n", "Base");
    change(root, "notes", "target\n", "Target");
    let target = git(root, &["rev-parse", "HEAD"]).unwrap();
    change(root, "notes", "current\n", "Later edit");
    let head = git(root, &["rev-parse", "HEAD"]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    fs::write(root.join("local"), "staged\n").unwrap();
    git(root, &["add", "local"]).unwrap();
    fs::write(root.join("local"), "unstaged\n").unwrap();
    app.refresh(false);
    for resolved in [false, true] {
        app.form(Action::Revert, Some(&target));
        frame(&mut app, &ctx, vec![]);
        click_label(&mut app, &ctx, "No");
        wait_for_job(&mut app);
        assert_eq!(app.repo.op, "revert");
        assert_eq!(git(root, &["show", "stash@{0}^2:local"]).unwrap(), "staged");
        assert_eq!(git(root, &["show", "stash@{0}:local"]).unwrap(), "unstaged");
        if resolved {
            git(root, &["checkout", "--ours", "--", "notes"]).unwrap();
            click_label(&mut app, &ctx, "Mark All Resolved");
            wait_for_job(&mut app);
            assert!(app.repo.changes.is_empty() && app.working_row_visible());
            app.select(&head);
            click_label(&mut app, &ctx, "Return to revert");
        } else {
            app.select(&target);
        }
        click_label(&mut app, &ctx, "Abort Revert");
        assert!(app.dialog.is_none());
        wait_for_job(&mut app);
        assert!(app.error.is_none());
        assert!(app.repo.op.is_empty() && !app.working_row_visible());
        assert_eq!(app.repo.head, head);
        assert_eq!(fs::read_to_string(root.join("notes")).unwrap(), "current\n");
    }
    app.form(Action::Revert, Some(&head));
    frame(&mut app, &ctx, vec![]);
    click_label(&mut app, &ctx, "No");
    wait_for_job(&mut app);
    assert!(app.repo.op.is_empty());
    assert_eq!(app.repo.head, head);
    assert_eq!(git(root, &["show", ":notes"]).unwrap(), "target");
}

#[test]
fn reopening_a_revert_sequence_can_skip_an_empty_resolution_and_finish_the_rest() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "notes", "base\n", "Base");
    change(root, "other", "independent\n", "Add other");
    let other = git(root, &["rev-parse", "HEAD"]).unwrap();
    change(root, "notes", "target\n", "Target");
    let target = git(root, &["rev-parse", "HEAD"]).unwrap();
    change(root, "notes", "current\n", "Later edit");
    let branch = git(root, &["rev-parse", "HEAD"]).unwrap();
    let ctx = egui::Context::default();
    for keep_current in [true, false] {
        assert!(git(root, &["revert", "--no-edit", &target, &other]).is_err());
        let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
        assert!(app.selected.is_empty() && app.repo.revert_head.as_ref() == Some(&target));
        let side = if keep_current { "--ours" } else { "--theirs" };
        git(root, &["checkout", side, "--", "notes"]).unwrap();
        click_label(&mut app, &ctx, "Mark All Resolved");
        wait_for_job(&mut app);
        click_label(
            &mut app,
            &ctx,
            if keep_current {
                "Skip Commit"
            } else {
                "Commit Changes to 1 File"
            },
        );
        wait_for_job(&mut app);
        assert!(app.error.is_none() && app.repo.op.is_empty());
        assert!(!git::git_dir(root).unwrap().join("sequencer").exists());
        assert!(!root.join("other").exists());
        assert_eq!(
            git(root, &["show", "HEAD:notes"]).unwrap(),
            if keep_current { "current" } else { "base" }
        );
        git(root, &["reset", "--hard", &branch]).unwrap();
    }
}

#[test]
fn merge_editor_saves_deletions_and_binary_versions() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "removed", "base", "Base");
    change(root, "binary", "\0base", "Binary base");
    git(root, &["switch", "-c", "incoming"]).unwrap();
    change(root, "removed", "incoming", "Modify file");
    change(root, "binary", "\0incoming", "Incoming binary");
    git(root, &["switch", "main"]).unwrap();
    git(root, &["rm", "removed"]).unwrap();
    git(root, &["commit", "-m", "Remove file"]).unwrap();
    change(root, "binary", "\0current", "Current binary");
    assert!(git(root, &["merge", "incoming"]).is_err());
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    click_label(&mut app, &ctx, "removed");
    click_label(&mut app, &ctx, "Cancel");
    assert!(root.join("removed").exists());
    click_label(&mut app, &ctx, "removed");
    click_label(&mut app, &ctx, "Delete The File");
    wait_for_job(&mut app);
    assert!(app.error.is_none(), "{:?}", app.error);
    assert!(!root.join("removed").exists());
    click_label(&mut app, &ctx, "binary");
    click_label(&mut app, &ctx, "Use theirs");
    click_label(&mut app, &ctx, "Save and stage result");
    wait_for_job(&mut app);
    assert!(app.error.is_none(), "{:?}", app.error);
    assert_eq!(fs::read(root.join("binary")).unwrap(), b"\0incoming");
    assert_eq!(
        app.repo.resolved_files,
        [Path::new("binary"), Path::new("removed")]
    );
    for (choice, expected) in [
        ("Keep Base Version", "base"),
        ("Keep Modified Version", "incoming"),
    ] {
        git(root, &["merge", "--abort"]).unwrap();
        assert!(git(root, &["merge", "incoming"]).is_err());
        app.refresh(false);
        app.resolve("removed".into());
        click_label(&mut app, &ctx, choice);
        wait_for_job(&mut app);
        assert!(app.error.is_none());
        assert_eq!(git(root, &["show", ":removed"]).unwrap(), expected);
    }
}

fn press(app: &mut Workspace, ctx: &egui::Context, key: egui::Key) {
    press_with_modifiers(app, ctx, key, egui::Modifiers::NONE);
}
fn press_with_modifiers(
    app: &mut Workspace,
    ctx: &egui::Context,
    key: egui::Key,
    modifiers: egui::Modifiers,
) {
    let previous = app.logs.len();
    send_key(app, ctx, key, modifiers);
    for entry in &app.logs[previous..] {
        assert!(entry.error_summary.is_none(), "{}", entry.details.text);
    }
}
fn send_key(app: &mut Workspace, ctx: &egui::Context, key: egui::Key, modifiers: egui::Modifiers) {
    for pressed in [true, false] {
        let input = egui::RawInput {
            modifiers,
            events: vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.tick(ctx));
    }
    wait_for_job(app);
}
#[test]
fn historical_file_shortcuts_preserve_staged_and_working_versions() {
    let tmp = temp();
    let p = tmp.path();
    init(p);
    change(p, "notes.txt", "original\n", "first");
    let first = git(p, &["rev-parse", "HEAD"]).unwrap();
    change(p, "notes.txt", "revised\n", "second");
    let second = git(p, &["rev-parse", "HEAD"]).unwrap();
    fs::write(p.join("notes.txt"), "staged\n").unwrap();
    git(p, &["add", "--", "notes.txt"]).unwrap();
    let staged_tree = git(p, &["write-tree"]).unwrap();
    fs::write(p.join("notes.txt"), "working\n").unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(p.into()), Some(p.join("frame.png")));
    app.select(&second);
    let file = app.details[0].clone();
    for side in [Side::Commit(second.clone()), Side::Compare(first, second)] {
        app.show_diff(file.clone(), side);
        let workspace::View::Diff(shown) = &app.view else {
            panic!("file diff did not open")
        };
        assert!(shown.lines.iter().any(|line| line == "-original"));
        assert!(shown.lines.iter().any(|line| line == "+revised"));
        for key in [egui::Key::S, egui::Key::U] {
            press(&mut app, &ctx, key);
            assert_eq!(git(p, &["show", ":notes.txt"]).unwrap(), "staged");
            assert_eq!(fs::read(p.join("notes.txt")).unwrap(), b"working\n");
        }
        app.select("");
    }
    app.draft.title = "from index".into();
    app.commit(false);
    wait_for_job(&mut app);
    assert!(app.error.is_none(), "{:?}", app.error);
    assert_eq!(git(p, &["rev-parse", "HEAD^{tree}"]).unwrap(), staged_tree);
    assert_eq!(git(p, &["show", "HEAD:notes.txt"]).unwrap(), "staged");
    assert_eq!(fs::read(p.join("notes.txt")).unwrap(), b"working\n");
    let live = app.repo.changes[0].clone();
    app.show_diff(live.clone(), Side::Work);
    press(&mut app, &ctx, egui::Key::S);
    assert_eq!(git(p, &["show", ":notes.txt"]).unwrap(), "working");
    app.show_diff(live, Side::Index);
    press(&mut app, &ctx, egui::Key::U);
    assert_eq!(git(p, &["show", ":notes.txt"]).unwrap(), "staged");
}

#[test]
fn file_history_switches_revisions_and_blames_the_displayed_snapshot() {
    use crate::diff::FileReport;
    let tmp = temp();
    let root = tmp.path();
    init(root);
    fs::create_dir(root.join("src")).unwrap();
    let old_name = "src/colors.rs";
    let name = "src/palette.rs";
    let original = "pub struct Palette {\n    pub name: &'static str,\n}\n\nimpl Palette {\n    pub fn dark() -> Self {\n        Self { name: \"Midnight\" }\n    }\n}\n";
    let warm = "        Self { name: \"Ember\" }";
    let updated = original.replace("        Self { name: \"Midnight\" }", warm);
    git(root, &["config", "user.name", "Maya Chen"]).unwrap();
    change(root, old_name, original, "Add the default palette");
    git(root, &["mv", old_name, name]).unwrap();
    git(root, &["commit", "-m", "Rename the palette module"]).unwrap();
    let renamed = git(root, &["rev-parse", "HEAD"]).unwrap();
    // The attributed commits need not be adjacent in the repository's history.
    for revision in ["one", "two", "three", "four"] {
        change(root, "notes.txt", revision, "Update notes");
    }
    git(root, &["config", "user.name", "Alex Reed"]).unwrap();
    git(root, &["config", "user.email", "alex@example.invalid"]).unwrap();
    change(root, name, &updated, "Use a warmer default");
    let tip = git(root, &["rev-parse", "HEAD"]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    let file = app
        .details
        .iter()
        .find(|f| f.path == Path::new(name))
        .unwrap()
        .clone();
    let side = Side::Commit(tip);
    app.show_diff(file.clone(), side.clone());
    click_label(&mut app, &ctx, "History");
    let left = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(350., 800.));
    let right = egui::Rect::from_min_max(egui::pos2(350., 0.), egui::pos2(1251., 800.));
    let view = frame(&mut app, &ctx, vec![]);
    let first = label_position(&view, left, "Add the default palette");
    assert!(find_label(&view, left, "RENAMED").is_some());
    assert!(find_label(&view, left, "from src/colors.rs").is_some());
    assert!(find_label(&view, right, warm).is_some());
    click(&mut app, &ctx, first.x, first.y);
    click_label(&mut app, &ctx, "File View");
    let view = frame(&mut app, &ctx, vec![]);
    assert!(find_label(&view, right, "        Self { name: \"Midnight\" }").is_some());
    assert!(find_label(&view, right, warm).is_none());
    let newest = label_position(&view, left, "Use a warmer default");
    click(&mut app, &ctx, newest.x, newest.y);
    click_label(&mut app, &ctx, "Blame");
    let view = frame(&mut app, &ctx, vec![]);
    let annotation = label_position(&view, right, "Add the default palette");
    assert!(find_label(&view, right, "Use a warmer default").is_some());
    assert!(find_label(&view, right, "Uncommitted changes").is_none());
    let source = label_position(&view, right, "pub struct Palette {");
    assert!(annotation.x < source.x && (annotation.y - source.y).abs() < 4.);
    assert!(view.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == warm && t.galley.job.sections.len() > 2)));
    click(&mut app, &ctx, annotation.x, annotation.y);
    assert!(find_label(&frame(&mut app, &ctx, vec![]), right, warm).is_none());

    if let Some(dir) = std::env::var_os("GITGUI_REPORT_SHOTS") {
        for (report, filename) in [
            (FileReport::History, "history.png"),
            (FileReport::Blame, "blame.png"),
        ] {
            let path = Path::new(&dir).join(filename);
            let ctx = egui::Context::default();
            let mut preview = Workspace::new(&ctx, Some(root.into()), Some(path.clone()));
            assert!(preview.open_file_history(&file, &side, report));
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(2.);
            screenshot::render_workspace(&path, &ctx, &mut preview, input).unwrap();
        }
    }

    fs::write(
        root.join(name),
        updated.replace(warm, "        Self { name: \"Staged\" }"),
    )
    .unwrap();
    git(root, &["add", "--", name]).unwrap();
    fs::write(
        root.join(name),
        updated.replace(warm, "        Self { name: \"Working\" }"),
    )
    .unwrap();
    let file = git::Repo::read(root, 20).unwrap().changes.remove(0);
    for (side, expected, other) in [
        (Side::Index, "Staged", "Working"),
        (Side::Work, "Working", "Staged"),
    ] {
        app.show_diff(file.clone(), side);
        click_label(&mut app, &ctx, "Blame");
        let view = frame(&mut app, &ctx, vec![]);
        assert!(find_label(
            &view,
            right,
            &format!("        Self {{ name: \"{expected}\" }}")
        )
        .is_some());
        assert!(find_label(
            &view,
            right,
            &format!("        Self {{ name: \"{other}\" }}")
        )
        .is_none());
        assert!(find_label(&view, right, "Uncommitted changes").is_some());
        press(&mut app, &ctx, egui::Key::Escape);
    }
    git(root, &["rm", "-f", "--", name]).unwrap();
    git(root, &["commit", "-m", "Remove the palette"]).unwrap();
    let deleted = git(root, &["rev-parse", "HEAD"]).unwrap();
    let file = git::Change {
        x: 'D',
        y: ' ',
        path: name.into(),
        old: None,
    };
    for (side, expected) in [
        (Side::Commit(deleted.clone()), warm),
        (
            Side::Compare(renamed, deleted),
            "        Self { name: \"Midnight\" }",
        ),
    ] {
        assert!(app.open_file_history(&file, &side, FileReport::Blame));
        assert!(find_label(&frame(&mut app, &ctx, vec![]), right, expected).is_some());
    }
}

#[test]
fn file_context_menu_uses_the_clicked_path_and_selected_commit() {
    use egui::{Event, PointerButton};
    let tmp = temp();
    let root = tmp.path().join("repo");
    fs::create_dir_all(root.join("app")).unwrap();
    init(&root);
    let file = "app/app.tsx";
    fs::write(root.join("other.txt"), "keep me\n").unwrap();
    git(&root, &["add", "other.txt"]).unwrap();
    change(&root, file, "initial line\n", "Initial version");
    change(&root, file, "selected line\n", "Update component");
    let selected = git(&root, &["rev-parse", "HEAD"]).unwrap();
    change(&root, file, "later line\n", "Later version");
    let tip = git(&root, &["rev-parse", "HEAD"]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.clone()), Some(tmp.path().join("frame.png")));
    app.select(&selected);
    let all = egui::Rect::EVERYTHING;
    let open_menu = |app: &mut Workspace| {
        let row = label_position(&frame(app, &ctx, vec![]), all, "app.tsx");
        pointer_click(
            app,
            &ctx,
            row + egui::vec2(25., 0.),
            PointerButton::Secondary,
        );
        frame(app, &ctx, vec![])
    };
    let menu = open_menu(&mut app);
    let reveal = if cfg!(target_os = "macos") {
        "Show in Finder"
    } else {
        "Show in folder"
    };
    let labels = [
        "File History",
        "File Blame",
        "Open file in default program",
        reveal,
        "Copy file path",
        "Delete file",
        "Restore file from this commit",
    ];
    let positions = labels.map(|label| label_position(&menu, all, label));
    assert!(positions.windows(2).all(|p| p[0].y < p[1].y));
    for omitted in ["Open in KDiff", "Open in VS Code", "Edit file"] {
        assert!(find_label(&menu, all, omitted).is_none());
    }
    if let Some(output) = std::env::var_os("GITGUI_FILE_MENU_SCREENSHOT") {
        let path = std::path::PathBuf::from(output);
        let row = label_position(&menu, all, "app.tsx") + egui::vec2(25., 0.);
        let ctx = egui::Context::default();
        let mut preview = Workspace::new(&ctx, Some(root.clone()), Some(path.clone()));
        preview.select(&selected);
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(2.);
        screenshot::render_with_events(&path, &ctx, &mut preview, input, |frame| match frame {
            8 => vec![Event::PointerMoved(row)],
            9 | 10 => vec![Event::PointerButton {
                pos: row,
                button: PointerButton::Secondary,
                pressed: frame == 9,
                modifiers: Default::default(),
            }],
            _ => vec![],
        })
        .unwrap();
    }
    let pos = positions[4];
    let button = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    frame(&mut app, &ctx, vec![Event::PointerMoved(pos), button(true)]);
    let copy = frame(&mut app, &ctx, vec![button(false)]);
    assert!(copy
        .platform_output
        .commands
        .contains(&egui::OutputCommand::CopyText(
            app.repo.root.join(file).display().to_string()
        )));

    let has_text = |out: &egui::FullOutput, value: &str| {
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains(value)))
    };
    for (label, expected, absent) in [
        ("File History", "Update component", "Later version"),
        ("File Blame", "selected line", "later line"),
    ] {
        open_menu(&mut app);
        click_label(&mut app, &ctx, label);
        assert!(matches!(app.view, workspace::View::FileHistory(_)));
        assert!(
            matches!(&app.selected_file, Some((f, Side::Commit(id))) if f.path == Path::new(file) && id == &selected)
        );
        let view = frame(&mut app, &ctx, vec![]);
        assert!(has_text(&view, expected) && !has_text(&view, absent));
        press(&mut app, &ctx, egui::Key::Escape);
    }
    click_label(&mut app, &ctx, "Tree");
    click_folder_button(&mut app, &ctx, "Tree", true);
    open_menu(&mut app);
    click_label(&mut app, &ctx, "Delete file");
    click_label(&mut app, &ctx, "Cancel");
    assert_eq!(fs::read(root.join(file)).unwrap(), b"later line\n");
    open_menu(&mut app);
    click_label(&mut app, &ctx, "Delete file");
    click_label(&mut app, &ctx, "Delete");
    assert!(!root.join(file).exists());
    assert_eq!(git(&root, &["show", ":app/app.tsx"]).unwrap(), "later line");

    let menu = open_menu(&mut app);
    let inspector = egui::Rect::from_min_max(egui::pos2(800., 80.), egui::pos2(1251., 800.));
    for absent in ["Delete file", "Open file in default program", reveal] {
        assert!(find_label(&menu, inspector, absent).is_none(), "{absent}");
    }
    click_label(&mut app, &ctx, "Restore file from this commit");
    click_label(&mut app, &ctx, "Cancel");
    assert!(!root.join(file).exists());
    open_menu(&mut app);
    click_label(&mut app, &ctx, "Restore file from this commit");
    click_label(&mut app, &ctx, "Submit");
    assert_eq!(fs::read(root.join(file)).unwrap(), b"selected line\n");
    assert_eq!(
        git(&root, &["show", ":app/app.tsx"]).unwrap(),
        "selected line"
    );
    assert_eq!(fs::read(root.join("other.txt")).unwrap(), b"keep me\n");
    assert_eq!(git(&root, &["rev-parse", "HEAD"]).unwrap(), tip);
}

#[test]
fn restoring_one_file_preserves_literal_paths_and_directory_contents() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    let path = Path::new("[ab].bin");
    fs::write(root.join(path), [1, 0, 255]).unwrap();
    change(root, "a.bin", "first", "Initial files");
    git(root, &["add", "-A"]).unwrap();
    git(root, &["commit", "-m", "Binary version"]).unwrap();
    let old = git(root, &["rev-parse", "HEAD"]).unwrap();
    fs::write(root.join(path), [2, 0, 254]).unwrap();
    fs::write(root.join("a.bin"), "staged sibling").unwrap();
    git(root, &["add", "-A"]).unwrap();
    fs::write(root.join("a.bin"), "working sibling").unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    app.apply_file_change(path, Some(&old));
    assert_eq!(fs::read(root.join(path)).unwrap(), [1, 0, 255]);
    assert_eq!(crate::diff::blob(root, "", path).unwrap(), [1, 0, 255]);
    assert_eq!(fs::read(root.join("a.bin")).unwrap(), b"working sibling");
    assert_eq!(git(root, &["show", ":a.bin"]).unwrap(), "staged sibling");

    fs::remove_file(root.join(path)).unwrap();
    fs::create_dir(root.join(path)).unwrap();
    let child = root.join(path).join("keep");
    fs::write(&child, "keep this file").unwrap();
    git(root, &["add", "-A"]).unwrap();
    let index = git(root, &["write-tree"]).unwrap();
    app.apply_file_change(path, Some(&old));
    assert!(app.error.is_some());
    assert_eq!(fs::read(&child).unwrap(), b"keep this file");
    fs::rename(root.join(path), root.join("moved")).unwrap();
    app.apply_file_change(path, Some(&old));
    assert!(!root.join(path).exists());
    assert_eq!(git(root, &["write-tree"]).unwrap(), index);
}

#[test]
fn working_row_follows_uncommitted_files() {
    let tmp = temp();
    let root = tmp.path().join("repo");
    fs::create_dir(&root).unwrap();
    init(&root);
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.clone()), Some(tmp.path().join("frame.png")));
    let has_row = |app: &mut Workspace| {
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.center(ui));
        });
        find_label(&output, egui::Rect::EVERYTHING, "// Uncommited changes").is_some()
    };

    assert!(!has_row(&mut app), "empty repository");
    fs::write(root.join("notes"), "first").unwrap();
    app.refresh(true);
    assert!(has_row(&mut app), "untracked file");
    git(&root, &["add", "notes"]).unwrap();
    app.refresh(true);
    assert!(has_row(&mut app), "staged file");
    app.draft.title = "first".into();
    assert!(has_row(&mut app), "row stays visible with a commit draft");
    app.commit(false);
    wait_for_job(&mut app);
    assert!(app.error.is_none(), "{:?}", app.error);
    assert!(!has_row(&mut app), "clean after commit");
    assert_eq!(app.selected, app.repo.head);
    press(&mut app, &ctx, egui::Key::ArrowUp);
    assert_eq!(app.selected, app.repo.head, "arrow skips the hidden row");

    fs::write(root.join("notes"), "second").unwrap();
    app.refresh(true);
    assert!(has_row(&mut app), "unstaged edit");
    press(&mut app, &ctx, egui::Key::ArrowUp);
    assert!(app.selected.is_empty(), "arrow selects the visible row");
    fs::write(root.join("notes"), "first").unwrap();
    app.refresh(true);
    assert!(!has_row(&mut app), "last edit reverted");
    assert_eq!(app.selected, app.repo.head);
}

#[test]
fn sidebar_branch_click_reveals_changes_only_for_the_current_branch() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "notes", "one", "Initial revision");
    git(root, &["branch", "topic"]).unwrap();
    let ctx = egui::Context::default();
    ctx.options_mut(|o| o.input_options.max_double_click_delay = 0.);
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    let first = frame(&mut app, &ctx, vec![]);
    let side = egui::containers::panel::PanelState::load(&ctx, "references".into())
        .unwrap()
        .rect;
    let main = label_position(&first, side, "main");
    let topic = label_position(&first, side, "topic");

    fs::write(root.join("notes"), "two").unwrap();
    app.refresh(true);
    pointer_click(&mut app, &ctx, main, egui::PointerButton::Primary);
    assert!(app.selected.is_empty());
    let shown = frame(&mut app, &ctx, vec![]);
    let row = label_position(&shown, ctx.screen_rect(), "// Uncommited changes");
    let selection = ctx.style().visuals.selection.bg_fill;
    assert!(shown.shapes.iter().any(|s| {
        matches!(&s.shape, egui::Shape::Rect(r) if r.rect.contains(row) && r.fill == selection)
    }));

    // Both branches point at the same commit, but only main owns the working changes.
    pointer_click(&mut app, &ctx, topic, egui::PointerButton::Primary);
    assert_eq!(app.selected, app.repo.head);
    assert_eq!(app.repo.branch, "main");
    git(root, &["add", "notes"]).unwrap();
    app.refresh(true);
    app.search = Some("Initial revision".into());
    pointer_click(&mut app, &ctx, main, egui::PointerButton::Primary);
    assert!(app.selected.is_empty() && app.working_row_visible());

    git(root, &["commit", "-m", "Second revision"]).unwrap();
    app.refresh(true);
    pointer_click(&mut app, &ctx, topic, egui::PointerButton::Primary);
    assert_ne!(app.selected, app.repo.head);
    pointer_click(&mut app, &ctx, main, egui::PointerButton::Primary);
    assert_eq!(app.selected, app.repo.head);
}

#[test]
fn discard_all_checks_the_confirmation_and_restores_only_shown_changes() {
    use file_list::FileStatus;
    let tmp = temp();
    let root = tmp.path().join("repo");
    fs::create_dir(&root).unwrap();
    init(&root);
    for name in ["edited", "removed", "old-name"] {
        fs::write(root.join(name), "original").unwrap();
    }
    fs::write(root.join(".gitignore"), "*.cache\nrestored-ignore\n").unwrap();
    git(&root, &["add", "."]).unwrap();
    git(&root, &["commit", "-m", "Base"]).unwrap();
    fs::write(root.join(".gitignore"), "*.cache\n").unwrap();
    fs::write(root.join("restored-ignore"), "visible until the restore").unwrap();
    fs::write(root.join("edited"), "staged").unwrap();
    fs::write(root.join("added"), "stage").unwrap();
    git(&root, &["add", "edited", "added"]).unwrap();
    fs::write(root.join("edited"), "working").unwrap();
    fs::write(root.join("added"), "new working edit").unwrap();
    fs::remove_file(root.join("removed")).unwrap();
    git(&root, &["mv", "old-name", "renamed"]).unwrap();
    fs::write(root.join("[new]"), "untracked").unwrap();
    fs::write(root.join("keep.cache"), "keep").unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.clone()), Some(tmp.path().join("frame.png")));
    let counts = FileStatus::working_counts(&app.repo.changes);
    assert_eq!(
        (
            counts[&FileStatus::Modified],
            counts[&FileStatus::Added],
            counts[&FileStatus::Deleted],
            counts[&FileStatus::Renamed]
        ),
        (2, 3, 1, 1)
    );
    let shown = frame(&mut app, &ctx, vec![]);
    let panel = egui::containers::panel::PanelState::load(&ctx, "inspector".into())
        .unwrap()
        .rect;
    let y = label_position(&shown, panel, "7 file changes on").y;
    click(&mut app, &ctx, panel.left() + 19., y);
    assert!(app.dialog.is_none());
    let trash = |app: &mut Workspace| click(app, &ctx, panel.right() - 19., y);
    trash(&mut app);
    click_label(&mut app, &ctx, "Cancel");
    assert_eq!(fs::read(root.join("edited")).unwrap(), b"working");
    trash(&mut app);
    fs::write(root.join("arrived-later"), "keep until confirmed").unwrap();
    click_label(&mut app, &ctx, "Reset All");
    wait_for_job(&mut app);
    assert!(app.error.is_some());
    assert!(root.join("arrived-later").exists() && root.join("[new]").exists());
    click_label(&mut app, &ctx, "Dismiss");
    trash(&mut app);
    click_label(&mut app, &ctx, "Reset All");
    wait_for_job(&mut app);
    assert!(app.error.is_none());
    assert!(app.repo.changes.is_empty());
    assert_eq!(fs::read(root.join("keep.cache")).unwrap(), b"keep");
    for name in [
        "added",
        "[new]",
        "arrived-later",
        "renamed",
        "restored-ignore",
    ] {
        assert!(!root.join(name).exists());
    }
    for name in ["edited", "removed", "old-name"] {
        assert_eq!(fs::read(root.join(name)).unwrap(), b"original");
    }

    fs::remove_file(root.join("removed")).unwrap();
    fs::create_dir(root.join("removed")).unwrap();
    fs::write(root.join("removed/keep.cache"), "private").unwrap();
    app.refresh(false);
    assert!(git::discard_all(&root, &app.repo.head, "main", &app.repo.changes, &[]).is_err());
    assert_eq!(
        fs::read(root.join("removed/keep.cache")).unwrap(),
        b"private"
    );

    let unborn = tmp.path().join("empty");
    fs::create_dir(&unborn).unwrap();
    init(&unborn);
    fs::write(unborn.join("staged"), "new").unwrap();
    git(&unborn, &["add", "staged"]).unwrap();
    fs::create_dir(unborn.join("new-dir")).unwrap();
    fs::write(unborn.join("new-dir/untracked"), "new").unwrap();
    let repo = Repo::read(&unborn, 1).unwrap();
    git::discard_all(&unborn, &repo.head, "main", &repo.changes, &[]).unwrap();
    assert!(Repo::read(&unborn, 1).unwrap().changes.is_empty());
    assert!(!unborn.join("staged").exists() && !unborn.join("new-dir/untracked").exists());
}

#[cfg(unix)]
#[test]
fn signing_applies_to_one_commit_and_only_valid_signatures_show_as_verified() {
    let tmp = temp();
    let root = tmp.path().join("repo");
    fs::create_dir(&root).unwrap();
    init(&root);
    let key = tmp.path().join("signer");
    let signers = tmp.path().join("allowed-signers");
    let generated = std::process::Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-f"])
        .arg(&key)
        .output()
        .unwrap();
    assert!(
        generated.status.success(),
        "{}",
        git::txt(&generated.stderr)
    );
    for (setting, value) in [
        ("gpg.format", "ssh"),
        ("user.signingKey", key.to_str().unwrap()),
        ("gpg.ssh.allowedSignersFile", signers.to_str().unwrap()),
        ("log.showSignature", "true"),
    ] {
        git(&root, &["config", setting, value]).unwrap();
    }
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.clone()), Some(tmp.path().join("frame.png")));
    let prepare = |app: &mut Workspace, title: &str| {
        fs::write(root.join("notes"), title).unwrap();
        git(&root, &["add", "notes"]).unwrap();
        assert!(app.refresh(false));
        app.select("");
        app.draft.title = title.into();
    };
    let toggle_options = |app: &mut Workspace, expect_marker: bool| {
        let out = frame(app, &ctx, vec![]);
        let panel = egui::containers::panel::PanelState::load(&ctx, "commit-composer".into())
            .unwrap()
            .rect;
        let heading = label_position(&out, panel, "Commit");
        let gear = egui::pos2(panel.right() - 23., heading.y);
        click(app, &ctx, gear.x, gear.y);
        let after = frame(app, &ctx, vec![]);
        let marked = after.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Circle(c) if c.fill == paint::FOCUS_BLUE && c.center.distance(gear) < 16.
        ));
        assert_eq!(marked, expect_marker, "commit options indicator");
    };
    let commit = |app: &mut Workspace, caption: &str| {
        click_label(app, &ctx, caption);
        wait_for_job(app);
        assert!(app.error.is_none());
        assert!(!app.draft.amend);
        assert_eq!(app.draft.signing_override, None);
        assert_eq!(app.selected, app.repo.head);
    };
    prepare(&mut app, "Signed once");
    app.draft.body = "First body".into();
    toggle_options(&mut app, false);
    click_label(&mut app, &ctx, "Amend previous commit");
    assert!(!app.draft.amend);
    click_label(&mut app, &ctx, "Sign this commit");
    assert_eq!(app.draft.signing_override, Some(true));
    let options = frame(&mut app, &ctx, vec![]);
    let idle = ctx.style().visuals.widgets.inactive;
    for (label, checked) in [("Amend previous commit", false), ("Sign this commit", true)] {
        let text = label_rect(&options, ctx.screen_rect(), label).unwrap();
        let left = text.left_center() - egui::vec2(12., 0.);
        let checkbox = options
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if r.rect.contains(left)
                        && r.rect.width() == r.rect.height()
                        && r.rect.right() < text.left()
                        && r.stroke.width > 0. =>
                {
                    Some(r)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing checkbox beside {label}"));
        assert_eq!(checkbox.corner_radius, idle.corner_radius, "{label}");
        if label == "Sign this commit" {
            assert_eq!(checkbox.stroke.color, paint::ACCENT);
            assert_eq!(checkbox.fill, idle.bg_fill);
        }
        let has_tick = options
            .shapes
            .iter()
            .filter_map(|s| lucide_shape(&s.shape, "check"))
            .any(|t| checkbox.rect.contains(glyph_center(t)));
        assert_eq!(has_tick, checked, "{label}");
    }
    toggle_options(&mut app, true);
    commit(&mut app, "Commit Changes to 1 File");
    let signed = app.selected.clone();
    assert_eq!(app.message, "First body");
    assert!(!app.signature_verified.as_ref().unwrap().wait());
    let view = frame(&mut app, &ctx, vec![]);
    label_position(&view, ctx.screen_rect(), "Signed");
    assert!(find_label(&view, ctx.screen_rect(), "Signature verified").is_none());
    let public = fs::read_to_string(key.with_extension("pub")).unwrap();
    fs::write(&signers, format!("test@example.invalid {public}")).unwrap();
    app.select(&signed);
    assert!(*app.signature_verified.as_ref().unwrap().wait());
    label_position(
        &frame(&mut app, &ctx, vec![]),
        ctx.screen_rect(),
        "Signature verified",
    );

    prepare(&mut app, "Corrected contents");
    app.draft.title.clear();
    toggle_options(&mut app, false);
    click_label(&mut app, &ctx, "Amend previous commit");
    assert_eq!(app.draft.title, "Signed once");
    assert_eq!(app.draft.body, "First body");
    toggle_options(&mut app, true);
    toggle_options(&mut app, true);
    click_label(&mut app, &ctx, "Sign this commit");
    toggle_options(&mut app, true);
    commit(&mut app, "Amend Previous Commit");
    assert_ne!(app.repo.head, signed);
    assert_eq!(git(&root, &["rev-list", "--count", "HEAD"]).unwrap(), "1");
    assert!(*app.signature_verified.as_ref().unwrap().wait());

    prepare(&mut app, "Default off");
    app.draft.body = "gpgsig -----BEGIN SSH SIGNATURE-----".into();
    commit(&mut app, "Commit Changes to 1 File");
    assert!(app.signature_verified.is_none());
    assert!(find_label(&frame(&mut app, &ctx, vec![]), ctx.screen_rect(), "Signed").is_none());
    git(&root, &["config", "commit.gpgSign", "yes"]).unwrap();
    prepare(&mut app, "Unsigned once");
    toggle_options(&mut app, true);
    click_label(&mut app, &ctx, "Sign this commit");
    assert_eq!(app.draft.signing_override, Some(false));
    toggle_options(&mut app, false);
    commit(&mut app, "Commit Changes to 1 File");
    assert!(app.signature_verified.is_none());
    prepare(&mut app, "Default on");
    toggle_options(&mut app, true);
    click_label(&mut app, &ctx, "Sign this commit");
    click_label(&mut app, &ctx, "Sign this commit");
    assert_eq!(app.draft.signing_override, None);
    toggle_options(&mut app, true);
    commit(&mut app, "Commit Changes to 1 File");
    assert!(*app.signature_verified.as_ref().unwrap().wait());

    git(&root, &["config", "commit.gpgSign", "off"]).unwrap();
    fs::remove_file(&key).unwrap();
    prepare(&mut app, "Keep this draft");
    let before = app.repo.head.clone();
    toggle_options(&mut app, false);
    click_label(&mut app, &ctx, "Sign this commit");
    app.commit(false);
    wait_for_job(&mut app);
    assert!(app.error.is_some());
    assert_eq!(app.repo.head, before);
    assert_eq!(app.draft.title, "Keep this draft");
    assert_eq!(app.draft.signing_override, Some(true));
    assert!(app.repo.changes.iter().any(|change| change.staged()));
}

#[cfg(unix)]
fn install_hook(path: &Path, script: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, script).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn finder_commit_hooks_can_use_tools_from_the_login_shell() {
    if let Some(repo) = std::env::var_os("GITGUI_FINDER_HOOK_REPO") {
        let output = crate::git::console_output(
            Path::new(&repo),
            &["commit", "--allow-empty", "-m", "Checked"],
            None,
        )
        .unwrap();
        assert!(output.contains("Project check passed"), "{output}");
        assert!(
            output.contains("Git hooks completed: pre-commit"),
            "{output}"
        );
        return;
    }

    let tmp = temp();
    let repo = tmp.path().join("repo");
    let tools = tmp.path().join("tools with spaces");
    fs::create_dir(&repo).unwrap();
    fs::create_dir(&tools).unwrap();
    init(&repo);
    install_hook(
        &tools.join("project-check"),
        "#!/bin/sh\necho 'Project check passed'\n",
    );
    install_hook(&tools.join("pre-commit"), "#!/bin/sh\nexec project-check\n");
    let config = tmp.path().join("global.gitconfig");
    fs::write(&config, "[core]\n\thooksPath = ../tools with spaces\n").unwrap();
    fs::write(
        tmp.path().join(".zshrc"),
        "echo 'Starting shell'\nexport PATH=\"$ZDOTDIR/tools with spaces:$PATH\"\n",
    )
    .unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "tests::finder_commit_hooks_can_use_tools_from_the_login_shell",
            "--nocapture",
        ])
        .env("GITGUI_FINDER_HOOK_REPO", &repo)
        .env("GIT_CONFIG_GLOBAL", &config)
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env("SHELL", "/bin/zsh")
        .env("ZDOTDIR", tmp.path())
        .env_remove("TERM")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(unix)]
#[test]
fn custom_hooks_can_edit_or_reject_commits_and_report_other_git_actions() {
    let tmp = temp();
    let repo = tmp.path();
    init(repo);
    change(repo, "file", "base", "Base");
    git(repo, &["switch", "-c", "topic"]).unwrap();
    change(repo, "other", "other", "Topic");
    git(repo, &["switch", "main"]).unwrap();
    let hooks = repo.join(".git/team hooks");
    fs::create_dir(&hooks).unwrap();
    git(repo, &["config", "core.hooksPath", ".git/team hooks"]).unwrap();
    for (name, body) in [
        (
            "pre-commit",
            "git diff --cached --quiet -- file && exit 1\nexit 0",
        ),
        ("prepare-commit-msg", "echo 'Prepared by hook' >> \"$1\""),
        (
            "commit-msg",
            "grep -q '^Reject$' \"$1\" && exit 14\ngrep -q '^Prepared by hook$' \"$1\"",
        ),
        ("post-commit", "exit 17"),
        ("pre-rebase", "exit 23"),
        ("post-checkout", "echo \"checkout $3\""),
    ] {
        install_hook(
            &hooks.join(name),
            &format!("#!/bin/sh\necho {name} >> .git/hooks-ran\n{body}\n"),
        );
    }
    fs::write(repo.join("file"), "staged").unwrap();
    git(repo, &["add", "file"]).unwrap();
    let mut app = Workspace::new(
        &egui::Context::default(),
        Some(repo.into()),
        Some(repo.join("frame.png")),
    );
    let base = app.repo.head.clone();
    app.draft.title = "Reject".into();
    app.commit(false);
    wait_for_job(&mut app);
    assert_eq!(
        app.logs[app.error.unwrap()].error_summary.as_deref(),
        Some("commit-msg: Git hook exited with 14")
    );
    assert_eq!(app.repo.head, base);
    assert_eq!(app.draft.title, "Reject");
    assert_eq!(git(repo, &["show", ":file"]).unwrap(), "staged");

    app.draft.title = "Accept".into();
    app.commit(false);
    wait_for_job(&mut app);
    let log = app.logs.last().unwrap();
    assert!(log.error_summary.is_none());
    assert!(log
        .details
        .text
        .contains("post-commit: Git hook exited with 17"));
    assert!(app.draft.title.is_empty());
    assert_eq!(
        git(repo, &["log", "-1", "--format=%B"]).unwrap(),
        "Accept\nPrepared by hook"
    );
    let head = app.repo.head.clone();
    let error = rebase::run(repo, &["rebase", "topic"]).unwrap_err();
    assert!(
        error.starts_with("pre-rebase: Git hook exited with 23"),
        "{error}"
    );
    assert_eq!(git(repo, &["rev-parse", "HEAD"]).unwrap(), head);
    let checkout = action(repo, Action::Checkout, &["topic"]).unwrap();
    assert!(checkout.contains("checkout 1"));
    assert!(checkout.contains("Git hooks completed: post-checkout"));
    assert_eq!(
        fs::read_to_string(repo.join(".git/hooks-ran"))
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        [
            "pre-commit",
            "prepare-commit-msg",
            "commit-msg",
            "pre-commit",
            "prepare-commit-msg",
            "commit-msg",
            "post-commit",
            "pre-rebase",
            "post-checkout",
        ]
    );
}

#[cfg(unix)]
#[test]
fn hook_and_push_failures_keep_their_output_and_the_local_commit() {
    let tmp = temp();
    let p = tmp.path().join("working");
    fs::create_dir(&p).unwrap();
    init(&p);
    change(&p, "notes", "original", "Base");
    let base = git(&p, &["rev-parse", "HEAD"]).unwrap();
    let remote = tmp.path().join("upstream.git");
    git(tmp.path(), &["init", "--bare", remote.to_str().unwrap()]).unwrap();
    git(&p, &["remote", "add", "origin", remote.to_str().unwrap()]).unwrap();
    git(&p, &["push", "-u", "origin", "main"]).unwrap();
    fs::write(p.join("notes"), "staged").unwrap();
    let hook = p.join(".git/hooks/pre-commit");
    install_hook(&hook, include_str!("../tests/fixtures/pre-commit.sh"));
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(p.clone()), Some(tmp.path().join("frame.png")));
    app.stage_all(true);
    wait_for_job(&mut app);
    app.draft = serde_json::from_str(
        r#"{"title":"test hook","body":"Saved draft","push":true,"sign":true,"signoff":true}"#,
    )
    .unwrap();
    click_label(&mut app, &ctx, "Commit Changes to 1 File");
    wait_for_job(&mut app);
    let entry = &app.logs[app.error.unwrap()];
    assert!(entry.header.text.ends_with("ERROR  working  Commit"));
    assert_eq!(
        entry.error_summary.as_deref(),
        Some("pre-commit: Git hook exited with 3")
    );
    for text in [
        "│ 🥊 lefthook  v2.2.4   hook:  pre-commit │",
        "♦ Types generated in .nuxt.",
        "✖ 2 problems (2 errors, 0 warnings)",
        "✔️ npm run typecheck",
        "🥊 npm run lint",
        "exit status: 1",
    ] {
        assert!(entry.details.text.contains(text), "{}", entry.details.text);
    }
    assert_eq!(app.draft.title, "test hook");
    assert_eq!(app.repo.head, base);
    assert!(app.dialog.is_none() && !app.logs_open);
    if let Some(dir) = std::env::var_os("GITGUI_ACTIVITY_SHOTS") {
        let dir = std::path::PathBuf::from(dir);
        for (name, log) in [("error-banner.png", false), ("activity-log.png", true)] {
            let path = dir.join(name);
            let ctx = egui::Context::default();
            let mut preview = Workspace::new(&ctx, Some(p.clone()), Some(path.clone()));
            preview.draft = app.draft.clone();
            preview.logs = app.logs.clone();
            preview.error = app.error;
            preview.logs_open = log;
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1717., 1028.));
            let mut input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(2.);
            screenshot::render_workspace(&path, &ctx, &mut preview, input).unwrap();
        }
    }
    click_label(&mut app, &ctx, "View Log");
    let view = frame(&mut app, &ctx, vec![]);
    let area = ctx.memory(|m| m.area_rect("activity-logs").unwrap());
    let error = &app.logs[app.error.unwrap()];
    let stage = label_position(&view, area, &app.logs[1].header.text);
    assert!(app.logs[1]
        .header
        .text
        .ends_with("working  Stage all files"));
    assert!(stage.y < label_position(&view, area, &error.header.text).y);
    assert!(label_position(&view, area, &error.details.text).y > stage.y);
    assert!(
        find_label(&view, area, "Repository").is_none()
            && find_label(&view, area, "Application").is_none()
    );
    frame(&mut app, &ctx, vec![egui::Event::Text("git status".into())]);
    assert_eq!(app.draft.title, "test hook");
    press(&mut app, &ctx, egui::Key::Escape);
    assert!(!app.logs_open && app.error.is_some());
    let next_log = app.logs.len();
    click_label(&mut app, &ctx, "Dismiss");
    assert!(app.error.is_none());
    assert_eq!(app.logs.len(), next_log);

    fs::write(&hook, "#!/bin/sh\necho 'Checks passed' >&2\n").unwrap();
    let offline = tmp.path().join("offline.git");
    fs::rename(&remote, &offline).unwrap();
    app.commit(false);
    wait_for_job(&mut app);
    assert_ne!(app.repo.head, base);
    assert!(app.error.is_none());
    assert_eq!(
        git(&p, &["log", "-1", "--format=%B"]).unwrap(),
        "test hook\n\nSaved draft"
    );
    assert!(app.draft.title.is_empty());
    let commit = &app.logs[next_log];
    assert!(commit.error_summary.is_none() && commit.header.text.ends_with("working  Commit"));
    assert!(
        commit.details.text.find("Checks passed").unwrap()
            < commit.details.text.find("test hook").unwrap()
    );
    app.transfer(Action::Push);
    wait_for_job(&mut app);
    let push = &app.logs[app.error.unwrap()];
    assert!(
        push.header.text.ends_with("ERROR  working  Push") && push.details.text.contains("fatal:")
    );
    assert_eq!(git(&offline, &["rev-parse", "main"]).unwrap(), base);
    fs::rename(&offline, &remote).unwrap();
    let pre_push = p.join(".git/hooks/pre-push");
    install_hook(
        &pre_push,
        "#!/bin/sh\necho '[rejected] non-fast-forward' >&2\nexit 9\n",
    );
    app.transfer(Action::Push);
    wait_for_job(&mut app);
    assert_eq!(
        app.logs[app.error.unwrap()].error_summary.as_deref(),
        Some("pre-push: Git hook exited with 9")
    );
    assert!(app.dialog.is_none());
    assert_eq!(git(&remote, &["rev-parse", "main"]).unwrap(), base);
    fs::remove_file(pre_push).unwrap();
    app.transfer(Action::Push);
    wait_for_job(&mut app);
    assert_eq!(git(&remote, &["rev-parse", "main"]).unwrap(), app.repo.head);
    assert_eq!(app.logs.len(), next_log + 4);
    let push = app.logs.last().unwrap();
    assert!(
        push.error_summary.is_none() && push.details.text.contains(" -> main"),
        "{}",
        push.details.text
    );
    let push_header = push.header.text.clone();
    app.open(&remote, workspace::OpenIn::NewTab);
    frame(&mut app, &ctx, vec![]);
    let footer = egui::containers::panel::PanelState::load(&ctx, "status-bar".into())
        .unwrap()
        .rect;
    click(&mut app, &ctx, footer.right() - 120., footer.center().y);
    assert!(app.logs_open);
    let view = frame(&mut app, &ctx, vec![]);
    let last = &app.logs.last().unwrap().header.text;
    assert!(last.ends_with("upstream.git  Open repository"));
    assert!(label_position(&view, area, &push_header).y < label_position(&view, area, last).y);
}

#[test]
fn profile_and_footer_controls_work_without_a_repository_and_show_the_live_zoom() {
    let tmp = temp();
    init(tmp.path());
    let ctx = egui::Context::default();
    let mut app = Workspace::new(
        &ctx,
        Some(tmp.path().into()),
        Some(tmp.path().join("frame.png")),
    );
    app.close_tab(tmp.path());
    let view = frame(&mut app, &ctx, vec![]);
    let screen = ctx.screen_rect();
    let footer = egui::containers::panel::PanelState::load(&ctx, "status-bar".into())
        .unwrap()
        .rect;
    assert_eq!(footer.left_bottom(), screen.left_bottom());
    assert_eq!(footer.size(), egui::vec2(screen.width(), 26.));
    label_position(&view, footer, "100%");

    let logs_button = egui::pos2(footer.right() - 120., footer.center().y);
    ctx.style_mut(|style| style.interaction.tooltip_delay = 0.);
    frame(&mut app, &ctx, vec![egui::Event::PointerMoved(logs_button)]);
    label_position(&frame(&mut app, &ctx, vec![]), screen, "Logs");

    click(&mut app, &ctx, footer.right() - 89., footer.center().y);
    assert!(matches!(app.dialog, Some(workspace::Dialog::Help)));
    press(&mut app, &ctx, egui::Key::Escape);
    click_label(&mut app, &ctx, "100%");
    let menu = frame(&mut app, &ctx, vec![]);
    assert!(label_position(&menu, screen, "125%").y < footer.top());
    click_label(&mut app, &ctx, "125%");
    assert_eq!(ctx.zoom_factor(), 1.25);
    assert_eq!(app.prefs.zoom, 1.25);
    label_position(&frame(&mut app, &ctx, vec![]), footer, "125%");
    press_with_modifiers(&mut app, &ctx, egui::Key::Num0, egui::Modifiers::COMMAND);
    label_position(&frame(&mut app, &ctx, vec![]), footer, "100%");

    let tabs = egui::containers::panel::PanelState::load(&ctx, "tabs".into())
        .unwrap()
        .rect;
    click(&mut app, &ctx, tabs.right() - 20., tabs.center().y);
    assert!(app.dialog.is_none());
    let menu = frame(&mut app, &ctx, vec![]);
    assert!(find_label(&menu, screen, "SSH settings").is_none());
    assert!(label_position(&menu, screen, "Edit Git configuration").y > tabs.bottom());
    click_label(&mut app, &ctx, "Edit Git configuration");
    assert!(!ctx.memory(|m| m.any_popup_open()));
    let view = frame(&mut app, &ctx, vec![]);
    let settings = ctx.memory(|m| m.area_rect("main-dialog").unwrap());
    for handle in [
        label_position(&view, settings, "Git configuration"),
        settings.right_bottom() - egui::vec2(2., 2.),
        settings.left_center(),
    ] {
        drag(&mut app, &ctx, handle, handle + egui::vec2(73., 42.));
        assert_eq!(ctx.memory(|m| m.area_rect("main-dialog")), Some(settings));
    }
    click_label(&mut app, &ctx, "Cancel");
    assert!(app.dialog.is_none());
}

#[test]
fn view_log_reveals_an_earlier_error_and_dismiss_keeps_the_entire_transcript() {
    let tmp = temp();
    init(tmp.path());
    let ctx = egui::Context::default();
    let mut app = Workspace::new(
        &ctx,
        Some(tmp.path().into()),
        Some(tmp.path().join("frame.png")),
    );
    app.report_error("Push", "error: push rejected");
    app.report_error("Fetch", "\x1b[31mfatal: remote unavailable 🥊\x1b[0m");
    for n in 1..=80 {
        app.log_activity("Stage file", &format!("file-{n}.txt"));
    }
    frame(&mut app, &ctx, vec![]);
    click_label(&mut app, &ctx, "View Log");
    let view = frame(&mut app, &ctx, vec![]);
    let area = ctx.memory(|m| m.area_rect("activity-logs").unwrap());
    assert!(find_label(&view, area, "fatal: remote unavailable 🥊").is_some());
    assert!(find_label(&view, area, "file-80.txt").is_none());

    press(&mut app, &ctx, egui::Key::Escape);
    click_label(&mut app, &ctx, "Dismiss");
    assert!(app.error.is_none());
    let footer = egui::containers::panel::PanelState::load(&ctx, "status-bar".into())
        .unwrap()
        .rect;
    click(&mut app, &ctx, footer.right() - 120., footer.center().y);
    let view = frame(&mut app, &ctx, vec![]);
    let title = label_position(&view, area, "Logs");
    let copy = egui::pos2(area.right() - 16. - 1.5 * 26., title.y);
    let button_event = |pressed| egui::Event::PointerButton {
        pos: copy,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::PointerMoved(copy), button_event(true)],
    );
    let clicked = frame(&mut app, &ctx, vec![button_event(false)]);
    let copied = clicked
        .platform_output
        .commands
        .iter()
        .find_map(|cmd| match cmd {
            egui::OutputCommand::CopyText(text) => Some(text),
            _ => None,
        })
        .expect("Copy log should copy the combined transcript");
    assert!(copied.contains("error: push rejected"));
    assert!(copied.contains("fatal: remote unavailable 🥊") && copied.ends_with("file-80.txt"));
    assert!(!copied.contains('\x1b'));
}

#[test]
fn graph_avatars_follow_the_author_across_layouts_and_restarts() {
    let tmp = temp();
    let repo = tmp.path().join("repo");
    fs::create_dir(&repo).unwrap();
    init(&repo);
    git(&repo, &["config", "user.name", "Алла Тест"]).unwrap();
    change(&repo, "notes", "one", "First");
    git(&repo, &["config", "user.name", "Test"]).unwrap();
    git(&repo, &["config", "user.email", "Test@Example.Invalid"]).unwrap();
    change(&repo, "notes", "two", "Second");
    git(&repo, &["config", "user.email", "other@example.invalid"]).unwrap();
    change(&repo, "notes", "three", "Third");
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(repo.clone()), Some(tmp.path().join("frame.png")));
    app.prefs = serde_json::from_value(serde_json::json!({
        "author": true, "date": true, "sha": true
    }))
    .unwrap();
    let photo_dir = tmp.path().join("avatars");
    app.avatars = avatar::Avatars::new(photo_dir.clone());
    let draw = |app: &mut Workspace, width: f32| {
        let screen_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 360.));
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.center(ui));
            },
        );
        assert!(!output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "AUTHOR")));
        let nodes: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.corner_radius.nw == 9 && r.rect.width() == 18. => Some(r),
                _ => None,
            })
            .enumerate()
            .map(|(i, r)| {
                if r.brush.is_none() {
                    label_position(&output, r.rect, ["T", "T", "АТ"][i]);
                }
                (r.fill, r.brush.as_ref().map(|b| b.fill_texture_id))
            })
            .collect();
        assert_eq!(nodes.len(), 3);
        assert_ne!(nodes[0], nodes[1]);
        assert_eq!(nodes[1], nodes[2]);
        (nodes, output.textures_delta)
    };
    let (wide, _) = draw(&mut app, 1100.);
    assert!(wide.iter().all(|(_, photo)| photo.is_none()));
    assert_eq!(draw(&mut app, 310.).0, wide);

    // Older versions saved test@example.invalid's portrait under this filename.
    fs::create_dir(&photo_dir).unwrap();
    image::RgbImage::from_pixel(96, 96, image::Rgb([216, 44, 80]))
        .save(photo_dir.join("528c4244550d03ea.png"))
        .unwrap();
    app.avatars = avatar::Avatars::new(photo_dir);
    let (restored, textures) = draw(&mut app, 750.);
    assert_eq!(restored[0], wide[0]);
    let photo = &textures
        .set
        .iter()
        .find(|(id, _)| Some(*id) == restored[1].1)
        .unwrap()
        .1
        .image;
    assert_eq!(photo.size(), [96, 96]);
    assert!(
        matches!(photo, egui::ImageData::Color(pixels) if pixels.pixels[0].r() > 210 && pixels.pixels[0].g() < 50)
    );
    assert!(git(&repo, &["status", "--porcelain"]).unwrap().is_empty());
}

fn frame(a: &mut Workspace, ctx: &egui::Context, events: Vec<egui::Event>) -> egui::FullOutput {
    frame_with_modifiers(a, ctx, events, egui::Modifiers::NONE)
}
fn frame_with_modifiers(
    a: &mut Workspace,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
    modifiers: egui::Modifiers,
) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1251., 800.),
        )),
        events,
        modifiers,
        ..Default::default()
    };
    ctx.run(input, |c| a.tick(c))
}
fn click(a: &mut Workspace, c: &egui::Context, x: f32, y: f32) {
    pointer_click(a, c, egui::pos2(x, y), egui::PointerButton::Primary);
}
fn pointer_click(
    a: &mut Workspace,
    c: &egui::Context,
    pos: egui::Pos2,
    button: egui::PointerButton,
) {
    modified_click(a, c, pos, button, egui::Modifiers::NONE);
}
fn modified_click(
    a: &mut Workspace,
    c: &egui::Context,
    pos: egui::Pos2,
    button: egui::PointerButton,
    modifiers: egui::Modifiers,
) {
    frame(a, c, vec![egui::Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        frame_with_modifiers(
            a,
            c,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    pressed,
                    button,
                    modifiers,
                },
            ],
            modifiers,
        );
    }
    frame(a, c, vec![]);
}
fn label_rect(output: &egui::FullOutput, area: egui::Rect, label: &str) -> Option<egui::Rect> {
    output.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == label => {
            let rect = t.visual_bounding_rect();
            area.contains(rect.center()).then_some(rect)
        }
        _ => None,
    })
}
fn find_label(output: &egui::FullOutput, area: egui::Rect, label: &str) -> Option<egui::Pos2> {
    label_rect(output, area, label).map(|r| r.center())
}
fn label_position(output: &egui::FullOutput, area: egui::Rect, label: &str) -> egui::Pos2 {
    find_label(output, area, label).unwrap_or_else(|| panic!("missing visible label {label}"))
}
fn click_label(app: &mut Workspace, ctx: &egui::Context, label: &str) {
    let pos = label_position(&frame(app, ctx, vec![]), egui::Rect::EVERYTHING, label);
    click(app, ctx, pos.x, pos.y);
}

fn toolbar_icon(output: &egui::FullOutput, toolbar: egui::Rect, name: &str) -> egui::Pos2 {
    // Branch is drawn with three nodes. The other actions use the icon font.
    let mut bounds = egui::Rect::NOTHING;
    for shape in &output.shapes {
        let point = match &shape.shape {
            egui::Shape::Circle(c) if name == "branch" => Some(c.center),
            _ if name == "branch" => None,
            shape => lucide_shape(shape, name).map(glyph_center),
        };
        if let Some(at) = point.filter(|at| toolbar.contains(*at)) {
            bounds.extend_with(at);
        }
    }
    assert!(bounds.is_finite(), "missing toolbar icon {name}");
    bounds.center()
}

fn click_toolbar(app: &mut Workspace, ctx: &egui::Context, name: &str) {
    let output = frame(app, ctx, vec![]);
    let toolbar = egui::containers::panel::PanelState::load(ctx, "toolbar".into())
        .unwrap()
        .rect;
    let pos = toolbar_icon(&output, toolbar, name);
    click(app, ctx, pos.x, pos.y);
}

fn folder_arrow(output: &egui::FullOutput, header: &str) -> Option<egui::Pos2> {
    let title = label_position(output, egui::Rect::EVERYTHING, header);
    output
        .shapes
        .iter()
        .filter_map(|s| lucide_shape(&s.shape, "chevron-up"))
        .map(glyph_center)
        .find(|at| at.x > title.x && (at.y - title.y).abs() < 8.)
}

fn click_folder_button(app: &mut Workspace, ctx: &egui::Context, header: &str, expand: bool) {
    let output = frame(app, ctx, vec![]);
    let arrow = folder_arrow(&output, header).expect("folder button in the header");
    let y = label_position(&output, egui::Rect::EVERYTHING, header).y;
    assert_eq!(arrow.y < y, expand);
    click(app, ctx, arrow.x, y);
}

fn check_file_mode_alignment(output: &egui::FullOutput, panel: egui::Rect) {
    let path = label_position(output, panel, "Path");
    let tree = label_position(output, panel, "Tree");
    assert!(
        (35. ..52.).contains(&(path.x - panel.left())),
        "{panel:?} {path:?}"
    );
    assert!(
        (tree.x - path.x - 58.).abs() < 3. && (tree.y - path.y).abs() <= 1.,
        "{path:?} {tree:?}"
    );
}

#[test]
fn toolbar_shows_centered_icons_without_captions() {
    let tmp = temp();
    init(tmp.path());
    let ctx = egui::Context::default();
    let mut app = Workspace::new(
        &ctx,
        Some(tmp.path().into()),
        Some(tmp.path().join("frame.png")),
    );
    for width in [1251., 640.] {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 600.),
            )),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| app.tick(ctx));
        let toolbar = egui::containers::panel::PanelState::load(&ctx, "toolbar".into())
            .unwrap()
            .rect;
        for label in ["Undo", "Redo", "Pull", "Push", "Branch", "Stash", "Pop"] {
            assert!(find_label(&output, toolbar, label).is_none());
            let at = toolbar_icon(&output, toolbar, &label.to_lowercase());
            assert!(
                (at.y - toolbar.center().y).abs() <= 1.5,
                "{label} at {at:?}"
            );
        }
    }
}

#[test]
fn loaders_animate_at_the_action_and_clear_on_success_or_failure() {
    use crate::activity::notification::Operation;
    use crate::operations::Done;
    let tmp = temp();
    init(tmp.path());
    change(tmp.path(), "notes", "one", "First revision");
    for (action, caption) in [(Action::Fetch, "Fetch"), (Action::Rebase, "Rebasing")] {
        let ctx = egui::Context::default();
        let mut app = Workspace::new(
            &ctx,
            Some(tmp.path().into()),
            Some(tmp.path().join("frame.png")),
        );
        let (release, worker) = std::sync::mpsc::channel();
        app.task(
            Operation::Git(action, String::new()),
            RecordKind::None,
            false,
            move |_| worker.recv().unwrap(),
        );
        if let Some(dir) = std::env::var_os("GITGUI_LOADER_SHOTS") {
            screenshot::render_workspace(
                &Path::new(&dir).join(format!("{action:?}.png")),
                &ctx,
                &mut app,
                Default::default(),
            )
            .unwrap();
        }
        let mut draw = |time, size| {
            let input = egui::RawInput {
                time: Some(time),
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            ctx.run(input, |ctx| app.tick(ctx))
        };
        let full_size = screenshot::WINDOW_SIZE.into();
        draw(2., full_size);
        let start = draw(2.1, full_size);
        let center = if action == Action::Fetch {
            let toolbar = egui::containers::panel::PanelState::load(&ctx, "toolbar".into())
                .unwrap()
                .rect;
            assert!(find_label(&start, toolbar, caption).is_none());
            let center = toolbar_icon(&start, toolbar, "loader-circle");
            assert!((center.y - toolbar.center().y).abs() <= 1.);
            center
        } else {
            let caption_at = label_position(&start, ctx.screen_rect(), caption);
            assert!((caption_at.x - ctx.screen_rect().center().x).abs() < 2.);
            let backdrop = start
                .shapes
                .iter()
                .position(|s| {
                    matches!(&s.shape,
                        egui::Shape::Rect(r) if r.rect == ctx.screen_rect()
                            && r.fill == egui::Color32::from_black_alpha(128)
                    )
                })
                .expect("full-window progress backdrop");
            for label in ["Path", "Tree"] {
                assert!(start.shapes[..backdrop].iter().any(|s| matches!(&s.shape,
                    egui::Shape::Text(t) if t.galley.text() == label && t.fallback_color != egui::Color32::WHITE
                )), "{label} should be dimmed with the rest of the panel");
            }
            caption_at - egui::vec2(0., 66.)
        };
        let angle = |output: &egui::FullOutput| {
            let name = if action == Action::Fetch {
                "loader-circle"
            } else {
                "loader-circle-thin"
            };
            output
                .shapes
                .iter()
                .filter_map(|s| lucide_shape(&s.shape, name))
                .find(|t| glyph_center(t).distance(center) < 10.)
                .map(|t| t.angle)
                .expect("a visible rotating arc")
        };
        assert_ne!(angle(&start), angle(&draw(2.3, full_size)));
        if action == Action::Fetch {
            let compact = draw(2.4, egui::vec2(640., 520.));
            let toolbar = egui::Rect::from_min_max(egui::pos2(0., 34.), egui::pos2(640., 82.));
            let spinner = toolbar_icon(&compact, toolbar, "loader-circle");
            assert!((spinner.y - toolbar.center().y).abs() <= 1.);
            assert!(find_label(&compact, toolbar, "Fetch").is_none());
            assert!(find_label(&compact, toolbar, "Push").is_none());
        }
        let result = if action == Action::Fetch {
            Ok(Done::text("Fetched".into()))
        } else {
            Err("Rebase interrupted".into())
        };
        release.send(result).unwrap();
        wait_for_job(&mut app);
        let done = frame(&mut app, &ctx, vec![]);
        assert!(app.progress().is_none());
        assert!(find_label(&done, ctx.screen_rect(), caption).is_none());
    }
}

#[test]
fn staging_loaders_wait_one_second_and_fit_both_narrow_file_headers() {
    let tmp = temp();
    init(tmp.path());
    change(tmp.path(), "notes", "one", "First revision");
    fs::write(tmp.path().join("notes"), "two").unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(
        &ctx,
        Some(tmp.path().into()),
        Some(tmp.path().join("frame.png")),
    );
    app.prefs.right_width = Some(160.);
    app.select("");
    let input = |time| egui::RawInput {
        time: Some(time),
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(740., 470.),
        )),
        ..Default::default()
    };
    let _ = ctx.run(input(0.), |ctx| app.tick(ctx));
    let (release, worker) = std::sync::mpsc::channel();
    app.task("Stage file", RecordKind::Index, false, move |_| {
        worker.recv().unwrap()
    });
    let before = ctx.run(input(0.9), |ctx| app.tick(ctx));
    let after = ctx.run(input(1.1), |ctx| app.tick(ctx));
    for label in ["(1)", "(0)"] {
        let at = label_position(&after, ctx.screen_rect(), label);
        let rings = |output: &egui::FullOutput| {
            output
                .shapes
                .iter()
                .filter(|s| {
                    lucide_shape(&s.shape, "loader-circle-thin").is_some_and(|t| {
                        let center = glyph_center(t);
                        center.x > at.x
                            && (center.y - at.y).abs() < 2.
                            && s.clip_rect.contains(center)
                    })
                })
                .count()
        };
        assert_eq!(rings(&before), 0);
        assert_eq!(rings(&after), 2);
    }
    release
        .send(Ok(operations::Done::text(String::new())))
        .unwrap();
    wait_for_job(&mut app);
    assert!(app.progress().is_none());
}

#[test]
fn editor_confirmations_preserve_the_draft_and_check_the_disk_again() {
    let tmp = temp();
    init(tmp.path());
    change(tmp.path(), "notes", "original", "First revision");
    let ctx = egui::Context::default();
    let mut app = Workspace::new(
        &ctx,
        Some(tmp.path().into()),
        Some(tmp.path().join("frame.png")),
    );
    app.edit_file("notes".into());
    let Some(workspace::Dialog::EditFile(editor)) = &mut app.dialog else {
        panic!("File editor")
    };
    editor.text = "my draft".into();
    click_label(&mut app, &ctx, "Close");
    click_label(&mut app, &ctx, "Cancel");
    let file = tmp.path().join("notes");
    fs::write(&file, "external edit").unwrap();
    click_label(&mut app, &ctx, "Save");
    fs::write(&file, "later edit").unwrap();
    click_label(&mut app, &ctx, "Save and overwrite");
    assert_eq!(fs::read_to_string(&file).unwrap(), "later edit");
    assert!(
        matches!(&app.dialog, Some(workspace::Dialog::EditFile(editor)) if editor.text == "my draft")
    );
    click_label(&mut app, &ctx, "Save");
    click_label(&mut app, &ctx, "Save and overwrite");
    assert_eq!(fs::read_to_string(&file).unwrap(), "my draft");
    assert!(app.dialog.is_none());
}

#[cfg(unix)]
#[test]
fn git_inherits_local_ssh_agent_even_with_legacy_key_settings() {
    use std::{os::unix::fs::PermissionsExt, path::PathBuf, process::Command};
    let fixture = "GITGUI_TEST_SSH_DIR";
    let Some(dir) = std::env::var_os(fixture) else {
        let tmp = temp();
        let mut path = vec![tmp.path().to_owned()];
        path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::git_inherits_local_ssh_agent_even_with_legacy_key_settings",
                "--nocapture",
            ])
            .env(fixture, tmp.path())
            .env_remove("GITGUI_DATA_DIR")
            .env("HOME", tmp.path())
            .env_remove("XDG_DATA_HOME")
            .env("PATH", std::env::join_paths(path).unwrap())
            .env("SSH_AUTH_SOCK", tmp.path().join("agent.sock"))
            .env("GIT_SSH_COMMAND", "ssh")
            .env("GIT_SSH_VARIANT", "ssh")
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        return;
    };
    let dir = PathBuf::from(dir);
    let repo = dir.join("upstream");
    fs::create_dir(&repo).unwrap();
    init(&repo);
    change(&repo, "file", "one", "First commit");
    let ssh = dir.join("ssh");
    fs::write(
        &ssh,
        r#"#!/bin/sh
printf '%s\n' "$SSH_AUTH_SOCK" "$@" > "$GITGUI_TEST_SSH_DIR/args"
exec git-upload-pack "$GITGUI_TEST_SSH_DIR/upstream"
"#,
    )
    .unwrap();
    fs::set_permissions(ssh, fs::Permissions::from_mode(0o700)).unwrap();
    let check_transport = || {
        assert!(
            git(&repo, &["ls-remote", "ssh://gitgui.test/upstream", "main"])
                .unwrap()
                .contains("refs/heads/main")
        );
        let received = fs::read_to_string(dir.join("args")).unwrap();
        let (socket, args) = received.split_once('\n').unwrap();
        assert_eq!(Path::new(socket), dir.join("agent.sock"));
        assert!(!args
            .lines()
            .any(|arg| matches!(arg, "-i" | "IdentityAgent=none" | "IdentitiesOnly=yes")));
    };
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(repo.clone()), None);
    check_transport();
    app.prefs.zoom = 1.25;
    app.save();
    #[cfg(target_os = "macos")]
    let session = dir.join("Library/Application Support/GitGui/session.json");
    #[cfg(not(target_os = "macos"))]
    let session = dir.join(".local/share/GitGui/session.json");
    let read_session =
        || serde_json::from_slice::<serde_json::Value>(&fs::read(&session).unwrap()).unwrap();
    let mut legacy = read_session();
    assert!(legacy.get("ssh").is_none());
    legacy["ssh"] = serde_json::json!({
        "use_agent": false,
        "private_key": dir.join("old_key"),
        "public_key": dir.join("old_key.pub")
    });
    fs::write(&session, serde_json::to_vec(&legacy).unwrap()).unwrap();
    let mut restored = Workspace::new(&ctx, None, None);
    assert_eq!(restored.repo.root, app.repo.root);
    assert_eq!(restored.prefs.zoom, 1.25);
    check_transport();
    restored.save();
    assert!(read_session().get("ssh").is_none());
}

#[test]
fn inspector_sections_keep_their_height_when_dragged_or_filled() {
    let tmp = temp();
    init(tmp.path());
    change(tmp.path(), "tracked", "base", "Initial revision");
    fs::write(tmp.path().join("notes"), "pending").unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(
        &ctx,
        Some(tmp.path().into()),
        Some(tmp.path().join("ui.png")),
    );
    for (op, files, action) in [
        ("", "STAGED FILES", "Type a Message to Commit"),
        ("merge", "Resolved Files (0)", "Commit Merge"),
    ] {
        app.repo.op = op.into();
        app.draft.body.clear();
        let geometry = |app: &mut Workspace| {
            let out = frame(app, &ctx, vec![]);
            let panel = egui::containers::panel::PanelState::load(&ctx, "inspector".into())
                .unwrap()
                .rect;
            check_file_mode_alignment(&out, panel);
            assert!(find_label(&out, panel, "Commit options").is_none());
            assert!(find_label(&out, panel, "Push after committing").is_none());
            assert!(find_label(&out, panel, "Commit and Push").is_none());
            for option in ["Amend previous commit", "Sign this commit"] {
                assert!(find_label(&out, panel, option).is_none());
            }
            let editor = out
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Rect(r)
                        if r.fill == paint::INPUT && panel.contains(r.rect.center()) =>
                    {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .unwrap();
            (
                editor,
                [files, "Commit", action].map(|s| label_position(&out, panel, s)),
            )
        };
        let (editor, rows) = geometry(&mut app);
        assert!((editor.height() - 145.).abs() <= 1., "{op} {editor:?}");
        let divider = egui::pos2(editor.center().x, rows[1].y - 23.);
        let hover = frame(&mut app, &ctx, vec![egui::Event::PointerMoved(divider)]);
        assert_ne!(
            hover.platform_output.cursor_icon,
            egui::CursorIcon::ResizeVertical
        );
        drag(&mut app, &ctx, divider, divider - egui::vec2(0., 90.));
        app.draft.body = "A long description\n".repeat(80);
        let (after, positions) = geometry(&mut app);
        assert!(editor.min.distance(after.min) < 0.5 && editor.max.distance(after.max) < 0.5);
        assert!(rows
            .into_iter()
            .zip(positions)
            .all(|(a, b)| a.distance(b) < 0.5));
        let small = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(740., 470.));
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(small),
                ..Default::default()
            },
            |ctx| app.tick(ctx),
        );
        assert!((small.bottom() - label_position(&out, small, action).y - 56.).abs() < 4.);
    }

    app.repo.op.clear();
    app.select(&app.repo.head.clone());
    let file_list_top = |app: &mut Workspace| {
        let out = frame(app, &ctx, vec![]);
        label_position(&out, egui::Rect::EVERYTHING, "Path").y
    };
    let top = file_list_top(&mut app);
    app.message = "A long commit message\n".repeat(80);
    assert!((file_list_top(&mut app) - top).abs() < 0.5);
}

#[test]
fn commit_summary_scrolls_clear_of_the_character_count() {
    let tmp = temp();
    let root = tmp.path().join("repo");
    fs::create_dir(&root).unwrap();
    init(&root);
    change(&root, "notes", "one", "agents");
    fs::write(root.join("notes"), "two").unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root), Some(tmp.path().join("frame.png")));
    let check = |out: &egui::FullOutput, id: &str, count: &str| {
        let row = ctx.read_response(egui::Id::new(id)).unwrap().rect;
        let label = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == count && row.contains(t.pos) => Some(t),
                _ => None,
            })
            .unwrap();
        let ink = if count.starts_with('-') {
            paint::WARNING
        } else {
            paint::DIM
        };
        assert_eq!(label.fallback_color, ink);
        let counter = label.visual_bounding_rect();
        let input = out.platform_output.ime.as_ref().unwrap();
        assert!(
            input.rect.right() + 5. <= counter.left(),
            "{input:?} {counter:?}"
        );
        assert!(input.cursor_rect.right() + 5. <= counter.left());
        assert!(counter.right() <= row.right() - 5.);
    };

    app.prefs.right_width = Some(488.);
    app.focus_message = true;
    frame(&mut app, &ctx, vec![]);
    let summary = "вфы".repeat(15);
    let typed = frame(&mut app, &ctx, vec![egui::Event::Text(summary.clone())]);
    if let Some(path) = std::env::var_os("GITGUI_COMMIT_SUMMARY_SCREENSHOT") {
        let ctx = egui::Context::default();
        let mut preview =
            Workspace::new(&ctx, Some(app.repo.root.clone()), Some(path.clone().into()));
        preview.prefs.right_width = Some(488.);
        preview.focus_message = true;
        screenshot::render_with_events(
            Path::new(&path),
            &ctx,
            &mut preview,
            Default::default(),
            |n| {
                if n == 115 {
                    vec![egui::Event::Text(summary.clone())]
                } else {
                    vec![]
                }
            },
        )
        .unwrap();
    }
    check(&typed, "commit-summary", "27");
    let pasted = frame(&mut app, &ctx, vec![egui::Event::Paste("я".repeat(2000))]);
    check(&pasted, "commit-summary", "-1973");
    assert_eq!(app.draft.title.chars().count(), 2045);

    let tip = app.repo.head.clone();
    app.select(&tip);
    app.edit_commit(&tip, rebase::CommitAction::Reword);
    let edited = ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(720., 560.),
            )),
            events: vec![egui::Event::Text("ш".repeat(66))],
            ..Default::default()
        },
        |ctx| app.tick(ctx),
    );
    check(&edited, "edit-commit-message", "0");
}

#[test]
fn working_files_fold_and_stage_from_either_layout() {
    let tmp = temp();
    let root = tmp.path().join("repo");
    fs::create_dir(&root).unwrap();
    init(&root);
    let tracked = ["package-lock.json", "package.json", "README.md"];
    for name in tracked {
        fs::write(root.join(name), "original\n").unwrap();
    }
    git(&root, &["add", "."]).unwrap();
    git(&root, &["commit", "-m", "Initial files"]).unwrap();
    for name in tracked.into_iter().chain(["lefthook.yml"]) {
        fs::write(root.join(name), "updated\n").unwrap();
    }
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.clone()), Some(tmp.path().join("frame.png")));
    app.prefs.working_files = serde_json::from_str(r#"{"reversed":true}"#).unwrap();
    let area = egui::Rect::EVERYTHING;
    let first = frame(&mut app, &ctx, vec![]);
    for (name, count) in [("UNSTAGED FILES", "(4)"), ("STAGED FILES", "(0)")] {
        let title = label_rect(&first, area, name).unwrap();
        let count = label_rect(&first, area, count).unwrap();
        assert!((1.0..=8.0).contains(&(count.left() - title.right())));
        assert!((count.center().y - title.center().y).abs() < 2.);
    }
    assert!(
        label_rect(&first, area, "Stage All Changes")
            .unwrap()
            .left()
            > label_rect(&first, area, "(4)").unwrap().right()
    );
    assert!(find_label(&first, area, "A").is_none() && find_label(&first, area, "Z").is_none());
    let rows = [
        "lefthook.yml",
        "package-lock.json",
        "package.json",
        "README.md",
    ]
    .map(|name| label_position(&first, area, name));
    assert!(
        rows.windows(2)
            .all(|pair| (pair[1].y - pair[0].y - 29.).abs() <= 2.),
        "{rows:?}"
    );
    if let Some(path) = std::env::var_os("GITGUI_WORKING_FILES_SCREENSHOT") {
        let path = std::path::PathBuf::from(path);
        let ctx = egui::Context::default();
        let mut preview = Workspace::new(&ctx, Some(root.clone()), Some(path.clone()));
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1717., 1028.),
            )),
            ..Default::default()
        };
        screenshot::render_workspace(&path, &ctx, &mut preview, input).unwrap();
    }
    click_label(&mut app, &ctx, "lefthook.yml");
    let added = frame(&mut app, &ctx, vec![]);
    assert!(added
        .shapes
        .iter()
        .filter_map(|s| lucide_shape(&s.shape, "added"))
        .any(|t| t.fallback_color == file_list::FILE_ADDED && glyph_center(t).x < 30.));
    press(&mut app, &ctx, egui::Key::Escape);
    click_label(&mut app, &ctx, "UNSTAGED FILES");
    assert!(find_label(&frame(&mut app, &ctx, vec![]), area, "README.md").is_none());
    click_label(&mut app, &ctx, "UNSTAGED FILES");
    click_label(&mut app, &ctx, "Stage All Changes");
    wait_for_job(&mut app);
    assert!(app.repo.changes.iter().all(git::Change::staged));
    click_label(&mut app, &ctx, "Unstage All Changes");
    wait_for_job(&mut app);
    assert!(git(&root, &["diff", "--cached", "--name-only"])
        .unwrap()
        .is_empty());

    fs::create_dir(root.join("docs")).unwrap();
    let new_file = root.join("docs/guide.txt");
    fs::write(&new_file, "in index\n").unwrap();
    git(&root, &["add", "docs/guide.txt"]).unwrap();
    fs::write(&new_file, "in working tree\n").unwrap();
    app.refresh(false);
    click_label(&mut app, &ctx, "Tree");
    click_folder_button(&mut app, &ctx, "UNSTAGED FILES", true);
    let tree = frame(&mut app, &ctx, vec![]);
    assert_eq!(
        tree.shapes
            .iter()
            .filter(|s| matches!(&s.shape,
        egui::Shape::Text(t) if t.galley.text() == "guide.txt"))
            .count(),
        1
    );
    click_label(&mut app, &ctx, "guide.txt");
    assert!(
        matches!(&app.view, workspace::View::Diff(d) if d.side == Side::Work && d.file.x == 'A' && d.file.y == 'M')
    );
    let modified = frame(&mut app, &ctx, vec![]);
    assert!(modified
        .shapes
        .iter()
        .filter_map(|s| lucide_shape(&s.shape, "modified"))
        .any(|t| t.fallback_color == egui::Color32::from_rgb(212, 158, 84)));
    press(&mut app, &ctx, egui::Key::Escape);
    let tree = frame(&mut app, &ctx, vec![]);
    let guide = label_position(&tree, area, "guide.txt");
    let panel = egui::containers::panel::PanelState::load(&ctx, "inspector".into())
        .unwrap()
        .rect;
    click(&mut app, &ctx, panel.right() - 24., guide.y);
    wait_for_job(&mut app);
    assert_eq!(
        git(&root, &["show", ":docs/guide.txt"]).unwrap(),
        "in working tree"
    );
}

#[test]
fn commit_files_switch_between_paths_and_collapsible_folders() {
    let tmp = temp();
    let root = tmp.path().join("repo");
    for dir in ["app/shared", "docs/shared"] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    init(&root);
    for file in [
        "README.md",
        "app/shared/index.txt",
        "docs/shared/index.txt",
        "notes",
        "untouched.txt",
    ] {
        fs::write(root.join(file), format!("Original {file}\n")).unwrap();
    }
    git(&root, &["add", "."]).unwrap();
    git(&root, &["commit", "-m", "First revision"]).unwrap();
    let base = git(&root, &["rev-parse", "HEAD"]).unwrap();
    git(&root, &["mv", "README.md", "GUIDE.md"]).unwrap();
    for file in ["app/shared/index.txt", "docs/shared/index.txt"] {
        fs::write(root.join(file), format!("New contents for {file}\n")).unwrap();
    }
    for file in ["app/shared/outline.txt", "app/summary.md"] {
        fs::write(root.join(file), format!("Added {file}\n")).unwrap();
    }
    fs::remove_file(root.join("notes")).unwrap();
    fs::create_dir(root.join("notes")).unwrap();
    fs::write(root.join("notes/today.txt"), "Today\n").unwrap();
    git(&root, &["add", "-A"]).unwrap();
    git(&root, &["commit", "-m", "Update guides"]).unwrap();
    let revision = git(&root, &["rev-parse", "HEAD"]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(
        &ctx,
        Some(root.clone()),
        Some(tmp.path().join("window.png")),
    );
    app.prefs.commit_files = serde_json::from_str(r#"{"tree":false,"descending":true}"#).unwrap();
    let area = egui::Rect::EVERYTHING;
    let output = frame(&mut app, &ctx, vec![]);
    let panel = egui::containers::panel::PanelState::load(&ctx, "inspector".into())
        .unwrap()
        .rect;
    let gutter = panel.left() + 12.;
    let far_right = panel.right() - 24.;
    let folder = label_position(&output, area, "app/shared");
    let file = label_position(&output, area, "index.txt");
    assert!(folder_arrow(&output, "Tree").is_none());
    assert!(
        folder.x < file.x && (folder.y - file.y).abs() < 3.,
        "parent {folder:?}, filename {file:?}"
    );
    assert!(find_label(&output, area, "untouched.txt").is_none());
    let guide = label_position(&output, area, "GUIDE.md");
    click(&mut app, &ctx, far_right, guide.y);
    assert!(
        matches!(&app.view, workspace::View::Diff(d) if d.file.old.as_deref() == Some(Path::new("README.md")) && matches!(&d.side, Side::Commit(id) if id == &revision))
    );
    press(&mut app, &ctx, egui::Key::Escape);
    click_label(&mut app, &ctx, "Tree");
    let output = frame(&mut app, &ctx, vec![]);
    let mode = label_position(&output, panel, "Tree");
    assert!(folder_arrow(&output, "Tree").is_some());
    assert!(find_label(&output, panel, "Expand all").is_none());
    assert!(label_position(&output, panel, "app").y - mode.y < 34.);
    if let Some(path) = std::env::var_os("GITGUI_COMMIT_TREE_SCREENSHOT") {
        let path = PathBuf::from(path);
        let ctx = egui::Context::default();
        let mut preview = Workspace::new(&ctx, Some(root.clone()), Some(path.clone()));
        preview.prefs.commit_files.tree = true;
        screenshot::render_workspace(&path, &ctx, &mut preview, Default::default()).unwrap();
    }
    let counts_on_row = |out: &egui::FullOutput, name: &str| {
        let pos = label_position(out, area, name);
        out.shapes
            .iter()
            .filter_map(|s| {
                let egui::Shape::Text(t) = &s.shape else {
                    return None;
                };
                let at = t.visual_bounding_rect().center();
                if at.x <= pos.x || (at.y - pos.y).abs() > 8. {
                    return None;
                }
                t.galley.text().parse::<usize>().ok()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(counts_on_row(&output, "app"), [1, 2]);
    assert_eq!(counts_on_row(&output, "docs"), [1]);
    assert!(find_label(&output, area, "index.txt").is_none());
    assert!(label_position(&output, area, "GUIDE.md").y > label_position(&output, area, "docs").y);
    // Both the deleted file and the new folder are named "notes".
    assert_eq!(
        output
            .shapes
            .iter()
            .filter(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "notes"))
            .count(),
        2
    );
    let app_folder = label_position(&output, area, "app");
    click(&mut app, &ctx, far_right, app_folder.y);
    let partial = frame(&mut app, &ctx, vec![]);
    for (frame, symbol) in [(&output, "folder"), (&partial, "folder-open")] {
        let name = label_rect(frame, panel, "app").unwrap();
        let beside =
            egui::Rect::from_min_max(name.left_top() - egui::vec2(16., 0.), name.left_bottom());
        let icon = frame
            .shapes
            .iter()
            .filter_map(|s| lucide_shape(&s.shape, symbol))
            .find(|icon| beside.contains(glyph_center(icon)))
            .unwrap_or_else(|| panic!("missing {symbol} beside {name:?}"));
        assert_eq!(icon.fallback_color, paint::MUTED);
    }
    assert!(counts_on_row(&partial, "app").is_empty());
    assert_eq!(counts_on_row(&partial, "shared"), [1, 1]);
    assert!(find_label(&partial, area, "index.txt").is_none());
    click_folder_button(&mut app, &ctx, "Tree", true);
    let output = frame(&mut app, &ctx, vec![]);
    assert!(find_label(&output, panel, "Collapse all").is_none());
    let folder = label_position(&output, area, "app");
    let child = label_position(&output, area, "shared");
    let leaf = label_position(&output, area, "index.txt");
    assert!(folder.x < child.x && child.x < leaf.x);
    assert!(find_label(&output, area, "app/shared").is_none());
    assert!(counts_on_row(&output, "shared").is_empty());
    label_position(&output, area, "today.txt");
    click_folder_button(&mut app, &ctx, "Tree", false);
    let output = frame(&mut app, &ctx, vec![]);
    assert!(find_label(&output, area, "shared").is_none());
    assert_eq!(counts_on_row(&output, "app"), [1, 2]);
    click_folder_button(&mut app, &ctx, "Tree", true);
    let output = frame(&mut app, &ctx, vec![]);
    let shared = label_position(&output, area, "shared");
    let hovered = frame(
        &mut app,
        &ctx,
        vec![egui::Event::PointerMoved(egui::pos2(gutter, shared.y))],
    );
    assert_eq!(
        hovered.platform_output.cursor_icon,
        egui::CursorIcon::PointingHand
    );
    assert!(hovered.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Rect(r) if r.fill == paint::ROW_HOVER
            && r.rect.contains(egui::pos2(gutter, shared.y))
            && r.rect.contains(egui::pos2(far_right, shared.y))
    )));
    click(&mut app, &ctx, gutter, shared.y);
    let output = frame(&mut app, &ctx, vec![]);
    let leaf = label_position(&output, area, "index.txt");
    click(&mut app, &ctx, gutter, leaf.y);
    assert!(
        matches!(&app.view, workspace::View::Diff(d) if d.file.path == Path::new("docs/shared/index.txt") && matches!(&d.side, Side::Commit(id) if id == &revision))
    );
    press(&mut app, &ctx, egui::Key::Escape);
    click_label(&mut app, &ctx, "Path");
    let output = frame(&mut app, &ctx, vec![]);
    assert!(find_label(&output, panel, "A").is_none());
    assert!(
        label_position(&output, area, "GUIDE.md").y < label_position(&output, area, "today.txt").y
    );
    click_label(&mut app, &ctx, "Tree");
    app.select(&base);
    let output = frame(&mut app, &ctx, vec![]);
    assert!(
        label_position(&output, area, "notes").y < label_position(&output, area, "README.md").y
    );
    assert_eq!(counts_on_row(&output, "app"), [1]);
    assert!(find_label(&output, area, "today.txt").is_none());

    let ctx = egui::Context::default();
    let mut compact = Workspace::new(&ctx, Some(root), Some(tmp.path().join("compact.png")));
    compact.prefs.right_width = Some(155.);
    compact.prefs.commit_files.tree = true;
    let output = frame(&mut compact, &ctx, vec![]);
    assert!(find_label(&output, area, "Expand all").is_none());
    click_folder_button(&mut compact, &ctx, "Tree", true);
    label_position(&frame(&mut compact, &ctx, vec![]), area, "index.txt");
}

fn drag(app: &mut Workspace, ctx: &egui::Context, from: egui::Pos2, to: egui::Pos2) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    frame(app, ctx, vec![egui::Event::PointerMoved(from)]);
    frame(app, ctx, vec![button(from, true)]);
    frame(app, ctx, vec![egui::Event::PointerMoved(to)]);
    frame(app, ctx, vec![button(to, false)]);
}

fn assert_copied(app: &mut Workspace, ctx: &egui::Context, expected: &str) {
    let out = frame(app, ctx, vec![egui::Event::Copy]);
    let copied: Vec<_> = out
        .platform_output
        .commands
        .iter()
        .filter_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(copied, [expected]);
}

fn code_position(output: &egui::FullOutput, text: &str, column: usize) -> egui::Pos2 {
    output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == text => {
                let cursor = t.galley.pos_from_ccursor(egui::text::CCursor::new(column));
                Some(t.pos + cursor.center().to_vec2())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing code: {text}"))
}

#[test]
fn branch_elbows_meet_the_merge_and_shared_parent_in_the_branch_color() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "base", "base", "Base");
    git(root, &["switch", "-c", "topic"]).unwrap();
    change(root, "topic", "topic", "Topic change");
    git(root, &["switch", "main"]).unwrap();
    change(root, "main", "main", "Main change");
    git(root, &["merge", "--no-ff", "-m", "Merge topic", "topic"]).unwrap();

    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    for (pinned, side) in [(None, 1.), (Some("refs/heads/topic"), -1.)] {
        app.repo.arrange_refs(&Default::default(), pinned);
        let output = frame(&mut app, &ctx, vec![]);
        let merge = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Circle(c) if c.radius == 5.5 && c.fill == paint::PALETTE[0] => {
                    Some(c.center)
                }
                _ => None,
            })
            .unwrap();
        let base = merge + egui::vec2(0., 3. * history::GRAPH_ROW_PITCH);
        let rail = merge.x + side * 22.;
        let stroke = egui::Stroke::new(2.0_f32, paint::PALETTE[1]).into();
        for (node, down) in [(merge, 1.), (base, -1.)] {
            let path = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Path(p)
                        if p.stroke == stroke && p.points.first() == Some(&node) =>
                    {
                        Some(&p.points)
                    }
                    _ => None,
                })
                .expect("branch connects on the commit's row");
            assert_eq!(path[1], egui::pos2(rail - side * 8., node.y));
            assert_eq!(path[path.len() - 2], egui::pos2(rail, node.y + down * 8.));
            assert_eq!(path.last().unwrap().x, rail);
        }
    }
}

fn history_column(output: &egui::FullOutput, label: &str) -> egui::Rect {
    output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == label => Some(s.clip_rect),
            _ => None,
        })
        .unwrap()
}

#[test]
fn history_columns_can_be_hidden_and_restored_from_an_empty_table() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    git(
        root,
        &[
            "commit",
            "--allow-empty",
            "--date=2025-11-07T10:00:00Z",
            "-m",
            "Column test",
        ],
    )
    .unwrap();
    fs::write(root.join("pending"), "change").unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    let initial = frame(&mut app, &ctx, vec![]);
    let refs = history_column(&initial, "BRANCH / TAG");
    let inspector = egui::containers::panel::PanelState::load(&ctx, "inspector".into())
        .unwrap()
        .rect;
    let table = egui::Rect::from_min_max(refs.left_top(), inspector.left_bottom());
    let button = egui::pos2(table.right() - 9., refs.center().y);
    let id = app.repo.head.clone();
    let columns = [
        ("Branch / Tag", "BRANCH / TAG", "main"),
        ("Graph", "GRAPH", ""),
        ("Commit Message", "COMMIT MESSAGE", "Column test"),
        ("Date", "DATE", "07-11-2025"),
        ("Hash", "HASH", git::short(&id)),
    ];
    let check = |out: &egui::FullOutput, visible: &[bool; 5]| {
        for ((_, header, value), &shown) in columns.iter().zip(visible) {
            assert_eq!(find_label(out, table, header).is_some(), shown, "{header}");
            let has_cell = if *header == "GRAPH" {
                out.shapes.iter().any(|s| {
                    matches!(&s.shape, egui::Shape::Circle(c)
                    if c.radius == 10.8 && table.contains(c.center))
                })
            } else {
                find_label(out, table, value).is_some()
            };
            assert_eq!(has_cell, shown, "{header} cell");
        }
        assert_eq!(
            find_label(out, table, "// Uncommited changes").is_some(),
            visible[2]
        );
    };
    let mut visible = [true, true, true, true, false];
    check(&initial, &visible);
    pointer_click(&mut app, &ctx, button, egui::PointerButton::Primary);
    for i in [4, 0, 1, 2, 3, 4] {
        click_label(&mut app, &ctx, columns[i].0);
        visible[i] = !visible[i];
        let out = frame(&mut app, &ctx, vec![]);
        check(&out, &visible);
        if i == 2 {
            assert_eq!(history_column(&out, "DATE").left(), table.left());
            assert_eq!(
                history_column(&out, "HASH").left(),
                history_column(&out, "DATE").right()
            );
        }
    }

    let prefs = serde_json::from_slice(&serde_json::to_vec(&app.prefs).unwrap()).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::with_prefs(&ctx, None, Some(root.join("restored.png")), prefs);
    let empty = frame(&mut app, &ctx, vec![]);
    check(&empty, &visible);
    label_position(
        &empty,
        table,
        "Choose a column above to show commit history.",
    );
    pointer_click(&mut app, &ctx, button, egui::PointerButton::Primary);
    for (i, (name, _, _)) in columns.iter().enumerate() {
        click_label(&mut app, &ctx, name);
        visible[i] = true;
        check(&frame(&mut app, &ctx, vec![]), &visible);
    }
}

#[test]
fn branch_tag_column_resizes_from_header_and_rows_and_restores_per_repository() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "notes", "one", "Base revision");
    change(root, "notes", "two", "Latest revision");
    let branch = "release/quarterly-maintenance";
    git(root, &["branch", "-m", branch]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    let before = frame(&mut app, &ctx, vec![]);
    let original = history_column(&before, "BRANCH / TAG");
    let graph = history_column(&before, "GRAPH");
    let subject = label_position(&before, egui::Rect::EVERYTHING, "Base revision");
    let edge = original.right_center() - egui::vec2(4., 0.);
    let shift = egui::vec2(100., 0.);
    let hover = frame(&mut app, &ctx, vec![egui::Event::PointerMoved(edge)]);
    assert_eq!(
        hover.platform_output.cursor_icon,
        egui::CursorIcon::ResizeHorizontal
    );
    drag(&mut app, &ctx, edge, edge + shift);
    let wide = frame(&mut app, &ctx, vec![]);
    let refs = history_column(&wide, "BRANCH / TAG");
    assert_eq!(refs, original.with_max_x(original.right() + shift.x));
    assert_eq!(history_column(&wide, "GRAPH"), graph.translate(shift));
    assert_eq!(
        label_position(&wide, egui::Rect::EVERYTHING, "Base revision"),
        subject + shift
    );
    assert!(wide
        .shapes
        .iter()
        .any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if t.galley.text() == branch && !t.galley.elided && refs.x_range().contains(t.pos.x))));

    let prefs = serde_json::from_slice(&serde_json::to_vec(&app.prefs).unwrap()).unwrap();
    let mut app = Workspace::with_prefs(&ctx, None, Some(root.join("restored.png")), prefs);
    assert_eq!(
        history_column(&frame(&mut app, &ctx, vec![]), "BRANCH / TAG"),
        refs
    );
    let row_edge = egui::pos2(refs.right() + 2., subject.y);
    drag(
        &mut app,
        &ctx,
        row_edge,
        egui::pos2(refs.left(), row_edge.y),
    );
    let narrow = frame(&mut app, &ctx, vec![]);
    let narrow_edge = history_column(&narrow, "GRAPH").left();
    assert_eq!(narrow_edge - refs.left(), 32.);
    assert!(find_label(&narrow, egui::Rect::EVERYTHING, "BRANCH / TAG").is_none());
    assert_eq!(app.selected, app.repo.head);
    let edge = egui::pos2(narrow_edge - 2., refs.center().y);
    drag(&mut app, &ctx, edge, edge + egui::vec2(500., 0.));
    assert_eq!(
        history_column(&frame(&mut app, &ctx, vec![]), "BRANCH / TAG").width(),
        300.
    );

    let other = temp();
    init(other.path());
    change(other.path(), "other", "other", "Other revision");
    app.open(other.path(), workspace::OpenIn::NewTab);
    assert_eq!(
        history_column(&frame(&mut app, &ctx, vec![]), "BRANCH / TAG"),
        original
    );
}

#[test]
fn graph_header_drag_resizes_the_column_and_its_rows() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "notes", "one", "Base revision");
    change(root, "notes", "two", "Latest revision");
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    let graph = |output: &egui::FullOutput| history_column(output, "GRAPH");
    let before = frame(&mut app, &ctx, vec![]);
    let original = graph(&before);
    assert_eq!(original.width(), 84.);
    let edge = original.right_center() - egui::vec2(4., 0.);
    let shift = egui::vec2(-16., 0.);
    let subject = |out| label_position(out, egui::Rect::EVERYTHING, "Base revision");
    let hover = frame(&mut app, &ctx, vec![egui::Event::PointerMoved(edge)]);
    assert_eq!(
        hover.platform_output.cursor_icon,
        egui::CursorIcon::ResizeHorizontal
    );
    drag(&mut app, &ctx, edge, edge + shift);
    let after = frame(&mut app, &ctx, vec![]);
    let resized = graph(&after);
    assert_eq!(resized.left(), original.left());
    assert_eq!(resized.width(), original.width() + shift.x);
    assert_eq!(subject(&after), subject(&before) + shift);

    let saved = serde_json::to_vec(&app.prefs).unwrap();
    drag(
        &mut app,
        &ctx,
        resized.right_center() - egui::vec2(4., 0.),
        original.left_center(),
    );
    let narrow = frame(&mut app, &ctx, vec![]);
    assert_eq!(subject(&narrow).x, subject(&before).x - 28.);
    assert!(find_label(&narrow, egui::Rect::EVERYTHING, "GRAPH").is_none());
    let narrow_edge = edge + egui::vec2(-28., 62.);
    drag(&mut app, &ctx, narrow_edge, edge + egui::vec2(150., 0.));
    assert_eq!(graph(&frame(&mut app, &ctx, vec![])), original);
    assert_eq!(app.selected, app.repo.head);
    app.prefs = serde_json::from_slice(&saved).unwrap();
    assert_eq!(graph(&frame(&mut app, &ctx, vec![])), resized);
    let second = temp();
    init(second.path());
    change(second.path(), "other", "other", "Other repository");
    app.open(second.path(), workspace::OpenIn::NewTab);
    assert_eq!(
        graph(&frame(&mut app, &ctx, vec![])).width(),
        original.width()
    );
    app.open(root, workspace::OpenIn::CurrentTab);
    assert_eq!(
        graph(&frame(&mut app, &ctx, vec![])).width(),
        resized.width()
    );
}

#[test]
fn wide_history_keeps_parallel_lanes_spaced_and_messages_reachable() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "notes", "one", "Base");
    let parents: Vec<_> = (0..32)
        .map(|i| {
            git(
                root,
                &[
                    "commit-tree",
                    "HEAD^{tree}",
                    "-p",
                    "HEAD",
                    "-m",
                    &format!("Topic {i}"),
                ],
            )
            .unwrap()
        })
        .collect();
    let mut merge = vec!["commit-tree", "HEAD^{tree}", "-m", "Join topics"];
    for parent in &parents {
        merge.extend(["-p", parent]);
    }
    let tip = git(root, &merge).unwrap();
    git(root, &["update-ref", "HEAD", &tip]).unwrap();

    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    let output = frame(&mut app, &ctx, vec![]);
    let merge = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Circle(c) if c.radius == 5.5 => Some(c.center),
            _ => None,
        })
        .unwrap();
    let y = merge.y + history::GRAPH_ROW_PITCH * 0.75;
    let mut lanes = output.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::LineSegment { points, stroke }
            if stroke.width == 2.
                && points[0].x == points[1].x
                && y > points[0].y.min(points[1].y)
                && y < points[0].y.max(points[1].y)
                && paint::PALETTE.contains(&stroke.color) =>
        {
            Some(egui::pos2(points[0].x, y))
        }
        _ => None,
    });
    let first = lanes.next().unwrap();
    for i in 1..32 {
        assert_eq!(lanes.next(), Some(first + egui::vec2(22. * i as f32, 0.)));
    }
    let graph_right = egui::containers::panel::PanelState::load(&ctx, "inspector".into())
        .unwrap()
        .rect
        .left();
    let subject_visible = |out: &egui::FullOutput| {
        out.shapes.iter().any(|s| {
            matches!(
                &s.shape, egui::Shape::Text(t) if t.galley.text() == "Join topics"
                    && t.pos.x < graph_right
                    && s.clip_rect.contains(t.visual_bounding_rect().center())
            )
        })
    };
    assert!(subject_visible(&output));
    let message = label_position(&output, egui::Rect::EVERYTHING, "Join topics");
    frame(
        &mut app,
        &ctx,
        vec![
            egui::Event::PointerMoved(first),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(-1200., 0.),
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    for _ in 0..40 {
        frame(&mut app, &ctx, vec![]);
    }
    let scrolled = frame(&mut app, &ctx, vec![]);
    assert_eq!(
        label_position(&scrolled, egui::Rect::EVERYTHING, "Join topics"),
        message
    );
    assert!(scrolled.shapes.iter().any(|s| matches!(
        &s.shape, egui::Shape::LineSegment { points, stroke }
        if stroke.width == 2. && stroke.color == paint::PALETTE[0]
            && points[0].x == points[1].x && points[0].x < first.x - 300.
    )));
}

#[test]
fn hovering_actions_and_rows_uses_the_pointing_hand() {
    use egui::CursorIcon::{Default, PointingHand, Text};

    let tmp = temp();
    let root = tmp.path();
    init(root);
    git(root, &["config", "user.name", "Earlier Author"]).unwrap();
    change(root, "earlier.txt", "one", "First revision");
    git(root, &["config", "user.name", "Test"]).unwrap();
    change(root, "notes.txt", "two", "Update notes");
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    let hover = |app: &mut Workspace, pos| {
        frame(app, &ctx, vec![egui::Event::PointerMoved(pos)])
            .platform_output
            .cursor_icon
    };
    let output = frame(&mut app, &ctx, vec![]);
    assert!(find_label(&output, egui::Rect::EVERYTHING, "View all files").is_none());
    let avatar = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Rect(r)
                if r.corner_radius.nw == 4 && r.rect.size() == egui::vec2(40., 40.) =>
            {
                Some(r.rect.center())
            }
            _ => None,
        })
        .expect("commit author avatar");
    ctx.style_mut(|style| style.interaction.tooltip_delay = 0.);
    assert_eq!(hover(&mut app, avatar), Default);
    let hint = frame(&mut app, &ctx, vec![]);
    label_position(&hint, egui::Rect::EVERYTHING, "test@example.invalid");
    let earlier = label_position(&output, egui::Rect::EVERYTHING, "First revision");
    let node = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Rect(r)
                if r.corner_radius.nw == 9
                    && r.rect.size() == egui::vec2(18., 18.)
                    && r.rect.y_range().contains(earlier.y) =>
            {
                Some(r.rect.center())
            }
            _ => None,
        })
        .unwrap();
    let author = "Earlier Author <test@example.invalid>";
    assert_eq!(hover(&mut app, node), PointingHand);
    frame(&mut app, &ctx, vec![]);
    label_position(
        &frame(&mut app, &ctx, vec![]),
        egui::Rect::EVERYTHING,
        author,
    );
    hover(&mut app, earlier);
    assert!(find_label(
        &frame(&mut app, &ctx, vec![]),
        egui::Rect::EVERYTHING,
        author
    )
    .is_none());
    click(&mut app, &ctx, avatar.x, avatar.y);
    let toolbar = egui::containers::panel::PanelState::load(&ctx, "toolbar".into())
        .unwrap()
        .rect;
    for (icon, expected) in [("branch", PointingHand), ("redo", Default)] {
        let pos = toolbar_icon(&output, toolbar, icon);
        assert_eq!(hover(&mut app, pos), expected, "{icon}");
    }
    for (label, expected) in [
        ("First revision", PointingHand),
        ("notes.txt", PointingHand),
        ("LOCAL", PointingHand),
        ("TAGS", PointingHand),
        (sidebar::FILTER_HINT, Text),
    ] {
        let pos = label_position(&output, egui::Rect::EVERYTHING, label);
        assert_eq!(hover(&mut app, pos), expected, "{label}");
    }
    let side = egui::containers::panel::PanelState::load(&ctx, "references".into())
        .unwrap()
        .rect;
    let header = label_position(&output, side, "LOCAL");
    assert_eq!(
        hover(&mut app, egui::pos2(side.right() - 14., header.y)),
        PointingHand
    );
    click(&mut app, &ctx, node.x, node.y);
    assert_eq!(
        app.repo.commit(&app.selected).unwrap().subject,
        "First revision"
    );

    press_with_modifiers(
        &mut app,
        &ctx,
        egui::Key::P,
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
    );
    frame(&mut app, &ctx, vec![egui::Event::Text("browse".into())]);
    click_label(&mut app, &ctx, "Browse files at revision");
    click_label(&mut app, &ctx, "Open");
    let tree = frame(&mut app, &ctx, vec![]);
    let file = label_position(&tree, egui::Rect::EVERYTHING, "earlier.txt");
    assert_eq!(hover(&mut app, file), PointingHand);

    app.form(Action::Identity, None);
    let dialog = frame(&mut app, &ctx, vec![]);
    let sign = label_rect(&dialog, egui::Rect::EVERYTHING, "Sign commits by default").unwrap();
    assert_eq!(
        hover(&mut app, sign.left_center() - egui::vec2(10., 0.)),
        PointingHand
    );
    assert_eq!(hover(&mut app, sign.center()), PointingHand);
}

#[test]
fn graph_shows_author_dates_by_default_and_with_older_settings() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    crate::git::finish(
        crate::git::command(root)
            .args(["commit", "--allow-empty", "-m", "Earlier revision"])
            .env("GIT_AUTHOR_DATE", "2024-03-05T00:15:00+0530")
            .env("GIT_COMMITTER_DATE", "2024-03-07T08:00:00Z")
            .output()
            .unwrap(),
    )
    .unwrap();
    git(
        root,
        &[
            "commit",
            "--allow-empty",
            "--date=2025-11-07T23:30:00-0700",
            "-m",
            "Later revision",
        ],
    )
    .unwrap();

    for (settings, search) in [
        ("{}", None),
        (r#"{"date":false,"sha":true}"#, Some("revision")),
    ] {
        let ctx = egui::Context::default();
        let prefs = serde_json::from_str(settings).unwrap();
        let mut app =
            Workspace::with_prefs(&ctx, Some(root.into()), Some(root.join("frame.png")), prefs);
        app.search = search.map(str::to_owned);
        let output = frame(&mut app, &ctx, vec![]);
        let graph = egui::Rect::from_min_max(
            egui::containers::panel::PanelState::load(&ctx, "references".into())
                .unwrap()
                .rect
                .right_top(),
            egui::containers::panel::PanelState::load(&ctx, "inspector".into())
                .unwrap()
                .rect
                .left_bottom(),
        );
        let heading = label_rect(&output, graph, "DATE").unwrap();
        let right = label_rect(&output, graph, "HASH").map_or(graph.right(), |r| r.left());
        for (subject, date) in [
            ("Earlier revision", "05-03-2024"),
            ("Later revision", "07-11-2025"),
        ] {
            let cell = label_rect(&output, graph, date).unwrap();
            let message = label_position(&output, graph, subject);
            assert!((cell.center().y - message.y).abs() < 2.);
            assert!((cell.left() - heading.left()).abs() < 3. && cell.right() < right);
        }
        assert!(!output.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.text().ends_with(" ago") || t.galley.text() == "yesterday"
        )));
    }
}

#[test]
fn commit_search_fits_the_graph_and_finds_the_full_branch_path() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "notes", "one", "First revision");
    git(root, &["branch", "release/test"]).unwrap();
    change(root, "notes", "two", "Last revision");
    for width in [740., 1251.] {
        let ctx = egui::Context::default();
        let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
        app.prefs.right_width = Some(350.);
        let draw = |app: &mut Workspace, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 600.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| app.tick(ctx),
            )
        };
        app.start_search();
        let empty = draw(&mut app, vec![]);
        let id = ctx.memory(|m| m.focused()).unwrap();
        let field = ctx.read_response(id).unwrap().rect;
        let close = ctx.read_response(id.with("close")).unwrap().rect;
        let graph = egui::Rect::from_min_max(
            egui::containers::panel::PanelState::load(&ctx, "references".into())
                .unwrap()
                .rect
                .right_top(),
            egui::containers::panel::PanelState::load(&ctx, "inspector".into())
                .unwrap()
                .rect
                .left_bottom(),
        );
        label_position(&empty, graph, "DATE");
        assert!(graph.contains_rect(field) && field.contains_rect(close));
        assert!((field.right() - close.right() - 3.).abs() < 1.);
        let hint = if width == 740. {
            "Search commits"
        } else {
            "Search by message, author, hash, or branch"
        };
        assert!(find_label(&empty, field, hint).is_some());
        assert!(((graph.right() - field.right()) - (field.left() - graph.left())).abs() < 2.);
        assert!((field.center().y - close.center().y).abs() < 1.);
        let filtered = draw(&mut app, vec![egui::Event::Text("RELEASE/TEST".into())]);
        assert!(find_label(&filtered, graph, "First revision").is_some());
        assert!(find_label(&filtered, graph, "Last revision").is_none());
        let pos = close.center();
        draw(&mut app, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            draw(
                &mut app,
                vec![egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: Default::default(),
                }],
            );
        }
        assert!(app.search.is_none());
        assert!(find_label(&draw(&mut app, vec![]), graph, "Last revision").is_some());
    }
}

#[test]
fn branch_folders_fold_independently_and_reveal_filtered_descendants() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "notes", "one", "First revision");
    for branch in [
        "alpha/main",
        "master",
        "release/test",
        "release/mobile/candidate",
        "test",
    ] {
        git(root, &["branch", branch]).unwrap();
    }
    // Put the checked-out tip on the merge's second lane.
    change(root, "notes", "two", "Main revision");
    git(root, &["switch", "test"]).unwrap();
    git(root, &["merge", "--no-ff", "-m", "Merge main", "main"]).unwrap();
    git(root, &["switch", "main"]).unwrap();
    git(root, &["remote", "add", "origin", "."]).unwrap();
    for branch in ["alpha/main", "main", "master", "release/mobile/candidate"] {
        git(
            root,
            &[
                "update-ref",
                &format!("refs/remotes/origin/{branch}"),
                "HEAD",
            ],
        )
        .unwrap();
    }
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    let output = frame(&mut app, &ctx, vec![]);
    let side = egui::containers::panel::PanelState::load(&ctx, "references".into())
        .unwrap()
        .rect;
    let local = egui::Rect::from_min_max(
        side.min,
        egui::pos2(side.right(), label_position(&output, side, "REMOTE").y),
    );
    let remote = egui::Rect::from_min_max(egui::pos2(side.left(), local.bottom()), side.max);
    for area in [local, remote] {
        let rows = ["main", "master", "alpha", "release"]
            .map(|name| label_position(&output, area, name).y);
        assert!(rows.windows(2).all(|pair| pair[0] < pair[1]));
    }
    let folder = label_position(&output, local, "release");
    let subfolder = label_position(&output, local, "mobile");
    let leaf = label_position(&output, local, "candidate");
    let left_edge = |label| {
        output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == label && local.contains(t.pos) => {
                Some(t.pos.x - side.left())
            }
            _ => None,
        })
    };
    assert_eq!(
        ["LOCAL", "main", "release", "mobile", "candidate"].map(left_edge),
        [40., 40., 40., 55., 70.].map(Some)
    );
    assert!((leaf.y - subfolder.y - 24.).abs() < 1.);
    let graph = egui::Rect::from_min_max(
        side.right_top(),
        egui::containers::panel::PanelState::load(&ctx, "inspector".into())
            .unwrap()
            .rect
            .left_bottom(),
    );
    let message = label_position(&output, graph, "Main revision");
    let selected_fill = output
        .shapes
        .iter()
        .rev()
        .find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.rect.contains(message) => Some(r.fill),
            _ => None,
        })
        .unwrap();
    assert_eq!(selected_fill, ctx.style().visuals.selection.bg_fill);
    let active_branch = label_position(&output, local, "main");
    assert!(output
        .shapes
        .iter()
        .any(|s| matches!(&s.shape, egui::Shape::Rect(r)
        if r.fill == selected_fill && r.rect.contains(active_branch)
        && (side.right() - r.rect.right() - 12.).abs() < 1.)));
    let nested_test = label_position(&output, local, "test");
    click(&mut app, &ctx, folder.x, folder.y);
    let folded = frame(&mut app, &ctx, vec![]);
    let remote_header = label_position(&folded, side, "REMOTE");
    let folded_local =
        egui::Rect::from_min_max(local.min, egui::pos2(side.right(), remote_header.y));
    assert!(find_label(&folded, folded_local, "candidate").is_none());
    assert!(label_position(&folded, folded_local, "test").x < nested_test.x);
    assert!(label_position(&folded, side, "candidate").y > remote_header.y);

    app.refs_filter = "RELEASE/MOBILE/CANDIDATE".into();
    let filtered = frame(&mut app, &ctx, vec![]);
    let leaf = label_position(&filtered, local, "candidate");
    pointer_click(&mut app, &ctx, leaf, egui::PointerButton::Secondary);
    assert_eq!(
        app.ref_menu.as_ref().unwrap().reference,
        "refs/heads/release/mobile/candidate"
    );
    press(&mut app, &ctx, egui::Key::Escape);
    app.refs_filter.clear();
    assert!(find_label(&frame(&mut app, &ctx, vec![]), folded_local, "candidate").is_none());
}

#[test]
fn older_commits_show_their_branch_on_hover_and_while_selected() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "notes", "base", "Common base");
    git(root, &["switch", "-c", "release/test"]).unwrap();
    change(root, "notes", "sync", "Sync services");
    let sync = git(root, &["rev-parse", "HEAD"]).unwrap();
    change(root, "notes", "docs", "Release docs");
    git(root, &["tag", "preapp"]).unwrap();
    change(root, "notes", "release", "Release tip");
    git(root, &["branch", "test3"]).unwrap();
    git(root, &["switch", "main"]).unwrap();
    change(root, "main.txt", "main history", "Earlier main work");
    change(root, "main.txt", "main tip", "Main tip");
    git(
        root,
        &["merge", "--no-ff", "-m", "Merge release", "release/test"],
    )
    .unwrap();

    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("window.png")));
    let output = frame(&mut app, &ctx, vec![]);
    let panel = |id: &str| {
        egui::containers::panel::PanelState::load(&ctx, egui::Id::new(id))
            .unwrap()
            .rect
    };
    let graph = egui::Rect::from_min_max(
        panel("references").right_top(),
        panel("inspector").left_bottom(),
    );
    let release = label_position(&output, graph, "Sync services");
    let main = label_position(&output, graph, "Earlier main work");
    let badge = |out: &egui::FullOutput, row: egui::Pos2, name: &str| {
        let area = egui::Rect::from_min_max(
            egui::pos2(graph.left(), row.y - 9.),
            egui::pos2(row.x, row.y + 9.),
        );
        find_label(out, area, name)
    };
    let tip = label_position(&output, graph, "Release tip");
    assert!(badge(&output, tip, "release/test").is_some());
    assert!(badge(&output, tip, "+1").is_some());
    assert!(badge(&output, release, "release/test").is_none());

    let hovered = frame(&mut app, &ctx, vec![egui::Event::PointerMoved(release)]);
    let hint = badge(&hovered, release, "release/test").unwrap();
    assert!(hovered.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Text(t) if t.visual_bounding_rect().contains(hint)
            && t.galley.text() == "release/test" && !t.galley.elided
    )));
    assert!(badge(&hovered, release, "+1").is_some());
    assert_eq!(app.selected, app.repo.head);
    let away = frame(&mut app, &ctx, vec![egui::Event::PointerMoved(main)]);
    assert!(badge(&away, release, "release/test").is_none());

    click(&mut app, &ctx, hint.x, hint.y);
    assert_eq!(app.selected, sync);
    let both = frame(&mut app, &ctx, vec![egui::Event::PointerMoved(main)]);
    assert!(badge(&both, release, "release/test").is_some());
    assert!(badge(&both, main, "main").is_some());
    assert!(badge(&both, main, "release/test").is_none());
    click(&mut app, &ctx, main.x, main.y);
    frame(&mut app, &ctx, vec![egui::Event::PointerGone]);
    let selected = frame(&mut app, &ctx, vec![]);
    assert!(badge(&selected, release, "release/test").is_none());
    assert!(badge(&selected, main, "main").is_some());
    assert!(badge(&selected, tip, "release/test").is_some());

    app.repo
        .arrange_refs(&["refs/heads/release/test".to_owned()].into(), None);
    let visible = frame(&mut app, &ctx, vec![egui::Event::PointerMoved(release)]);
    assert!(badge(&visible, release, "test3").is_some());
    assert!(badge(&visible, release, "+1").is_none());
}

#[test]
fn branch_tracking_counts_follow_fetch_pull_and_push_in_both_panels() {
    let tmp = temp();
    let remote = tmp.path().join("source");
    let local = tmp.path().join("work");
    fs::create_dir(&remote).unwrap();
    init(&remote);
    change(&remote, "base", "base", "Shared commit");
    git(tmp.path(), &["clone", "source", "work"]).unwrap();
    init(&local);
    git(&local, &["branch", "-m", "topic"]).unwrap();
    git(&local, &["branch", "unpublished"]).unwrap();
    fs::write(local.join("scratch"), "working change").unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(
        &ctx,
        Some(local.clone()),
        Some(tmp.path().join("frame.png")),
    );
    let check = |app: &mut Workspace, sidebar: &[&str], graph: &[&str]| {
        assert!(app.refresh(false));
        let output = frame(app, &ctx, vec![]);
        let side = egui::containers::panel::PanelState::load(&ctx, "references".into())
            .unwrap()
            .rect;
        let badges = |left: bool| {
            output
                .shapes
                .iter()
                .filter_map(|shape| {
                    let egui::Shape::Text(label) = &shape.shape else {
                        return None;
                    };
                    let text = label.galley.text();
                    (text.contains(['↑', '↓']) && side.contains(label.pos) == left).then_some(text)
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(badges(true), sidebar);
        assert_eq!(badges(false), graph);
        for label in sidebar {
            let counts = label_rect(&output, side, label).unwrap();
            let background = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Rect(r)
                        if r.rect.contains_rect(counts)
                            && r.corner_radius == egui::CornerRadius::same(6) =>
                    {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .expect("missing rounded tracking badge");
            assert_eq!(background.height(), 16.);
            assert!((side.right() - background.right() - 30.).abs() < 2.);
        }
        (output, side)
    };
    check(&mut app, &[], &[]);

    change(&remote, "incoming", "one", "First incoming commit");
    change(&remote, "incoming", "two", "Second incoming commit");
    action(&local, Action::Fetch, &["origin"]).unwrap();
    check(&mut app, &["2 ↓"], &["2 ↓"]);
    change(&local, "outgoing", "local", "Outgoing commit");
    for branch in [
        "a-branch-name-long-enough-to-be-truncated-in-the-sidebar",
        "topic",
    ] {
        git(&local, &["branch", "-m", branch]).unwrap();
        let (output, side) = check(&mut app, &["1 ↑  2 ↓"], &["2 ↓  1 ↑"]);
        let name = label_rect(&output, side, branch).unwrap();
        let counts = label_rect(&output, side, "1 ↑  2 ↓").unwrap();
        assert!(name.right() <= counts.left());
        assert!(
            (counts.center().y - name.center().y).abs() < 2.,
            "tracking counts {counts:?}, branch label {name:?}"
        );
    }
    git(&local, &["switch", "unpublished"]).unwrap();
    check(&mut app, &["1 ↑  2 ↓"], &["2 ↓  1 ↑"]);
    git(&local, &["switch", "topic"]).unwrap();

    // Long counts must still fit between the graph label and the first lane in a narrow window.
    git(&local, &["tag", "checkpoint"]).unwrap();
    assert!(app.refresh(false));
    let topic = app
        .repo
        .refs
        .iter_mut()
        .find(|r| r.full == "refs/heads/topic")
        .unwrap();
    topic.ahead = 120;
    topic.behind = 101;
    let narrow = ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(310., 420.),
            )),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.center(ui));
        },
    );
    let text_rect = |text: &str| label_rect(&narrow, egui::Rect::EVERYTHING, text).unwrap();
    let counts = text_rect("99+ ↓  99+ ↑");
    let extra_refs = text_rect("+1");
    let column = history_column(&narrow, "BRANCH / TAG");
    assert!(column.left() <= counts.left() && counts.right() < extra_refs.left());
    assert!(extra_refs.right() < column.right());

    action(&local, Action::Pull, &["origin", "main"]).unwrap();
    check(&mut app, &["2 ↑"], &["2 ↑"]);
    git(&remote, &["switch", "-c", "other"]).unwrap();
    git(&local, &["push", "origin", "topic:main"]).unwrap();
    check(&mut app, &[], &[]);
    git(&local, &["update-ref", "-d", "refs/remotes/origin/main"]).unwrap();
    check(&mut app, &[], &[]);
}

#[test]
fn remote_icon_hover_names_the_remote_and_branch_in_compact_and_expanded_badges() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "notes", "one", "Shared tip");
    git(root, &["remote", "add", "team/fork", "."]).unwrap();
    git(
        root,
        &["update-ref", "refs/remotes/team/fork/topic/work", "HEAD"],
    )
    .unwrap();
    git(
        root,
        &["branch", "--set-upstream-to=team/fork/topic/work", "main"],
    )
    .unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    ctx.style_mut(|s| {
        s.interaction.tooltip_delay = 0.;
        s.interaction.show_tooltips_only_when_still = false;
    });
    let view = frame(&mut app, &ctx, vec![]);
    let side = egui::containers::panel::PanelState::load(&ctx, "references".into()).unwrap();
    let graph = egui::Rect::from_min_max(side.rect.right_top(), ctx.screen_rect().right_bottom());
    let local = label_rect(&view, graph, "main").unwrap();
    let hover = |app: &mut Workspace, at| {
        frame(app, &ctx, vec![egui::Event::PointerMoved(at)]);
        frame(app, &ctx, vec![]);
        frame(app, &ctx, vec![])
    };
    let hint = "team/fork -> topic/work (Remote Branch)";
    let compact = hover(&mut app, local.right_center() + egui::vec2(33., 0.));
    label_position(&compact, graph, hint);
    let expanded = hover(&mut app, local.center());
    let remote = label_rect(&expanded, graph, "team/fork/topic/work").unwrap();
    let hovered = hover(&mut app, remote.right_center() + egui::vec2(11., 0.));
    label_position(&hovered, graph, hint);
    let away = hover(&mut app, label_position(&view, graph, "Shared tip"));
    assert!(find_label(&away, graph, hint).is_none());
    for name in ["main", "work"] {
        let row = label_position(&view, side.rect, name);
        let hovered = hover(&mut app, row);
        let copies = hovered.shapes.iter().filter(|s| {
            matches!(&s.shape, egui::Shape::Text(t) if side.rect.contains(t.pos) && t.galley.text() == name)
        }).count();
        assert_eq!(copies, 1, "sidebar repeats {name} in a tooltip");
    }
    change(root, "notes", "two", "Local change");
    assert!(app.refresh(false));
    let view = frame(&mut app, &ctx, vec![]);
    let tracking = "main tracks team/fork/topic/work\n1 to push · 0 to pull";
    for (target, show) in [("main", false), ("1 ↑", true)] {
        let hovered = hover(&mut app, label_position(&view, side.rect, target));
        assert_eq!(find_label(&hovered, side.rect, tracking).is_some(), show);
    }
}

#[test]
fn hovering_a_shared_graph_badge_exposes_each_reference_and_its_actions() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "notes", "one", "Base revision");
    git(root, &["branch", "older"]).unwrap();
    change(root, "notes", "two", "Shared tip");
    for name in ["release/test", "test3"] {
        git(root, &["branch", name]).unwrap();
    }
    git(root, &["branch", "--set-upstream-to=older", "release/test"]).unwrap();
    git(
        root,
        &["update-ref", "refs/remotes/origin/release/test", "HEAD"],
    )
    .unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    let output = frame(&mut app, &ctx, vec![]);
    let panel = |id: &str| {
        egui::containers::panel::PanelState::load(&ctx, egui::Id::new(id))
            .unwrap()
            .rect
    };
    let graph = egui::Rect::from_min_max(
        panel("references").right_top(),
        panel("inspector").left_bottom(),
    );
    let main = label_position(&output, graph, "main");
    assert!(find_label(&output, graph, "release/test").is_none());
    frame(&mut app, &ctx, vec![egui::Event::PointerMoved(main)]);
    let expanded = frame(&mut app, &ctx, vec![]);
    let points = ["release/test", "test3", "origin/release/test"]
        .map(|s| label_position(&expanded, graph, s));
    let outgoing = label_position(&expanded, graph, "1 ↑");
    assert!((outgoing.y - points[0].y).abs() < 2. && outgoing.x > points[0].x);
    assert!(main.y < points[0].y && points.windows(2).all(|pair| pair[0].y < pair[1].y));
    let target = points[0];
    pointer_click(&mut app, &ctx, target, egui::PointerButton::Secondary);
    assert_eq!(
        app.ref_menu.as_ref().unwrap().reference,
        "refs/heads/release/test"
    );
    press(&mut app, &ctx, egui::Key::Escape);
    let message = label_position(&expanded, graph, "Base revision");
    frame(&mut app, &ctx, vec![egui::Event::PointerMoved(message)]);
    for _ in 0..50 {
        frame(&mut app, &ctx, vec![]);
    }
    let closed = frame(&mut app, &ctx, vec![]);
    assert!(find_label(&closed, graph, "release/test").is_none());
    assert!(find_label(
        &closed,
        egui::Rect::EVERYTHING,
        "Test <test@example.invalid>"
    )
    .is_none());
}

#[test]
fn sidebar_sections_resize_and_pin_collapsed_headers_at_the_bottom() {
    let tmp = temp();
    let repo = tmp.path().join("repo");
    fs::create_dir(&repo).unwrap();
    init(&repo);
    change(&repo, "notes", "one", "First");
    for i in 0..12 {
        git(&repo, &["branch", &format!("topic-{i:02}")]).unwrap();
    }
    git(&repo, &["tag", "release"]).unwrap();
    git(&repo, &["remote", "add", "origin", "."]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(repo.clone()), Some(tmp.path().join("frame.png")));
    frame(&mut app, &ctx, vec![]);
    let side = egui::containers::panel::PanelState::load(&ctx, "references".into())
        .unwrap()
        .rect;
    let positions = |app: &mut Workspace, ctx: &egui::Context| {
        let output = frame(app, ctx, vec![]);
        [
            "LOCAL",
            "REMOTE",
            "TAGS",
            "STASHES",
            "WORKTREES",
            "SUBMODULES",
        ]
        .map(|name| label_position(&output, side, name))
    };
    let check_docked = |headers: &[egui::Pos2; 6], folded: &[usize]| {
        for (row, &section) in folded.iter().rev().enumerate() {
            let expected = side.bottom() - 15. - row as f32 * 30.;
            assert!(
                (headers[section].y - expected).abs() < 1.5,
                "section {section} at {:?}, expected {expected}",
                headers[section]
            );
        }
    };

    let initial = positions(&mut app, &ctx);
    check_docked(&initial, &[2, 3, 4, 5]);
    let saved = serde_json::to_value(&app.prefs.sections).unwrap();
    let dock_edge = egui::pos2(side.center().x, side.bottom() - 4. * 30.);
    for offset in [-3., 0., 30., 60., 90.] {
        let edge = dock_edge + egui::vec2(0., offset);
        let hover = frame(&mut app, &ctx, vec![egui::Event::PointerMoved(edge)]);
        assert_ne!(
            hover.platform_output.cursor_icon,
            egui::CursorIcon::ResizeVertical
        );
        drag(&mut app, &ctx, edge, edge - egui::vec2(0., 72.));
        assert_eq!(serde_json::to_value(&app.prefs.sections).unwrap(), saved);
    }

    let edge = egui::pos2(side.center().x, initial[1].y - 15.);
    let end = egui::pos2(edge.x, initial[0].y + 15. + 48.);
    drag(&mut app, &ctx, edge, end);
    let resized = positions(&mut app, &ctx);
    assert!((resized[1].y - resized[0].y - 78.).abs() < 1.);
    assert_eq!(resized[2..], initial[2..]);

    let body = resized[0] + egui::vec2(0., 32.);
    frame(
        &mut app,
        &ctx,
        vec![
            egui::Event::PointerMoved(body),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., -500.),
                modifiers: Default::default(),
            },
        ],
    );
    for _ in 0..35 {
        frame(&mut app, &ctx, vec![]);
    }
    let local_body = egui::Rect::from_min_max(
        egui::pos2(side.left(), resized[0].y + 15.),
        egui::pos2(side.right(), resized[1].y - 15.),
    );
    label_position(&frame(&mut app, &ctx, vec![]), local_body, "topic-11");
    assert_eq!(positions(&mut app, &ctx), resized);

    drag(&mut app, &ctx, resized[2], resized[0]);
    drag(&mut app, &ctx, resized[0], resized[5]);
    assert_eq!(
        positions(&mut app, &ctx),
        resized,
        "dragging a header keeps its place and state"
    );
    assert!(app.dialog.is_none());

    click_label(&mut app, &ctx, "REMOTE");
    let solo = positions(&mut app, &ctx);
    check_docked(&solo, &[1, 2, 3, 4, 5]);
    let edge = egui::pos2(side.center().x, resized[1].y - 15.);
    let hover = frame(&mut app, &ctx, vec![egui::Event::PointerMoved(edge)]);
    assert_ne!(
        hover.platform_output.cursor_icon,
        egui::CursorIcon::ResizeVertical
    );
    assert!(!hover.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::LineSegment { points: [a, b], .. }
            if (a.y - edge.y).abs() < 1. && a.y == b.y && a.x < edge.x && edge.x < b.x
    )));
    drag(&mut app, &ctx, edge, edge + egui::vec2(0., 36.));
    click_label(&mut app, &ctx, "REMOTE");
    assert_eq!(positions(&mut app, &ctx), resized);

    click_label(&mut app, &ctx, "TAGS");
    let open = positions(&mut app, &ctx);
    assert!(open[0].y < open[1].y && open[1].y < open[2].y);
    label_position(&frame(&mut app, &ctx, vec![]), side, "release");
    let edge = egui::pos2(side.center().x, open[2].y - 15.);
    drag(&mut app, &ctx, edge, edge - egui::vec2(0., 60.));
    let sized = positions(&mut app, &ctx);
    assert!((open[2].y - sized[2].y - 60.).abs() < 1.);
    check_docked(&sized, &[3, 4, 5]);
    click_label(&mut app, &ctx, "TAGS");
    let saved = serde_json::to_value(&app.prefs.sections).unwrap();
    let last_edge = egui::pos2(side.center().x, sized[2].y - 15.);
    assert!(last_edge.y < dock_edge.y - 30.);
    drag(&mut app, &ctx, last_edge, last_edge + egui::vec2(0., 36.));
    assert_eq!(serde_json::to_value(&app.prefs.sections).unwrap(), saved);
    click_label(&mut app, &ctx, "TAGS");
    assert_eq!(positions(&mut app, &ctx), sized);
    click_label(&mut app, &ctx, "LOCAL");
    let pinned = positions(&mut app, &ctx);
    check_docked(&pinned, &[0, 3, 4, 5]);
    assert_eq!(
        pinned[1].y, initial[0].y,
        "Remote is now the first expanded section"
    );

    let mut saved = serde_json::to_value(&app.prefs).unwrap();
    saved["sections"].as_array_mut().unwrap().reverse(); // An older session with a custom order.
    let fresh = egui::Context::default();
    let mut restored = Workspace::new(&fresh, Some(repo), Some(tmp.path().join("restart.png")));
    restored.prefs = serde_json::from_value(saved).unwrap();
    assert_eq!(positions(&mut restored, &fresh), pinned);
    click_label(&mut restored, &fresh, "LOCAL");
    assert_eq!(
        positions(&mut restored, &fresh),
        sized,
        "expanding restores the saved height and position"
    );

    for name in ["TAGS", "LOCAL", "REMOTE"] {
        click_label(&mut restored, &fresh, name);
    }
    let all_folded = positions(&mut restored, &fresh);
    check_docked(&all_folded, &[0, 1, 2, 3, 4, 5]);
    let saved = serde_json::to_value(&restored.prefs.sections).unwrap();
    for header in all_folded {
        let edge = egui::pos2(side.center().x, header.y - 15.);
        let hover = frame(&mut restored, &fresh, vec![egui::Event::PointerMoved(edge)]);
        assert_ne!(
            hover.platform_output.cursor_icon,
            egui::CursorIcon::ResizeVertical
        );
        drag(&mut restored, &fresh, edge, edge - egui::vec2(0., 48.));
    }
    assert_eq!(
        serde_json::to_value(&restored.prefs.sections).unwrap(),
        saved
    );
    assert_eq!(positions(&mut restored, &fresh), all_folded);
    restored.refs_filter = "release".into();
    label_position(&frame(&mut restored, &fresh, vec![]), side, "release");
    restored.refs_filter.clear();
    assert_eq!(positions(&mut restored, &fresh), all_folded);
}

#[test]
fn reopened_section_recovers_its_height_after_a_tight_fit() {
    let tmp = temp();
    init(tmp.path());
    change(tmp.path(), "notes", "one", "First");
    git(tmp.path(), &["branch", "topic"]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(
        &ctx,
        Some(tmp.path().into()),
        Some(tmp.path().join("frame.png")),
    );
    let draw = |app: &mut Workspace, height| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1251., height),
                )),
                ..Default::default()
            },
            |ctx| app.tick(ctx),
        )
    };
    let initial = draw(&mut app, 800.);
    let side = egui::containers::panel::PanelState::load(&ctx, "references".into())
        .unwrap()
        .rect;
    let remote_height = |out: &egui::FullOutput| {
        label_position(out, side, "TAGS").y - label_position(out, side, "REMOTE").y - 30.
    };
    let preferred = remote_height(&initial);
    click_label(&mut app, &ctx, "REMOTE");
    click_label(&mut app, &ctx, "LOCAL");

    // All six headers overflow at this height. None should paint a scrollbar.
    for _ in 0..12 {
        draw(&mut app, 300.);
    }
    let compact = draw(&mut app, 300.);
    assert!(!compact.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Rect(r) if (side.right() - 16. ..= side.right()).contains(&r.rect.center().x)
            && r.rect.top() > side.top() + 60. && r.rect.width() <= 16. && r.rect.height() > 30.
    )));

    click_label(&mut app, &ctx, "TAGS");
    click_label(&mut app, &ctx, "REMOTE");
    assert_eq!(remote_height(&draw(&mut app, 800.)), preferred);
    let tight = remote_height(&draw(&mut app, 470.));
    assert!(tight >= 24. && tight < preferred);
    assert_eq!(remote_height(&draw(&mut app, 800.)), preferred);
}

#[test]
fn filtering_only_allows_resizing_explicitly_open_sections() {
    let tmp = temp();
    init(tmp.path());
    let ctx = egui::Context::default();
    let mut app = Workspace::new(
        &ctx,
        Some(tmp.path().into()),
        Some(tmp.path().join("frame.png")),
    );
    app.refs_filter = "main".into();
    let output = frame(&mut app, &ctx, vec![]);
    let side = egui::containers::panel::PanelState::load(&ctx, "references".into())
        .unwrap()
        .rect;
    let edge_above = |label| {
        egui::pos2(
            side.center().x,
            label_position(&output, side, label).y - 15.,
        )
    };
    let saved = serde_json::to_value(&app.prefs.sections).unwrap();
    for (label, offset) in [("TAGS", -2.), ("TAGS", 1.), ("STASHES", 1.)] {
        let edge = edge_above(label) + egui::vec2(0., offset);
        drag(&mut app, &ctx, edge, edge + egui::vec2(0., 36.));
        assert_eq!(serde_json::to_value(&app.prefs.sections).unwrap(), saved);
    }

    let local_edge = edge_above("REMOTE");
    drag(&mut app, &ctx, local_edge, local_edge + egui::vec2(0., 36.));
    let resized = serde_json::to_value(&app.prefs.sections).unwrap();
    assert_ne!(resized[0]["height"], saved[0]["height"]);
    assert_eq!(
        resized.as_array().unwrap()[2..],
        saved.as_array().unwrap()[2..]
    );
}

#[test]
fn scrolling_a_short_sidebar_leaves_collapsed_headers_in_view() {
    let tmp = temp();
    init(tmp.path());
    let ctx = egui::Context::default();
    let mut app = Workspace::new(
        &ctx,
        Some(tmp.path().into()),
        Some(tmp.path().join("frame.png")),
    );
    for header in ["TAGS", "STASHES"] {
        click_label(&mut app, &ctx, header);
    }
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., 300.));
    let mut draw = |events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ctx| app.tick(ctx),
        )
    };
    let before = draw(vec![]);
    let sidebar = egui::containers::panel::PanelState::load(&ctx, "references".into())
        .unwrap()
        .rect;
    let local = label_position(&before, sidebar, "LOCAL");
    let dock = |frame: &egui::FullOutput| {
        ["WORKTREES", "SUBMODULES"].map(|name| label_position(frame, sidebar, name).y)
    };
    let headers = dock(&before);
    assert!((headers[0] - (sidebar.bottom() - 45.)).abs() < 1.5);
    assert!((headers[1] - (sidebar.bottom() - 15.)).abs() < 1.5);
    draw(vec![
        egui::Event::PointerMoved(local),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., -250.),
            modifiers: Default::default(),
        },
    ]);
    for _ in 0..35 {
        draw(vec![]);
    }
    let after = draw(vec![]);
    assert_eq!(dock(&after), headers);
    let last_open = label_position(&after, sidebar, "STASHES");
    assert!(last_open.y >= local.y && last_open.y < headers[0]);
}

#[test]
fn commit_context_and_graph_menus_use_the_branch_menu_style() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "notes", "one", "First revision");
    let first = git(root, &["rev-parse", "HEAD"]).unwrap();
    change(root, "notes", "two", "Second revision");
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    let original_style = ctx.style();
    let first_row = label_position(
        &frame(&mut app, &ctx, vec![]),
        egui::Rect::EVERYTHING,
        "First revision",
    );
    pointer_click(&mut app, &ctx, first_row, egui::PointerButton::Secondary);

    let check_menu = |output: &egui::FullOutput, labels: &[&str], fill| {
        let items: Vec<_> = labels
            .iter()
            .map(|s| label_position(output, ctx.screen_rect(), s))
            .collect();
        assert!(items
            .windows(2)
            .all(|pair| (pair[1].y - pair[0].y - 24.).abs() <= 1.));
        assert!(output.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Vec(parts) if parts.iter().any(|s| matches!(s, egui::Shape::Rect(r)
            if items.iter().all(|pos| r.rect.contains(*pos)) && r.corner_radius.nw == 12
            && r.fill == fill && r.stroke.color == egui::Color32::from_rgb(82, 85, 93))))));
        assert_eq!(ctx.style(), original_style);
    };
    check_menu(
        &frame(&mut app, &ctx, vec![]),
        &["Create tag here", "Create annotated tag here"],
        egui::Color32::from_rgb(53, 55, 61),
    );
    click_label(&mut app, &ctx, "Create tag here");
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Text("verified-tag".into())],
    );
    click_label(&mut app, &ctx, "Submit");
    wait_for_job(&mut app);
    assert_eq!(
        git(&root, &["rev-parse", "refs/tags/verified-tag"]).unwrap(),
        first
    );

    let inspector = egui::containers::panel::PanelState::load(&ctx, "inspector".into())
        .unwrap()
        .rect;
    let output = frame(&mut app, &ctx, vec![]);
    label_position(&output, inspector, git::short(&first));
    assert!(find_label(&output, inspector, "Actions ▾").is_none());

    let heading = label_position(&output, ctx.screen_rect(), "COMMIT MESSAGE");
    let columns = egui::pos2(inspector.left() - 9., heading.y);
    assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Rect(r) if r.rect.contains(columns) && r.rect.width() < 40. && r.fill != egui::Color32::TRANSPARENT
    )), "the column settings icon should share the header background");
    pointer_click(&mut app, &ctx, columns, egui::PointerButton::Primary);
    let menu = frame(&mut app, &ctx, vec![]);
    check_menu(
        &menu,
        &["Branch / Tag", "Graph", "Commit Message", "Date", "Hash"],
        paint::PANEL,
    );
    for removed in ["Compare revisions", "Browse file tree"] {
        assert!(find_label(&menu, ctx.screen_rect(), removed).is_none());
    }
    let hash_before = app.prefs.sha;
    click_label(&mut app, &ctx, "Hash");
    assert_ne!(app.prefs.sha, hash_before);
    if let Some(path) = std::env::var_os("GITGUI_GRAPH_MENU_SCREENSHOT") {
        let path = std::path::PathBuf::from(path);
        let ctx = egui::Context::default();
        let mut preview = Workspace::new(&ctx, Some(root.into()), Some(path.clone()));
        preview.select_graph_commit(0, egui::Modifiers::NONE);
        preview.select_graph_commit(1, egui::Modifiers::SHIFT);
        screenshot::render_with_events(&path, &ctx, &mut preview, Default::default(), |frame| {
            match frame {
                5 => vec![egui::Event::PointerMoved(columns)],
                6 | 7 => vec![egui::Event::PointerButton {
                    pos: columns,
                    button: egui::PointerButton::Primary,
                    pressed: frame == 6,
                    modifiers: Default::default(),
                }],
                _ => vec![],
            }
        })
        .unwrap();
    }
}

#[test]
fn selected_commits_show_their_files_and_act_on_the_whole_selection() {
    use egui::{Modifiers, PointerButton};
    use workspace::{Dialog, View};
    let tmp = temp();
    let root = tmp.path().join("repo");
    fs::create_dir_all(root.join("app")).unwrap();
    init(&root);
    git(&root, &["config", "user.name", "yummy"]).unwrap();
    for path in [
        "app/app.tsx",
        "package.json",
        "package-lock.json",
        "README.md",
    ] {
        fs::write(root.join(path), "original\n").unwrap();
    }
    git(&root, &["add", "."]).unwrap();
    git(&root, &["commit", "-m", "Base tree"]).unwrap();
    let base = git(&root, &["rev-parse", "HEAD"]).unwrap();
    git(&root, &["switch", "-c", "hook"]).unwrap();
    fs::write(root.join("lefthook.yml"), "enabled\n").unwrap();
    git(&root, &["add", "lefthook.yml"]).unwrap();
    change(&root, "package.json", "hooks\n", "git hooks");
    change(&root, "package-lock.json", "locked\n", "test-file add");
    change(&root, "README.md", "tested\n", "test");
    fs::write(root.join("package.json"), "finished\n").unwrap();
    git(&root, &["add", "package.json"]).unwrap();
    change(&root, "app/app.tsx", "updated\n", "test hook");
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.clone()), Some(tmp.path().join("frame.png")));
    app.prefs.commit_files = serde_json::from_str(r#"{"reversed":true}"#).unwrap();
    let graph = egui::Rect::from_min_max(egui::pos2(274., 82.), egui::pos2(940., 800.));
    let initial = frame(&mut app, &ctx, vec![]);
    let [tip, second, third, oldest, outside] = [
        "test hook",
        "test",
        "test-file add",
        "git hooks",
        "Base tree",
    ]
    .map(|s| label_position(&initial, graph, s));
    let ids: Vec<_> = app.repo.commits[..4].iter().map(|c| c.id.clone()).collect();
    modified_click(
        &mut app,
        &ctx,
        oldest,
        PointerButton::Primary,
        Modifiers::SHIFT,
    );
    let selected = frame(&mut app, &ctx, vec![]);
    assert_eq!(app.multi.as_ref().unwrap().ids, ids);
    assert_eq!(app.details.iter().filter(|c| c.x == 'M').count(), 4);
    assert_eq!(app.details.iter().filter(|c| c.x == 'A').count(), 1);
    assert_eq!(app.details.last().unwrap().path, Path::new("README.md"));
    let inspector = egui::containers::panel::PanelState::load(&ctx, "inspector".into())
        .unwrap()
        .rect;
    for label in [
        "4 commits selected",
        "Viewing diff of 4 commits",
        "test hook",
        "test",
        "test-file add",
        "git hooks",
        "4 modified",
        "1 added",
        "lefthook.yml",
    ] {
        label_position(&selected, inspector, label);
    }
    check_file_mode_alignment(&selected, inspector);
    for mode in ["Tree", "Path"] {
        click_label(&mut app, &ctx, mode);
        let files = frame(&mut app, &ctx, vec![]);
        assert!(find_label(&files, inspector, "A").is_none());
        assert!(
            label_position(&files, inspector, "lefthook.yml").y
                < label_position(&files, inspector, "README.md").y
        );
    }
    if let Some(path) = std::env::var_os("GITGUI_MULTI_COMMIT_SCREENSHOT") {
        let path = std::path::PathBuf::from(path);
        let ctx = egui::Context::default();
        let mut preview = Workspace::new(&ctx, Some(root.clone()), Some(path.clone()));
        preview.select_graph_commit(3, Modifiers::SHIFT);
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1908., 1142.),
            )),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(1.8);
        screenshot::render_workspace(&path, &ctx, &mut preview, input).unwrap();
    }
    click_label(&mut app, &ctx, "lefthook.yml");
    assert!(
        matches!(&app.view, View::Diff(d) if d.side == Side::Compare(base.clone(), ids[0].clone()) && d.lines.iter().any(|l| l == "+enabled"))
    );
    press(&mut app, &ctx, egui::Key::Escape);
    app.refresh(true);
    assert_eq!(app.multi.as_ref().unwrap().ids, ids);
    pointer_click(&mut app, &ctx, second, PointerButton::Secondary);
    let menu = frame(&mut app, &ctx, vec![]);
    for label in [
        "Cherry pick 4 commits",
        "Revert 4 commits",
        "Squash 4 commits",
        "Drop 4 commits",
        "Copy commit SHAs",
        "Create patch from commits",
    ] {
        label_position(&menu, egui::Rect::EVERYTHING, label);
    }
    click_label(&mut app, &ctx, "Create patch from commits");
    let Some(Dialog::Form(mut patch)) = app.dialog.take() else {
        panic!("expected patch form")
    };
    let path = tmp.path().join("selected.patch");
    patch.values[0] = path.display().to_string();
    patch.run(&root).unwrap();
    assert_eq!(
        fs::read(path).unwrap(),
        crate::git::execute(&root, &["diff", "--binary", &base, &ids[0]], None).unwrap()
    );

    pointer_click(&mut app, &ctx, third, PointerButton::Secondary);
    click_label(&mut app, &ctx, "Squash 4 commits");
    let Some(Dialog::Plan(plan, _)) = app.dialog.take() else {
        panic!("expected rebase plan")
    };
    assert_eq!(
        plan.rows.iter().map(|r| r.op.as_str()).collect::<Vec<_>>(),
        ["pick", "squash", "squash", "squash"]
    );
    modified_click(
        &mut app,
        &ctx,
        second,
        PointerButton::Primary,
        Modifiers::COMMAND,
    );
    let group = app.multi.as_ref().unwrap();
    assert_eq!(group.ids.len(), 3);
    assert!(group.range.is_none());
    assert_eq!(group.by_path[Path::new("package.json")].len(), 2);
    assert!(!app.details.iter().any(|f| f.path == Path::new("README.md")));
    click_label(&mut app, &ctx, "package.json");
    click_label(
        &mut app,
        &ctx,
        &format!("{}  git hooks", crate::git::short(&ids[3])),
    );
    assert!(
        matches!(&app.view, View::Diff(d) if d.side == Side::Commit(ids[3].clone()) && d.lines.iter().any(|l| l == "+hooks"))
    );
    press(&mut app, &ctx, egui::Key::Escape);
    modified_click(
        &mut app,
        &ctx,
        third,
        PointerButton::Primary,
        Modifiers::COMMAND,
    );
    assert_eq!(
        app.multi.as_ref().unwrap().range.as_ref(),
        Some(&(ids[3].clone(), ids[0].clone()))
    );
    click_label(&mut app, &ctx, "Actions ▾");
    click_label(&mut app, &ctx, "Show changes from both commits");
    assert!(!app.multi.as_ref().unwrap().compares_pair());
    assert!(app
        .details
        .iter()
        .any(|f| f.path == Path::new("lefthook.yml")));
    assert!(!app
        .details
        .iter()
        .any(|f| f.path == Path::new("package-lock.json")));
    pointer_click(&mut app, &ctx, outside, PointerButton::Secondary);
    assert!(app.multi.is_none() && app.selected == base);
    press(&mut app, &ctx, egui::Key::Escape);
    click(&mut app, &ctx, tip.x, tip.y);
    modified_click(
        &mut app,
        &ctx,
        outside,
        PointerButton::Primary,
        Modifiers::SHIFT,
    );
    assert_eq!(app.details.len(), 5);
    assert!(
        app.details.iter().all(|f| f.x == 'A'),
        "a range including the root compares against an empty tree"
    );
    let shift_up = egui::Event::Key {
        key: egui::Key::ArrowUp,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::SHIFT,
    };
    frame_with_modifiers(&mut app, &ctx, vec![shift_up], Modifiers::SHIFT);
    assert_eq!(
        app.multi.as_ref().unwrap().ids,
        ids,
        "Shift+Up contracts the original range"
    );
    app.search = Some("test".into());
    app.select(&ids[0]);
    app.select_graph_commit(2, Modifiers::SHIFT);
    assert_eq!(app.multi.as_ref().unwrap().ids, ids[..3]);
}

#[test]
fn batch_cherry_pick_and_revert_keep_dependency_order_and_other_branches() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "a", "base\n", "Base");
    let base = git(root, &["rev-parse", "HEAD"]).unwrap();
    git(root, &["switch", "-c", "source"]).unwrap();
    change(root, "a", "first\n", "First selected");
    change(root, "skip", "keep on source", "Unselected");
    change(root, "a", "second\n", "Second selected");
    let source_tip = git(root, &["rev-parse", "HEAD"]).unwrap();
    git(root, &["switch", "main"]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    app.select(&source_tip);
    app.select_graph_commit(2, egui::Modifiers::COMMAND);
    let graph = egui::Rect::from_min_max(egui::pos2(274., 82.), egui::pos2(940., 800.));
    let selected = label_position(&frame(&mut app, &ctx, vec![]), graph, "First selected");
    pointer_click(&mut app, &ctx, selected, egui::PointerButton::Secondary);
    click_label(&mut app, &ctx, "Cherry pick 2 commits");
    click_label(&mut app, &ctx, "Yes");
    wait_for_job(&mut app);
    assert!(app.error.is_none());
    assert_eq!(
        git(root, &["log", "--format=%s", &format!("{base}..main")]).unwrap(),
        "Second selected\nFirst selected"
    );
    assert_eq!(fs::read_to_string(root.join("a")).unwrap(), "second\n");
    assert!(!root.join("skip").exists());
    click_label(&mut app, &ctx, "Actions ▾");
    click_label(&mut app, &ctx, "Revert 2 commits");
    click_label(&mut app, &ctx, "Yes");
    wait_for_job(&mut app);
    assert!(app.error.is_none());
    assert_eq!(
        git(root, &["rev-parse", "HEAD^{tree}"]).unwrap(),
        git(root, &["rev-parse", &format!("{base}^{{tree}}")]).unwrap()
    );
    assert_eq!(git(root, &["rev-parse", "source"]).unwrap(), source_tip);
}

#[test]
fn selected_history_edits_keep_surrounding_commits_and_check_the_branch() {
    use rebase::{BlockAction::*, SelectedHistory};
    let tmp = temp();
    let root = tmp.path();
    init(root);
    for name in ["base", "one", "two", "three", "four", "five"] {
        change(root, name, name, name);
    }
    let repo = Repo::read(root, 20).unwrap();
    git(root, &["branch", "original"]).unwrap();
    for (action, depths, subjects) in [
        (MoveUp, [1, 2], "base one two five three four"),
        (MoveDown, [1, 2], "base one three four two five"),
        (Squash, [1, 2], "base one two three five"),
        (Drop, [1, 3], "base one three five"),
    ] {
        git(root, &["switch", "-C", "trial", "original"]).unwrap();
        let current = Repo::read(root, 20).unwrap();
        let ids = depths.map(|i| current.commits[i].id.clone());
        let selection = SelectedHistory::selected(&current, &ids).unwrap();
        let plan = selection.plan(&current, action).unwrap();
        git(root, &["switch", "main"]).unwrap();
        assert!(
            plan.start(root).is_err(),
            "a different branch may share the same tip"
        );
        git(root, &["switch", "trial"]).unwrap();
        plan.start(root).unwrap();
        assert_eq!(
            git(root, &["log", "--reverse", "--format=%s"])
                .unwrap()
                .lines()
                .collect::<Vec<_>>()
                .join(" "),
            subjects
        );
        assert_eq!(git(root, &["rev-parse", "original"]).unwrap(), repo.head);
        assert_eq!(root.join("four").exists(), action != Drop);
    }
}

#[test]
fn graph_commit_menu_uses_the_clicked_revision_and_real_branch_tip() {
    use egui::{Event, PointerButton};
    use workspace::Dialog;
    let tmp = temp();
    let root = tmp.path().join("repo");
    fs::create_dir(&root).unwrap();
    init(&root);
    change(&root, "base", "base", "Initial commit");
    git(&root, &["switch", "-c", "side"]).unwrap();
    change(&root, "side", "side", "Other branch");
    git(&root, &["switch", "-c", "hook", "main"]).unwrap();
    for message in ["git hook", "test-file", "test", "test hook"] {
        change(&root, message, message, message);
    }
    git(
        &root,
        &["remote", "add", "origin", tmp.path().to_str().unwrap()],
    )
    .unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.clone()), Some(tmp.path().join("frame.png")));
    let screen = egui::Rect::EVERYTHING;
    let graph = egui::Rect::from_min_max(egui::pos2(274., 82.), egui::pos2(940., 800.));
    let at = |app: &mut Workspace, title| {
        let p = label_position(&frame(app, &ctx, vec![]), graph, title);
        pointer_click(app, &ctx, p, PointerButton::Secondary);
        frame(app, &ctx, vec![])
    };
    let tip = app.repo.head.clone();
    let prev = git(&root, &["rev-parse", "HEAD^"]).unwrap();
    let opened = at(&mut app, "test hook");
    let expected = [
        "Pull (fast-forward if possible)",
        "Push",
        "Set Upstream",
        "Checkout this commit",
        "Create worktree from this commit",
        "Create branch here",
        "Reset hook to this commit",
        "Edit commit message",
        "Revert commit",
        "Drop commit",
        "Move commit down",
        "Copy branch name",
        "Copy commit sha",
        "Create patch from commit",
        "Create tag here",
        "Create annotated tag here",
    ];
    let area = egui::Rect::from_min_max(egui::pos2(0., 83.), egui::pos2(1251., 800.));
    let positions = expected.map(|s| label_position(&opened, area, s));
    assert!(positions.windows(2).all(|p| p[0].y < p[1].y));
    for absent in [
        "Move commit up",
        "Cherry pick commit",
        "Apply patch",
        "Rename hook",
        "Delete hook",
        "Pin to Left",
        "Solo",
    ] {
        assert!(find_label(&opened, screen, absent).is_none(), "{absent}");
    }
    if let Some(path) = std::env::var_os("GITGUI_COMMIT_MENU_SCREENSHOT") {
        let path = std::path::PathBuf::from(path);
        let p = label_position(&opened, graph, "test hook");
        let ctx = egui::Context::default();
        let mut preview = Workspace::new(&ctx, Some(root.clone()), Some(path.clone()));
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(2.);
        screenshot::render_with_events(&path, &ctx, &mut preview, input, |n| match n {
            8 => vec![Event::PointerMoved(p)],
            9 | 10 => vec![Event::PointerButton {
                pos: p,
                button: PointerButton::Secondary,
                pressed: n == 9,
                modifiers: Default::default(),
            }],
            _ => vec![],
        })
        .unwrap();
    }
    click_label(&mut app, &ctx, "Drop commit");
    assert!(matches!(app.dialog, Some(Dialog::Prompt(_))));
    click_label(&mut app, &ctx, "Cancel");
    assert_eq!(git(&root, &["rev-parse", "HEAD"]).unwrap(), tip);

    let older = at(&mut app, "test");
    assert_eq!(app.selected, prev);
    for absent in ["Drop commit", "Copy branch name", "Set Upstream"] {
        assert!(find_label(&older, screen, absent).is_none());
    }
    for present in [
        "Move commit up",
        "Move commit down",
        "Edit commit message",
        "Cherry pick commit",
    ] {
        label_position(&older, screen, present);
    }
    click_label(&mut app, &ctx, "Create patch from commit");
    assert!(
        matches!(app.dialog.take(), Some(Dialog::Form(f)) if f.action == Action::ExportPatch && f.values[1] == prev)
    );
    let other = at(&mut app, "Other branch");
    for absent in [
        "Drop commit",
        "Edit commit message",
        "Move commit up",
        "Move commit down",
    ] {
        assert!(find_label(&other, screen, absent).is_none());
    }
    click_label(&mut app, &ctx, "Set Upstream");
    label_position(
        &frame(&mut app, &ctx, vec![]),
        screen,
        "What remote/branch should \"side\" push to and pull from?",
    );
    click_label(&mut app, &ctx, "Cancel");
    app.search = Some("test-fi".into());
    let filtered = at(&mut app, "test-file");
    assert!(find_label(&filtered, screen, "Drop commit").is_none());
    click_label(&mut app, &ctx, "Copy commit sha");
    app.search = None;
    at(&mut app, "test hook");
    click_label(&mut app, &ctx, "Drop commit");
    click_label(&mut app, &ctx, "Drop commit");
    wait_for_job(&mut app);
    assert_eq!(app.repo.head, prev);
    assert_eq!(app.selected, prev);
    assert!(!root.join("test hook").exists());
    assert_eq!(git(&root, &["show", "side:side"]).unwrap(), "side");
    app.undo_redo(false);
    wait_for_job(&mut app);
    assert_eq!(app.repo.head, tip);
    at(&mut app, "test hook");
    click_label(&mut app, &ctx, "Edit commit message");
    assert!(ctx.memory(|m| m.has_focus("edit-commit-message".into())));
    frame(
        &mut app,
        &ctx,
        vec![
            Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            },
            Event::Text("Updated hook".into()),
        ],
    );
    click_label(&mut app, &ctx, "Update Message");
    wait_for_job(&mut app);
    assert_eq!(
        git(&root, &["log", "-1", "--format=%s"]).unwrap(),
        "Updated hook"
    );
    at(&mut app, "Updated hook");
    click_label(&mut app, &ctx, "Move commit down");
    wait_for_job(&mut app);
    assert_eq!(
        git(&root, &["log", "-2", "--format=%s"]).unwrap(),
        "test\nUpdated hook"
    );
    assert_eq!(app.selected, git(&root, &["rev-parse", "HEAD^"]).unwrap());
}

#[test]
fn commit_message_card_opens_from_text_or_padding_and_preserves_pending_changes() {
    use egui::{Event, Key, Modifiers, PointerButton};
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "notes", "one", "First");
    change(root, "notes", "two", "Earlier");
    let earlier = git(root, &["rev-parse", "HEAD"]).unwrap();
    let body = "First paragraph\n\n  Indented line";
    change(root, "notes", "three", &format!("agents\n\n{body}"));
    let tip = git(root, &["rev-parse", "HEAD"]).unwrap();
    fs::write(root.join("notes"), "staged").unwrap();
    git(root, &["add", "notes"]).unwrap();
    fs::write(root.join("notes"), "working").unwrap();

    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    app.draft.title = "Work in progress".into();
    app.select(&tip);
    let out = frame(&mut app, &ctx, vec![]);
    let panel = egui::containers::panel::PanelState::load(&ctx, "inspector".into())
        .unwrap()
        .rect;
    check_file_mode_alignment(&out, panel);
    let title = label_position(&out, panel, "agents");
    let description = label_position(&out, panel, body);
    let blank = egui::pos2(panel.right() - 14., description.y + 32.);
    for pos in [description, blank] {
        pointer_click(&mut app, &ctx, pos, PointerButton::Primary);
        assert!(ctx.memory(|m| m.has_focus("edit-commit-message".into())));
        let out = frame(&mut app, &ctx, vec![]);
        for label in ["agents", "66", body] {
            label_position(&out, panel, label);
        }
        let save = label_position(&out, panel, "Update Message");
        let cancel = label_position(&out, panel, "Cancel Amend");
        assert!(((save.x + cancel.x) / 2. - panel.center().x).abs() < 3.);
        let description = ctx.read_response("edit-commit-description".into()).unwrap();
        let gap = save.y - 15. - description.rect.bottom();
        assert!((0. ..=12.).contains(&gap), "gap below description: {gap}");
        frame(&mut app, &ctx, vec![Event::Text("discard".into())]);
        click_label(&mut app, &ctx, "Cancel Amend");
        assert!(app.message_edit.is_none());
        assert_eq!(git(root, &["rev-parse", "HEAD"]).unwrap(), tip);
    }

    pointer_click(&mut app, &ctx, title, PointerButton::Primary);
    press_with_modifiers(&mut app, &ctx, Key::A, Modifiers::COMMAND);
    press(&mut app, &ctx, Key::Backspace);
    press_with_modifiers(&mut app, &ctx, Key::Enter, Modifiers::COMMAND);
    assert!(app.message_edit.is_some());
    assert_eq!(app.repo.head, tip);
    frame(&mut app, &ctx, vec![Event::Text("Новый заголовок".into())]);
    click_label(&mut app, &ctx, body);
    press_with_modifiers(&mut app, &ctx, Key::A, Modifiers::COMMAND);
    frame(
        &mut app,
        &ctx,
        vec![Event::Paste("Line one\n\nLine two".into())],
    );
    click_label(&mut app, &ctx, "Update Message");
    wait_for_job(&mut app);
    assert!(app.message_edit.is_none());
    assert_eq!(app.selected, app.repo.head);
    assert_eq!(
        git(root, &["show", "-s", "--format=%B", "HEAD"]).unwrap(),
        "Новый заголовок\n\nLine one\n\nLine two"
    );
    assert_eq!(git(root, &["show", "HEAD:notes"]).unwrap(), "three");
    assert_eq!(git(root, &["show", ":notes"]).unwrap(), "staged");
    assert_eq!(fs::read_to_string(root.join("notes")).unwrap(), "working");
    assert_eq!(app.draft.title, "Work in progress");

    app.select(&earlier);
    let out = frame(&mut app, &ctx, vec![]);
    pointer_click(
        &mut app,
        &ctx,
        label_position(&out, panel, "Earlier"),
        PointerButton::Primary,
    );
    press_with_modifiers(&mut app, &ctx, Key::Z, Modifiers::COMMAND);
    label_position(&frame(&mut app, &ctx, vec![]), panel, "Earlier");
    click_label(&mut app, &ctx, "Cancel Reword");
    assert!(app.message_edit.is_none());
    let first = git(root, &["rev-parse", "HEAD~2"]).unwrap();
    app.select(&first);
    let out = frame(&mut app, &ctx, vec![]);
    pointer_click(
        &mut app,
        &ctx,
        label_position(&out, panel, "First"),
        PointerButton::Primary,
    );
    assert!(app.message_edit.is_none());
}

#[test]
fn commit_edits_preserve_work_and_follow_parents_across_interleaved_rows() {
    use rebase::{CommitAction::*, CommitEdit};
    let tmp = temp();
    let p = tmp.path();
    init(p);
    for name in ["base", "one", "two", "three"] {
        change(p, name, name, name);
    }
    let read = || Repo::read(p, 100).unwrap();
    let history = || git(p, &["log", "--format=%s", "-4"]).unwrap();
    let repo = read();
    let tip = repo.head.clone();
    let other = git(p, &["rev-parse", "HEAD~1"]).unwrap();
    git(p, &["branch", "saved", &tip]).unwrap();
    git(p, &["config", "rebase.updateRefs", "true"]).unwrap();
    fs::write(p.join("local"), "staged").unwrap();
    git(p, &["add", "local"]).unwrap();
    fs::write(p.join("local"), "working").unwrap();
    let index = git(p, &["write-tree"]).unwrap();
    let mut message = CommitEdit::new(&repo, &tip, Reword).unwrap();
    message.plan.rows[0].message = "New subject\n\nSecond paragraph".into();
    message.run(p).unwrap();
    assert_eq!(
        git(p, &["rev-parse", "HEAD^{tree}"]).unwrap(),
        git(p, &["rev-parse", "saved^{tree}"]).unwrap()
    );
    assert_eq!(
        git(p, &["show", "-s", "--format=%B", "HEAD"]).unwrap(),
        "New subject\n\nSecond paragraph"
    );
    assert_eq!(git(p, &["write-tree"]).unwrap(), index);
    assert!(CommitEdit::new(&repo, &tip, Drop).unwrap().run(p).is_err());
    let repo = read();
    let drop_tip = CommitEdit::new(&repo, &repo.head, Drop).unwrap();
    git(p, &["switch", "-c", "same-sha"]).unwrap();
    assert!(drop_tip.run(p).is_err());
    git(p, &["switch", "main"]).unwrap();
    drop_tip.run(p).unwrap();
    assert_eq!(git(p, &["rev-parse", "HEAD"]).unwrap(), other);
    assert_eq!(git(p, &["show", ":local"]).unwrap(), "staged");
    assert_eq!(fs::read_to_string(p.join("local")).unwrap(), "working");
    git(p, &["stash", "push"]).unwrap();
    git(p, &["reset", "--hard", "saved"]).unwrap();
    let repo = read();
    let tree = git(p, &["rev-parse", "HEAD^{tree}"]).unwrap();
    CommitEdit::new(&repo, &tip, MoveDown)
        .unwrap()
        .run(p)
        .unwrap();
    assert_eq!(history(), "two\nthree\none\nbase");
    let repo = read();
    let moved = git(p, &["rev-parse", "HEAD^"]).unwrap();
    CommitEdit::new(&repo, &moved, MoveUp)
        .unwrap()
        .run(p)
        .unwrap();
    assert_eq!(history(), "three\ntwo\none\nbase");
    let older = git(p, &["rev-parse", "HEAD~2"]).unwrap();
    let mut reword = CommitEdit::new(&read(), &older, Reword).unwrap();
    reword.plan.rows[0].message = "One revised\n\nWith a body".into();
    reword.run(p).unwrap();
    assert_eq!(history(), "three\ntwo\nOne revised\nbase");
    assert_eq!(git(p, &["rev-parse", "HEAD^{tree}"]).unwrap(), tree);
    assert_eq!(git(p, &["rev-parse", "saved"]).unwrap(), tip);
    git(
        p,
        &["merge", "--no-ff", "-s", "ours", "-m", "merge", "saved"],
    )
    .unwrap();
    let repo = read();
    assert!(CommitEdit::new(&repo, &repo.head, Drop).is_err());
    assert!(CommitEdit::new(&repo, &repo.head, MoveDown).is_err());
    change(p, "after", "after", "above merge");
    let repo = read();
    assert!(CommitEdit::new(&repo, &repo.head, Drop).is_ok());
    assert!(CommitEdit::new(&repo, &repo.head, MoveDown).is_err());
    git(p, &["switch", "--detach"]).unwrap();
    assert!(CommitEdit::new(&read(), &repo.head, Drop).is_err());
}

#[test]
fn checkout_from_the_branch_menu_runs_immediately_and_protects_local_edits() {
    let tmp = temp();
    let p = tmp.path();
    init(p);
    change(p, "notes", "one", "First");
    git(p, &["branch", "topic"]).unwrap();
    change(p, "notes", "two", "Second");
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(p.into()), Some(p.join("frame.png")));
    let output = frame(&mut app, &ctx, vec![]);
    let side = egui::containers::panel::PanelState::load(&ctx, "references".into())
        .unwrap()
        .rect;
    let topic = label_position(&output, side, "topic");
    pointer_click(&mut app, &ctx, topic, egui::PointerButton::Secondary);
    click_label(&mut app, &ctx, "Checkout topic");
    assert!(app.dialog.is_none() && app.ref_menu.is_none());
    wait_for_job(&mut app);
    assert_eq!(app.repo.branch, "topic");
    assert_eq!(fs::read_to_string(p.join("notes")).unwrap(), "one");

    fs::write(p.join("notes"), "unsaved").unwrap();
    app.form(Action::Checkout, Some("refs/heads/main"));
    wait_for_job(&mut app);
    assert!(app.dialog.is_none() && app.error.is_some());
    assert_eq!(git(p, &["branch", "--show-current"]).unwrap(), "topic");
    assert_eq!(fs::read_to_string(p.join("notes")).unwrap(), "unsaved");

    app.form(Action::Checkout, None);
    assert!(matches!(app.dialog, Some(workspace::Dialog::Form(_))));
}

#[test]
fn git_results_stack_over_the_workspace_and_dismiss_independently() {
    let tmp = temp();
    let p = tmp.path().join("work");
    fs::create_dir(&p).unwrap();
    init(&p);
    change(&p, "notes", "one", "First");
    git(&p, &["switch", "-c", "feature/notes"]).unwrap();
    change(&p, "notes", "two", "Update notes");
    git(&p, &["switch", "main"]).unwrap();
    let remote = tmp.path().join("origin.git");
    git(tmp.path(), &["init", "--bare", remote.to_str().unwrap()]).unwrap();
    git(&p, &["remote", "add", "origin", remote.to_str().unwrap()]).unwrap();

    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(p.clone()), Some(tmp.path().join("frame.png")));
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1251., 800.));
    let draw = |app: &mut Workspace, time, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| app.tick(ctx),
        )
    };
    let card = |id: usize| ctx.memory(|m| m.area_rect(egui::Id::new(("git-notification", id))));
    assert!(card(0).is_none());
    app.form(Action::Checkout, Some("refs/heads/feature/notes"));
    wait_for_job(&mut app);
    fs::write(p.join("notes"), "my edits").unwrap();
    app.form(Action::Checkout, Some("refs/heads/main"));
    wait_for_job(&mut app);
    if let Some(shot) = std::env::var_os("GITGUI_NOTIFICATION_SCREENSHOT") {
        screenshot::render_workspace(Path::new(&shot), &ctx, &mut app, egui::RawInput::default())
            .unwrap();
    }
    draw(&mut app, 2.1, vec![]);
    let view = draw(&mut app, 2.2, vec![]);
    let (ok, err) = (card(0).unwrap(), card(1).unwrap());
    assert_eq!(
        (err.left(), screen.bottom() - err.bottom(), err.width()),
        (16., 32., 352.)
    );
    assert_eq!(err.top() - ok.bottom(), 8.);
    label_position(&view, ok, "Checkout Successful");
    label_position(&view, ok, "feature/notes");
    label_position(&view, err, "Checkout Failed");
    for (card, role) in [(ok, paint::Positive), (err, paint::Negative)] {
        assert!(view.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
            if card.contains_rect(r.rect) && r.fill == role.color() && r.rect.size() == egui::vec2(22., 22.))));
    }
    assert!(view.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if err.contains(t.pos) && t.galley.text().contains("would be overwritten") && t.galley.text().contains("notes"))));
    click(&mut app, &ctx, err.center().x, err.center().y);
    let hover = egui::Event::PointerMoved(err.center());
    draw(&mut app, 2.5, vec![hover]);
    let view = draw(&mut app, 12., vec![]);
    assert!(find_label(&view, screen, "Checkout Successful").is_none());
    label_position(&view, err, "Checkout Failed");
    click(&mut app, &ctx, err.right() - 21., err.top() + 19.);
    let view = draw(&mut app, 13., vec![]);
    assert!(find_label(&view, screen, "Checkout Failed").is_none());
    assert!(app.logs[app.error.unwrap()]
        .details
        .text
        .contains("would be overwritten"));

    fs::write(p.join("notes"), "two").unwrap();
    app.form(Action::Checkout, Some("refs/heads/main"));
    wait_for_job(&mut app);
    app.form(Action::Merge, Some("refs/heads/feature/notes"));
    wait_for_job(&mut app);
    let mut push = form(Action::Push, &["origin", "main"]);
    push.flag = true;
    app.submit(push);
    wait_for_job(&mut app);
    assert_eq!(git(&remote, &["rev-parse", "main"]).unwrap(), app.repo.head);
    draw(&mut app, 14., vec![]);
    let view = draw(&mut app, 14.1, vec![]);
    label_position(&view, screen, "Merged");
    label_position(&view, screen, "feature/notes into main");
    label_position(&view, screen, "Pushed Successfully");
    label_position(&view, screen, "main to origin");
    draw(&mut app, 14.2, vec![egui::Event::PointerGone]);
    let view = draw(&mut app, 25., vec![]);
    assert!(find_label(&view, screen, "Pushed Successfully").is_none());

    git(&p, &["switch", "-c", "other"]).unwrap();
    change(&p, "notes", "other edits", "Edit on other branch");
    git(&p, &["switch", "main"]).unwrap();
    fs::rename(&remote, tmp.path().join("offline.git")).unwrap();
    fs::write(p.join("notes"), "new edits").unwrap();
    app.draft.title = "Save notes".into();
    app.commit(true);
    wait_for_job(&mut app);
    app.transfer(Action::Push);
    wait_for_job(&mut app);
    app.form(Action::Merge, Some("refs/heads/other"));
    wait_for_job(&mut app);
    assert_eq!(app.repo.op, "merge");
    draw(&mut app, 26., vec![]);
    let view = draw(&mut app, 26.1, vec![]);
    for title in ["Commit Successful", "Push Failed", "Merge Failed"] {
        label_position(&view, screen, title);
    }
    assert!(find_label(&view, screen, "Pushed Successfully").is_none());
}

#[test]
fn branch_comparison_opens_in_the_current_tab_and_keeps_the_file_tree_beside_the_diff() {
    use workspace::{OpenIn, View};

    let tmp = temp();
    let root = tmp.path().join("review");
    fs::create_dir_all(root.join("src")).unwrap();
    init(&root);
    git(&root, &["branch", "-m", "hook"]).unwrap();
    change(
        &root,
        "src/review.rs",
        "fn approved() -> bool {\n    false\n}\n",
        "Initial review",
    );
    git(&root, &["switch", "-c", "test"]).unwrap();
    change(
        &root,
        "target-only.txt",
        "Only on test\n",
        "Update the target",
    );
    git(&root, &["switch", "hook"]).unwrap();
    change(
        &root,
        "src/review.rs",
        "fn approved() -> bool {\n    true\n}\n",
        "Approve the review",
    );
    change(
        &root,
        "src/summary.rs",
        "pub const LIMIT: usize = 20;\n",
        "Add the summary",
    );
    fs::write(root.join("src/review.rs"), "unsaved working changes\n").unwrap();
    let head = git(&root, &["rev-parse", "HEAD"]).unwrap();
    let status = git(&root, &["status", "--porcelain"]).unwrap();
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let mut app = Workspace::new(&ctx, Some(root.clone()), Some(tmp.path().join("frame.png")));
    app.select(&head);
    let tabs = app.prefs.tabs.clone();
    let first = frame(&mut app, &ctx, vec![]);
    let sidebar = egui::containers::panel::PanelState::load(&ctx, "references".into())
        .unwrap()
        .rect;
    let branch = label_position(&first, sidebar, "test");
    pointer_click(&mut app, &ctx, branch, egui::PointerButton::Secondary);
    click_label(&mut app, &ctx, "Compare hook with test");
    assert!(matches!(app.view, View::Compare(_)));
    assert!(app.dialog.is_none() && app.ref_menu.is_none());
    assert_eq!(app.prefs.tabs, tabs);
    assert_eq!(app.prefs.active.as_ref(), Some(&root));
    let view = frame(&mut app, &ctx, vec![]);
    assert_eq!(view.viewport_output.len(), 1);
    assert!(view.viewport_output.contains_key(&egui::ViewportId::ROOT));
    label_position(&view, egui::Rect::EVERYTHING, "Compare branches");
    assert!(find_label(&view, egui::Rect::EVERYTHING, "COMMIT MESSAGE").is_none());
    let tree = egui::containers::panel::PanelState::load(&ctx, "comparison-files".into())
        .unwrap()
        .rect;
    let right = egui::Rect::from_min_max(tree.right_top(), egui::pos2(1251., tree.bottom()));
    let header =
        egui::Rect::from_min_max(egui::pos2(tree.left(), tree.top() - 42.), right.right_top());
    let fields = ["Source", "hook", "Target", "test"].map(|s| label_position(&view, header, s).x);
    assert!(fields.windows(2).all(|pair| pair[0] < pair[1]));
    label_position(&view, tree, "review.rs");
    let next = label_position(&view, tree, "summary.rs");
    label_position(&view, right, "    false");
    label_position(&view, right, "    true");
    assert!(find_label(&view, tree, "target-only.txt").is_none());
    assert!(find_label(&view, right, "Revert Hunk").is_none());
    ctx.style_mut(|style| style.interaction.tooltip_delay = 0.);
    frame(&mut app, &ctx, vec![egui::Event::PointerMoved(next)]);
    let hover = frame(&mut app, &ctx, vec![]);
    let tip = label_rect(&hover, right, "src/summary.rs").expect("path beside the file row");
    assert!(tip.left() >= tree.right() && tip.height() < 25.);
    assert!((tip.center().y - next.y).abs() < 3.);

    if let Some(output) = std::env::var_os("GITGUI_COMPARISON_SCREENSHOT") {
        let path = PathBuf::from(output);
        let ctx = egui::Context::default();
        let mut preview = Workspace::new(&ctx, Some(root.clone()), Some(path.clone()));
        std::mem::swap(&mut preview.view, &mut app.view);
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(2.);
        screenshot::render_workspace(&path, &ctx, &mut preview, input).unwrap();
        app.view = preview.view;
    }

    // File navigation keeps using the commits that supplied the tree, even if a ref moves.
    git(&root, &["branch", "-f", "test", "hook"]).unwrap();
    click(&mut app, &ctx, next.x, next.y);
    let view = frame(&mut app, &ctx, vec![]);
    label_position(&view, right, "pub const LIMIT: usize = 20;");
    label_position(&view, tree, "review.rs");
    click_folder_button(&mut app, &ctx, "Changed files", false);
    let view = frame(&mut app, &ctx, vec![]);
    assert!(find_label(&view, tree, "summary.rs").is_none());
    label_position(&view, right, "pub const LIMIT: usize = 20;");

    press(&mut app, &ctx, egui::Key::ArrowDown);
    press(&mut app, &ctx, egui::Key::F5);
    assert!(matches!(app.view, View::Compare(_)) && app.selected == head);
    let other = tmp.path().join("other");
    fs::create_dir(&other).unwrap();
    init(&other);
    app.open(&other, OpenIn::NewTab);
    assert!(matches!(app.view, View::Graph));
    click_label(&mut app, &ctx, "review");
    let view = frame(&mut app, &ctx, vec![]);
    label_position(&view, right, "pub const LIMIT: usize = 20;");
    assert!(find_label(&view, tree, "summary.rs").is_none());

    // The smallest window at maximum workspace zoom must still fit both pickers.
    let compact = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(740., 470.) / 1.6);
    let _ = ctx.run(
        egui::RawInput {
            screen_rect: Some(compact),
            ..Default::default()
        },
        |ctx| {
            app.tick(ctx);
            assert!(
                ctx.used_rect().right() <= compact.right() + 1.,
                "{:?}",
                ctx.used_rect()
            );
        },
    );
    let view = frame(&mut app, &ctx, vec![]);
    let target = label_position(&view, header, "test");
    click(&mut app, &ctx, target.x, target.y);
    let options = frame(&mut app, &ctx, vec![]);
    let choice = label_position(
        &options,
        egui::Rect::from_min_max(target, right.max),
        "hook",
    );
    click(&mut app, &ctx, choice.x, choice.y);
    label_position(
        &frame(&mut app, &ctx, vec![]),
        right,
        "No changed files between these revisions.",
    );
    click_label(&mut app, &ctx, "Back to history");
    assert!(matches!(app.view, View::Graph));
    app.select(&git(&root, &["rev-parse", "HEAD^"]).unwrap());
    let history = frame(&mut app, &ctx, vec![]);
    label_position(&history, egui::Rect::EVERYTHING, "COMMIT MESSAGE");
    let current = label_position(&history, sidebar, "hook");
    pointer_click(&mut app, &ctx, current, egui::PointerButton::Secondary);
    click_label(&mut app, &ctx, "Compare hook with another revision");
    assert_eq!(app.logs.last().unwrap().details.text, "hook → hook");
    label_position(
        &frame(&mut app, &ctx, vec![]),
        right,
        "No changed files between these revisions.",
    );
    press(&mut app, &ctx, egui::Key::Escape);
    app.select(&head);
    app.search = Some("Update".into());
    app.form(Action::Compare, None);
    let direct = frame(&mut app, &ctx, vec![]);
    label_position(&direct, right, "pub const LIMIT: usize = 20;");
    label_position(&direct, tree, "summary.rs");
    assert!(app.dialog.is_none());

    press(&mut app, &ctx, egui::Key::Escape);
    assert!(matches!(app.view, View::Graph));
    assert_eq!(app.selected, head);
    assert_eq!(app.search.as_deref(), Some("Update"));
    assert_eq!(app.prefs.tabs, [root.clone(), other.clone()]);
    app.form(Action::Compare, None);
    press_with_modifiers(&mut app, &ctx, egui::Key::W, egui::Modifiers::COMMAND);
    assert!(matches!(app.view, View::Graph));
    assert_eq!(app.prefs.active.as_ref(), Some(&root));
    app.form(Action::Compare, None);
    click_label(&mut app, &ctx, "other");
    app.close_tab(&root);
    app.open(&root, OpenIn::NewTab);
    assert!(matches!(app.view, View::Graph));
    assert_eq!(git(&root, &["rev-parse", "HEAD"]).unwrap(), head);
    assert_eq!(git(&root, &["status", "--porcelain"]).unwrap(), status);
    assert_eq!(
        fs::read_to_string(root.join("src/review.rs")).unwrap(),
        "unsaved working changes\n"
    );
}

#[test]
fn remote_branch_menu_uses_the_selected_remote_and_commit() {
    let tmp = temp();
    let work = tmp.path().join("work");
    fs::create_dir(&work).unwrap();
    init(&work);
    change(&work, "base", "one", "Base");
    let base = git(&work, &["rev-parse", "HEAD"]).unwrap();
    git(tmp.path(), &["init", "--bare", "server.git"]).unwrap();
    let server = tmp.path().join("server.git");
    git(&work, &["switch", "-c", "seed"]).unwrap();
    change(&work, "base", "two", "Remote revision");
    let tip = git(&work, &["rev-parse", "HEAD"]).unwrap();
    git(
        &work,
        &["push", "../server.git", "HEAD:refs/heads/topic/review"],
    )
    .unwrap();
    git(&work, &["switch", "main"]).unwrap();
    git(&work, &["remote", "add", "unused", "../offline.git"]).unwrap();
    let done = form(Action::AddRemote, &["origin", "../server.git"])
        .run(&work)
        .unwrap();
    assert!(done.remote_fetch.unwrap().1.is_ok());

    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(work.clone()), Some(tmp.path().join("frame.png")));
    let open = |app: &mut Workspace, label: &str| {
        app.notifications = Default::default();
        let history = frame(app, &ctx, vec![]);
        let mut side = egui::containers::panel::PanelState::load(&ctx, "references".into())
            .unwrap()
            .rect;
        side.min.y = label_position(&history, side, "REMOTE").y + 10.;
        let pos = label_position(&history, side, label);
        pointer_click(app, &ctx, pos, egui::PointerButton::Secondary);
        if label == "review" {
            assert_eq!(
                app.ref_menu.as_ref().map(|m| m.reference.as_str()),
                Some("refs/remotes/origin/topic/review"),
                "row {pos:?}, branch {}",
                app.repo.branch
            );
        }
        pos
    };
    let row = open(&mut app, "review");
    let menu = frame(&mut app, &ctx, vec![]);
    let all = egui::Rect::EVERYTHING;
    for label in [
        "Fast-forward main to origin/topic/review",
        "Merge origin/topic/review into main",
        "Checkout origin/topic/review",
        "Create worktree from origin/topic/review",
        "Compare main with origin/topic/review",
        "Delete origin/topic/review",
        "Create tag here",
        "Create annotated tag here",
    ] {
        label_position(&menu, all, label);
    }
    assert!(find_label(
        &menu,
        all,
        "Interactive Rebase main onto origin/topic/review"
    )
    .is_none());
    let screenshot = |variable: &str, row, hover| {
        let Some(path) = std::env::var_os(variable) else {
            return;
        };
        let path = PathBuf::from(path);
        let preview_ctx = egui::Context::default();
        let mut preview = Workspace::new(&preview_ctx, Some(work.clone()), Some(path.clone()));
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(2.);
        screenshot::render_with_events(&path, &preview_ctx, &mut preview, input, |n| match n {
            8 => vec![egui::Event::PointerMoved(row)],
            9 | 10 => vec![egui::Event::PointerButton {
                pos: row,
                button: egui::PointerButton::Secondary,
                pressed: n == 9,
                modifiers: Default::default(),
            }],
            16 => vec![egui::Event::PointerMoved(hover)],
            _ => vec![],
        })
        .unwrap();
    };
    screenshot("GITGUI_REMOTE_BRANCH_SCREENSHOT", row, row);
    let pos = label_position(&menu, all, "Copy branch name");
    let click = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::PointerMoved(pos), click(true)],
    );
    let copied = frame(&mut app, &ctx, vec![click(false)]);
    assert!(copied
        .platform_output
        .commands
        .contains(&egui::OutputCommand::CopyText("topic/review".into())));

    fs::write(work.join("draft"), "working tree only\n").unwrap();
    fs::write(work.join("new.txt"), "staged version\n").unwrap();
    git(&work, &["add", "new.txt"]).unwrap();
    fs::write(work.join("new.txt"), "working version\n").unwrap();
    let status = git(&work, &["status", "--porcelain"]).unwrap();
    app.refresh(false);
    open(&mut app, "review");
    click_label(&mut app, &ctx, "Compare commit against working directory");
    let comparison = frame(&mut app, &ctx, vec![]);
    label_position(&comparison, all, "Working directory");
    label_position(&comparison, all, "base");
    click_label(&mut app, &ctx, "draft");
    label_position(&frame(&mut app, &ctx, vec![]), all, "working tree only");
    click_label(&mut app, &ctx, "new.txt");
    label_position(&frame(&mut app, &ctx, vec![]), all, "working version");
    assert_eq!(git(&work, &["status", "--porcelain"]).unwrap(), status);
    assert_eq!(git(&work, &["show", ":new.txt"]).unwrap(), "staged version");
    click_label(&mut app, &ctx, "Back to history");

    git(&work, &["restore", "--staged", "new.txt"]).unwrap();
    open(&mut app, "review");
    click_label(&mut app, &ctx, "Fast-forward main to origin/topic/review");
    wait_for_job(&mut app);
    assert_eq!((&app.repo.head, app.repo.branch.as_str()), (&tip, "main"));
    open(&mut app, "review");
    assert!(find_label(
        &frame(&mut app, &ctx, vec![]),
        all,
        "Merge origin/topic/review into main"
    )
    .is_none());
    press(&mut app, &ctx, egui::Key::Escape);
    app.undo_redo(false);
    wait_for_job(&mut app);
    open(&mut app, "review");
    click_label(&mut app, &ctx, "Merge origin/topic/review into main");
    wait_for_job(&mut app);
    assert_eq!(
        git(&work, &["log", "-1", "--format=%s"]).unwrap(),
        "Merge remote-tracking branch 'origin/topic/review'"
    );
    assert_eq!(
        app.repo.commit(&app.repo.head).unwrap().parents,
        [base.clone(), tip.clone()]
    );
    open(&mut app, "review");
    click_label(&mut app, &ctx, "Checkout origin/topic/review");
    wait_for_job(&mut app);
    assert_eq!(app.repo.branch, "topic/review");
    assert_eq!(
        git(&work, &["rev-parse", "--abbrev-ref", "@{upstream}"]).unwrap(),
        "origin/topic/review"
    );

    open(&mut app, "review");
    click_label(&mut app, &ctx, "Delete origin/topic/review");
    assert!(matches!(&app.dialog, Some(workspace::Dialog::Prompt(_))));
    click_label(&mut app, &ctx, "Cancel");
    assert!(app.dialog.is_none() && !app.busy());
    assert_eq!(git(&server, &["rev-parse", "topic/review"]).unwrap(), tip);
    open(&mut app, "review");
    click_label(&mut app, &ctx, "Delete origin/topic/review");
    git(&server, &["update-ref", "refs/heads/topic/review", &base]).unwrap();
    click_label(&mut app, &ctx, "Delete");
    wait_for_job(&mut app);
    assert!(app.logs.last().unwrap().error_summary.is_some());
    assert_eq!(git(&server, &["rev-parse", "topic/review"]).unwrap(), base);
    let origin = open(&mut app, "origin");
    let remove = label_position(&frame(&mut app, &ctx, vec![]), all, "Remove remote");
    screenshot("GITGUI_REMOTE_MENU_SCREENSHOT", origin, remove);
    git(
        &work,
        &[
            "config",
            "remote.origin.fetch",
            "+refs/heads/topic/review:refs/remotes/origin/alias",
        ],
    )
    .unwrap();
    click_label(&mut app, &ctx, "Fetch");
    wait_for_job(&mut app);
    open(&mut app, "alias");
    click_label(&mut app, &ctx, "Delete origin/alias");
    label_position(
        &frame(&mut app, &ctx, vec![]),
        all,
        "This is a destructive operation, are you sure you want to delete \"origin/topic/review\"?",
    );
    click_label(&mut app, &ctx, "Delete");
    wait_for_job(&mut app);
    assert!(git(
        &server,
        &["show-ref", "--verify", "refs/heads/topic/review"]
    )
    .is_err());
    assert_eq!(
        git(&work, &["rev-parse", "refs/heads/topic/review"]).unwrap(),
        tip
    );
    let spaced = "refs/heads/review\u{a0}";
    for branch in ["refs/heads/review", spaced] {
        git(&server, &["update-ref", branch, &tip]).unwrap();
    }
    action(&work, Action::DeleteRemoteBranch, &["origin", spaced, &tip]).unwrap();
    assert!(git(&server, &["show-ref", "--verify", spaced]).is_err());
    assert_eq!(
        git(&server, &["rev-parse", "refs/heads/review"]).unwrap(),
        tip
    );

    open(&mut app, "origin");
    click_label(&mut app, &ctx, "Remove remote");
    assert!(app.dialog.is_none());
    wait_for_job(&mut app);
    assert_eq!(app.repo.remotes, ["unused"]);
    assert_eq!(
        fs::read_to_string(work.join("draft")).unwrap(),
        "working tree only\n"
    );
}

#[test]
fn local_branch_deletion_confirms_the_selected_name_and_tip() {
    let tmp = temp();
    let root = tmp.path().join("project");
    fs::create_dir(&root).unwrap();
    init(&root);
    change(&root, "notes", "one", "First draft");
    let base = git(&root, &["rev-parse", "HEAD"]).unwrap();
    git(&root, &["branch", "topic/keep"]).unwrap();
    git(&root, &["switch", "-c", "topic/review"]).unwrap();
    change(&root, "notes", "two", "Review notes");
    let full = "refs/heads/topic/review";
    let tip = git(&root, &["rev-parse", full]).unwrap();
    git(&root, &["switch", "main"]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.clone()), Some(tmp.path().join("frame.png")));
    let history = frame(&mut app, &ctx, vec![]);
    let side = egui::containers::panel::PanelState::load(&ctx, "references".into())
        .unwrap()
        .rect;
    let row = label_position(&history, side, "review");
    pointer_click(&mut app, &ctx, row, egui::PointerButton::Secondary);
    click_label(&mut app, &ctx, "Delete topic/review");
    let modal = frame(&mut app, &ctx, vec![]);
    let toolbar = egui::containers::panel::PanelState::load(&ctx, "toolbar".into())
        .unwrap()
        .rect;
    assert!((toolbar.height() - 48.).abs() <= 1.);
    let dialog = ctx.memory(|m| m.area_rect("main-dialog").unwrap());
    assert!(dialog.center().distance(ctx.screen_rect().center()) <= 1.);
    assert!(!dialog.intersects(toolbar));
    toolbar_icon(&modal, toolbar, "push");
    for text in [
        "This is a destructive operation, are you sure you want to delete \"topic/review\"?",
        "Delete",
        "Cancel",
    ] {
        label_position(&modal, dialog, text);
    }
    if let Some(path) = std::env::var_os("GITGUI_DELETE_BRANCH_SCREENSHOT") {
        let path = PathBuf::from(path);
        let ctx = egui::Context::default();
        let mut preview = Workspace::new(&ctx, Some(root.clone()), Some(path.clone()));
        preview.form(Action::DeleteBranch, Some(full));
        screenshot::render_workspace(&path, &ctx, &mut preview, Default::default()).unwrap();
    }
    press(&mut app, &ctx, egui::Key::Enter);
    assert!(app.dialog.is_none() && !app.busy());
    assert_eq!(git(&root, &["rev-parse", full]).unwrap(), tip);

    app.form(Action::DeleteBranch, Some(full));
    frame(&mut app, &ctx, vec![]);
    git(&root, &["update-ref", full, &base, &tip]).unwrap();
    click_label(&mut app, &ctx, "Delete");
    wait_for_job(&mut app);
    assert!(app.logs.last().unwrap().error_summary.is_some());
    assert_eq!(git(&root, &["rev-parse", full]).unwrap(), base);

    git(&root, &["update-ref", full, &tip, &base]).unwrap();
    app.refresh(false);
    let mut picker = crate::dialogs::Picker::default();
    picker.query = "delete local".into();
    app.dialog = Some(workspace::Dialog::Palette(picker));
    frame(&mut app, &ctx, vec![]);
    click_label(&mut app, &ctx, "Delete local branch");
    assert!(matches!(
        app.dialog,
        Some(workspace::Dialog::ChooseBranchToDelete)
    ));
    let choices = frame(&mut app, &ctx, vec![]);
    let picker = ctx.memory(|m| m.area_rect("main-dialog").unwrap());
    let row = label_position(&choices, picker, "topic/review");
    click(&mut app, &ctx, row.x, row.y);
    click_label(&mut app, &ctx, "Delete");
    wait_for_job(&mut app);
    assert!(git(&root, &["show-ref", "--verify", full]).is_err());
    assert_eq!(
        git(&root, &["rev-parse", "refs/heads/topic/keep"]).unwrap(),
        base
    );
    assert_eq!(git(&root, &["branch", "--show-current"]).unwrap(), "main");
    app.form(Action::DeleteBranch, Some("refs/heads/topic/keep"));
    frame(&mut app, &ctx, vec![]);
    let modal = frame(&mut app, &ctx, vec![]);
    assert!(find_label(
        &modal,
        egui::Rect::EVERYTHING,
        "This branch has unmerged commits."
    )
    .is_none());
    press(&mut app, &ctx, egui::Key::Escape);
    assert!(
        app.dialog.is_none()
            && git(&root, &["show-ref", "--verify", "refs/heads/topic/keep"]).is_ok()
    );
}

#[test]
fn checkout_remote_handles_existing_tracking_and_divergent_branches() {
    let tmp = temp();
    let p = tmp.path();
    init(p);
    change(p, "f", "one", "Base");
    let base = git(p, &["rev-parse", "HEAD"]).unwrap();
    git(p, &["remote", "add", "teamwork", "../offline"]).unwrap();
    git(p, &["remote", "add", "team/fork", "../other"]).unwrap();
    let full = "refs/remotes/team/fork/topic/work";
    git(p, &["update-ref", full, &base]).unwrap();
    git(p, &["branch", "--track", "topic/work", full]).unwrap();
    change(p, "f", "two", "Remote tip");
    let tip = git(p, &["rev-parse", "HEAD"]).unwrap();
    git(p, &["update-ref", full, &tip]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(p.into()), Some(p.join("frame.png")));
    assert_eq!(
        app.repo.remote_branch("team/fork/topic/work"),
        Some(("team/fork", "topic/work"))
    );
    app.form(Action::Checkout, Some(full));
    wait_for_job(&mut app);
    assert_eq!(app.repo.branch, "topic/work");
    assert_eq!(app.repo.head, tip);
    app.undo_redo(false);
    wait_for_job(&mut app);
    assert_eq!(git(p, &["rev-parse", "topic/work"]).unwrap(), base);
    app.undo_redo(true);
    wait_for_job(&mut app);
    assert_eq!(git(p, &["show", ":f"]).unwrap(), "two");
    assert_eq!(git(p, &["status", "--porcelain"]).unwrap(), "");

    git(p, &["switch", "main"]).unwrap();
    app.refresh(false);
    app.form(Action::Checkout, Some(full));
    wait_for_job(&mut app);
    assert!(app.dialog.is_none() && app.repo.branch == "topic/work" && app.error.is_none());

    change(p, "f", "local revision", "Local tip");
    let diverged = git(p, &["rev-parse", "HEAD"]).unwrap();
    app.refresh(false);
    app.form(Action::Checkout, Some(full));
    frame(&mut app, &ctx, vec![]);
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Text("review/topic".into())],
    );
    click_label(&mut app, &ctx, "Create Branch Here");
    wait_for_job(&mut app);
    assert_eq!(app.repo.branch, "review/topic");
    assert_eq!(git(p, &["rev-parse", "topic/work"]).unwrap(), diverged);
    assert_eq!(
        git(p, &["config", "branch.review/topic.remote"]).unwrap(),
        "team/fork"
    );

    app.form(Action::Checkout, Some(full));
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    click_label(&mut app, &ctx, "Reset Local to Here");
    wait_for_job(&mut app);
    assert_eq!(app.repo.branch, "topic/work");
    assert_eq!(app.repo.head, tip);
}

#[test]
fn branch_menu_targets_the_named_ref_and_keeps_the_checkout() {
    let tmp = temp();
    let p = tmp.path().join("repo");
    let remote = tmp.path().join("remote.git");
    fs::create_dir(&p).unwrap();
    init(&p);
    change(&p, "base", "base", "Shared history");
    let base = git(&p, &["rev-parse", "HEAD"]).unwrap();
    git(&p, &["switch", "-c", "topic/menu"]).unwrap();
    change(&p, "topic", "one", "Topic changes");
    let tip = git(&p, &["rev-parse", "HEAD"]).unwrap();
    git(&p, &["switch", "main"]).unwrap();
    change(&p, "readme", "two", "Current changes");
    git(&p, &["init", "--bare", remote.to_str().unwrap()]).unwrap();
    git(&p, &["remote", "add", "origin", remote.to_str().unwrap()]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(p.clone()), Some(tmp.path().join("frame.png")));
    let first = frame(&mut app, &ctx, vec![]);
    let side = egui::containers::panel::PanelState::load(&ctx, "references".into())
        .unwrap()
        .rect;
    let topic = label_position(&first, side, "menu");
    let open = |app: &mut Workspace| {
        pointer_click(app, &ctx, topic, egui::PointerButton::Secondary);
        assert!(app.ref_menu.is_some());
    };
    open(&mut app);
    let output = frame(&mut app, &ctx, vec![]);
    let labels = [
        "Merge topic/menu into main",
        "Rebase main onto topic/menu",
        "Interactive Rebase main onto topic/menu",
        "Checkout topic/menu",
        "Create worktree from topic/menu",
        "Reset main to this commit",
        "Rename topic/menu",
        "Delete topic/menu",
    ];
    let positions = labels.map(|label| label_position(&output, egui::Rect::EVERYTHING, label));
    for removed in ["Cherry pick commit", "Revert commit", "Copy commit sha"] {
        assert!(
            find_label(&output, egui::Rect::EVERYTHING, removed).is_none(),
            "{removed}"
        );
    }
    if let Some(path) = std::env::var_os("GITGUI_BRANCH_MENU_SCREENSHOT") {
        let path = std::path::PathBuf::from(path);
        let ctx = egui::Context::default();
        let mut preview = Workspace::new(&ctx, Some(p.clone()), Some(path.clone()));
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(2.);
        screenshot::render_with_events(&path, &ctx, &mut preview, input, |n| match n {
            8 => vec![egui::Event::PointerMoved(topic)],
            9 | 10 => vec![egui::Event::PointerButton {
                pos: topic,
                button: egui::PointerButton::Secondary,
                pressed: n == 9,
                modifiers: Default::default(),
            }],
            _ => vec![],
        })
        .unwrap();
    }
    assert!(positions.windows(2).all(|pair| pair[0].y < pair[1].y));
    assert!((positions[1].y - positions[0].y - 24.).abs() <= 1.);
    click_label(&mut app, &ctx, "Set Upstream");
    let upstream = frame(&mut app, &ctx, vec![]);
    let dialog = ctx.memory(|m| m.area_rect("main-dialog").unwrap());
    for label in [
        "What remote/branch should \"topic/menu\" push to and pull from?",
        "origin",
        "topic/menu",
        "Submit",
        "Cancel",
    ] {
        label_position(&upstream, dialog, label);
    }
    if let Some(path) = std::env::var_os("GITGUI_UPSTREAM_SCREENSHOT") {
        let path = PathBuf::from(path);
        let ctx = egui::Context::default();
        let mut preview = Workspace::new(&ctx, Some(p.clone()), Some(path.clone()));
        preview.ask_upstream("topic/menu".into(), None);
        screenshot::render_workspace(&path, &ctx, &mut preview, Default::default()).unwrap();
    }
    let remote_picker = label_position(&upstream, dialog, "origin");
    click(&mut app, &ctx, remote_picker.x, remote_picker.y);
    assert!(ctx.memory(|m| m.any_popup_open()));
    press(&mut app, &ctx, egui::Key::Escape);
    assert!(!ctx.memory(|m| m.any_popup_open()));
    assert!(matches!(app.dialog, Some(workspace::Dialog::Prompt(_))));
    let toolbar = egui::containers::panel::PanelState::load(&ctx, "toolbar".into())
        .unwrap()
        .rect;
    let branch = toolbar_icon(&upstream, toolbar, "branch");
    click(&mut app, &ctx, branch.x, branch.y);
    assert!(matches!(app.dialog, Some(workspace::Dialog::Prompt(_))));
    click_label(&mut app, &ctx, "Cancel");

    open(&mut app);
    let push_pos = label_position(
        &frame(&mut app, &ctx, vec![]),
        egui::Rect::from_min_max(egui::pos2(0., 82.), egui::pos2(1251., 800.)),
        "Push",
    );
    click(&mut app, &ctx, push_pos.x, push_pos.y);
    click_label(&mut app, &ctx, "Submit");
    wait_for_job(&mut app);
    assert_eq!(
        git(&remote, &["rev-parse", "refs/heads/topic/menu"]).unwrap(),
        tip
    );
    git(&p, &["branch", "-f", "topic/menu", &base]).unwrap();
    app.refresh(false);
    open(&mut app);
    click_label(&mut app, &ctx, "Pull (fast-forward if possible)");
    assert!(app.dialog.is_none());
    wait_for_job(&mut app);
    assert_eq!(
        git(&p, &["rev-parse", "refs/heads/topic/menu"]).unwrap(),
        tip
    );
    assert_eq!(git(&p, &["branch", "--show-current"]).unwrap(), "main");
    app.refresh(false);
    open(&mut app);
    click_label(&mut app, &ctx, "Interactive Rebase main onto topic/menu");
    assert!(
        matches!(app.dialog.take(), Some(workspace::Dialog::Plan(p, _)) if p.base.as_ref() == Some(&tip) && p.rows.len() == 1)
    );

    click(&mut app, &ctx, side.right() - 15., topic.y);
    assert!(app.ref_menu.is_some(), "the ellipsis opens the same menu");
    let menu = frame(&mut app, &ctx, vec![]);
    assert!(!menu.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Text(t) if ["Hide", "Pin to Left", "Solo"].contains(&t.galley.text()))));
    let item = label_position(&menu, egui::Rect::EVERYTHING, "Set Upstream");
    assert!(menu
        .shapes
        .iter()
        .any(|s| matches!(&s.shape, egui::Shape::Vec(parts)
        if parts.iter().any(|s| matches!(s, egui::Shape::Rect(r) if r.rect.contains(item)
        && r.corner_radius.nw == 12 && r.fill == paint::PANEL && r.brush.is_none())))));
    press(&mut app, &ctx, egui::Key::Escape);
    let row = app.repo.commits.iter().position(|c| c.id == tip).unwrap();
    click(&mut app, &ctx, side.left() + 8., topic.y);
    assert!(app.repo.labels[&tip]
        .iter()
        .all(|i| app.repo.refs[*i].kind == crate::git::RefType::Remote));
    assert!(
        !app.repo.graph[row].hidden,
        "the remote branch still reaches this commit"
    );
    git(&p, &["update-ref", "-d", "refs/remotes/origin/topic/menu"]).unwrap();
    app.refresh(false);
    assert!(app.repo.graph[row].hidden);
    assert!(app.repo.labels.contains_key(&app.repo.head));
    click(&mut app, &ctx, side.left() + 8., topic.y);
    assert!(app.repo.labels.contains_key(&tip));
    open(&mut app);
    let reset = label_position(
        &frame(&mut app, &ctx, vec![]),
        egui::Rect::EVERYTHING,
        "Reset main to this commit",
    );
    frame(&mut app, &ctx, vec![egui::Event::PointerMoved(reset)]);
    let main_tip = app.repo.head.clone();
    click_label(&mut app, &ctx, Action::Reset.spec().modes[2]);
    assert!(app.dialog.is_none());
    wait_for_job(&mut app);
    assert_eq!(app.repo.head, tip);
    git(&p, &["reset", "--hard", &main_tip]).unwrap();
    app.refresh(false);
    open(&mut app);
    click_label(&mut app, &ctx, "Merge topic/menu into main");
    assert!(app.ref_menu.is_none() && app.dialog.is_none());
    wait_for_job(&mut app);
    assert!(app.dialog.is_none() && app.error.is_none());
    assert_eq!(
        git(&p, &["log", "-1", "--format=%s"]).unwrap(),
        "Merge branch 'topic/menu'"
    );
    assert_eq!(
        app.repo.commit(&app.repo.head).unwrap().parents,
        [main_tip, tip]
    );
    assert_eq!(git(&p, &["branch", "--show-current"]).unwrap(), "main");

    app.form(Action::Merge, None);
    assert!(matches!(app.dialog, Some(workspace::Dialog::Form(_))));
}

#[test]
fn direct_remote_merges_show_both_parents_in_the_graph() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "notes", "one", "Base");
    let base = git(root, &["rev-parse", "HEAD"]).unwrap();
    git(root, &["remote", "add", "origin", "."]).unwrap();
    change(root, "notes", "two", "Incoming work");
    let tip = git(root, &["rev-parse", "HEAD"]).unwrap();
    git(root, &["update-ref", "refs/remotes/origin/work", &tip]).unwrap();
    let title = "Merge remote-tracking branch 'origin/work'";
    for source in [
        "sidebar",
        "graph badge",
        "graph row",
        "commit menu",
        "merge dialog",
        "tracking icon",
        "tracking menu",
    ] {
        git(root, &["reset", "--hard", &base]).unwrap();
        if source == "sidebar" {
            git(root, &["switch", "--detach", &base]).unwrap();
        }
        let paired = matches!(source, "tracking icon" | "tracking menu");
        if paired {
            git(root, &["branch", "--track", "tracked", "origin/work"]).unwrap();
        }
        let ctx = egui::Context::default();
        let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
        let view = frame(&mut app, &ctx, vec![]);
        let sidebar = egui::containers::panel::PanelState::load(&ctx, "references".into())
            .unwrap()
            .rect;
        let graph = egui::Rect::from_min_max(sidebar.right_top(), ctx.screen_rect().right_bottom());
        let main = label_position(&view, sidebar, "main");
        match source {
            "sidebar" => drag(&mut app, &ctx, label_position(&view, sidebar, "work"), main),
            "graph badge" => drag(
                &mut app,
                &ctx,
                label_position(&view, graph, "origin/work"),
                main,
            ),
            "graph row" => drag(
                &mut app,
                &ctx,
                label_position(&view, graph, "Incoming work"),
                main,
            ),
            "tracking icon" | "tracking menu" => {
                let label = label_rect(&view, graph, "tracked").unwrap();
                let icon = label.right_center() + egui::vec2(33., 0.);
                if source == "tracking menu" {
                    pointer_click(&mut app, &ctx, icon, egui::PointerButton::Secondary);
                } else {
                    drag(&mut app, &ctx, icon, main);
                }
            }
            "merge dialog" => {
                app.select(&tip);
                app.form(Action::Merge, None);
            }
            _ => pointer_click(
                &mut app,
                &ctx,
                label_position(&view, graph, "Incoming work"),
                egui::PointerButton::Secondary,
            ),
        }
        let label = if source == "merge dialog" {
            "Merge"
        } else {
            "Merge origin/work into main"
        };
        click_label(&mut app, &ctx, label);
        wait_for_job(&mut app);
        assert!(app.error.is_none(), "{source}: {:?}", app.error);
        let head = git(root, &["rev-parse", "main"]).unwrap();
        assert_eq!(app.repo.branch, "main");
        assert_eq!(app.repo.head, head);
        let row = app
            .visible_commits("")
            .find(|&i| app.repo.commits[i].id == head)
            .unwrap();
        assert_eq!(
            app.repo.commits[row].parents,
            [base.clone(), tip.clone()],
            "{source}"
        );
        assert_eq!(app.repo.graph[row].outgoing.len(), 2);
        label_position(&frame(&mut app, &ctx, vec![]), graph, title);
        if paired {
            git(root, &["branch", "-d", "tracked"]).unwrap();
        }
    }
    git(root, &["reset", "--hard", &base]).unwrap();
    action(root, Action::Merge, &["origin/work"]).unwrap();
    assert_eq!(git(root, &["rev-parse", "HEAD^2"]).unwrap(), tip);
}

#[test]
fn local_merge_preserves_the_branch_name_and_explicit_fast_forward() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "notes", "one", "Base");
    let base = git(root, &["rev-parse", "HEAD"]).unwrap();
    git(root, &["switch", "-c", "topic"]).unwrap();
    change(root, "notes", "two", "Incoming work");
    let tip = git(root, &["rev-parse", "HEAD"]).unwrap();
    git(root, &["switch", "main"]).unwrap();
    // Both names point at the drop target. The graph displays main first.
    git(root, &["branch", "backup"]).unwrap();
    git(root, &["config", "merge.ff", "only"]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    let view = frame(&mut app, &ctx, vec![]);
    let side = egui::containers::panel::PanelState::load(&ctx, "references".into())
        .unwrap()
        .rect;
    let graph = egui::Rect::from_min_max(side.right_top(), ctx.screen_rect().right_bottom());
    drag(
        &mut app,
        &ctx,
        label_position(&view, graph, "topic"),
        label_position(&view, graph, "main"),
    );
    click_label(&mut app, &ctx, "Merge topic into main");
    wait_for_job(&mut app);
    let head = &app.repo.head;
    let merged = app.repo.commit(head).unwrap();
    assert_eq!(app.repo.branch, "main");
    assert_eq!(git(root, &["rev-parse", "backup"]).unwrap(), base);
    assert_eq!(merged.subject, "Merge branch 'topic'");
    assert_eq!(merged.parents, [base.clone(), tip.clone()]);
    action(root, Action::Merge, &["topic"]).unwrap();
    assert_eq!(git(root, &["rev-parse", "HEAD"]).unwrap(), *head);
    git(root, &["reset", "--hard", &base]).unwrap();
    action(root, Action::Merge, &["topic"]).unwrap();
    assert_eq!(git(root, &["rev-parse", "HEAD^2"]).unwrap(), tip);
    git(root, &["reset", "--hard", &base]).unwrap();
    let mut fast_forward = form(Action::Merge, &["refs/heads/topic"]);
    fast_forward.mode = 2;
    fast_forward.run(root).unwrap();
    assert_eq!(git(root, &["rev-parse", "HEAD"]).unwrap(), tip);
}

#[test]
fn dropped_branch_merges_into_the_named_target_on_click() {
    let tmp = temp();
    let p = tmp.path();
    init(p);
    change(p, "notes", "one", "First");
    git(p, &["branch", "release"]).unwrap();
    let release = git(p, &["rev-parse", "release"]).unwrap();
    change(p, "notes", "two", "Second");
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(p.into()), Some(p.join("frame.png")));
    let source = app.repo.head.clone();
    app.dropped_ref("refs/heads/main", "refs/heads/release");
    frame(&mut app, &ctx, vec![]);
    assert!(!app.busy());
    assert_ne!(git(p, &["rev-parse", "release"]).unwrap(), source);

    click_label(&mut app, &ctx, "Merge main into release");
    wait_for_job(&mut app);
    assert!(app.dialog.is_none() && app.error.is_none());
    assert_eq!(app.repo.branch, "release");
    let merge = app.repo.commit(&app.repo.head).unwrap();
    assert_eq!(merge.parents, [release, source]);
    assert_eq!(merge.subject, "Merge branch 'main' into release");

    change(p, "release", "release", "Release work");
    git(p, &["switch", "main"]).unwrap();
    change(p, "main", "main", "Main work");
    app.refresh(false);
    app.dropped_ref("refs/heads/main", "refs/heads/release");
    frame(&mut app, &ctx, vec![]);
    click_label(&mut app, &ctx, "Merge main into release");
    wait_for_job(&mut app);
    assert_eq!(
        git(p, &["log", "-1", "--format=%s"]).unwrap(),
        "Merge branch 'main' into release"
    );
}

#[test]
fn ref_menu_fits_a_short_window_and_uses_head_when_detached() {
    let tmp = temp();
    let p = tmp.path();
    init(p);
    change(p, "base", "base", "Base");
    let name = "feature/длинное-имя-ветки-с-навигацией";
    git(p, &["branch", name]).unwrap();
    change(p, "work", "current", "Current");
    git(p, &["switch", "--detach", "HEAD"]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(p.into()), Some(p.join("frame.png")));
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(740., 470.));
    let draw = |app: &mut Workspace, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ctx| app.tick(ctx),
        )
    };
    let output = draw(&mut app, vec![]);
    let graph = egui::containers::panel::PanelState::load(&ctx, "references".into())
        .unwrap()
        .rect
        .right();
    let badge = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == name && t.pos.x > graph => {
                Some(t.pos + egui::vec2(3., 8.))
            }
            _ => None,
        })
        .expect("visible graph badge");
    draw(&mut app, vec![egui::Event::PointerMoved(badge)]);
    for pressed in [true, false] {
        draw(
            &mut app,
            vec![egui::Event::PointerButton {
                pos: badge,
                pressed,
                button: egui::PointerButton::Secondary,
                modifiers: Default::default(),
            }],
        );
    }
    draw(&mut app, vec![]);
    let output = draw(&mut app, vec![]);
    assert!(app
        .ref_menu
        .as_ref()
        .is_some_and(|m| m.reference == format!("refs/heads/{name}")));
    let rebase = label_position(&output, screen, &format!("Rebase HEAD onto {name}"));
    draw(
        &mut app,
        vec![
            egui::Event::PointerMoved(rebase),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., -900.),
                modifiers: Default::default(),
            },
        ],
    );
    for _ in 0..35 {
        draw(&mut app, vec![]);
    }
    label_position(&draw(&mut app, vec![]), screen, "Create annotated tag here");
    press(&mut app, &ctx, egui::Key::Escape);
    assert!(app.ref_menu.is_none());
}

#[test]
fn panel_shortcuts_restore_the_saved_widths_without_header_buttons() {
    let tmp = temp();
    init(tmp.path());
    change(tmp.path(), "file", "contents", "First revision");
    let ctx = egui::Context::default();
    let mut app = Workspace::new(
        &ctx,
        Some(tmp.path().into()),
        Some(tmp.path().join("frame.png")),
    );
    app.prefs.left_width = Some(210.);
    app.prefs.right_width = Some(285.);
    frame(&mut app, &ctx, vec![]);
    let panel = |id| {
        egui::containers::panel::PanelState::load(&ctx, id)
            .unwrap()
            .rect
    };
    let ids = ["references", "inspector"].map(egui::Id::new);
    assert_eq!((panel(ids[0]).width(), panel(ids[1]).width()), (210., 285.));
    for id in ids {
        assert!(ctx.read_response(id.with("toggle")).is_none());
    }
    for key in [egui::Key::J, egui::Key::K] {
        press_with_modifiers(&mut app, &ctx, key, egui::Modifiers::COMMAND);
    }
    assert!(!app.prefs.left && !app.prefs.right);
    for id in ids {
        assert!(egui::containers::panel::PanelState::load(&ctx, id.with("collapsed")).is_none());
    }
    assert_eq!(
        (app.prefs.left_width, app.prefs.right_width),
        (Some(210.), Some(285.))
    );

    app.select("");
    for key in [egui::Key::K, egui::Key::J] {
        press_with_modifiers(&mut app, &ctx, key, egui::Modifiers::COMMAND);
    }
    assert!(app.prefs.left && app.prefs.right);
    assert_eq!((panel(ids[0]).width(), panel(ids[1]).width()), (210., 285.));
}

#[test]
fn git_user_button_edits_repository_and_global_authors() {
    // Isolate global Git writes from both the user's config and the other tests.
    let tmp = temp();
    let fixture_var = "GITGUI_TEST_AUTHOR_CONFIG";
    let Some(fixture) = std::env::var_os(fixture_var) else {
        let config = tmp.path().join("global.gitconfig");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::git_user_button_edits_repository_and_global_authors",
                "--nocapture",
            ])
            .env(fixture_var, &config)
            .env("GITGUI_DATA_DIR", tmp.path().join("settings"))
            .env("GIT_CONFIG_GLOBAL", &config)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    };
    assert_eq!(Some(fixture), std::env::var_os("GIT_CONFIG_GLOBAL"));
    let repo = tmp.path().join("local");
    let other = tmp.path().join("inherited");
    fs::create_dir(&repo).unwrap();
    fs::create_dir(&other).unwrap();
    init(&repo);
    git(&other, &["init", "-b", "main"]).unwrap();
    git(&repo, &["config", "--global", "user.name", "Global Author"]).unwrap();
    git(
        &repo,
        &["config", "--global", "user.email", "global@example.invalid"],
    )
    .unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, None, None);
    assert!(app.error.is_none() && app.repo.root.as_os_str().is_empty());
    assert!(app.prefs.active.is_none() && app.prefs.tabs.is_empty() && app.prefs.recent.is_empty());
    assert_eq!(app.repo.identity.name, "Global Author");
    assert!(!PathBuf::from(std::env::var_os("GITGUI_DATA_DIR").unwrap())
        .join("examples")
        .exists());
    app.open(&repo, workspace::OpenIn::NewTab);
    let edit_field = |app: &mut Workspace, old: &str, new: &str| {
        let output = frame(app, &ctx, vec![]);
        let dialog = ctx.memory(|m| m.area_rect("main-dialog").unwrap());
        let pos = label_position(&output, dialog, old);
        click(app, &ctx, pos.x, pos.y);
        press_with_modifiers(app, &ctx, egui::Key::A, egui::Modifiers::COMMAND);
        frame(app, &ctx, vec![egui::Event::Text(new.into())]);
    };
    let edit_signature = |app: &mut Workspace, label, name, email| {
        click_label(app, &ctx, label);
        assert!(app.dialog.is_none());
        let output = frame(app, &ctx, vec![]);
        let title = label_position(&output, egui::Rect::EVERYTHING, "Commit signature");
        let card = egui::Rect::from_min_max(
            egui::pos2(title.x - 160., title.y),
            egui::pos2(1251., title.y + 85.),
        );
        let author = label_position(&output, card, name);
        let address = label_position(&output, card, email);
        assert!(address.y > author.y);
        click_label(app, &ctx, "Edit Git configuration");
    };
    edit_signature(&mut app, "Test", "Test", "test@example.invalid");
    assert!(matches!(&app.dialog, Some(workspace::Dialog::Form(f))
        if f.action == Action::Identity && !f.flag && f.values[1] == "test@example.invalid"));
    click_label(&mut app, &ctx, "Global defaults");
    assert!(matches!(&app.dialog, Some(workspace::Dialog::Form(f))
        if f.flag && f.values[0] == "Global Author"));
    click_label(&mut app, &ctx, "This repository");
    edit_field(&mut app, "Test", "Cancel this change");
    click_label(&mut app, &ctx, "Cancel");
    assert_eq!(git(&repo, &["config", "user.name"]).unwrap(), "Test");
    edit_signature(&mut app, "Test", "Test", "test@example.invalid");
    edit_field(&mut app, "Test", "Анна Белова");
    edit_field(&mut app, "test@example.invalid", "anna@example.invalid");
    let config = repo.join(".git/config");
    let original = fs::read(&config).unwrap();
    let lock = repo.join(".git/config.lock");
    fs::write(&lock, "in use").unwrap();
    click_label(&mut app, &ctx, "Save");
    assert!(app.error.is_some());
    assert_eq!(fs::read(&config).unwrap(), original);
    assert_eq!(fs::read_to_string(&lock).unwrap(), "in use");
    fs::remove_file(lock).unwrap();
    click_label(&mut app, &ctx, "Dismiss");
    click_label(&mut app, &ctx, "Save");
    assert_eq!(
        git(&repo, &["config", "--local", "user.email"]).unwrap(),
        "anna@example.invalid"
    );
    assert_eq!(
        git(&repo, &["config", "--local", "user.name"]).unwrap(),
        "Анна Белова"
    );
    edit_signature(
        &mut app,
        "Анна Белова",
        "Анна Белова",
        "anna@example.invalid",
    );
    click_label(&mut app, &ctx, "Global defaults");
    edit_field(&mut app, "Global Author", "Global Edit");
    click_label(&mut app, &ctx, "Save");
    assert_eq!(app.repo.identity.name, "Анна Белова");
    app.open(&other, workspace::OpenIn::NewTab);
    edit_signature(
        &mut app,
        "Global Edit",
        "Global Edit",
        "global@example.invalid",
    );
    edit_field(&mut app, "Global Edit", "Repository override");
    click_label(&mut app, &ctx, "Save");
    assert_eq!(app.repo.identity.name, "Repository override");
    assert!(git(&other, &["config", "--local", "--get", "user.email"]).is_err());
    app.close_tab(&other);
    app.close_tab(&repo);
    edit_signature(
        &mut app,
        "Global Edit",
        "Global Edit",
        "global@example.invalid",
    );
    assert!(matches!(&app.dialog, Some(workspace::Dialog::Form(f)) if f.flag));
    click_label(&mut app, &ctx, "Cancel");
    git(&repo, &["config", "--global", "--unset", "user.name"]).unwrap();
    app.refresh(false);
    edit_signature(
        &mut app,
        "Set Git user",
        "Name not set",
        "global@example.invalid",
    );
    assert!(matches!(&app.dialog, Some(workspace::Dialog::Form(f))
        if f.flag && f.values[0].is_empty() && f.values[1] == "global@example.invalid"));
    edit_field(
        &mut app,
        "global@example.invalid",
        "new-global@example.invalid",
    );
    click_label(&mut app, &ctx, "Save");
    assert_eq!(
        git(&repo, &["config", "--global", "user.email"]).unwrap(),
        "new-global@example.invalid"
    );
    assert_eq!(app.repo.identity.email, "new-global@example.invalid");

    let setting = "commit.gpgSign";
    assert!(git(&other, &["config", "--global", "--get", setting]).is_err());
    assert!(git(&other, &["config", "--local", "--get", setting]).is_err());
    assert!(!app.repo.identity.signing.effective);
    app.form(Action::Identity, None);
    click_label(&mut app, &ctx, "Sign commits by default");
    click_label(&mut app, &ctx, "Save");
    assert_eq!(
        git(&other, &["config", "--global", setting]).unwrap(),
        "true"
    );
    app.open(&other, workspace::OpenIn::NewTab);
    assert!(app.repo.identity.signing.effective);
    app.form(Action::Identity, None);
    click_label(&mut app, &ctx, "Sign commits by default");
    click_label(&mut app, &ctx, "Save");
    assert_eq!(
        git(&other, &["config", "--local", setting]).unwrap(),
        "false"
    );
    assert!(!app.repo.identity.signing.effective);
    app.form(Action::Identity, None);
    click_label(&mut app, &ctx, "Use global signing default");
    click_label(&mut app, &ctx, "Save");
    assert!(git(&other, &["config", "--local", "--get", setting]).is_err());
    assert!(app.repo.identity.signing.effective);
    app.form(Action::Identity, None);
    click_label(&mut app, &ctx, "Global defaults");
    click_label(&mut app, &ctx, "Sign commits by default");
    click_label(&mut app, &ctx, "Save");
    assert!(!app.repo.identity.signing.effective);
    assert_eq!(
        git(&other, &["config", "--global", setting]).unwrap(),
        "false"
    );
}

fn tab_drop_slot(output: &egui::FullOutput, strip: egui::Rect) -> Option<egui::Rect> {
    output.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Rect(r) if r.stroke.color == paint::ACCENT && strip.intersects(r.rect) => {
            Some(r.rect)
        }
        _ => None,
    })
}

#[test]
fn overflowing_tabs_scroll_without_moving_or_covering_the_profile() {
    let tmp = temp();
    let first = tmp.path().join("first-repository");
    let last = tmp.path().join("last-repository");
    let author = "Repository Author With A Long Name";
    for repo in [&first, &last] {
        fs::create_dir(repo).unwrap();
        init(repo);
        git(repo, &["config", "user.name", author]).unwrap();
    }
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(first), Some(tmp.path().join("frame.png")));
    app.prefs
        .tabs
        .extend((1..15).map(|i| tmp.path().join(format!("repository-{i}"))));
    app.prefs.tabs.push(last.clone());
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(740., 470.));
    let draw = |app: &mut Workspace, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ctx| app.tick(ctx),
        )
    };
    let top = egui::Rect::from_min_max(screen.min, egui::pos2(screen.right(), 34.));
    let initial = draw(&mut app, vec![]);
    let profile = label_rect(&initial, top, author).unwrap();
    assert!(screen.right() - profile.right() < 22.);
    let tabs = egui::Rect::from_min_max(top.min, egui::pos2(profile.left() - 27., top.bottom()));
    let start = label_position(&initial, tabs, "first-repository");
    assert!(find_label(&initial, tabs, "last-repository").is_none());
    for (delta, visible) in [
        (egui::vec2(0., -5000.), "last-repository"),
        (egui::vec2(5000., 0.), "first-repository"),
    ] {
        draw(
            &mut app,
            vec![
                egui::Event::PointerMoved(start),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta,
                    modifiers: Default::default(),
                },
            ],
        );
        for _ in 0..40 {
            draw(&mut app, vec![]);
        }
        let output = draw(&mut app, vec![]);
        label_position(&output, tabs, visible);
        assert_eq!(label_rect(&output, top, author), Some(profile));
        for shape in &output.shapes {
            if matches!(&shape.shape, egui::Shape::Text(t) if t.galley.text().contains("repository"))
            {
                assert!(shape.clip_rect.right() <= tabs.right());
            }
        }
    }
    let press = |pos, pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    let plus = initial
        .shapes
        .iter()
        .filter_map(|s| lucide_shape(&s.shape, "plus"))
        .map(glyph_center)
        .find(|at| top.contains(*at))
        .unwrap();
    let edge = egui::pos2(plus.x - 15., start.y);
    let visible_tabs = egui::Rect::from_min_max(tabs.min, egui::pos2(edge.x, tabs.bottom()));
    draw(
        &mut app,
        vec![egui::Event::PointerMoved(start), press(start, true)],
    );
    draw(&mut app, vec![egui::Event::PointerMoved(edge)]);
    for _ in 0..240 {
        if find_label(&draw(&mut app, vec![]), visible_tabs, "last-repository").is_some() {
            break;
        }
    }
    let preview = draw(&mut app, vec![]);
    let end = label_position(&preview, visible_tabs, "last-repository");
    let slot = tab_drop_slot(&preview, top).unwrap();
    assert!(end.x < slot.left() && slot.contains(edge));
    draw(&mut app, vec![press(edge, false)]);
    assert_eq!(app.prefs.tabs.last(), Some(&app.repo.root));
    app.open(&last, workspace::OpenIn::CurrentTab);
    for _ in 0..40 {
        draw(&mut app, vec![]);
    }
    label_position(&draw(&mut app, vec![]), tabs, "last-repository");
    let pos = profile.center();
    draw(&mut app, vec![egui::Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        draw(
            &mut app,
            vec![egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            }],
        );
    }
    let title = label_position(&draw(&mut app, vec![]), screen, "Commit signature");
    assert!(title.y > top.bottom());
}

#[test]
fn dragging_repository_tabs_preserves_the_active_repository_and_saves_the_order() {
    let tmp = temp();
    let names = ["release-notes", "two", "three"];
    let [one, two, three] = names.map(|name| tmp.path().join(name));
    for repo in [&one, &two, &three] {
        fs::create_dir(repo).unwrap();
        init(repo);
    }
    let preview = tmp.path().join("preview");
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(one.clone()), Some(preview.join("frame.png")));
    app.open(&two, workspace::OpenIn::NewTab);
    app.open(&three, workspace::OpenIn::NewTab);
    let recent = app.prefs.recent.clone();
    app.draft.title = "Work in progress".into();
    app.shot = None; // Save to the isolated preview store.
    let positions = |app: &mut Workspace| {
        let out = frame(app, &ctx, vec![]);
        let strip = egui::containers::panel::PanelState::load(&ctx, "tabs".into())
            .unwrap()
            .rect;
        names.map(|name| label_position(&out, strip, name))
    };
    let [first, middle, last] = positions(&mut app);
    let strip = egui::containers::panel::PanelState::load(&ctx, "tabs".into())
        .unwrap()
        .rect;
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    let begin = |app: &mut Workspace, from, to| {
        frame(
            app,
            &ctx,
            vec![egui::Event::PointerMoved(from), button(from, true)],
        );
        frame(app, &ctx, vec![egui::Event::PointerMoved(to)])
    };
    let held = begin(&mut app, first, last);
    let slot = tab_drop_slot(&held, strip).unwrap();
    let shifted = label_position(&held, strip, names[1]);
    assert!((middle.x - shifted.x - slot.width() - 1.).abs() < 1.);
    let ghost = label_position(&held, strip, names[0]);
    assert!((ghost.x - last.x).abs() < 1.);
    let step = egui::vec2(12., 5.);
    let to = last + step;
    let moved = frame(&mut app, &ctx, vec![egui::Event::PointerMoved(to)]);
    assert!((label_position(&moved, strip, names[0]) - ghost - step).length() < 1.);
    assert_eq!(tab_drop_slot(&moved, strip), Some(slot));
    assert_eq!(app.prefs.tabs, [one.clone(), two.clone(), three.clone()]);
    let dropped = frame(&mut app, &ctx, vec![button(to, false)]);
    assert!(tab_drop_slot(&dropped, strip).is_none());
    assert!(slot.contains(label_position(&dropped, strip, names[0])));
    assert_eq!(label_position(&dropped, strip, names[1]), shifted);
    assert_eq!(app.prefs.tabs, [two.clone(), three.clone(), one.clone()]);
    let [from, to, _] = positions(&mut app);
    let held = begin(&mut app, from, to);
    assert!(tab_drop_slot(&held, strip).unwrap().left() < from.x);
    press(&mut app, &ctx, egui::Key::Escape);
    let cancelled = frame(&mut app, &ctx, vec![button(to, false)]);
    assert!(tab_drop_slot(&cancelled, strip).is_none());
    assert_eq!(label_position(&cancelled, strip, names[0]), from);
    assert_eq!(app.prefs.tabs, [two.clone(), three.clone(), one.clone()]);
    assert_eq!(app.repo.root, three);
    let [_, second, active] = positions(&mut app);
    let output = frame(&mut app, &ctx, vec![egui::Event::PointerGone]);
    let close = output
        .shapes
        .iter()
        .filter_map(|s| lucide_shape(&s.shape, "x"))
        .map(glyph_center)
        .find(|at| at.y < 34. && at.x > active.x)
        .expect("active tab close button");
    drag(&mut app, &ctx, close, second);
    assert_eq!(app.prefs.tabs, [three.clone(), two.clone(), one.clone()]);
    let [_, _, active] = positions(&mut app);
    drag(&mut app, &ctx, active, active + egui::vec2(0., 80.));
    assert_eq!(app.repo.root, three);
    assert_eq!(app.prefs.recent, recent);
    assert_eq!(app.draft.title, "Work in progress");
    let store = fs::read_dir(preview)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let prefs: workspace::Prefs =
        serde_json::from_slice(&fs::read(store.join("session.json")).unwrap()).unwrap();
    let reopened = Workspace::with_prefs(
        &egui::Context::default(),
        None,
        Some(tmp.path().join("reopened.png")),
        prefs,
    );
    assert_eq!(
        reopened.prefs.tabs,
        [three.clone(), two.clone(), one.clone()]
    );
    assert_eq!(reopened.repo.root, three);
    assert_eq!(reopened.draft.title, "Work in progress");
    let [first, second, _] = positions(&mut app);
    click(&mut app, &ctx, first.x, first.y);
    assert_eq!(app.repo.root, one);
    pointer_click(&mut app, &ctx, second, egui::PointerButton::Middle);
    assert_eq!(app.prefs.tabs, [three, one]);
}

#[test]
fn only_the_tab_bar_plus_adds_repository_tabs() {
    let tmp = temp();
    let one = tmp.path().join("one");
    let two = tmp.path().join("two");
    for repo in [&one, &two] {
        fs::create_dir(repo).unwrap();
        init(repo);
    }
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(one.clone()), Some(tmp.path().join("frame.png")));
    let output = frame(&mut app, &ctx, vec![]);
    assert!(!output.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Text(t) if t.galley.text() == crate::APP_NAME)));

    let drop_folder = |app: &mut Workspace, path: &Path| {
        let input = egui::RawInput {
            dropped_files: vec![egui::DroppedFile {
                path: Some(path.into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.tick(ctx));
    };
    let click_plus = |app: &mut Workspace| {
        let window_buttons = if cfg!(target_os = "macos") { 74. } else { 0. };
        // Both short repository names use the minimum 98-point tab width.
        let x = window_buttons + 98. * app.prefs.tabs.len() as f32 + 13.;
        click(app, &ctx, x, 17.);
        assert!(matches!(
            app.dialog,
            Some(workspace::Dialog::Library { .. })
        ));
    };
    let choose_recent = |app: &mut Workspace, name| {
        let output = frame(app, &ctx, vec![]);
        let picker = ctx.memory(|m| m.area_rect("main-dialog").unwrap());
        let pos = label_position(&output, picker, name);
        click(app, &ctx, pos.x, pos.y);
    };
    app.draft.title = "In progress".into();
    drop_folder(&mut app, &two);
    assert_eq!(app.prefs.tabs.as_slice(), std::slice::from_ref(&two));
    click_plus(&mut app);
    let view = frame(&mut app, &ctx, vec![]);
    let picker = ctx.memory(|m| m.area_rect("main-dialog").unwrap());
    let [open, clone, create] =
        ["Open", "Clone", "Create"].map(|name| label_position(&view, picker, name));
    assert!(open.x < clone.x && clone.x < create.x);
    let [open_fill, clone_fill, create_fill] = [open, clone, create].map(|at| {
        view.shapes
            .iter()
            .rev()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.rect == s.clip_rect && r.rect.contains(at) => {
                    Some(r.fill)
                }
                _ => None,
            })
            .expect("repository button background")
    });
    assert_eq!([clone_fill, create_fill], [open_fill; 2]);
    assert!(find_label(&view, picker, "Find a repository").is_none());
    let first = label_position(&view, picker, "two");
    assert!(!view.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Rect(r) if r.rect.contains(first) && r.stroke.color == paint::FOCUS_BLUE)));
    assert!(find_label(&view, picker, "Open example repository").is_none());
    for (label, action) in [("Clone", Action::Clone), ("Create", Action::Init)] {
        click_label(&mut app, &ctx, label);
        assert!(
            matches!(&app.dialog, Some(workspace::Dialog::Form(form)) if form.action == action)
        );
        press(&mut app, &ctx, egui::Key::Escape);
        click_plus(&mut app);
    }
    press(&mut app, &ctx, egui::Key::ArrowDown);
    press(&mut app, &ctx, egui::Key::Enter);
    assert_eq!(app.prefs.tabs, [two.clone(), one.clone()]);
    assert_eq!(app.repo.root, one);
    assert_eq!(app.draft.title, "In progress");

    click_plus(&mut app);
    choose_recent(&mut app, "two");
    assert_eq!(app.repo.root, two);
    assert_eq!(app.prefs.tabs, [two.clone(), one.clone()]);
    app.close_tab(&two);
    app.close_tab(&one);
    assert!(app.dialog.is_none());
    drop_folder(&mut app, &one);
    assert!(app.prefs.tabs.is_empty());
    click_plus(&mut app);
    press(&mut app, &ctx, egui::Key::Escape);
    assert!(app.prefs.tabs.is_empty());
    click_plus(&mut app);
    choose_recent(&mut app, "one");
    assert_eq!(app.prefs.tabs, [one]);
}

#[test]
fn branch_modal_keeps_the_graph_in_place_and_retries_checkout() {
    use workspace::Dialog;
    fn edit(app: &Workspace) -> &workspace::BranchEdit {
        let Some(Dialog::CreateBranch(edit)) = &app.dialog else {
            panic!("expected the create branch dialog");
        };
        edit
    }

    let tmp = temp();
    let root = tmp.path().join("repo");
    fs::create_dir(&root).unwrap();
    init(&root);
    change(&root, "notes", "one", "First revision");
    let base = git(&root, &["rev-parse", "HEAD"]).unwrap();
    change(&root, "notes", "two", "Latest revision");
    fs::write(root.join("draft"), "unsaved work").unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.clone()), Some(tmp.path().join("frame.png")));
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }

    assert!(app.selected.is_empty());
    app.prefs.show_refs = false;
    let before = frame(&mut app, &ctx, vec![]);
    let history = egui::Rect::from_min_max(egui::pos2(274., 82.), egui::pos2(940., 800.));
    let latest = label_position(&before, history, "Latest revision");
    click_toolbar(&mut app, &ctx, "branch");
    assert_eq!(
        edit(&app).base,
        app.repo.head,
        "working tree branches from HEAD"
    );
    assert!(app.selected.is_empty());
    let editing = frame(&mut app, &ctx, vec![]);
    let dialog = ctx.memory(|m| m.area_rect("main-dialog").unwrap());
    assert!(dialog.center().distance(ctx.screen_rect().center()) < 2.);
    for label in [
        "Create branch",
        "Branch name",
        "Create and check out",
        "Cancel",
    ] {
        label_position(&editing, dialog, label);
    }
    let field = ctx
        .read_response(workspace::BRANCH_NAME_FIELD.into())
        .unwrap();
    assert!(dialog.contains_rect(field.rect) && field.has_focus());
    assert_eq!(label_position(&editing, history, "Latest revision"), latest);
    assert!(find_label(&editing, ctx.screen_rect(), "BRANCH / TAG").is_none());
    frame(&mut app, &ctx, vec![egui::Event::Text("cancel-me".into())]);
    press(&mut app, &ctx, egui::Key::Escape);
    assert!(app.dialog.is_none() && app.selected.is_empty());
    app.prefs.show_refs = true;
    assert!(git(&root, &["show-ref", "--verify", "refs/heads/cancel-me"]).is_err());

    app.select(&base);
    click_toolbar(&mut app, &ctx, "branch");
    assert_eq!(edit(&app).base, base);
    assert!(edit(&app).name.is_empty());
    press(&mut app, &ctx, egui::Key::Enter);
    assert!(ctx.memory(|m| m.has_focus(workspace::BRANCH_NAME_FIELD.into())));
    assert!(app.undo.is_empty());
    frame(&mut app, &ctx, vec![egui::Event::Text("main".into())]);
    send_key(&mut app, &ctx, egui::Key::Enter, egui::Modifiers::NONE);
    let failed = frame(&mut app, &ctx, vec![]);
    assert_eq!(edit(&app).name, "main");
    let dialog = ctx.memory(|m| m.area_rect("main-dialog").unwrap());
    label_position(&failed, dialog, edit(&app).error.as_deref().unwrap());
    assert_eq!(app.repo.branch, "main");

    frame(&mut app, &ctx, vec![egui::Event::Text("-review".into())]);
    assert!(edit(&app).error.is_none());
    fs::write(root.join("notes"), "local edit").unwrap();
    send_key(&mut app, &ctx, egui::Key::Enter, egui::Modifiers::NONE);
    frame(&mut app, &ctx, vec![]);
    assert!(edit(&app).error.is_some());
    assert_eq!(edit(&app).name, "main-review");
    assert_eq!(git(&root, &["branch", "--show-current"]).unwrap(), "main");
    assert!(git(&root, &["show-ref", "--verify", "refs/heads/main-review"]).is_err());
    assert_eq!(
        fs::read_to_string(root.join("notes")).unwrap(),
        "local edit"
    );

    fs::write(root.join("notes"), "two").unwrap();
    press(&mut app, &ctx, egui::Key::Enter);
    assert_eq!(
        git(&root, &["branch", "--show-current"]).unwrap(),
        "main-review"
    );
    assert_eq!(app.repo.head, base);
    assert_eq!(
        fs::read_to_string(root.join("draft")).unwrap(),
        "unsaved work"
    );
    assert!(app.dialog.is_none());
    assert_eq!(app.undo.last().unwrap().title, "Create branch");
}

#[test]
fn branch_shortcut_and_context_menu_use_the_same_modal() {
    use workspace::Dialog;
    let tmp = temp();
    let path = tmp.path().join("repo");
    fs::create_dir(&path).unwrap();
    let root = path.as_path();
    init(root);
    change(root, "notes", "one", "First revision");
    let base = git(root, &["rev-parse", "HEAD"]).unwrap();
    git(root, &["branch", "release"]).unwrap();
    change(root, "notes", "two", "Latest revision");
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    frame(&mut app, &ctx, vec![]);
    press_with_modifiers(&mut app, &ctx, egui::Key::B, egui::Modifiers::COMMAND);
    assert!(matches!(app.dialog, Some(Dialog::CreateBranch(_))));
    click_label(&mut app, &ctx, "Cancel");
    assert!(app.dialog.is_none() && app.undo.is_empty());

    press_with_modifiers(&mut app, &ctx, egui::Key::P, egui::Modifiers::COMMAND);
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Text("Create branch".into())],
    );
    press(&mut app, &ctx, egui::Key::Enter);
    assert!(matches!(app.dialog, Some(Dialog::CreateBranch(_))));
    let view = frame(&mut app, &ctx, vec![]);
    let dialog = ctx.memory(|m| m.area_rect("main-dialog").unwrap());
    let close = view
        .shapes
        .iter()
        .filter_map(|s| lucide_shape(&s.shape, "x"))
        .map(glyph_center)
        .find(|at| dialog.contains(*at))
        .unwrap();
    click(&mut app, &ctx, close.x, close.y);
    assert!(app.dialog.is_none() && app.undo.is_empty());

    let side = egui::containers::panel::PanelState::load(&ctx, "references".into())
        .unwrap()
        .rect;
    let release = label_position(&frame(&mut app, &ctx, vec![]), side, "release");
    pointer_click(&mut app, &ctx, release, egui::PointerButton::Secondary);
    click_label(&mut app, &ctx, "Create branch here");
    assert!(matches!(&app.dialog, Some(Dialog::CreateBranch(edit)) if edit.base == base));
    let dialog = ctx.memory(|m| m.area_rect("main-dialog").unwrap());
    label_position(
        &frame(&mut app, &ctx, vec![]),
        dialog,
        &format!("From {} · First revision", crate::git::short(&base)),
    );
    if let Some(path) = std::env::var_os("GITGUI_CREATE_BRANCH_SCREENSHOT") {
        let path = PathBuf::from(path);
        let ctx = egui::Context::default();
        let mut preview = Workspace::new(&ctx, Some(root.into()), Some(path.clone()));
        preview.form(Action::Branch, Some(&base));
        screenshot::render_workspace(&path, &ctx, &mut preview, Default::default()).unwrap();
    }
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Text("feature/review".into())],
    );
    click_label(&mut app, &ctx, "Create and check out");
    wait_for_job(&mut app);
    assert!(app.dialog.is_none());
    assert_eq!(app.repo.branch, "feature/review");
    assert_eq!(app.repo.head, base);
    assert_eq!(app.selected, base);
}

#[test]
fn branch_modal_creates_without_checkout_in_a_bare_repository() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "notes", "one", "Initial commit");
    git(root, &["clone", "--bare", ".", "bare.git"]).unwrap();
    let bare = root.join("bare.git");
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(bare.clone()), Some(root.join("frame.png")));
    app.form(Action::Branch, None);
    frame(&mut app, &ctx, vec![]);
    frame(&mut app, &ctx, vec![egui::Event::Text("review".into())]);
    click_label(&mut app, &ctx, "Create");
    wait_for_job(&mut app);
    assert!(app.dialog.is_none());
    assert_eq!(git(&bare, &["branch", "--show-current"]).unwrap(), "main");
    assert_eq!(
        git(&bare, &["rev-parse", "refs/heads/review"]).unwrap(),
        app.repo.head
    );
}

#[test]
fn graph_and_windows_use_live_git() {
    let tmp = temp();
    let p = tmp.path().join("repo");
    fs::create_dir(&p).unwrap();
    init(&p);
    change(&p, "README.md", "one", "Start notes");
    for topic in ["north", "south", "west"] {
        git(&p, &["switch", "-c", topic, "main"]).unwrap();
        change(&p, topic, "notes", topic);
    }
    git(&p, &["switch", "main"]).unwrap();
    git(
        &p,
        &["merge", "-m", "Merge topics", "north", "south", "west"],
    )
    .unwrap();
    change(&p, "README.md", "two", "Update notes");
    fs::write(p.join("draft"), "save for later").unwrap();
    git(&p, &["stash", "push", "-u", "-m", "Save draft"]).unwrap();
    fs::write(p.join("README.md"), "work in progress").unwrap();
    fs::write(p.join("ready"), "ready to commit").unwrap();
    git(&p, &["add", "ready"]).unwrap();

    let r = Repo::read(&p, 350).unwrap();
    assert_eq!(r.graph.len(), r.commits.len());
    assert!(r.graph.iter().any(|g| g.incoming.len() >= 3));
    assert!(r.changes.iter().any(|c| c.staged()));
    assert!(r.changes.iter().any(|c| c.unstaged()));
    assert_eq!(r.branch, "main");
    assert_eq!(r.stashes.len(), 1);
    assert_eq!(
        r.changes.len(),
        2,
        "stashing untracked content must clean the saved copy"
    );
    assert_eq!(r.commits.iter().filter(|c| c.id == r.head).count(), 1);
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(p.clone()), Some(tmp.path().join("frame.png")));
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    click_label(&mut app, &ctx, &r.commit(&r.head).unwrap().subject);
    assert_eq!(app.selected, r.head, "graph click selects HEAD");
    press_with_modifiers(
        &mut app,
        &ctx,
        egui::Key::P,
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
    );
    frame(&mut app, &ctx, vec![egui::Event::Text("browse".into())]);
    click_label(&mut app, &ctx, "Browse files at revision");
    click_label(&mut app, &ctx, "Open");
    assert!(
        matches!(&app.view, workspace::View::Tree { revision, paths, .. }
        if *revision == r.head && paths.iter().any(|path| path == Path::new("README.md")))
    );
    let parent = &r.commit(&r.head).unwrap().parents[0];
    click_label(&mut app, &ctx, git::short(parent));
    assert_eq!(&app.selected, parent);
    click_label(&mut app, &ctx, "// Uncommited changes");
    assert!(app.selected.is_empty(), "working row returns to staging");
    let count = r.changes.iter().filter(|x| x.staged()).count();
    let inspector = egui::containers::panel::PanelState::load(&ctx, "inspector".into())
        .unwrap()
        .rect;
    let unstaged = r
        .changes
        .iter()
        .find(|f| f.unstaged() && !f.staged())
        .unwrap();
    let row = label_position(
        &frame(&mut app, &ctx, vec![]),
        inspector,
        &git::name(&unstaged.path),
    );
    click(&mut app, &ctx, inspector.right() - 24., row.y);
    wait_for_job(&mut app);
    assert!(app.error.is_none(), "{:?}", app.error);
    assert_eq!(
        app.repo.changes.iter().filter(|f| f.staged()).count(),
        count + 1,
        "stage control writes index"
    );
    assert!(app.undo.last().is_some());
    app.undo_redo(false);
    wait_for_job(&mut app);
    assert!(app.error.is_none(), "{:?}", app.error);
    assert_eq!(
        app.repo.changes.iter().filter(|f| f.staged()).count(),
        count
    );
    let second = temp();
    init(second.path());
    change(second.path(), "readme", "content", "first");
    git(second.path(), &["branch", "review"]).unwrap();
    app.open(second.path(), workspace::OpenIn::NewTab);
    assert_ne!(app.repo.root, r.root);
    assert_eq!(
        app.selected, app.repo.head,
        "a clean repository opens on its commit"
    );
    let sidebar = egui::containers::panel::PanelState::load(&ctx, "references".into())
        .unwrap()
        .rect;
    let rows = |output: &egui::FullOutput| {
        ["main", "review"].map(|name| label_position(output, sidebar, name))
    };
    let original = rows(&frame(&mut app, &ctx, vec![]));
    for (name, row) in [("review", original[1]), ("main", original[0])] {
        // Start each double-click after the preceding click sequence has expired.
        let idle = egui::RawInput {
            time: Some(ctx.input(|i| i.time) + 1.),
            ..Default::default()
        };
        let _ = ctx.run(idle, |ctx| app.tick(ctx));
        for _ in 0..2 {
            click(&mut app, &ctx, row.x, row.y);
        }
        wait_for_job(&mut app);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert_eq!(
            git(second.path(), &["branch", "--show-current"]).unwrap(),
            name
        );
        assert_eq!(rows(&frame(&mut app, &ctx, vec![])), original);
    }
    let tab_strip = egui::containers::panel::PanelState::load(&ctx, "tabs".into())
        .unwrap()
        .rect;
    let first_tab = label_position(
        &frame(&mut app, &ctx, vec![]),
        tab_strip,
        &git::name(&r.root),
    );
    click(&mut app, &ctx, first_tab.x, tab_strip.top() + 1.);
    assert_eq!(app.repo.root, r.root, "top edge selects the repository tab");
    #[cfg(target_os = "macos")]
    {
        let start = egui::pos2(tab_strip.center().x, tab_strip.center().y);
        let end = start + egui::vec2(16., 0.);
        let press = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        };
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(start)]);
        frame(&mut app, &ctx, vec![press(start, true)]);
        let drag = frame(&mut app, &ctx, vec![egui::Event::PointerMoved(end)]);
        assert!(drag.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&egui::ViewportCommand::StartDrag));
        frame(&mut app, &ctx, vec![press(end, false)]);
    }
    click(&mut app, &ctx, 1220., 58.);
    assert!(app.search.is_none());
    press_with_modifiers(&mut app, &ctx, egui::Key::F, egui::Modifiers::COMMAND);
    frame(&mut app, &ctx, vec![egui::Event::Text("first".into())]);
    assert_eq!(app.search.as_deref(), Some("first"));
    press(&mut app, &ctx, egui::Key::Escape);
    assert!(app.search.is_none());
    click(&mut app, &ctx, 1172., 58.);
    assert!(
        app.dialog.is_none(),
        "the former Actions button is inactive"
    );
    click(&mut app, &ctx, sidebar.right() - 22., sidebar.top() + 20.);
    frame(&mut app, &ctx, vec![egui::Event::Text("main".into())]);
    assert_eq!(app.refs_filter, "main");
}

#[test]
fn edit_rename_and_patch_existing_files() {
    let tmp = temp();
    let p = tmp.path();
    init(p);
    let mut editor = crate::edit::Editor::load(p, "folder/a [one].txt".into()).unwrap();
    editor.text = "first\n".into();
    editor.save(p).unwrap();
    assert!(editor.save(p).is_err());
    assert!(crate::edit::Editor::load(p, "../outside".into()).is_err());
    git(p, &["add", "-A"]).unwrap();
    git(p, &["commit", "-m", "initial"]).unwrap();
    git(p, &["mv", "folder/a [one].txt", "renamed.txt"]).unwrap();
    fs::write(p.join("renamed.txt"), "first\nnext\n").unwrap();
    let r = Repo::read(p, 40).unwrap();
    let f = &r.changes[0];
    assert_eq!(f.x, 'R');
    crate::git::execute(p, &r.stage_args(f, true), None).unwrap();
    assert_eq!(git(p, &["show", ":renamed.txt"]).unwrap(), "first\nnext");
    git(p, &["commit", "-m", "rename and edit"]).unwrap();
    let patch = tmp.path().join("sample.patch");
    git(p, &["branch", "edit-tip"]).unwrap();
    action(p, Action::ExportPatch, &[patch.to_str().unwrap(), "HEAD"]).unwrap();
    git(p, &["switch", "-c", "replay", "HEAD~1"]).unwrap();
    let mut apply = form(Action::ApplyPatch, &[patch.to_str().unwrap()]);
    apply.mode = 2;
    apply.run(p).unwrap();
    assert_eq!(
        git(p, &["rev-parse", "HEAD^{tree}"]).unwrap(),
        git(p, &["rev-parse", "edit-tip^{tree}"]).unwrap()
    );
}

#[test]
fn submodules_and_optional_local_lfs_filter() {
    let tmp = temp();
    let root = tmp.path();
    let p = root.join("parent");
    let module = root.join("module");
    fs::create_dir(&p).unwrap();
    fs::create_dir(&module).unwrap();
    init(&p);
    init(&module);
    change(&p, "README", "parent", "first");
    change(&module, "sample", "child", "child commit");
    action(
        &p,
        Action::Submodule,
        &[module.to_str().unwrap(), "lib/sample"],
    )
    .unwrap();
    assert!(Repo::read(&p, 30)
        .unwrap()
        .modules
        .contains(&std::path::PathBuf::from("lib/sample")));
    if git(&p, &["lfs", "version"]).is_ok() {
        let mut lfs = form(Action::Lfs, &["*.bin"]);
        lfs.mode = 1;
        lfs.run(&p).unwrap();
        fs::write(p.join("art.bin"), [0u8, 10, 50, 240, 30, 80]).unwrap();
        git(&p, &["add", "art.bin"]).unwrap();
        let entry = git(&p, &["show", ":art.bin"]).unwrap();
        assert!(entry.contains("oid sha256:"));
        assert!(action(&p, Action::Lfs, &[]).unwrap().contains("art.bin"));
    }
}

#[test]
fn conflict_lines_from_both_versions_reach_the_staged_file() {
    let tmp = temp();
    let root = tmp.path().join("playlists");
    fs::create_dir(&root).unwrap();
    init(&root);
    let file = "Playlist.tsx";
    let base = r#"import { Button } from "./Button";

export function Playlist({ state, styles }) {
    const artists = state.artists;
    const ready = state.selected.length > 0;
    const result = state.result;
    const unit = artists ? 'artists' : 'tracks';

    function create() {
        state.create(state.selected);
    }

    return (
        <section class={styles.playlist}>
            <h2>{state.title}</h2>
            {!result && (
                <Button
                    type="button"
                    class={styles.primary}
                    disabled={!ready || state.creating}
                    onClick={() => { void create(); }}
                >
                    {state.creating
                        ? 'Переносим и проверяем…'
                        : 'Создать плейлист'}
                </Button>
            )}
            {result && (
                <div class={styles.success} role="status">
                    <p>{result.message}</p>
                    <p>{result.count} {unit}</p>
                </div>
            )}
        </section>
    );
}
"#;
    let ours = base
        .replace("{ Button }", "{ Button, Badge }")
        .replace("Переносим и проверяем…", "Переносим выбранное…")
        .replace("Создать плейлист", "Сохранить")
        .replace("result.message", "result.summary");
    let theirs = base
        .replace("Переносим и проверяем…", "Синхронизируем…")
        .replace("Создать плейлист", "Добавить в плейлист")
        .replace("result.message", "result.notice")
        .replace("    );\n}", "    );\n}\n\nexport default Playlist;");
    change(&root, file, base, "Playlist view");
    git(&root, &["switch", "-c", "incoming"]).unwrap();
    change(&root, file, &theirs, "Incoming progress messages");
    git(&root, &["switch", "main"]).unwrap();
    change(&root, file, &ours, "Local progress messages");
    assert!(git(&root, &["merge", "incoming"]).is_err());
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.clone()), Some(tmp.path().join("frame.png")));
    click_label(&mut app, &ctx, file);
    let expected = base
        .replace("{ Button }", "{ Button, Badge }")
        .replace("    );\n}", "    );\n}\n\nexport default Playlist;");
    let workspace::View::Conflict(f) = &app.view else {
        panic!("missing editor")
    };
    assert_eq!(f.text.as_deref(), Some(expected.as_str()));

    if let Some(path) = std::env::var_os("GITGUI_CONFLICT_SCREENSHOT") {
        let path = std::path::PathBuf::from(path);
        let ctx = egui::Context::default();
        let mut preview = Workspace::new(&ctx, Some(root.clone()), Some(path.clone()));
        preview.resolve(file.into());
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1700., 990.),
            )),
            events: vec![egui::Event::PointerMoved(egui::pos2(56., 313.))],
            ..Default::default()
        };
        screenshot::render_workspace(&path, &ctx, &mut preview, input).unwrap();
    }
    let drawn = frame(&mut app, &ctx, vec![]);
    assert!(!drawn.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if matches!(t.galley.text(), "LOCAL" | "Abort Merge"))));
    let current = label_position(&drawn, egui::Rect::EVERYTHING, "Current (ours)");
    let incoming = label_position(&drawn, egui::Rect::EVERYTHING, "Incoming (theirs)");
    assert!(current.x < 100. && (incoming.x - current.x - 1251. / 2.).abs() < 25.);
    for (up, expected) in [(false, "conflict 2 of 2"), (true, "conflict 1 of 2")] {
        let target = ctx
            .read_response(egui::Id::new(("conflict-navigation", up)))
            .unwrap()
            .rect
            .center();
        click(&mut app, &ctx, target.x, target.y);
        label_position(
            &frame(&mut app, &ctx, vec![]),
            egui::Rect::EVERYTHING,
            expected,
        );
    }
    let right_line = "                        : 'Добавить в плейлист'}";
    let left_line = "                        ? 'Переносим выбранное…'";
    let drawn = frame(&mut app, &ctx, vec![]);
    let suffix = "плейлист'}";
    let mark = code_position(&drawn, right_line, 0) - egui::vec2(10., 0.);
    let middle = code_position(
        &drawn,
        right_line,
        right_line.trim_end_matches(suffix).chars().count(),
    );
    for (pos, cursor) in [
        (mark, egui::CursorIcon::PointingHand),
        (middle, egui::CursorIcon::Text),
    ] {
        assert_eq!(
            frame(&mut app, &ctx, vec![egui::Event::PointerMoved(pos)])
                .platform_output
                .cursor_icon,
            cursor
        );
    }
    drag(&mut app, &ctx, egui::pos2(1210., middle.y), middle);
    assert_copied(&mut app, &ctx, suffix);
    let workspace::View::Conflict(f) = &app.view else {
        panic!("missing editor")
    };
    assert_eq!(f.text.as_deref(), Some(expected.as_str()));
    click_label(&mut app, &ctx, right_line);
    click_label(&mut app, &ctx, left_line);
    click_label(&mut app, &ctx, left_line);
    let workspace::View::Conflict(f) = &app.view else {
        panic!("missing editor")
    };
    assert!(!f.text.as_ref().unwrap().contains("Переносим выбранное"));
    click_label(&mut app, &ctx, left_line);
    press_with_modifiers(&mut app, &ctx, egui::Key::S, egui::Modifiers::COMMAND);
    assert!(!app.busy());
    click_label(&mut app, &ctx, "Cancel");
    assert!(!git(&root, &["ls-files", "-u"]).unwrap().is_empty());
    press(&mut app, &ctx, egui::Key::ArrowDown);
    click_label(&mut app, &ctx, "                    <p>{result.notice}</p>");
    click_label(&mut app, &ctx, "Save and stage result");
    wait_for_job(&mut app);
    assert!(app.error.is_none(), "{:?}", app.error);
    let expected = expected
        .replace("Переносим и проверяем…", "Переносим выбранное…")
        .replace("Создать плейлист", "Добавить в плейлист")
        .replace("result.message", "result.notice");
    assert_eq!(fs::read_to_string(root.join(file)).unwrap(), expected);
    assert_eq!(
        git::execute(&root, &["show", ":Playlist.tsx"], None).unwrap(),
        expected.as_bytes()
    );
    label_position(
        &frame(&mut app, &ctx, vec![]),
        egui::Rect::EVERYTHING,
        "Resolved Files (1)",
    );
}

#[test]
fn component_editor_shows_snapshots_and_applies_only_the_chosen_hunk() {
    let tmp = temp();
    let root = tmp.path().join("playlist");
    let file = "app/components/playlist/use-queue.ts";
    fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
    init(&root);
    let before = r#"import { computed, ref } from 'vue';
import type { Track } from './types';

const queue = ref<Track[]>([]);
const current = ref(0);

export function useQueue() {
    const count = computed(() => queue.value.length);
    const playing = computed(() => queue.value[current.value]);

    function append(track: Track) {
        queue.value.push(track);
    }

    function remove(id: string) {
        queue.value = queue.value.filter(track => track.id !== id);
    }

    function next() {
        if (current.value < count.value - 1) {
            current.value += 1;
        }
    }

    function reset() {
        current.value = 0;
        queue.value = [];
    }

    function title() {
        return playing.value?.title ?? 'Тишина';
    }

    return { count, playing, append, remove, next, reset, title };
}
"#;
    let after = before
        .replace(
            "import type",
            "import { notify } from './events';\nimport type",
        )
        .replace(
            "        queue.value.push(track);",
            "        if (track.id) {\n            queue.value.push(track);\n        }",
        )
        .replace(
            "            current.value += 1;",
            "            current.value += 1;\n            notify('next', playing.value);",
        )
        .replace("'Тишина'", "'Пауза'");
    change(&root, file, before, "Create queue");
    change(&root, file, &after, "Update playback");
    let commit = git(&root, &["rev-parse", "HEAD"]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.clone()), Some(tmp.path().join("frame.png")));
    click_label(&mut app, &ctx, "use-queue.ts");
    let line = "import { notify } from './events';";
    let is_highlighted = |out: &egui::FullOutput, text: &str| {
        out.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.text() == text && t.galley.job.sections.len() > 3)
        })
    };
    let check_diff = |out: &egui::FullOutput| {
        assert!(is_highlighted(out, line));
        assert!(!out.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Text(t)
                if matches!(t.galley.text(), "Edit in Working Directory" | "+" | "-" | "−"))
        }));
    };
    let drawn = frame(&mut app, &ctx, vec![]);
    check_diff(&drawn);
    let next_line = "import type { Track } from './types';";
    let middle = code_position(&drawn, line, 7);
    let beyond = code_position(&drawn, line, line.len()) + egui::vec2(140., 0.);
    drag(&mut app, &ctx, beyond, middle);
    assert_copied(&mut app, &ctx, &line[7..]);
    let next_middle = code_position(&drawn, next_line, 6);
    drag(&mut app, &ctx, beyond, next_middle);
    assert_copied(&mut app, &ctx, "\nimport");
    let empty = beyond + egui::vec2(0., syntax::ROW_HEIGHT * 2.);
    drag(&mut app, &ctx, empty, next_middle);
    assert_copied(&mut app, &ctx, &format!("{}\n", &next_line[6..]));
    drag(
        &mut app,
        &ctx,
        egui::pos2(beyond.x, next_middle.y),
        code_position(&drawn, line, 0),
    );
    let selection = frame(&mut app, &ctx, vec![egui::Event::Copy]);
    assert!(selection
        .platform_output
        .commands
        .contains(&egui::OutputCommand::CopyText(format!(
            "{line}\n{next_line}"
        ))));
    let selection_visible = |out: &egui::FullOutput, text: &str| {
        out.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.text() == text && t.galley.rows.iter().any(|row|
                row.visuals.mesh.vertices.iter().any(|v| v.color == code_editor::TEXT_SELECTION)))
        })
    };
    assert!(selection_visible(&selection, line) && selection_visible(&selection, next_line));
    if let Some(output) = std::env::var_os("GITGUI_DIFF_SCREENSHOT") {
        let path = std::path::PathBuf::from(output);
        let context = egui::Context::default();
        let mut preview = Workspace::new(&context, Some(root.clone()), Some(path.clone()));
        let workspace::View::Diff(diff) = &app.view else {
            panic!("missing diff")
        };
        preview.view = workspace::View::Diff(diff.clone());
        screenshot::render_workspace(&path, &context, &mut preview, Default::default()).unwrap();
    }
    let tool = |name| {
        ctx.read_response(
            egui::LayerId::background()
                .id
                .with(("file-viewer-tool", name)),
        )
        .unwrap()
    };
    let click_tool = |app: &mut Workspace, name| {
        let pos = tool(name).rect.center();
        click(app, &ctx, pos.x, pos.y);
    };
    click_tool(&mut app, "down");
    click_tool(&mut app, "up");
    let side_by_side = tool("panel-left");
    side_by_side.request_focus();
    let focused = frame(&mut app, &ctx, vec![]);
    assert!(focused.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Rect(r) if r.rect == side_by_side.rect && r.stroke.color == paint::ACCENT
    )));
    press(&mut app, &ctx, egui::Key::Space);
    assert!(app.split_diff);
    let drawn = frame(&mut app, &ctx, vec![]);
    check_diff(&drawn);
    assert!(label_position(&drawn, egui::Rect::EVERYTHING, line).x > 600.);
    let right = label_position(&drawn, egui::Rect::EVERYTHING, line);
    let blank = egui::pos2(1210., right.y);
    let next = egui::pos2(blank.x, right.y + syntax::ROW_HEIGHT);
    drag(&mut app, &ctx, blank, next);
    assert_copied(&mut app, &ctx, &format!("\n{next_line}"));
    click_tool(&mut app, "changes");
    click_label(&mut app, &ctx, "File View");
    let drawn = frame(&mut app, &ctx, vec![]);
    assert!(is_highlighted(&drawn, &after));
    let import = code_position(&drawn, &after, 6);
    drag(&mut app, &ctx, egui::pos2(1200., import.y), import);
    assert_copied(&mut app, &ctx, " { computed, ref } from 'vue';");
    let working = after.clone() + "// working copy\n";
    fs::write(root.join(file), &working).unwrap();
    press_with_modifiers(
        &mut app,
        &ctx,
        egui::Key::P,
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
    );
    click_label(&mut app, &ctx, "Create or edit a file");
    let Some(workspace::Dialog::Form(path_form)) = &mut app.dialog else {
        panic!("missing file path form")
    };
    path_form.values[0] = file.into();
    click_label(&mut app, &ctx, "Open");
    assert!(is_highlighted(&frame(&mut app, &ctx, vec![]), &working));
    assert!(
        matches!(&app.dialog, Some(workspace::Dialog::EditFile(editor)) if editor.text == working)
    );
    let doc = frame(&mut app, &ctx, vec![])
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == working => Some(t.pos),
            _ => None,
        })
        .unwrap();
    click(&mut app, &ctx, doc.x + 1., doc.y + 7.);
    press_with_modifiers(&mut app, &ctx, egui::Key::A, egui::Modifiers::COMMAND);
    assert!(selection_visible(&frame(&mut app, &ctx, vec![]), &working));
    let working = working + "// saved in the editor\n";
    frame(&mut app, &ctx, vec![egui::Event::Text(working.clone())]);
    click_label(&mut app, &ctx, "Save");
    assert_eq!(fs::read_to_string(root.join(file)).unwrap(), working);
    click_label(&mut app, &ctx, "Diff View");
    click_label(&mut app, &ctx, "Revert Hunk");
    wait_for_job(&mut app);
    assert!(app.error.is_none(), "{:?}", app.error);
    let reverted = working.replace(&format!("{line}\n"), "");
    assert_eq!(fs::read_to_string(root.join(file)).unwrap(), reverted);
    assert_eq!(
        git::execute(&root, &["show", &format!(":{file}")], None).unwrap(),
        after.as_bytes()
    );

    app.select("");
    let change = app.repo.changes[0].clone();
    app.show_diff(change.clone(), Side::Work);
    let click_change = |app: &mut Workspace| {
        click_label(app, &ctx, line);
        assert!(matches!(&app.view, workspace::View::Diff(d) if d.selected.is_empty()));
    };
    click_change(&mut app);
    click_label(&mut app, &ctx, "Stage Hunk");
    wait_for_job(&mut app);
    let staged = after.replace(&format!("{line}\n"), "");
    assert_eq!(
        git::execute(&root, &["show", &format!(":{file}")], None).unwrap(),
        staged.as_bytes()
    );
    app.show_diff(app.repo.changes[0].clone(), Side::Index);
    click_label(&mut app, &ctx, "File View");
    assert!(is_highlighted(&frame(&mut app, &ctx, vec![]), &staged));
    click_label(&mut app, &ctx, "Diff View");
    let drawn = frame(&mut app, &ctx, vec![]);
    let middle = code_position(&drawn, line, 7);
    drag(&mut app, &ctx, egui::pos2(25., middle.y), middle);
    assert_copied(&mut app, &ctx, "import ");
    assert!(matches!(&app.view, workspace::View::Diff(d) if d.selected.is_empty()));
    click_change(&mut app);
    click_tool(&mut app, "panel-left");
    click_change(&mut app);
    click_label(&mut app, &ctx, "Unstage Hunk");
    wait_for_job(&mut app);
    assert_eq!(
        git::execute(&root, &["show", &format!(":{file}")], None).unwrap(),
        after.as_bytes()
    );
    app.browse_revision(&commit);
    click_label(&mut app, &ctx, file);
    assert!(is_highlighted(&frame(&mut app, &ctx, vec![]), &after));
    assert_eq!(fs::read_to_string(root.join(file)).unwrap(), reverted);
}

#[test]
fn graph_stashes_share_their_base_and_open_the_saved_files() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "tracked", "base", "Original");
    let base = git(root, &["rev-parse", "HEAD"]).unwrap();
    for name in ["First: draft", "Second draft"] {
        fs::write(root.join("tracked"), name).unwrap();
        fs::write(root.join("new-file"), name).unwrap();
        let stash = git::command(root)
            .env("GIT_AUTHOR_DATE", "2026-11-29T12:00:00Z")
            .env("GIT_COMMITTER_DATE", "2026-11-29T12:00:00Z")
            .args(["stash", "push", "-u", "-m", name])
            .output()
            .unwrap();
        git::finish(stash).unwrap();
    }
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    let entries = app.repo.stashes.clone();
    assert_eq!(entries[0].index_commit, entries[1].index_commit);
    assert_eq!(app.repo.commits.len(), 3);
    for stash in &entries {
        let row = app
            .repo
            .commits
            .iter()
            .position(|c| c.id == stash.id)
            .unwrap();
        assert_eq!(app.repo.commits[row].parents, [base.clone()]);
        assert_eq!(app.repo.commits[row].subject, stash.message);
        assert!(row < 2);
    }
    let output = frame(&mut app, &ctx, vec![]);
    let first = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t)
                if t.galley.text() == "First: draft" && t.galley.job.sections[0].format.italics =>
            {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap();
    pointer_click(&mut app, &ctx, first, egui::PointerButton::Primary);
    assert_eq!(app.selected, entries[1].id);
    app.toggle_graph_visibility(&entries[0].id);
    assert!(app
        .visible_commits("")
        .all(|i| app.repo.commits[i].id != entries[0].id));
    assert!(app
        .visible_commits("")
        .any(|i| app.repo.commits[i].id == base));
    app.toggle_graph_visibility(&entries[0].id);
    assert_eq!(app.details.len(), 2);
    for path in ["new-file", "tracked"] {
        click_label(&mut app, &ctx, path);
        assert!(
            matches!(&app.view, workspace::View::Diff(d) if git::txt(&d.raw).contains("+First: draft"))
        );
        app.select(&entries[1].id);
    }
    frame(&mut app, &ctx, vec![]);
    pointer_click(&mut app, &ctx, first, egui::PointerButton::Secondary);
    click_label(&mut app, &ctx, "Drop stash");
    click_label(&mut app, &ctx, "Delete");
    wait_for_job(&mut app);
    assert!(app.repo.commit(&entries[1].id).is_none());
    assert_eq!(app.repo.stashes[0].id, entries[0].id);
    assert_eq!(app.selected, base);
    assert_eq!(fs::read(root.join("tracked")).unwrap(), b"base");
}

#[test]
fn toolbar_pop_prefers_the_selection_then_the_latest_stash_on_this_branch() {
    let tmp = temp();
    let p = tmp.path();
    init(p);
    change(p, "file", "base", "Base");
    for draft in ["older", "selected: draft"] {
        fs::write(p.join("file"), draft).unwrap();
        git(p, &["stash", "push", "-m", draft]).unwrap();
    }
    fs::write(p.join("file"), "latest").unwrap();
    git(p, &["stash", "push"]).unwrap();
    git(p, &["switch", "-c", "main-next"]).unwrap();
    fs::write(p.join("file"), "other branch").unwrap();
    git(p, &["stash", "push", "-m", "other branch"]).unwrap();
    git(p, &["switch", "main"]).unwrap();

    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(p.into()), Some(p.join("frame.png")));
    click_label(&mut app, &ctx, "STASHES");
    let sidebar = egui::containers::panel::PanelState::load(&ctx, "references".into())
        .unwrap()
        .rect;
    let select_stash = |app: &mut Workspace, label| {
        let pos = label_position(&frame(app, &ctx, vec![]), sidebar, label);
        click(app, &ctx, pos.x, pos.y);
    };
    select_stash(&mut app, "selected: draft");
    assert_eq!(app.selected, app.repo.stashes[2].id);
    for expected in ["selected: draft", "latest", "older"] {
        click_toolbar(&mut app, &ctx, "pop");
        wait_for_job(&mut app);
        assert_eq!(fs::read_to_string(p.join("file")).unwrap(), expected);
        git(p, &["restore", "file"]).unwrap();
        app.refresh(false);
    }

    click_toolbar(&mut app, &ctx, "pop");
    assert!(!app.busy() && app.dialog.is_none());
    assert_eq!(app.repo.stashes.len(), 1);
    assert_eq!(fs::read(p.join("file")).unwrap(), b"base");
    app.notifications = Default::default(); // The three success messages cover the sidebar.
    select_stash(&mut app, "other branch");
    assert_eq!(app.selected, app.repo.stashes[0].id);
    click_toolbar(&mut app, &ctx, "pop");
    wait_for_job(&mut app);
    assert_eq!(fs::read(p.join("file")).unwrap(), b"other branch");
    assert!(app.repo.stashes.is_empty());
}

#[test]
fn stash_questions_depend_on_local_changes_and_keep_the_selected_stash() {
    let tmp = temp();
    let p = tmp.path();
    init(p);
    change(p, "saved", "base", "Base");
    change(p, "other", "base", "Other file");
    fs::write(p.join("saved"), "shelved").unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(p.into()), Some(p.join("frame.png")));
    let view = frame(&mut app, &ctx, vec![]);
    let heading = label_rect(&view, egui::Rect::EVERYTHING, "Commit").unwrap();
    click(&mut app, &ctx, heading.right() + 25., heading.center().y);
    assert!(app.dialog.is_none() && !app.busy(), "former Stash button");
    click_toolbar(&mut app, &ctx, "stash");
    wait_for_job(&mut app);
    assert_eq!(app.repo.stashes.len(), 1);

    app.form(Action::ApplyStash, Some("stash@{0}"));
    assert!(app.dialog.is_none());
    wait_for_job(&mut app);
    assert_eq!(fs::read(p.join("saved")).unwrap(), b"shelved");
    assert_eq!(app.repo.stashes.len(), 1);
    git(p, &["restore", "saved"]).unwrap();
    fs::write(p.join("other"), "local").unwrap();
    app.refresh(false);

    app.form(Action::Pop, Some("stash@{0}"));
    click_label(&mut app, &ctx, "Cancel");
    assert_eq!(fs::read(p.join("saved")).unwrap(), b"base");
    app.form(Action::Pop, Some("stash@{0}"));
    click_label(&mut app, &ctx, "Pop Stash");
    wait_for_job(&mut app);
    assert!(app.repo.stashes.is_empty());
    assert_eq!(fs::read(p.join("other")).unwrap(), b"local");
    assert_eq!(fs::read(p.join("saved")).unwrap(), b"shelved");

    git(p, &["stash", "push", "-m", "selected"]).unwrap();
    fs::write(p.join("other"), "staged").unwrap();
    git(p, &["add", "other"]).unwrap();
    app.refresh(false);
    app.form(Action::ApplyStash, Some("stash@{0}"));
    assert!(app.dialog.is_none() && !app.busy());
    assert!(app.logs[app.error.unwrap()]
        .details
        .text
        .contains("anything is staged"));
    assert_eq!(git(p, &["show", ":other"]).unwrap(), "staged");
    app.error = None;
    app.form(Action::DropStash, Some("stash@{0}"));
    git(p, &["stash", "push", "-m", "newest"]).unwrap();
    click_label(&mut app, &ctx, "Delete");
    wait_for_job(&mut app);
    assert_eq!(app.repo.stashes.len(), 2);
    assert!(app.logs[app.error.unwrap()]
        .details
        .text
        .contains("selected stash changed"));
}

#[test]
fn conflicted_pop_opens_the_resolver_and_abort_only_undoes_the_stash() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    for path in ["first", "second", "auto", "local", "missing"] {
        fs::write(root.join(path), "base\n").unwrap();
    }
    git(root, &["add", "."]).unwrap();
    git(root, &["commit", "-m", "Base"]).unwrap();
    for path in [
        "first", "second", "auto", "missing", "added", "new [1]", "existing",
    ] {
        fs::write(root.join(path), "stashed\n").unwrap();
    }
    git(root, &["add", "added"]).unwrap();
    git(root, &["stash", "push", "-u", "-m", "Draft"]).unwrap();
    fs::write(root.join("second"), "current\n").unwrap();
    git(root, &["add", "second"]).unwrap();
    change(root, "first", "current\n", "Update both");
    fs::write(root.join("local"), "my edit\n").unwrap();
    fs::write(root.join("existing"), "keep this\n").unwrap();
    fs::remove_file(root.join("missing")).unwrap();
    let before = git(root, &["status", "--porcelain", "-uall"]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    let head = app.repo.head.clone();
    let stash = app.repo.stashes[0].id.clone();
    app.select(&stash);
    app.prefs.right = false;
    app.draft.title = "My draft".into();
    app.form(Action::Pop, Some("stash@{0}"));
    click_label(&mut app, &ctx, "Pop Stash");
    wait_for_job(&mut app);
    assert!(app.repo.stash_restore.is_some() && app.error.is_none());
    assert!(app.selected.is_empty() && app.prefs.right && app.working_row_visible());
    assert_eq!(fs::read(root.join("new [1]")).unwrap(), b"stashed\n");
    assert_eq!(git(root, &["show", ":auto"]).unwrap(), "stashed");
    frame(&mut app, &ctx, vec![]);
    let view = frame(&mut app, &ctx, vec![]);
    for label in [
        "2 file conflicts were found when attempting to merge into main",
        "Merge conflicts detected",
        "Error Applying Stash",
        "There are merge conflicts that need to be resolved",
        "Your stash was kept. Resolve the conflicts or abort the restore.",
        "Conflicted Files (2)",
        "Resolved Files (3)",
        "My draft",
        "Abort Stash Restore",
    ] {
        label_position(&view, egui::Rect::EVERYTHING, label);
    }
    click_label(&mut app, &ctx, "Resolve Conflicts");
    click_label(&mut app, &ctx, "Use stash");
    click_label(&mut app, &ctx, "Save and stage result");
    wait_for_job(&mut app);
    assert_eq!(git(root, &["show", ":first"]).unwrap(), "stashed");
    assert_eq!(app.draft.title, "My draft");
    fs::write(root.join("later"), "unrelated\n").unwrap();
    git(root, &["add", "later"]).unwrap();
    app.open(root, workspace::OpenIn::CurrentTab);
    assert_eq!(app.repo.changes.iter().filter(|f| f.conflict()).count(), 1);
    app.select(&head);
    click_label(&mut app, &ctx, "Abort Stash Restore");
    wait_for_job(&mut app);
    assert!(app.error.is_none() && app.repo.op.is_empty());
    assert_eq!(app.draft.title, "My draft");
    assert_eq!(git(root, &["show", ":later"]).unwrap(), "unrelated");
    git(root, &["rm", "-f", "later"]).unwrap();
    assert_eq!(
        git(root, &["status", "--porcelain", "-uall"]).unwrap(),
        before
    );
    assert_eq!(fs::read(root.join("local")).unwrap(), b"my edit\n");
    assert_eq!(fs::read(root.join("existing")).unwrap(), b"keep this\n");
    assert_eq!(app.repo.head, head);
    assert_eq!(app.repo.stashes[0].id, stash);
}

#[test]
fn stash_apply_conflicts_finish_without_committing_or_dropping_the_stash() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "notes", "base\n", "Base");
    fs::write(root.join("notes"), "stashed\n").unwrap();
    git(
        root,
        &[
            "stash",
            "push",
            "-m",
            "Update notes\n\nReview before committing",
        ],
    )
    .unwrap();
    change(root, "notes", "current\n", "Update");
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    let head = app.repo.head.clone();
    let stash = app.repo.stashes[0].id.clone();
    app.form(Action::ApplyStash, Some("stash@{0}"));
    wait_for_job(&mut app);
    assert_eq!(app.draft.title, "Update notes");
    assert_eq!(app.draft.body, "Review before committing");
    app.open(root, workspace::OpenIn::CurrentTab);
    assert_eq!(app.draft.title, "Update notes");
    click_label(&mut app, &ctx, "notes");
    click_label(&mut app, &ctx, "Abort Stash Restore");
    wait_for_job(&mut app);
    assert!(app.repo.changes.is_empty() && app.repo.op.is_empty());
    assert!(app.draft.title.is_empty() && app.draft.body.is_empty());
    assert_eq!(fs::read(root.join("notes")).unwrap(), b"current\n");
    assert!(find_label(
        &frame(&mut app, &ctx, vec![]),
        egui::Rect::EVERYTHING,
        "Error Applying Stash"
    )
    .is_none());
    app.form(Action::ApplyStash, Some("stash@{0}"));
    wait_for_job(&mut app);
    app.draft.title = "My own message".into();
    click_label(&mut app, &ctx, "Abort Stash Restore");
    wait_for_job(&mut app);
    assert_eq!(app.draft.title, "My own message");
    app.draft = workspace::Draft::default();
    app.form(Action::ApplyStash, Some("stash@{0}"));
    wait_for_job(&mut app);
    let restore = app.repo.stash_restore.clone().unwrap();
    click_label(&mut app, &ctx, "notes");
    click_label(&mut app, &ctx, "Use stash");
    click_label(&mut app, &ctx, "Save and stage result");
    wait_for_job(&mut app);
    assert!(app.error.is_none() && app.repo.op.is_empty());
    assert!(app.repo.stash_restore.is_none() && restore.abort(root).is_err());
    assert_eq!(app.draft.title, "Update notes");
    assert_eq!(app.draft.body, "Review before committing");
    assert_eq!(git(root, &["show", ":notes"]).unwrap(), "stashed");
    assert_eq!(app.repo.head, head);
    assert_eq!(app.repo.stashes[0].id, stash);
}

#[test]
fn stash_restore_protects_ignored_files_and_only_reports_actual_conflicts() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "notes", "base\n", "Base");
    fs::write(root.join("notes"), "stashed\n").unwrap();
    fs::write(root.join("config.local"), "stashed\n").unwrap();
    git(root, &["add", "config.local"]).unwrap();
    git(root, &["stash", "push"]).unwrap();
    change(
        root,
        ".gitignore",
        "config.local\n",
        "Ignore local settings",
    );
    fs::write(root.join("config.local"), "private\n").unwrap();
    let apply = || action(root, Action::ApplyStash, &["stash@{0}"]);
    assert!(apply().unwrap_err().contains("ignored path"));
    assert_eq!(fs::read(root.join("config.local")).unwrap(), b"private\n");
    fs::remove_file(root.join("config.local")).unwrap();
    fs::write(root.join("notes"), "unsaved\n").unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    app.form(Action::ApplyStash, Some("stash@{0}"));
    click_label(&mut app, &ctx, "Apply Stash");
    wait_for_job(&mut app);
    frame(&mut app, &ctx, vec![]);
    let shown = frame(&mut app, &ctx, vec![]);
    label_position(
        &shown,
        egui::Rect::EVERYTHING,
        "1 conflict prevents stash application. Commit or stash your local changes first.",
    );
    assert!(find_label(&shown, egui::Rect::EVERYTHING, "Abort Stash Restore").is_none());
    assert_eq!(fs::read(root.join("notes")).unwrap(), b"unsaved\n");
    assert!(app.repo.stash_restore.is_none());
}

#[test]
fn tag_deletion_checks_the_remote_again_after_confirmation() {
    let tmp = temp();
    let p = tmp.path().join("working");
    let remote = tmp.path().join("server.git");
    fs::create_dir(&p).unwrap();
    init(&p);
    git(tmp.path(), &["init", "--bare", remote.to_str().unwrap()]).unwrap();
    git(&p, &["remote", "add", "team", remote.to_str().unwrap()]).unwrap();
    change(&p, "f", "base", "First");
    let base = git(&p, &["rev-parse", "HEAD"]).unwrap();
    change(&p, "f", "work", "Second");
    let tip = git(&p, &["rev-parse", "HEAD"]).unwrap();
    git(&p, &["tag", "release", &base]).unwrap();
    git(&p, &["push", "team", "main", "refs/tags/release"]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(p.clone()), Some(tmp.path().join("frame.png")));
    let name = "refs/tags/release";

    app.form(Action::DeleteTag, Some(name));
    click_label(&mut app, &ctx, "Cancel");
    assert_eq!(git(&p, &["rev-parse", name]).unwrap(), base);
    app.form(Action::DeleteTag, Some(name));
    click_label(&mut app, &ctx, "Delete");
    wait_for_job(&mut app);
    assert!(git(&p, &["show-ref", "--verify", name]).is_err());
    click_label(&mut app, &ctx, "Cancel");
    assert_eq!(git(&remote, &["rev-parse", name]).unwrap(), base);
    git(&p, &["tag", "release", &base]).unwrap();
    app.refresh(false);
    app.form(Action::DeleteTag, Some(name));
    click_label(&mut app, &ctx, "Delete");
    wait_for_job(&mut app);
    git(&remote, &["update-ref", name, &tip, &base]).unwrap();
    click_label(&mut app, &ctx, "Delete all");
    wait_for_job(&mut app);
    assert!(app.error.is_some());
    assert_eq!(git(&remote, &["rev-parse", name]).unwrap(), tip);
    app.error = None;
    git(&p, &["tag", "release", &tip]).unwrap();
    app.refresh(false);
    app.form(Action::DeleteTag, Some(name));
    click_label(&mut app, &ctx, "Delete");
    wait_for_job(&mut app);
    click_label(&mut app, &ctx, "Delete all");
    wait_for_job(&mut app);
    assert!(app.error.is_none());
    assert!(git(&remote, &["show-ref", "--verify", name]).is_err());
}

#[test]
fn worktree_creation_offers_to_open_it_and_only_dirty_removal_needs_force() {
    let tmp = temp();
    let p = tmp.path().join("work");
    let linked = tmp.path().join("linked");
    fs::create_dir(&p).unwrap();
    init(&p);
    change(&p, "f", "one", "First");
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(p.clone()), Some(tmp.path().join("frame.png")));
    click_label(&mut app, &ctx, "WORKTREES");
    let path = linked.to_str().unwrap();
    app.submit(form(Action::Worktree, &[path, "HEAD", "topic"]));
    wait_for_job(&mut app);
    click_label(&mut app, &ctx, "Open in New Tab");
    assert_eq!(app.repo.root, linked.canonicalize().unwrap());
    assert!(app.repo.worktrees.contains(&app.repo.root));
    app.open(&p, workspace::OpenIn::CurrentTab);
    let rows = frame(&mut app, &ctx, vec![egui::Event::PointerGone]);
    let side = egui::containers::panel::PanelState::load(&ctx, "references".into())
        .unwrap()
        .rect;
    let has_fill = |at, color| {
        rows.shapes.iter().any(|s| match &s.shape {
            egui::Shape::Rect(r) => r.fill == color && r.rect.contains(at),
            _ => false,
        })
    };
    for (name, current) in [
        ("main", true),
        ("work", true),
        ("topic", false),
        ("linked", false),
    ] {
        let label = label_position(&rows, side, name);
        let checkbox = egui::pos2(side.left() + 8., label.y);
        assert_eq!(
            has_fill(label, ctx.style().visuals.selection.bg_fill),
            current,
            "{name}"
        );
        assert_eq!(has_fill(checkbox, paint::GREEN), current, "{name}");
    }
    fs::write(linked.join("extra"), "keep me").unwrap();
    app.form(Action::RemoveWorktree, Some(path));
    wait_for_job(&mut app);
    click_label(&mut app, &ctx, "Cancel");
    assert_eq!(fs::read(linked.join("extra")).unwrap(), b"keep me");
    app.form(Action::RemoveWorktree, Some(path));
    wait_for_job(&mut app);
    click_label(&mut app, &ctx, "Force Remove Worktree");
    wait_for_job(&mut app);
    assert!(!linked.exists() && app.error.is_none());
    git(&p, &["worktree", "add", "--", path, "topic"]).unwrap();
    app.refresh(false);
    app.form(Action::RemoveWorktree, Some(path));
    wait_for_job(&mut app);
    assert!(app.dialog.is_none() && !linked.exists());

    for metadata in [tmp.path().join("metadata.git"), tmp.path().join(".git")] {
        git(
            &p,
            &["init", "--separate-git-dir", metadata.to_str().unwrap()],
        )
        .unwrap();
        app.refresh(false);
        assert_eq!(app.repo.worktrees, [app.repo.root.clone()]);
    }
}

#[test]
fn hard_reset_undo_recovers_staged_and_unstaged_content_and_redo_offers_to_stash() {
    let tmp = temp();
    let p = tmp.path();
    init(p);
    change(p, "file", "one", "First");
    let base = git(p, &["rev-parse", "HEAD"]).unwrap();
    change(p, "file", "two", "Second");
    let tip = git(p, &["rev-parse", "HEAD"]).unwrap();
    fs::write(p.join("file"), "staged").unwrap();
    git(p, &["add", "file"]).unwrap();
    fs::write(p.join("file"), "working").unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(p.into()), Some(p.join("frame.png")));
    let mut reset = form(Action::Reset, &[&base, &tip, "main"]);
    reset.mode = 2;
    app.submit(reset);
    wait_for_job(&mut app);
    assert!(app.dialog.is_none() && app.error.is_none());
    assert_eq!(fs::read(p.join("file")).unwrap(), b"one");
    app.undo_redo(false);
    wait_for_job(&mut app);
    assert_eq!(git(p, &["rev-parse", "HEAD"]).unwrap(), tip);
    assert_eq!(git(p, &["show", ":file"]).unwrap(), "staged");
    assert_eq!(fs::read(p.join("file")).unwrap(), b"working");
    app.undo_redo(true);
    click_label(&mut app, &ctx, "Cancel");
    assert_eq!(fs::read(p.join("file")).unwrap(), b"working");
    app.undo_redo(true);
    click_label(&mut app, &ctx, "Yes, Stash Changes");
    wait_for_job(&mut app);
    assert_eq!(app.repo.head, base);
    assert_eq!(git(p, &["show", "stash@{0}:file"]).unwrap(), "working");
    assert_eq!(git(p, &["show", "stash@{0}^2:file"]).unwrap(), "staged");
}

#[test]
fn resetting_dirty_submodules_and_cloning_them_requires_an_explicit_choice() {
    let tmp = temp();
    let owner = tmp.path().join("owner");
    let source = tmp.path().join("module-source");
    let cloned = tmp.path().join("clone");
    for path in [&owner, &source] {
        fs::create_dir(path).unwrap();
        init(path);
    }
    change(&source, "nested", "original", "Module");
    action(
        &owner,
        Action::Submodule,
        &[source.to_str().unwrap(), "lib"],
    )
    .unwrap();
    git(&owner, &["commit", "-m", "Track submodule"]).unwrap();
    let file = owner.join("lib/nested");
    fs::write(&file, "uncommitted").unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(
        &ctx,
        Some(owner.clone()),
        Some(tmp.path().join("frame.png")),
    );
    app.ask_discard_all();
    click_label(&mut app, &ctx, "Reset All");
    click_label(&mut app, &ctx, "Cancel");
    assert_eq!(fs::read(&file).unwrap(), b"uncommitted");
    app.ask_discard_all();
    click_label(&mut app, &ctx, "Reset All");
    click_label(&mut app, &ctx, "Continue");
    wait_for_job(&mut app);
    assert!(app.error.is_none());
    assert_eq!(fs::read(&file).unwrap(), b"original");
    app.submit(form(
        Action::Clone,
        &[owner.to_str().unwrap(), cloned.to_str().unwrap()],
    ));
    wait_for_job(&mut app);
    assert_eq!(app.repo.root, cloned);
    click_label(&mut app, &ctx, "No");
    assert!(!cloned.join("lib/.git").exists());
}

#[test]
fn a_rejected_push_requires_separate_consent_if_the_remote_changes_again() {
    let tmp = temp();
    let local = tmp.path().join("work");
    let server = tmp.path().join("remote.git");
    fs::create_dir(&local).unwrap();
    init(&local);
    git(tmp.path(), &["init", "--bare", server.to_str().unwrap()]).unwrap();
    change(&local, "base", "1", "Base");
    git(
        &local,
        &["remote", "add", "origin", server.to_str().unwrap()],
    )
    .unwrap();
    git(&local, &["push", "-u", "origin", "main"]).unwrap();
    git(&local, &["switch", "-c", "peer"]).unwrap();
    change(&local, "peer", "1", "Published");
    git(&local, &["push", "origin", "peer:main"]).unwrap();
    let published = git(&local, &["rev-parse", "HEAD"]).unwrap();
    change(&local, "peer", "2", "Published later");
    let later = git(&local, &["rev-parse", "HEAD"]).unwrap();
    git(&local, &["push", "origin", "peer:peer"]).unwrap();
    git(&local, &["switch", "main"]).unwrap();
    change(&local, "local", "x", "Local");
    let tip = git(&local, &["rev-parse", "HEAD"]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(local), Some(tmp.path().join("frame.png")));
    app.transfer(Action::Push);
    wait_for_job(&mut app);
    click_label(&mut app, &ctx, "Force Push");
    click_label(&mut app, &ctx, "Cancel");
    assert_eq!(git(&server, &["rev-parse", "main"]).unwrap(), published);
    app.transfer(Action::Push);
    wait_for_job(&mut app);
    click_label(&mut app, &ctx, "Pull");
    click_label(&mut app, &ctx, "Cancel");
    assert_eq!(app.repo.head, tip);
    app.transfer(Action::Push);
    wait_for_job(&mut app);
    click_label(&mut app, &ctx, "Force Push");
    git(
        &server,
        &["update-ref", "refs/heads/main", &later, &published],
    )
    .unwrap();
    click_label(&mut app, &ctx, "Force Push");
    wait_for_job(&mut app);
    assert_eq!(git(&server, &["rev-parse", "main"]).unwrap(), later);
    click_label(&mut app, &ctx, "Force Push Anyway");
    click_label(&mut app, &ctx, "Cancel");
    assert_eq!(git(&server, &["rev-parse", "main"]).unwrap(), later);
    app.transfer(Action::Push);
    wait_for_job(&mut app);
    click_label(&mut app, &ctx, "Force Push");
    click_label(&mut app, &ctx, "Force Push");
    wait_for_job(&mut app);
    click_label(&mut app, &ctx, "Force Push Anyway");
    click_label(&mut app, &ctx, "Force Push");
    wait_for_job(&mut app);
    assert!(app.error.is_none());
    assert_eq!(git(&server, &["rev-parse", "main"]).unwrap(), tip);
}

#[test]
fn ignore_prompt_leaves_the_working_file_and_only_untracks_on_request() {
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "tracked", "base", "First");
    fs::write(root.join("tracked"), "my changes").unwrap();
    fs::write(root.join("new"), "temp").unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("frame.png")));
    app.submit(form(Action::Ignore, &["/new", "new"]));
    click_label(&mut app, &ctx, "Cancel");
    assert!(!root.join(".gitignore").exists());
    app.submit(form(Action::Ignore, &["/new", "new"]));
    click_label(&mut app, &ctx, "Ignore");
    wait_for_job(&mut app);
    assert_eq!(fs::read(root.join(".gitignore")).unwrap(), b"/new\n");
    assert_eq!(fs::read(root.join("new")).unwrap(), b"temp");
    app.submit(form(Action::Ignore, &["/tracked", "tracked"]));
    click_label(&mut app, &ctx, "Ignore and Stop Tracking");
    wait_for_job(&mut app);
    assert!(app.error.is_none());
    assert_eq!(fs::read(root.join("tracked")).unwrap(), b"my changes");
    assert_eq!(git(root, &["ls-files", "--", "tracked"]).unwrap(), "");
}

#[test]
fn remote_checkout_in_another_worktree_names_and_opens_that_worktree() {
    let tmp = temp();
    let main = tmp.path().join("repo");
    let linked = tmp.path().join("linked");
    fs::create_dir(&main).unwrap();
    init(&main);
    change(&main, "f", "base", "Base");
    git(
        &main,
        &["worktree", "add", "-b", "topic", linked.to_str().unwrap()],
    )
    .unwrap();
    change(&main, "f", "remote", "Remote");
    git(&main, &["remote", "add", "origin", "../offline"]).unwrap();
    git(&main, &["update-ref", "refs/remotes/origin/topic", "HEAD"]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(main.clone()), Some(tmp.path().join("frame.png")));
    app.form(Action::Checkout, Some("refs/remotes/origin/topic"));
    click_label(&mut app, &ctx, "Cancel");
    assert_eq!(app.repo.root, main);
    assert_eq!(fs::read(linked.join("f")).unwrap(), b"base");
    app.form(Action::Checkout, Some("refs/remotes/origin/topic"));
    click_label(&mut app, &ctx, "Open Worktree and reset Local to Here");
    wait_for_job(&mut app);
    assert!(app.error.is_none());
    assert_eq!(app.repo.root, linked);
    assert_eq!(fs::read(linked.join("f")).unwrap(), b"remote");
    assert_eq!(git(&main, &["branch", "--show-current"]).unwrap(), "main");
}

#[test]
fn original_shortcuts_stage_files_navigate_history_and_respect_text_focus() {
    use egui::{Key, Modifiers as M};
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "first.txt", "one\n", "first");
    let first = git(root, &["rev-parse", "HEAD"]).unwrap();
    change(root, "second.txt", "two\n", "second");
    let tip = git(root, &["rev-parse", "HEAD"]).unwrap();
    fs::write(root.join("first.txt"), "modified\n").unwrap();
    fs::write(root.join("new.txt"), "new\n").unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("preview.png")));
    frame(&mut app, &ctx, vec![]);
    let cs = M::COMMAND | M::SHIFT;
    press_with_modifiers(&mut app, &ctx, Key::S, cs | M::ALT);
    assert!(git(root, &["diff", "--cached", "--name-only"])
        .unwrap()
        .is_empty());
    press_with_modifiers(&mut app, &ctx, Key::S, cs);
    assert_eq!(
        git(root, &["diff", "--cached", "--name-only"]).unwrap(),
        "first.txt\nnew.txt"
    );
    press_with_modifiers(&mut app, &ctx, Key::U, cs);
    assert!(git(root, &["diff", "--cached", "--name-only"])
        .unwrap()
        .is_empty());
    press_with_modifiers(&mut app, &ctx, Key::M, cs);
    frame(&mut app, &ctx, vec![egui::Event::Text("my draft".into())]);
    press_with_modifiers(&mut app, &ctx, Key::S, cs);
    assert_eq!(
        git(root, &["diff", "--cached", "--name-only"]).unwrap(),
        "first.txt\nnew.txt"
    );
    assert_eq!(app.draft.title, "my draft");
    press_with_modifiers(&mut app, &ctx, Key::U, cs);
    ctx.memory_mut(|m| m.surrender_focus("commit-summary".into()));
    app.select(&tip);
    press(&mut app, &ctx, Key::J);
    assert_eq!(app.selected, first);
    press(&mut app, &ctx, Key::K);
    assert_eq!(app.selected, tip);
    press_with_modifiers(&mut app, &ctx, Key::J, M::SHIFT);
    assert_eq!(app.selected, first);
    assert!(app.multi.is_none());
    press_with_modifiers(&mut app, &ctx, Key::K, M::SHIFT);
    assert_eq!(app.selected, tip);
    press(&mut app, &ctx, Key::L);
    assert!(matches!(app.view, workspace::View::Diff(_)));
    press(&mut app, &ctx, Key::H);
    assert!(matches!(app.view, workspace::View::Graph));
    press_with_modifiers(&mut app, &ctx, Key::F, M::COMMAND | M::ALT);
    frame(&mut app, &ctx, vec![egui::Event::Text("jsk".into())]);
    press(&mut app, &ctx, Key::J);
    assert_eq!(app.refs_filter, "jsk");
    assert_eq!(app.selected, tip);
    press_with_modifiers(&mut app, &ctx, Key::S, cs);
    assert!(git(root, &["diff", "--cached", "--name-only"])
        .unwrap()
        .is_empty());
    press_with_modifiers(&mut app, &ctx, Key::H, cs);
    frame(&mut app, &ctx, vec![egui::Event::Text("second".into())]);
    press(&mut app, &ctx, Key::Enter);
    assert!(matches!(app.view, workspace::View::FileHistory(_)));
    let view = frame(&mut app, &ctx, vec![]);
    assert!(find_label(&view, egui::Rect::EVERYTHING, "File History: second.txt").is_some());
    assert!(find_label(&view, egui::Rect::EVERYTHING, "second").is_some());
}

#[test]
fn tab_and_palette_shortcuts_work_from_an_empty_window_and_preserve_drafts() {
    use egui::{Key, Modifiers as M};
    use workspace::{Dialog, OpenIn};
    let tmp = temp();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, None, Some(tmp.path().join("preview.png")));
    let cs = M::COMMAND | M::SHIFT;
    press_with_modifiers(&mut app, &ctx, Key::Slash, M::COMMAND);
    assert!(matches!(app.dialog, Some(Dialog::Help)));
    press_with_modifiers(&mut app, &ctx, Key::Slash, M::COMMAND);
    assert!(app.dialog.is_none());
    press_with_modifiers(&mut app, &ctx, Key::T, M::COMMAND);
    assert!(matches!(app.dialog, Some(Dialog::Library { .. })));
    press(&mut app, &ctx, Key::Escape);
    let dirs = ["one", "two", "three"].map(|name| {
        let root = tmp.path().join(name);
        fs::create_dir(&root).unwrap();
        init(&root);
        app.open(&root, OpenIn::NewTab);
        root.canonicalize().unwrap()
    });
    app.draft.title = "keep my draft".into();
    press_with_modifiers(&mut app, &ctx, Key::Num1, M::COMMAND);
    assert_eq!(app.repo.root, dirs[0]);
    press_with_modifiers(&mut app, &ctx, Key::Tab, M::CTRL);
    assert_eq!(app.repo.root, dirs[1]);
    press_with_modifiers(&mut app, &ctx, Key::Tab, M::CTRL | M::SHIFT);
    assert_eq!(app.repo.root, dirs[0]);
    press_with_modifiers(&mut app, &ctx, Key::Num3, M::COMMAND);
    assert_eq!(app.draft.title, "keep my draft");
    press_with_modifiers(&mut app, &ctx, Key::W, M::COMMAND);
    assert_eq!(app.prefs.tabs.len(), 2);
    press_with_modifiers(&mut app, &ctx, Key::T, cs);
    assert_eq!(app.repo.root, dirs[2]);
    assert_eq!(app.draft.title, "keep my draft");
    press_with_modifiers(&mut app, &ctx, Key::P, M::COMMAND);
    frame(&mut app, &ctx, vec![egui::Event::Text("remote".into())]);
    press(&mut app, &ctx, Key::ArrowDown);
    press(&mut app, &ctx, Key::Enter);
    assert!(
        matches!(app.dialog, Some(Dialog::Form(ref form)) if form.action == Action::EditRemote),
        "a selected palette action opens"
    );
}

#[test]
fn rebase_shortcuts_change_the_selected_step_and_editor_save_checks_disk_changes() {
    use egui::{Key, Modifiers as M};
    use workspace::Dialog;
    let tmp = temp();
    let root = tmp.path();
    init(root);
    change(root, "file", "one", "first");
    change(root, "file", "two", "second");
    let tip = git(root, &["rev-parse", "HEAD"]).unwrap();
    let ctx = egui::Context::default();
    let mut app = Workspace::new(&ctx, Some(root.into()), Some(root.join("preview.png")));
    app.dialog = Some(Dialog::Plan(rebase::Plan::load(root, None).unwrap(), 0));
    frame(&mut app, &ctx, vec![]);
    press(&mut app, &ctx, Key::J);
    press(&mut app, &ctx, Key::D);
    assert!(
        matches!(&app.dialog, Some(Dialog::Plan(p, 1)) if p.rows[1].op == "drop" && p.rows[0].op == "pick")
    );
    press_with_modifiers(&mut app, &ctx, Key::ArrowUp, M::COMMAND);
    press(&mut app, &ctx, Key::R);
    assert!(
        matches!(&app.dialog, Some(Dialog::Plan(p, 0)) if p.rows[0].op == "reword" && p.rows[0].id == tip)
    );
    press(&mut app, &ctx, Key::Escape);
    assert_eq!(git(root, &["rev-parse", "HEAD"]).unwrap(), tip);
    app.edit_file("file".into());
    if let Some(Dialog::EditFile(e)) = &mut app.dialog {
        e.text = "draft".into();
    }
    fs::write(root.join("file"), "external edit").unwrap();
    press_with_modifiers(&mut app, &ctx, Key::S, M::COMMAND);
    assert!(matches!(&app.dialog, Some(Dialog::EditFile(e)) if e.confirmation.is_some()));
    assert_eq!(
        fs::read_to_string(root.join("file")).unwrap(),
        "external edit"
    );
}
