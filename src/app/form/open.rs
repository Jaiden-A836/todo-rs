//! Opening, closing, and ingesting into the task form.

use super::super::*;
use super::*;

impl App {
    pub(in crate::app::form) fn task_dir(&self) -> Option<PathBuf> {
        let first = self.store.roots.first().map(|r| r.dir.clone())?;
        Some(match &self.filter {
            Filter::Folder(d) => d.clone(),
            _ => first,
        })
    }

    pub(in crate::app) fn open_new_form(&mut self) {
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

    pub(in crate::app) fn open_batch_form(&mut self) {
        self.open_new_form();
        if let Some(form) = &mut self.form {
            form.batch = true;
        }
    }

    pub(in crate::app) fn open_ingest_prompt(&mut self) {
        self.overlay = Overlay::Prompt(PromptKind::IngestFile);
        self.prompt = single_line("");
        self.focus = Pane::List;
    }

    /// Load a checklist file (or OCR an image) into the batch create form.
    pub(in crate::app) fn ingest_file_path(&mut self, raw: &str) {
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

    pub(in crate::app) fn open_form_for_path(&mut self, path: PathBuf) {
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

    pub(in crate::app) fn close_form(&mut self) {
        self.form = None;
        self.form_zones.clear();
        self.focus = Pane::List;
    }
}
