mod hosting;

use crate::{
    git::{Commit, Repo},
    paint,
};
use eframe::egui::{
    self, pos2, Color32, ColorImage, Painter, Pos2, Rect, TextureHandle, TextureId, TextureOptions,
};
pub use hosting::Remote;
use hosting::{Connection, Forge, Lookup};
use image::{DynamicImage, ImageFormat, ImageReader};
use std::{
    collections::HashMap,
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, SyncSender},
    time::{Duration, Instant},
};

const RETRY: Duration = Duration::from_secs(300);
const REFRESH: Duration = Duration::from_secs(24 * 3600);

fn hash(bytes: impl Iterator<Item = u8>) -> u64 {
    bytes.fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}

struct Picture {
    texture: Option<TextureHandle>,
    path: PathBuf,
    next: Option<Instant>,
    loading: Option<Receiver<Fetched>>,
}

struct Fetched {
    image: Option<ColorImage>,
    forge: Option<Forge>,
}

struct Request {
    remote: Remote,
    lookup: Lookup,
    path: PathBuf,
    result: mpsc::Sender<Fetched>,
    ctx: egui::Context,
}

fn pixels(photo: DynamicImage) -> ColorImage {
    let rgba = photo.into_rgba8();
    ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], &rgba)
}

fn thumbnail(bytes: &[u8]) -> Option<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    #[cfg(target_os = "macos")]
    if matches!(reader.format(), Some(ImageFormat::Gif | ImageFormat::WebP)) {
        // Use the system codecs for the first frame of an animated profile picture.
        let dir = tempfile::tempdir().ok()?;
        let input = dir.path().join("portrait");
        let output = dir.path().join("thumbnail.png");
        fs::write(&input, bytes).ok()?;
        let info = std::process::Command::new("/usr/bin/sips")
            .args(["-g", "pixelWidth", "-g", "pixelHeight"])
            .arg(&input)
            .output()
            .ok()?;
        let info = std::str::from_utf8(&info.stdout).ok()?;
        for field in ["pixelWidth: ", "pixelHeight: "] {
            let size: u32 = info
                .lines()
                .find_map(|line| line.trim().strip_prefix(field))?
                .parse()
                .ok()?;
            if !(1..=4096).contains(&size) {
                return None;
            }
        }
        let converted = std::process::Command::new("/usr/bin/sips")
            .args(["-s", "format", "png", "-Z", "96"])
            .arg(input)
            .arg("--out")
            .arg(&output)
            .output()
            .ok()?;
        if !converted.status.success() {
            return None;
        }
        return Some(image::open(output).ok()?.resize_to_fill(
            96,
            96,
            image::imageops::FilterType::Triangle,
        ));
    }
    Some(
        reader
            .decode()
            .ok()?
            .resize_to_fill(96, 96, image::imageops::FilterType::Triangle),
    )
}

fn save_photo(path: &Path, photo: &DynamicImage) -> Option<()> {
    let dir = path.parent()?;
    fs::create_dir_all(dir).ok()?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).ok()?;
    photo.write_to(&mut tmp, ImageFormat::Png).ok()?;
    tmp.persist(path).ok()?;
    Some(())
}

fn worker() -> SyncSender<Request> {
    let (tx, rx) = mpsc::sync_channel::<Request>(64);
    std::thread::spawn(move || {
        let mut hosts = HashMap::new();
        for request in rx {
            let connection = hosts
                .entry(request.remote.key)
                .or_insert_with(|| Connection::new(request.remote));
            let image = connection.photo(&request.lookup);
            if let Some(photo) = &image {
                save_photo(&request.path, photo);
            }
            let _ = request.result.send(Fetched {
                image: image.map(pixels),
                forge: connection.forge(),
            });
            request.ctx.request_repaint();
        }
    });
    tx
}

#[derive(Clone, Copy, Eq, PartialEq, Hash)]
enum Face {
    Author(u64),
    Owner,
}

