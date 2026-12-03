use crate::{
    diff::{self, Side},
    git::Change,
    operations::Action,
    workspace::{Dialog, OpenIn, View, Workspace, BRANCH_NAME_FIELD},
};
use eframe::egui::{self, Context, Event, Key, KeyboardShortcut, Modifiers};

const CMD: Modifiers = Modifiers::COMMAND;
const SHIFT: Modifiers = Modifiers::SHIFT;
const CS: Modifiers = CMD.plus(SHIFT);
const NONE: Modifiers = Modifiers::NONE;

#[derive(Clone, Copy, PartialEq)]
enum Shortcut {
    Help,
    Repositories,
    Close,
    Reopen,
    Tab(usize),
    Cycle(bool),
    Palette,
    History,
    Folder,
    Branch,
    Find,
    Filter,
    LeftPanel,
    RightPanel,
    Message,
    Fetch,
    Commit(bool),
    Undo(bool),
    Stage(bool),
    StageAll(bool),
    Step(bool, bool),
    BranchStep(bool),
    Edge(bool),
    OpenFile,
    ShowChanges,
    Back,
    Escape,
    Refresh,
    Fullscreen,
}
use Shortcut::*;

type Chord = (Modifiers, Key);
const BINDINGS: &[(&str, Shortcut, &[Chord])] = &[
    ("Keyboard shortcuts", Help, &[(CMD, Key::Slash)]),
    (
        "Open a repository tab",
        Repositories,
        &[(CMD, Key::T), (CS, Key::O), (CMD, Key::O)],
    ),
    ("Close current view or tab", Close, &[(CMD, Key::W)]),
    ("Reopen last closed tab", Reopen, &[(CS, Key::T)]),
    ("Next tab", Cycle(true), &[(Modifiers::CTRL, Key::Tab)]),
    (
        "Previous tab",
        Cycle(false),
        &[(Modifiers::CTRL.plus(SHIFT), Key::Tab)],
    ),
    ("Git actions", Palette, &[(CMD, Key::P), (CS, Key::P)]),
    ("Find a file’s history", History, &[(CS, Key::H)]),
    (
        "Open repository folder",
        Folder,
        &[(Modifiers::ALT, Key::O)],
    ),
    ("Find a commit", Find, &[(CMD, Key::F)]),
    (
        "Filter references",
        Filter,
        &[(CMD.plus(Modifiers::ALT), Key::F)],
    ),
    (
        "Toggle references",
        LeftPanel,
        &[(CMD, Key::J), (CMD, Key::Backslash)],
    ),
    ("Toggle details", RightPanel, &[(CMD, Key::K)]),
    ("Create a branch", Branch, &[(CMD, Key::B)]),
    ("Fetch", Fetch, &[(CMD, Key::L)]),
    ("Stage selected file", Stage(true), &[(NONE, Key::S)]),
    ("Unstage selected file", Stage(false), &[(NONE, Key::U)]),
    ("Stage all files", StageAll(true), &[(CS, Key::S)]),
    ("Unstage all files", StageAll(false), &[(CS, Key::U)]),
    ("Focus commit message", Message, &[(CS, Key::M)]),
    ("Commit staged files", Commit(false), &[(CMD, Key::Enter)]),
    ("Stage all and commit", Commit(true), &[(CS, Key::Enter)]),
    ("Undo", Undo(false), &[(CMD, Key::Z)]),
    ("Redo", Undo(true), &[(CS, Key::Z), (CMD, Key::Y)]),
    (
        "Previous commit or file",
        Step(false, false),
        &[(NONE, Key::ArrowUp), (NONE, Key::K)],
    ),
    (
        "Next commit or file",
        Step(true, false),
        &[(NONE, Key::ArrowDown), (NONE, Key::J)],
    ),
    (
        "Extend selection up",
        Step(false, true),
        &[(SHIFT, Key::ArrowUp)],
    ),
    (
        "Extend selection down",
        Step(true, true),
        &[(SHIFT, Key::ArrowDown)],
    ),
    (
        "Previous commit in branch",
        BranchStep(false),
        &[(SHIFT, Key::K)],
    ),
    (
        "Next commit in branch",
        BranchStep(true),
        &[(SHIFT, Key::J)],
    ),
    #[cfg(target_os = "macos")]
    ("First commit or file", Edge(false), &[(CMD, Key::ArrowUp)]),
    #[cfg(target_os = "macos")]
    ("Last commit or file", Edge(true), &[(CMD, Key::ArrowDown)]),
    #[cfg(not(target_os = "macos"))]
    (
        "First commit or file",
        Edge(false),
        &[(CMD, Key::Home), (CMD, Key::ArrowUp)],
    ),
    #[cfg(not(target_os = "macos"))]
    (
        "Last commit or file",
        Edge(true),
        &[(CMD, Key::End), (CMD, Key::ArrowDown)],
    ),
    (
        "Open file changes",
        OpenFile,
        &[(NONE, Key::ArrowRight), (NONE, Key::L)],
    ),
    (
        "Back to graph",
        Back,
        &[(NONE, Key::ArrowLeft), (NONE, Key::H)],
    ),
    ("Close current panel", Escape, &[(NONE, Key::Escape)]),
    (
        "Open selected diff or conflict",
        ShowChanges,
        &[(CMD, Key::D)],
    ),
    ("Refresh repository", Refresh, &[(NONE, Key::F5)]),
    #[cfg(target_os = "macos")]
    (
        "Toggle full screen",
        Fullscreen,
        &[(CMD.plus(Modifiers::CTRL), Key::F)],
    ),
    #[cfg(not(target_os = "macos"))]
    ("Toggle full screen", Fullscreen, &[(NONE, Key::F11)]),
];

