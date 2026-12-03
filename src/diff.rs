mod blame;
mod file_history;
mod viewer;

use crate::{
    code_editor::{FileContents, SourceSelection},
    git::{self, Change, Result},
};
pub(crate) use file_history::FileHistory;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Arc,
};
use viewer::PatchLayout;
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Side {
    Work,
    Index,
    Commit(String),
    Compare(String, String),
    WorkingDirectory { base: String, index: PathBuf },
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FileReport {
    History,
    Blame,
}

impl FileReport {
    pub fn label(self) -> &'static str {
        match self {
            Self::History => "File History",
            Self::Blame => "File Blame",
        }
    }
}

#[derive(Clone)]
enum DiffTab {
    Diff,
    File(FileContents),
}

#[derive(Clone)]
pub struct Diff {
    pub file: Change,
    pub side: Side,
    pub raw: Vec<u8>,
    pub lines: Vec<String>,
    pub numbers: Vec<(Option<u32>, Option<u32>)>,
    pub hunks: Vec<(usize, usize)>,
    pub selected: BTreeSet<usize>,
    text_selection: [SourceSelection; 2],
    tab: DiffTab,
    layout: Option<Arc<PatchLayout>>,
    scroll_y: f32,
    active_hunk: usize,
    utf8: bool,
}
impl Diff {
    pub fn load(root: &Path, file: Change, side: Side) -> Result<Self> {
        let mut a = git::args(&[
            "--literal-pathspecs",
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--full-index",
            "--binary",
            "--find-renames",
            "--src-prefix=a/",
            "--dst-prefix=b/",
        ]);
        let bytes = match &side {
            Side::Work if file.x == '?' => {
                let mut c = git::command(root);
                a.extend(git::args(&["--no-index", "--", "/dev/null"]));
                a.push(file.path.as_os_str().into());
                let o = c.args(&a).output().map_err(|e| e.to_string())?;
                if o.status.code() == Some(1) {
                    o.stdout
                } else {
                    git::finish(o)?
                }
            }
            _ => {
                match &side {
                    Side::Index => a.push("--cached".into()),
                    Side::Commit(id) => {
                        if let Ok(parent) =
                            git::git(root, &["rev-parse", "--verify", &format!("{id}^1")])
                        {
                            a.push(parent.into());
                            a.push(id.into());
                        } else {
                            a = git::args(&[
                                "--literal-pathspecs",
                                "show",
                                "--no-show-signature",
                                "--format=",
                                "--full-index",
                                "--binary",
                                "--no-ext-diff",
                                "--no-textconv",
                                "--no-color",
                                "--src-prefix=a/",
                                "--dst-prefix=b/",
                                id,
                            ]);
                        }
                    }
                    Side::Compare(from, to) => {
                        a.push(from.into());
                        a.push(to.into());
                    }
                    Side::WorkingDirectory { base, .. } => a.push(base.into()),
                    _ => {}
                }
                a.push("--".into());
                a.push(file.path.as_os_str().into());
                let status = if side == Side::Work { file.y } else { file.x };
                if let Some(p) = file.old.as_ref().filter(|_| matches!(status, 'R' | 'C')) {
                    a.push(p.as_os_str().into());
                }
                if let Side::WorkingDirectory { index, .. } = &side {
                    git::with_index(root, index, &a)?
                } else {
                    git::execute(root, &a, None)?
                }
            }
        };
        let binary = bytes
            .split(|b| *b == b'\n')
            .any(|line| line == b"GIT binary patch");
        let lines = if binary {
            vec!["Binary file".into()]
        } else {
            git::txt(&bytes)
                .split_terminator('\n')
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let starts: Vec<_> = lines
            .iter()
            .enumerate()
            .filter(|(_, s)| s.starts_with("@@ "))
            .map(|(i, _)| i)
            .collect();
        let hunks = starts
            .iter()
            .enumerate()
            .map(|(i, n)| (*n, starts.get(i + 1).copied().unwrap_or(lines.len())))
            .collect();
        let mut old = 0u32;
        let mut new = 0u32;
        let mut in_hunk = false;
        let numbers = lines
            .iter()
            .map(|line| {
                if line.starts_with("@@ ") {
                    let mut parts = line.split_whitespace().skip(1);
                    let start = |field: Option<&str>| {
                        field
                            .and_then(|s| s.get(1..))
                            .and_then(|s| s.split(',').next())
                            .and_then(|s| s.parse::<u32>().ok())
                            .unwrap_or(0)
                    };
                    old = start(parts.next());
                    new = start(parts.next());
                    in_hunk = true;
                    return (None, None);
                }
                if !in_hunk {
                    return (None, None);
                }
                let left = matches!(line.as_bytes().first(), Some(b' ' | b'-')).then_some(old);
                let right = matches!(line.as_bytes().first(), Some(b' ' | b'+')).then_some(new);
                old += u32::from(left.is_some());
                new += u32::from(right.is_some());
                (left, right)
            })
            .collect();
        let utf8 = !binary && std::str::from_utf8(&bytes).is_ok();
        Ok(Self {
            file,
            side,
            raw: bytes,
            lines,
            numbers,
            hunks,
            selected: BTreeSet::new(),
            text_selection: Default::default(),
            tab: DiffTab::Diff,
            layout: None,
            scroll_y: 0.,
            active_hunk: 0,
            utf8,
        })
    }
    fn status(&self) -> char {
        if self.side == Side::Work {
            self.file.y
        } else {
            self.file.x
        }
    }
    fn source_path(&self, before: bool) -> &Path {
        if before && matches!(self.status(), 'R' | 'C') {
            self.file.old.as_deref().unwrap_or(&self.file.path)
        } else {
            &self.file.path
        }
    }
    fn source(&self, root: &Path, before: bool) -> Result<Vec<u8>> {
        let path = self.source_path(before);
        match (&self.side, before) {
            (Side::Work | Side::WorkingDirectory { .. }, false) => {
                let path = root.join(path);
                let kind = std::fs::symlink_metadata(&path)
                    .map_err(|e| e.to_string())?
                    .file_type();
                if kind.is_symlink() {
                    return std::fs::read_link(path)
                        .map(|p| p.as_os_str().as_encoded_bytes().to_vec())
                        .map_err(|e| e.to_string());
                }
                if !kind.is_file() {
                    return Err("This entry is not a regular file.".into());
                }
                std::fs::read(path).map_err(|e| e.to_string())
            }
            (Side::Work, true) | (Side::Index, false) => blob(root, "", path),
            (Side::Index, true) => blob(root, "HEAD", path),
            (Side::Commit(id), true) => blob(root, &format!("{id}^1"), path),
            (Side::WorkingDirectory { base: id, .. }, true)
            | (Side::Compare(id, _), true)
            | (Side::Compare(_, id), false)
            | (Side::Commit(id), false) => blob(root, id, path),
        }
    }
    fn hunk_changes(&self, hunk: usize) -> impl Iterator<Item = usize> + '_ {
        let (lo, hi) = self.hunks[hunk];
        (lo + 1..hi).filter(|&i| self.lines[i].starts_with(['+', '-']))
    }
    fn content_patch(&self, hunk: usize) -> Vec<u8> {
        // Only reverse text in an existing file. Leave its path and mode alone.
        let (lo, hi) = self.hunks[hunk];
        self.raw
            .split_inclusive(|b| *b == b'\n')
            .take(hi)
            .enumerate()
            .filter(|(i, line)| {
                *i >= lo
                    || *i < self.hunks[0].0
                        && (line.starts_with(b"--- ") || line.starts_with(b"+++ "))
            })
            .flat_map(|(_, line)| line.iter().copied())
            .collect()
    }
    pub fn patch(&self) -> Result<Vec<u8>> {
        if self.selected.is_empty() {
            return Err("Select lines or a hunk.".into());
        }
        let raw: Vec<_> = self.raw.split_inclusive(|b| *b == b'\n').collect();
        let first = self.hunks.first().ok_or("Stage this file as a whole.")?.0;
        let reverse = self.side == Side::Index;
        let all_changes = self
            .hunks
            .iter()
            .flat_map(|(lo, hi)| lo + 1..*hi)
            .filter(|i| matches!(raw[*i].first(), Some(b'+' | b'-')))
            .all(|i| self.selected.contains(&i));
        let new_file = raw[..first].iter().any(|s| s.starts_with(b"new file mode"));
        let deleted = raw[..first]
            .iter()
            .any(|s| s.starts_with(b"deleted file mode"));
        let partial_existing = !all_changes && ((reverse && new_file) || (!reverse && deleted));
        let mut out = Vec::new();
        for line in &raw[..first] {
            if partial_existing
                && (line.starts_with(b"new file mode")
                    || line.starts_with(b"deleted file mode")
                    || line.starts_with(b"index "))
            {
                continue;
            }
            if partial_existing
                && (line.starts_with(b"--- /dev/null") || line.starts_with(b"+++ /dev/null"))
            {
                let prefix = if new_file { b"+++ " } else { b"--- " };
                let other = raw[..first]
                    .iter()
                    .find(|l| l.starts_with(prefix))
                    .ok_or("The patch has no filename")?;
                let mut path = other[4..].to_vec();
                let pos = if path.first() == Some(&b'"') { 1 } else { 0 };
                if path.len() > pos + 1 && path[pos + 1] == b'/' {
                    path[pos] = if new_file { b'a' } else { b'b' };
                }
                out.extend_from_slice(&line[..4]);
                out.extend(path);
                continue;
            }
            out.extend_from_slice(line);
        }
        for &(lo, hi) in &self.hunks {
            if self.selected.range(lo + 1..hi).next().is_none() {
                continue;
            }
            out.extend_from_slice(raw[lo]);
            let mut last_kept = false;
            for (i, line) in raw.iter().enumerate().take(hi).skip(lo + 1) {
                let tag = line.first().copied().unwrap_or(0);
                if tag == b'\\' {
                    if last_kept {
                        out.extend_from_slice(line)
                    }
                    continue;
                }
                last_kept = true;
                match tag {
                    b'+' | b'-' if !self.selected.contains(&i) => {
                        if (!reverse && tag == b'-') || (reverse && tag == b'+') {
                            out.push(b' ');
                            out.extend_from_slice(&line[1..]);
                        } else {
                            last_kept = false;
                        }
                    }
                    _ => out.extend_from_slice(line),
                }
            }
        }
        Ok(out)
    }
    pub fn apply(&self, root: &Path) -> Result<String> {
        let fresh = Self::load(root, self.file.clone(), self.side.clone())?;
        if fresh.raw != self.raw {
            return Err("The file has changed. Reopen the diff to continue.".into());
        }
        let patch = self.patch()?;
        let mut a = vec![
            "apply",
            "--cached",
            "--recount",
            "--unidiff-zero",
            "--whitespace=nowarn",
        ];
        if self.side == Side::Index {
            a.push("--reverse")
        }
        a.push("-");
        git::console_output(root, &a, Some(&patch))
    }
}
pub fn blob(root: &Path, revision: &str, path: &Path) -> Result<Vec<u8>> {
    let mut key = std::ffi::OsString::from(revision);
    key.push(":");
    key.push(path);
    git::execute(root, &[std::ffi::OsString::from("show"), key], None)
}
pub fn browse(root: &Path, id: &str) -> Result<Vec<PathBuf>> {
    Ok(git::execute(
        root,
        &["ls-tree", "--full-tree", "-r", "-z", "--name-only", id],
        None,
    )?
    .split(|b| *b == 0)
    .filter(|p| !p.is_empty())
    .map(|p| PathBuf::from(git::os(p)))
    .collect())
}
pub fn text_blob(data: Vec<u8>) -> Result<String> {
    if data.contains(&0) {
        return Err("Binary file.".into());
    }
    String::from_utf8(data).map_err(|_| "The file uses an encoding other than UTF-8.".into())
}
