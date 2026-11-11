//! Right-click context menu: building, running, key handling.
//!
//! Task-target menus (tab, list row, editor) compose from shared builders so a
//! new task action is added once and appears everywhere that targets a task.

use super::*;

pub(super) use super::clipboard::clipboard_text;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuAction {
    OpenPinned(PathBuf),
    MoveTask(PathBuf),
    TrashTask(PathBuf),
    RestoreTask(PathBuf),
    PurgeTask(PathBuf),
    CopyPath(PathBuf),
    NewTaskIn(Option<PathBuf>),
    NewTaskTag(String),
    IngestFile,
    NewFolder(PathBuf),
    RenameFolder(PathBuf),
    DeleteFolder(PathBuf),
    RemoveRoot(usize),
    ToggleFold(usize),
    CloseTab(usize),
    CloseOthers(usize),
    CloseAll,
    TogglePin(usize),
    Cut,
    Copy,
    Paste,
    TogglePreview,
    InsertTag,
    SortBy(SortMode),
    Settings,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    pub label: String,
    /// Hotkey shown on the right; pressing it runs the item.
    pub key: Option<char>,
    pub action: MenuAction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    pub items: Vec<MenuItem>,
    pub sel: usize,
    /// Screen position of the right-click.
    pub at: Position,
}

fn item(label: &str, key: Option<char>, action: MenuAction) -> MenuItem {
    MenuItem {
        label: label.to_string(),
        key,
        action,
    }
}

/// Which shared task actions to include for a task target.
#[derive(Clone, Copy)]
struct TaskMenu {
    open: bool,
    manage: bool,
    copy_path: bool,
}

impl TaskMenu {
    const TAB: Self = Self {
        open: false,
        manage: true,
        copy_path: true,
    };
    const LIST: Self = Self {
        open: true,
        manage: true,
        copy_path: true,
    };
    const EDITOR: Self = Self {
        open: false,
        manage: true,
        copy_path: true,
    };
}

fn task_items(path: PathBuf, trash: bool, which: TaskMenu) -> Vec<MenuItem> {
    use MenuAction as A;
    let mut items = Vec::new();
    if which.open && !trash {
        items.push(item(
            "open in new tab",
            Some('o'),
            A::OpenPinned(path.clone()),
        ));
    }
    if which.manage {
        if trash {
            items.push(item("restore", Some('r'), A::RestoreTask(path.clone())));
            items.push(item(
                "delete permanently…",
                Some('d'),
                A::PurgeTask(path.clone()),
            ));
        } else {
            items.push(item(
                "move to folder…",
                Some('m'),
                A::MoveTask(path.clone()),
            ));
            items.push(item("trash", Some('d'), A::TrashTask(path.clone())));
        }
    }
    if which.copy_path {
        items.push(item("copy path", Some('y'), A::CopyPath(path)));
    }
    items
}

fn tab_chrome_items(i: usize, pinned: bool) -> Vec<MenuItem> {
    use MenuAction as A;
    vec![
        item("close", Some('w'), A::CloseTab(i)),
        item("close others", None, A::CloseOthers(i)),
        item("close all", None, A::CloseAll),
        item(
            if pinned {
                "unpin (make preview)"
            } else {
                "pin"
            },
            Some('p'),
            A::TogglePin(i),
        ),
    ]
}

fn editor_edit_items(preview: bool) -> Vec<MenuItem> {
    use MenuAction as A;
    let mut items = Vec::new();
    if !preview {
        items.push(item("cut", Some('x'), A::Cut));
        items.push(item("copy", Some('c'), A::Copy));
        items.push(item("paste", Some('v'), A::Paste));
        items.push(item("insert tag…", Some('#'), A::InsertTag));
    }
    items.push(item(
        if preview { "edit" } else { "preview" },
        Some('l'),
        A::TogglePreview,
    ));
    items
}

fn fold_item(has_children: bool, row: usize) -> MenuItem {
    item(
        if has_children {
            "collapse / expand"
        } else {
            ""
        },
        Some(' '),
        MenuAction::ToggleFold(row),
    )
}

