//! Structured task form: one task or a batch of rows with the same fields.

use chrono::Timelike;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FormField {
    Name,
    Date,
    Time,
    Priority,
    Recur,
    Status,
    Folder,
    Description,
}

impl FormField {
    fn is_typed_value(self) -> bool {
        matches!(self, FormField::Date | FormField::Time)
    }

    fn is_choice(self) -> bool {
        matches!(
            self,
            FormField::Priority | FormField::Recur | FormField::Status | FormField::Folder
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BatchRow {
    pub name: String,
    pub date: String,
    pub time: String,
    pub description: String,
    pub priority: Option<task::Priority>,
    pub recur: Option<task::Recur>,
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TaskForm {
    /// `None` while the task has not been written yet.
    pub existing: Option<PathBuf>,
    pub dir: PathBuf,
    pub name: String,
    pub date: String,
    pub time: String,
    pub description: String,
    pub field: FormField,
    pub cursor: usize,
    pub error: Option<String>,
    pub batch: bool,
    pub rows: Vec<BatchRow>,
    pub row: usize,
    /// Preserved when editing; the form does not ask for these.
    pub priority: Option<task::Priority>,
    pub recur: Option<task::Recur>,
    pub done: bool,
    pub id: String,
    pub completed_at: Option<i64>,
    pub created_at: Option<i64>,
    pub folder: PathBuf,
    pub folder_choices: Vec<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FormTarget {
    Field(FormField),
    Batch(usize, FormField),
    /// Date/time/folder stepper; `delta` is days, minutes, or choice steps.
    Nudge(FormField, isize),
    /// Choice chip index (priority, recurrence, status).
    Pick(FormField, u8),
    Clear(FormField),
    Save,
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FormZone {
    pub rect: Rect,
    pub target: FormTarget,
}

impl TaskForm {
    fn blank(dir: PathBuf) -> Self {
        Self {
            existing: None,
            folder: dir.clone(),
            dir,
            name: String::new(),
            date: String::new(),
            time: String::new(),
            description: String::new(),
            field: FormField::Name,
            cursor: 0,
            error: None,
            batch: false,
            rows: vec![BatchRow::empty()],
            row: 0,
            priority: None,
            recur: None,
            done: false,
            id: String::new(),
            completed_at: None,
            created_at: None,
            folder_choices: Vec::new(),
        }
    }
}

impl BatchRow {
    fn empty() -> Self {
        Self {
            name: String::new(),
            date: String::new(),
            time: String::new(),
            description: String::new(),
            priority: None,
            recur: None,
            done: false,
        }
    }

    fn from_name(name: String) -> Self {
        Self {
            name,
            ..Self::empty()
        }
    }
}

impl App {
    fn task_dir(&self) -> Option<PathBuf> {
        let first = self.store.roots.first().map(|r| r.dir.clone())?;
        Some(match &self.filter {
            Filter::Folder(d) => d.clone(),
            _ => first,
        })
    }

    pub(super) fn open_new_form(&mut self) {
        let Some(dir) = self.task_dir() else {
            self.open_first_run();
            return;
        };
        self.form = Some(self.with_folder_choices(TaskForm::blank(dir)));
        self.form_zones.clear();
        self.focus = Pane::Editor;
        self.overlay = Overlay::None;
        self.search_active = false;
    }

    pub(super) fn open_batch_form(&mut self) {
        self.open_new_form();
        if let Some(form) = &mut self.form {
            form.batch = true;
        }
    }

    pub(super) fn open_ingest_prompt(&mut self) {
        self.overlay = Overlay::Prompt(PromptKind::IngestFile);
        self.prompt = single_line("");
        self.focus = Pane::List;
    }

    /// Load a checklist file (or OCR an image) into the batch create form.
    pub(super) fn ingest_file_path(&mut self, raw: &str) {
        let path = config::expand_tilde(raw.trim());
        if path.as_os_str().is_empty() {
            self.set_status(StatusKind::Failed, "path required".into());
            return;
        }
        let text = match crate::ingest::load_source(&path, crate::ingest::DEFAULT_OCR_LANG) {
            Ok(t) => t,
            Err(e) => {
                self.set_status(StatusKind::Failed, format!("{e}"));
                return;
            }
        };
        let lines = task::parse_ingest_text(&text);
        if lines.is_empty() {
            self.set_status(
                StatusKind::Failed,
                "no checklist or task lines found".into(),
            );
            return;
        }
        let today = chrono::Local::now().date_naive();
        self.open_batch_form();
        let Some(form) = &mut self.form else {
            return;
        };
        form.rows = lines
            .into_iter()
            .map(|line| {
                let q = task::parse_quick_add(&line.title, today);
                let mut row = BatchRow::from_name(q.title);
                if let Some(d) = q.due {
                    row.date = d.format("%Y-%m-%d").to_string();
                }
                if let Some(t) = q.time {
                    row.time = t.format("%H:%M").to_string();
                }
                row.priority = q.priority;
                row.recur = q.recur;
                row.done = line.done;
                if let Some(section) = line.section {
                    row.description = format!("#{}\n", task::slug_of(&section));
                }
                if row.recur.is_some() && row.date.is_empty() {
                    row.date = today.format("%Y-%m-%d").to_string();
                }
                row
            })
            .collect();
        form.row = 0;
        form.field = FormField::Name;
        form.cursor = form.rows.first().map(|r| r.name.len()).unwrap_or(0);
        let n = form.rows.len();
        self.set_status(
            StatusKind::Info,
            format!("ingest {n} from {} — review and click save", path.display()),
        );
    }

    pub(super) fn open_form_for_path(&mut self, path: PathBuf) {
        let Some((task, in_trash)) = self.task_by_path(&path) else {
            return;
        };
        if in_trash {
            return;
        }
        let dir = task
            .path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let mut form = TaskForm::blank(dir);
        form.existing = Some(path);
        form.name = task.title.clone();
        form.cursor = form.name.len();
        form.date = task
            .due
            .map(|d| d.format("%Y-%m-%d").to_string())
            .unwrap_or_default();
        form.time = task
            .time
            .map(|t| t.format("%H:%M").to_string())
            .unwrap_or_default();
        form.description = task.description();
        form.priority = task.priority;
        form.recur = task.recur;
        form.done = task.done;
        form.id = task.id.clone();
        form.completed_at = task.completed_at;
        form.created_at = task.created_at;
        self.form = Some(self.with_folder_choices(form));
        self.form_zones.clear();
        self.focus = Pane::Editor;
        self.search_active = false;
    }

    pub(super) fn close_form(&mut self) {
        self.form = None;
        self.form_zones.clear();
        self.focus = Pane::List;
    }

    /// `true` when the key was consumed by the form.
    pub(super) fn form_key(&mut self, k: KeyEvent) -> bool {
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

    pub(super) fn form_paste(&mut self, text: String) {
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

    fn form_enter(&mut self) {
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

    fn form_insert(&mut self, c: char) {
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

    fn form_delete_batch_row(&mut self) {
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

    fn form_backspace(&mut self) {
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

    fn form_delete(&mut self) {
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

    fn form_nudge(&mut self, delta: isize) {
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

    fn form_step(&self, sign: isize) -> isize {
        match self.form.as_ref().map(|f| f.field) {
            Some(FormField::Time) => sign * 15,
            _ => sign,
        }
    }

    fn form_step_vertical(&self, sign: isize) -> isize {
        match self.form.as_ref().map(|f| f.field) {
            Some(FormField::Date) => sign * 30,
            Some(FormField::Time) => sign * 60,
            _ => sign,
        }
    }

    fn with_folder_choices(&self, mut form: TaskForm) -> TaskForm {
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

    fn form_shift_row(&mut self, delta: isize) {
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

    fn form_move(&mut self, delta: isize) {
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
    pub(super) fn card_click(&mut self, target: FormTarget) {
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

    pub(super) fn form_click(&mut self, target: FormTarget) {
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

    fn save_form(&mut self) {
        let Some(form) = self.form.clone() else {
            return;
        };
        if form.batch {
            self.save_batch(form);
        } else {
            self.save_single(form);
        }
    }

    fn save_single(&mut self, form: TaskForm) {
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

    fn save_batch(&mut self, form: TaskForm) {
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

    fn rollback_created(&mut self, paths: &[PathBuf]) {
        for path in paths.iter().rev() {
            let Some(idx) = self.store.tasks.iter().position(|t| &t.path == path) else {
                continue;
            };
            if self.store.trash(idx).is_ok() {
                let _ = self.store.purge(0);
            }
        }
    }

    fn form_error(&mut self, msg: impl Into<String>) {
        if let Some(form) = &mut self.form {
            form.error = Some(msg.into());
        }
    }
}

fn with_field(form: &mut TaskForm, f: impl FnOnce(&mut String, &mut usize)) {
    let TaskForm {
        name,
        date,
        time,
        description,
        cursor,
        field,
        batch,
        rows,
        row,
        ..
    } = form;
    let text = if *batch {
        let Some(line) = rows.get_mut(*row) else {
            return;
        };
        match *field {
            FormField::Name => &mut line.name,
            FormField::Date => &mut line.date,
            FormField::Time => &mut line.time,
            FormField::Description => &mut line.description,
            FormField::Priority | FormField::Recur | FormField::Status | FormField::Folder => {
                return;
            }
        }
    } else {
        match *field {
            FormField::Name => name,
            FormField::Date => date,
            FormField::Time => time,
            FormField::Description => description,
            FormField::Priority | FormField::Recur | FormField::Status | FormField::Folder => {
                return;
            }
        }
    };
    f(text, cursor);
}

fn current_text(form: &TaskForm) -> &str {
    if form.batch {
        let Some(row) = form.rows.get(form.row) else {
            return "";
        };
        match form.field {
            FormField::Name => &row.name,
            FormField::Date => &row.date,
            FormField::Time => &row.time,
            FormField::Description => &row.description,
            FormField::Priority | FormField::Recur | FormField::Status | FormField::Folder => "",
        }
    } else {
        match form.field {
            FormField::Name => &form.name,
            FormField::Date => &form.date,
            FormField::Time => &form.time,
            FormField::Description => &form.description,
            FormField::Priority | FormField::Recur | FormField::Status | FormField::Folder => "",
        }
    }
}

fn insert_at(text: &mut String, cursor: &mut usize, c: char) {
    let i = snap(*cursor, text);
    text.insert(i, c);
    *cursor = i + c.len_utf8();
}

fn snap(cursor: usize, text: &str) -> usize {
    if cursor >= text.len() {
        return text.len();
    }
    if text.is_char_boundary(cursor) {
        cursor
    } else {
        text.char_indices()
            .map(|(i, _)| i)
            .take_while(|i| *i <= cursor)
            .last()
            .unwrap_or(0)
    }
}

fn prev_boundary(text: &str, cursor: usize) -> usize {
    let cursor = snap(cursor, text);
    text[..cursor]
        .char_indices()
        .last()
        .map(|(i, _)| i)
        .unwrap_or(0)
}

fn next_boundary(text: &str, cursor: usize) -> usize {
    let cursor = snap(cursor, text);
    if cursor >= text.len() {
        return text.len();
    }
    let ch = text[cursor..]
        .chars()
        .next()
        .map(|c| c.len_utf8())
        .unwrap_or(0);
    cursor + ch
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BatchEdit {
    pub date: String,
    pub time: String,
    pub date_cur: usize,
    pub time_cur: usize,
    /// 0=date, 1=time, 2=priority, 3=recur, 4=status, 5=folder
    pub field: u8,
    pub priority: Option<Option<task::Priority>>,
    pub recur: Option<Option<task::Recur>>,
    /// `None` = leave; `Some(false/true)` = set open/done
    pub done: Option<bool>,
    pub folder: Option<PathBuf>,
    pub folder_choices: Vec<PathBuf>,
    pub targets: Vec<PathBuf>,
    pub error: Option<String>,
}

impl App {
    pub(super) fn open_batch_edit(&mut self) {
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

    pub(super) fn batch_edit_key(&mut self, k: KeyEvent) {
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

    fn batch_choice_char(&mut self, c: char) {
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

    fn batch_nudge(&mut self, delta: isize) {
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

    fn batch_edit_edit(&mut self, f: impl FnOnce(&mut String, &mut usize)) {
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
    fn apply_batch_edit(&mut self, clear_date: bool, clear_time: bool) {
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

    fn batch_edit_error(&mut self, msg: impl Into<String>) {
        if let Overlay::Batch(edit) = &mut self.overlay {
            edit.error = Some(msg.into());
        }
    }
}

fn apply_choice_char(form: &mut TaskForm, c: char) -> bool {
    let c = c.to_ascii_lowercase();
    match form.field {
        FormField::Priority => {
            let v = match c {
                'l' => Some(task::Priority::Low),
                'm' => Some(task::Priority::Medium),
                'h' => Some(task::Priority::High),
                'n' | '0' => None,
                _ => return false,
            };
            if form.batch {
                if let Some(row) = form.rows.get_mut(form.row) {
                    row.priority = v;
                }
            } else {
                form.priority = v;
            }
            true
        }
        FormField::Recur => {
            let v = match c {
                'd' => Some(task::Recur::Daily),
                'w' => Some(task::Recur::Weekly),
                'm' => Some(task::Recur::Monthly),
                'n' | '0' => None,
                _ => return false,
            };
            if form.batch {
                if let Some(row) = form.rows.get_mut(form.row) {
                    row.recur = v;
                }
            } else {
                form.recur = v;
            }
            true
        }
        FormField::Status => {
            let done = match c {
                'd' | 'x' | '1' => true,
                'o' | '0' => false,
                _ => return false,
            };
            if form.batch {
                if let Some(row) = form.rows.get_mut(form.row) {
                    row.done = done;
                }
            } else {
                form.done = done;
            }
            true
        }
        _ => false,
    }
}

fn cycle_folder(form: &mut TaskForm, delta: isize) {
    let idx = form
        .folder_choices
        .iter()
        .position(|c| c == &form.folder)
        .unwrap_or(0);
    let n = form.folder_choices.len();
    if n == 0 {
        return;
    }
    let next = (idx as isize + delta.signum()).rem_euclid(n as isize) as usize;
    form.folder = form.folder_choices[next].clone();
    form.dir = form.folder.clone();
}

fn apply_pick(form: &mut TaskForm, field: FormField, i: u8) {
    match field {
        FormField::Priority => {
            const OPTS: [Option<task::Priority>; 4] = [
                None,
                Some(task::Priority::Low),
                Some(task::Priority::Medium),
                Some(task::Priority::High),
            ];
            let Some(v) = OPTS.get(i as usize).copied() else {
                return;
            };
            if form.batch {
                if let Some(row) = form.rows.get_mut(form.row) {
                    row.priority = v;
                }
            } else {
                form.priority = v;
            }
        }
        FormField::Recur => {
            const OPTS: [Option<task::Recur>; 4] = [
                None,
                Some(task::Recur::Daily),
                Some(task::Recur::Weekly),
                Some(task::Recur::Monthly),
            ];
            let Some(v) = OPTS.get(i as usize).copied() else {
                return;
            };
            if form.batch {
                if let Some(row) = form.rows.get_mut(form.row) {
                    row.recur = v;
                }
            } else {
                form.recur = v;
            }
        }
        FormField::Status => {
            let done = i != 0;
            if form.batch {
                if let Some(row) = form.rows.get_mut(form.row) {
                    row.done = done;
                }
            } else {
                form.done = done;
            }
        }
        FormField::Folder => {
            if let Some(dir) = form.folder_choices.get(i as usize) {
                form.folder = dir.clone();
                form.dir = form.folder.clone();
            }
        }
        _ => {}
    }
}

fn apply_clear(form: &mut TaskForm, field: FormField) {
    if form.batch {
        let Some(row) = form.rows.get_mut(form.row) else {
            return;
        };
        match field {
            FormField::Date => row.date.clear(),
            FormField::Time => row.time.clear(),
            FormField::Priority => row.priority = None,
            FormField::Recur => row.recur = None,
            FormField::Status => row.done = false,
            _ => {}
        }
        return;
    }
    match field {
        FormField::Date => form.date.clear(),
        FormField::Time => form.time.clear(),
        FormField::Priority => form.priority = None,
        FormField::Recur => form.recur = None,
        FormField::Status => form.done = false,
        _ => {}
    }
}

fn typed_char_ok(field: FormField, c: char) -> bool {
    match field {
        FormField::Name | FormField::Description => true,
        FormField::Date => c.is_ascii_alphanumeric() || c == '-' || c == ' ' || c == '+',
        FormField::Time => c.is_ascii_alphanumeric() || c == ':',
        FormField::Priority | FormField::Recur | FormField::Status | FormField::Folder => false,
    }
}

fn nudge_date(text: &mut String, cursor: &mut usize, days: isize) {
    let today = chrono::Local::now().date_naive();
    let current = task::parse_relaxed_date(text, today).unwrap_or(today);
    let next = current + chrono::Duration::days(days as i64);
    *text = next.format("%Y-%m-%d").to_string();
    *cursor = text.len();
}

fn nudge_time(text: &mut String, cursor: &mut usize, minutes: isize) {
    let current =
        task::parse_time(text).unwrap_or(chrono::NaiveTime::from_hms_opt(9, 0, 0).unwrap());
    let mins = current.num_seconds_from_midnight() as i64 / 60 + minutes as i64;
    let mins = mins.rem_euclid(24 * 60) as u32;
    let next = chrono::NaiveTime::from_hms_opt(mins / 60, mins % 60, 0).unwrap();
    *text = next.format("%H:%M").to_string();
    *cursor = text.len();
}

fn cycle_priority(current: Option<task::Priority>, delta: isize) -> Option<task::Priority> {
    const OPTS: [Option<task::Priority>; 4] = [
        None,
        Some(task::Priority::Low),
        Some(task::Priority::Medium),
        Some(task::Priority::High),
    ];
    cycle_opt(&OPTS, current, delta)
}

fn cycle_recur(current: Option<task::Recur>, delta: isize) -> Option<task::Recur> {
    const OPTS: [Option<task::Recur>; 4] = [
        None,
        Some(task::Recur::Daily),
        Some(task::Recur::Weekly),
        Some(task::Recur::Monthly),
    ];
    cycle_opt(&OPTS, current, delta)
}

fn cycle_opt<T: Copy + PartialEq>(
    opts: &[Option<T>],
    current: Option<T>,
    delta: isize,
) -> Option<T> {
    let i = opts.iter().position(|o| *o == current).unwrap_or(0) as isize;
    let n = opts.len() as isize;
    opts[(i + delta.signum()).rem_euclid(n) as usize]
}

fn parse_optional_date(s: &str) -> Result<Option<chrono::NaiveDate>, String> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(None);
    }
    task::parse_relaxed_date(s, chrono::Local::now().date_naive())
        .map(Some)
        .ok_or_else(|| {
            format!("invalid date {s:?} (use YYYY-MM-DD, today, +3d, next week, or a weekday)")
        })
}

fn parse_optional_time(s: &str) -> Result<Option<chrono::NaiveTime>, String> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(None);
    }
    task::parse_time(s)
        .map(Some)
        .ok_or_else(|| format!("invalid time {s:?} (use HH:MM or 5pm)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_and_time_steppers_wrap() {
        let mut date = "2026-01-31".into();
        let mut cur = 0;
        nudge_date(&mut date, &mut cur, 1);
        assert_eq!(date, "2026-02-01");
        let mut time = "23:50".into();
        nudge_time(&mut time, &mut cur, 15);
        assert_eq!(time, "00:05");
    }

    #[test]
    fn priority_cycles_through_none() {
        assert_eq!(cycle_priority(None, 1), Some(task::Priority::Low));
        assert_eq!(cycle_priority(Some(task::Priority::High), 1), None);
        assert_eq!(cycle_recur(None, 1), Some(task::Recur::Daily));
    }

    #[test]
    fn typed_chars_match_field() {
        assert!(typed_char_ok(FormField::Date, '2'));
        assert!(typed_char_ok(FormField::Date, 't'));
        assert!(typed_char_ok(FormField::Date, '+'));
        assert!(typed_char_ok(FormField::Time, 'p'));
        assert!(typed_char_ok(FormField::Time, ':'));
        assert!(!typed_char_ok(FormField::Priority, 'h'));
    }
}
