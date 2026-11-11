use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use anyhow::Result;
use edtui::actions::{CopyLine, CopySelection, DeleteLine, DeleteSelection, InsertChar, Paste};
use edtui::{EditorEventHandler, EditorMode, EditorState, Index2, Lines, RowIndex};
use notify::RecommendedWatcher;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Matcher, Utf32Str};
use ratatui::DefaultTerminal;
use ratatui::crossterm::cursor::SetCursorStyle;
use ratatui::crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
    MouseEventKind,
};
use ratatui::crossterm::execute;
use ratatui::layout::Position;

use crate::config::{self, Config, Dates, EditorKeys, TabNumbers};
use crate::index::{
    self, Filter, FolderRow, TagRow, build_folder_tree, build_tag_tree, dir_key, tag_key,
};
use crate::session::{self, Session};
use crate::store::{Reload, SaveOutcome, Store};
use crate::task::{self, Task};
use crate::ui::{self, Hits};
use crate::watch;

mod browser;
mod folders;
pub(crate) mod form;
pub use browser::{Browser, DirRow};
pub use menu::Menu;
pub use navigate::TreeRow;
pub use settings::{SETTINGS_SECTIONS, SettingKind, SettingsPage};
pub mod keymap;
mod keys;
mod markdown;
mod menu;
mod mouse;
mod navigate;
mod persist;
mod picker;
mod popup;
mod settings;
mod sync;
mod tabs;
mod tasks;

#[cfg(test)]
mod tests;

const STATUS_TTL: Duration = Duration::from_secs(3);
const UNDO_TRASH_WINDOW: Duration = Duration::from_secs(5);
const WHEEL_STEP: usize = 3;
const DOUBLE_CLICK: Duration = Duration::from_millis(400);
const TAG_POPUP_MAX: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Tree,
    List,
    Editor,
}

/// Which layer receives input, top-most first. Both `on_key` and `on_mouse` dispatch on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Overlay,
    Settings,
    Popup,
    Main,
}

