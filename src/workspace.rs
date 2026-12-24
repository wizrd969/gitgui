use crate::{
    activity::{
        loading::Indicator,
        notification::{Notifications, Operation},
        LogEntry,
    },
    comparison::Comparison,
    diff::{self, Diff, Side},
    file_list::FileList,
    git::{self, Change, RecordKind as R, Repo, Result, Undo, EARLIER_COMMITS, INITIAL_COMMITS},
    operations::{Action, Done, Form, RemoteForm},
    paint, rebase,
};
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::{
        mpsc::{self, Receiver},
        Arc, OnceLock,
    },
    time::{Duration, Instant},
};
#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Draft {
    pub title: String,
    pub body: String,
    pub amend: bool,
    pub signing_override: Option<bool>,
    stash_prefill: bool,
}
impl Draft {
    fn message_parts(message: &str) -> (&str, &str) {
        let message = message.trim_end();
        let (title, body) = message.split_once('\n').unwrap_or((message, ""));
        (
            title.trim_end_matches('\r'),
            body.trim_start_matches(['\r', '\n']),
        )
    }

    fn from_git_message(root: &Path, file: &str) -> Result<Self> {
        let raw = fs::read(git::git_dir(root)?.join(file)).map_err(|e| e.to_string())?;
        let message = git::txt(&git::execute(
            root,
            &["stripspace", "--strip-comments"],
            Some(&raw),
        )?);
        let (title, body) = Self::message_parts(&message);
        Ok(Self {
            title: title.into(),
            body: body.into(),
            ..Self::default()
        })
    }
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub recent: Vec<PathBuf>,
    pub tabs: Vec<PathBuf>,
    pub active: Option<PathBuf>,
    pub drafts: HashMap<PathBuf, Draft>,
    #[serde(alias = "revert_drafts")]
    operation_drafts: HashMap<PathBuf, (String, Draft)>,
    pub left: bool,
    pub right: bool,
    pub skip_restore_prompt: bool,
    pub skip_force_push_prompt: bool,
    pub show_refs: bool,
    pub show_graph: bool,
    pub show_message: bool,
    pub show_date: bool,
    pub sha: bool,
    pub zoom: f32,
    pub window_size: Option<[f32; 2]>,
    pub left_width: Option<f32>,
    pub right_width: Option<f32>,
    #[serde(skip_serializing)]
    graph_width: Option<f32>,
    pub sections: Vec<crate::sidebar::SectionPane>,
    pub commit_files: FileList,
    pub working_files: FileList,
    pub graph_refs: HashMap<PathBuf, GraphRefs>,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphRefs {
    pub hidden: HashSet<String>,
    pub pinned: Option<String>,
    pub width: Option<f32>,
    pub ref_width: Option<f32>,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            recent: vec![],
            tabs: vec![],
            active: None,
            drafts: HashMap::new(),
            operation_drafts: HashMap::new(),
            left: true,
            right: true,
            skip_restore_prompt: false,
            skip_force_push_prompt: false,
            show_refs: true,
            show_graph: true,
            show_message: true,
            show_date: true,
            sha: false,
            zoom: 1.,
            window_size: None,
            left_width: None,
            right_width: None,
            graph_width: None,
            sections: crate::sidebar::default_sections(),
            commit_files: FileList::default(),
            working_files: FileList::default(),
            graph_refs: HashMap::new(),
        }
    }
}
pub enum OpenIn {
    CurrentTab,
    NewTab,
}
impl Prefs {
    pub fn load(preview: bool) -> Self {
        if preview {
            return Self::default();
        }
        fs::read(data_dir().join("session.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn activate(&mut self, root: &Path, target: OpenIn) -> bool {
        if !self.tabs.iter().any(|p| p == root) {
            match target {
                OpenIn::NewTab => self.tabs.push(root.to_owned()),
                OpenIn::CurrentTab => {
                    let index = self
                        .tabs
                        .iter()
                        .position(|p| Some(p) == self.active.as_ref())
                        .unwrap_or(0);
                    let Some(tab) = self.tabs.get_mut(index) else {
                        return false;
                    };
                    *tab = root.to_owned();
                }
            }
        }
        self.active = Some(root.to_owned());
        self.recent.retain(|p| p != root);
        self.recent.insert(0, root.to_owned());
        self.recent.truncate(35);
        true
    }
}
fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("GITGUI_DATA_DIR") {
        return d.into();
    }
    #[cfg(target_os = "macos")]
    let p = PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
        .join("Library/Application Support");
    #[cfg(target_os = "windows")]
    let p = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default());
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let p = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
        });
    p.join(crate::APP_NAME)
}
pub enum View {
    Graph,
    Compare(Comparison),
    Conflict(crate::merge::Conflict),
    Diff(Diff),
    FileHistory(diff::FileHistory),
    Tree {
        revision: String,
        paths: Vec<PathBuf>,
        filter: String,
        chosen: Option<(PathBuf, crate::code_editor::FileContents)>,
    },
}
impl View {
    pub fn shows_history_panels(&self) -> bool {
        matches!(self, Self::Graph | Self::Tree { .. })
    }
}
pub enum Dialog {
    EditFile(crate::edit::Editor),
    Drop(crate::drag::DropTarget),
    Form(Form),
    ChooseBranchToDelete,
    Remote(RemoteForm),
    Prompt(crate::dialogs::prompt::Prompt),
    Palette(crate::dialogs::Picker),
    Library { focus_row: Option<usize> },
    FileHistory(String, Vec<PathBuf>, crate::dialogs::Picker),
    Output(String, String),
    Plan(rebase::Plan, usize),
    Help,
}
pub struct Shot {
    pub path: PathBuf,
    pub frame: usize,
    pub requested: bool,
}
pub const BRANCH_NAME_FIELD: &str = "new-branch-name";
pub struct BranchEdit {
    pub name: String,
    pub error: Option<String>,
}
struct Job {
    rx: Receiver<Result<(Done, Option<Undo>)>>,
    credentials: Option<crate::credentials::Session>,
    operation: Operation,
    started: f64,
    kind: R,
    undo: Option<bool>,
    output: bool,
    commit: bool,
    branch_name: Option<String>,
    select_depth: Option<usize>,
    retry_push: Option<Form>,
    form: Option<Form>,
}
enum RepoUpdate {
    Snapshot(Box<Repo>),
    Earlier(git::HistoryPage),
    ThroughEnd(git::HistoryPage, String, Option<String>),
}

const AUTO_FETCH_INTERVAL: Duration = Duration::from_secs(60);

