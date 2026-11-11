//! Persist single-task and batch forms to the store.

use super::super::*;
use super::helpers::*;
use super::*;

impl App {
    pub(in crate::app::form) fn save_form(&mut self) {
        let Some(form) = self.form.clone() else {
            return;
        };
        if form.batch {
            self.save_batch(form);
        } else {
            self.save_single(form);
        }
    }

    pub(in crate::app::form) fn save_single(&mut self, form: TaskForm) {
        let today = chrono::Local::now().date_naive();
        let (name, quick) = if form.existing.is_none() {
            let q = task::parse_quick_add(form.name.trim(), today);
            (q.title.clone(), Some(q))
        } else {
            (form.name.trim().to_string(), None)
        };
        if name.is_empty() {
            self.form_error("name is required");
            return;
        }
        let mut due = match parse_optional_date(&form.date) {
            Ok(d) => d,
            Err(e) => {
                self.form_error(e);
                return;
            }
        };
        let mut time = match parse_optional_time(&form.time) {
            Ok(t) => t,
            Err(e) => {
                self.form_error(e);
                return;
            }
        };
        let mut priority = form.priority;
        let mut recur = form.recur;
        if let Some(q) = &quick {
            if due.is_none() {
                due = q.due;
            }
            if time.is_none() {
                time = q.time;
            }
            if priority.is_none() {
                priority = q.priority;
            }
            if recur.is_none() {
                recur = q.recur;
            }
        }
        if time.is_some() && due.is_none() {
            self.form_error("a time requires a due date");
            return;
        }
        let dest = form.folder.clone();
        let mut meta = task::Meta {
            due,
            time,
            priority,
            done: false,
            recur,
            id: form.id.clone(),
            completed_at: None,
            created_at: form.created_at,
        };
        meta.ensure_due_for_recur(today);
        let mut status_msg = "saved".to_string();
        if form.done {
            if meta.apply_complete() {
                if let Some(d) = meta.due {
                    status_msg = format!("rescheduled to {}", d.format("%Y-%m-%d"));
                }
            } else if form.completed_at.is_some() {
                meta.completed_at = form.completed_at;
            }
        }
        if meta.id.is_empty() {
            meta.id = task::new_id();
        }
        if meta.created_at.is_none() {
            meta.created_at = Some(chrono::Utc::now().timestamp());
        }
        let body = task::body_from(&name, &form.description);
        let text = task::compose(&meta, &body);
        let result = if let Some(path) = &form.existing {
            let Some(idx) = self.store.tasks.iter().position(|t| &t.path == path) else {
                self.form_error("task is no longer in the list");
                return;
            };
            self.store.save(idx, &text).map(|o| (o, idx))
        } else {
            self.store
                .create(&form.dir, &text)
                .map(|idx| (SaveOutcome::Saved, idx))
        };
        match result {
            Ok((SaveOutcome::Saved, idx)) => {
                if self.store.tasks[idx].path.parent() != Some(dest.as_path())
                    && let Err(e) = self.store.move_task(idx, &dest)
                {
                    self.form_error(format!("{e}"));
                    return;
                }
                let path = self.store.tasks[idx].path.clone();
                self.form = None;
                self.form_zones.clear();
                self.show_task(path, true);
                self.focus = Pane::List;
                self.set_status(StatusKind::Info, status_msg);
            }
            Ok((SaveOutcome::Conflict(p), _)) => {
                self.form = None;
                self.refresh();
                self.set_status(
                    StatusKind::Conflict,
                    format!("saved a copy · {}", p.display()),
                );
            }
            Err(e) => self.form_error(format!("{e}")),
        }
    }

    pub(in crate::app::form) fn save_batch(&mut self, form: TaskForm) {
        let today = chrono::Local::now().date_naive();
        let mut built = Vec::new();
        for (i, row) in form.rows.iter().enumerate() {
            if row.name.trim().is_empty()
                && row.date.trim().is_empty()
                && row.time.trim().is_empty()
                && row.description.trim().is_empty()
                && row.priority.is_none()
                && row.recur.is_none()
                && !row.done
            {
                continue;
            }
            if row.name.trim().is_empty() {
                self.form_error(format!("row {} needs a name", i + 1));
                return;
            }
            let quick = task::parse_quick_add(row.name.trim(), today);
            if quick.title.is_empty() {
                self.form_error(format!("row {} needs a name", i + 1));
                return;
            }
            let mut due = match parse_optional_date(&row.date) {
                Ok(d) => d,
                Err(e) => {
                    self.form_error(format!("row {}: {e}", i + 1));
                    return;
                }
            };
            let mut time = match parse_optional_time(&row.time) {
                Ok(t) => t,
                Err(e) => {
                    self.form_error(format!("row {}: {e}", i + 1));
                    return;
                }
            };
            let priority = row.priority.or(quick.priority);
            let recur = row.recur.or(quick.recur);
            if due.is_none() {
                due = quick.due;
            }
            if time.is_none() {
                time = quick.time;
            }
            if time.is_some() && due.is_none() {
                self.form_error(format!("row {}: a time requires a due date", i + 1));
                return;
            }
            built.push((
                quick.title,
                due,
                time,
                row.description.clone(),
                priority,
                recur,
                row.done,
            ));
        }
        if built.is_empty() {
            self.form_error("nothing to create");
            return;
        }
        let n = built.len();
        let dest = form.folder.clone();
        let mut created = Vec::new();
        for (name, due, time, description, priority, recur, done) in built {
            let mut meta = task::Meta {
                due,
                time,
                priority,
                done: false,
                recur,
                id: task::new_id(),
                created_at: Some(chrono::Utc::now().timestamp()),
                completed_at: None,
            };
            meta.ensure_due_for_recur(today);
            if done {
                let _ = meta.apply_complete();
            }
            let text = task::compose(&meta, &task::body_from(&name, &description));
            match self.store.create(&form.dir, &text) {
                Ok(idx) => {
                    if self.store.tasks[idx].path.parent() != Some(dest.as_path())
                        && let Err(e) = self.store.move_task(idx, &dest)
                    {
                        self.rollback_created(&created);
                        self.form_error(format!("{e}"));
                        return;
                    }
                    created.push(self.store.tasks[idx].path.clone());
                }
                Err(e) => {
                    self.rollback_created(&created);
                    self.form_error(format!("create failed ({e}); batch was not kept"));
                    return;
                }
            }
        }
        self.form = None;
        self.form_zones.clear();
        self.refresh();
        self.focus = Pane::List;
        self.set_status(StatusKind::Info, format!("created {n} tasks"));
    }

    pub(in crate::app::form) fn rollback_created(&mut self, paths: &[PathBuf]) {
        for path in paths.iter().rev() {
            let Some(idx) = self.store.tasks.iter().position(|t| &t.path == path) else {
                continue;
            };
            if self.store.trash(idx).is_ok() {
                let _ = self.store.purge(0);
            }
        }
    }

    pub(in crate::app::form) fn form_error(&mut self, msg: impl Into<String>) {
        if let Some(form) = &mut self.form {
            form.error = Some(msg.into());
        }
    }
}