const DIGITS: [Key; 9] = [
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
    Key::Num9,
];

fn matches(actual: Modifiers, pattern: Modifiers) -> bool {
    actual.matches_exact(pattern)
        && !(actual.ctrl && actual.mac_cmd && !(pattern.ctrl && pattern.command))
}

pub(crate) fn editing_text(ctx: &Context) -> bool {
    ctx.memory(|m| m.focused())
        .and_then(|id| egui::TextEdit::load_state(ctx, id))
        .is_some()
}

pub(crate) fn take(ctx: &Context, mods: Modifiers, key: Key) -> bool {
    ctx.input_mut(|i| {
        let index = i.events.iter().position(|e| {
            matches!(e,
                Event::Key { key: k, pressed: true, modifiers, repeat, .. }
                if *k == key && matches(*modifiers, mods)
                && (!repeat || matches!(key, Key::ArrowUp | Key::ArrowDown))
            )
        });
        if let Some(index) = index {
            i.events.remove(index);
            true
        } else {
            false
        }
    })
}

pub(crate) fn help(ui: &mut egui::Ui) {
    let format = |m, k| ui.ctx().format_shortcut(&KeyboardShortcut::new(m, k));
    let mut rows: Vec<_> = BINDINGS
        .iter()
        .map(|(label, _, chords)| {
            (
                chords
                    .iter()
                    .map(|&(m, k)| format(m, k))
                    .collect::<Vec<_>>()
                    .join(" / "),
                *label,
            )
        })
        .collect();
    rows.extend([
        (format!("{}–9", format(CMD, Key::Num1)), "Switch to tab 1–9"),
        (format(CMD, Key::S), "Save file or resolve conflict"),
        (
            "P / R / S / D".into(),
            "Pick / reword / squash / drop in rebase",
        ),
        (
            format!(
                "{} / {}",
                format(CMD, Key::ArrowUp),
                format(CMD, Key::ArrowDown)
            ),
            "Move selected rebase step",
        ),
        (
            format!(
                "{} / {} / {}",
                format(CMD, Key::Equals),
                format(CMD, Key::Minus),
                format(CMD, Key::Num0)
            ),
            "Zoom in / out / reset",
        ),
        ("Shift + click".into(), "Select a range of commits"),
        (
            if cfg!(target_os = "macos") {
                "⌘ + click"
            } else {
                "Ctrl + click"
            }
            .into(),
            "Add or remove a commit",
        ),
    ]);
    egui::Grid::new("shortcuts")
        .spacing(egui::vec2(18., 6.))
        .show(ui, |ui| {
            for (keys, label) in rows {
                ui.monospace(keys);
                ui.label(label);
                ui.end_row();
            }
        });
}