struct AutoFetch {
    root: PathBuf,
    result: Arc<OnceLock<Result<String>>>,
}
pub struct Workspace {
    pub repo: Repo,
    pub avatars: crate::avatar::Avatars,
    pub prefs: Prefs,
    pub reveal_active_tab: bool,
    #[cfg(target_os = "macos")]
    pub native_tab_strip: Option<objc2::rc::Retained<crate::window::tab_strip::TabStrip>>,
    pub closed_tabs: Vec<PathBuf>,
    pub draft: Draft,
    pub selected: String,
    pub signature_verified: Option<Arc<OnceLock<bool>>>,
    pub multi: Option<crate::history::CommitSelection>,
    pub details: Vec<Change>,
    pub message: String,
    pub stats: String,
    pub view: View,
    inactive_comparisons: HashMap<PathBuf, Comparison>,
    pub dialog: Option<Dialog>,
    pub branch_edit: Option<BranchEdit>,
    pub message_edit: Option<crate::inspector::MessageEdit>,
    pub ref_menu: Option<crate::ref_menu::RefMenu>,
    pub refs_filter: String,
    pub search: Option<String>,
    full_search: Option<String>,
    pub folded: HashSet<String>,
    pub jump: Option<String>,
    limit: usize,
    last_page_bottom: f32,
    pub undo: Vec<Undo>,
    pub redo: Vec<Undo>,
    pub error: Option<usize>,
    pub logs: Vec<LogEntry>,
    pub notifications: Notifications,
    pub logs_open: bool,
    pub scroll_to_log: Option<usize>,
    pub focus_search: bool,
    pub focus_refs: bool,
    pub focus_message: bool,
    pub selected_file: Option<(Change, Side)>,
    pub shot: Option<Shot>,
    pub initial_work_area_pixels: Option<egui::Rect>,
    pub ctx: egui::Context,
    store: PathBuf,
    _temp: Option<tempfile::TempDir>,
    job: Option<Job>,
    last_poll: Instant,
    poll: Option<Receiver<Result<RepoUpdate>>>,
    next_auto_fetch: Instant,
    auto_fetch: Option<AutoFetch>,
    pub split_diff: bool,
    pub merge_files: FileList,
    pub scroll_to_wip: bool,
}
impl Workspace {
    pub fn new(ctx: &egui::Context, requested: Option<PathBuf>, shot: Option<PathBuf>) -> Self {
        let prefs = Prefs::load(shot.is_some());
        Self::with_prefs(ctx, requested, shot, prefs)
    }

    pub fn with_prefs(
        ctx: &egui::Context,
        requested: Option<PathBuf>,
        shot: Option<PathBuf>,
        mut prefs: Prefs,
    ) -> Self {
        paint::configure(ctx);
        let temp = shot.as_ref().and_then(|p| {
            let parent = p
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            let _ = fs::create_dir_all(parent);
            tempfile::Builder::new()
                .prefix(".gitgui-preview-")
                .tempdir_in(parent)
                .ok()
        });
        let store = temp
            .as_ref()
            .map(|t| t.path().to_owned())
            .unwrap_or_else(data_dir);
        if let (Some(root), Some(width)) = (&prefs.active, prefs.graph_width.take()) {
            prefs
                .graph_refs
                .entry(root.clone())
                .or_default()
                .width
                .get_or_insert(width);
        }
        prefs.tabs.retain(|p| p.is_dir());
        prefs.zoom = prefs.zoom.clamp(0.7, 1.6);
        ctx.set_zoom_factor(prefs.zoom);
        let target = if requested.is_some() && !prefs.tabs.is_empty() {
            OpenIn::CurrentTab
        } else {
            OpenIn::NewTab
        };
        let start = requested
            .or_else(|| prefs.active.clone().filter(|p| p.is_dir()))
            .or_else(|| prefs.tabs.first().cloned());
        let initial = match start {
            Some(path) => git::root_at(&path).and_then(|root| Repo::read(&root, INITIAL_COMMITS)),
            None => Repo::read(Path::new(""), INITIAL_COMMITS),
        };
        let (repo, error) = match initial {
            Ok(r) => (r, None),
            Err(e) => (Repo::default(), Some(e)),
        };
        if repo.root.as_os_str().is_empty() {
            prefs.active = None;
        } else {
            prefs.activate(&repo.root, target);
        }
        let mut workspace = Self {
            repo,
            avatars: crate::avatar::Avatars::new(store.join("avatars")),
            prefs,
            reveal_active_tab: true,
            #[cfg(target_os = "macos")]
            native_tab_strip: None,
            closed_tabs: vec![],
            draft: Draft::default(),
            selected: String::new(),
            signature_verified: None,
            multi: None,
            details: vec![],
            message: String::new(),
            stats: String::new(),
            view: View::Graph,
            inactive_comparisons: HashMap::new(),
            dialog: None,
            branch_edit: None,
            message_edit: None,
            ref_menu: None,
            refs_filter: String::new(),
            search: None,
            full_search: None,
            folded: HashSet::new(),
            jump: None,
            limit: INITIAL_COMMITS,
            last_page_bottom: 0.,
            undo: vec![],
            redo: vec![],
            error: None,
            logs: vec![],
            notifications: Notifications::default(),
            logs_open: false,
            scroll_to_log: None,
            focus_search: false,
            focus_refs: false,
            focus_message: false,
            selected_file: None,
            shot: shot.map(|path| Shot {
                path,
                frame: 0,
                requested: false,
            }),
            initial_work_area_pixels: None,
            ctx: ctx.clone(),
            store,
            _temp: temp,
            job: None,
            last_poll: Instant::now(),
            poll: None,
            next_auto_fetch: Instant::now() + AUTO_FETCH_INTERVAL,
            auto_fetch: None,
            split_diff: false,
            merge_files: FileList::default(),
            scroll_to_wip: false,
        };
        if let Some(e) = error {
            workspace.report_error("Open repository", e);
        } else if !workspace.repo.root.as_os_str().is_empty() {
            workspace.log_activity("Open repository", "");
        }
        workspace.restore_draft();
        workspace.restore_ref_layout();
        workspace.select_default();
        workspace
    }
    pub fn save(&mut self) {
        if self.shot.is_some() {
            return;
        }
        self.remember_draft();
        let saved = (|| -> std::io::Result<()> {
            fs::create_dir_all(&self.store)?;
            let mut f = tempfile::NamedTempFile::new_in(&self.store)?;
            serde_json::to_writer(&mut f, &self.prefs)?;
            f.persist(self.store.join("session.json"))?;
            Ok(())
        })();
        if let Err(e) = saved {
            self.report_error("Save workspace", e.to_string());
        }
    }
    fn remember_draft(&mut self) {
        if let Some((_, target)) = &self.repo.pending_message {
            self.prefs
                .operation_drafts
                .insert(self.repo.root.clone(), (target.clone(), self.draft.clone()));
        } else if !self.repo.root.as_os_str().is_empty() {
            self.prefs
                .drafts
                .insert(self.repo.root.clone(), self.draft.clone());
        }
    }
    fn restore_draft(&mut self) {
        let root = &self.repo.root;
        let Some((file, target)) = &self.repo.pending_message else {
            self.prefs.operation_drafts.remove(root);
            self.draft = self.prefs.drafts.get(root).cloned().unwrap_or_default();
            self.prefill_stash_message();
            return;
        };
        if let Some((_, draft)) = self
            .prefs
            .operation_drafts
            .get(root)
            .filter(|(id, _)| id == target)
        {
            self.draft = draft.clone();
            return;
        }
        match Draft::from_git_message(root, file) {
            Ok(draft) => self.draft = draft,
            Err(e) => {
                self.draft = Draft::default();
                self.report_error("Read commit message", e);
            }
        }
    }
    fn prefill_stash_message(&mut self) {
        let Some(restore) = &self.repo.stash_restore else {
            self.draft.stash_prefill = false;
            return;
        };
        if !self.draft.amend
            && !self.draft.stash_prefill
            && self.draft.title.is_empty()
            && self.draft.body.is_empty()
        {
            let (title, body) = Draft::message_parts(&restore.message);
            self.draft.title = title.into();
            self.draft.body = body.into();
            self.draft.stash_prefill = true;
        }
    }