impl App {
    /// Build the right-click menu for whatever is under `pos`.
    pub(super) fn menu_at(&self, pos: Position) -> Vec<MenuItem> {
        use MenuAction as A;
        if let Some(&(i, _)) = self.hits.tabs.iter().find(|(_, r)| r.contains(pos)) {
            let tab = &self.tabs[i];
            let trash = self.tab_in_trash(i);
            let mut items = tab_chrome_items(i, tab.pinned);
            items.extend(task_items(tab.path.clone(), trash, TaskMenu::TAB));
            return items;
        }
        if let Some(i) = self.hits.tree_rows.iter().position(|r| r.contains(pos)) {
            let row = self.tree_offset + i;
            return match self.tree_rows.get(row) {
                Some(TreeRow::Folder(f)) if self.is_root(&f.dir) => vec![
                    item(
                        "new task here",
                        Some('n'),
                        A::NewTaskIn(Some(f.dir.clone())),
                    ),
                    item("new subfolder…", Some('N'), A::NewFolder(f.dir.clone())),
                    item("remove from todo-rs…", Some('D'), A::RemoveRoot(f.root)),
                    fold_item(f.has_children, row),
                ],
                Some(TreeRow::Folder(f)) => vec![
                    item(
                        "new task here",
                        Some('n'),
                        A::NewTaskIn(Some(f.dir.clone())),
                    ),
                    item("new subfolder…", Some('N'), A::NewFolder(f.dir.clone())),
                    item("rename…", Some('R'), A::RenameFolder(f.dir.clone())),
                    item("delete", Some('D'), A::DeleteFolder(f.dir.clone())),
                    fold_item(f.has_children, row),
                ],
                Some(TreeRow::Tag(t)) => vec![
                    item(
                        &format!("new task with #{}", t.path),
                        Some('n'),
                        A::NewTaskTag(t.path.clone()),
                    ),
                    fold_item(t.has_children, row),
                ],
                Some(TreeRow::All) => vec![
                    item("new task", Some('n'), A::NewTaskIn(None)),
                    item("ingest file…", Some('I'), A::IngestFile),
                ],
                _ => Vec::new(),
            };
        }
        if let Some(i) = self.hits.list_rows.iter().position(|r| r.contains(pos)) {
            let Some(&idx) = self.visible.get(self.list_offset + i) else {
                return Vec::new();
            };
            let path = self.active_tasks()[idx].path.clone();
            let trash = self.filter == Filter::Trash;
            return task_items(path, trash, TaskMenu::LIST);
        }
        if self.hits.editor.contains(pos) && !self.tabs.is_empty() {
            let preview = self.active_tab().is_some_and(|t| t.preview);
            let path = self.tabs[self.active].path.clone();
            let trash = self.tab_in_trash(self.active);
            let mut items = editor_edit_items(preview);
            items.extend(task_items(path, trash, TaskMenu::EDITOR));
            return items;
        }
        // Empty space: list body, tab bar, status bar.
        let mut items = vec![item("new task", Some('n'), A::NewTaskIn(None))];
        for (mode, key) in [
            (SortMode::Modified, '1'),
            (SortMode::Title, '2'),
            (SortMode::Created, '3'),
        ] {
            let mark = if self.sort == mode { "▎" } else { " " };
            items.push(item(
                &format!("{mark}sort by {}", mode.name()),
                Some(key),
                A::SortBy(mode),
            ));
        }
        items.push(item("settings", Some(','), A::Settings));
        items
    }

    pub(super) fn open_menu(&mut self, pos: Position) {
        let items: Vec<MenuItem> = self
            .menu_at(pos)
            .into_iter()
            .filter(|i| !i.label.is_empty())
            .collect();
        if items.is_empty() {
            self.overlay = Overlay::None;
            return;
        }
        self.popup = None;
        self.overlay = Overlay::Menu(Menu {
            items,
            sel: 0,
            at: pos,
        });
    }