pub struct Avatars {
    directory: PathBuf,
    textures: HashMap<(Option<u64>, Face), Picture>,
    forges: HashMap<u64, Forge>,
    requests: Option<SyncSender<Request>>,
}

impl Avatars {
    pub fn loading(&self) -> bool {
        self.textures.values().any(|photo| photo.loading.is_some())
    }

    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            textures: HashMap::new(),
            forges: HashMap::new(),
            requests: None,
        }
    }

    fn key(name: &str, email: &str) -> u64 {
        let email = email.trim();
        let identity = if email.is_empty() { name.trim() } else { email };
        // Keep the existing on-disk names for locally supplied portraits.
        hash(identity.bytes().map(|b| b.to_ascii_lowercase()))
    }

    fn texture(
        &mut self,
        ctx: &egui::Context,
        remote: Option<&Remote>,
        author: Option<(&str, &str)>,
        commit: impl FnOnce() -> Option<String>,
    ) -> Option<TextureId> {
        let face = author.map_or(Face::Owner, |(name, email)| {
            Face::Author(Self::key(name, email))
        });
        let picture = self
            .textures
            .entry((remote.map(|r| r.key), face))
            .or_insert_with(|| {
                let filename = match face {
                    Face::Author(key) => format!("{key:016x}.png"),
                    Face::Owner => "owner.png".into(),
                };
                let local = author.and_then(|_| image::open(self.directory.join(&filename)).ok());
                let path = remote
                    .map(|r| {
                        self.directory
                            .join(format!("{:016x}", r.key))
                            .join(&filename)
                    })
                    .unwrap_or_default();
                let cached = if local.is_none() && remote.is_some() {
                    image::open(&path).ok()
                } else {
                    None
                };
                let next = (remote.is_some()
                    && local.is_none()
                    && author.is_none_or(|(_, e)| !e.trim().is_empty()))
                .then(|| {
                    let age = cached
                        .as_ref()
                        .and_then(|_| fs::metadata(&path).ok()?.modified().ok()?.elapsed().ok());
                    Instant::now() + age.map_or(Duration::ZERO, |age| REFRESH.saturating_sub(age))
                });
                let texture = local
                    .or(cached)
                    .map(|photo| ctx.load_texture("avatar", pixels(photo), TextureOptions::LINEAR));
                Picture {
                    texture,
                    path,
                    next,
                    loading: None,
                }
            });
        if let Some(rx) = &picture.loading {
            let image = rx.try_recv().map(|fetched| {
                if let (Some(remote), Some(forge)) = (remote, fetched.forge) {
                    self.forges.insert(remote.key, forge);
                }
                fetched.image
            });
            match image {
                Ok(Some(photo)) => {
                    picture.texture =
                        Some(ctx.load_texture("avatar", photo, TextureOptions::LINEAR));
                    picture.next = Some(Instant::now() + REFRESH);
                    picture.loading = None;
                }
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => {
                    picture.next = Some(Instant::now() + RETRY);
                    picture.loading = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(remote) =
            remote.filter(|_| picture.next.is_some_and(|time| time <= Instant::now()))
        {
            let (result, rx) = mpsc::channel();
            let lookup = author.map_or(Lookup::Owner, |(_, email)| Lookup::Author {
                email: email.trim().to_owned(),
                commit: commit(),
            });
            let request = Request {
                remote: remote.clone(),
                lookup,
                path: picture.path.clone(),
                result,
                ctx: ctx.clone(),
            };
            if self
                .requests
                .get_or_insert_with(worker)
                .try_send(request)
                .is_ok()
            {
                picture.loading = Some(rx);
                picture.next = None;
            } else {
                picture.next = Some(Instant::now() + Duration::from_secs(1));
            }
        }
        picture.texture.as_ref().map(TextureHandle::id)
    }

    pub fn paint(
        &mut self,
        painter: &Painter,
        rect: Rect,
        radius: u8,
        repo: &Repo,
        commit: Option<&Commit>,
    ) {
        let (name, email) = commit.map_or((&repo.identity.name, &repo.identity.email), |c| {
            (&c.author, &c.email)
        });
        let remote = repo.avatar_remotes.first().map(|(_, r)| r);
        let texture = self.texture(painter.ctx(), remote, Some((name, email)), || {
            commit
                .or_else(|| {
                    repo.commits
                        .iter()
                        .find(|c| c.email.eq_ignore_ascii_case(email))
                })
                .filter(|c| c.stash.is_none())
                .map(|c| c.id.clone())
        });
        draw(painter, rect, radius, texture, name, email);
    }

    pub fn paint_owner(
        &mut self,
        painter: &Painter,
        at: Pos2,
        size: f32,
        remote: Option<&Remote>,
    ) -> bool {
        let Some(remote) = remote else {
            return false;
        };
        let texture = self.texture(painter.ctx(), Some(remote), None, || None);
        draw(
            painter,
            Rect::from_center_size(at, egui::Vec2::splat(size)),
            1,
            texture,
            &remote.owner(),
            "",
        );
        true
    }

    pub fn paint_branch_remote(
        &mut self,
        painter: &Painter,
        at: Pos2,
        size: f32,
        remote: Option<&Remote>,
        ink: Color32,
    ) {
        if let Some(id) = remote.and_then(|r| self.texture(painter.ctx(), Some(r), None, || None)) {
            draw_photo(
                painter,
                Rect::from_center_size(at, egui::Vec2::splat(size)),
                1,
                id,
            );
            return;
        }
        let forge = remote.and_then(|r| {
            self.forges
                .get(&r.key)
                .copied()
                .or_else(|| r.public_api().map(|(kind, _)| kind))
        });
        let icon = match forge {
            Some(Forge::GitHub) => "github",
            Some(Forge::GitLab) => "gitlab",
            Some(Forge::BitbucketCloud | Forge::BitbucketServer) => "bitbucket",
            None => "remote",
        };
        paint::glyph(painter, at, icon, size, ink);
    }
}

fn initials(name: &str, email: &str) -> String {
    let name = name.trim();
    let from_email = name.is_empty();
    let source = if from_email {
        email.split(['@', '+']).next().unwrap_or_default()
    } else {
        name
    };
    let mut letters = source
        .split(|c: char| c.is_whitespace() || from_email && matches!(c, '.' | '-' | '_'))
        .filter_map(|word| word.chars().find(|c| c.is_alphanumeric()));
    let first = letters.next().unwrap_or('?');
    std::iter::once(first)
        .chain(letters.next_back())
        .map(|c| c.to_uppercase().next().unwrap_or(c))
        .collect()
}

fn draw_photo(painter: &Painter, rect: Rect, radius: u8, id: TextureId) {
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
    painter.add(egui::epaint::RectShape::filled(rect, radius, Color32::WHITE).with_texture(id, uv));
}

fn draw(
    painter: &Painter,
    rect: Rect,
    radius: u8,
    photo: Option<TextureId>,
    name: &str,
    email: &str,
) {
    if let Some(id) = photo {
        draw_photo(painter, rect, radius, id);
        return;
    }

    let hue = (Avatars::key(name, email) % 360) as f32 / 360.;
    let background = egui::ecolor::Hsva::new(hue, 0.8, 0.18, 1.);
    painter.rect_filled(rect, radius, background);
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        initials(name, email),
        paint::bold_font(rect.height() * 0.48),
        Color32::WHITE,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_use_the_display_name_then_the_email_local_part() {
        assert_eq!(
            initials("  алла  Игоревна\tМиронова ", "a@example.org"),
            "АМ"
        );
        assert_eq!(initials("yummy", "x@example.org"), "Y");
        assert_eq!(initials(" ", "алекс.ли+git@example.org"), "АЛ");
        assert_eq!(initials("", ""), "?");
    }

    #[test]
    fn branch_badges_use_the_detected_host_until_an_owner_photo_is_available() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        paint::configure(&ctx);
        let mut avatars = Avatars::new(dir.path().into());
        let (tx, requests) = mpsc::sync_channel(8);
        avatars.requests = Some(tx);
        let at = pos2(20., 20.);
        let badge = |avatars: &mut Avatars, remote: &Remote| {
            ctx.run(Default::default(), |ctx| {
                avatars.paint_branch_remote(
                    &ctx.debug_painter(),
                    at,
                    13.,
                    Some(remote),
                    Color32::WHITE,
                );
            })
            .shapes
        };
        let icon = |symbol| {
            ctx.run(Default::default(), |ctx| {
                paint::glyph(&ctx.debug_painter(), at, symbol, 13., Color32::WHITE);
            })
            .shapes
        };
        for (url, symbol) in [
            ("git@ssh.github.com:team/repo", "github"),
            ("https://gitlab.com/group/sub/repo.git", "gitlab"),
            (
                "ssh://git@altssh.bitbucket.org:443/team/repo.git",
                "bitbucket",
            ),
        ] {
            let remote = Remote::parse(url).unwrap();
            assert_eq!(badge(&mut avatars, &remote), icon(symbol));
            let request = requests.try_recv().unwrap();
            request
                .result
                .send(Fetched {
                    image: Some(ColorImage::new([2, 2], Color32::RED)),
                    forge: None,
                })
                .unwrap();
            let painted = badge(&mut avatars, &remote);
            assert!(painted
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.brush.is_some())));
        }
        let remote = Remote::parse("https://forge.example/scm/team/repo").unwrap();
        assert_eq!(badge(&mut avatars, &remote), icon("remote"));
        let request = requests.try_recv().unwrap();
        request
            .result
            .send(Fetched {
                image: None,
                forge: Some(Forge::BitbucketServer),
            })
            .unwrap();
        assert_eq!(badge(&mut avatars, &remote), icon("bitbucket"));
    }

    #[test]
    fn one_download_updates_every_copy_and_persists_only_for_that_remote() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut avatars = Avatars::new(dir.path().into());
        let (tx, requests) = mpsc::sync_channel(8);
        avatars.requests = Some(tx);
        let first = Remote::parse("git@forge.example:owner/r.git").unwrap();
        let second = Remote::parse("git@another.example:owner/r.git").unwrap();
        let who = Some(("Anna Belova", "anna@example.invalid"));
        let paint = |avatars: &mut Avatars, remote: &Remote| {
            avatars.texture(&ctx, Some(remote), who, || Some("abc".into()))
        };
        let fallback = paint(&mut avatars, &first);
        assert!(fallback.is_none());
        assert_eq!(fallback, paint(&mut avatars, &first));
        let job = requests.try_recv().unwrap();
        assert!(requests.try_recv().is_err());
        assert!(thumbnail(b"<html>Sign in</html>").is_none());
        let photo = thumbnail(include_bytes!("../resources/icon.png")).unwrap();
        assert_eq!((photo.width(), photo.height()), (96, 96));
        save_photo(&job.path, &photo).unwrap();
        job.result
            .send(Fetched {
                image: Some(pixels(photo)),
                forge: None,
            })
            .unwrap();
        // A late answer for an old tab must not paint its author in the current tab.
        let other = paint(&mut avatars, &second);
        let other_job = requests.try_recv().unwrap();
        assert_ne!(job.path, other_job.path);
        other_job
            .result
            .send(Fetched {
                image: None,
                forge: None,
            })
            .unwrap();
        assert_eq!(paint(&mut avatars, &second), other);
        assert_ne!(paint(&mut avatars, &first), fallback);
        assert!(requests.try_recv().is_err());
        let mut reopened = Avatars::new(dir.path().into());
        assert!(paint(&mut reopened, &first).is_some());
        assert!(
            reopened.requests.is_none(),
            "fresh disk cache works offline"
        );
    }
}
