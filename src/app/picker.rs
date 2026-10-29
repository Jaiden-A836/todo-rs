//! Move-task folder picker overlay.

use super::*;

impl App {
    pub(super) fn open_picker(&mut self) {
        if self.filter == Filter::Trash {
            return;
        }
        let targets = self.action_paths();
        let Some(path) = targets.first().cloned() else {
            return;
        };
        self.move_targets = targets;
        self.open_picker_for(path);
    }

    pub(super) fn open_picker_for(&mut self, path: PathBuf) {
        self.picker_query = single_line("");
        self.picker_sel = 0;
        self.overlay = Overlay::Picker(path);
        self.refilter_picker();
    }

    pub(super) fn refilter_picker(&mut self) {
        let Overlay::Picker(task) = &self.overlay else {
            return;
        };
        let parent = task.parent().map(Path::to_path_buf);
        let dirs: Vec<PathBuf> = self
            .store
            .roots
            .iter()
            .map(|r| r.dir.clone())
            .chain(self.store.folders.iter().cloned())
            .filter(|d| Some(d) != parent.as_ref())
            .collect();
        let query = self.picker_query.lines.to_string();
        let query = query.trim();
        if query.is_empty() {
            self.picker_rows = dirs;
        } else {
            let pattern = Pattern::parse(query, CaseMatching::Ignore, Normalization::Smart);
            let mut buf = Vec::new();
            let mut scored: Vec<(u32, PathBuf)> = dirs
                .into_iter()
                .filter_map(|d| {
                    let label = self.store.folder_label(&d);
                    pattern
                        .score(Utf32Str::new(&label, &mut buf), &mut self.matcher)
                        .map(|s| (s, d))
                })
                .collect();
            scored.sort_by_key(|(s, _)| std::cmp::Reverse(*s));
            self.picker_rows = scored.into_iter().map(|(_, d)| d).collect();
        }
        self.picker_sel = self
            .picker_sel
            .min(self.picker_rows.len().saturating_sub(1));
    }

    pub(super) fn submit_picker(&mut self, task: PathBuf) {
        let Some(dir) = self.picker_rows.get(self.picker_sel).cloned() else {
            return;
        };
        self.overlay = Overlay::None;
        let targets = if self.move_targets.is_empty() {
            vec![task]
        } else {
            std::mem::take(&mut self.move_targets)
        };
        self.move_paths(targets, &dir);
    }

    pub(super) fn move_paths(&mut self, paths: Vec<PathBuf>, dir: &Path) {
        let label = self.store.folder_label(dir);
        let mut n = 0;
        for mut task in paths {
            if let Some(i) = self.tabs.iter().position(|t| t.path == task) {
                self.save_tab(i);
                task = self.tabs[i].path.clone();
            }
            let Some(idx) = self.store.tasks.iter().position(|t| t.path == task) else {
                continue;
            };
            match self.store.move_task(idx, dir) {
                Ok(()) => {
                    let new = self.store.tasks[idx].path.clone();
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.path == task) {
                        t.path = new;
                    }
                    n += 1;
                }
                Err(e) => self.fail("move", e),
            }
        }
        self.selected.clear();
        self.refresh();
        self.persist_session();
        if n > 0 {
            self.set_status(StatusKind::Info, format!("moved {n} to {label}"));
        }
    }
}
