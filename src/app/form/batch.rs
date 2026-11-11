//! Multi-select batch edit overlay.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::super::*;
use super::helpers::*;
use super::*;

impl App {
    pub(in crate::app) fn open_batch_edit(&mut self) {
        let targets = self.action_paths();
        if targets.is_empty() {
            return;
        }
        let n = targets.len();
        let mut dirs: Vec<PathBuf> = self.store.roots.iter().map(|r| r.dir.clone()).collect();
        dirs.extend(self.store.folders.iter().cloned());
        dirs.sort();
        dirs.dedup();
        self.overlay = Overlay::Batch(BatchEdit {
            date: String::new(),
            time: String::new(),
            date_cur: 0,
            time_cur: 0,
            field: 0,
            priority: None,
            recur: None,
            done: None,
            folder: None,
            folder_choices: dirs,
            targets,
            error: None,
        });
        self.set_status(StatusKind::Info, format!("edit {n} tasks"));
    }

    pub(in crate::app) fn batch_edit_key(&mut self, k: KeyEvent) {
        let Some(edit) = (match &self.overlay {
            Overlay::Batch(e) => Some(e.clone()),
            _ => None,
        }) else {
            return;
        };
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let alt = k.modifiers.contains(KeyModifiers::ALT);
        match k.code {
            KeyCode::Esc => self.overlay = Overlay::None,
            KeyCode::Tab => {
                let mut edit = edit;
                edit.field = (edit.field + 1) % 6;
                self.overlay = Overlay::Batch(edit);
            }
            KeyCode::BackTab => {
                let mut edit = edit;
                edit.field = (edit.field + 5) % 6;
                self.overlay = Overlay::Batch(edit);
            }
            KeyCode::Enter => self.apply_batch_edit(false, false),
            KeyCode::Char('d') if alt => self.apply_batch_edit(true, false),
            KeyCode::Char('t') if alt => self.apply_batch_edit(false, true),
            KeyCode::Char('s') if ctrl => self.apply_batch_edit(false, false),
            KeyCode::Backspace if edit.field <= 1 => self.batch_edit_edit(|s, c| {
                if *c == 0 {
                    return;
                }
                let prev = prev_boundary(s, *c);
                s.drain(prev..*c);
                *c = prev;
            }),
            KeyCode::Left => self.batch_nudge(-1),
            KeyCode::Right => self.batch_nudge(1),
            KeyCode::Up if edit.field <= 1 => {
                self.batch_nudge(if edit.field == 0 { 30 } else { 60 })
            }
            KeyCode::Down if edit.field <= 1 => {
                self.batch_nudge(if edit.field == 0 { -30 } else { -60 })
            }
            KeyCode::Char('t' | 'T') if !ctrl && !alt && edit.field == 0 => {
                let today = chrono::Local::now().date_naive();
                self.batch_edit_edit(|s, c| {
                    *s = today.format("%Y-%m-%d").to_string();
                    *c = s.len();
                });
            }
            KeyCode::Char(c) if !ctrl && !alt && !c.is_control() && edit.field <= 1 => {
                let field = if edit.field == 0 {
                    FormField::Date
                } else {
                    FormField::Time
                };
                if typed_char_ok(field, c) {
                    self.batch_edit_edit(|s, cur| insert_at(s, cur, c));
                }
            }
            KeyCode::Char(c) if !ctrl && !alt && !c.is_control() && edit.field >= 2 => {
                self.batch_choice_char(c);
            }
            _ => {}
        }
    }

    pub(in crate::app::form) fn batch_choice_char(&mut self, c: char) {
        let Overlay::Batch(mut edit) = self.overlay.clone() else {
            return;
        };
        edit.error = None;
        match edit.field {
            2 => {
                edit.priority = Some(match c.to_ascii_lowercase() {
                    'l' => Some(task::Priority::Low),
                    'm' => Some(task::Priority::Medium),
                    'h' => Some(task::Priority::High),
                    'n' | '0' | ' ' => None,
                    _ => return,
                });
            }
            3 => {
                edit.recur = Some(match c.to_ascii_lowercase() {
                    'd' => Some(task::Recur::Daily),
                    'w' => Some(task::Recur::Weekly),
                    'm' => Some(task::Recur::Monthly),
                    'n' | '0' | ' ' => None,
                    _ => return,
                });
            }
            4 => {
                edit.done = Some(match c.to_ascii_lowercase() {
                    'd' | 'x' | '1' => true,
                    'o' | '0' => false,
                    _ => return,
                });
            }
            5 => {}
            _ => return,
        }
        self.overlay = Overlay::Batch(edit);
    }

