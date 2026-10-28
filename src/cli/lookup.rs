//! Resolving the task / folder identifiers accepted on the command line.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use chrono::Local;
use nucleo_matcher::Matcher;

use crate::index::{self, Filter};
use crate::store::{Store, TRASH_DIR};
use crate::task::Task;

fn stem(path: &Path) -> &str {
    path.file_stem().and_then(|s| s.to_str()).unwrap_or("")
}

/// Task index for a path, an id (`root/sub/stem`, `.md` tolerated) or a unique file stem.
pub(super) fn find(store: &Store, key: &str) -> Result<usize> {
    find_in(store, &store.tasks, key)
}

/// Like `find`, in the trash; the `.Trash/` component of the id may be omitted.
pub(super) fn find_trashed(store: &Store, key: &str) -> Result<usize> {
    find_in(store, &store.trash, key)
}

fn find_in(store: &Store, tasks: &[Task], key: &str) -> Result<usize> {
    if let Ok(p) = fs::canonicalize(key)
        && let Some(i) = tasks.iter().position(|n| n.path == p)
    {
        return Ok(i);
    }
    let bare = key.trim_end_matches(".md");
    let trash_seg = format!("/{TRASH_DIR}/");
    if let Some(i) = tasks.iter().position(|n| {
        let id = store.task_id(n);
        let plain = id.replacen(&trash_seg, "/", 1);
        id == key
            || id == bare
            || plain == key
            || plain == bare
            || (!n.id.is_empty() && n.id == key)
    }) {
        return Ok(i);
    }
    let by_stem: Vec<usize> = (0..tasks.len())
        .filter(|&i| stem(&tasks[i].path) == bare)
        .collect();
    match by_stem.as_slice() {
        [i] => Ok(*i),
        [] => bail!("no task {key}"),
        many => {
            let ids: Vec<String> = many.iter().map(|&i| store.task_id(&tasks[i])).collect();
            bail!("ambiguous: {}", ids.join(", "))
        }
    }
}

/// Folder path for an existing path or a `root` / `root/sub` label.
pub(super) fn find_folder(store: &Store, key: &str) -> Result<PathBuf> {
    if let Ok(p) = fs::canonicalize(key)
        && (store.roots.iter().any(|r| r.dir == p) || store.folders.contains(&p))
    {
        return Ok(p);
    }
    store
        .roots
        .iter()
        .map(|r| &r.dir)
        .chain(store.folders.iter())
        .find(|d| store.folder_label(d) == key)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("no folder {key}"))
}

/// `--status` value → a view filter; errors on anything else.
pub(super) fn status_filter(status: &str) -> Result<Filter> {
    match status {
        "today" => Ok(Filter::Today),
        "upcoming" => Ok(Filter::Upcoming),
        "overdue" => Ok(Filter::Overdue),
        "done" | "completed" => Ok(Filter::Completed),
        "unscheduled" => Ok(Filter::Unscheduled),
        other => {
            bail!("invalid --status {other:?} (try today, upcoming, overdue, done, unscheduled)")
        }
    }
}

/// Visible tasks for `ls`/`search`: tag, status and folder filters, fuzzy `query`, best first.
pub(super) fn list(
    store: &Store,
    query: &str,
    tag: Option<&str>,
    status: Option<&str>,
    folder: Option<&str>,
    limit: Option<usize>,
) -> Result<Vec<usize>> {
    let filter = match (tag, status) {
        (Some(t), _) => Filter::Tag(t.trim().trim_start_matches('#').to_lowercase()),
        (None, Some(s)) => status_filter(s)?,
        (None, None) => Filter::All,
    };
    let mut matcher = Matcher::new(nucleo_matcher::Config::DEFAULT);
    let now = Local::now();
    let mut idx = index::visible(
        &store.tasks,
        &filter,
        query,
        &mut matcher,
        now.date_naive(),
        now.time(),
    );
    if let Some(f) = folder {
        let dir = find_folder(store, f)?;
        idx.retain(|&i| store.tasks[i].path.starts_with(&dir));
    }
    if let Some(n) = limit {
        idx.truncate(n);
    }
    Ok(idx)
}
