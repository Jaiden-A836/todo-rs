//! Overlay, confirm, and prompt types for the todo TUI.

use std::path::PathBuf;

use super::Menu;
use super::form::BatchEdit;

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Overlay {
    None,
    Confirm(ConfirmAction),
    Prompt(PromptKind),
    /// Move-task picker for the task at this path. Extra targets live in `move_targets`.
    Picker(PathBuf),
    /// Set or clear due date/time on the listed tasks. Blank fields are left alone.
    Batch(BatchEdit),
    Menu(Menu),
    /// Folder browser (add root).
    Browse,
}
