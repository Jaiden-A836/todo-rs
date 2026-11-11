//! Headless subcommands over `Store`; a running TUI sees the changes through its watcher.

mod edit;
mod importexport;
mod ingest;
mod lookup;
mod out;

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use chrono::Local;

use crate::config::Config;
use crate::store::Store;
use crate::task::{self, Priority, Recur};

use edit::{appended, new_text, read_stdin, save};
use importexport::{ExportItem, export_items, import_items, to_markdown};
use ingest::ingest_text;
use lookup::{find, find_folder, find_trashed, list};
use out::{emit, print_json, print_list};

fn title_key(s: &str) -> String {
    s.trim().to_lowercase()
}

fn parse_due(s: &str) -> Result<chrono::NaiveDate> {
    task::parse_relaxed_date(s, Local::now().date_naive()).with_context(|| {
        format!(
            "invalid date {s:?} (try YYYY-MM-DD, today, tomorrow, +3d, next week, or a weekday)"
        )
    })
}

fn parse_time(s: &str) -> Result<chrono::NaiveTime> {
    task::parse_time(s).with_context(|| format!("invalid time {s:?} (try HH:MM or 5pm)"))
}

fn parse_priority(s: &str) -> Result<Priority> {
    Priority::parse(s).with_context(|| format!("invalid priority {s:?} (try low, medium, high)"))
}

fn parse_recur(s: &str) -> Result<Recur> {
    Recur::parse(s)
        .with_context(|| format!("invalid recurrence {s:?} (try daily, weekly, monthly)"))
}

