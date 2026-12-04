use crate::{
    git::{self, Commit, Repo, Result},
    operations::revision,
};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Serialize, Deserialize)]
pub struct Row {
    pub id: String,
    pub message: String,
    pub op: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Plan {
    pub head: String,
    #[serde(default)]
    branch: Option<String>,
    pub base: Option<String>,
    pub rows: Vec<Row>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum CommitAction {
    Reword,
    Drop,
    MoveUp,
    MoveDown,
}

impl CommitAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Reword => "Edit commit message",
            Self::Drop => "Drop commit",
            Self::MoveUp => "Move commit up",
            Self::MoveDown => "Move commit down",
        }
    }

    pub fn available(self, history: &[&Commit], depth: usize) -> bool {
        let Some(commit) = history.get(depth) else {
            return false;
        };
        let single_parent = commit.parents.len() == 1;
        match self {
            Self::Reword => depth == 0 || single_parent && depth + 1 < history.len(),
            Self::Drop => depth == 0 && single_parent,
            Self::MoveUp => depth > 0 && single_parent && depth + 1 < history.len(),
            Self::MoveDown => {
                single_parent
                    && (depth == 0 || depth + 2 < history.len())
                    && history.get(depth + 1).is_some_and(|p| p.parents.len() == 1)
            }
        }
    }
}

#[derive(Clone)]
pub struct CommitEdit {
    pub action: CommitAction,
    pub branch: String,
    pub plan: Plan,
    pub select_depth: usize,
}

impl CommitEdit {
    pub fn new(repo: &Repo, id: &str, action: CommitAction) -> Result<Self> {
        let history = repo.linear_history();
        let depth = history
            .iter()
            .position(|c| c.id == id)
            .filter(|&i| action.available(&history, i))
            .ok_or("This action is unavailable for the selected commit.")?;
        if !repo.can_edit_history() {
            return Err("Choose a local branch with no operation in progress.".into());
        }
        let oldest = depth + usize::from(action == CommitAction::MoveDown);
        let mut rows: Vec<_> = history[..=oldest]
            .iter()
            .rev()
            .map(|c| Row {
                id: c.id.clone(),
                message: c.subject.clone(),
                op: "pick".into(),
            })
            .collect();
        let select_depth = match action {
            CommitAction::Reword => {
                rows[0].op = "reword".into();
                rows[0].message = git::git(
                    &repo.root,
                    &["show", "--no-show-signature", "-s", "--format=%B", id],
                )?;
                depth
            }
            CommitAction::Drop => 0,
            CommitAction::MoveUp | CommitAction::MoveDown => {
                rows.swap(0, 1);
                if action == CommitAction::MoveUp {
                    depth - 1
                } else {
                    depth + 1
                }
            }
        };
        Ok(Self {
            action,
            branch: repo.branch.clone(),
            plan: Plan {
                head: repo.head.clone(),
                branch: Some(repo.branch.clone()),
                base: history[oldest].parents.first().cloned(),
                rows,
            },
            select_depth,
        })
    }

