mod stash;
pub use stash::{apply_stash, StashRestore};

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ffi::{OsStr, OsString},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

pub type Result<T> = std::result::Result<T, String>;
pub fn args(values: &[&str]) -> Vec<OsString> {
    values.iter().map(OsString::from).collect()
}
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}
pub fn callback_executable() -> Result<PathBuf> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // With an explicitly invoked glibc loader, /proc/self/exe points to ld-linux.
    #[cfg(target_os = "linux")]
    let exe = std::env::var_os("APPDIR")
        .and_then(|dir| std::fs::canonicalize(dir).ok())
        .filter(|dir| exe.starts_with(dir.join("usr/lib/glibc")))
        .map_or(exe, |dir| dir.join("AppRun"));
    #[cfg(test)]
    let exe = {
        let name = format!("{}{}", crate::APP_NAME, std::env::consts::EXE_SUFFIX);
        exe.ancestors()
            .skip(1)
            .map(|dir| dir.join(&name))
            .find(|bin| bin.is_file())
            .ok_or("Build GitGui before testing Git callbacks.")?
    };
    Ok(exe)
}
pub fn txt(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}
#[cfg(unix)]
pub fn os(bytes: &[u8]) -> OsString {
    use std::os::unix::ffi::OsStrExt;
    OsStr::from_bytes(bytes).to_owned()
}
#[cfg(not(unix))]
pub fn os(bytes: &[u8]) -> OsString {
    txt(bytes).into()
}

