//! Structured task form: one task or a batch of rows with the same fields.
//!
//! Split across submodules so open/input/save/batch logic stay independent.
mod batch;
mod helpers;
mod input;
mod open;
mod save;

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
    pub(crate) fn is_typed_value(self) -> bool {
        matches!(self, FormField::Date | FormField::Time)
    }

    pub(crate) fn is_choice(self) -> bool {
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