    pub(in crate::app::form) fn batch_nudge(&mut self, delta: isize) {
        let Overlay::Batch(mut edit) = self.overlay.clone() else {
            return;
        };
        edit.error = None;
        match edit.field {
            0 => nudge_date(&mut edit.date, &mut edit.date_cur, delta),
            1 => {
                let minutes = if delta.abs() == 1 { delta * 15 } else { delta };
                nudge_time(&mut edit.time, &mut edit.time_cur, minutes);
            }
            2 => {
                let cur = edit.priority.flatten();
                edit.priority = Some(cycle_priority(cur, delta));
            }
            3 => {
                let cur = edit.recur.flatten();
                edit.recur = Some(cycle_recur(cur, delta));
            }
            4 => {
                let cur = edit.done.unwrap_or(false);
                edit.done = Some(!cur);
            }
            5 => {
                let n = edit.folder_choices.len();
                if n == 0 {
                    return;
                }
                let idx = edit
                    .folder
                    .as_ref()
                    .and_then(|f| edit.folder_choices.iter().position(|c| c == f))
                    .unwrap_or(0);
                let next = (idx as isize + delta.signum()).rem_euclid(n as isize) as usize;
                edit.folder = Some(edit.folder_choices[next].clone());
            }
            _ => {}
        }
        self.overlay = Overlay::Batch(edit);
    }

    pub(in crate::app::form) fn batch_edit_edit(
        &mut self,
        f: impl FnOnce(&mut String, &mut usize),
    ) {
        let Overlay::Batch(mut edit) = self.overlay.clone() else {
            return;
        };
        if edit.field == 0 {
            f(&mut edit.date, &mut edit.date_cur);
        } else if edit.field == 1 {
            f(&mut edit.time, &mut edit.time_cur);
        }
        edit.error = None;
        self.overlay = Overlay::Batch(edit);
    }

    /// Blank fields stay unchanged. `clear_date` / `clear_time` wipe that field.
    pub(in crate::app::form) fn apply_batch_edit(&mut self, clear_date: bool, clear_time: bool) {
        let Overlay::Batch(edit) = self.overlay.clone() else {
            return;
        };
        let date = if clear_date {
            Some(None)
        } else if edit.date.trim().is_empty() {
            None
        } else {
            match parse_optional_date(&edit.date) {
                Ok(d) => Some(d),
                Err(e) => {
                    self.batch_edit_error(e);
                    return;
                }
            }
        };
        let time = if clear_time {
            Some(None)
        } else if edit.time.trim().is_empty() {
            None
        } else {
            match parse_optional_time(&edit.time) {
                Ok(t) => Some(t),
                Err(e) => {
                    self.batch_edit_error(e);
                    return;
                }
            }
        };
        let today = chrono::Local::now().date_naive();
        if date.is_none()
            && time.is_none()
            && edit.priority.is_none()
            && edit.recur.is_none()
            && edit.done.is_none()
            && edit.folder.is_none()
        {
            self.batch_edit_error("change a field, or alt+d / alt+t to clear date/time");
            return;
        }
        if time.flatten().is_some() && date == Some(None) {
            self.batch_edit_error("a time requires a due date");
            return;
        }
        let targets = edit.targets.clone();
        let n = targets.len();
        let moves: Vec<(PathBuf, PathBuf)> = targets
            .iter()
            .cloned()
            .zip(std::iter::repeat_with(|| edit.folder.clone()))
            .filter_map(|(path, folder)| folder.map(|f| (path, f)))
            .collect();
        for path in &targets {
            let Some(idx) = self.store.tasks.iter().position(|t| &t.path == path) else {
                continue;
            };
            if time.flatten().is_some() {
                let has_due = date.flatten().is_some_and(|_| true)
                    || (date.is_none() && self.store.tasks[idx].due.is_some());
                if !has_due {
                    self.batch_edit_error("a time requires a due date");
                    return;
                }
            }
            if let Err(e) = self.store.set_meta(idx, |m| {
                if let Some(d) = date {
                    m.due = d;
                }
                if let Some(t) = time {
                    m.time = t;
                }
                if let Some(p) = edit.priority {
                    m.priority = p;
                }
                if let Some(r) = edit.recur {
                    m.recur = r;
                    m.ensure_due_for_recur(today);
                }
                if let Some(done) = edit.done {
                    if done {
                        let _ = m.apply_complete();
                    } else {
                        m.apply_reopen();
                    }
                }
            }) {
                self.fail("update", e);
                return;
            }
        }
        for (path, dest) in moves {
            let Some(idx) = self.store.tasks.iter().position(|t| t.path == path) else {
                continue;
            };
            if self.store.tasks[idx].path.parent() != Some(dest.as_path())
                && let Err(e) = self.store.move_task(idx, &dest)
            {
                self.fail("move", e);
                return;
            }
        }
        self.overlay = Overlay::None;
        self.selected.clear();
        self.refresh();
        self.set_status(StatusKind::Info, format!("updated {n}"));
    }

    pub(in crate::app::form) fn batch_edit_error(&mut self, msg: impl Into<String>) {
        if let Overlay::Batch(edit) = &mut self.overlay {
            edit.error = Some(msg.into());
        }
    }
}
