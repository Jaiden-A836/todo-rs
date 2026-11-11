//! Keyboard, paste, and click handling for the task form.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::super::*;
use super::helpers::*;
use super::*;

impl App {
    /// `true` when the key was consumed by the form.
    pub(in crate::app) fn form_key(&mut self, k: KeyEvent) -> bool {
        if self.form.is_none() {
            return false;
        }
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match k.code {
            KeyCode::Esc => {
                self.close_form();
                true
            }
            KeyCode::Tab => {
                self.form_move(1);
                true
            }
            KeyCode::BackTab => {
                self.form_move(-1);
                true
            }
            KeyCode::Enter if ctrl => {
                self.save_form();
                true
            }
            KeyCode::Char('s') if ctrl => {
                self.save_form();
                true
            }
            KeyCode::Enter => {
                self.form_enter();
                true
            }
            KeyCode::Backspace => {
                self.form_backspace();
                true
            }
            KeyCode::Delete => {
                self.form_delete();
                true
            }
            KeyCode::Home => {
                if let Some(form) = self.form.as_mut()
                    && !form.field.is_choice()
                {
                    form.cursor = 0;
                }
                true
            }
            KeyCode::End => {
                if let Some(form) = self.form.as_mut()
                    && !form.field.is_choice()
                {
                    form.cursor = current_text(form).len();
                }
                true
            }
            KeyCode::Char('d') if ctrl => {
                self.form_delete_batch_row();
                true
            }
            KeyCode::Left => {
                self.form_nudge(self.form_step(-1));
                true
            }
            KeyCode::Right => {
                self.form_nudge(self.form_step(1));
                true
            }
            KeyCode::Up if self.form.as_ref().is_some_and(|f| f.batch) => {
                self.form_shift_row(-1);
                true
            }
            KeyCode::Down if self.form.as_ref().is_some_and(|f| f.batch) => {
                self.form_shift_row(1);
                true
            }
            KeyCode::Up => {
                self.form_nudge(self.form_step_vertical(1));
                true
            }
            KeyCode::Down => {
                self.form_nudge(self.form_step_vertical(-1));
                true
            }
            KeyCode::Char(c)
                if !k.modifiers.contains(KeyModifiers::CONTROL)
                    && !k.modifiers.contains(KeyModifiers::ALT) =>
            {
                self.form_insert(c);
                true
            }
            _ => false,
        }
    }

    pub(in crate::app) fn form_paste(&mut self, text: String) {
        let Some(form) = &mut self.form else {
            return;
        };
        form.error = None;
        let multiline = text.contains('\n') || text.contains('\r');
        if !form.batch && (multiline || form.field == FormField::Name && multiline) {
            let mut names = Vec::new();
            if !form.name.trim().is_empty() && form.field == FormField::Name {
                names.push(form.name.trim().to_string());
            }
            names.extend(task::batch_names(&text));
            if names.is_empty() {
                return;
            }
            form.batch = true;
            form.rows = names.into_iter().map(BatchRow::from_name).collect();
            form.row = form.rows.len() - 1;
            form.field = FormField::Name;
            form.cursor = form.rows[form.row].name.len();
            return;
        }
        if form.batch && multiline && form.field == FormField::Name {
            let extra = task::batch_names(&text);
            if extra.is_empty() {
                return;
            }
            let at = form.row;
            let current_empty = form.rows.get(at).is_some_and(|r| r.name.trim().is_empty());
            if current_empty {
                form.rows.remove(at);
                for (i, name) in extra.into_iter().enumerate() {
                    form.rows.insert(at + i, BatchRow::from_name(name));
                }
                form.row = at + form.rows.len().saturating_sub(at) - 1;
            } else {
                for (i, name) in extra.into_iter().enumerate() {
                    form.rows.insert(at + 1 + i, BatchRow::from_name(name));
                }
                form.row = at + 1;
            }
            if let Some(row) = form.rows.get(form.row) {
                form.cursor = row.name.len();
            }
            return;
        }
        if form.field.is_choice() {
            return;
        }
        for c in text.chars() {
            if c == '\r' {
                continue;
            }
            if c == '\n' {
                if form.field == FormField::Description {
                    with_field(form, |text, cursor| insert_at(text, cursor, '\n'));
                }
                continue;
            }
            if c.is_control() || !typed_char_ok(form.field, c) {
                continue;
            }
            with_field(form, |text, cursor| insert_at(text, cursor, c));
        }
    }

