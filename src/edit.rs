use crate::{
    code_editor::CodeEditor,
    diff, git,
    workspace::{Dialog, Workspace},
};
use std::{
    ffi::OsStr,
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
};
pub struct Editor {
    pub path: PathBuf,
    pub original: Option<Vec<u8>>,
    pub text: String,
    pub editor: CodeEditor,
    pub confirmation: Option<Confirmation>,
    pub quit_on_close: bool,
}
pub enum Confirmation {
    Unsaved,
    Overwrite(Option<Vec<u8>>),
}
pub(crate) fn target(root: &Path, relative: &Path) -> git::Result<PathBuf> {
    if relative.as_os_str().is_empty()
        || relative.components().any(
            |p| !matches!(p,Component::Normal(s) if !s.eq_ignore_ascii_case(OsStr::new(".git"))),
        )
    {
        return Err("Enter a file path inside the working tree.".into());
    }
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let dest = root.join(relative);
    let dir = dest.parent().ok_or("The parent directory is missing.")?;
    let existing = dir
        .ancestors()
        .find(|p| p.exists())
        .ok_or("Working tree not found.")?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if !existing.starts_with(&root) || existing.starts_with(git::git_dir(&root)?) {
        return Err("The path is outside the working tree.".into());
    }
    Ok(dest)
}
fn read(path: &Path) -> git::Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => fs::read(path).map(Some).map_err(|e| e.to_string()),
        Ok(_) => Err("The editor can only open regular files.".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
impl Editor {
    pub fn load(root: &Path, path: PathBuf) -> git::Result<Self> {
        let original = read_working_file(root, &path)?;
        let text = original
            .clone()
            .map(diff::text_blob)
            .transpose()?
            .unwrap_or_default();
        Ok(Self {
            path,
            original,
            text,
            editor: CodeEditor::default(),
            confirmation: None,
            quit_on_close: false,
        })
    }
    pub fn save(&self, root: &Path) -> git::Result<()> {
        write_working_file(
            root,
            &self.path,
            self.original.as_deref(),
            Some(self.text.as_bytes()),
        )
    }

    pub fn save_from_editor(&mut self, root: &Path) -> git::Result<bool> {
        if let Some(Confirmation::Overwrite(expected)) = self.confirmation.take() {
            write_working_file(
                root,
                &self.path,
                expected.as_deref(),
                Some(self.text.as_bytes()),
            )?;
            return Ok(true);
        }
        let disk = read_working_file(root, &self.path)?;
        if disk != self.original {
            self.confirmation = Some(Confirmation::Overwrite(disk));
            return Ok(false);
        }
        self.save(root)?;
        Ok(true)
    }

    pub fn request_close(&mut self) -> bool {
        if self.original.as_deref().unwrap_or_default() == self.text.as_bytes() {
            return true;
        }
        self.confirmation = Some(Confirmation::Unsaved);
        false
    }
}

pub fn read_working_file(root: &Path, relative: &Path) -> git::Result<Option<Vec<u8>>> {
    read(&target(root, relative)?)
}

pub fn write_working_file(
    root: &Path,
    relative: &Path,
    expected: Option<&[u8]>,
    result: Option<&[u8]>,
) -> git::Result<()> {
    let dest = target(root, relative)?;
    if read(&dest)?.as_deref() != expected {
        return Err("The file has changed on disk. Reopen it to continue.".into());
    }
    let Some(bytes) = result else {
        if expected.is_some() {
            fs::remove_file(dest).map_err(|e| e.to_string())?;
        }
        return Ok(());
    };
    let dir = dest.parent().unwrap();
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut f = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    f.write_all(bytes).map_err(|e| e.to_string())?;
    if let Ok(m) = fs::metadata(&dest) {
        f.as_file()
            .set_permissions(m.permissions())
            .map_err(|e| e.to_string())?;
    }
    if expected.is_none() {
        f.persist_noclobber(dest).map_err(|e| e.to_string())?;
    } else {
        f.persist(dest).map_err(|e| e.to_string())?;
    }
    Ok(())
}
impl Workspace {
    pub fn edit_file(&mut self, p: PathBuf) {
        if self.repo.bare {
            self.report_error("Edit file", "This repository has no working tree.");
            return;
        }
        match Editor::load(&self.repo.root, p) {
            Ok(editor) => self.dialog = Some(Dialog::EditFile(editor)),
            Err(e) => self.report_error("Edit file", e),
        }
    }
}
