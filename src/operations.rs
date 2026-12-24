use crate::git::{self, RecordKind as R, Result};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    EditFile,
    Init,
    Clone,
    Branch,
    Checkout,
    RenameBranch,
    DeleteBranch,
    Merge,
    Rebase,
    RebasePlan,
    Tag,
    AnnotatedTag,
    DeleteTag,
    Stash,
    ApplyStash,
    Pop,
    DropStash,
    Fetch,
    Pull,
    FastForwardBranch,
    Push,
    AddRemote,
    EditRemote,
    RenameRemote,
    DeleteRemote,
    DeleteRemoteBranch,
    Upstream,
    Pick,
    Revert,
    Reset,
    Worktree,
    RemoveWorktree,
    Submodule,
    UpdateModules,
    Identity,
    ApplyPatch,
    ExportPatch,
    ExportRange,
    Ignore,
    Bisect,
    FlowStart,
    FlowFinish,
    LogRef,
    Fsck,
    Gc,
    Lfs,
    Compare,
    Browse,
}
pub const ACTIONS: &[Action] = &[
    Action::EditFile,
    Action::Branch,
    Action::Checkout,
    Action::RenameBranch,
    Action::DeleteBranch,
    Action::Merge,
    Action::Rebase,
    Action::RebasePlan,
    Action::Tag,
    Action::DeleteTag,
    Action::Stash,
    Action::ApplyStash,
    Action::Pop,
    Action::DropStash,
    Action::Fetch,
    Action::Pull,
    Action::Push,
    Action::AddRemote,
    Action::EditRemote,
    Action::RenameRemote,
    Action::DeleteRemote,
    Action::Upstream,
    Action::Pick,
    Action::Revert,
    Action::Reset,
    Action::Compare,
    Action::Browse,
    Action::Worktree,
    Action::RemoveWorktree,
    Action::Submodule,
    Action::UpdateModules,
    Action::Identity,
    Action::ApplyPatch,
    Action::ExportPatch,
    Action::Ignore,
    Action::Bisect,
    Action::FlowStart,
    Action::FlowFinish,
    Action::LogRef,
    Action::Fsck,
    Action::Gc,
    Action::Lfs,
];
pub struct Spec {
    pub title: &'static str,
    pub fields: &'static [&'static str],
    pub modes: &'static [&'static str],
    pub flag: &'static str,
}
impl Action {
    pub fn spec(self) -> Spec {
        use Action::*;
        let (title, fields, modes, flag): (&str, &[&str], &[&str], &str) = match self {
            EditFile => (
                "Create or edit a file",
                &["Path inside the working tree"],
                &[],
                "",
            ),
            Init => ("Create repository", &["New repository folder"], &[], ""),
            Clone => (
                "Clone repository",
                &["Git URL or local folder", "Destination folder"],
                &[],
                "",
            ),
            Branch => ("Create branch", &[], &[], ""),
            Checkout => ("Check out", &["Branch, tag, or commit"], &[], ""),
            RenameBranch => (
                "Rename branch",
                &["Current branch name", "New name"],
                &[],
                "",
            ),
            DeleteBranch => ("Delete local branch", &[], &[], ""),
            Merge => (
                "Merge branches",
                &["Merge into the current branch from"],
                &[
                    "Default merge",
                    "Always create a merge commit",
                    "Fast-forward only",
                    "Squash into the index",
                ],
                "",
            ),
            Rebase => (
                "Rebase current branch",
                &["New base"],
                &[],
                "Preserve merge commits",
            ),
            RebasePlan => (
                "Interactive rebase",
                &["Commit before the range to edit"],
                &[],
                "Start at the root commit",
            ),
            Tag => (
                "Create tag",
                &["Tag name", "Commit or branch", "Annotation (optional)"],
                &[],
                "",
            ),
            AnnotatedTag => (
                "Create annotated tag",
                &["Tag name", "Commit or branch", "Annotation"],
                &[],
                "",
            ),
            DeleteTag => ("Delete tag", &["Tag name"], &[], ""),
            Stash => (
                "Stash changes",
                &["Message (optional)"],
                &["All changes", "Keep staged changes", "Staged changes only"],
                "Include untracked files",
            ),
            ApplyStash => (
                "Apply stash",
                &["Stash entry"],
                &[],
                "Restore the index too",
            ),
            Pop => ("Pop stash", &["Stash entry"], &[], "Restore the index too"),
            DropStash => ("Drop stash", &["Stash entry"], &[], ""),
            Fetch => ("Fetch", &["Remote"], &[], ""),
            Pull => (
                "Pull",
                &["Remote", "Remote branch"],
                &["Merge", "Rebase", "Fast-forward only"],
                "",
            ),
            FastForwardBranch => ("Pull", &["Remote", "Remote branch"], &[], ""),
            Push => (
                "Push",
                &["Remote", "Destination branch"],
                &["Normal push", "Force with lease"],
                "Set upstream branch",
            ),
            AddRemote => ("Add Remote", &["Name", "Pull URL", "Push URL"], &[], ""),
            EditRemote => (
                "Change remote URL",
                &["Remote name", "New Git URL or path"],
                &[],
                "",
            ),
            RenameRemote => ("Rename remote", &["Remote name", "New name"], &[], ""),
            DeleteRemote => ("Remove remote", &["Remote name"], &[], ""),
            DeleteRemoteBranch => ("Delete remote branch", &[], &[], ""),
            Upstream => (
                "Set upstream branch",
                &["Local branch", "Remote branch"],
                &[],
                "",
            ),
            Pick => (
                "Cherry-pick commit",
                &["Commit", "Mainline parent for a merge commit"],
                &[],
                "Stage changes without committing",
            ),
            Revert => (
                "Revert commit",
                &["Commit", "Mainline parent for a merge commit"],
                &[],
                "Stage changes without committing",
            ),
            Reset => (
                "Reset HEAD",
                &["Commit"],
                &[
                    "Soft - keep all changes",
                    "Mixed - keep working copy but reset index",
                    "Hard - discard all changes",
                ],
                "",
            ),
            Worktree => (
                "Add worktree",
                &[
                    "Destination folder",
                    "Branch or commit",
                    "New branch name (optional)",
                ],
                &[],
                "",
            ),
            RemoveWorktree => ("Remove worktree", &["Working tree"], &[], ""),
            Submodule => (
                "Add submodule",
                &["Git URL or path", "Path inside the repository"],
                &[],
                "",
            ),
            UpdateModules => (
                "Update submodules",
                &[],
                &["Standard Git protocols", "Allow local sources"],
                "",
            ),
            Identity => ("Commit author", &["Name", "Email address"], &[], ""),
            ApplyPatch => (
                "Apply patch",
                &["Patch file"],
                &[
                    "Working tree",
                    "Working tree and index",
                    "Email patch (git am)",
                ],
                "",
            ),
            ExportRange => ("Create patch from commits", &["Save patch as"], &[], ""),
            ExportPatch => (
                "Export patch",
                &["Destination file", "Commit"],
                &["Selected commit", "Working changes", "Staged changes"],
                "",
            ),
            Ignore => ("Add ignore rule", &[".gitignore pattern"], &[], ""),
            Bisect => (
                "Find a regression with bisect",
                &["Known bad revision", "Known good revision"],
                &[],
                "",
            ),
            FlowStart => (
                "Git Flow · start branch",
                &["Name", "Base branch"],
                &["Feature", "Release", "Hotfix"],
                "",
            ),
            FlowFinish => (
                "Git Flow · finish branch",
                &["Full branch name", "Development branch", "Main branch"],
                &["Feature", "Release", "Hotfix"],
                "Delete the merged branch",
            ),
            LogRef => ("Reflog", &[], &[], ""),
            Fsck => ("Check repository integrity", &[], &[], ""),
            Gc => ("Pack Git objects", &[], &[], ""),
            Lfs => (
                "Git LFS",
                &["File pattern"],
                &[
                    "List files",
                    "Track pattern",
                    "Untrack pattern",
                    "Storage information",
                ],
                "",
            ),
            Compare => (
                "Compare revisions",
                &["Base revision", "Target revision"],
                &[],
                "",
            ),
            Browse => (
                "Browse files at revision",
                &["Branch, tag, or commit"],
                &[],
                "",
            ),
        };
        Spec {
            title,
            fields,
            modes,
            flag,
        }
    }
}
#[derive(Clone)]
pub struct Form {
    pub action: Action,
    pub values: [String; 3],
    pub mode: usize,
    pub flag: bool,
}
#[derive(Clone)]
pub struct RemoteForm {
    pub target: Form,
    pub push_url: String,
    pub pull_url: String,
    pub push_after: bool,
}