    pub fn open(&mut self, p: &Path, target: OpenIn) {
        if self.busy() {
            return;
        }
        match git::root_at(p).and_then(|root| Repo::read(&root, INITIAL_COMMITS)) {
            Ok(repo) => {
                if !self.prefs.activate(&repo.root, target) {
                    return;
                }
                self.closed_tabs.retain(|path| path != &repo.root);
                if self.prefs.tabs.contains(&self.repo.root) {
                    if let View::Compare(comparison) =
                        std::mem::replace(&mut self.view, View::Graph)
                    {
                        self.inactive_comparisons
                            .insert(self.repo.root.clone(), comparison);
                    }
                }
                self.remember_draft();
                self.repo = repo;
                self.reveal_active_tab = true;
                self.log_activity("Open repository", "");
                self.restore_ref_layout();
                self.ref_menu = None;
                self.message_edit = None;
                self.limit = INITIAL_COMMITS;
                self.last_page_bottom = 0.;
                self.poll = None;
                self.undo.clear();
                self.redo.clear();
                self.dialog = None;
                self.search = None;
                self.full_search = None;
                self.refs_filter.clear();
                self.error = None;
                self.restore_draft();
                self.select_default();
                if let Some(comparison) = self.inactive_comparisons.remove(&self.repo.root) {
                    self.view = View::Compare(comparison);
                }
                self.save();
            }
            Err(e) => self.record_result(
                "Open repository",
                LogEntry::new(p, "Open repository", &e, true),
            ),
        }
    }
    pub fn close_tab(&mut self, p: &Path) {
        if self.busy() || !self.prefs.tabs.iter().any(|path| path == p) {
            return;
        }
        self.record_log(LogEntry::new(p, "Close repository", "", false));
        self.closed_tabs.push(p.to_owned());
        self.prefs.tabs.retain(|v| v != p);
        self.inactive_comparisons.remove(p);
        if self.repo.root == p {
            self.remember_draft();
            if let Some(next) = self.prefs.tabs.last().cloned() {
                self.open(&next, OpenIn::CurrentTab)
            } else {
                self.repo = Repo::default();
                self.ref_menu = None;
                self.refresh(false);
                self.prefs.active = None;
                self.dialog = None;
                self.select("");
                self.draft = Draft::default();
                self.undo.clear();
                self.redo.clear();
            }
        }
        self.save();
    }
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub(crate) fn progress(&self) -> Option<(Indicator<'_>, f32)> {
        let job = self.job.as_ref()?;
        let indicator = match &job.operation {
            Operation::Git(action, _) => match action {
                Action::Fetch => Indicator::Toolbar("Fetch"),
                Action::Pull | Action::FastForwardBranch => Indicator::Toolbar("Pull"),
                Action::Push => Indicator::Toolbar("Push"),
                Action::Stash => Indicator::Toolbar("Stash"),
                Action::ApplyStash | Action::Pop => Indicator::Toolbar("Pop"),
                Action::Rebase => Indicator::Overlay("Rebasing"),
                Action::ApplyPatch => Indicator::Overlay("Applying patch"),
                Action::Clone => Indicator::Overlay("Cloning repository"),
                Action::Gc => Indicator::Overlay("Optimizing repository"),
                _ => Indicator::Overlay(job.operation.label()),
            },
            Operation::Named(_)
                if (job.commit || job.kind == R::Index)
                    && self.selected.is_empty()
                    && self.prefs.right
                    && self.view.shows_history_panels()
                    && !self.repo.resolving_conflicts() =>
            {
                Indicator::FileGroups
            }
            Operation::Named(label) => Indicator::Overlay(label),
        };
        Some((
            indicator,
            self.ctx.input(|i| (i.time - job.started).max(0.) as f32),
        ))
    }
    pub(super) fn select_default(&mut self) {
        if self.repo.resolving_conflicts() {
            self.prefs.right = true;
        }
        let show_commit = self.repo.changes.is_empty()
            && self.repo.op.is_empty()
            && self.draft.title.is_empty()
            && self.draft.body.is_empty()
            && !self.draft.amend
            && self.repo.commit(&self.repo.head).is_some();
        let id = if show_commit {
            self.repo.head.clone()
        } else {
            String::new()
        };
        self.select(&id);
        self.jump = show_commit.then_some(id);
        self.scroll_to_wip = !show_commit;
    }
    pub fn select(&mut self, id: &str) {
        self.multi = None;
        self.branch_edit = None;
        if id != self.selected {
            self.message_edit = None;
        }
        self.selected = id.into();
        self.view = View::Graph;
        self.selected_file = None;
        self.details.clear();
        self.message.clear();
        self.stats.clear();
        self.signature_verified = None;
        if let Some(c) = self.repo.commit(id) {
            let result: Result<()> = (|| {
                self.details = git::changed_at(&self.repo.root, c)?;
                if let Some(stash) = c.stash.map(|i| &self.repo.stashes[i]) {
                    if let Some(tree) = &stash.untracked {
                        self.details
                            .extend(
                                diff::browse(&self.repo.root, tree)?
                                    .into_iter()
                                    .map(|path| Change {
                                        x: '?',
                                        y: ' ',
                                        path,
                                        old: None,
                                    }),
                            );
                    }
                } else {
                    if git::has_commit_signature(&self.repo.root, id)? {
                        let verified = Arc::new(OnceLock::new());
                        self.signature_verified = Some(verified.clone());
                        let root = self.repo.root.clone();
                        let id = id.to_owned();
                        let ctx = self.ctx.clone();
                        std::thread::spawn(move || {
                            let _ = verified
                                .set(git::execute(&root, &["verify-commit", &id], None).is_ok());
                            ctx.request_repaint();
                        });
                    }
                    self.message = git::git(
                        &self.repo.root,
                        &["show", "--no-show-signature", "-s", "--format=%b", id],
                    )?;
                    self.stats = git::git(
                        &self.repo.root,
                        &[
                            "show",
                            "--no-show-signature",
                            "--format=",
                            "--shortstat",
                            "--first-parent",
                            id,
                        ],
                    )?;
                }
                self.details.sort_unstable_by(|a, b| a.path.cmp(&b.path));
                Ok(())
            })();
            if let Err(e) = result {
                self.report_error("Read commit", e);
            }
        }
    }
    pub fn refresh(&mut self, reload_diff: bool) -> bool {
        self.poll = None;
        self.last_page_bottom = 0.;
        match Repo::read(&self.repo.root, self.limit) {
            Ok(r) => {
                self.update_repo(r, reload_diff);
                self.last_poll = Instant::now();
                true
            }
            Err(e) => {
                self.report_error("Refresh repository", e);
                false
            }
        }
    }
    pub fn save_identity(&mut self, form: &Form) -> Result<()> {
        let no_repo = self.repo.root.as_os_str().is_empty();
        let root = if no_repo {
            Path::new(".")
        } else {
            &self.repo.root
        };
        form.run(root)?;
        self.poll = None;
        self.repo.identity = git::Identity::read(root, no_repo)?;
        self.report_success("Save Git configuration", "");
        Ok(())
    }
    pub(super) fn search_full_history(&mut self) {
        self.full_search = self.search.clone();
        self.ctx.request_repaint();
    }