    pub(in crate::app::form) fn form_enter(&mut self) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        form.error = None;
        if form.batch {
            if form.field == FormField::Description {
                with_field(form, |text, cursor| insert_at(text, cursor, '\n'));
                return;
            }
            if form.field == FormField::Name {
                let at = form.row + 1;
                form.rows.insert(at, BatchRow::empty());
                form.row = at;
                form.cursor = 0;
                return;
            }
            if form.field.is_choice() || form.field.is_typed_value() {
                self.form_nudge(1);
            }
            return;
        }
        if form.field == FormField::Description {
            with_field(form, |text, cursor| insert_at(text, cursor, '\n'));
            return;
        }
        if form.field.is_choice() || form.field.is_typed_value() {
            self.form_nudge(1);
            return;
        }
        // Name: Enter saves. A name alone is enough.
        self.save_form();
    }

    pub(in crate::app::form) fn form_insert(&mut self, c: char) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        if c.is_control() {
            return;
        }
        form.error = None;
        if form.field == FormField::Date && matches!(c, 't' | 'T') {
            let today = chrono::Local::now().date_naive();
            with_field(form, |text, cursor| {
                *text = today.format("%Y-%m-%d").to_string();
                *cursor = text.len();
            });
            return;
        }
        if form.field.is_choice() {
            if c == ' ' {
                self.form_nudge(1);
                return;
            }
            if apply_choice_char(form, c) {
                return;
            }
            return;
        }
        if !typed_char_ok(form.field, c) {
            return;
        }
        with_field(form, |text, cursor| insert_at(text, cursor, c));
    }

    pub(in crate::app::form) fn form_delete_batch_row(&mut self) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        if !form.batch || form.rows.len() <= 1 {
            return;
        }
        form.error = None;
        let at = form.row.min(form.rows.len() - 1);
        form.rows.remove(at);
        form.row = at.min(form.rows.len() - 1);
        form.cursor = current_text(form).len();
    }

    pub(in crate::app::form) fn form_backspace(&mut self) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        form.error = None;
        if form.batch
            && form.field == FormField::Name
            && form.rows.len() > 1
            && form.rows.get(form.row).is_some_and(|r| r.name.is_empty())
            && form.cursor == 0
        {
            let at = form.row;
            form.rows.remove(at);
            form.row = at.saturating_sub(1).min(form.rows.len() - 1);
            form.cursor = current_text(form).len();
            return;
        }
        match form.field {
            FormField::Priority if form.batch => {
                if let Some(row) = form.rows.get_mut(form.row) {
                    row.priority = None;
                }
            }
            FormField::Priority => form.priority = None,
            FormField::Recur if form.batch => {
                if let Some(row) = form.rows.get_mut(form.row) {
                    row.recur = None;
                }
            }
            FormField::Recur => form.recur = None,
            FormField::Status if form.batch => {
                if let Some(row) = form.rows.get_mut(form.row) {
                    row.done = false;
                }
            }
            FormField::Status => form.done = false,
            FormField::Folder => {}
            FormField::Date | FormField::Time | FormField::Name | FormField::Description => {
                with_field(form, |text, cursor| {
                    if *cursor == 0 {
                        return;
                    }
                    let prev = prev_boundary(text, *cursor);
                    text.drain(prev..*cursor);
                    *cursor = prev;
                });
            }
        }
    }

    pub(in crate::app::form) fn form_delete(&mut self) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        form.error = None;
        if form.field.is_choice() {
            return;
        }
        with_field(form, |text, cursor| {
            if *cursor >= text.len() {
                return;
            }
            let next = next_boundary(text, *cursor);
            text.drain(*cursor..next);
        });
    }

    pub(in crate::app::form) fn form_nudge(&mut self, delta: isize) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        form.error = None;
        if form.batch {
            match form.field {
                FormField::Name | FormField::Description => {
                    let text = current_text(form);
                    if delta < 0 {
                        form.cursor = prev_boundary(text, form.cursor);
                    } else {
                        form.cursor = next_boundary(text, form.cursor);
                    }
                }
                FormField::Date => {
                    if let Some(row) = form.rows.get_mut(form.row) {
                        nudge_date(&mut row.date, &mut form.cursor, delta);
                    }
                }
                FormField::Time => {
                    if let Some(row) = form.rows.get_mut(form.row) {
                        nudge_time(&mut row.time, &mut form.cursor, delta);
                    }
                }
                FormField::Priority => {
                    if let Some(row) = form.rows.get_mut(form.row) {
                        row.priority = cycle_priority(row.priority, delta);
                    }
                }
                FormField::Recur => {
                    if let Some(row) = form.rows.get_mut(form.row) {
                        row.recur = cycle_recur(row.recur, delta);
                    }
                }
                FormField::Status => {
                    if let Some(row) = form.rows.get_mut(form.row) {
                        row.done = !row.done;
                    }
                }
                FormField::Folder => cycle_folder(form, delta),
            }
            return;
        }
        match form.field {
            FormField::Name | FormField::Description => {
                let text = current_text(form);
                if delta < 0 {
                    form.cursor = prev_boundary(text, form.cursor);
                } else {
                    form.cursor = next_boundary(text, form.cursor);
                }
            }
            FormField::Date => nudge_date(&mut form.date, &mut form.cursor, delta),
            FormField::Time => nudge_time(&mut form.time, &mut form.cursor, delta),
            FormField::Priority => {
                form.priority = cycle_priority(form.priority, delta);
            }
            FormField::Recur => {
                form.recur = cycle_recur(form.recur, delta);
            }
            FormField::Status => {
                form.done = !form.done;
            }
            FormField::Folder => cycle_folder(form, delta),
        }
    }

    pub(in crate::app::form) fn form_step(&self, sign: isize) -> isize {
        match self.form.as_ref().map(|f| f.field) {
            Some(FormField::Time) => sign * 15,
            _ => sign,
        }
    }

    pub(in crate::app::form) fn form_step_vertical(&self, sign: isize) -> isize {
        match self.form.as_ref().map(|f| f.field) {
            Some(FormField::Date) => sign * 30,
            Some(FormField::Time) => sign * 60,
            _ => sign,
        }
    }

    pub(in crate::app) fn with_folder_choices(&self, mut form: TaskForm) -> TaskForm {
        let mut dirs: Vec<PathBuf> = self.store.roots.iter().map(|r| r.dir.clone()).collect();
        dirs.extend(self.store.folders.iter().cloned());
        dirs.sort();
        dirs.dedup();
        if !dirs.iter().any(|d| d == &form.dir) {
            dirs.insert(0, form.dir.clone());
        }
        form.folder = form.dir.clone();
        form.folder_choices = dirs;
        form
    }

    pub(in crate::app::form) fn form_shift_row(&mut self, delta: isize) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        if form.rows.is_empty() {
            return;
        }
        let n = form.rows.len() as isize;
        form.row = (form.row as isize + delta).clamp(0, n - 1) as usize;
        let len = current_text(form).len();
        form.cursor = form.cursor.min(len);
    }

    pub(in crate::app::form) fn form_move(&mut self, delta: isize) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        if form.batch {
            const FIELDS: [FormField; 8] = [
                FormField::Name,
                FormField::Date,
                FormField::Time,
                FormField::Priority,
                FormField::Recur,
                FormField::Status,
                FormField::Folder,
                FormField::Description,
            ];
            let i = FIELDS.iter().position(|f| *f == form.field).unwrap_or(0) as isize;
            let mut i = i + delta;
            let mut row = form.row as isize;
            if i >= FIELDS.len() as isize {
                i = 0;
                row += 1;
            } else if i < 0 {
                i = FIELDS.len() as isize - 1;
                row -= 1;
            }
            if form.rows.is_empty() {
                return;
            }
            let n = form.rows.len() as isize;
            if row < 0 || row >= n {
                return;
            }
            form.row = row as usize;
            form.field = FIELDS[i as usize];
        } else {
            const FIELDS: [FormField; 8] = [
                FormField::Name,
                FormField::Date,
                FormField::Time,
                FormField::Priority,
                FormField::Recur,
                FormField::Status,
                FormField::Folder,
                FormField::Description,
            ];
            let i = FIELDS.iter().position(|f| *f == form.field).unwrap_or(0) as isize;
            let n = FIELDS.len() as isize;
            let i = (i + delta).rem_euclid(n) as usize;
            form.field = FIELDS[i];
        }
        form.cursor = current_text(form).len();
    }

    /// Click on the task card or form. Opens the form when the card is showing.
    pub(in crate::app) fn card_click(&mut self, target: FormTarget) {
        if self.form.is_none() {
            if self.filter == Filter::Trash {
                return;
            }
            let Some(path) = self.current_task().map(|t| t.path.clone()) else {
                return;
            };
            self.open_form_for_path(path);
        }
        self.form_click(target);
    }

    pub(in crate::app) fn form_click(&mut self, target: FormTarget) {
        match target {
            FormTarget::Save => self.save_form(),
            FormTarget::Cancel => self.close_form(),
            FormTarget::Field(field) => {
                if let Some(form) = &mut self.form {
                    form.field = field;
                    form.cursor = current_text(form).len();
                }
            }
            FormTarget::Batch(row, field) => {
                if let Some(form) = &mut self.form {
                    form.batch = true;
                    form.row = row.min(form.rows.len().saturating_sub(1));
                    form.field = field;
                    form.cursor = current_text(form).len();
                }
            }
            FormTarget::Nudge(field, delta) => {
                if let Some(form) = &mut self.form {
                    form.field = field;
                }
                let step = match field {
                    FormField::Time if delta.abs() == 1 => delta * 15,
                    _ => delta,
                };
                self.form_nudge(step);
            }
            FormTarget::Pick(field, i) => {
                if let Some(form) = &mut self.form {
                    form.field = field;
                    apply_pick(form, field, i);
                }
            }
            FormTarget::Clear(field) => {
                if let Some(form) = &mut self.form {
                    form.field = field;
                    apply_clear(form, field);
                    form.cursor = current_text(form).len();
                }
            }
        }
        self.focus = Pane::Editor;
    }
}