#[cfg(target_os = "macos")]
fn login_shell_path() -> Option<OsString> {
    use std::time::{Duration, Instant};

    let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/zsh".into());
    let file = tempfile::NamedTempFile::new().ok()?;
    // Shell startup files may print a greeting or start background jobs that keep pipes open.
    let mut child = Command::new(shell)
        .args(["-ilc", r#"/usr/bin/printenv PATH >> "$GITGUI_PATH_FILE""#])
        .env("GITGUI_PATH_FILE", file.path())
        .env("DISABLE_AUTO_UPDATE", "true")
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return None,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let path = std::fs::read(file.path()).ok()?;
    Some(os(path.strip_suffix(b"\n")?))
}

#[cfg(target_os = "macos")]
fn git_path() -> &'static OsString {
    static BIN_PATH: std::sync::OnceLock<OsString> = std::sync::OnceLock::new();
    BIN_PATH.get_or_init(|| {
        let inherited =
            std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin:/usr/sbin:/sbin".into());
        let mut dirs: Vec<_> = std::env::split_paths(&inherited).collect();
        if std::env::var_os("TERM").is_none_or(|term| term == "dumb") {
            if let Some(path) = login_shell_path() {
                // Keep the launcher's explicit tools ahead of Finder's system defaults.
                let system = dirs
                    .iter()
                    .position(|dir| dir == Path::new("/usr/bin") || dir == Path::new("/bin"))
                    .unwrap_or(dirs.len());
                let extra: Vec<_> = std::env::split_paths(&path)
                    .filter(|dir| dir.is_absolute() && !dirs.contains(dir))
                    .collect();
                dirs.splice(system..system, extra);
            }
        }
        for extra in [
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/Applications/GitKraken.app/Contents/Resources/app.asar.unpacked/git/libexec/git-core",
        ] {
            let dir = PathBuf::from(extra);
            if dir.is_dir() && !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
        std::env::join_paths(dirs).unwrap_or(inherited)
    })
}
pub fn command(root: &Path) -> Command {
    let mut c = Command::new("git");
    #[cfg(target_os = "macos")]
    c.env("PATH", git_path());
    c.current_dir(root)
        .args(["--no-pager", "-c", "color.ui=false"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EDITOR", "true")
        .env("GIT_PAGER", "cat")
        .env("LC_ALL", "C");
    crate::credentials::configure(&mut c);
    c
}
pub fn console_command(root: &Path) -> Command {
    let mut cmd = command(root);
    cmd.env("LC_ALL", "C.UTF-8");
    if std::env::var_os("NO_COLOR").is_none() {
        cmd.args(["-c", "color.ui=always"]);
    }
    cmd
}
pub fn finish(o: Output) -> Result<Vec<u8>> {
    if o.status.success() {
        Ok(o.stdout)
    } else {
        let stdout = txt(&o.stdout);
        let stderr = txt(&o.stderr);
        let status = o.status.to_string();
        Err([
            stdout.trim_end_matches(['\r', '\n']),
            stderr.trim_end_matches(['\r', '\n']),
            &status,
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n"))
    }
}

// Git itself can return 1 for any hook failure. Trace2 gives the hook's name and actual exit code.
fn hook_summary(trace: &Path) -> Option<String> {
    let events = BufReader::new(std::fs::File::open(trace).ok()?);
    let mut hooks = HashMap::new();
    let mut completed = Vec::new();
    for event in events
        .lines()
        .map_while(std::result::Result::ok)
        .filter_map(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
    {
        let (Some(session), Some(child)) = (event["sid"].as_str(), event["child_id"].as_u64())
        else {
            continue;
        };
        let key = (session.to_owned(), child);
        match event["event"].as_str() {
            Some("child_start") if event["child_class"] == "hook" => {
                if let Some(name) = event["hook_name"].as_str() {
                    hooks.insert(key, name.to_owned());
                }
            }
            Some("child_exit") => {
                if let (Some(name), Some(code)) = (hooks.remove(&key), event["code"].as_i64()) {
                    if code != 0 {
                        return Some(format!("{name}: Git hook exited with {code}"));
                    }
                    if !completed.contains(&name) {
                        completed.push(name);
                    }
                }
            }
            _ => {}
        }
    }
    (!completed.is_empty()).then(|| format!("Git hooks completed: {}", completed.join(", ")))
}

pub fn is_hook_failure(line: &str) -> bool {
    line.rsplit_once(": Git hook exited with ")
        .is_some_and(|(_, code)| code.parse::<i32>().is_ok())
}

pub fn execute<S: AsRef<OsStr>>(root: &Path, argv: &[S], input: Option<&[u8]>) -> Result<Vec<u8>> {
    run(command(root), argv, input, false)
}

pub fn console_output<S: AsRef<OsStr>>(
    root: &Path,
    argv: &[S],
    input: Option<&[u8]>,
) -> Result<String> {
    run(console_command(root), argv, input, true)
        .map(|bytes| txt(&bytes).trim_end_matches(['\r', '\n']).to_owned())
}

pub fn run<S: AsRef<OsStr>>(
    mut cmd: Command,
    argv: &[S],
    input: Option<&[u8]>,
    console: bool,
) -> Result<Vec<u8>> {
    cmd.args(argv);
    let trace = if std::env::var_os("GIT_TRACE2_EVENT").is_none()
        && (console
            || matches!(
                argv.first().and_then(|a| a.as_ref().to_str()),
                Some("commit" | "push")
            )) {
        tempfile::NamedTempFile::new().ok()
    } else {
        None
    };
    if let Some(file) = &trace {
        cmd.env("GIT_TRACE2_EVENT", file.path());
    }
    let result = run_process(cmd, input, console);
    if result.is_ok() && !console {
        return result;
    }
    let Some(summary) = trace.and_then(|file| hook_summary(file.path())) else {
        return result;
    };
    match result {
        Err(details) if is_hook_failure(&summary) => Err(format!("{summary}\n\n{details}")),
        Err(details) => Err(details),
        Ok(mut output) => {
            // A post-commit hook can fail after Git has already created the commit.
            if !output.is_empty() {
                output.push(b'\n');
            }
            output.extend_from_slice(summary.as_bytes());
            Ok(output)
        }
    }
}

pub fn run_process(mut cmd: Command, input: Option<&[u8]>, console: bool) -> Result<Vec<u8>> {
    // One pipe keeps stdout and stderr in write order for people. Git parsers need stdout alone.
    let combined = if console {
        let (reader, writer) = std::io::pipe().map_err(|e| e.to_string())?;
        cmd.stdout(writer.try_clone().map_err(|e| e.to_string())?)
            .stderr(writer);
        Some(reader)
    } else {
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        None
    };
    let mut child = cmd
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .spawn()
        .map_err(|e| format!("Could not start Git: {e}"))?;
    drop(cmd);
    std::thread::scope(|scope| {
        // Read while writing, since a large patch can fill either pipe.
        let writer = input
            .zip(child.stdin.take())
            .map(|(data, mut stdin)| scope.spawn(move || stdin.write_all(data)));
        let mut bytes = Vec::new();
        if let Some(mut reader) = combined {
            reader.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        }
        let mut output = child.wait_with_output().map_err(|e| e.to_string())?;
        if console {
            output.stdout = bytes;
        }
        if let Some(writer) = writer {
            let written = writer.join().map_err(|_| "Could not send data to Git")?;
            if output.status.success() {
                written.map_err(|e| e.to_string())?;
            }
        }
        finish(output)
    })
}
pub fn git(root: &Path, argv: &[&str]) -> Result<String> {
    execute(root, argv, None).map(|b| txt(&b).trim_end_matches(['\r', '\n']).to_string())
}
pub fn with_path(argv: &[&str], path: &Path) -> Vec<OsString> {
    let mut a = vec![OsString::from("--literal-pathspecs")];
    a.extend(args(argv));
    a.push("--".into());
    a.push(path.as_os_str().into());
    a
}
pub fn lines(root: &Path, argv: &[&str]) -> Vec<String> {
    git(root, argv)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}
fn output_path(root: &Path, argv: &[&str]) -> Result<PathBuf> {
    let mut b = execute(root, argv, None)?;
    if b.last() == Some(&b'\n') {
        b.pop();
    }
    if b.last() == Some(&b'\r') {
        b.pop();
    }
    Ok(PathBuf::from(os(&b)))
}
pub fn root_at(path: &Path) -> Result<PathBuf> {
    let root = output_path(path, &["rev-parse", "--show-toplevel"])
        .or_else(|_| output_path(path, &["rev-parse", "--absolute-git-dir"]))?;
    Ok(root.canonicalize().unwrap_or(root))
}
pub fn git_dir(root: &Path) -> Result<PathBuf> {
    output_path(root, &["rev-parse", "--absolute-git-dir"])
}
pub fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into()
}
pub fn short(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}
pub fn display_ref(value: &str) -> &str {
    if matches!(value.len(), 40 | 64) && value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return short(value);
    }
    value
        .strip_prefix("refs/heads/")
        .or_else(|| value.strip_prefix("refs/remotes/"))
        .or_else(|| value.strip_prefix("refs/tags/"))
        .unwrap_or(value)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub x: char,
    pub y: char,
    pub path: PathBuf,
    pub old: Option<PathBuf>,
}
impl Change {
    pub fn conflict(&self) -> bool {
        matches!(
            (self.x, self.y),
            ('U', _) | (_, 'U') | ('A', 'A') | ('D', 'D')
        )
    }
    pub fn staged(&self) -> bool {
        !matches!(self.x, ' ' | '?' | '!') && !self.conflict()
    }
    pub fn unstaged(&self) -> bool {
        self.y != ' ' && self.y != '!'
    }
    pub fn path_args(&self, argv: &[&str]) -> Vec<OsString> {
        let mut a = with_path(argv, &self.path);
        if let Some(old) = &self.old {
            a.push(old.as_os_str().into());
        }
        a
    }
}
pub fn parse_status(bytes: &[u8]) -> Vec<Change> {
    let mut fields = bytes.split(|b| *b == 0);
    let mut changes = Vec::new();
    while let Some(f) = fields.next() {
        if f.len() < 4 {
            continue;
        }
        let (x, y) = (f[0] as char, f[1] as char);
        let old = if matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') {
            fields.next().map(|s| PathBuf::from(os(s)))
        } else {
            None
        };
        changes.push(Change {
            x,
            y,
            path: PathBuf::from(os(&f[3..])),
            old,
        });
    }
    sort_changes(&mut changes);
    changes
}

pub fn sort_changes(changes: &mut [Change]) {
    // Keep each directory together, including names that differ only by case.
    changes.sort_by_cached_key(|f| {
        f.path
            .iter()
            .map(|part| (part.to_string_lossy().to_lowercase(), part.to_owned()))
            .collect::<Vec<_>>()
    });
}

pub fn discard_all(
    root: &Path,
    head: &str,
    branch: &str,
    shown: &[Change],
    modules: &[DirtySubmodule],
) -> Result<()> {
    let current = Repo::read(root, 1)?;
    if current.bare || current.head != head || current.branch != branch || current.changes != shown
    {
        return Err(
            "The working tree has changed. Review the files before discarding them.".into(),
        );
    }
    if shown.is_empty() {
        return Ok(());
    }
    discard_paths(&current, shown, modules)
}

fn discard_paths(current: &Repo, shown: &[Change], modules: &[DirtySubmodule]) -> Result<()> {
    let root = &current.root;
    let head = &current.head;
    let mut tracked = HashSet::new();
    let mut untracked = Vec::new();
    for f in shown {
        let path = root.join(&f.path);
        if path.symlink_metadata().is_ok_and(|m| m.is_dir()) && path.join(".git").exists() {
            let link = execute(root, &with_path(&["ls-files", "--stage"], &f.path), None)?;
            if !link.starts_with(b"160000 ")
                || !current.modules.contains(&f.path)
                || (!modules.iter().any(|m| m.repo.root == path)
                    && !git(&path, &["status", "--porcelain"])?.is_empty())
            {
                return Err(format!(
                    "Handle changes in the nested repository {} first.",
                    f.path.display()
                ));
            }
        }
        if f.x == '?' {
            untracked.push(f.path.as_os_str());
        } else {
            tracked.insert(f.path.as_path());
            tracked.extend(f.old.as_deref());
        }
    }
    if !tracked.is_empty() {
        protect_ignored(root, &tracked, "discarding changes")?;
        let source = if head.is_empty() {
            txt(&execute(
                root,
                &["hash-object", "-w", "-t", "tree", "--stdin"],
                Some(b""),
            )?)
            .trim()
            .to_owned()
        } else {
            head.to_owned()
        };
        discard_submodules(modules)?;
        restore_paths(root, &source, tracked, true)?;
    }
    discard_untracked(root, &untracked)
}

// Restoring a file can otherwise silently replace an ignored file or directory.
fn protect_ignored(root: &Path, tracked: &HashSet<&Path>, action: &str) -> Result<()> {
    let parents: HashSet<_> = tracked.iter().flat_map(|path| path.ancestors()).collect();
    let ignored = execute(
        root,
        &[
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
            "-z",
        ],
        None,
    )?;
    for name in ignored.split(|b| *b == 0).filter(|b| !b.is_empty()) {
        let path = PathBuf::from(os(name));
        if parents.contains(path.as_path()) || path.ancestors().any(|p| tracked.contains(p)) {
            return Err(format!(
                "Move the ignored path {} out of the way before {action}.",
                path.display()
            ));
        }
    }
    Ok(())
}

fn restore_paths<'a>(
    root: &Path,
    source: &str,
    paths: impl IntoIterator<Item = &'a Path>,
    staged: bool,
) -> Result<()> {
    let mut pathspecs = Vec::new();
    for path in paths {
        pathspecs.extend_from_slice(path.as_os_str().as_encoded_bytes());
        pathspecs.push(0);
    }
    if !pathspecs.is_empty() {
        let mut args = vec![
            "--literal-pathspecs",
            "restore",
            "--source",
            source,
            "--worktree",
        ];
        if staged {
            args.push("--staged");
        }
        args.extend(["--pathspec-from-file=-", "--pathspec-file-nul"]);
        execute(root, &args, Some(&pathspecs))?;
    }
    Ok(())
}

fn discard_untracked(root: &Path, untracked: &[&OsStr]) -> Result<()> {
    for paths in untracked.chunks(64) {
        // Restoring the index or .gitignore can reclassify a path. Only unlink confirmed files still outside the index.
        let mut query = args(&[
            "--literal-pathspecs",
            "ls-files",
            "--others",
            "--directory",
            "-z",
            "--",
        ]);
        query.extend(paths.iter().map(OsString::from));
        let remaining = execute(root, &query, None)?;
        for name in remaining.split(|b| *b == 0).filter(|s| !s.is_empty()) {
            let name = os(name);
            if paths.contains(&name.as_os_str()) {
                if let Err(e) = std::fs::remove_file(root.join(&name)) {
                    if e.kind() != std::io::ErrorKind::NotFound {
                        return Err(format!(
                            "Could not discard {}: {e}",
                            Path::new(&name).display()
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}
pub struct DirtySubmodule {
    repo: Repo,
    children: Vec<DirtySubmodule>,
}
pub fn discard_submodules(modules: &[DirtySubmodule]) -> Result<()> {
    for module in modules {
        let repo = &module.repo;
        discard_all(
            &repo.root,
            &repo.head,
            &repo.branch,
            &repo.changes,
            &module.children,
        )?;
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct Commit {
    pub id: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    pub date: String,
    pub committed_at: i64,
    pub subject: String,
    pub stash: Option<usize>,
}

#[derive(Clone)]
pub struct Stash {
    pub selector: String,
    pub id: String,
    pub index_commit: String,
    pub untracked: Option<String>,
    pub branch: String,
    pub message: String,
}

impl Stash {
    fn split_subject(subject: &str) -> (&str, &str) {
        subject
            .strip_prefix("On ")
            .or_else(|| subject.strip_prefix("WIP on "))
            .and_then(|s| s.split_once(": "))
            .filter(|(_, message)| !message.is_empty())
            .unwrap_or(("", subject))
    }

    fn list(root: &Path) -> Result<Vec<Self>> {
        let bytes = execute(
            root,
            &[
                "stash",
                "list",
                "--no-show-signature",
                "-z",
                "--format=%gd%x00%H%x00%P%x00%gs",
            ],
            None,
        )?;
        Ok(bytes
            .split(|&b| b == 0)
            .collect::<Vec<_>>()
            .chunks_exact(4)
            .filter_map(|f| {
                let parents = txt(f[2]);
                let mut snapshots = parents.split_whitespace().skip(1);
                let subject = txt(f[3]);
                let (branch, message) = Self::split_subject(&subject);
                Some(Self {
                    selector: txt(f[0]),
                    id: txt(f[1]),
                    index_commit: snapshots.next()?.into(),
                    untracked: snapshots.next().map(str::to_owned),
                    branch: branch.into(),
                    message: message.into(),
                })
            })
            .collect())
    }
}
pub const INITIAL_COMMITS: usize = 2_000;
pub const EARLIER_COMMITS: usize = 200;

pub struct HistoryPage {
    pub commits: Vec<Commit>,
    pub more: bool,
}

const COMMIT_FORMAT: &str = "--format=%H%x00%P%x00%an%x00%ae%x00%ai%x00%ct%x00%s";

fn read_commit(fields: &[&[u8]]) -> Result<Commit> {
    let [id, parents, author, email, date, timestamp, subject] = fields else {
        return Err("Incomplete commit in Git history.".into());
    };
    Ok(Commit {
        id: txt(id),
        parents: txt(parents).split_whitespace().map(str::to_owned).collect(),
        author: txt(author),
        email: txt(email),
        date: txt(date),
        committed_at: txt(timestamp).parse::<i64>().map_err(|e| e.to_string())?,
        subject: txt(subject),
        stash: None,
    })
}

pub fn file_history(root: &Path, revision: &str, path: &Path) -> Result<Vec<(Commit, Change)>> {
    let args = with_path(
        &[
            "log",
            "--no-show-signature",
            "--no-color",
            "--follow",
            "--find-renames",
            "--root",
            "--name-status",
            "-z",
            COMMIT_FORMAT,
            revision,
        ],
        path,
    );
    let bytes = execute(root, &args, None)?;
    let mut fields = bytes.split(|&b| b == 0).peekable();
    let mut revisions = Vec::new();
    while fields.peek().is_some_and(|id| !id.is_empty()) {
        let commit = read_commit(&fields.by_ref().take(7).collect::<Vec<_>>())?;
        // --follow reports one change, with both pathnames at a rename.
        if let Some(flag) = fields.next_if(|f| f.starts_with(b"\n")) {
            revisions.push((commit, read_change(&flag[1..], &mut fields)?));
        }
    }
    Ok(revisions)
}

pub fn commits_by_id(root: &Path, ids: &[&str]) -> Result<HashMap<String, Commit>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let data = execute(
        root,
        &[
            "show",
            "--no-patch",
            "--no-walk=unsorted",
            "--no-show-signature",
            "--stdin",
            "-z",
            COMMIT_FORMAT,
            "--",
        ],
        Some(ids.join("\n").as_bytes()),
    )?;
    let fields = data
        .strip_suffix(&[0])
        .unwrap_or(&data)
        .split(|&b| b == 0)
        .collect::<Vec<_>>();
    let mut commits = HashMap::new();
    for fields in fields.chunks(7) {
        let c = read_commit(fields)?;
        commits.insert(c.id.clone(), c);
    }
    if ids.iter().any(|id| !commits.contains_key(*id)) {
        return Err("Git did not return every requested commit.".into());
    }
    Ok(commits)
}

pub fn history_page(
    root: &Path,
    tips: &[u8],
    order: &str,
    skip: usize,
    limit: usize,
) -> Result<HistoryPage> {
    let bytes = if tips.is_empty() {
        Vec::new()
    } else {
        execute(
            root,
            &[
                "log",
                "--no-show-signature",
                "--stdin",
                order,
                "-z",
                COMMIT_FORMAT,
                &format!("--max-count={}", limit.saturating_add(1)),
                &format!("--skip={skip}"),
                "--",
            ],
            Some(tips),
        )?
    };
    let fields: Vec<_> = bytes.split(|b| *b == 0).collect();
    let entries = fields.as_chunks::<7>().0;
    let commits = entries
        .iter()
        .take(limit)
        .map(|f| read_commit(f))
        .collect::<Result<_>>()?;
    Ok(HistoryPage {
        commits,
        more: entries.len() > limit,
    })
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefType {
    Branch,
    Remote,
    Tag,
}
#[derive(Clone, Debug)]
pub struct Reference {
    pub full: String,
    pub label: String,
    pub id: String,
    pub kind: RefType,
    pub upstream: String,
    pub ahead: usize,
    pub behind: usize,
    pub checked_out: bool,
}
impl Reference {
    pub fn tracking_hint(&self) -> String {
        format!(
            "{} tracks {}\n{} to push · {} to pull",
            self.label, self.upstream, self.ahead, self.behind
        )
    }
}
struct Track<'a> {
    id: &'a str,
    color: usize,
    pending: bool,
    branch_tip: Option<usize>,
}
fn lane_for(tracks: &BTreeMap<usize, Track<'_>>, id: &str) -> usize {
    let mut free = 0;
    for (&lane, track) in tracks {
        if track.id == id {
            return lane;
        }
        if lane == free {
            free += 1;
        }
    }
    free
}

#[derive(Clone)]
pub struct IncomingEdge {
    pub lane: usize,
    pub color: usize,
    pub pending: bool,
    pub ends_here: bool,
}

#[derive(Clone, Default)]
pub struct GraphRow {
    pub hidden: bool,
    pub lane: usize,
    pub color: usize,
    /// Index of the visible branch tip whose history this track follows.
    pub branch_tip: Option<usize>,
    pub incoming: Vec<IncomingEdge>,
    /// Lane and color of each edge leaving this commit for a parent.
    pub outgoing: Vec<(usize, usize)>,
}
fn layout(
    commits: &[Commit],
    hidden: &HashSet<String>,
    merge_parents: &[String],
    branch_tips: &HashSet<&str>,
) -> (Vec<GraphRow>, usize) {
    let mut tracks: BTreeMap<_, _> = merge_parents
        .iter()
        .filter(|id| !hidden.contains(*id))
        .enumerate()
        .map(|(lane, id)| {
            (
                lane,
                Track {
                    id: id.as_str(),
                    color: lane,
                    pending: true,
                    branch_tip: None,
                },
            )
        })
        .collect();
    let mut colors = tracks.len()..;
    let mut lanes = tracks.len().max(1);
    let rows = commits
        .iter()
        .enumerate()
        .map(|(index, c)| {
            if hidden.contains(&c.id) {
                return GraphRow {
                    hidden: true,
                    ..Default::default()
                };
            }
            let lane = lane_for(&tracks, &c.id);
            let color = tracks
                .get(&lane)
                .map_or_else(|| colors.next().unwrap(), |t| t.color);
            let mut row = GraphRow {
                lane,
                color,
                branch_tip: branch_tips.contains(c.id.as_str()).then_some(index),
                ..Default::default()
            };
            lanes = lanes.max(lane + 1);
            tracks.retain(|&column, track| {
                let ends_here = track.id == c.id;
                row.incoming.push(IncomingEdge {
                    lane: column,
                    color: track.color,
                    pending: track.pending,
                    ends_here,
                });
                if ends_here {
                    row.branch_tip = row.branch_tip.or(track.branch_tip);
                }
                !ends_here
            });
            for (i, parent) in c.parents.iter().enumerate() {
                // Stay in this lane until the first parent's row, even if another lane leads there.
                let column = if i == 0 {
                    lane
                } else {
                    lane_for(&tracks, parent)
                };
                let track = tracks.entry(column).or_insert_with(|| Track {
                    id: parent,
                    color: if i == 0 {
                        color
                    } else {
                        colors.next().unwrap()
                    },
                    pending: c.stash.is_some(),
                    branch_tip: None,
                });
                track.branch_tip = track.branch_tip.or(row.branch_tip);
                row.outgoing.push((column, track.color));
                lanes = lanes.max(column + 1);
            }
            row
        })
        .collect();
    (rows, lanes)
}

#[derive(Clone, Default)]
pub struct Identity {
    pub name: String,
    pub email: String,
    pub signing: SigningConfig,
}

#[derive(Clone, Default)]
pub struct SigningConfig {
    pub effective: bool,
    pub inherited: bool,
    pub scoped: String,
}

impl SigningConfig {
    fn read(root: &Path, global: bool) -> Result<Self> {
        let mut cmd = command(root);
        cmd.arg("config");
        if global {
            cmd.arg("--global");
        }
        let output = cmd
            .args([
                "--includes",
                "--type=bool",
                "--show-scope",
                "--get-all",
                "commit.gpgSign",
            ])
            .output()
            .map_err(|e| e.to_string())?;
        let mut signing = Self::default();
        if output.status.code() == Some(1) && output.stderr.is_empty() {
            return Ok(signing);
        }
        let edit_scope = if global { "global" } else { "local" };
        for line in txt(&finish(output)?).lines() {
            let (scope, value) = line
                .split_once('\t')
                .ok_or("Missing Git configuration scope.")?;
            signing.effective = value.parse::<bool>().map_err(|e| e.to_string())?;
            if scope == edit_scope {
                signing.scoped = value.to_owned();
            } else {
                signing.inherited = signing.effective;
            }
        }
        Ok(signing)
    }
}
impl Identity {
    pub fn read(root: &Path, global: bool) -> Result<Self> {
        let root = if root.as_os_str().is_empty() {
            Path::new(".")
        } else {
            root
        };
        let mut cmd = command(root);
        cmd.arg("config");
        if global {
            cmd.arg("--global");
        }
        let output = cmd
            .args([
                "--includes",
                "--null",
                "--get-regexp",
                r"^user\.(name|email)$",
            ])
            .output()
            .map_err(|e| format!("Could not start Git: {e}"))?;
        let mut identity = Self {
            signing: SigningConfig::read(root, global)?,
            ..Self::default()
        };
        if output.status.code() == Some(1) && output.stderr.is_empty() {
            return Ok(identity);
        }
        // Git lists values in precedence order, including conditional includes.
        for entry in txt(&finish(output)?).split_terminator('\0') {
            match entry.split_once('\n') {
                Some(("user.name", name)) => identity.name = name.into(),
                Some(("user.email", email)) => identity.email = email.into(),
                _ => {}
            }
        }
        Ok(identity)
    }

    pub fn save(root: &Path, global: bool, name: &str, email: &str, signing: &str) -> Result<()> {
        if [name, email].iter().any(|v| v.contains(['\0', '\r', '\n'])) {
            return Err("Enter each value on a single line.".into());
        }
        if !matches!(signing, "" | "true" | "false") {
            return Err("Invalid commit signing setting.".into());
        }
        let current = Self::read(root, global)?;
        if name == current.name && email == current.email && signing == current.signing.scoped {
            return Ok(());
        }
        let scope = if global { "--global" } else { "--local" };
        edit_config(root, scope, |file| {
            for (key, value, previous) in [
                ("user.name", name, current.name.as_str()),
                ("user.email", email, current.email.as_str()),
                ("commit.gpgSign", signing, current.signing.scoped.as_str()),
            ] {
                if value == previous {
                    continue;
                }
                let mut cmd = command(root);
                cmd.args(["config", "--file"]).arg(file);
                if value.is_empty() {
                    cmd.args(["--unset-all", "--", key]);
                } else {
                    cmd.args(["--replace-all", "--", key, value]);
                }
                let output = cmd.output().map_err(|e| e.to_string())?;
                // An inherited value has no entry in this file to remove.
                if value.is_empty() && output.status.code() == Some(5) && output.stderr.is_empty() {
                    continue;
                }
                finish(output)?;
            }
            Ok(())
        })
    }
}

fn edit_config(root: &Path, scope: &str, edit: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    // Ask Git for its actual edit path, including XDG config and linked worktrees.
    let output = command(root)
        .args(["config", scope, "--edit"])
        .env("GIT_EDITOR", "printf '%s'")
        .output()
        .map_err(|e| e.to_string())?;
    let path = root
        .join(os(&finish(output)?))
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let filename = path
        .file_name()
        .filter(|_| path.is_file())
        .ok_or("Git configuration must be a regular file.")?;
    // Publish all settings together under the lock used by other Git clients.
    let lock = tempfile::Builder::new()
        .prefix(filename)
        .suffix(".lock")
        .rand_bytes(0)
        .tempfile_in(path.parent().ok_or("Missing configuration folder.")?)
        .map_err(|e| format!("Could not lock Git configuration: {e}"))?
        .into_temp_path();
    std::fs::copy(&path, &lock).map_err(|e| e.to_string())?;
    edit(&lock)?;
    lock.persist(&path).map_err(|e| e.to_string())
}

fn set_config(root: &Path, file: &Path, key: String, value: &str) -> Result<()> {
    let output = command(root)
        .args(["config", "--file"])
        .arg(file)
        .args(["--replace-all", "--", &key, value])
        .output()
        .map_err(|e| e.to_string())?;
    finish(output).map(|_| ())
}

fn set_tracking(root: &Path, file: &Path, local: &str, remote: &str, branch: &str) -> Result<()> {
    set_config(root, file, format!("branch.{local}.remote"), remote)?;
    set_config(
        root,
        file,
        format!("branch.{local}.merge"),
        &format!("refs/heads/{branch}"),
    )
}

pub fn set_upstream(root: &Path, local: &str, remote: &str, branch: &str) -> Result<()> {
    git(root, &["remote", "get-url", "--", remote])?;
    git(root, &["check-ref-format", &format!("refs/heads/{branch}")])?;
    git(
        root,
        &["show-ref", "--verify", &format!("refs/heads/{local}")],
    )?;
    edit_config(root, "--local", |file| {
        set_tracking(root, file, local, remote, branch)
    })
}

pub fn add_remote(
    root: &Path,
    name: &str,
    pull: &str,
    push: Option<&str>,
    upstream: Option<(&str, &str)>,
) -> Result<()> {
    let tracking = format!("refs/remotes/{name}");
    git(root, &["check-ref-format", &format!("{tracking}/HEAD")])
        .map_err(|_| format!("Invalid remote name “{name}”."))?;
    edit_config(root, "--local", |file| {
        let existing = command(root)
            .args(["remote", "get-url", "--", name])
            .output()
            .map_err(|e| e.to_string())?;
        // A missing remote exits with 2. This lookup also recognizes legacy remotes.
        if existing.status.code() != Some(2) {
            finish(existing)?;
            return Err(format!("Remote “{name}” already exists."));
        }
        // With no local branch to link, track the named remote branch on fetch.
        let fetch_branch = match upstream {
            Some(("", branch)) => branch,
            _ => "*",
        };
        set_config(root, file, format!("remote.{name}.url"), pull)?;
        set_config(
            root,
            file,
            format!("remote.{name}.fetch"),
            &format!("+refs/heads/{fetch_branch}:{tracking}/{fetch_branch}"),
        )?;
        if let Some(url) = push {
            set_config(root, file, format!("remote.{name}.pushurl"), url)?;
        }
        if let Some((local, branch)) = upstream.filter(|(local, _)| !local.is_empty()) {
            set_tracking(root, file, local, name, branch)?;
        }
        Ok(())
    })
}

#[derive(Clone, Default)]
pub struct Repo {
    pub root: PathBuf,
    pub identity: Identity,
    pub head: String,
    pub branch: String,
    pub refs: Vec<Reference>,
    pub changes: Vec<Change>,
    pub commits: Vec<Commit>,
    pub history_tips: Vec<u8>,
    pub graph: Vec<GraphRow>,
    pub graph_lanes: usize,
    pub labels: HashMap<String, Vec<usize>>,
    pub stashes: Vec<Stash>,
    pub remotes: Vec<String>,
    pub avatar_remotes: Vec<(String, crate::avatar::Remote)>,
    pub worktrees: Vec<PathBuf>,
    pub modules: Vec<PathBuf>,
    pub op: String,
    pub stash_restore: Option<StashRestore>,
    pub revert_head: Option<String>,
    pub pending_message: Option<(&'static str, String)>,
    pub merge_parents: Vec<String>,
    pub resolved_files: Vec<PathBuf>,
    pub bare: bool,
    pub more: bool,
}
impl Repo {
    pub fn history_order(&self) -> &'static str {
        if self.stashes.is_empty() {
            "--topo-order"
        } else {
            "--date-order"
        }
    }

    pub fn extend_history(&mut self, page: HistoryPage) {
        self.more = page.more;
        let mut by_index = HashMap::<&str, Vec<usize>>::new();
        let mut seen = HashSet::new();
        for (i, stash) in self.stashes.iter().enumerate() {
            if seen.insert(&stash.id) {
                by_index.entry(&stash.index_commit).or_default().push(i);
            }
        }
        for commit in page.commits {
            if let Some(entries) = by_index.get(commit.id.as_str()) {
                // Git's index snapshot has just the base parent. Several stashes can share it.
                for &i in entries {
                    let stash = &self.stashes[i];
                    self.commits.push(Commit {
                        id: stash.id.clone(),
                        subject: stash.message.clone(),
                        stash: Some(i),
                        ..commit.clone()
                    });
                }
            } else {
                self.commits.push(commit);
            }
        }
    }
    pub fn dirty_submodules(&self) -> Result<Vec<DirtySubmodule>> {
        let mut dirty = Vec::new();
        for file in self
            .changes
            .iter()
            .filter(|f| f.unstaged() && !f.conflict() && self.modules.contains(&f.path))
        {
            let path = self.root.join(&file.path);
            if !path.symlink_metadata().is_ok_and(|m| m.is_dir()) || !path.join(".git").exists() {
                continue;
            }
            let link = execute(
                &self.root,
                &with_path(&["ls-files", "--stage"], &file.path),
                None,
            )?;
            let Some(index) = link
                .strip_prefix(b"160000 ")
                .and_then(|v| v.split(|b| *b == b' ').next())
            else {
                continue;
            };
            let module = Repo::read(&path, 1)?;
            if index == module.head.as_bytes() && !module.changes.is_empty() {
                let children = module.dirty_submodules()?;
                dirty.push(DirtySubmodule {
                    repo: module,
                    children,
                });
            }
        }
        Ok(dirty)
    }

    pub fn resolving_conflicts(&self) -> bool {
        self.op == "merge" || self.revert_head.is_some() || self.stash_restore.is_some()
    }

    pub fn can_edit_history(&self) -> bool {
        !self.bare && !self.branch.is_empty() && self.op.is_empty()
    }

    /// A local branch and its upstream at the same commit share one graph label.
    pub fn commit_refs(&self, id: &str) -> impl Iterator<Item = &Reference> {
        let refs = self
            .labels
            .get(id)
            .into_iter()
            .flatten()
            .map(|&i| &self.refs[i]);
        refs.clone().filter(move |r| {
            r.kind != RefType::Remote
                || !refs
                    .clone()
                    .any(|local| local.kind == RefType::Branch && local.upstream == r.label)
        })
    }

    /// Preserve the branch name for a selected tip without guessing between branches.
    pub fn merge_source<'a>(&'a self, id: &'a str) -> &'a str {
        let mut branches = self.commit_refs(id).filter(|r| r.kind != RefType::Tag);
        match (branches.next(), branches.next()) {
            (Some(branch), None) => &branch.full,
            _ => id,
        }
    }

    /// From the checked-out commit through the first merge or root, in graph order.
    pub fn linear_history(&self) -> Vec<&Commit> {
        let mut history = Vec::new();
        let mut next = self.head.as_str();
        for commit in &self.commits {
            if commit.id == next {
                history.push(commit);
                let [parent] = commit.parents.as_slice() else {
                    break;
                };
                next = parent;
            }
        }
        history
    }

    pub fn read(root: &Path, limit: usize) -> Result<Self> {
        let no_repo = root.as_os_str().is_empty();
        let identity = Identity::read(root, no_repo)?;
        if no_repo {
            return Ok(Self {
                identity,
                ..Self::default()
            });
        }
        let dir = git_dir(root)?;
        // A refresh already in flight must not expire a later stash restore.
        let stash_restore = StashRestore::read(&dir);
        let head = git(root, &["rev-parse", "--verify", "HEAD"]).unwrap_or_default();
        let branch = git(root, &["branch", "--show-current"]).unwrap_or_default();
        let bare = git(root, &["rev-parse", "--is-bare-repository"])? == "true";
        let changes = if bare {
            vec![]
        } else {
            parse_status(&execute(
                root,
                &[
                    "--no-optional-locks",
                    "status",
                    "--porcelain=v1",
                    "-z",
                    "--untracked-files=all",
                ],
                None,
            )?)
        };
        let mut refs = Vec::new();
        let list = git(
            root,
            &[
                "for-each-ref",
                concat!(
                    "--format=%(refname)%09%(objectname)%09%(*objectname)%09%(symref)",
                    "%09%(upstream:short)%09%(upstream:track,nobracket)",
                    "%09%(if)%(worktreepath)%(then)1%(else)0%(end)"
                ),
                "refs/heads",
                "refs/tags",
                "refs/remotes",
            ],
        )?;
        for line in list.lines() {
            let fields: Vec<_> = line.split('\t').collect();
            let [full, object, peeled, "", upstream, tracking, checked_out] = fields[..] else {
                continue;
            };
            let count = |prefix: &str| {
                tracking
                    .split(", ")
                    .find_map(|part| part.strip_prefix(prefix)?.parse().ok())
                    .unwrap_or(0)
            };
            let (kind, label) = if let Some(name) = full.strip_prefix("refs/heads/") {
                (RefType::Branch, name)
            } else if let Some(name) = full.strip_prefix("refs/tags/") {
                (RefType::Tag, name)
            } else {
                (RefType::Remote, full.trim_start_matches("refs/remotes/"))
            };
            refs.push(Reference {
                full: full.into(),
                label: label.into(),
                kind,
                id: if peeled.is_empty() { object } else { peeled }.into(),
                upstream: upstream.into(),
                ahead: count("ahead "),
                behind: count("behind "),
                checked_out: checked_out == "1",
            });
        }
        let stashes = if bare { Vec::new() } else { Stash::list(root)? };
        let worktrees = execute(root, &["worktree", "list", "--porcelain", "-z"], None)
            .unwrap_or_default()
            .split(|b| *b == 0)
            .filter_map(|s| s.strip_prefix(b"worktree ").map(|p| PathBuf::from(os(p))))
            .map(|path| {
                // Git can list the metadata directory in place of a separate main checkout.
                if path == dir
                    || path.join(".git") == dir
                    || path.canonicalize().is_ok_and(|resolved| resolved == root)
                {
                    root.to_owned()
                } else {
                    path
                }
            })
            .collect();
        let modules = execute(
            root,
            &[
                "config",
                "-z",
                "-f",
                ".gitmodules",
                "--get-regexp",
                r"^submodule\..*\.path$",
            ],
            None,
        )
        .unwrap_or_default()
        .split(|b| *b == 0)
        .filter_map(|s| {
            s.iter()
                .position(|b| *b == b'\n')
                .map(|i| PathBuf::from(os(&s[i + 1..])))
        })
        .collect();
        let mut op = operation(&dir).to_owned();
        let stash_restore = stash_restore.filter(|s| s.active(&dir, &head, &branch, &changes, &op));
        if stash_restore.is_some() {
            op = "stash restore".into();
        }
        let revert_head = if op == "revert" {
            Some(
                std::fs::read_to_string(dir.join("REVERT_HEAD"))
                    .map_err(|e| e.to_string())?
                    .trim()
                    .to_owned(),
            )
        } else {
            None
        };
        let mut merge_parents = vec![];
        let mut resolved_files = vec![];
        if op == "merge" {
            merge_parents.push(head.clone());
            let heads =
                std::fs::read_to_string(dir.join("MERGE_HEAD")).map_err(|e| e.to_string())?;
            merge_parents.extend(heads.lines().map(str::to_owned));
            // Git keeps the former conflict stages even when the chosen result equals HEAD.
            let undo = execute(root, &["ls-files", "--resolve-undo", "-z"], None)?;
            let unresolved: HashSet<_> = changes
                .iter()
                .filter(|f| f.conflict())
                .map(|f| &f.path)
                .collect();
            for entry in undo.split(|b| *b == 0) {
                if let Some(tab) = entry.iter().position(|b| *b == b'\t') {
                    let path = PathBuf::from(os(&entry[tab + 1..]));
                    if !unresolved.contains(&path) {
                        resolved_files.push(path);
                    }
                }
            }
            resolved_files.sort();
            resolved_files.dedup();
        } else if revert_head.is_some() || stash_restore.is_some() {
            resolved_files.extend(
                changes
                    .iter()
                    .filter(|f| f.staged())
                    .map(|f| f.path.clone()),
            );
        }
        let pending_message = match op.as_str() {
            "merge" => Some(("MERGE_MSG", format!("merge {}", merge_parents.join(" ")))),
            "revert" => revert_head.clone().map(|id| ("MERGE_MSG", id)),
            "cherry-pick" => {
                let id = std::fs::read_to_string(dir.join("CHERRY_PICK_HEAD"))
                    .map_err(|e| e.to_string())?;
                Some(("MERGE_MSG", format!("cherry-pick {head} {}", id.trim())))
            }
            "" if dir.join("SQUASH_MSG").is_file() => {
                let id = execute(
                    root,
                    &with_path(&["hash-object"], &dir.join("SQUASH_MSG")),
                    None,
                )?;
                Some(("SQUASH_MSG", format!("squash {head} {}", txt(&id).trim())))
            }
            _ => None,
        };
        // Reuse these exact tips for later pages even if a fetch moves a ref between reads.
        let mut tips = vec![
            "rev-list",
            "--no-walk=unsorted",
            "--exclude=refs/stash",
            "--all",
        ];
        if !head.is_empty() {
            tips.push(&head);
        }
        tips.extend(merge_parents.iter().skip(1).map(String::as_str));
        tips.push("--");
        let mut history_tips = execute(root, &tips, None)?;
        for stash in &stashes {
            history_tips.extend_from_slice(stash.index_commit.as_bytes());
            history_tips.push(b'\n');
        }
        let mut repo = Self {
            root: root.into(),
            identity,
            head,
            branch,
            changes,
            refs,
            history_tips,
            stashes,
            remotes: lines(root, &["remote"]),
            worktrees,
            modules,
            op,
            stash_restore,
            revert_head,
            pending_message,
            merge_parents,
            resolved_files,
            bare,
            ..Self::default()
        };
        if !repo.remotes.is_empty() {
            let upstream = repo
                .refs
                .iter()
                .find(|r| r.kind == RefType::Branch && r.label == repo.branch)
                .and_then(|r| repo.remote_branch(&r.upstream))
                .map(|(name, _)| name);
            let mut sources: Vec<_> = repo
                .remotes
                .iter()
                .filter_map(|name| {
                    let url = git(root, &["remote", "get-url", "--", name]).ok()?;
                    Some((name.clone(), crate::avatar::Remote::parse(&url)?))
                })
                .collect();
            sources.sort_by_key(|(name, _)| (Some(name.as_str()) != upstream, name != "origin"));
            repo.avatar_remotes = sources;
        }
        repo.extend_history(history_page(
            root,
            &repo.history_tips,
            repo.history_order(),
            0,
            limit,
        )?);
        repo.arrange_refs(&HashSet::new(), None);
        Ok(repo)
    }
    pub fn ancestors(&self, mut tips: HashSet<String>) -> HashSet<String> {
        for c in &self.commits {
            if tips.contains(&c.id) {
                tips.extend(c.parents.iter().cloned());
            }
        }
        tips
    }

    pub fn arrange_refs(&mut self, hidden: &HashSet<String>, pinned: Option<&str>) {
        let mut hidden_tips = HashSet::new();
        let mut visible_tips = HashSet::new();
        let mut branch_tips = HashSet::new();
        self.labels.clear();
        for (index, r) in self.refs.iter().enumerate() {
            if hidden.contains(&r.full) {
                hidden_tips.insert(r.id.clone());
            } else {
                visible_tips.insert(r.id.clone());
                self.labels.entry(r.id.clone()).or_default().push(index);
                if r.kind != RefType::Tag {
                    branch_tips.insert(r.id.as_str());
                }
            }
        }
        for stash in &self.stashes {
            if hidden.contains(&stash.id) {
                hidden_tips.insert(stash.id.clone());
            } else {
                visible_tips.insert(stash.id.clone());
            }
        }
        if self.branch.is_empty() {
            visible_tips.insert(self.head.clone());
        }
        if !hidden_tips.is_empty() {
            hidden_tips = self.ancestors(hidden_tips);
            // Other tips in --all (such as stashes) can share this ancestry too.
            visible_tips.extend(
                self.commits
                    .iter()
                    .filter(|c| !hidden_tips.contains(&c.id))
                    .map(|c| c.id.clone()),
            );
            let visible = self.ancestors(visible_tips);
            hidden_tips.retain(|id| !visible.contains(id));
        }
        let parents = if self.merge_parents.is_empty()
            && (!self.changes.is_empty() || self.revert_head.is_some())
            && !self.head.is_empty()
        {
            std::slice::from_ref(&self.head)
        } else {
            &self.merge_parents
        };
        (self.graph, self.graph_lanes) = layout(&self.commits, &hidden_tips, parents, &branch_tips);
        let pinned_lane = pinned
            .and_then(|name| self.refs.iter().find(|r| r.full == name))
            .and_then(|r| self.commits.iter().position(|c| c.id == r.id))
            .map(|index| self.graph[index].lane)
            .unwrap_or(0);
        if pinned_lane != 0 {
            // Swap whole columns so edges still meet their nodes on both sides of a row.
            let swap = |lane: &mut usize| {
                if *lane == 0 {
                    *lane = pinned_lane
                } else if *lane == pinned_lane {
                    *lane = 0
                }
            };
            for row in &mut self.graph {
                swap(&mut row.lane);
                for edge in &mut row.incoming {
                    swap(&mut edge.lane);
                }
                for (lane, _) in &mut row.outgoing {
                    swap(lane);
                }
            }
        }
    }

    pub fn stage_args(&self, f: &Change, stage: bool) -> Vec<OsString> {
        if stage {
            if matches!(f.y, 'R' | 'C') {
                f.path_args(&["add", "-A"])
            } else {
                with_path(&["add", "-A"], &f.path)
            }
        } else if self.head.is_empty() {
            f.path_args(&["rm", "--cached", "-f", "--ignore-unmatch"])
        } else {
            f.path_args(&["reset", "-q", "HEAD"])
        }
    }
    pub fn commit(&self, id: &str) -> Option<&Commit> {
        self.commits.iter().find(|c| c.id == id)
    }
    pub fn avatar_remote(&self, name: &str) -> Option<&crate::avatar::Remote> {
        self.avatar_remotes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, r)| r)
    }
    pub fn remote_branch<'a>(&'a self, tracking: &'a str) -> Option<(&'a str, &'a str)> {
        self.remotes
            .iter()
            .filter_map(|remote| {
                let branch = tracking.strip_prefix(remote.as_str())?.strip_prefix('/')?;
                Some((remote.as_str(), branch))
            })
            .max_by_key(|(remote, _)| remote.len())
    }
    pub fn upstream(&self, local: &str) -> Option<String> {
        if let Some(reference) = self
            .refs
            .iter()
            .find(|r| r.kind == RefType::Branch && r.label == local)
        {
            return Some(reference.upstream.clone());
        }
        // Before the first commit, tracking is already configured but for-each-ref has no local ref.
        if !self.head.is_empty()
            || local.is_empty()
            || local != self.branch
            || self.remotes.is_empty()
        {
            return None;
        }
        let remote = git(
            &self.root,
            &["config", "--get", &format!("branch.{local}.remote")],
        )
        .ok()?;
        let merge = git(
            &self.root,
            &["config", "--get", &format!("branch.{local}.merge")],
        )
        .ok()?;
        let branch = merge.strip_prefix("refs/heads/")?;
        Some(if remote == "." {
            branch.into()
        } else {
            format!("{remote}/{branch}")
        })
    }
    pub fn current(&self) -> &str {
        if self.branch.is_empty() {
            short(&self.head)
        } else {
            &self.branch
        }
    }
}
pub fn operation(dir: &Path) -> &'static str {
    [
        ("rebase-merge", "rebase"),
        ("rebase-apply/applying", "am"),
        ("rebase-apply", "rebase"),
        ("MERGE_HEAD", "merge"),
        ("CHERRY_PICK_HEAD", "cherry-pick"),
        ("REVERT_HEAD", "revert"),
        ("BISECT_LOG", "bisect"),
    ]
    .into_iter()
    .find(|(path, _)| dir.join(path).exists())
    .map_or("", |(_, op)| op)
}
pub fn verify_revert(root: &Path, target: &str) -> Result<()> {
    if git(root, &["rev-parse", "--verify", "REVERT_HEAD"]).as_deref() == Ok(target) {
        Ok(())
    } else {
        Err("The active revert has changed. Refresh the repository and try again.".into())
    }
}
pub fn has_commit_signature(root: &Path, id: &str) -> Result<bool> {
    let object = execute(root, &["cat-file", "commit", id], None)?;
    Ok(object
        .split(|&b| b == b'\n')
        .take_while(|line| !line.is_empty())
        .any(|line| line.starts_with(b"gpgsig ") || line.starts_with(b"gpgsig-sha256 ")))
}
pub fn changed_at(root: &Path, c: &Commit) -> Result<Vec<Change>> {
    if let Some(parent) = c.parents.first() {
        return changed_between(root, parent, &c.id);
    }
    let bytes = execute(
        root,
        &[
            "diff-tree",
            "--root",
            "--no-commit-id",
            "-r",
            "-z",
            "--name-status",
            "-M",
            &c.id,
            "--",
        ],
        None,
    )?;
    parse_changes(&bytes)
}

pub fn changed_between(root: &Path, from: &str, to: &str) -> Result<Vec<Change>> {
    let bytes = execute(
        root,
        &["diff", "--name-status", "-z", "-M", from, to, "--"],
        None,
    )?;
    parse_changes(&bytes)
}

pub fn with_index<S: AsRef<OsStr>>(root: &Path, index: &Path, argv: &[S]) -> Result<Vec<u8>> {
    let mut cmd = command(root);
    cmd.env("GIT_INDEX_FILE", index)
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.splitIndex=false",
        ])
        .args(argv);
    run_process(cmd, None, false)
}

pub fn changed_in_worktree(root: &Path, from: &str) -> Result<(Vec<Change>, tempfile::TempDir)> {
    // Intent-to-add includes untracked files in the diff without touching the real index.
    let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let index = temp.path().join("index");
    let actual = output_path(root, &["rev-parse", "--git-path", "index"])?;
    if let Err(e) = std::fs::copy(root.join(actual), &index) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(e.to_string());
        }
    }
    with_index(root, &index, &["add", "--intent-to-add", "--", "."])?;
    let bytes = with_index(
        root,
        &index,
        &["diff", "--name-status", "-z", "-M", from, "--"],
    )?;
    Ok((parse_changes(&bytes)?, temp))
}

fn read_change<'a>(flag: &[u8], fields: &mut impl Iterator<Item = &'a [u8]>) -> Result<Change> {
    let x = *flag.first().ok_or("Missing Git file status.")? as char;
    let mut path = || {
        fields
            .next()
            .filter(|p| !p.is_empty())
            .map(|p| PathBuf::from(os(p)))
            .ok_or("Missing path in Git diff.")
    };
    let first = path()?;
    let (path, old) = if matches!(x, 'R' | 'C') {
        (path()?, Some(first))
    } else {
        (first, None)
    };
    Ok(Change {
        x,
        y: ' ',
        path,
        old,
    })
}

fn parse_changes(bytes: &[u8]) -> Result<Vec<Change>> {
    let mut fields = bytes.split(|b| *b == 0);
    let mut result = Vec::new();
    while let Some(flag) = fields.next().filter(|f| !f.is_empty()) {
        result.push(read_change(flag, &mut fields)?);
    }
    Ok(result)
}

pub type ChangesByPath = std::collections::BTreeMap<PathBuf, Vec<(String, Change)>>;

pub fn changes_by_commit(root: &Path, ids: &[String]) -> Result<ChangesByPath> {
    let revisions = ids.join("\n") + "\n";
    let bytes = execute(
        root,
        &[
            "diff-tree",
            "--stdin",
            "--always",
            "--root",
            "--diff-merges=first-parent",
            "-r",
            "-z",
            "--name-status",
            "-M",
        ],
        Some(revisions.as_bytes()),
    )?;
    let mut files = ChangesByPath::new();
    let mut fields = bytes.split(|b| *b == 0);
    let mut commit = "";
    while let Some(field) = fields.next().filter(|f| !f.is_empty()) {
        // diff-tree prints a full object ID before each commit's name-status records.
        if matches!(field.len(), 40 | 64) && field.iter().all(u8::is_ascii_hexdigit) {
            commit = std::str::from_utf8(field).map_err(|e| e.to_string())?;
        } else {
            let change = read_change(field, &mut fields)?;
            files
                .entry(change.path.clone())
                .or_default()
                .push((commit.to_owned(), change));
        }
    }
    Ok(files)
}

#[derive(Clone, Copy, PartialEq)]
pub enum RecordKind {
    None,
    Index,
    Soft,
    Mixed,
    Hard,
    Move,
    Refs,
    Switch,
}
#[derive(Clone, PartialEq, Debug, Default)]
pub struct State {
    branch: String,
    head: String,
    index: String,
    refs: HashMap<String, String>,
    working_tree: String,
}
fn state(root: &Path, k: RecordKind) -> Result<State> {
    let mut s = State::default();
    if k == RecordKind::Index {
        s.index = git(root, &["write-tree"])?;
        return Ok(s);
    }
    s.branch = git(root, &["symbolic-ref", "-q", "HEAD"]).unwrap_or_default();
    s.head = git(root, &["rev-parse", "--verify", "HEAD"]).unwrap_or_default();
    if matches!(k, RecordKind::Move | RecordKind::Mixed | RecordKind::Hard) {
        s.index = git(root, &["write-tree"])?;
    }
    if k == RecordKind::Hard {
        let snapshot = git(root, &["stash", "create"])?;
        let revision = if snapshot.is_empty() {
            "HEAD"
        } else {
            &snapshot
        };
        s.working_tree = git(root, &["rev-parse", &format!("{revision}^{{tree}}")])?;
    }
    if k == RecordKind::Refs || k == RecordKind::Switch {
        s.refs = git(
            root,
            &[
                "for-each-ref",
                "--format=%(refname) %(objectname)",
                "refs/heads",
                "refs/tags",
            ],
        )?
        .lines()
        .filter_map(|l| l.split_once(' ').map(|(r, s)| (r.into(), s.into())))
        .collect();
    }
    Ok(s)
}
// Git's hard reset can remove an untracked file or directory that obstructs the target tree.
pub fn protect_untracked(root: &Path, tree: &str) -> Result<()> {
    let others = execute(root, &["ls-files", "--others", "-z"], None)?;
    if others.is_empty() {
        return Ok(());
    }
    let paths = execute(root, &["ls-tree", "-r", "--name-only", "-z", tree], None)?;
    let tracked: HashSet<PathBuf> = paths
        .split(|&b| b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| PathBuf::from(os(p)))
        .collect();
    let parents: HashSet<_> = tracked.iter().flat_map(|p| p.ancestors()).collect();
    for path in others
        .split(|&b| b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| PathBuf::from(os(p)))
    {
        if parents.contains(path.as_path()) || path.ancestors().any(|p| tracked.contains(p)) {
            return Err(format!(
                "Move the untracked path {} out of the way before resetting.",
                path.display()
            ));
        }
    }
    Ok(())
}

#[derive(Clone)]
pub struct Undo {
    pub title: String,
    kind: RecordKind,
    before: State,
    after: State,
}
pub fn tracked<T, F>(root: &Path, title: &str, k: RecordKind, work: F) -> Result<(T, Option<Undo>)>
where
    F: FnOnce() -> Result<T>,
{
    let before = if k == RecordKind::None {
        None
    } else if matches!(k, RecordKind::Hard | RecordKind::Mixed) {
        Some(state(root, k)?)
    } else {
        state(root, k).ok()
    };
    let out = work()?;
    let record = before.and_then(|before| {
        let after = state(root, k).ok()?;
        (before != after).then(|| Undo {
            title: title.into(),
            kind: k,
            before,
            after,
        })
    });
    Ok((out, record))
}
impl Undo {
    pub fn stash_prompt(&self) -> Option<&'static str> {
        if self.kind == RecordKind::Hard {
            Some("reset")
        } else if self.kind == RecordKind::Move
            && matches!(
                self.title.as_str(),
                "Rebase current branch" | "Interactive rebase"
            )
        {
            Some("rebase")
        } else {
            None
        }
    }

    pub fn apply(&self, root: &Path, redo: bool, stash: bool) -> Result<String> {
        let (from, to) = if redo {
            (&self.before, &self.after)
        } else {
            (&self.after, &self.before)
        };
        let mut now = state(root, self.kind)?;
        if stash
            && self.stash_prompt().is_some()
            && now.head == from.head
            && now.branch == from.branch
        {
            git(
                root,
                &[
                    "stash",
                    "push",
                    "--include-untracked",
                    "-m",
                    &format!(
                        "Auto stash before {} of {}",
                        if redo { "redo" } else { "undo" },
                        self.title
                    ),
                ],
            )?;
            now = state(root, self.kind)?;
        } else if now != *from {
            return Err(
                "The repository has changed. Refresh the window and check the reflog.".into(),
            );
        }
        match self.kind {
            RecordKind::Index => git(root, &["read-tree", &to.index]),
            RecordKind::Soft => {
                let r = if from.branch.is_empty() {
                    "HEAD"
                } else {
                    &from.branch
                };
                if to.head.is_empty() {
                    git(root, &["update-ref", "-d", r, &from.head])
                } else {
                    git(root, &["update-ref", r, &to.head, &from.head])
                }
            }
            RecordKind::Mixed => {
                git(root, &["reset", "--soft", &to.head])?;
                git(root, &["read-tree", &to.index])
            }
            RecordKind::Hard => {
                protect_untracked(root, &to.head)?;
                protect_untracked(root, &to.working_tree)?;
                git(root, &["reset", "--hard", &to.head])?;
                git(root, &["read-tree", "--reset", "-u", &to.working_tree])?;
                git(root, &["read-tree", &to.index])
            }
            RecordKind::Move => {
                if git(root, &["rev-parse", "HEAD^{tree}"])? != now.index {
                    return Err("Save your staged changes first.".into());
                }
                git(root, &["reset", "--keep", &to.head])
            }
            RecordKind::Switch | RecordKind::Refs => {
                let mut edits = Vec::new();
                let mut removes = Vec::new();
                let worktrees = execute(root, &["worktree", "list", "--porcelain", "-z"], None)?;
                for part in worktrees.split(|b| *b == 0) {
                    if let Some(name) = part.strip_prefix(b"branch ") {
                        let name = txt(name);
                        if from.refs.contains_key(&name)
                            && !to.refs.contains_key(&name)
                            && name != from.branch
                        {
                            return Err("This branch is checked out in another worktree.".into());
                        }
                    }
                }
                for (name, id) in &to.refs {
                    match from.refs.get(name) {
                        Some(old) if old != id => edits.push(format!("update {name} {id} {old}\n")),
                        None => edits.push(format!("create {name} {id}\n")),
                        _ => {}
                    }
                }
                for (name, old) in &from.refs {
                    if !to.refs.contains_key(name) {
                        removes.push(format!("delete {name} {old}\n"));
                    }
                }
                // The checkout and its target must be ready before removing a currently checked out ref.
                let update = |s: &[String]| {
                    execute(
                        root,
                        &["update-ref", "--stdin"],
                        Some(s.concat().as_bytes()),
                    )
                    .map(|_| ())
                };
                if from.branch != to.branch {
                    let target = if to.branch.is_empty() {
                        &to.head
                    } else {
                        to.branch.trim_start_matches("refs/heads/")
                    };
                    if !to.branch.is_empty() && !from.refs.contains_key(&to.branch) {
                        git(root, &["switch", "-c", target, &to.head])?;
                        edits.retain(|s| !s.starts_with(&format!("create {} ", to.branch)));
                    } else if to.branch.is_empty() {
                        git(root, &["switch", "--detach", target])?;
                    } else if from.refs.get(&to.branch) != Some(&to.head) {
                        // A remote checkout can switch branches and move the destination tip together.
                        git(
                            root,
                            &["switch", "--no-overwrite-ignore", "-C", target, &to.head],
                        )?;
                        edits.retain(|s| !s.starts_with(&format!("update {} ", to.branch)));
                    } else {
                        git(root, &["switch", "--", target])?;
                    }
                }
                edits.extend(removes);
                update(&edits)?;
                Ok(String::new())
            }
            RecordKind::None => Err("Use the reflog to recover this operation.".into()),
        }
    }
}
