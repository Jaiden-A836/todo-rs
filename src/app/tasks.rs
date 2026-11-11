//! Task actions: create, trash/undo, restore, purge.

use super::*;

impl App {
    pub(super) fn new_task(&mut self) {
        self.open_new_form();
    }

    /// Open the structured editor in `dir` (default: current folder or first root),
    /// optionally pre-filled with `#tag` in the description.
    pub(super) fn new_task_in(&mut self, dir: Option<PathBuf>, tag: Option<String>) {
        self.open_new_form();
        let Some(form) = &mut self.form else {
            return;
        };
        if let Some(dir) = dir {
            form.dir = dir.clone();
            form.folder = dir.clone();
            if !form.folder_choices.iter().any(|d| d == &dir) {
                form.folder_choices.insert(0, dir);
            }
        }
        if let Some(tag) = tag {
            form.description = format!("#{tag}\n");
        }
    }

    pub(super) fn trash_selected(&mut self) {
        let Some(&idx) = self.visible.get(self.list_sel) else {
            return;
        };
        if self.filter == Filter::Trash {
            let path = self.store.trash[idx].path.clone();
            self.overlay = Overlay::Confirm(ConfirmAction::Purge(path));
            return;
        }
        self.confirm_trash(self.action_paths());
    }

    /// Ask before moving tasks to trash. Esc leaves them in place; `u` can undo after yes.
    pub(super) fn confirm_trash(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.overlay = Overlay::Confirm(ConfirmAction::TrashMany(paths));
    }

    pub(super) fn trash_path(&mut self, mut path: PathBuf) {
        if let Some(i) = self.tabs.iter().position(|t| t.path == path) {
            self.save_tab(i);
            if self.tabs[i].dirty {
                return; // the save failed (status already set); keep the text where it is
            }
            // Saving may have renamed the file after a title change.
            path = self.tabs[i].path.clone();
        }
        let Some(idx) = self.store.tasks.iter().position(|n| n.path == path) else {
            return;
        };
        match self.store.trash(idx) {
            Ok(()) => {
                let trash_path = self.store.trash[0].path.clone();
                if let Some(i) = self.tabs.iter().position(|t| t.path == path) {
                    self.tabs[i].dirty = false;
                    self.close_tab(i);
                }
                self.last_trash = Some((vec![trash_path], Instant::now()));
                self.refresh();
                self.set_status_ttl(
                    StatusKind::Info,
                    "moved to trash · u undo".into(),
                    UNDO_TRASH_WINDOW,
                );
            }
            Err(e) => self.fail("trash", e),
        }
    }

    pub(super) fn undo_trash(&mut self) {
        let Some((paths, at)) = self.last_trash.take() else {
            return;
        };
        if at.elapsed() > UNDO_TRASH_WINDOW {
            return;
        }
        let mut n = 0;
        for trash_path in paths {
            let Some(tidx) = self.store.trash.iter().position(|t| t.path == trash_path) else {
                continue;
            };
            if self.store.restore(tidx).is_ok() {
                n += 1;
            }
        }
        self.refresh();
        if n > 0 {
            self.set_status(StatusKind::Info, format!("restored {n}"));
        }
    }

    pub(super) fn restore_selected(&mut self) {
        if self.filter != Filter::Trash {
            return;
        }
        let Some(&idx) = self.visible.get(self.list_sel) else {
            return;
        };
        let path = self.store.trash[idx].path.clone();
        match self.store.restore(idx) {
            Ok(()) => {
                if let Some(i) = self.tabs.iter().position(|t| t.path == path) {
                    self.tabs[i].dirty = false;
                    self.close_tab(i);
                }
                self.refresh();
                self.set_status(StatusKind::Info, "restored".into());
            }
            Err(e) => self.fail("restore", e),
        }
    }

    pub(super) fn toggle_done_selected(&mut self) {
        if self.filter == Filter::Trash {
            return;
        }
        let paths = self.action_paths();
        if paths.len() > 1 {
            let any_open = paths
                .iter()
                .any(|p| self.store.tasks.iter().any(|t| &t.path == p && !t.done));
            let mut n = 0;
            for path in paths {
                let Some(task) = self.store.tasks.iter().find(|t| t.path == path) else {
                    continue;
                };
                if any_open && task.done {
                    continue;
                }
                if !any_open && !task.done {
                    continue;
                }
                self.toggle_done_path(path);
                n += 1;
            }
            self.selected.clear();
            let msg = if any_open {
                format!("completed {n}")
            } else {
                format!("reopened {n}")
            };
            self.set_status(StatusKind::Info, msg);
            return;
        }
        let Some(&idx) = self.visible.get(self.list_sel) else {
            return;
        };
        let path = self.store.tasks[idx].path.clone();
        self.toggle_done_path(path);
    }

    /// Selected paths, or the cursor row when nothing is selected.
    pub(super) fn action_paths(&self) -> Vec<PathBuf> {
        if self.filter == Filter::Trash {
            return Vec::new();
        }
        if !self.selected.is_empty() {
            return self
                .visible
                .iter()
                .filter_map(|&i| {
                    let path = &self.store.tasks[i].path;
                    self.selected.contains(path).then(|| path.clone())
                })
                .collect();
        }
        self.visible
            .get(self.list_sel)
            .map(|&i| vec![self.store.tasks[i].path.clone()])
            .unwrap_or_default()
    }