impl RemoteForm {
    pub fn run(self, root: &Path) -> Result<Done> {
        let [name, destination, source] = self.target.values.each_ref().map(|s| s.trim());
        let destination = if self.push_after || !destination.is_empty() {
            Some(branch(root, destination)?)
        } else {
            None
        };
        if self.push_after {
            revision(root, if source.is_empty() { "HEAD" } else { source })?;
        }
        // Push sets its upstream only after Git accepts it.
        let tracking = destination
            .as_deref()
            .filter(|_| !self.push_after)
            .map(|dest| (source.strip_prefix("refs/heads/").unwrap_or(source), dest));
        let mut done = add_remote(root, name, &self.pull_url, &self.push_url, tracking)?;
        done.push = self.push_after.then_some(self.target);
        Ok(done)
    }
}

fn add_remote(
    root: &Path,
    name: &str,
    pull: &str,
    push: &str,
    tracking: Option<(&str, &str)>,
) -> Result<Done> {
    let name = field(name)?;
    let pull = pull.trim();
    let push = push.trim();
    let url = field(if pull.is_empty() { push } else { pull })?;
    let push_url = if pull.is_empty() || push.is_empty() {
        None
    } else {
        Some(field(push)?)
    };
    git::add_remote(root, name, url, push_url, tracking)?;
    // The remote is already saved even if its first fetch fails.
    Ok(Done {
        remote_fetch: Some((name.into(), fetch(root, name))),
        ..Done::text(String::new())
    })
}

