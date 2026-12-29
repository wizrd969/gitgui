use super::*;
use std::{fs, time::SystemTime};

// Unlike merge and revert, a conflicted stash apply has no Git operation to abort.
// Keep the affected paths in this worktree's Git directory until the last conflict clears.
const MARKER: &str = "gitgui-stash-restore";

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StashRestore {
    #[serde(default)]
    pub message: String,
    head: String,
    branch: String,
    auto_merge: Option<String>,
    conflicts: HashSet<Vec<u8>>,
    tracked: HashSet<Vec<u8>>,
    untracked: Vec<(Vec<u8>, SystemTime)>,
    local: Option<(String, Vec<Vec<u8>>)>,
}

fn tracked_changes(root: &Path) -> Result<Vec<Change>> {
    // Keep both sides of renames separate so an unrelated file can never be paired with one.
    let args = ["status", "--porcelain", "--no-renames", "-z", "-uno"];
    Ok(parse_status(&execute(root, &args, None)?))
}

pub fn apply_stash(root: &Path, args: &[&str], id: &str, allow_dirty: bool) -> Result<String> {
    let files = parse_status(&execute(root, &["status", "--porcelain", "-z"], None)?);
    if files.iter().any(|f| f.staged() || f.conflict()) {
        return Err(
            "Cannot apply stash while anything is staged. Stash, commit, or unstage first.".into(),
        );
    }
    if !allow_dirty && files.iter().any(Change::unstaged) {
        return Err("The working tree changed. Select the stash again.".into());
    }
    let incoming = execute(
        root,
        &[
            "diff",
            "--name-only",
            "--no-renames",
            "--diff-filter=d",
            "-z",
            &format!("{id}^1"),
            id,
            "--",
        ],
        None,
    )?;
    let incoming: Vec<_> = incoming
        .split(|&b| b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| PathBuf::from(os(p)))
        .filter(|p| root.join(p).symlink_metadata().is_ok())
        .collect();
    if !incoming.is_empty() {
        protect_ignored(
            root,
            &incoming.iter().map(PathBuf::as_path).collect(),
            "restoring the stash",
        )?;
    }
    let dir = git_dir(root)?;
    let head = git(root, &["rev-parse", "--verify", "HEAD"])?;
    let branch = git(root, &["branch", "--show-current"])?;
    // Git can recreate a locally deleted file. Preserve unstaged content without
    // adding an entry to the stash list or changing the selected stash number.
    let local = if files.iter().any(|f| f.x != '?') {
        git(root, &["stash", "create"])?
    } else {
        String::new()
    };
    // Stashes made with -u or -a have a third parent. Never remove a file that
    // was already here, even if Git reports a collision while restoring it.
    let mut missing = vec![];
    if let Ok(tree) = git(root, &["rev-parse", "--verify", &format!("{id}^3")]) {
        let paths = execute(root, &["ls-tree", "-rz", "--name-only", &tree], None)?;
        for path in paths.split(|&b| b == 0).filter(|p| !p.is_empty()) {
            if fs::symlink_metadata(root.join(os(path)))
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            {
                missing.push(path.to_vec());
            }
        }
    }
    let result = console_output(root, args, None);
    if result.is_ok() {
        return result;
    }
    let after = tracked_changes(root)?;
    if !after.iter().any(Change::conflict) {
        return result;
    }
    // A conflicting apply leaves even cleanly applied paths in the index.
    let tracked: HashSet<_> = after
        .iter()
        .filter(|f| f.staged() || f.conflict())
        .map(|f| f.path.as_os_str().as_encoded_bytes().to_vec())
        .collect();
    let local = (!local.is_empty()).then(|| {
        let paths = files
            .iter()
            .filter(|f| f.x != '?' && tracked.contains(f.path.as_os_str().as_encoded_bytes()))
            .map(|f| f.path.as_os_str().as_encoded_bytes().to_vec())
            .collect();
        (local, paths)
    });
    // The reflog subject flattens line breaks. Use the original commit for the draft.
    let message = git(
        root,
        &["show", "-s", "--no-show-signature", "--format=%B", id, "--"],
    )
    .unwrap_or_default();
    let (_, message) = Stash::split_subject(&message);
    let restore = StashRestore {
        message: message.into(),
        head,
        branch,
        auto_merge: fs::read_to_string(dir.join("AUTO_MERGE")).ok(),
        conflicts: after
            .iter()
            .filter(|f| f.conflict())
            .map(|f| f.path.as_os_str().as_encoded_bytes().to_vec())
            .collect(),
        tracked,
        untracked: missing
            .into_iter()
            .filter_map(|path| {
                let modified = fs::symlink_metadata(root.join(os(&path)))
                    .ok()?
                    .modified()
                    .ok()?;
                Some((path, modified))
            })
            .collect(),
        local,
    };
    let marker = tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
    serde_json::to_writer(&marker, &restore).map_err(|e| e.to_string())?;
    marker
        .persist(dir.join(MARKER))
        .map_err(|e| e.to_string())?;
    result
}

