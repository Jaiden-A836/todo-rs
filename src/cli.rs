//! Headless subcommands over `Store`; a running TUI sees the changes through its watcher.

mod edit;
mod lookup;
mod out;

use anyhow::{Result, bail};

use crate::config::Config;
use crate::task::link_key;
use crate::store::Store;

use edit::{appended, new_text, read_stdin, save};
use lookup::{find, find_folder, find_trashed, list};
use out::{emit, print_json, print_list};

#[derive(clap::Subcommand)]
pub enum Cmd {
    /// List tasks (newest first)
    Ls {
        /// Only tasks with this tag (or a nested one)
        #[arg(long)]
        tag: Option<String>,
        /// Only tasks under this folder (path or `root/sub` label)
        #[arg(long)]
        folder: Option<String>,
        /// At most this many tasks
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Fuzzy-search titles and bodies (best match first)
    Search {
        query: String,
        /// Only tasks with this tag (or a nested one)
        #[arg(long)]
        tag: Option<String>,
        /// Only tasks under this folder (path or `root/sub` label)
        #[arg(long)]
        folder: Option<String>,
        /// At most this many tasks
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Print a task's text
    Cat {
        /// Task id (`root/sub/stem`), path, or unique file stem
        task: String,
    },
    /// Create a task; body from --stdin is appended below the title
    New {
        title: Option<String>,
        /// Folder to create in (path or `root/sub` label); default: first root
        #[arg(long)]
        folder: Option<String>,
        /// Tags to put on the line below the title (repeatable)
        #[arg(long = "tag")]
        tags: Vec<String>,
        /// Read the body from standard input
        #[arg(long)]
        stdin: bool,
        /// Create even if a task with this title exists
        #[arg(long)]
        duplicate: bool,
    },
    /// Replace a task's text with standard input; a changed title renames the file and updates [[links]]
    Write {
        /// Task id (`root/sub/stem`), path, or unique file stem
        task: String,
        /// Read the new text from standard input (required; makes the intent explicit)
        #[arg(long, required = true)]
        stdin: bool,
    },
    /// Append text to the end of a task
    Append {
        /// Task id (`root/sub/stem`), path, or unique file stem
        task: String,
        /// Text to append (alternative to --stdin)
        #[arg(conflicts_with = "stdin", allow_hyphen_values = true)]
        text: Option<String>,
        /// Read the text to append from standard input
        #[arg(long)]
        stdin: bool,
    },
    /// Move a task to the root's .Trash
    Trash {
        /// Task id (`root/sub/stem`), path, or unique file stem
        task: String,
    },
    /// Move a task back from .Trash to its folder
    Restore {
        /// Trashed task id (`root/sub/stem`, with or without `.Trash/`), path, or unique stem
        task: String,
    },
}

pub fn run(cmd: Cmd, cfg: &Config, json: bool) -> Result<()> {
    if cfg.roots.is_empty() {
        bail!("no tasks folder configured: run `todo-rs` once or pass --dir");
    }
    let mut store = Store::load(&cfg.roots)?;
    match cmd {
        Cmd::Ls { tag, folder, limit } => {
            let idx = list(&store, "", tag.as_deref(), folder.as_deref(), limit)?;
            print_list(&store, &idx, json)
        }
        Cmd::Search {
            query,
            tag,
            folder,
            limit,
        } => {
            let idx = list(&store, &query, tag.as_deref(), folder.as_deref(), limit)?;
            print_list(&store, &idx, json)
        }
        Cmd::Cat { task } => {
            let i = find(&store, &task)?;
            if json {
                emit(&store, i, true, |_| String::new())
            } else {
                print!("{}", store.tasks[i].text);
                Ok(())
            }
        }
        Cmd::New {
            title,
            folder,
            tags,
            stdin,
            duplicate,
        } => {
            let title = title
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty());
            if title.is_none() && !stdin {
                bail!("give a title or --stdin");
            }
            if !duplicate
                && let Some(t) = &title
                && let Some(j) = store.resolve_link(t)
                && link_key(&store.tasks[j].title) == link_key(t)
            {
                bail!(
                    "\"{t}\" already exists: {} (use --duplicate to create anyway)",
                    store.task_id(&store.tasks[j])
                );
            }
            let dir = match folder {
                Some(f) => find_folder(&store, &f)?,
                None => cfg.roots[0].clone(),
            };
            let body = if stdin { Some(read_stdin()?) } else { None };
            let text = new_text(title.as_deref(), &tags, body.as_deref());
            let i = store.create(&dir, &text)?;
            emit(&store, i, json, |id| id.to_string())
        }
        Cmd::Write { task, stdin: _ } => {
            let i = find(&store, &task)?;
            let text = read_stdin()?;
            if text.trim().is_empty() {
                bail!("empty text; use `trash` to remove a task");
            }
            save(&mut store, i, &text)?;
            emit(&store, i, json, |id| format!("wrote {id}"))
        }
        Cmd::Append { task, text, stdin } => {
            let i = find(&store, &task)?;
            let body = match text {
                Some(t) => t,
                None if stdin => read_stdin()?,
                None => bail!("give text or --stdin"),
            };
            let text = appended(&store.tasks[i].text, &body);
            save(&mut store, i, &text)?;
            emit(&store, i, json, |id| format!("appended to {id}"))
        }
        Cmd::Trash { task } => {
            let i = find(&store, &task)?;
            let id = store.task_id(&store.tasks[i]);
            store.trash(i)?;
            if json {
                print_json(&serde_json::json!({ "id": id, "trash_path": store.trash[0].path }))
            } else {
                println!("trashed {id}");
                Ok(())
            }
        }
        Cmd::Restore { task } => {
            let t = find_trashed(&store, &task)?;
            store.restore(t)?;
            emit(&store, 0, json, |id| format!("restored {id}"))
        }
    }
}