fn fetch(root: &Path, remote: &str) -> Result<String> {
    git::console_output(
        root,
        &[
            "fetch",
            "--prune",
            "--recurse-submodules",
            "--",
            field(remote)?,
        ],
        None,
    )
}

fn map_refspec(name: &str, from: &str, to: &str) -> Option<String> {
    if let Some((prefix, suffix)) = from.split_once('*') {
        let part = name.strip_prefix(prefix)?.strip_suffix(suffix)?;
        Some(to.replacen('*', part, 1))
    } else {
        (from == name).then(|| to.to_owned())
    }
}

pub(super) fn remote_branch_source(root: &Path, remote: &str, tracking: &str) -> Result<String> {
    let specs = git::git(
        root,
        &["config", "--get-all", &format!("remote.{remote}.fetch")],
    )?;
    let mut sources = specs.lines().filter_map(|spec| {
        let (source, destination) = spec.trim_start_matches('+').split_once(':')?;
        if !source.starts_with("refs/heads/") {
            return None;
        }
        map_refspec(tracking, destination, source)
    });
    let source = sources
        .next()
        .ok_or_else(|| format!("No branch on {remote} is configured to fetch into {tracking}."))?;
    if sources.any(|other| other != source) {
        return Err(format!("Multiple branches on {remote} map to {tracking}."));
    }
    Ok(source)
}

pub struct Done {
    pub text: String,
    pub aborted_stash: bool,
    pub opened: Option<PathBuf>,
    pub submodule_error: Option<String>,
    pub remote_fetch: Option<(String, Result<String>)>,
    pub remote_tags: Option<(String, Vec<(String, String)>)>,
    pub push: Option<Form>,
}
impl Done {
    pub fn text(s: String) -> Self {
        Self {
            text: s,
            aborted_stash: false,
            opened: None,
            submodule_error: None,
            remote_fetch: None,
            remote_tags: None,
            push: None,
        }
    }

    pub fn update_submodules(mut self, root: &Path) -> Self {
        let root = self.opened.as_deref().unwrap_or(root);
        if root.join(".gitmodules").is_file() {
            match git::console_output(
                root,
                &["submodule", "update", "--init", "--recursive", "--checkout"],
                None,
            ) {
                Ok(output) if !output.is_empty() => {
                    if !self.text.is_empty() {
                        self.text.push('\n');
                    }
                    self.text.push_str(&output);
                }
                Err(error) => self.submodule_error = Some(format!("{}\n{error}", root.display())),
                _ => {}
            }
        }
        self
    }
}
pub fn revision(root: &Path, value: &str) -> Result<String> {
    if value.trim().is_empty() {
        return Err("Enter a branch or commit.".into());
    }
    git::git(
        root,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{}^{{commit}}", value.trim()),
        ],
    )
}

fn merge_output(root: &Path, args: &[&str]) -> Result<String> {
    let primary = git::git(
        root,
        &["config", "--default", "", "--get", "gitflow.branch.master"],
    )?;
    let suppress_dest = format!("merge.suppressDest={primary}");
    let mut command = Vec::new();
    if !primary.is_empty() {
        command.extend(["-c", suppress_dest.as_str()]);
    } else if git::git(root, &["config", "--get-all", "merge.suppressDest"]).is_err() {
        // Older supported Git versions suppress only master by default.
        command.extend([
            "-c",
            "merge.suppressDest=main",
            "-c",
            "merge.suppressDest=master",
        ]);
    }
    command.extend_from_slice(args);
    git::console_output(root, &command, None)
}

pub fn merge(root: &Path, source: &str, mode: usize) -> Result<String> {
    let option = match mode {
        1 => Some("--no-ff"),
        2 => Some("--ff-only"),
        3 => Some("--squash"),
        _ if is_branch(root, source) => Some("--no-ff"),
        _ => None,
    };
    merge_with_options(root, source, option.as_slice())
}

