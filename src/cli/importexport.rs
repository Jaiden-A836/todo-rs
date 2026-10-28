//! Lossless JSON and human-readable Markdown import/export.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::store::Store;

/// One task's full on-disk text, enough to recreate it exactly (frontmatter included).
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct ExportItem {
    pub id: String,
    pub folder: String,
    pub title: String,
    pub text: String,
}

pub(super) fn export_items(store: &Store, idx: &[usize]) -> Vec<ExportItem> {
    idx.iter()
        .map(|&i| {
            let n = &store.tasks[i];
            ExportItem {
                id: store.task_id(n),
                folder: n
                    .path
                    .parent()
                    .map(|p| store.folder_label(p))
                    .unwrap_or_default(),
                title: n.title.clone(),
                text: n.text.clone(),
            }
        })
        .collect()
}

/// Markdown export: each task's full text, delimited so it stays human-editable and
/// unambiguous to split back apart (though re-importing goes through `--json`).
pub(super) fn to_markdown(items: &[ExportItem]) -> String {
    let mut out = String::new();
    for item in items {
        out.push_str(&format!("<!-- {} -->\n", item.id));
        out.push_str(&item.text);
        if !item.text.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
    }
    out
}

#[derive(Debug, Default, Serialize)]
pub(super) struct ImportReport {
    pub created: Vec<String>,
    pub overwritten: Vec<String>,
    pub skipped: Vec<String>,
}

/// Imports `items` into `dir` (or each item's own folder, resolved against `store`, when
/// `dir` is `None`). A title that already exists in the target folder is skipped unless
/// `overwrite`, which replaces that task's text in place (same file, new content) — tasks
/// are never silently overwritten.
pub(super) fn import_items(
    store: &mut Store,
    items: Vec<ExportItem>,
    dir: Option<&std::path::Path>,
    overwrite: bool,
) -> Result<ImportReport> {
    let mut report = ImportReport::default();
    for item in items {
        if item.title.trim().is_empty() {
            bail!("import item has no title: {}", item.id);
        }
        let target_dir = match dir {
            Some(d) => d.to_path_buf(),
            None => super::lookup::find_folder(store, &item.folder)
                .unwrap_or_else(|_| store.roots[0].dir.clone()),
        };
        let existing = store.tasks.iter().position(|t| {
            t.path.parent() == Some(target_dir.as_path())
                && t.title.eq_ignore_ascii_case(&item.title)
        });
        match existing {
            Some(i) if overwrite => {
                let path = store.tasks[i].path.clone();
                store
                    .create_at(&path, &item.text)
                    .with_context(|| format!("overwriting {}", item.id))?;
                report.overwritten.push(item.id);
            }
            Some(_) => report.skipped.push(item.id),
            None => {
                store
                    .create(&target_dir, &item.text)
                    .with_context(|| format!("importing {}", item.id))?;
                report.created.push(item.id);
            }
        }
    }
    Ok(report)
}
