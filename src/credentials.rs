mod pipe;

use crate::git;
use std::{
    cell::RefCell,
    env,
    fs::{self, File},
    io::{self, BufRead, Read, Write},
    path::PathBuf,
    process::Command,
};

pub(crate) struct Endpoint {
    exe: PathBuf,
    directory: PathBuf,
}

thread_local! {
    // Only the foreground Git worker installs this helper.
    static ENDPOINT: RefCell<Option<Endpoint>> = const { RefCell::new(None) };
}

impl Endpoint {
    pub fn install(self) {
        ENDPOINT.with(|slot| slot.replace(Some(self)));
    }
}

pub(super) fn configure(cmd: &mut Command) {
    ENDPOINT.with_borrow(|slot| {
        if let Some(endpoint) = slot {
            cmd.args([
                "-c",
                r#"credential.helper=!"$GITGUI_CREDENTIAL_EXE" --credential-helper"#,
            ])
            .env("GITGUI_CREDENTIAL_EXE", &endpoint.exe)
            .env("GITGUI_CREDENTIAL_DIR", &endpoint.directory);
        }
    });
}

pub(crate) struct Request {
    pub origin: String,
    pub username: String,
    pub password: String,
    pub focus: bool,
    reply: File,
}

impl Request {
    pub fn ready(&self) -> bool {
        [&self.username, &self.password]
            .into_iter()
            .all(|s| !s.is_empty() && !s.contains(['\n', '\r', '\0']))
    }

    pub fn submit(&mut self) -> io::Result<()> {
        if !self.ready() {
            return Err(io::Error::other("Enter a username and password."));
        }
        write!(
            self.reply,
            "username={}\npassword={}\n\n",
            self.username, self.password
        )
    }
}

pub(crate) struct Session {
    owner: Option<File>,
    directory: tempfile::TempDir,
    pub active: Option<Request>,
}

impl Session {
    pub fn new() -> io::Result<(Self, Endpoint)> {
        let mut builder = tempfile::Builder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let directory = builder.prefix("gitgui-signin-").tempdir()?;
        let owner = File::create_new(directory.path().join("owner"))?;
        owner.lock()?;
        let endpoint = Endpoint {
            exe: git::callback_executable().map_err(io::Error::other)?,
            directory: directory.path().into(),
        };
        Ok((
            Self {
                owner: Some(owner),
                directory,
                active: None,
            },
            endpoint,
        ))
    }

    pub fn cancel(&mut self) {
        self.owner = None;
    }

    pub fn canceled(&self) -> bool {
        self.owner.is_none()
    }

    pub fn poll(&mut self) {
        if self.canceled() || self.active.is_some() {
            return;
        }
        let Ok(entries) = self.directory.path().read_dir() else {
            return;
        };
        self.active = entries.flatten().find_map(|entry| {
            let dir = entry.path();
            let pending = dir.join("pending");
            let (origin, username, pid) =
                serde_json::from_reader(File::open(&pending).ok()?).ok()?;
            let reply = pipe::writer(&dir, pid).ok()?;
            fs::remove_file(pending).ok()?;
            Some(Request {
                origin,
                username,
                password: String::new(),
                focus: true,
                reply,
            })
        });
    }
}

// Git calls helpers in order, supplying the destination and any username it already knows.
pub(crate) fn helper() -> io::Result<()> {
    let mut protocol = String::new();
    let mut host = String::new();
    let mut username = String::new();
    for line in io::stdin().lock().lines() {
        let line = line?;
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once('=') {
            match name {
                "protocol" => protocol = value.to_owned(),
                "host" => host = value.to_owned(),
                "username" => username = value.to_owned(),
                _ => {}
            }
        }
    }
    if protocol != "https" {
        return Ok(());
    }
    if host.is_empty()
        || host.contains(['/', '\\', '@', '?', '#'])
        || host.chars().any(char::is_control)
    {
        return Err(io::Error::other("Invalid HTTPS host."));
    }
    let origin = url::Url::parse(&format!("https://{host}"))
        .map_err(io::Error::other)?
        .origin()
        .ascii_serialization();
    let dir = env::var_os("GITGUI_CREDENTIAL_DIR")
        .ok_or_else(|| io::Error::other("Missing sign-in session."))?;
    let owner = File::open(PathBuf::from(&dir).join("owner"))?;
    // Cancel every waiting helper if the user cancels the job's sign-in or closes the app.
    std::thread::spawn(move || {
        let _ = owner.lock_shared();
        canceled();
        std::process::exit(0);
    });
    let request = tempfile::Builder::new()
        .prefix("request-")
        .rand_bytes(24)
        .tempdir_in(dir)?;
    let mut reply = pipe::reader(request.path(), || {
        let pending = tempfile::NamedTempFile::new_in(request.path())?;
        serde_json::to_writer(&pending, &(origin, username, std::process::id()))?;
        pending.persist(request.path().join("pending"))?;
        Ok(())
    })?;
    let mut answer = Vec::new();
    if let Err(e) = reply.read_to_end(&mut answer) {
        if e.kind() != io::ErrorKind::BrokenPipe {
            return Err(e);
        }
    }
    if answer.ends_with(b"\n\n") {
        io::stdout().lock().write_all(&answer)?;
    } else {
        canceled();
    }
    Ok(())
}

fn canceled() {
    eprintln!("HTTPS sign-in canceled.");
    println!("quit=true");
}