fn is_branch(root: &Path, source: &str) -> bool {
    let branch = |name: &str| name.starts_with("refs/heads/") || name.starts_with("refs/remotes/");
    if source.starts_with("refs/") {
        return branch(source);
    }
    // Let Git disambiguate short names entered in the merge dialog.
    git::git(
        root,
        &[
            "rev-parse",
            "--symbolic-full-name",
            "--verify",
            "--end-of-options",
            source,
        ],
    )
    .is_ok_and(|name| branch(&name))
}

fn merge_with_options(root: &Path, source: &str, options: &[&str]) -> Result<String> {
    let short;
    let source = if source.starts_with("refs/") {
        short = git::git(
            root,
            &[
                "rev-parse",
                "--abbrev-ref=strict",
                "--verify",
                "--end-of-options",
                source,
            ],
        )?;
        short.as_str()
    } else {
        field(source)?
    };
    let mut args = vec!["merge", "--no-edit"];
    args.extend_from_slice(options);
    args.extend(["--", source]);
    merge_output(root, &args)
}

fn pull(root: &Path, remote: &str, source: &str, mode: usize) -> Result<String> {
    let strategy = ["--no-rebase", "--rebase", "--ff-only"][mode];
    let native = ["pull", "--prune", strategy, "--", remote, source];
    if mode != 0 {
        return git::console_output(root, &native, None);
    }
    let source_ref = if source.starts_with("refs/") {
        source.into()
    } else {
        format!("refs/heads/{source}")
    };
    let tracking = git::lines(
        root,
        &["config", "--get-all", &format!("remote.{remote}.fetch")],
    )
    .iter()
    .filter_map(|line| line.trim_start_matches('+').split_once(':'))
    .find_map(|(from, to)| map_refspec(&source_ref, from, to));
    let Some(tracking) = tracking.filter(|r| r.starts_with("refs/remotes/")) else {
        return merge_output(root, &native);
    };
    let settings = git::lines(
        root,
        &[
            "config",
            "--type=bool-or-str",
            "--get-regexp",
            r"^pull\.(ff|autostash|squash|twohead)$",
        ],
    );
    let mut options = Vec::new();
    for (key, value) in settings.iter().filter_map(|line| line.split_once(' ')) {
        match (key, value) {
            ("pull.ff", "true" | "only") => options.push("--ff"), // An explicit merge pull overrides pull.ff=only.
            ("pull.ff", "false") => options.push("--no-ff"),
            ("pull.autostash", "true") => options.push("--autostash"),
            ("pull.autostash", "false") => options.push("--no-autostash"),
            ("pull.squash", "true") => options.push("--squash"),
            ("pull.squash", "false") => options.push("--no-squash"),
            ("pull.twohead", strategies) => {
                for strategy in strategies.split_whitespace() {
                    options.extend(["-s", strategy]);
                }
            }
            _ => return Err(format!("Invalid {key} value: {value}")),
        }
    }
    let branch = git::git(root, &["branch", "--show-current"])?;
    let fetched = git::console_output(root, &["fetch", "--prune", "--", remote, source], None)?;
    if git::git(root, &["branch", "--show-current"])? != branch {
        return Err("The selected branches changed during fetch. Repeat the pull.".into());
    }
    let fetched_id = revision(root, "FETCH_HEAD")?;
    let operand = if revision(root, &tracking).as_ref() == Ok(&fetched_id) {
        &tracking
    } else {
        "FETCH_HEAD"
    };
    let merged = merge_with_options(root, operand, &options)?;
    Ok([fetched, merged]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n"))
}

pub fn apply_commits(
    root: &Path,
    action: Action,
    ids: &[String],
    parent: Option<&str>,
    stage_only: bool,
) -> Result<String> {
    let mut args = match action {
        Action::Pick => vec!["cherry-pick"],
        Action::Revert => vec!["revert", "--no-edit"],
        _ => return Err("Choose cherry-pick or revert.".into()),
    };
    if ids.is_empty() {
        return Err("Select at least one commit.".into());
    }
    if action == Action::Revert || ids.len() > 1 {
        let active = git::operation(&git::git_dir(root)?);
        if !active.is_empty() {
            return Err(format!(
                "Finish the current {active} before starting {}.",
                args[0]
            ));
        }
    }
    if action == Action::Revert
        && !git::execute(
            root,
            &["status", "--porcelain", "-z", "--untracked-files=normal"],
            None,
        )?
        .is_empty()
    {
        let subject = if let [id] = ids {
            format!(
                "\"{}\"",
                git::git(
                    root,
                    &["show", "--no-show-signature", "-s", "--format=%s", id]
                )?
            )
        } else {
            format!("{} commits", ids.len())
        };
        git::console_output(
            root,
            &[
                "stash",
                "push",
                "--include-untracked",
                "-m",
                &format!("Auto stash before revert of {subject}"),
            ],
            None,
        )?;
    }
    if stage_only {
        args.push("--no-commit");
    }
    if let Some(parent) = parent {
        args.extend(["-m", parent]);
    }
    let output = if let [id] = ids {
        args.push(id);
        git::console_output(root, &args, None)?
    } else {
        args.push("--stdin");
        let revisions = ids.join("\n") + "\n";
        git::console_output(root, &args, Some(revisions.as_bytes()))?
    };
    if action == Action::Revert && stage_only {
        // A successful --no-commit revert can leave REVERT_HEAD on a clean application.
        git::git(root, &["revert", "--quit"])?;
    }
    Ok(output)
}
fn field(v: &str) -> Result<&str> {
    let v = v.trim();
    if v.is_empty() {
        return Err("Fill in the required field.".into());
    }
    if v.starts_with('-') || v.contains(['\0', '\r', '\n']) {
        return Err("Names cannot start with a hyphen or contain a line break.".into());
    }
    Ok(v)
}
fn branch(root: &Path, v: &str) -> Result<String> {
    let s = field(v)?.trim_start_matches("refs/heads/");
    git::git(root, &["check-ref-format", "--branch", s])?;
    Ok(s.to_owned())
}
pub fn ext_path(v: &str) -> PathBuf {
    let s = v.trim();
    if s == "~" || s.starts_with("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(s.strip_prefix("~/").unwrap_or(""));
        }
    }
    PathBuf::from(s)
}
impl Form {
    pub fn identity(root: &Path, global: bool) -> Result<Self> {
        let identity = git::Identity::read(root, global)?;
        Ok(Self {
            action: Action::Identity,
            values: [identity.name, identity.email, identity.signing.scoped],
            flag: global,
            mode: usize::from(identity.signing.inherited),
        })
    }