    fn load_through_commit(&mut self, id: &str) -> Result<()> {
        if self.repo.commit(id).is_some() {
            return Ok(());
        }
        let missing = "The selected commit is no longer in the history.";
        if !self.repo.more {
            return Err(missing.into());
        }
        let skip = self.limit;
        let order = self.repo.history_order();
        let walk_id = self
            .repo
            .stashes
            .iter()
            .find(|s| s.id == id)
            .map_or(id, |s| s.index_commit.as_str());
        // Look ahead in bounded windows so following the next parent never scans the whole history.
        let mut seen = 0;
        let mut batch = EARLIER_COMMITS;
        let count = 'find: loop {
            let ids = git::execute(
                &self.repo.root,
                &[
                    "rev-list",
                    order,
                    "--stdin",
                    &format!("--skip={}", skip + seen),
                    &format!("--max-count={batch}"),
                    "--",
                ],
                Some(&self.repo.history_tips),
            )?;
            let start = seen;
            for sha in ids.split(|&b| b == b'\n').filter(|s| !s.is_empty()) {
                seen += 1;
                if sha == walk_id.as_bytes() {
                    break 'find seen.next_multiple_of(EARLIER_COMMITS);
                }
            }
            if seen - start < batch {
                return Err(missing.into());
            }
            batch = batch.saturating_mul(2);
        };
        let page = git::history_page(&self.repo.root, &self.repo.history_tips, order, skip, count)?;
        self.poll = None;
        self.append_history(page, count);
        Ok(())
    }

    pub(super) fn follow_commit(&mut self, id: &str) {
        match self.load_through_commit(id) {
            Ok(()) => {
                self.select(id);
                self.jump = Some(id.to_owned());
            }
            Err(e) => self.report_error("Find commit", e),
        }
    }

    fn append_history(&mut self, page: git::HistoryPage, count: usize) {
        self.limit += count;
        self.repo.extend_history(page);
        self.restore_ref_layout();
    }
    fn update_repo(&mut self, repo: Repo, reload_diff: bool) {
        let became_clean = !self.repo.changes.is_empty() && repo.changes.is_empty();
        let draft_changed = self.repo.pending_message != repo.pending_message;
        let stash_changed = self.repo.stash_restore.is_some() != repo.stash_restore.is_some();
        let entered = draft_changed && repo.pending_message.is_some()
            || stash_changed && repo.stash_restore.is_some();
        let left = draft_changed && self.repo.pending_message.is_some();
        let stash_removed = self
            .repo
            .commit(&self.selected)
            .is_some_and(|c| c.stash.is_some())
            && repo.commit(&self.selected).is_none();
        if draft_changed {
            self.remember_draft();
        }
        self.repo = repo;
        if draft_changed {
            self.restore_draft();
        } else if stash_changed {
            self.prefill_stash_message();
        }
        self.restore_ref_layout();
        if let View::Conflict(c) = &self.view {
            if !self
                .repo
                .changes
                .iter()
                .any(|f| f.path == c.path && f.conflict())
            {
                self.view = View::Graph;
            }
        }
        if entered || stash_removed {
            self.ref_menu = None;
            self.search = None;
            self.select_default();
        } else if self.selected.is_empty()
            && (left || became_clean && matches!(self.view, View::Graph))
        {
            self.select_default();
        } else if !matches!(self.view, View::Compare(_))
            && !self.prune_commit_selection()
            && reload_diff
        {
            if let View::Diff(d) = &self.view {
                let f = d.file.clone();
                let s = d.side.clone();
                self.show_diff(f, s);
            } else if self.multi.is_none() && !self.selected.is_empty() {
                let id = self.selected.clone();
                self.select(&id);
            }
        }
    }
    pub fn restore_ref_layout(&mut self) {
        if let Some(view) = self.prefs.graph_refs.get(&self.repo.root) {
            self.repo.arrange_refs(&view.hidden, view.pinned.as_deref());
            if view.hidden.is_empty()
                && view.pinned.is_none()
                && view.width.is_none()
                && view.ref_width.is_none()
            {
                self.prefs.graph_refs.remove(&self.repo.root);
            }
        } else if self.repo.graph.len() != self.repo.commits.len() {
            self.repo.arrange_refs(&HashSet::new(), None);
        }
    }

    fn read_in_background(
        &mut self,
        read: impl FnOnce(&Path) -> Result<RepoUpdate> + Send + 'static,
    ) {
        let root = self.repo.root.clone();
        let ctx = self.ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.poll = Some(rx);
        self.last_poll = Instant::now();
        std::thread::spawn(move || {
            let _ = tx.send(read(&root));
            ctx.request_repaint();
        });
    }

    fn refresh_in_background(&mut self) {
        let limit = self.limit;
        self.read_in_background(move |p| {
            Repo::read(p, limit).map(Box::new).map(RepoUpdate::Snapshot)
        });
    }

    pub(crate) fn last_graph_commit(&mut self) {
        if !self.repo.more {
            self.select_last_visible();
            return;
        }
        let tips = self.repo.history_tips.clone();
        let order = self.repo.history_order();
        let skip = self.limit;
        let selected = self.selected.clone();
        let search = self.search.clone();
        self.read_in_background(move |root| {
            let total = git::execute(root, &["rev-list", "--count", "--stdin"], Some(&tips))?;
            let total = git::txt(&total)
                .trim()
                .parse::<usize>()
                .map_err(|e| e.to_string())?;
            let page = git::history_page(root, &tips, order, skip, total.saturating_sub(skip))?;
            Ok(RepoUpdate::ThroughEnd(page, selected, search))
        });
    }

    pub(super) fn scroll_history(&mut self, offset: f32, height: f32, content_height: f32) {
        if !self.repo.more || self.search != self.full_search {
            self.full_search = None;
        }
        let bottom = offset + height;
        let near_end =
            offset > 0. && bottom > content_height - 50. * crate::history::GRAPH_ROW_PITCH;
        if !near_end {
            self.last_page_bottom = 0.;
        }
        if self.repo.more
            && (self.full_search.is_some() || near_end && bottom > self.last_page_bottom)
            && self.poll.is_none()
            && !self.busy()
        {
            let tips = self.repo.history_tips.clone();
            let skip = self.limit;
            let order = self.repo.history_order();
            self.last_page_bottom = bottom;
            self.read_in_background(move |p| {
                git::history_page(p, &tips, order, skip, EARLIER_COMMITS).map(RepoUpdate::Earlier)
            });
        }
    }
    pub fn show_diff(&mut self, file: Change, side: Side) {
        match Diff::load(&self.repo.root, file.clone(), side.clone()) {
            Ok(d) => {
                self.selected_file = Some((file, side));
                self.view = View::Diff(d);
            }
            Err(e) => self.report_error("Show file changes", e),
        }
    }
    pub(crate) fn open_file_history(
        &mut self,
        file: &Change,
        side: &Side,
        report: diff::FileReport,
    ) -> bool {
        match diff::FileHistory::load(&self.repo, file, side, report) {
            Ok(history) => {
                self.log_activity(report.label(), &file.path.display().to_string());
                self.selected_file = Some((file.clone(), side.clone()));
                self.view = View::FileHistory(history);
                true
            }
            Err(error) => {
                self.report_error(report.label(), error);
                false
            }
        }
    }
    pub fn transfer(&mut self, action: Action) {
        self.transfer_from(action, None);
    }
    pub(super) fn transfer_from(&mut self, action: Action, subject: Option<&str>) {
        self.transfer_mode(action, subject, 0);
    }
    pub(super) fn transfer_mode(&mut self, action: Action, subject: Option<&str>, mode: usize) {
        let local = subject
            .and_then(|r| r.strip_prefix("refs/heads/"))
            .unwrap_or(&self.repo.branch);
        let tracking = self.repo.upstream(local).unwrap_or_default();
        if !self.repo.remotes.is_empty()
            && !local.is_empty()
            && tracking.is_empty()
            && matches!(
                action,
                Action::Push | Action::Pull | Action::FastForwardBranch
            )
        {
            self.ask_upstream(local.to_owned(), Some((action, mode)));
            return;
        }
        self.form(action, subject);
        if let Some(Dialog::Form(f)) = &mut self.dialog {
            f.mode = mode;
        }
        let origin = self.repo.remote_branch(&tracking);
        let dest = origin.or_else(|| {
            (action == Action::Fetch && self.repo.remotes.len() == 1)
                .then(|| (self.repo.remotes[0].as_str(), ""))
        });
        if let (Some((remote, branch)), Some(Dialog::Form(existing))) = (dest, &self.dialog) {
            let mut form = existing.clone();
            form.values[0] = remote.into();
            form.values[1] = branch.into();
            form.flag = false;
            self.submit(form);
        }
    }
    pub fn form(&mut self, action: Action, subject: Option<&str>) {
        use Action::*;
        let id = subject.map(str::to_owned).unwrap_or_else(|| {
            if self.selected.is_empty() {
                "HEAD".into()
            } else {
                self.selected.clone()
            }
        });
        let branch = self.repo.branch.clone();
        let remote = self
            .repo
            .remotes
            .first()
            .cloned()
            .unwrap_or_else(|| "origin".into());
        let local = subject
            .and_then(|s| s.strip_prefix("refs/heads/"))
            .unwrap_or(&branch);
        let up = self.repo.upstream(local).unwrap_or_default();
        if action == Upstream && !local.is_empty() {
            self.ask_upstream(local.into(), None);
            return;
        }
        let first_remote = self.repo.remotes.is_empty();
        if action == AddRemote
            || first_remote && matches!(action, Push | Pull | FastForwardBranch | Fetch)
        {
            let destination = if action == Push || first_remote && up.is_empty() {
                local
            } else {
                ""
            };
            let source = if local.is_empty() {
                String::new()
            } else {
                format!("refs/heads/{local}")
            };
            let dialog = Dialog::Remote(RemoteForm {
                target: Form {
                    action: Push,
                    values: [
                        if first_remote { "origin" } else { "" }.into(),
                        destination.into(),
                        source,
                    ],
                    mode: 0,
                    flag: true,
                },
                push_url: String::new(),
                pull_url: String::new(),
                push_after: action == Push,
            });
            if action == AddRemote {
                self.dialog = Some(dialog);
            } else {
                use paint::{Neutral, Positive};
                let message = match action {
                    Push => "There are no remotes to push to, would you like to add one?",
                    Fetch => "There are no remotes to fetch from, would you like to add one?",
                    _ => "There are no remotes to pull from, would you like to add one?",
                };
                self.ask(
                    message,
                    &[("Yes", Positive), ("Cancel", Neutral)],
                    move |app, _| app.dialog = Some(dialog),
                );
            }
            return;
        }
        let (up_remote, up_ref) = self.repo.remote_branch(&up).unwrap_or((&remote, local));
        let mut v = [String::new(), String::new(), String::new()];
        let mut flag = matches!(action, Stash | Push);
        match action {
            Branch => {
                if let Err(e) = self.begin_branch(&id) {
                    self.report_error("Create branch", e);
                }
                return;
            }
            Tag | AnnotatedTag => v[1] = id,
            Merge if subject.is_none() => v[0] = self.repo.merge_source(&id).to_owned(),
            Checkout | Merge | Rebase | Reset | Browse => v[0] = id,
            DeleteBranch => {
                let Some(full) = subject else {
                    self.dialog = Some(Dialog::ChooseBranchToDelete);
                    return;
                };
                let Some(r) = self
                    .repo
                    .refs
                    .iter()
                    .find(|r| r.full == full && r.kind == git::RefType::Branch)
                else {
                    self.report_error(
                        "Delete local branch",
                        "The selected branch no longer exists.",
                    );
                    return;
                };
                // Git checks a local branch against its upstream, falling back to HEAD.
                let base = crate::operations::revision(
                    &self.repo.root,
                    &format!("{}@{{upstream}}", r.label),
                )
                .unwrap_or_else(|_| self.repo.head.clone());
                flag = base.is_empty()
                    || git::git(
                        &self.repo.root,
                        &["rev-list", "-1", &r.id, "--not", &base, "--"],
                    )
                    .is_ok_and(|id| !id.is_empty());
                v[0] = r.label.clone();
                v[1] = r.id.clone();
            }
            RenameBranch => {
                v[0] = subject
                    .unwrap_or(&branch)
                    .trim_start_matches("refs/heads/")
                    .into()
            }
            DeleteTag => {
                v[0] = subject
                    .or_else(|| {
                        self.repo
                            .refs
                            .iter()
                            .find(|r| r.kind == git::RefType::Tag)
                            .map(|r| r.full.as_str())
                    })
                    .unwrap_or("")
                    .trim_start_matches("refs/tags/")
                    .into()
            }
            ApplyStash | Pop | DropStash => v[0] = subject.unwrap_or("stash@{0}").into(),
            RebasePlan => {
                v[0] = subject.map(str::to_owned).unwrap_or_else(|| {
                    if self.selected.is_empty() {
                        "HEAD~1".into()
                    } else {
                        self.selected.clone()
                    }
                })
            }
            Pull | FastForwardBranch | Push => {
                v[0] = up_remote.into();
                v[1] = up_ref.into();
                v[2] = subject.unwrap_or("").into();
            }
            Fetch => v[0] = subject.unwrap_or(up_remote).into(),
            EditRemote | RenameRemote | DeleteRemote => {
                v[0] = subject.unwrap_or(&remote).into();
                if action == EditRemote {
                    v[1] = git::git(&self.repo.root, &["remote", "get-url", &v[0]])
                        .unwrap_or_default();
                }
            }
            Upstream => {
                v[0] = local.into();
                v[1] = up;
            }
            Pick | Revert => {
                v[0] = id;
                if self.repo.commit(&v[0]).is_some_and(|c| c.parents.len() > 1) {
                    v[1] = "1".into();
                }
            }
            Worktree => {
                let start = subject.unwrap_or("HEAD");
                v[1] = start.strip_prefix("refs/heads/").unwrap_or(start).into();
            }
            RemoveWorktree | Ignore => v[0] = subject.unwrap_or("").into(),
            Identity => {
                match Form::identity(&self.repo.root, self.repo.root.as_os_str().is_empty()) {
                    Ok(form) => self.dialog = Some(Dialog::Form(form)),
                    Err(error) => self.report_error("Read Git configuration", error),
                }
                return;
            }
            ExportPatch => v[1] = id,
            Compare => {
                v[0] = subject.unwrap_or("HEAD~1").into();
                v[1] = if self.selected.is_empty() {
                    "HEAD".into()
                } else {
                    self.selected.clone()
                };
            }
            Bisect => v[0] = "HEAD".into(),
            FlowStart => {
                v[1] = if branch.is_empty() {
                    "main".into()
                } else {
                    branch
                }
            }
            FlowFinish => {
                v[0] = branch;
                v[1] = if self.repo.refs.iter().any(|r| r.label == "develop") {
                    "develop".into()
                } else {
                    "main".into()
                };
                v[2] = "main".into();
            }
            _ => {}
        }
        let form = Form {
            action,
            values: v,
            flag,
            mode: 0,
        };
        if subject.is_some() && matches!(action, Tag | AnnotatedTag | RenameBranch) {
            self.ask_ref_name(form);
            return;
        }
        if action == Compare
            || (matches!(action, Pop | ApplyStash | DropStash) && self.repo.stashes.len() == 1)
            || (action == DeleteTag
                && subject.is_none()
                && self
                    .repo
                    .refs
                    .iter()
                    .filter(|r| r.kind == git::RefType::Tag)
                    .count()
                    == 1)
            || matches!(
                action,
                Checkout
                    | Merge
                    | Rebase
                    | RebasePlan
                    | DeleteRemote
                    | Fetch
                    | DeleteTag
                    | DropStash
                    | Pop
                    | ApplyStash
                    | RemoveWorktree
                    | Pick
                    | Revert
                    | Ignore
            ) && subject.is_some()
            || matches!(action, DeleteBranch | LogRef | Fsck | Gc)
            || action == DeleteRemote && self.repo.remotes.len() == 1
        {
            self.submit(form);
        } else {
            self.dialog = Some(Dialog::Form(form));
        }
    }
    fn begin_branch(&mut self, revision: &str) -> Result<()> {
        if self.repo.commits.is_empty() {
            return Err("Create the first commit before creating a branch.".into());
        }
        let base = crate::operations::revision(&self.repo.root, revision)?;
        self.load_through_commit(&base)?;
        if self.multi.is_some() || self.selected != base || !matches!(self.view, View::Graph) {
            self.select(&base);
        }
        self.edit_branch_name(String::new(), None);
        Ok(())
    }
    fn edit_branch_name(&mut self, name: String, error: Option<String>) {
        self.branch_edit = Some(BranchEdit { name, error });
        self.jump = Some(self.selected.clone());
        self.scroll_to_wip = false;
        self.ctx
            .memory_mut(|m| m.request_focus(BRANCH_NAME_FIELD.into()));
        self.ctx.request_repaint();
    }
    pub fn submit_branch(&mut self) {
        if self.busy() {
            return;
        }
        let Some(edit) = self.branch_edit.take() else {
            return;
        };
        if edit.name.trim().is_empty() {
            self.report_error("Create branch", "Enter a branch name.");
            self.edit_branch_name(edit.name, Some("Enter a branch name.".into()));
            return;
        }
        self.submit(Form {
            action: Action::Branch,
            values: [edit.name.clone(), self.selected.clone(), String::new()],
            flag: !self.repo.bare,
            mode: 0,
        });
        if let Some(job) = &mut self.job {
            job.branch_name = Some(edit.name);
        }
    }
    pub fn task<F>(&mut self, operation: impl Into<Operation>, kind: R, output: bool, work: F)
    where
        F: FnOnce(&Path) -> Result<Done> + Send + 'static,
    {
        if self.busy() {
            return;
        }
        let root = if self.repo.root.as_os_str().is_empty() {
            std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
        } else {
            self.repo.root.clone()
        };
        let (tx, rx) = mpsc::channel();
        let ctx = self.ctx.clone();
        let operation = operation.into();
        let update_modules = match &operation {
            Operation::Named(_) => kind != R::Index,
            Operation::Git(action, _) => {
                matches!(kind, R::Switch | R::Move)
                    || matches!(
                        action,
                        Action::Stash
                            | Action::Pop
                            | Action::ApplyStash
                            | Action::Reset
                            | Action::ApplyPatch
                            | Action::Bisect
                            | Action::FlowStart
                            | Action::FlowFinish
                            | Action::Submodule
                    )
            }
        };
        let pending_fetch = self
            .auto_fetch
            .as_ref()
            .filter(|fetch| {
                fetch.root == root
                    && matches!(
                        operation,
                        Operation::Git(
                            Action::Fetch
                                | Action::AddRemote
                                | Action::DeleteRemoteBranch
                                | Action::Pull
                                | Action::FastForwardBranch
                                | Action::Push
                                | Action::EditRemote
                                | Action::RenameRemote
                                | Action::DeleteRemote,
                            _
                        )
                    )
            })
            .map(|fetch| fetch.result.clone());
        let name = operation.label().to_owned();
        let (credentials, endpoint) = crate::credentials::Session::new().ok().unzip();
        self.poll = None;
        std::thread::spawn(move || {
            if let Some(fetch) = pending_fetch {
                let _ = fetch.wait();
            }
            if let Some(endpoint) = endpoint {
                endpoint.install();
            }
            let result = git::tracked(&root, &name, kind, || {
                let done = work(&root)?;
                Ok(if update_modules {
                    done.update_submodules(&root)
                } else {
                    done
                })
            });
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        self.job = Some(Job {
            rx,
            credentials,
            operation,
            started: self.ctx.input(|i| i.time),
            kind,
            undo: None,
            output,
            commit: false,
            branch_name: None,
            select_depth: None,
            retry_push: None,
            form: None,
        });
        self.ctx.request_repaint();
    }

    pub fn apply_commit_edit(&mut self, edit: rebase::CommitEdit) {
        if self.busy() {
            return;
        }
        let depth = edit.select_depth;
        let kind = if edit.action == rebase::CommitAction::Reword && depth == 0 {
            R::Soft
        } else {
            R::Move
        };
        self.task(edit.action.label(), kind, false, move |p| {
            edit.run(p).map(Done::text)
        });
        if let Some(job) = &mut self.job {
            job.select_depth = Some(depth);
        }
    }
    pub fn command(&mut self, operation: impl Into<Operation>, kind: R, argv: Vec<OsString>) {
        self.task(operation, kind, false, move |p| {
            git::console_output(p, &argv, None).map(Done::text)
        })
    }
    pub fn browse_revision(&mut self, revision: &str) {
        match crate::operations::revision(&self.repo.root, revision)
            .and_then(|id| Ok((diff::browse(&self.repo.root, &id)?, id)))
        {
            Ok((paths, revision)) => {
                self.log_activity("Browse revision", &revision);
                self.view = View::Tree {
                    revision,
                    paths,
                    chosen: None,
                    filter: String::new(),
                }
            }
            Err(e) => self.report_error("Browse revision", e),
        }
    }
    pub(crate) fn run_form(&mut self, f: Form) {
        use Action::*;
        let spec = f.action.spec();
        self.dialog = None;
        if f.action == Checkout {
            if let Some(path) = self.linked_checkout(&f.values[0]) {
                self.open(&path, OpenIn::NewTab);
                return;
            }
        }
        match f.action {
            Checkout if f.values[0].starts_with("refs/remotes/") => {
                self.checkout_remote_branch(&f.values[0]);
            }
            RebasePlan => match rebase::Plan::load(
                &self.repo.root,
                if f.flag { None } else { Some(&f.values[0]) },
            ) {
                Ok(p) => self.dialog = Some(Dialog::Plan(p, 0)),
                Err(e) => self.report_error(spec.title, e),
            },
            Browse => self.browse_revision(&f.values[0]),
            Compare => self.open_comparison(
                crate::comparison::ComparisonKind::Revisions,
                &f.values[0],
                &f.values[1],
            ),
            _ => {
                let follow_up =
                    matches!(f.action, Push | Worktree | RemoveWorktree).then(|| f.clone());
                self.task(
                    Operation::for_form(&f, &self.repo),
                    f.kind(),
                    matches!(f.action, LogRef | Fsck | Lfs),
                    move |root| f.run(root),
                );
                if let Some(job) = &mut self.job {
                    job.form = follow_up;
                }
            }
        }
    }
    pub fn stage(&mut self, file: &Change, stage: bool) {
        self.command(
            if stage { "Stage file" } else { "Unstage file" },
            R::Index,
            self.repo.stage_args(file, stage),
        );
    }
    pub fn stage_all(&mut self, stage: bool) {
        let v = if stage {
            git::args(&["add", "-A", "--", "."])
        } else if self.repo.head.is_empty() {
            git::args(&["rm", "--cached", "-r", "-f", "--ignore-unmatch", "--", "."])
        } else {
            git::args(&["reset", "-q", "HEAD", "--", "."])
        };
        self.command(
            if stage {
                "Stage all files"
            } else {
                "Unstage all files"
            },
            R::Index,
            v,
        );
    }
    pub fn commit(&mut self, all: bool) {
        if self.busy() {
            return;
        }
        let d = self.draft.clone();
        let signing = d
            .signing_override
            .filter(|&value| value != self.repo.identity.signing.effective);
        let merging = self.repo.op == "merge";
        let revert_head = self.repo.revert_head.clone();
        let cherry_picking = self.repo.op == "cherry-pick";
        let resolving = merging || revert_head.is_some() || cherry_picking;
        let message_file = self.repo.pending_message.as_ref().map(|(file, _)| *file);
        if d.title.trim().is_empty() && !merging {
            self.report_error("Commit", "Enter a commit message.");
            return;
        }
        self.task("Commit", R::Soft, false, move |p| {
            if merging && !git::git_dir(p)?.join("MERGE_HEAD").is_file() {
                return Err("This merge has already ended.".into());
            }
            if cherry_picking && !git::git_dir(p)?.join("CHERRY_PICK_HEAD").is_file() {
                return Err("This cherry-pick has already ended.".into());
            }
            if let Some(target) = &revert_head {
                git::verify_revert(p, target)?;
            }
            if (all || resolving)
                && !git::execute(p, &["ls-files", "--unmerged", "-z"], None)?.is_empty()
            {
                return Err("Resolve working tree conflicts first.".into());
            }
            if all && !resolving {
                git::git(p, &["add", "-A", "--", "."])?;
            }
            let mut a = vec!["commit"];
            if let Some(sign) = signing {
                a.push(if sign { "-S" } else { "--no-gpg-sign" });
            }
            if d.amend && !resolving {
                a.push("--amend")
            }
            let generated = message_file
                .map(|file| Draft::from_git_message(p, file))
                .transpose()?;
            let input = if generated
                .as_ref()
                .is_some_and(|msg| msg.title == d.title && msg.body == d.body)
                || merging && d.title.trim().is_empty() && d.body.trim().is_empty()
            {
                a.extend(["--no-edit", "--cleanup=strip"]);
                None
            } else {
                let title = if d.title.trim().is_empty() {
                    generated.as_ref().map_or("Merge", |msg| msg.title.as_str())
                } else {
                    d.title.trim()
                };
                a.extend(["-F", "-"]);
                Some(format!("{title}\n\n{}", d.body.trim()))
            };
            let mut output = git::console_output(p, &a, input.as_deref().map(str::as_bytes))?;
            if (revert_head.is_some() || cherry_picking)
                && git::git_dir(p)?.join("sequencer/todo").is_file()
            {
                let op = if cherry_picking {
                    "cherry-pick"
                } else {
                    "revert"
                };
                output.push('\n');
                output.push_str(&git::console_output(p, &[op, "--continue"], None)?);
            }
            Ok(Done::text(output))
        });
        if let Some(j) = &mut self.job {
            j.commit = true;
        }
    }
    pub fn undo_redo(&mut self, redo: bool) {
        if self.busy() {
            return;
        }
        let Some(u) = (if redo {
            self.redo.last()
        } else {
            self.undo.last()
        })
        .cloned() else {
            return;
        };
        if let Some(op) = u.stash_prompt().filter(|_| !self.repo.changes.is_empty()) {
            use paint::{Negative, Neutral};
            let buttons = if op == "rebase" {
                &[("Start Rebase", Negative), ("Cancel", Neutral)]
            } else {
                &[("Yes, Stash Changes", Negative), ("Cancel", Neutral)]
            };
            self.ask(format!("To undo/redo the last {op}, you must stash any changes in branch \"{}\". Do you want to do this now?", self.repo.current()),
                buttons, move |app, _| app.apply_undo(u, redo, true));
        } else {
            self.apply_undo(u, redo, false);
        }
    }

    fn apply_undo(&mut self, u: Undo, redo: bool, stash: bool) {
        let title = format!("{} · {}", if redo { "Redo" } else { "Undo" }, u.title);
        self.task(title.as_str(), R::None, false, move |p| {
            u.apply(p, redo, stash).map(Done::text)
        });
        if let Some(j) = &mut self.job {
            j.undo = Some(redo)
        }
    }
    pub fn sequence(&mut self, verb: &str) {
        if self.repo.op == "cherry-pick" && verb == "continue" {
            self.commit(false);
            return;
        }
        let op = self.repo.op.clone();
        let revert_head = self.repo.revert_head.clone();
        let verb = verb.to_owned();
        self.task("Continue Git operation", R::None, false, move |p| {
            if let Some(target) = &revert_head {
                git::verify_revert(p, target)?;
            }
            let out = if op == "bisect" {
                git::console_output(p, &["bisect", &verb], None)?
            } else {
                rebase::run(p, &[&op, &format!("--{verb}")])?
            };
            Ok(Done::text(out))
        });
    }
    pub fn resolve(&mut self, path: PathBuf) {
        match crate::merge::Conflict::load(&self.repo.root, path) {
            Ok(file) => self.open_conflict(file),
            Err(e) => self.report_error("Open conflict", e),
        }
    }
    pub fn poll_jobs(&mut self) {
        if let Some(session) = self.job.as_mut().and_then(|j| j.credentials.as_mut()) {
            session.poll();
        }
        if let Some(result) = self.job.as_ref().and_then(|j| match j.rx.try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("Git command interrupted.".into())),
            _ => None,
        }) {
            let j = self.job.take().unwrap();
            match result {
                Ok((d, undo)) => {
                    if matches!(j.operation, Operation::Git(Action::AddRemote, _))
                        && matches!(&self.dialog, Some(Dialog::Remote(_)))
                    {
                        self.dialog = None;
                    }
                    let cloned = matches!(j.operation, Operation::Git(Action::Clone, _));
                    let entry = LogEntry::new(
                        d.opened.as_deref().unwrap_or(&self.repo.root),
                        j.operation.label(),
                        &d.text,
                        false,
                    );
                    if j.output {
                        let text = if entry.details.text.trim().is_empty() {
                            "Command completed.".into()
                        } else {
                            entry.details.text.clone()
                        };
                        self.dialog = Some(Dialog::Output(j.operation.label().into(), text));
                    }
                    self.record_result(j.operation, entry);
                    if let Some((remote, result)) = d.remote_fetch {
                        let failed = result.is_err();
                        let output = result.unwrap_or_else(|error| error);
                        let entry = LogEntry::new(&self.repo.root, "Fetch", &output, failed);
                        self.record_result(Operation::Git(Action::Fetch, remote), entry);
                    }
                    if let Some(redo) = j.undo {
                        if redo {
                            if let Some(u) = self.redo.pop() {
                                self.undo.push(u)
                            }
                        } else if let Some(u) = self.undo.pop() {
                            self.redo.push(u)
                        }
                    } else {
                        self.redo.clear();
                        if let Some(u) = undo {
                            self.undo.push(u)
                        }
                    }
                    if j.commit {
                        self.draft = Draft::default();
                        self.save();
                    }
                    // Discard only the untouched suggestion. Keep anything the user typed.
                    if d.aborted_stash && self.draft.stash_prefill {
                        if let Some(restore) = &self.repo.stash_restore {
                            if Draft::message_parts(&restore.message)
                                == (self.draft.title.as_str(), self.draft.body.as_str())
                            {
                                self.draft.title.clear();
                                self.draft.body.clear();
                            }
                        }
                    }
                    if let Some(p) = d.opened {
                        self.open(&p, OpenIn::NewTab);
                        if cloned && self.repo.root == p && !self.repo.modules.is_empty() {
                            use paint::{Neutral, Positive};
                            self.ask(
                                format!(
                                    "Would you like to initialize submodules for {}?",
                                    git::name(&p)
                                ),
                                &[("Yes", Positive), ("No", Neutral)],
                                |app, choice| {
                                    if choice == "Yes" {
                                        app.run_form(Form {
                                            action: Action::UpdateModules,
                                            values: Default::default(),
                                            mode: 0,
                                            flag: false,
                                        });
                                    }
                                },
                            );
                        }
                    } else {
                        self.refresh(true);
                        if let Some(depth) = j.select_depth {
                            self.message_edit = None;
                            if let Some(id) =
                                self.repo.linear_history().get(depth).map(|c| c.id.clone())
                            {
                                self.select(&id);
                                self.jump = Some(id);
                            }
                        }
                        if let Some(target) = d.push.filter(|_| {
                            !j.credentials
                                .as_ref()
                                .is_some_and(|session| session.canceled())
                        }) {
                            self.submit(target.clone());
                            if let Some(job) = &mut self.job {
                                job.retry_push = Some(target);
                            }
                        }
                    }
                    if let Some(form) = j.form.filter(|f| f.action == Action::Worktree) {
                        let path = self.repo.root.join(form.values[0].trim());
                        let name = if form.values[2].is_empty() {
                            git::name(&path)
                        } else {
                            form.values[2].clone()
                        };
                        self.ask_open_worktree(path, &name);
                    }
                    if let Some((tag, targets)) = d.remote_tags {
                        self.ask_delete_remote_tags(tag, targets);
                    }
                    if let Some(error) = d.submodule_error {
                        self.report_error("Update submodules", error);
                    }
                }
                Err(e) => {
                    self.refresh(true);
                    if j.form.is_some_and(|form| self.retry_prompt(form, &e)) {
                        return;
                    }
                    if let Some(target) = j.retry_push {
                        self.dialog = Some(Dialog::Form(target));
                    }
                    if j.select_depth.is_some() && self.repo.op == "rebase" {
                        self.select("");
                        self.prefs.right = true;
                    }
                    let entry = LogEntry::new(&self.repo.root, j.operation.label(), &e, true);
                    if let Some(name) = j.branch_name {
                        let detail = &entry.details.text;
                        self.edit_branch_name(
                            name,
                            Some(detail.lines().next().unwrap_or(detail).into()),
                        );
                    }
                    self.record_result(j.operation, entry);
                }
            }
        }
        if self.busy() {
            self.ctx.request_repaint_after(Duration::from_millis(80));
            return;
        }
        if let Some(result) = self.poll.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err("Repository read interrupted.".into()))
            }
            Err(mpsc::TryRecvError::Empty) => None,
        }) {
            self.poll = None;
            match result {
                Ok(RepoUpdate::Snapshot(repo)) => self.update_repo(*repo, false),
                Ok(RepoUpdate::Earlier(page)) => self.append_history(page, EARLIER_COMMITS),
                Ok(RepoUpdate::ThroughEnd(page, selected, search)) => {
                    let count = page.commits.len();
                    self.append_history(page, count);
                    if self.selected == selected
                        && self.search == search
                        && matches!(self.view, View::Graph)
                    {
                        self.select_last_visible();
                    }
                }
                Err(e) => {
                    self.full_search = None;
                    self.record_log(LogEntry::new(&self.repo.root, "Read repository", &e, true))
                }
            }
        }
        if self.shot.is_none() {
            self.poll_auto_fetch(Instant::now());
        }
        if self.shot.is_none()
            && self.poll.is_none()
            && self.last_poll.elapsed() > Duration::from_secs(5)
            && self.ctx.input(|i| i.focused)
        {
            self.refresh_in_background();
        }
        self.ctx.request_repaint_after(Duration::from_secs(2));
    }

    pub(super) fn show_sign_in(&mut self, ctx: &egui::Context) -> bool {
        let Some(session) = self.job.as_mut().and_then(|job| job.credentials.as_mut()) else {
            return false;
        };
        let Some(request) = session.active.as_mut() else {
            return false;
        };
        if let Some(submit) = request.show(ctx) {
            let result = if submit {
                request.submit()
            } else {
                session.cancel();
                Ok(())
            };
            session.active = None;
            if let Err(e) = result {
                self.report_error("HTTPS sign-in", e.to_string());
            }
        }
        true
    }

    pub(super) fn poll_auto_fetch(&mut self, now: Instant) {
        if let Some((root, result)) = self
            .auto_fetch
            .as_ref()
            .and_then(|f| Some((&f.root, f.result.get()?)))
        {
            if self.poll.is_none() {
                let active = *root == self.repo.root;
                let failure = result
                    .as_ref()
                    .err()
                    .map(|e| LogEntry::new(root, "Auto-fetch", e, true));
                self.auto_fetch = None;
                if let Some(entry) = failure {
                    self.record_log(entry);
                }
                if active {
                    self.refresh_in_background();
                }
            }
        }
        if now >= self.next_auto_fetch {
            self.next_auto_fetch = now + AUTO_FETCH_INTERVAL;
            if self.auto_fetch.is_none() && !self.busy() && !self.repo.remotes.is_empty() {
                let root = self.repo.root.clone();
                let result = Arc::new(OnceLock::new());
                self.auto_fetch = Some(AutoFetch {
                    root: root.clone(),
                    result: result.clone(),
                });
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let _ = result.set(git::console_output(
                        &root,
                        &[
                            "-c",
                            "credential.interactive=false",
                            "fetch",
                            "--all",
                            "--prune",
                            "--no-write-fetch-head",
                            "--recurse-submodules",
                            "--quiet",
                        ],
                        None,
                    ));
                    ctx.request_repaint();
                });
            }
        }
        self.ctx
            .request_repaint_after(self.next_auto_fetch.saturating_duration_since(now));
    }
}