#[derive(clap::Subcommand)]
pub enum Cmd {
    /// List tasks (newest first)
    Ls {
        /// Only tasks with this tag (or a nested one)
        #[arg(long)]
        tag: Option<String>,
        /// Only tasks in this view: today, upcoming, overdue, done
        #[arg(long)]
        status: Option<String>,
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
        /// Only tasks in this view: today, upcoming, overdue, done
        #[arg(long)]
        status: Option<String>,
        /// Only tasks under this folder (path or `root/sub` label)
        #[arg(long)]
        folder: Option<String>,
        /// At most this many tasks
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Print a task (fields and notes; `--raw` dumps the file)
    Cat {
        /// Task id (`root/sub/stem`), path, or unique file stem
        task: String,
        /// Print the on-disk file, including internal metadata
        #[arg(long)]
        raw: bool,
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
        /// Due date: `YYYY-MM-DD`, `today`, `tomorrow`, or a weekday name
        #[arg(long)]
        due: Option<String>,
        /// Due time (`HH:MM`); only meaningful with --due
        #[arg(long)]
        time: Option<String>,
        /// Priority: low, medium, high
        #[arg(long)]
        priority: Option<String>,
        /// Recurrence once completed: daily, weekly, monthly
        #[arg(long)]
        recur: Option<String>,
    },
    /// Mark a task complete
    Done {
        /// Task id (`root/sub/stem`), path, or unique file stem
        task: String,
    },
    /// Reopen a completed task
    Reopen {
        /// Task id (`root/sub/stem`), path, or unique file stem
        task: String,
    },
    /// Replace a task's text with standard input; a changed title renames the file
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
    /// Export tasks: lossless JSON (for `import`) or human-readable Markdown
    Export {
        /// Lossless JSON instead of human-readable Markdown
        #[arg(long)]
        json: bool,
        /// Only tasks under this folder (path or `root/sub` label)
        #[arg(long)]
        folder: Option<String>,
        /// Write to this file instead of stdout
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Import tasks from a JSON export (see `export --json`)
    Import {
        /// JSON file to read (defaults to stdin)
        file: Option<PathBuf>,
        /// Import into this folder instead of each task's original one
        #[arg(long)]
        folder: Option<String>,
        /// Replace a task whose title already exists in the target folder
        #[arg(long)]
        overwrite: bool,
    },
    /// Create tasks from a checklist file or image (OCR when built with `ocr`)
    Ingest {
        /// Text/Markdown checklist, or an image to OCR first (`./install.sh`)
        file: PathBuf,
        /// Folder to create in (path or `root/sub` label); default: first root
        #[arg(long)]
        folder: Option<String>,
        /// Create even when a task with the same title already exists
        #[arg(long)]
        duplicate: bool,
        /// Parse and print candidates without writing files
        #[arg(long)]
        dry_run: bool,
        /// Tesseract language for images (default: eng)
        #[arg(long, default_value = "eng")]
        lang: String,
    },
}

pub fn run(cmd: Cmd, cfg: &Config, json: bool) -> Result<()> {
    if cfg.roots.is_empty() {
        bail!("no tasks folder configured: run `todo-rs` once or pass --dir");
    }
    let mut store = Store::load(&cfg.roots)?;
    store.backfill_ids()?;
    match cmd {
        Cmd::Ls {
            tag,
            status,
            folder,
            limit,
        } => {
            let idx = list(
                &store,
                "",
                tag.as_deref(),
                status.as_deref(),
                folder.as_deref(),
                limit,
            )?;
            print_list(&store, &idx, json)
        }
        Cmd::Search {
            query,
            tag,
            status,
            folder,
            limit,
        } => {
            let idx = list(
                &store,
                &query,
                tag.as_deref(),
                status.as_deref(),
                folder.as_deref(),
                limit,
            )?;
            print_list(&store, &idx, json)
        }
        Cmd::Cat { task, raw } => {
            let i = find(&store, &task)?;
            if json {
                emit(&store, i, true, |_| String::new())
            } else if raw {
                print!("{}", store.tasks[i].text);
                Ok(())
            } else {
                print!("{}", out::format_listed(&store, i));
                Ok(())
            }
        }
        Cmd::New {
            title,
            folder,
            tags,
            stdin,
            duplicate,
            due,
            time,
            priority,
            recur,
        } => {
            let today = Local::now().date_naive();
            let raw_title = title
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty());
            let quick = raw_title
                .as_deref()
                .map(|t| task::parse_quick_add(t, today))
                .unwrap_or_default();
            let title = if raw_title.is_some() {
                Some(quick.title.clone()).filter(|t| !t.is_empty())
            } else {
                None
            };
            if title.is_none() && !stdin {
                bail!("give a title or --stdin");
            }
            if !duplicate
                && let Some(t) = &title
                && let Some(j) = store
                    .tasks
                    .iter()
                    .position(|n| title_key(&n.title) == title_key(t))
            {
                bail!(
                    "\"{t}\" already exists: {} (use --duplicate to create anyway)",
                    store.task_id(&store.tasks[j])
                );
            }
            let due = match due.as_deref() {
                Some(s) => Some(parse_due(s)?),
                None => quick.due,
            };
            let time = match time.as_deref() {
                Some(s) => Some(parse_time(s)?),
                None => quick.time,
            };
            if time.is_some() && due.is_none() {
                bail!("a time requires a due date (pass --due)");
            }
            let priority = match priority.as_deref() {
                Some(s) => Some(parse_priority(s)?),
                None => quick.priority,
            };
            let recur = match recur.as_deref() {
                Some(s) => Some(parse_recur(s)?),
                None => quick.recur,
            };
            let dir = match folder {
                Some(f) => find_folder(&store, &f)?,
                None => cfg.roots[0].clone(),
            };
            let body = if stdin { Some(read_stdin()?) } else { None };
            let body_text = new_text(title.as_deref(), &tags, body.as_deref());
            let mut meta = task::Meta {
                due,
                time,
                priority,
                done: false,
                recur,
                id: task::new_id(),
                created_at: Some(chrono::Utc::now().timestamp()),
                ..task::Meta::default()
            };
            meta.ensure_due_for_recur(today);
            let text = task::compose(&meta, &body_text);
            let i = store.create(&dir, &text)?;
            emit(&store, i, json, |id| id.to_string())
        }
        Cmd::Done { task } => {
            let i = find(&store, &task)?;
            let mut advanced = false;
            store.set_meta(i, |m| {
                advanced = m.apply_complete();
            })?;
            let due = store.tasks[i]
                .due
                .map(|d| d.format("%Y-%m-%d").to_string())
                .unwrap_or_default();
            emit(&store, i, json, |id| {
                if advanced {
                    format!("rescheduled {id} to {due}")
                } else {
                    format!("completed {id}")
                }
            })
        }
        Cmd::Reopen { task } => {
            let i = find(&store, &task)?;
            store.set_meta(i, |m| {
                m.apply_reopen();
            })?;
            emit(&store, i, json, |id| format!("reopened {id}"))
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
        Cmd::Export {
            json: as_json,
            folder,
            out,
        } => {
            let idx = list(&store, "", None, None, folder.as_deref(), None)?;
            let items = export_items(&store, &idx);
            let text = if as_json || json {
                serde_json::to_string_pretty(&items)?
            } else {
                to_markdown(&items)
            };
            match out {
                Some(p) => {
                    std::fs::write(&p, &text).with_context(|| format!("writing {}", p.display()))?
                }
                None => print!("{text}"),
            }
            Ok(())
        }
        Cmd::Import {
            file,
            folder,
            overwrite,
        } => {
            let text = match file {
                Some(p) => std::fs::read_to_string(&p)
                    .with_context(|| format!("reading {}", p.display()))?,
                None => read_stdin()?,
            };
            let items: Vec<ExportItem> = serde_json::from_str(&text)
                .context("invalid import JSON (expected `export --json` output)")?;
            let dir = folder
                .as_deref()
                .map(|f| find_folder(&store, f))
                .transpose()?;
            let report = import_items(&mut store, items, dir.as_deref(), overwrite)?;
            if json {
                print_json(&report)
            } else {
                println!(
                    "{} created, {} overwritten, {} skipped (already exist)",
                    report.created.len(),
                    report.overwritten.len(),
                    report.skipped.len()
                );
                for id in &report.skipped {
                    println!("  skipped: {id} (use --overwrite to replace)");
                }
                Ok(())
            }
        }
        Cmd::Ingest {
            file,
            folder,
            duplicate,
            dry_run,
            lang,
        } => {
            let text = crate::ingest::load_source(&file, &lang)?;
            let dir = match folder {
                Some(f) => find_folder(&store, &f)?,
                None => cfg.roots[0].clone(),
            };
            let report = ingest_text(&mut store, &text, &dir, duplicate, dry_run)?;
            if json {
                print_json(&report)
            } else if dry_run {
                println!("{} candidate(s):", report.candidates.len());
                for c in &report.candidates {
                    let mut bits = Vec::new();
                    if c.done {
                        bits.push("done".into());
                    }
                    if let Some(d) = &c.due {
                        bits.push(format!("due {d}"));
                    }
                    if let Some(t) = &c.time {
                        bits.push(t.clone());
                    }
                    if let Some(p) = &c.priority {
                        bits.push(p.clone());
                    }
                    if let Some(r) = &c.recur {
                        bits.push(r.clone());
                    }
                    if let Some(s) = &c.section {
                        bits.push(format!("#{s}"));
                    }
                    if bits.is_empty() {
                        println!("  · {}", c.title);
                    } else {
                        println!("  · {} ({})", c.title, bits.join(", "));
                    }
                }
                Ok(())
            } else {
                println!(
                    "{} created, {} skipped",
                    report.created.len(),
                    report.skipped.len()
                );
                for id in &report.created {
                    println!("  + {id}");
                }
                for title in &report.skipped {
                    println!("  skipped: {title}");
                }
                Ok(())
            }
        }
    }
}