    pub fn kind(&self) -> R {
        use Action::*;
        match self.action {
            Branch if self.flag => R::Switch,
            Branch | DeleteBranch | RenameBranch | Tag | AnnotatedTag | DeleteTag
            | FastForwardBranch => R::Refs,
            Checkout => R::Switch,
            Merge | Rebase | Pick | Revert | Pull => R::Move,
            Reset => [R::Soft, R::Mixed, R::Hard][self.mode],
            _ => R::None,
        }
    }
    pub fn reset(&self, root: &Path, modules: &[git::DirtySubmodule]) -> Result<String> {
        let [target, head, branch] = self.values.each_ref().map(|s| s.trim());
        if !head.is_empty()
            && (revision(root, "HEAD")? != head
                || git::git(root, &["branch", "--show-current"])? != branch)
        {
            return Err("The checked-out branch or history changed. Reopen the reset menu.".into());
        }
        let id = revision(root, target)?;
        if self.mode == 2 {
            git::protect_untracked(root, &id)?;
            git::discard_submodules(modules)?;
        }
        git::console_output(
            root,
            &["reset", ["--soft", "--mixed", "--hard"][self.mode], &id],
            None,
        )
    }

    pub fn run(&self, root: &Path) -> Result<Done> {
        use Action::*;
        let [a, b, c] = self.values.each_ref().map(|s| s.trim());
        let g = |argv: &[&str]| git::console_output(root, argv, None);
        let text = match self.action {
            Init | Clone => {
                let dest = ext_path(if self.action == Clone {
                    field(b)?
                } else {
                    field(a)?
                });
                let dest = if dest.is_absolute() {
                    dest
                } else {
                    root.join(dest)
                };
                let text = if self.action == Init {
                    fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
                    git::console_output(&dest, &["init", "-b", "main"], None)?
                } else {
                    git::console_output(
                        root,
                        &[
                            OsString::from("clone"),
                            "--".into(),
                            field(a)?.into(),
                            dest.as_os_str().to_owned(),
                        ],
                        None,
                    )?
                };
                return Ok(Done {
                    opened: Some(git::root_at(&dest)?),
                    ..Done::text(text)
                });
            }
            Branch => {
                let name = branch(root, a)?;
                let id = revision(root, b)?;
                if self.flag {
                    g(&["switch", "-c", &name, &id])?
                } else {
                    g(&["branch", &name, &id])?
                }
            }
            Checkout => {
                let s = field(a)?.trim_start_matches("refs/heads/");
                if git::git(root, &["show-ref", "--verify", &format!("refs/heads/{s}")]).is_ok() {
                    g(&["switch", "--", s])?
                } else if let Some(remote) = s.strip_prefix("refs/remotes/") {
                    g(&["switch", "--track", remote])?
                } else {
                    let id = revision(root, s)?;
                    g(&["switch", "--detach", &id])?
                }
            }
            RenameBranch => g(&["branch", "-m", &branch(root, a)?, &branch(root, b)?])?,
            DeleteBranch => {
                let name = &self.values[0];
                let full = format!("refs/heads/{name}");
                if git::git(root, &["show-ref", "--verify", "--hash", &full])? != b {
                    return Err("The branch changed. Reopen the confirmation.".into());
                }
                g(&["branch", if self.flag { "-D" } else { "-d" }, "--", name])?
            }
            Merge => {
                if !b.is_empty()
                    && (revision(root, "HEAD")? != b
                        || git::git(root, &["branch", "--show-current"])? != c)
                {
                    return Err("The checked-out branch changed. Reopen the merge menu.".into());
                }
                merge(root, a, self.mode)?
            }
            Rebase => {
                let id = revision(root, a)?;
                let mut v = vec!["rebase", "--autostash"];
                if self.flag {
                    v.push("--rebase-merges")
                }
                v.push(&id);
                g(&v)?
            }
            Tag | AnnotatedTag => {
                let id = revision(root, b)?;
                let name = field(a)?;
                g(&["check-ref-format", &format!("refs/tags/{name}")])?;
                if self.action == AnnotatedTag && c.is_empty() {
                    return Err("Enter an annotation for the tag.".into());
                } else if c.is_empty() {
                    g(&["tag", name, &id])?
                } else {
                    g(&["tag", "-a", "-m", c, name, &id])?
                }
            }
            DeleteTag => {
                let name = field(a)?;
                let full = format!("refs/tags/{name}");
                let mut done = if b.is_empty() {
                    Done::text(g(&["tag", "-d", "--", name])?)
                } else {
                    Done::text(g(&["update-ref", "-d", &full, b])?)
                };
                let mut targets = Vec::new();
                for remote in git::git(root, &["remote"])?.lines() {
                    if let Ok(refs) = git::git(root, &["ls-remote", "--refs", "--", remote, &full])
                    {
                        if let Some((id, _)) = refs
                            .lines()
                            .filter_map(|r| r.split_once('\t'))
                            .find(|(_, r)| *r == full)
                        {
                            targets.push((remote.to_owned(), id.to_owned()));
                        }
                    }
                }
                if !targets.is_empty() {
                    done.remote_tags = Some((name.to_owned(), targets));
                }
                return Ok(done);
            }
            Stash => {
                let mut v = vec!["stash", "push"];
                if self.flag {
                    v.push("--include-untracked")
                }
                if self.mode == 1 {
                    v.push("--keep-index")
                }
                if self.mode == 2 {
                    v.push("--staged")
                }
                if !a.is_empty() {
                    v.extend(["-m", a])
                }
                g(&v)?
            }
            Pop | ApplyStash | DropStash => {
                let id = revision(root, field(a)?)?;
                if !b.is_empty() && id != b {
                    return Err("The selected stash changed. Select it again.".into());
                }
                let mut v = vec![
                    "stash",
                    if self.action == Pop {
                        "pop"
                    } else if self.action == ApplyStash {
                        "apply"
                    } else {
                        "drop"
                    },
                ];
                if self.flag && self.action != DropStash {
                    v.push("--index")
                }
                v.push(a);
                if self.action == DropStash {
                    g(&v)?
                } else {
                    git::apply_stash(root, &v, &id, b.is_empty() || c == "dirty")?
                }
            }
            Fetch => fetch(root, a)?,
            Pull => {
                if !c.is_empty()
                    && git::git(root, &["symbolic-ref", "-q", "HEAD"]).as_deref() != Ok(c)
                {
                    return Err(
                        "The checked-out branch changed. Reopen the branch menu to pull.".into(),
                    );
                }
                pull(root, field(a)?, field(b)?, self.mode)?
            }
            FastForwardBranch => {
                let source = branch(root, b)?;
                let local = branch(root, c)?;
                g(&["show-ref", "--verify", &format!("refs/heads/{local}")])?;
                g(&[
                    "fetch",
                    "--prune",
                    "--recurse-submodules",
                    "--",
                    field(a)?,
                    &format!("refs/heads/{source}:refs/heads/{local}"),
                ])?
            }
            Push => {
                let source = if c.is_empty() {
                    "HEAD".into()
                } else {
                    format!("refs/heads/{}", branch(root, c)?)
                };
                let destination = format!("refs/heads/{}", branch(root, b)?);
                let target = format!("{source}:{destination}");
                let mut v = vec!["push"];
                let lease;
                if self.mode == 1 {
                    v.push("--force-with-lease");
                } else if self.mode == 2 {
                    // The user accepted the changed remote. Protect anything published after this new check.
                    let url = git::git(root, &["remote", "get-url", "--push", "--", field(a)?])?;
                    let refs = git::git(root, &["ls-remote", "--refs", "--", &url, &destination])?;
                    let expected = refs
                        .lines()
                        .filter_map(|r| r.split_once('\t'))
                        .find(|(_, r)| *r == destination)
                        .map_or("", |(id, _)| id);
                    lease = format!("--force-with-lease={destination}:{expected}");
                    v.push(&lease);
                }
                if self.flag {
                    v.push("-u")
                }
                v.extend([field(a)?, &target]);
                g(&v)?
            }
            AddRemote => return add_remote(root, a, b, c, None),
            EditRemote => g(&["remote", "set-url", field(a)?, field(b)?])?,
            DeleteRemote => g(&["remote", "remove", field(a)?])?,
            DeleteRemoteBranch => {
                let [remote, source, _] = self.values.each_ref().map(String::as_str);
                if !source.starts_with("refs/heads/") {
                    return Err("Select a branch on the remote.".into());
                }
                g(&["check-ref-format", source])?;
                let expected = field(c)?;
                g(&["remote", "get-url", "--push", "--", remote])?;
                g(&[
                    "push",
                    "--no-follow-tags",
                    &format!("--force-with-lease={source}:{expected}"),
                    "--delete",
                    "--",
                    remote,
                    source,
                ])?
            }
            RenameRemote => g(&["remote", "rename", field(a)?, field(b)?])?,
            Upstream if !c.is_empty() => {
                git::set_upstream(root, &branch(root, a)?, field(c)?, &branch(root, b)?)?;
                String::new()
            }
            Upstream => g(&[
                "branch",
                &format!("--set-upstream-to={}", field(b)?),
                &branch(root, a)?,
            ])?,
            Pick | Revert => {
                let id = revision(root, a)?;
                let parents = git::git(root, &["rev-list", "--parents", "-n", "1", &id])?
                    .split_whitespace()
                    .count()
                    - 1;
                let parent = if parents > 1 {
                    b.parse::<usize>()
                        .ok()
                        .filter(|n| *n > 0 && *n <= parents)
                        .ok_or_else(|| format!("Enter a parent number from 1 to {parents}."))?;
                    Some(b)
                } else {
                    None
                };
                apply_commits(root, self.action, &[id], parent, self.flag)?
            }
            Reset => self.reset(root, &[])?,
            Worktree => {
                let mut v = vec!["worktree", "add"];
                if !c.is_empty() {
                    branch(root, c)?;
                    v.extend(["-b", c])
                }
                v.extend(["--", field(a)?, field(b)?]);
                return Ok(Done::text(g(&v)?).update_submodules(&root.join(a)));
            }
            RemoveWorktree => {
                let path = field(a)?;
                if self.flag {
                    let target = root.join(path);
                    if revision(&target, "HEAD")? != b
                        || git::git(&target, &["branch", "--show-current"])? != c
                    {
                        return Err("The worktree changed. Select it again.".into());
                    }
                    g(&["worktree", "remove", "--force", "--force", "--", path])?
                } else {
                    g(&["worktree", "remove", "--", path])?
                }
            }
            Submodule => {
                let source = field(a)?;
                let dest = field(b)?;
                if Path::new(dest).is_absolute()
                    || Path::new(dest)
                        .components()
                        .any(|v| matches!(v, std::path::Component::ParentDir))
                {
                    return Err("Choose a path inside the current repository.".into());
                }
                if Path::new(source).is_dir() || root.join(source).is_dir() {
                    g(&[
                        "-c",
                        "protocol.file.allow=always",
                        "submodule",
                        "add",
                        "--",
                        source,
                        dest,
                    ])?
                } else {
                    g(&["submodule", "add", "--", source, dest])?
                }
            }
            UpdateModules => {
                let mut v = if self.mode == 1 {
                    vec!["-c", "protocol.file.allow=always"]
                } else {
                    Vec::new()
                };
                v.extend(["submodule", "update", "--init", "--recursive"]);
                g(&v)?
            }
            Identity => {
                git::Identity::save(root, self.flag, a, b, c)?;
                String::new()
            }
            ApplyPatch => {
                let mut v = if self.mode == 2 {
                    vec!["am"]
                } else {
                    vec!["apply"]
                };
                if self.mode == 1 {
                    v.push("--index")
                }
                v.extend(["--", field(a)?]);
                g(&v)?
            }
            ExportPatch | ExportRange => {
                let id = if self.action == ExportPatch && self.mode == 0 {
                    revision(root, b)?
                } else {
                    String::new()
                };
                let argv = match self.mode {
                    _ if self.action == ExportRange => vec![
                        "diff",
                        "--binary",
                        "--no-ext-diff",
                        "--no-textconv",
                        b,
                        c,
                        "--",
                    ],
                    // format-patch skips merges and can export an entirely different commit.
                    0 => vec![
                        "show",
                        "--no-show-signature",
                        "--format=email",
                        "--patch",
                        "--binary",
                        "--no-ext-diff",
                        "--no-textconv",
                        "--diff-merges=first-parent",
                        "--root",
                        &id,
                        "--",
                    ],
                    1 => vec!["diff", "--binary"],
                    _ => vec!["diff", "--cached", "--binary"],
                };
                let bytes = git::execute(root, &argv, None)?;
                let dest = ext_path(field(a)?);
                let f = if dest.is_absolute() {
                    dest
                } else {
                    root.join(dest)
                };
                let mut out = fs::OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(f)
                    .map_err(|e| e.to_string())?;
                use std::io::Write;
                out.write_all(&bytes).map_err(|e| e.to_string())?;
                String::new()
            }
            Ignore => {
                if a.is_empty() || a.contains(['\r', '\n', '\0']) {
                    return Err("Enter one ignore pattern.".into());
                }
                let path = Path::new(&self.values[1]);
                if self.flag {
                    let indexed =
                        git::execute(root, &git::with_path(&["ls-files", "--stage"], path), None)?;
                    if indexed.is_empty() || git::txt(&indexed) != self.values[2] {
                        return Err(
                            "The tracked file changed. Review it before ignoring it.".into()
                        );
                    }
                }
                let mut editor = crate::edit::Editor::load(root, ".gitignore".into())?;
                if !editor.text.is_empty() && !editor.text.ends_with('\n') {
                    editor.text.push('\n');
                }
                editor.text.push_str(a);
                editor.text.push('\n');
                editor.save(root)?;
                if self.flag {
                    if let Err(error) =
                        git::execute(root, &git::with_path(&["rm", "--cached"], path), None)
                    {
                        crate::edit::write_working_file(
                            root,
                            Path::new(".gitignore"),
                            Some(editor.text.as_bytes()),
                            editor.original.as_deref(),
                        )?;
                        return Err(error);
                    }
                }
                String::new()
            }
            Bisect => g(&["bisect", "start", &revision(root, a)?, &revision(root, b)?])?,
            FlowStart => {
                let name = format!(
                    "{}/{}",
                    ["feature", "release", "hotfix"][self.mode],
                    field(a)?
                );
                branch(root, &name)?;
                g(&["switch", "-c", &name, &revision(root, b)?])?
            }
            FlowFinish => {
                let work = branch(root, a)?;
                let develop = branch(root, b)?;
                let main = branch(root, c)?;
                let targets = if self.mode == 0 || main == develop {
                    vec![develop]
                } else {
                    vec![main, develop]
                };
                if targets.contains(&work) {
                    return Err(
                        "Choose a target branch different from the branch being finished.".into(),
                    );
                }
                for target in &targets {
                    g(&["show-ref", "--verify", &format!("refs/heads/{target}")])?;
                }
                revision(root, &work)?;
                for target in targets {
                    g(&["switch", &target])?;
                    let mut message = format!("Merge branch '{work}'");
                    if target != "master" {
                        message.push_str(&format!(" into {target}"));
                    }
                    g(&[
                        "merge",
                        "--no-ff",
                        "--no-edit",
                        "-m",
                        &message,
                        "--",
                        &format!("refs/heads/{work}"),
                    ])?;
                }
                if self.flag {
                    g(&["branch", "-d", &work])?
                } else {
                    String::new()
                }
            }
            LogRef => g(&["reflog", "--all", "--date=short", "--format=%h  %gd  %gs"])?,
            Fsck => g(&["fsck", "--full"])?,
            Gc => g(&["gc"])?,
            Lfs => match self.mode {
                0 => g(&["lfs", "ls-files"])?,
                1 => {
                    let pattern = field(a)?;
                    g(&["lfs", "install", "--local"])?;
                    g(&["lfs", "track", "--", pattern])?
                }
                2 => g(&["lfs", "untrack", "--", field(a)?])?,
                _ => g(&["lfs", "env"])?,
            },
            EditFile | RebasePlan | Compare | Browse => {
                return Err("Open the revision view.".into())
            }
        };
        Ok(Done::text(text))
    }
}