    pub(super) fn toggle_select_current(&mut self) {
        let Some(&idx) = self.visible.get(self.list_sel) else {
            return;
        };
        let path = self.store.tasks[idx].path.clone();
        if !self.selected.remove(&path) {
            self.selected.insert(path);
        }
        self.sel_anchor = Some(self.list_sel);
    }

    pub(super) fn select_all_visible(&mut self) {
        if self.filter == Filter::Trash {
            return;
        }
        self.selected.clear();
        for &i in &self.visible {
            self.selected.insert(self.store.tasks[i].path.clone());
        }
        self.sel_anchor = Some(self.list_sel);
        let n = self.selected.len();
        self.set_status(StatusKind::Info, format!("{n} selected"));
    }

    pub(super) fn select_range(&mut self, from: usize, to: usize) {
        if self.filter == Filter::Trash {
            return;
        }
        let (a, b) = if from <= to { (from, to) } else { (to, from) };
        self.selected.clear();
        for i in a..=b {
            if let Some(&idx) = self.visible.get(i) {
                self.selected.insert(self.store.tasks[idx].path.clone());
            }
        }
    }

    pub(super) fn extend_select(&mut self, delta: isize) {
        if self.sel_anchor.is_none() {
            self.sel_anchor = Some(self.list_sel);
        }
        self.move_list(delta);
        let anchor = self.sel_anchor.unwrap_or(self.list_sel);
        self.select_range(anchor, self.list_sel);
    }

    pub(super) fn trash_many(&mut self, paths: Vec<PathBuf>) {
        let mut trashed = Vec::new();
        for path in paths {
            let before = self.store.trash.len();
            self.trash_path(path);
            if self.store.trash.len() > before {
                trashed.push(self.store.trash[0].path.clone());
            }
        }
        let n = trashed.len();
        self.last_trash = Some((trashed, Instant::now()));
        self.selected.clear();
        self.refresh();
        self.set_status_ttl(
            StatusKind::Info,
            format!("moved {n} to trash · u undo"),
            UNDO_TRASH_WINDOW,
        );
    }

    /// Mark complete, or reopen if already done. A task with a recurrence that is marked
    /// complete instead advances its due date and stays open, so it reappears next cycle.
    pub(super) fn toggle_done_path(&mut self, mut path: PathBuf) {
        if let Some(i) = self.tabs.iter().position(|t| t.path == path) {
            self.save_tab(i);
            if self.tabs[i].dirty {
                return; // the save failed (status already set)
            }
            path = self.tabs[i].path.clone();
        }
        let Some(idx) = self.store.tasks.iter().position(|n| n.path == path) else {
            return;
        };
        let was_done = self.store.tasks[idx].done;
        let mut advanced_to = None;
        let result = self.store.set_meta(idx, |m| {
            if was_done {
                m.apply_reopen();
            } else if m.apply_complete() {
                advanced_to = m.due;
            }
        });
        match result {
            Ok(_) => {
                if let Some(i) = self.tabs.iter().position(|t| t.path == path) {
                    let text = self.store.tasks[idx].body().to_string();
                    self.reload_tab(i, &text);
                }
                self.refresh();
                let msg = if was_done {
                    "reopened".into()
                } else if let Some(d) = advanced_to {
                    format!("rescheduled to {}", d.format("%Y-%m-%d"))
                } else {
                    "completed".into()
                };
                self.set_status(StatusKind::Info, msg);
            }
            Err(e) => self.fail("update", e),
        }
    }

    /// Advance overdue open recurring tasks so they land on/after today.
    pub(super) fn catch_up_recurring(&mut self) {
        if !self.cfg.auto_catch_up_recurring {
            return;
        }
        let today = chrono::Local::now().date_naive();
        let mut total = 0u32;
        let mut touched = 0usize;
        for idx in 0..self.store.tasks.len() {
            let skip = {
                let t = &self.store.tasks[idx];
                t.done || t.recur.is_none() || t.due.is_none_or(|d| d >= today)
            };
            if skip {
                continue;
            }
            let mut n = 0u32;
            match self.store.set_meta(idx, |m| {
                n = m.catch_up_recurring(today);
            }) {
                Ok(_) if n > 0 => {
                    total += n;
                    touched += 1;
                }
                Ok(_) => {}
                Err(e) => {
                    self.fail("catch-up", e);
                    return;
                }
            }
        }
        if touched > 0 {
            self.refresh();
            self.set_status(
                StatusKind::Info,
                format!("caught up {touched} recurring · {total} cycles"),
            );
        }
    }

    pub(super) fn purge(&mut self, path: PathBuf) {
        // Resolve by path at confirm time: the trash may have shifted meanwhile.
        let Some(tidx) = self.store.trash.iter().position(|n| n.path == path) else {
            return;
        };
        match self.store.purge(tidx) {
            Ok(()) => {
                if let Some(i) = self.tabs.iter().position(|t| t.path == path) {
                    self.tabs[i].dirty = false;
                    self.close_tab(i);
                }
                self.refresh();
                self.set_status(StatusKind::Info, "deleted permanently".into());
            }
            Err(e) => self.fail("delete", e),
        }
    }
}
