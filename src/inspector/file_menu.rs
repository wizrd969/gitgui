use crate::{
    diff::{FileReport, Side},
    edit,
    git::{self, Change},
    menu::{self, item, separator},
    workspace::Workspace,
};
use eframe::egui::{Color32, Response, Ui};
use std::{fs, path::Path, process::Command};

const SHOW_IN_FOLDER: &str = if cfg!(target_os = "macos") {
    "Show in Finder"
} else {
    "Show in folder"
};

pub(super) fn context(row: &Response, items: impl FnOnce(&mut Ui)) {
    if row.secondary_clicked() || row.context_menu_opened() {
        menu::with_style(&row.ctx, || {
            row.ctx
                .style_mut(|s| s.visuals.window_fill = Color32::from_rgb(61, 64, 74));
            row.context_menu(|ui| menu::contents(ui, 196., items));
        });
    }
}

impl Workspace {
    pub(super) fn file_actions(&mut self, ui: &mut Ui, file: &Change, side: &Side) {
        if matches!(side, Side::Commit(_) | Side::Compare(..)) || !matches!(file.x, '?' | 'A') {
            for report in [FileReport::History, FileReport::Blame] {
                if item(ui, report.label()) {
                    self.open_file_history(file, side, report);
                }
            }
            separator(ui);
        }
        let path = &file.path;
        let full_path = self.repo.root.join(path);
        let on_disk = !self.repo.bare
            && full_path
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() || m.is_symlink());
        if on_disk {
            for (label, reveal) in [
                ("Open file in default program", false),
                (SHOW_IN_FOLDER, true),
            ] {
                if item(ui, label) {
                    let result = edit::target(&self.repo.root, path)
                        .and_then(|p| open_in_desktop(&p, reveal));
                    if let Err(e) = result {
                        self.report_error(label, e);
                    }
                }
            }
            separator(ui);
        }
        if item(ui, "Copy file path") {
            ui.ctx().copy_text(full_path.display().to_string());
        }
        if on_disk {
            separator(ui);
            if item(ui, "Delete file") {
                let path = path.clone();
                self.ask(
                    format!("Are you sure you want to delete '{}'?", path.display()),
                    crate::dialogs::prompt::DELETE,
                    move |app, _| app.apply_file_change(&path, None),
                );
            }
        }
        if let Side::Commit(id) = side {
            if self.multi.is_none() && !self.repo.bare {
                separator(ui);
                if item(ui, "Restore file from this commit") {
                    // Include ignored files that the historical version could overwrite.
                    let status =
                        git::with_path(&["status", "--porcelain", "--ignored", "-z"], path);
                    match git::execute(&self.repo.root, &status, None) {
                        Ok(bytes) if bytes.is_empty() => self.apply_file_change(path, Some(id)),
                        Ok(_) => self.ask_restore(path.clone(), id.clone()),
                        Err(e) => self.report_error("Restore file", e),
                    }
                }
            }
        }
    }

    pub(crate) fn apply_file_change(&mut self, path: &Path, source: Option<&str>) {
        let label = if source.is_some() {
            "Restore file"
        } else {
            "Delete file"
        };
        match change_file(&self.repo.root, path, source) {
            Ok(()) => {
                self.report_success(label, &path.display().to_string());
                self.refresh(false);
            }
            Err(e) => self.report_error(label, e),
        }
    }
}

fn change_file(root: &Path, path: &Path, source: Option<&str>) -> git::Result<()> {
    let target = edit::target(root, path)?;
    for parent in path.ancestors().skip(1) {
        if root
            .join(parent)
            .symlink_metadata()
            .is_ok_and(|m| !m.is_dir())
        {
            return Err(format!(
                "{} is no longer a directory in the working tree.",
                parent.display()
            ));
        }
    }
    let Some(id) = source else {
        return fs::remove_file(target).map_err(|e| e.to_string());
    };

    // A literal Git pathspec still includes descendants when the path is a directory.
    let tree = git::execute(root, &git::with_path(&["ls-tree", "-z", id], path), None)?;
    if target.symlink_metadata().is_ok_and(|m| m.is_dir())
        || tree.starts_with(b"040000 ")
        || tree.starts_with(b"160000 ")
    {
        return Err("Restore individual files inside a directory or submodule.".into());
    }
    let mut index_args = git::with_path(&["ls-files", "--stage", "-z"], path);
    index_args.extend(
        path.ancestors()
            .skip(1)
            .map(Path::as_os_str)
            .filter(|p| !p.is_empty())
            .map(ToOwned::to_owned),
    );
    let index = git::execute(root, &index_args, None)?;
    let mut indexed = false;
    for entry in index.split(|&b| b == 0).filter(|e| !e.is_empty()) {
        let (mode, name) = entry.split_at(
            entry
                .iter()
                .position(|&b| b == b'\t')
                .ok_or("Missing path in the Git index.")?,
        );
        let name = git::os(&name[1..]);
        let name = Path::new(&name);
        if path == name && !mode.starts_with(b"160000 ") {
            indexed = true;
        } else if name.starts_with(path) || path.starts_with(name) {
            return Err(format!(
                "Restoring this file would replace the index entry {}.",
                name.display()
            ));
        }
    }
    if tree.is_empty() && !indexed {
        return match target.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
            Ok(_) => Err(format!(
                "The working file {} is untracked and has no version in this commit.",
                path.display()
            )),
        };
    }
    let args = git::with_path(&["restore", "--source", id, "--staged", "--worktree"], path);
    git::execute(root, &args, None).map(|_| ())
}

pub(crate) fn open_in_desktop(path: &Path, reveal: bool) -> git::Result<()> {
    #[cfg(target_os = "macos")]
    {
        let mut cmd = Command::new("/usr/bin/open");
        if reveal {
            cmd.arg("-R");
        }
        let out = cmd.arg(path).output().map_err(|e| e.to_string())?;
        git::finish(out).map(|_| ())
    }
    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("explorer.exe");
        if reveal {
            cmd.arg("/select,");
        }
        cmd.arg(path).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let target = if reveal {
            path.parent().unwrap_or(path)
        } else {
            path
        };
        let mut child = Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map_err(|e| e.to_string())?;
        std::thread::spawn(move || child.wait());
        Ok(())
    }
}