    pub fn run(&self, root: &Path) -> Result<String> {
        if git::git(root, &["branch", "--show-current"])? != self.branch
            || revision(root, "HEAD")? != self.plan.head
            || !git::operation(&git::git_dir(root)?).is_empty()
        {
            return Err(
                "The checked-out branch or history changed. Choose the commit again.".into(),
            );
        }
        match self.action {
            CommitAction::Drop => {
                let parent = self
                    .plan
                    .base
                    .as_deref()
                    .ok_or("This commit has no parent.")?;
                // Switching transactionally keeps unrelated staged and working changes.
                git::console_output(
                    root,
                    &[
                        "switch",
                        "--no-overwrite-ignore",
                        "-C",
                        &self.branch,
                        parent,
                    ],
                    None,
                )
            }
            CommitAction::Reword if self.plan.rows[0].id == self.plan.head => {
                let message = &self.plan.rows[0].message;
                if message.trim().is_empty() {
                    return Err("Enter a commit message.".into());
                }
                git::console_output(
                    root,
                    &["commit", "--amend", "--only", "--allow-empty", "-F", "-"],
                    Some(message.as_bytes()),
                )
            }
            _ => self.plan.start(root),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum BlockAction {
    Squash,
    Drop,
    MoveUp,
    MoveDown,
}

pub struct SelectedHistory<'a> {
    history: Vec<&'a Commit>,
    depths: Vec<usize>,
}

impl<'a> SelectedHistory<'a> {
    pub fn selected(repo: &'a Repo, ids: &[String]) -> Option<Self> {
        if !repo.can_edit_history() || ids.len() < 2 {
            return None;
        }
        let history = repo.linear_history();
        let mut chain = history.iter().enumerate();
        let depths = ids
            .iter()
            .map(|id| {
                chain
                    .find(|(_, c)| c.id == *id && c.parents.len() <= 1)
                    .map(|(depth, _)| depth)
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self { history, depths })
    }

    pub fn actions(&self) -> [(BlockAction, String, bool); 4] {
        let n = self.depths.len();
        let first = self.depths[0];
        let last = self.depths[n - 1];
        let consecutive = last - first + 1 == n;
        [
            (
                BlockAction::Squash,
                format!("Squash {n} commits"),
                consecutive,
            ),
            (
                BlockAction::Drop,
                format!("Drop {n} commits"),
                !self.history[last].parents.is_empty(),
            ),
            (
                BlockAction::MoveUp,
                format!("Move {n} commits up"),
                consecutive && first > 0,
            ),
            (
                BlockAction::MoveDown,
                format!("Move {n} commits down"),
                consecutive
                    && self
                        .history
                        .get(last + 1)
                        .is_some_and(|c| c.parents.len() == 1),
            ),
        ]
    }

    pub fn plan(&self, repo: &Repo, action: BlockAction) -> Result<Plan> {
        if !self
            .actions()
            .into_iter()
            .any(|(op, _, enabled)| op == action && enabled)
        {
            return Err("This action is unavailable for the selected commits.".into());
        }
        let n = self.depths.len();
        let end = self.depths[n - 1] + usize::from(matches!(action, BlockAction::MoveDown));
        let base = self.history[end].parents.first().map(String::as_str);
        let mut plan = Plan::load(&repo.root, base)?;
        let expected = self.history[..=end].iter().rev().map(|c| &c.id);
        if plan.head != repo.head
            || plan.branch.as_ref() != Some(&repo.branch)
            || !plan.rows.iter().map(|r| &r.id).eq(expected)
        {
            return Err("The checked-out history changed. Reopen the commit menu.".into());
        }
        let rows = &mut plan.rows;
        match action {
            BlockAction::Squash => {
                for row in &mut rows[1..n] {
                    row.op = "squash".into();
                }
            }
            BlockAction::Drop => {
                for depth in &self.depths {
                    rows[end - depth].op = "drop".into();
                }
            }
            BlockAction::MoveUp => rows[..=n].rotate_right(1),
            BlockAction::MoveDown => rows[..=n].rotate_left(1),
        }
        Ok(plan)
    }
}

impl Plan {
    pub fn load(root: &Path, base: Option<&str>) -> Result<Self> {
        let head = revision(root, "HEAD")?;
        let base = base.map(|s| revision(root, s)).transpose()?;
        if let Some(b) = &base {
            git::git(root, &["merge-base", b, &head])
                .map_err(|_| "The branches must have a common ancestor.".to_string())?;
        }
        let range = base
            .as_ref()
            .map(|b| format!("{b}..{head}"))
            .unwrap_or_else(|| head.clone());
        let b = git::execute(
            root,
            &[
                "log",
                "--no-show-signature",
                "--reverse",
                "--topo-order",
                "--no-merges",
                "-z",
                "--format=%H%x00%B",
                &range,
            ],
            None,
        )?;
        let v: Vec<_> = b.split(|c| *c == 0).collect();
        let rows: Vec<_> = v
            .as_chunks::<2>()
            .0
            .iter()
            .map(|f| Row {
                id: git::txt(f[0]),
                message: git::txt(f[1]).trim_end().into(),
                op: "pick".into(),
            })
            .collect();
        if rows.is_empty() {
            return Err("There are no commits in the selected range.".into());
        }
        let branch = git::git(root, &["branch", "--show-current"])?;
        Ok(Self {
            head,
            branch: Some(branch),
            base,
            rows,
        })
    }
    pub fn start(&self, root: &Path) -> Result<String> {
        if revision(root, "HEAD")? != self.head
            || self
                .branch
                .as_ref()
                .is_some_and(|b| git::git(root, &["branch", "--show-current"]).as_ref() != Ok(b))
        {
            return Err(
                "The checked-out branch or HEAD has changed. Reopen the plan to continue.".into(),
            );
        }
        if self
            .rows
            .iter()
            .find(|r| r.op != "drop")
            .is_some_and(|r| matches!(r.op.as_str(), "squash" | "fixup"))
        {
            return Err("Choose pick, reword, or edit for the first commit.".into());
        }
        if self
            .rows
            .iter()
            .any(|r| r.op == "reword" && r.message.trim().is_empty())
        {
            return Err("Enter a new commit message.".into());
        }
        let dir = git::git_dir(root)?;
        if dir.join("rebase-merge").exists() || dir.join("rebase-apply").exists() {
            return Err("Finish the current rebase first.".into());
        }
        let mut f = tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
        serde_json::to_writer(&mut f, self).map_err(|e| e.to_string())?;
        f.persist(dir.join("gitgui-rebase.json"))
            .map_err(|e| e.to_string())?;
        let mut a = vec!["rebase", "-i", "--no-autosquash", "--no-update-refs"];
        if let Some(b) = &self.base {
            a.push(b)
        } else {
            a.push("--root")
        }
        run(root, &a)
    }
}
pub fn run(root: &Path, args: &[&str]) -> Result<String> {
    let mut cmd = git::console_command(root);
    let dir = git::git_dir(root)?;
    let plan = dir.join("gitgui-rebase.json");
    if plan.is_file() && args.first() == Some(&"rebase") {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        // With an explicitly invoked glibc loader, /proc/self/exe points to ld-linux.
        #[cfg(target_os = "linux")]
        let exe = std::env::var_os("APPDIR")
            .and_then(|dir| fs::canonicalize(dir).ok())
            .filter(|dir| exe.starts_with(dir.join("usr/lib/glibc")))
            .map_or(exe, |dir| dir.join("AppRun"));
        // Git needs the application's editor entry point when running the unit-test harness.
        #[cfg(test)]
        let exe = {
            let binary_name = format!("{}{}", crate::APP_NAME, std::env::consts::EXE_SUFFIX);
            exe.ancestors()
                .skip(1)
                .map(|dir| dir.join(&binary_name))
                .find(|bin| bin.is_file())
                .ok_or("Build GitGui before testing Git editor callbacks.")?
        };
        let path = git::shell_quote(&plan.to_string_lossy());
        let exe = git::shell_quote(&exe.to_string_lossy());
        cmd.env(
            "GIT_SEQUENCE_EDITOR",
            format!("{exe} --sequence-editor {path}"),
        );
        cmd.env("GIT_EDITOR", format!("{exe} --message-editor {path}"));
    }
    let out = git::run(cmd, args, None, true);
    if !dir.join("rebase-merge").exists() && !dir.join("rebase-apply").exists() {
        let _ = fs::remove_file(plan);
    }
    out.map(|b| git::txt(&b))
}
pub fn editor(mode: &str, args: &[OsString]) -> Result<()> {
    if args.len() != 2 {
        return Err("The plan files are missing.".into());
    }
    let path = PathBuf::from(&args[0]);
    let dest = PathBuf::from(&args[1]);
    let plan: Plan = serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if mode == "--sequence-editor" {
        let mut s = String::new();
        for r in plan.rows {
            if !matches!(
                r.op.as_str(),
                "pick" | "edit" | "reword" | "squash" | "fixup" | "drop"
            ) || !matches!(r.id.len(), 40 | 64)
                || !r.id.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(
                    "The plan contains an unknown operation or an invalid commit ID.".into(),
                );
            }
            s.push_str(&format!("{} {}\n", r.op, r.id));
        }
        return fs::write(dest, s).map_err(|e| e.to_string());
    }
    let done = fs::read_to_string(
        path.parent()
            .unwrap_or(Path::new("."))
            .join("rebase-merge/done"),
    )
    .unwrap_or_default();
    if let Some(line) = done.lines().rev().find(|l| !l.trim().is_empty()) {
        let mut parts = line.split_whitespace();
        if matches!(parts.next(), Some("reword" | "r")) {
            if let Some(sha) = parts.next() {
                if let Some(row) = plan.rows.iter().find(|r| r.id.starts_with(sha)) {
                    return fs::write(dest, format!("{}\n", row.message.trim_end()))
                        .map_err(|e| e.to_string());
                }
            }
        }
    }
    Ok(())
}
