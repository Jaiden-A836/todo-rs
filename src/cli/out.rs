//! Plain and `--json` output.

use std::path::PathBuf;
use std::time::SystemTime;

use anyhow::Result;

use crate::store::Store;

#[derive(serde::Serialize)]
pub(super) struct TaskOut {
    id: String,
    path: PathBuf,
    title: String,
    folder: String,
    tags: Vec<String>,
    done: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    due: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    priority: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recur: Option<&'static str>,
    created: String,
    modified: String,
    preview: String,
    /// Full text; only for single-task commands.
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}

fn rfc3339(t: SystemTime) -> String {
    chrono::DateTime::<chrono::Local>::from(t).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn task_out(store: &Store, i: usize, with_text: bool) -> TaskOut {
    let n = &store.tasks[i];
    TaskOut {
        id: store.task_id(n),
        path: n.path.clone(),
        title: n.title.clone(),
        folder: n
            .path
            .parent()
            .map(|p| store.folder_label(p))
            .unwrap_or_default(),
        tags: n.tags.clone(),
        done: n.done,
        due: n.due.map(|d| d.format("%Y-%m-%d").to_string()),
        time: n.time.map(|t| t.format("%H:%M").to_string()),
        priority: n.priority.map(|p| p.as_str()),
        recur: n.recur.map(|r| r.as_str()),
        created: rfc3339(n.created),
        modified: rfc3339(n.modified),
        preview: n.preview(),
        text: with_text.then(|| n.body().to_string()),
    }
}

/// Structured `cat` text: path-id is the CLI identifier, never the internal hex id.
pub(super) fn format_listed(store: &Store, i: usize) -> String {
    let n = &store.tasks[i];
    let folder = n
        .path
        .parent()
        .map(|p| store.folder_label(p))
        .unwrap_or_default();
    crate::task::format_task(n, &folder)
}

pub(super) fn print_json<T: serde::Serialize>(v: &T) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(v)?);
    Ok(())
}

/// One task after a single-task command: the full `TaskOut` (with text) under `--json`,
/// else `plain(id)` on one line.
pub(super) fn emit(
    store: &Store,
    i: usize,
    json: bool,
    plain: impl FnOnce(&str) -> String,
) -> Result<()> {
    if json {
        return print_json(&task_out(store, i, true));
    }
    println!("{}", plain(&store.task_id(&store.tasks[i])));
    Ok(())
}

/// `ls`/`search` output: a JSON array or `[x] id \t title \t #tags` lines.
pub(super) fn print_list(store: &Store, idx: &[usize], json: bool) -> Result<()> {
    if json {
        let out: Vec<TaskOut> = idx.iter().map(|&i| task_out(store, i, false)).collect();
        return print_json(&out);
    }
    for &i in idx {
        let n = &store.tasks[i];
        let tags: Vec<String> = n.tags.iter().map(|t| format!("#{t}")).collect();
        let mark = if n.done { "x" } else { " " };
        let due = n
            .due
            .map(|d| format!(" due:{}", d.format("%Y-%m-%d")))
            .unwrap_or_default();
        println!(
            "[{mark}] {}\t{}{due}\t{}",
            store.task_id(n),
            n.title,
            tags.join(" ")
        );
    }
    Ok(())
}