impl Workspace {
    pub fn shortcuts(&mut self, ctx: &Context) {
        if self.ref_menu.is_some()
            || ctx.memory(|m| m.any_popup_open())
            || self.logs_open
            || self.busy()
        {
            return;
        }
        if self.dialog.is_none() && self.branch_edit.is_some() {
            if take(ctx, NONE, Key::Escape)
                || !ctx.memory(|m| m.has_focus(BRANCH_NAME_FIELD.into()))
            {
                self.branch_edit = None;
            }
            return;
        }
        if self.message_edit.is_some() && self.dialog.is_none() {
            if take(ctx, NONE, Key::Escape) {
                self.message_edit = None;
            } else if take(ctx, CMD, Key::Enter) {
                self.update_message();
            }
            return;
        }
        let pressed = ctx.input(|i| {
            i.events.iter().enumerate().find_map(|(i, event)| {
                let Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    repeat,
                    ..
                } = event
                else {
                    return None;
                };
                let action = BINDINGS
                    .iter()
                    .find(|(_, _, chords)| {
                        chords
                            .iter()
                            .any(|&(m, k)| k == *key && matches(*modifiers, m))
                    })
                    .map(|(_, a, _)| *a)
                    .or_else(|| {
                        if !matches(*modifiers, CMD) {
                            return None;
                        }
                        DIGITS.iter().position(|k| k == key).map(Tab)
                    })?;
                Some((i, action, *repeat))
            })
        });
        if let Some((i, action, repeat)) = pressed {
            if (!repeat || matches!(action, Step(..))) && self.run_shortcut(ctx, action) {
                ctx.input_mut(|input| {
                    input.events.remove(i);
                });
            }
        }
    }

    fn run_shortcut(&mut self, ctx: &Context, action: Shortcut) -> bool {
        if let Some(dialog) = &self.dialog {
            if matches!(
                (dialog, action),
                (Dialog::Help, Help)
                    | (Dialog::Palette(_), Palette)
                    | (Dialog::Library { .. }, Repositories)
                    | (Dialog::FileHistory(..), History)
            ) {
                self.dialog = None;
                return true;
            }
            return false;
        }
        let has_repo = !self.repo.root.as_os_str().is_empty();
        let editing = editing_text(ctx);
        let composing = ctx.memory(|m| {
            m.has_focus("commit-summary".into()) || m.has_focus("commit-description".into())
        });
        match action {
            Help => self.dialog = Some(Dialog::Help),
            Repositories => self.dialog = Some(Dialog::Library { focus_row: Some(0) }),
            Reopen => {
                if let Some(path) = self.closed_tabs.pop() {
                    self.open(&path, OpenIn::NewTab);
                }
            }
            Fullscreen => ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(
                !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)),
            )),
            _ if !has_repo => return false,
            Close if matches!(self.view, View::Graph) => self.close_tab(&self.repo.root.clone()),
            Close => self.view = View::Graph,
            Cycle(forward) => {
                let tabs = &self.prefs.tabs;
                if let Some(current) = tabs.iter().position(|p| p == &self.repo.root) {
                    let next = if forward {
                        current + 1
                    } else {
                        current + tabs.len() - 1
                    } % tabs.len();
                    self.activate_tab(next);
                }
            }
            Tab(index) => self.activate_tab(index),
            Palette => self.dialog = Some(Dialog::Palette(Default::default())),
            Folder if !editing => {
                if let Err(e) = crate::inspector::open_in_desktop(&self.repo.root, false) {
                    self.report_error("Open repository folder", e);
                }
            }
            History => {
                let id = if self.selected.is_empty() {
                    &self.repo.head
                } else {
                    &self.selected
                };
                match diff::browse(&self.repo.root, id) {
                    Ok(paths) => {
                        self.dialog =
                            Some(Dialog::FileHistory(id.clone(), paths, Default::default()))
                    }
                    Err(e) => self.report_error("File history", e),
                }
            }
            Find => self.start_search(),
            Filter if self.view.shows_history_panels() => {
                self.prefs.left = true;
                self.focus_refs = true;
            }
            LeftPanel if self.view.shows_history_panels() => self.prefs.left = !self.prefs.left,
            RightPanel if self.view.shows_history_panels() => self.prefs.right = !self.prefs.right,
            Branch => self.form(Action::Branch, None),
            Fetch => self.transfer(Action::Fetch),
            Message if !self.repo.bare => {
                self.select("");
                self.prefs.right = true;
                self.focus_message = true;
            }
            Commit(all) if composing => self.commit(all),
            Refresh => {
                if self.refresh(true) {
                    self.report_success("Refresh repository", "")
                }
            }
            Escape => {
                if matches!(self.view, View::Graph) {
                    self.search = None;
                }
                self.view = View::Graph;
            }
            StageAll(stage)
                if (!editing || composing)
                    && !self.repo.bare
                    && !self.repo.changes.iter().any(Change::conflict)
                    && (matches!(self.view, View::Graph)
                        || matches!(&self.view, View::Diff(d) if matches!(d.side, Side::Work | Side::Index))) =>
            {
                if self.repo.changes.iter().any(if stage {
                    Change::unstaged
                } else {
                    Change::staged
                }) {
                    self.stage_all(stage);
                }
            }
            _ if editing || matches!(self.view, View::Conflict(_) | View::Compare(_)) => {
                return false
            }
            Undo(redo) => self.undo_redo(redo),
            ShowChanges => {
                if let Some((file, side)) = self.selected_file.clone() {
                    if file.conflict() {
                        self.resolve(file.path);
                    } else {
                        self.show_diff(file, side);
                    }
                }
            }
            BranchStep(older) if matches!(self.view, View::Graph) => {
                if older {
                    let id = if self.selected.is_empty() {
                        Some(&self.repo.head)
                    } else {
                        self.repo
                            .commit(&self.selected)
                            .and_then(|c| c.parents.first())
                    };
                    if let Some(id) = id.filter(|s| !s.is_empty()).cloned() {
                        self.follow_commit(&id);
                    }
                } else {
                    let term = self.search.as_deref().unwrap_or("").trim().to_lowercase();
                    let mut children = self
                        .visible_commits(&term)
                        .filter(|&i| self.repo.commits[i].parents.contains(&self.selected));
                    let first = children.next();
                    let only = first.filter(|_| children.next().is_none());
                    drop(children);
                    if let Some(i) = only {
                        self.select_graph_commit(i, NONE);
                        self.jump = Some(self.selected.clone());
                    } else if first.is_none()
                        && self.selected == self.repo.head
                        && self.working_row_visible()
                    {
                        self.select("");
                        self.scroll_to_wip = true;
                    }
                }
            }
            Stage(stage) if matches!(self.view, View::Graph | View::Diff(_)) => {
                if let Some((file, Side::Work | Side::Index)) = &self.selected_file {
                    self.stage(&file.clone(), stage);
                }
            }
            Back if matches!(
                self.view,
                View::Diff(_) | View::FileHistory(_) | View::Tree { .. }
            ) =>
            {
                self.view = View::Graph
            }
            Step(..) | Edge(_) if matches!(self.view, View::Diff(_)) => self.navigate_file(action),
            OpenFile if matches!(self.view, View::Graph) => self.navigate_file(action),
            Edge(true) if matches!(self.view, View::Graph) => self.last_graph_commit(),
            Step(..) | Edge(false) if matches!(self.view, View::Graph) => {
                self.navigate_graph(action)
            }
            _ => return false,
        }
        true
    }

    fn activate_tab(&mut self, index: usize) {
        if let Some(path) = self
            .prefs
            .tabs
            .get(index)
            .filter(|p| **p != self.repo.root)
            .cloned()
        {
            self.open(&path, OpenIn::CurrentTab);
        }
    }

    pub(crate) fn select_last_visible(&mut self) {
        self.navigate_graph(Edge(true));
    }

    fn navigate_graph(&mut self, action: Shortcut) {
        let term = self.search.as_deref().unwrap_or("").trim().to_lowercase();
        let current = self.repo.commits.iter().position(|c| c.id == self.selected);
        let next = match action {
            Edge(false) if self.working_row_visible() => None,
            Edge(false) => self.visible_commits(&term).next(),
            Edge(true) => self.visible_commits(&term).next_back(),
            Step(true, _) => self.visible_commits(&term).find(|i| Some(*i) > current),
            Step(false, _) => self.visible_commits(&term).rfind(|i| Some(*i) < current),
            _ => return,
        };
        if let Some(index) = next {
            let range = matches!(action, Step(_, true));
            self.select_graph_commit(index, if range { SHIFT } else { NONE });
            self.jump = Some(self.selected.clone());
        } else if matches!(action, Edge(false) | Step(false, false)) && self.working_row_visible() {
            self.select("");
            self.scroll_to_wip = true;
        }
    }

    fn navigate_file(&mut self, action: Shortcut) {
        let files: Vec<_> = if self.selected.is_empty() {
            let changes = &self.repo.changes;
            changes
                .iter()
                .filter(|f| f.unstaged() || f.conflict())
                .map(|f| (f, Side::Work))
                .chain(
                    changes
                        .iter()
                        .filter(|f| f.staged())
                        .map(|f| (f, Side::Index)),
                )
                .collect()
        } else {
            let (side, untracked) = self.commit_file_sides();
            self.details
                .iter()
                .filter_map(|f| {
                    let side = if f.x == '?' { &untracked } else { &side };
                    Some((f, side.clone()?))
                })
                .collect()
        };
        if files.is_empty() {
            return;
        }
        let current = self.selected_file.as_ref().and_then(|(f, side)| {
            files
                .iter()
                .position(|(entry, source)| entry.path == f.path && source == side)
        });
        let index = match (action, current) {
            (Edge(true), _) => files.len() - 1,
            (Step(true, _), Some(i)) => (i + 1) % files.len(),
            (Step(false, _), Some(i)) => (i + files.len() - 1) % files.len(),
            _ => 0,
        };
        let (file, side) = &files[index];
        if file.conflict() {
            self.resolve(file.path.clone());
        } else {
            self.show_diff((*file).clone(), side.clone());
        }
    }
}
