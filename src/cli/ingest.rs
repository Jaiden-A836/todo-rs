//! Turn a plain text / Markdown checklist (or OCR'd image) into tasks.

use std::path::Path;

use anyhow::{Context, Result, bail};
use chrono::Local;
use serde::Serialize;

use crate::store::Store;
use crate::task::{self, IngestLine};

#[derive(Debug, Serialize)]
pub(super) struct IngestReport {
    pub created: Vec<String>,
    pub skipped: Vec<String>,
    pub candidates: Vec<IngestPreview>,
}

#[derive(Debug, Serialize)]
pub(super) struct IngestPreview {
    pub title: String,
    pub done: bool,
    pub due: Option<String>,
    pub time: Option<String>,
    pub priority: Option<String>,
    pub recur: Option<String>,
    pub section: Option<String>,
}

fn preview_line(line: &IngestLine, today: chrono::NaiveDate) -> IngestPreview {
    let q = task::parse_quick_add(&line.title, today);
    let mut due = q.due;
    let mut meta = task::Meta {
        due,
        time: q.time,
        priority: q.priority,
        recur: q.recur,
        ..task::Meta::default()
    };
    meta.ensure_due_for_recur(today);
    due = meta.due;
    IngestPreview {
        title: q.title,
        done: line.done,
        due: due.map(|d| d.format("%Y-%m-%d").to_string()),
        time: q.time.map(|t| t.format("%H:%M").to_string()),
        priority: q.priority.map(|p| p.as_str().to_string()),
        recur: q.recur.map(|r| r.as_str().to_string()),
        section: line.section.clone(),
    }
}

fn description_for(section: Option<&str>) -> String {
    match section {
        Some(s) if !s.trim().is_empty() => format!("#{}\n", task::slug_of(s)),
        _ => String::new(),
    }
}

fn title_key(s: &str) -> String {
    s.trim().to_lowercase()
}

/// Parse `text` and create tasks in `dir`. Skips duplicate titles unless `duplicate`.
pub(super) fn ingest_text(
    store: &mut Store,
    text: &str,
    dir: &Path,
    duplicate: bool,
    dry_run: bool,
) -> Result<IngestReport> {
    let today = Local::now().date_naive();
    let lines = task::parse_ingest_text(text);
    if lines.is_empty() {
        bail!("no checklist or task lines found in the file");
    }
    let candidates: Vec<IngestPreview> = lines.iter().map(|l| preview_line(l, today)).collect();
    if dry_run {
        return Ok(IngestReport {
            created: Vec::new(),
            skipped: Vec::new(),
            candidates,
        });
    }
    let mut created = Vec::new();
    let mut skipped = Vec::new();
    for (line, preview) in lines.iter().zip(candidates.iter()) {
        if preview.title.trim().is_empty() {
            skipped.push("(empty title after schedule tokens)".into());
            continue;
        }
        if !duplicate
            && store
                .tasks
                .iter()
                .any(|t| title_key(&t.title) == title_key(&preview.title))
        {
            skipped.push(preview.title.clone());
            continue;
        }
        let q = task::parse_quick_add(&line.title, today);
        let mut meta = task::Meta {
            due: q.due,
            time: q.time,
            priority: q.priority,
            done: false,
            recur: q.recur,
            id: task::new_id(),
            created_at: Some(chrono::Utc::now().timestamp()),
            ..task::Meta::default()
        };
        meta.ensure_due_for_recur(today);
        if line.done {
            let _ = meta.apply_complete();
        }
        if meta.time.is_some() && meta.due.is_none() {
            skipped.push(format!("{} (time without due date)", preview.title));
            continue;
        }
        let body = task::body_from(&q.title, &description_for(line.section.as_deref()));
        let text = task::compose(&meta, &body);
        let i = store
            .create(dir, &text)
            .with_context(|| format!("creating {}", preview.title))?;
        created.push(store.task_id(&store.tasks[i]).to_string());
    }
    Ok(IngestReport {
        created,
        skipped,
        candidates,
    })
}