impl StashRestore {
    pub(super) fn read(dir: &Path) -> Option<Self> {
        serde_json::from_slice(&fs::read(dir.join(MARKER)).ok()?).ok()
    }

    pub(super) fn active(
        &self,
        dir: &Path,
        head: &str,
        branch: &str,
        changes: &[Change],
        op: &str,
    ) -> bool {
        if !op.is_empty()
            || self.head != head
            || self.branch != branch
            || self.auto_merge != fs::read_to_string(dir.join("AUTO_MERGE")).ok()
            || !changes.iter().any(Change::conflict)
            || changes.iter().filter(|f| f.conflict()).any(|f| {
                !self
                    .conflicts
                    .contains(f.path.as_os_str().as_encoded_bytes())
            })
        {
            if Self::read(dir).as_ref() == Some(self) {
                let _ = fs::remove_file(dir.join(MARKER));
            }
            return false;
        }
        true
    }

    pub fn abort(&self, root: &Path) -> Result<String> {
        let repo = Repo::read(root, 1)?;
        if repo.stash_restore.as_ref() != Some(self) {
            return Err(
                "The stash restore has changed. Refresh the repository and try again.".into(),
            );
        }
        let mut paths = tracked_changes(root)?;
        paths.retain(|f| self.tracked.contains(f.path.as_os_str().as_encoded_bytes()));
        for f in &paths {
            if f.unstaged()
                && !self
                    .conflicts
                    .contains(f.path.as_os_str().as_encoded_bytes())
            {
                return Err(format!(
                    "Save your new edits to {} before aborting the restore.",
                    f.path.display()
                ));
            }
        }
        discard_paths(&repo, &paths, &[])?;
        if let Some((tree, local)) = &self.local {
            let files: Vec<_> = local.iter().map(|p| PathBuf::from(os(p))).collect();
            restore_paths(root, tree, files.iter().map(PathBuf::as_path), false)?;
        }
        let files: Vec<_> = self
            .untracked
            .iter()
            .filter_map(|(path, original)| {
                let path = os(path);
                let modified = fs::symlink_metadata(root.join(&path))
                    .ok()?
                    .modified()
                    .ok()?;
                (modified == *original).then_some(path)
            })
            .collect();
        discard_untracked(
            root,
            &files.iter().map(OsString::as_os_str).collect::<Vec<_>>(),
        )?;
        if let Some(tree) = &self.auto_merge {
            git(root, &["update-ref", "-d", "AUTO_MERGE", tree.trim()])?;
        }
        let marker = git_dir(root)?.join(MARKER);
        if let Err(e) = fs::remove_file(marker) {
            if e.kind() != std::io::ErrorKind::NotFound {
                return Err(e.to_string());
            }
        }
        Ok("Restore canceled. Your stash was kept.".into())
    }
}