pub struct Tab {
    pub path: PathBuf,
    pub editor: EditorState,
    pub pinned: bool,
    pub dirty: bool,
    pub last_edit: Instant,
    pub preview: bool,
    pub preview_scroll: u16,
    /// Largest useful `preview_scroll` for the last rendered width/height.
    pub preview_max: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmAction {
    Purge(PathBuf),
    /// Move these tasks to trash after the user confirms the count.
    TrashMany(Vec<PathBuf>),
    DeleteFolder(PathBuf),
    RemoveRoot(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptKind {
    NewFolder(PathBuf),
    RenameFolder(PathBuf),
    /// Create `parent/<name>` from the folder browser and add it as a root.
    NewRoot(PathBuf),
    /// New-task template (settings page).
    Template,
    /// Path to a checklist / text file to turn into a batch create form.
    IngestFile,
}

/// Collapse key of the `tags` section in the tree.
pub const TAGS_KEY: &str = "tags";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Overlay {
    None,
    Confirm(ConfirmAction),
    Prompt(PromptKind),
    /// Move-task picker for the task at this path. Extra targets live in `move_targets`.
    Picker(PathBuf),
    /// Set or clear due date/time on the listed tasks. Blank fields are left alone.
    Batch(form::BatchEdit),
    Menu(Menu),
    /// Folder browser (add root).
    Browse,
}

/// Internal list drag (TUI mouse only; not desktop-native DnD).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drag {
    pub sources: Vec<PathBuf>,
    pub start: Position,
    pub pos: Position,
    pub active: bool,
    pub label: String,
}

impl Drag {
    pub fn ghost_text(&self) -> String {
        if self.sources.len() != 1 {
            format!(" {} items ", self.sources.len())
        } else {
            let name = crate::ui::truncate(&self.label, 22);
            format!(" · {name} ")
        }
    }
}

/// True when `dest` is a folder the sources may be moved into.
pub fn dest_allowed(sources: &[PathBuf], dest: &Path) -> bool {
    if sources.is_empty() {
        return false;
    }
    if sources.iter().any(|s| s == dest) {
        return false;
    }
    if sources
        .iter()
        .all(|s| s.parent().is_some_and(|p| p == dest))
    {
        return false;
    }
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortMode {
    #[default]
    Modified,
    Title,
    Created,
}

impl SortMode {
    fn name(self) -> &'static str {
        match self {
            SortMode::Modified => "modified",
            SortMode::Title => "title",
            SortMode::Created => "created",
        }
    }

    fn parse(s: &str) -> SortMode {
        match s {
            "title" => SortMode::Title,
            "created" => SortMode::Created,
            _ => SortMode::Modified,
        }
    }
}

/// `#tag` completion popup anchored at the editor cursor; candidates extend what is typed.
pub struct Popup {
    pub candidates: Vec<String>,
    pub sel: usize,
    /// Chars typed after `#` (the part already present in the buffer).
    pub typed: usize,
}

/// Responsive layout chosen by the last draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    #[default]
    Wide,
    Narrow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Conflict,
    Failed,
    Reloaded,
    Info,
}

pub struct Status {
    pub kind: StatusKind,
    pub text: String,
    pub at: Instant,
    pub ttl: Duration,
}

pub struct App {
    pub store: Store,
    pub cfg: Config,
    matcher: Matcher,
    pub filter: Filter,
    pub collapsed: HashSet<String>,
    pub tree_rows: Vec<TreeRow>,
    pub tree_sel: usize,
    pub tree_offset: usize,
    pub visible: Vec<usize>,
    pub list_sel: usize,
    pub list_offset: usize,
    pub query: EditorState,
    query_handler: EditorEventHandler,
    pub search_active: bool,
    pub tabs: Vec<Tab>,
    pub active: usize,
    editor_handler: EditorEventHandler,
    /// Key scheme the running editor handler uses; switched live by the settings page.
    pub keys: EditorKeys,
    pub keymap: keymap::Keymap,
    pub sort: SortMode,
    pub popup: Option<Popup>,
    pub prompt: EditorState,
    pub picker_query: EditorState,
    pub picker_sel: usize,
    pub picker_rows: Vec<PathBuf>,
    pub browser: browser::Browser,
    /// Folder given on the command line: applied as the filter after the session restore.
    pub start_filter: Option<PathBuf>,
    /// Trash paths from the last trash action, for `u`.
    last_trash: Option<(Vec<PathBuf>, Instant)>,
    /// Paths included in the open move picker.
    move_targets: Vec<PathBuf>,
    /// Multi-selection by task path. Empty means actions apply to the cursor row.
    pub selected: HashSet<PathBuf>,
    sel_anchor: Option<usize>,
    pub form: Option<form::TaskForm>,
    pub form_zones: Vec<form::FormZone>,
    /// Local `YYYY-MM-DD HH:MM` of the last view refresh.
    clock_stamp: String,
    pub focus: Pane,
    /// Navigator column shown (`Ctrl+b` / ▤ toggles).
    pub sidebar: bool,
    /// Settings page replaces the main view while `Some`.
    pub settings: Option<SettingsPage>,
    /// Narrow layout: tree hidden behind its header row so the list gets the space.
    pub tree_folded: bool,
    /// Last terminal cursor shape we emitted (`None` = default / editor-drawn).
    cursor_shape: Option<SetCursorStyle>,
    pub overlay: Overlay,
    pub layout: Layout,
    pub status: Option<Status>,
    pub hits: Hits,
    watch_rx: Receiver<PathBuf>,
    watchers: Vec<RecommendedWatcher>,
    /// Files that appeared in the watcher batch being handled (see `on_external_batch`).
    batch_added: Vec<PathBuf>,
    pending_g: bool,
    /// Last list-row click `(row, when)` for double-click detection.
    last_click: Option<(usize, Instant)>,
    /// Sidebar separator being dragged: screen column where the sidebar starts.
    pub sidebar_drag: Option<u16>,
    /// Internal list drag (TUI mouse only; not desktop-native DnD).
    pub drag: Option<Drag>,
    session_ready: bool,
    session_warned: bool,
    quit: bool,
}

fn single_line(text: &str) -> EditorState {
    let mut s = EditorState::new(Lines::from(text));
    s.set_single_line(true);
    s.mode = EditorMode::Insert;
    s.cursor = Index2::new(0, text.chars().count());
    s
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (chunk.get(1).copied().unwrap_or(0) as u32) << 8
            | chunk.get(2).copied().unwrap_or(0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

impl App {
    pub fn new(
        cfg: Config,
        store: Store,
        watch_rx: Receiver<PathBuf>,
        watchers: Vec<RecommendedWatcher>,
    ) -> Self {
        let keys = cfg.editor.keys;
        let keymap = keymap::Keymap::resolve(&cfg.keys);
        let editor_handler = match keys {
            EditorKeys::Emacs => EditorEventHandler::emacs_mode(),
            EditorKeys::Vim => EditorEventHandler::vim_mode(),
        };
        let mut app = App {
            store,
            cfg,
            matcher: Matcher::new(nucleo_matcher::Config::DEFAULT),
            filter: Filter::All,
            collapsed: HashSet::new(),
            tree_rows: Vec::new(),
            tree_sel: 0,
            tree_offset: 0,
            visible: Vec::new(),
            list_sel: 0,
            list_offset: 0,
            query: single_line(""),
            query_handler: EditorEventHandler::emacs_mode(),
            search_active: false,
            tabs: Vec::new(),
            active: 0,
            editor_handler,
            keys,
            keymap,
            sort: SortMode::default(),
            popup: None,
            prompt: single_line(""),
            picker_query: single_line(""),
            picker_sel: 0,
            picker_rows: Vec::new(),
            browser: browser::Browser::default(),
            start_filter: None,
            last_trash: None,
            move_targets: Vec::new(),
            selected: HashSet::new(),
            sel_anchor: None,
            form: None,
            form_zones: Vec::new(),
            clock_stamp: String::new(),
            focus: Pane::List,
            sidebar: true,
            settings: None,
            tree_folded: false,
            cursor_shape: None,
            overlay: Overlay::None,
            layout: Layout::default(),
            status: None,
            hits: Hits::default(),
            watch_rx,
            watchers,
            batch_added: Vec::new(),
            pending_g: false,
            last_click: None,
            sidebar_drag: None,
            drag: None,
            session_ready: false,
            session_warned: false,
            quit: false,
        };
        if !app.keymap.warnings.is_empty() {
            app.set_status(StatusKind::Failed, app.keymap.warnings.join("; "));
        }
        app.refresh();
        app.catch_up_recurring();
        app
    }

    pub fn layer(&self) -> Layer {
        if self.overlay != Overlay::None {
            Layer::Overlay
        } else if self.settings.is_some() {
            Layer::Settings
        } else if self.popup.is_some() && self.focus == Pane::Editor {
            Layer::Popup
        } else {
            Layer::Main
        }
    }

    pub fn run(&mut self, term: &mut DefaultTerminal) -> Result<()> {
        self.restore_session();
        while !self.quit {
            self.refresh_clock();
            term.draw(|f| self.hits = ui::draw(f, self))?;
            self.apply_cursor_shape();
            if event::poll(Duration::from_millis(100))? {
                self.handle(event::read()?);
            }
            let mut changed: HashSet<PathBuf> = HashSet::new();
            while let Ok(p) = self.watch_rx.try_recv() {
                changed.insert(p);
            }
            if !changed.is_empty() {
                self.on_external_batch(changed.into_iter().collect());
            }
            for i in 0..self.tabs.len() {
                if self.tabs[i].dirty
                    && self.tabs[i].last_edit.elapsed()
                        >= Duration::from_millis(self.cfg.editor.autosave_ms)
                {
                    self.save_tab(i);
                }
            }
            if self.status.as_ref().is_some_and(|s| s.at.elapsed() > s.ttl) {
                self.status = None;
            }
        }
        self.save_all_tabs();
        if self.cursor_shape.is_some() {
            let _ = execute!(std::io::stdout(), SetCursorStyle::DefaultUserShape);
        }
        self.persist_session();
        self.rescue_unsaved()
    }

    /// Tabs still dirty after the final save (disk full, permissions…): write their text
    /// under the state directory and report it, so quitting never loses a task.
    fn rescue_unsaved(&self) -> Result<()> {
        let dirty: Vec<&Tab> = self.tabs.iter().filter(|t| t.dirty).collect();
        if dirty.is_empty() {
            return Ok(());
        }
        let dir = session::path()
            .and_then(|p| p.parent().map(|d| d.join("unsaved")))
            .unwrap_or_else(std::env::temp_dir);
        std::fs::create_dir_all(&dir)?;
        let stamp = chrono::Local::now().format("%Y-%m-%dT%H-%M-%S");
        let mut saved = Vec::new();
        for t in dirty {
            let stem = t
                .path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("task");
            let p = dir.join(format!("{stem}-{stamp}.md"));
            std::fs::write(&p, t.editor.lines.to_string())?;
            saved.push(p);
        }
        let list: Vec<String> = saved.iter().map(|p| p.display().to_string()).collect();
        anyhow::bail!(
            "{} task(s) could not be saved; text kept in:\n  {}",
            list.len(),
            list.join("\n  ")
        )
    }

    /// Terminal cursor shape for the current state: `None` = the editor paints its own.
    fn desired_cursor_shape(&self) -> Option<SetCursorStyle> {
        use config::CursorShape as C;
        let e = &self.cfg.editor;
        if e.cursor == C::Drawn || self.settings.is_some() || self.overlay != Overlay::None {
            return None;
        }
        let tab = self.active_tab()?;
        if self.focus != Pane::Editor || tab.preview {
            return None;
        }
        // Vim: the shape follows the mode; emacs: the configured shape.
        let shape = match (self.keys, tab.editor.mode) {
            (EditorKeys::Vim, EditorMode::Insert | EditorMode::Search) => C::Bar,
            (EditorKeys::Vim, EditorMode::Normal) => C::Block,
            (EditorKeys::Vim, EditorMode::Visual) => C::Underline,
            (EditorKeys::Emacs, _) => e.cursor,
        };
        Some(match (shape, e.blink) {
            (C::Bar, true) => SetCursorStyle::BlinkingBar,
            (C::Bar, false) => SetCursorStyle::SteadyBar,
            (C::Underline, true) => SetCursorStyle::BlinkingUnderScore,
            (C::Underline, false) => SetCursorStyle::SteadyUnderScore,
            (_, true) => SetCursorStyle::BlinkingBlock,
            (_, false) => SetCursorStyle::SteadyBlock,
        })
    }

    /// Emit DECSCUSR only when the shape changes.
    fn apply_cursor_shape(&mut self) {
        let want = self.desired_cursor_shape();
        if want == self.cursor_shape {
            return;
        }
        let style = want.unwrap_or(SetCursorStyle::DefaultUserShape);
        let _ = execute!(std::io::stdout(), style);
        self.cursor_shape = want;
    }

    pub fn active_tasks(&self) -> &[Task] {
        if self.filter == Filter::Trash {
            &self.store.trash
        } else {
            &self.store.tasks
        }
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active)
    }

    /// Current local time and date, for classifying due dates (`Task::due_status`).
    pub fn now(&self) -> (chrono::NaiveTime, chrono::NaiveDate) {
        let now = chrono::Local::now();
        (now.time(), now.date_naive())
    }

    /// `(task, in_trash)` for a path known to the store.
    pub fn task_by_path(&self, path: &Path) -> Option<(&Task, bool)> {
        self.store
            .tasks
            .iter()
            .find(|n| n.path == path)
            .map(|n| (n, false))
            .or_else(|| {
                self.store
                    .trash
                    .iter()
                    .find(|n| n.path == path)
                    .map(|n| (n, true))
            })
    }

    pub fn tab_task(&self, i: usize) -> Option<&Task> {
        self.tabs
            .get(i)
            .and_then(|t| self.task_by_path(&t.path))
            .map(|(n, _)| n)
    }

    pub fn current_task(&self) -> Option<&Task> {
        self.tab_task(self.active)
    }

    pub fn tab_in_trash(&self, i: usize) -> bool {
        self.tabs
            .get(i)
            .and_then(|t| self.task_by_path(&t.path))
            .is_some_and(|(_, t)| t)
    }

    pub fn query_text(&self) -> String {
        self.query.lines.to_string()
    }

    pub fn status_text(&self) -> Option<(StatusKind, &str)> {
        self.status.as_ref().map(|s| (s.kind, s.text.as_str()))
    }

    /// Human label of the current filter for the status bar.
    pub fn filter_label(&self) -> String {
        match &self.filter {
            Filter::All => "All tasks".to_string(),
            Filter::Trash => "trash".to_string(),
            Filter::Today => "Today".to_string(),
            Filter::Upcoming => "Upcoming".to_string(),
            Filter::Overdue => "Overdue".to_string(),
            Filter::Completed => "Completed".to_string(),
            Filter::Unscheduled => "Unscheduled".to_string(),
            Filter::Tag(t) => format!("#{t}"),
            Filter::Folder(d) => self.store.folder_label(d),
        }
    }

    fn set_status(&mut self, kind: StatusKind, text: String) {
        self.set_status_ttl(kind, text, STATUS_TTL);
    }

    fn set_status_ttl(&mut self, kind: StatusKind, text: String, ttl: Duration) {
        self.status = Some(Status {
            kind,
            text,
            at: Instant::now(),
            ttl,
        });
    }

    fn fail(&mut self, what: &str, e: impl std::fmt::Display) {
        self.set_status(StatusKind::Failed, format!("{what} failed: {e}"));
    }

    fn new_editor(&self, text: &str) -> EditorState {
        let mut editor = EditorState::new(Lines::from(text));
        if self.keys == EditorKeys::Emacs {
            editor.mode = EditorMode::Insert;
        }
        markdown::refresh(&mut editor, self.cfg.editor.highlight);
        editor
    }

    fn folder_exists(&self, dir: &Path) -> bool {
        self.store.roots.iter().any(|r| r.dir == dir) || self.store.folders.iter().any(|f| f == dir)
    }

    /// Rebuild tree rows and the visible list after any store/filter/query change.
    fn refresh(&mut self) {
        match &self.filter {
            Filter::Tag(t) => {
                let exists = self
                    .store
                    .tasks
                    .iter()
                    .any(|n| n.tags.iter().any(|tag| index::is_under(tag, t)));
                if !exists {
                    self.filter = Filter::All;
                }
            }
            Filter::Folder(d) if !self.folder_exists(d) => {
                self.filter = Filter::All;
            }
            _ => {}
        }
        let prev = self.tree_rows.get(self.tree_sel).cloned();
        let mut rows = vec![
            TreeRow::Today,
            TreeRow::Upcoming,
            TreeRow::Overdue,
            TreeRow::Unscheduled,
            TreeRow::All,
            TreeRow::Completed,
        ];
        rows.extend(
            build_folder_tree(&self.store, &self.collapsed)
                .into_iter()
                .map(TreeRow::Folder),
        );
        // Trash only shows once it has something (or while it is the active filter).
        if !self.store.trash.is_empty() || self.filter == Filter::Trash {
            rows.push(TreeRow::Trash);
        }
        let tags = build_tag_tree(&self.store.tasks, &self.collapsed);
        if !tags.rows.is_empty() {
            rows.push(TreeRow::Header(""));
            rows.push(TreeRow::Header("tags"));
            if !self.collapsed.contains(TAGS_KEY) {
                rows.extend(tags.rows.into_iter().map(TreeRow::Tag));
            }
        }
        self.tree_sel = prev
            .and_then(|p| rows.iter().position(|r| r.same_as(&p)))
            .unwrap_or(0)
            .min(rows.len() - 1);
        self.tree_rows = rows;

        let query = self.query_text();
        let tasks = if self.filter == Filter::Trash {
            &self.store.trash
        } else {
            &self.store.tasks
        };
        let (now, today) = self.now();
        let mut visible =
            index::visible(tasks, &self.filter, &query, &mut self.matcher, today, now);
        let fixed = matches!(
            self.filter,
            Filter::Today | Filter::Upcoming | Filter::Overdue | Filter::Completed
        );
        if query.trim().is_empty() && !fixed {
            match self.sort {
                SortMode::Modified => {}
                SortMode::Title => visible.sort_by(|&a, &b| {
                    tasks[a]
                        .title
                        .to_lowercase()
                        .cmp(&tasks[b].title.to_lowercase())
                        .then_with(|| tasks[b].modified.cmp(&tasks[a].modified))
                }),
                SortMode::Created => visible.sort_by(|&a, &b| {
                    tasks[b]
                        .created
                        .cmp(&tasks[a].created)
                        .then_with(|| tasks[b].modified.cmp(&tasks[a].modified))
                }),
            }
        }
        self.visible = visible;
        let cur = self
            .active_tab()
            .and_then(|t| self.active_tasks().iter().position(|n| n.path == t.path));
        self.list_sel = cur
            .and_then(|c| self.visible.iter().position(|&i| i == c))
            .unwrap_or(self.list_sel)
            .min(self.visible.len().saturating_sub(1));
    }

    /// Recompute time-based views when the local minute changes, without a restart.
    fn refresh_clock(&mut self) {
        let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
        if self.clock_stamp == stamp {
            return;
        }
        self.clock_stamp = stamp;
        self.refresh();
    }
}