    pub(super) fn run_menu(&mut self, action: MenuAction) {
        use MenuAction as A;
        self.overlay = Overlay::None;
        match action {
            A::OpenPinned(p) => {
                self.show_task(p, true);
                self.focus = Pane::Editor;
            }
            A::MoveTask(p) => self.open_picker_for(p),
            A::TrashTask(p) => self.confirm_trash(vec![p]),
            A::RestoreTask(p) => {
                if let Some(t) = self.store.trash.iter().position(|n| n.path == p) {
                    match self.store.restore(t) {
                        Ok(()) => {
                            if let Some(i) = self.tabs.iter().position(|t| t.path == p) {
                                self.tabs[i].dirty = false;
                                self.close_tab(i);
                            }
                            self.refresh();
                            self.set_status(StatusKind::Info, "restored".into());
                        }
                        Err(e) => self.fail("restore", e),
                    }
                }
            }
            A::PurgeTask(p) => self.overlay = Overlay::Confirm(ConfirmAction::Purge(p)),
            A::CopyPath(p) => self.copy_to_clipboard(&p.display().to_string()),
            A::NewTaskIn(d) => self.new_task_in(d, None),
            A::NewTaskTag(t) => self.new_task_in(None, Some(t)),
            A::IngestFile => self.open_ingest_prompt(),
            A::NewFolder(d) => self.prompt_new_folder(d),
            A::RenameFolder(d) => self.prompt_rename_folder(d),
            A::DeleteFolder(d) => self.confirm_delete_folder(d),
            A::RemoveRoot(i) => {
                if self.cfg.roots_fixed {
                    self.set_status(StatusKind::Info, "folders are fixed by --dir".into());
                } else if self.cfg.roots.len() <= 1 {
                    self.set_status(StatusKind::Info, "keep at least one folder".into());
                } else {
                    self.overlay = Overlay::Confirm(ConfirmAction::RemoveRoot(i));
                }
            }
            A::ToggleFold(i) => self.toggle_collapse(i),
            A::CloseTab(i) => self.close_tab(i),
            A::CloseOthers(i) => {
                let mut j = 0;
                while j < self.tabs.len() {
                    if j == i {
                        j += 1;
                    } else {
                        self.close_tab(j);
                        if j < i {
                            // `i` shifted left after removing an earlier tab.
                            return self.run_menu(A::CloseOthers(i - 1));
                        }
                    }
                }
            }
            A::CloseAll => {
                while !self.tabs.is_empty() {
                    self.close_tab(0);
                }
                if self.sidebar {
                    self.focus = Pane::List;
                }
            }
            A::TogglePin(i) => {
                // Only one preview tab may exist: unpinning pins any other preview tab.
                let make_preview = self.tabs.get(i).is_some_and(|t| t.pinned);
                if make_preview {
                    for t in &mut self.tabs {
                        t.pinned = true;
                    }
                }
                if let Some(t) = self.tabs.get_mut(i) {
                    t.pinned = !make_preview;
                }
                self.persist_session();
            }
            A::Cut | A::Copy | A::Paste => {
                self.focus = Pane::Editor;
                let keys = self.keys;
                let Some(tab) = self.tabs.get_mut(self.active) else {
                    return;
                };
                let has_sel = tab.editor.selection.is_some();
                let msg = match action {
                    A::Copy if has_sel => {
                        tab.editor.execute(CopySelection);
                        "copied to clipboard"
                    }
                    A::Copy => {
                        tab.editor.execute(CopyLine);
                        "line copied to clipboard"
                    }
                    // `DeleteSelection` copies the removed text itself.
                    A::Cut if has_sel => {
                        tab.editor.execute(DeleteSelection);
                        "cut to clipboard"
                    }
                    A::Cut => {
                        tab.editor.execute(CopyLine);
                        tab.editor.execute(DeleteLine(1));
                        "line cut to clipboard"
                    }
                    _ => {
                        tab.editor.execute(Paste);
                        ""
                    }
                };
                if keys == EditorKeys::Emacs {
                    tab.editor.mode = EditorMode::Insert;
                }
                self.after_edit();
                if !msg.is_empty() {
                    self.set_status(StatusKind::Info, msg.into());
                }
            }
            A::TogglePreview => {
                self.focus = Pane::Editor;
                self.toggle_preview();
            }
            A::InsertTag => {
                self.focus = Pane::Editor;
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.editor.mode = EditorMode::Insert;
                    tab.editor.execute(InsertChar('#'));
                }
                self.after_edit();
                self.recompute_popup();
            }
            A::SortBy(m) => {
                self.sort = m;
                self.refresh();
                self.persist_session();
            }
            A::Settings => self.open_settings(),
        }
    }

    pub(super) fn menu_key(&mut self, k: KeyEvent, mut menu: Menu) {
        let n = menu.items.len();
        match k.code {
            KeyCode::Esc => self.overlay = Overlay::None,
            KeyCode::Enter => self.run_menu(menu.items[menu.sel].action.clone()),
            KeyCode::Char('j') | KeyCode::Down => {
                menu.sel = (menu.sel + 1) % n;
                self.overlay = Overlay::Menu(menu);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                menu.sel = (menu.sel + n - 1) % n;
                self.overlay = Overlay::Menu(menu);
            }
            KeyCode::Char(c) => {
                if let Some(it) = menu.items.iter().find(|i| i.key == Some(c)) {
                    self.run_menu(it.action.clone());
                }
            }
            _ => {}
        }
    }
}
