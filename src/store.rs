use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result, bail};

use crate::task::{self, Task, slug_of};

pub const TRASH_DIR: &str = ".Trash";

pub struct Root {
    pub dir: PathBuf,
    /// Last path component; ` (parent)` suffix when two roots share a name.
    pub name: String,
}

pub struct Store {
    pub roots: Vec<Root>,
    pub tasks: Vec<Task>,
    pub trash: Vec<Task>,
    /// Every non-hidden directory under every root (absolute, roots excluded), sorted.
    pub folders: Vec<PathBuf>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    Saved,
    Conflict(PathBuf),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Reload {
    Added,
    Updated,
    Removed,
    Ignored,
    /// A directory-level change: caller should `rescan`.
    Rescan,
}

fn utc_secs(t: SystemTime) -> i64 {
    t.duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn mtime(path: &Path) -> Result<SystemTime> {
    Ok(fs::metadata(path)?.modified()?)
}

fn file_name(path: &Path) -> &str {
    path.file_name().and_then(|n| n.to_str()).unwrap_or("")
}

fn hidden(name: &str) -> bool {
    name.starts_with('.')
}

pub fn is_md(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "md")
}

/// Repo/docs Markdown that must not become tasks when the vault is a Git clone.
fn is_repo_meta_md(path: &Path) -> bool {
    matches!(
        file_name(path).to_ascii_lowercase().as_str(),
        "readme.md"
            | "license.md"
            | "changelog.md"
            | "contributing.md"
            | "code_of_conduct.md"
            | "security.md"
    )
}

fn load_task(root: usize, path: &Path) -> Result<Task> {
    let text = fs::read_to_string(path)?;
    let meta = fs::metadata(path)?;
    let modified = meta.modified()?;
    let created = meta.created().unwrap_or(modified);
    Ok(Task::from_text(
        root,
        path.to_path_buf(),
        text,
        modified,
        created,
    ))
}

/// Recursively collect tasks and folders under `dir`, skipping dot-prefixed entries.
fn walk(root: usize, dir: &Path, tasks: &mut Vec<Task>, folders: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        if hidden(file_name(&path)) {
            continue;
        }
        let ft = entry.file_type()?;
        if ft.is_dir() {
            folders.push(path.clone());
            walk(root, &path, tasks, folders)?;
        } else if ft.is_file() && is_md(&path) && !is_repo_meta_md(&path) {
            match load_task(root, &path) {
                Ok(n) => tasks.push(n),
                Err(e) => eprintln!("skipping {}: {e}", path.display()),
            }
        }
    }
    Ok(())
}

fn root_names(dirs: &[PathBuf]) -> Vec<String> {
    let base: Vec<String> = dirs.iter().map(|d| file_name(d).to_string()).collect();
    base.iter()
        .enumerate()
        .map(|(i, name)| {
            let dup = base.iter().filter(|n| *n == name).count() > 1;
            match dirs[i].parent().map(file_name) {
                Some(parent) if dup && !parent.is_empty() => format!("{name} ({parent})"),
                _ => name.clone(),
            }
        })
        .collect()
}

/// `dir/stem.md`, or `dir/stem-2.md`, `-3`, … until the path is free or equals `keep`.
fn free_path(dir: &Path, stem: &str, keep: Option<&Path>) -> PathBuf {
    let mut n = 1;
    loop {
        let name = if n == 1 {
            format!("{stem}.md")
        } else {
            format!("{stem}-{n}.md")
        };
        let candidate = dir.join(name);
        if keep == Some(candidate.as_path()) || !candidate.exists() {
            return candidate;
        }
        n += 1;
    }
}

/// `parent/name`, or `parent/name-2`, … until the directory path is free.
fn free_dir(parent: &Path, name: &str) -> PathBuf {
    let mut n = 1;
    loop {
        let candidate = if n == 1 {
            parent.join(name)
        } else {
            parent.join(format!("{name}-{n}"))
        };
        if !candidate.exists() {
            return candidate;
        }
        n += 1;
    }
}

fn stem_of(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("untitled")
        .to_string()
}

/// Write via a dot-prefixed temp file in the same directory, then rename over the target.
pub(crate) fn write_atomic(target: &Path, text: &str) -> Result<()> {
    let dir = target.parent().context("target has no parent")?;
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .context("target has no file name")?;
    let tmp = dir.join(format!(".{name}.tmp-{}", std::process::id()));
    let result = (|| -> Result<()> {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        fs::rename(&tmp, target)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn valid_folder_name(name: &str) -> Result<()> {
    if name.is_empty() || name.contains('/') || name.contains('\\') || hidden(name) || name == ".."
    {
        bail!("invalid folder name");
    }
    Ok(())
}

impl Store {
    pub fn load(dirs: &[PathBuf]) -> Result<Store> {
        let names = root_names(dirs);
        let mut roots = Vec::with_capacity(dirs.len());
        let mut tasks = Vec::new();
        let mut trash = Vec::new();
        let mut folders = Vec::new();
        for (i, dir) in dirs.iter().enumerate() {
            fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
            walk(i, dir, &mut tasks, &mut folders)?;
            let trash_dir = dir.join(TRASH_DIR);
            if trash_dir.is_dir() {
                let mut ignored = Vec::new();
                walk(i, &trash_dir, &mut trash, &mut ignored)?;
            }
            roots.push(Root {
                dir: dir.clone(),
                name: names[i].clone(),
            });
        }
        tasks.sort_by_key(|n| std::cmp::Reverse(n.modified));
        trash.sort_by_key(|n| std::cmp::Reverse(n.modified));
        folders.sort();
        Ok(Store {
            roots,
            tasks,
            trash,
            folders,
        })
    }

    /// Reload everything from disk, keeping the same roots in the same order.
    pub fn rescan(&mut self) -> Result<()> {
        let dirs: Vec<PathBuf> = self.roots.iter().map(|r| r.dir.clone()).collect();
        *self = Store::load(&dirs)?;
        Ok(())
    }

    /// Root containing `path` (longest matching prefix).
    pub fn root_of(&self, path: &Path) -> Option<usize> {
        self.roots
            .iter()
            .enumerate()
            .filter(|(_, r)| path.starts_with(&r.dir))
            .max_by_key(|(_, r)| r.dir.as_os_str().len())
            .map(|(i, _)| i)
    }

    /// `(root, in_trash)` for a visible path, `None` for hidden or foreign paths.
    pub fn classify(&self, path: &Path) -> Option<(usize, bool)> {
        let root = self.root_of(path)?;
        let rel = path.strip_prefix(&self.roots[root].dir).ok()?;
        let mut comps = rel
            .components()
            .map(|c| c.as_os_str().to_str().unwrap_or("."));
        let mut first = comps.next();
        let in_trash = first == Some(TRASH_DIR);
        if in_trash {
            first = comps.next();
        }
        if first.into_iter().chain(comps).any(hidden) {
            return None;
        }
        Some((root, in_trash))
    }

    /// `"root/rel"` label for a folder path (root itself → `"root"`).
    pub fn folder_label(&self, dir: &Path) -> String {
        let Some(r) = self.root_of(dir) else {
            return dir.display().to_string();
        };
        let root = &self.roots[r];
        match dir.strip_prefix(&root.dir) {
            Ok(rel) if !rel.as_os_str().is_empty() => format!("{}/{}", root.name, rel.display()),
            _ => root.name.clone(),
        }
    }

    /// Ensure `dir` and its ancestors below the root are listed in `folders`.
    fn track_dirs(&mut self, dir: &Path) {
        let Some(r) = self.root_of(dir) else { return };
        let root = self.roots[r].dir.clone();
        let mut changed = false;
        for anc in dir.ancestors() {
            if anc == root || !anc.starts_with(&root) {
                break;
            }
            if !self.folders.iter().any(|f| f == anc) {
                self.folders.push(anc.to_path_buf());
                changed = true;
            }
        }
        if changed {
            self.folders.sort();
        }
    }

    /// Save `new_text` into task `idx`. Never overwrites a file that changed on disk since load.
    pub fn save(&mut self, idx: usize, new_text: &str) -> Result<SaveOutcome> {
        task::validate_task_text(new_text)?;
        let task = &self.tasks[idx];
        let root = task.root;
        let dir = task
            .path
            .parent()
            .context("task has no parent")?
            .to_path_buf();
        if task.path.exists() && mtime(&task.path)? != task.modified {
            let stamp = chrono::Local::now().format("%Y-%m-%dT%H-%M-%S");
            let stem = format!(
                "{} (conflict {stamp})",
                slug_of(&task::title_of_text(new_text))
            );
            let target = free_path(&dir, &stem, None);
            write_atomic(&target, new_text)?;
            let conflict = load_task(root, &target)?;
            self.tasks[idx] = load_task(root, &self.tasks[idx].path)?;
            self.tasks.insert(0, conflict);
            return Ok(SaveOutcome::Conflict(target));
        }

        let old_path = task.path.clone();
        let created = task.created;
        let target = free_path(
            &dir,
            &slug_of(&task::title_of_text(new_text)),
            Some(&old_path),
        );
        write_atomic(&target, new_text)?;
        // The store follows the new file before the old one is removed, so a failed removal
        // leaves a stale duplicate on disk rather than a store that keeps re-renaming.
        self.tasks[idx] = Task::from_text(
            root,
            target.clone(),
            new_text.to_string(),
            mtime(&target)?,
            created,
        );
        if target != old_path && old_path.exists() {
            fs::remove_file(&old_path)?;
        }
        Ok(SaveOutcome::Saved)
    }

    /// Create a templated task in `dir` (must be inside a root), insert at index 0.
    pub fn create(&mut self, dir: &Path, template: &str) -> Result<usize> {
        task::validate_task_text(template)?;
        let root = self.root_of(dir).context("folder is not inside a root")?;
        let target = free_path(dir, &slug_of(&task::title_of_text(template)), None);
        write_atomic(&target, template)?;
        self.tasks.insert(0, load_task(root, &target)?);
        Ok(0)
    }

    /// Write `text` to exactly `path` (re-creating an externally deleted task), insert at index 0.
    pub fn create_at(&mut self, path: &Path, text: &str) -> Result<usize> {
        task::validate_task_text(text)?;
        let root = self.root_of(path).context("path is not inside a root")?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        write_atomic(path, text)?;
        self.tasks.retain(|n| n.path != path);
        self.tasks.insert(0, load_task(root, path)?);
        Ok(0)
    }

    /// `root-name/rel/stem` — the CLI identifier of a task (`.md` dropped).
    pub fn task_id(&self, task: &Task) -> String {
        let root = &self.roots[task.root];
        let rel = task.path.strip_prefix(&root.dir).unwrap_or(&task.path);
        format!("{}/{}", root.name, rel.with_extension("").display())
    }

    /// Apply `f` to task `idx`'s metadata and save the result (reuses `save`'s atomic write,
    /// conflict detection and rename-on-title-change).
    pub fn set_meta(&mut self, idx: usize, f: impl FnOnce(&mut task::Meta)) -> Result<SaveOutcome> {
        let mut meta = self.tasks[idx].meta();
        f(&mut meta);
        if meta.id.is_empty() {
            meta.id = task::new_id();
        }
        if meta.created_at.is_none() {
            meta.created_at = Some(utc_secs(self.tasks[idx].created));
        }
        let text = self.tasks[idx].with_meta(&meta);
        self.save(idx, &text)
    }

    /// Write a stable id (and creation time, when missing) into every task that lacks one.
    /// The file path and Markdown body stay as they are. Safe to run more than once.
    pub fn backfill_ids(&mut self) -> Result<usize> {
        let mut n = 0;
        for i in 0..self.tasks.len() {
            if !self.tasks[i].id.is_empty() {
                continue;
            }
            let path = self.tasks[i].path.clone();
            if path.exists() && mtime(&path)? != self.tasks[i].modified {
                bail!("task changed on disk during migration: {}", path.display());
            }
            let mut meta = self.tasks[i].meta();
            let before = self.tasks[i].body().to_string();
            meta.id = task::new_id();
            if meta.created_at.is_none() {
                meta.created_at = Some(utc_secs(self.tasks[i].created));
            }
            let text = self.tasks[i].with_meta(&meta);
            let root = self.tasks[i].root;
            let created = self.tasks[i].created;
            write_atomic(&path, &text)?;
            let modified = mtime(&path)?;
            self.tasks[i] = Task::from_text(root, path, text, modified, created);
            if self.tasks[i].body() != before {
                bail!(
                    "id migration changed the body of {}",
                    self.tasks[i].path.display()
                );
            }
            n += 1;
        }
        Ok(n)
    }

    pub fn trash(&mut self, idx: usize) -> Result<()> {
        let mut task = self.tasks.remove(idx);
        let root = &self.roots[task.root].dir;
        let rel_parent = task
            .path
            .parent()
            .and_then(|p| p.strip_prefix(root).ok())
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let trash_dir = root.join(TRASH_DIR).join(rel_parent);
        let result = fs::create_dir_all(&trash_dir)
            .map_err(anyhow::Error::from)
            .and_then(|()| {
                let target = free_path(&trash_dir, &stem_of(&task.path), None);
                fs::rename(&task.path, &target)?;
                Ok(target)
            });
        match result {
            Ok(target) => {
                task.path = target;
                self.trash.insert(0, task);
                Ok(())
            }
            Err(e) => {
                self.tasks.insert(idx, task);
                Err(e)
            }
        }
    }

    pub fn restore(&mut self, tidx: usize) -> Result<()> {
        let mut task = self.trash.remove(tidx);
        let root = self.roots[task.root].dir.clone();
        let rel_parent = task
            .path
            .parent()
            .and_then(|p| p.strip_prefix(root.join(TRASH_DIR)).ok())
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let dir = root.join(rel_parent);
        let result = fs::create_dir_all(&dir)
            .map_err(anyhow::Error::from)
            .and_then(|()| {
                let target = free_path(&dir, &stem_of(&task.path), None);
                fs::rename(&task.path, &target)?;
                Ok(target)
            });
        match result {
            Ok(target) => {
                task.path = target;
                self.tasks.insert(0, task);
                self.track_dirs(&dir);
                Ok(())
            }
            Err(e) => {
                self.trash.insert(tidx, task);
                Err(e)
            }
        }
    }

    pub fn purge(&mut self, tidx: usize) -> Result<()> {
        let path = self.trash[tidx].path.clone();
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        self.trash.remove(tidx);
        Ok(())
    }

    /// Move task `idx` into folder `dir` (a root or one of `folders`).
    pub fn move_task(&mut self, idx: usize, dir: &Path) -> Result<()> {
        let root = self.root_of(dir).context("folder is not inside a root")?;
        let task = &mut self.tasks[idx];
        if task.path.parent() == Some(dir) {
            bail!("already in that folder");
        }
        let target = free_path(dir, &stem_of(&task.path), None);
        fs::rename(&task.path, &target)?;
        task.path = target;
        task.root = root;
        Ok(())
    }

    pub fn create_folder(&mut self, parent: &Path, name: &str) -> Result<PathBuf> {
        valid_folder_name(name)?;
        self.root_of(parent)
            .context("parent is not inside a root")?;
        let dir = parent.join(name);
        if dir.exists() {
            bail!("folder exists");
        }
        fs::create_dir(&dir)?;
        self.folders.push(dir.clone());
        self.folders.sort();
        Ok(dir)
    }

    pub fn rename_folder(&mut self, dir: &Path, name: &str) -> Result<PathBuf> {
        valid_folder_name(name)?;
        let parent = dir.parent().context("folder has no parent")?;
        let new = parent.join(name);
        if new == dir {
            return Ok(new);
        }
        if new.exists() {
            bail!("folder exists");
        }
        fs::rename(dir, &new)?;
        for n in &mut self.tasks {
            if let Ok(rest) = n.path.strip_prefix(dir) {
                n.path = new.join(rest);
            }
        }
        for f in &mut self.folders {
            if let Ok(rest) = f.strip_prefix(dir) {
                *f = new.join(rest);
            }
        }
        self.folders.sort();
        Ok(new)
    }

    /// Empty folder → removed; otherwise moved (with its tasks) to `.Trash/<rel>`.
    pub fn delete_folder(&mut self, dir: &Path) -> Result<()> {
        let r = self.root_of(dir).context("folder is not inside a root")?;
        let root = self.roots[r].dir.clone();
        if dir == root {
            bail!("cannot delete a root folder");
        }
        let has_tasks = self.tasks.iter().any(|n| n.path.starts_with(dir));
        let has_subs = self.folders.iter().any(|f| f != dir && f.starts_with(dir));
        if !has_tasks && !has_subs {
            fs::remove_dir(dir)?;
        } else {
            let rel = dir.strip_prefix(&root)?;
            let trash_parent = root
                .join(TRASH_DIR)
                .join(rel.parent().unwrap_or(Path::new("")));
            fs::create_dir_all(&trash_parent)?;
            let target = free_dir(&trash_parent, file_name(dir));
            fs::rename(dir, &target)?;
            let (moved, kept): (Vec<Task>, Vec<Task>) = std::mem::take(&mut self.tasks)
                .into_iter()
                .partition(|n| n.path.starts_with(dir));
            self.tasks = kept;
            for mut n in moved {
                if let Ok(rest) = n.path.strip_prefix(dir) {
                    n.path = target.join(rest);
                }
                self.trash.insert(0, n);
            }
        }
        self.folders.retain(|f| !f.starts_with(dir));
        Ok(())
    }

    /// Apply an external filesystem change for `path`.
    pub fn reload_path(&mut self, path: &Path) -> Reload {
        let Some((root, in_trash)) = self.classify(path) else {
            return Reload::Ignored;
        };
        if !is_md(path) || is_repo_meta_md(path) {
            return Reload::Rescan;
        }
        let list = if in_trash {
            &mut self.trash
        } else {
            &mut self.tasks
        };
        let pos = list.iter().position(|n| n.path == path);
        match load_task(root, path) {
            Ok(task) => match pos {
                Some(i) => {
                    if list[i].modified == task.modified && list[i].text == task.text {
                        return Reload::Ignored;
                    }
                    list[i] = task;
                    Reload::Updated
                }
                None => {
                    list.insert(0, task);
                    Reload::Added
                }
            },
            Err(_) => match pos {
                Some(i) => {
                    list.remove(i);
                    Reload::Removed
                }
                None => Reload::Ignored,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "todo-rs-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn load(dir: &Path) -> Store {
        Store::load(&[dir.to_path_buf()]).unwrap()
    }

    #[test]
    fn conflict_creates_copy() {
        let dir = temp_dir();
        let path = dir.join("groceries.md");
        fs::write(&path, "# Groceries\n\nmilk\n").unwrap();
        let mut store = load(&dir);
        assert_eq!(store.tasks.len(), 1);

        std::thread::sleep(std::time::Duration::from_millis(1100));
        fs::write(&path, "# Groceries\n\nexternal edit\n").unwrap();

        let out = store.save(0, "# Groceries\n\nmy edit\n").unwrap();
        let conflict = match out {
            SaveOutcome::Conflict(p) => p,
            SaveOutcome::Saved => panic!("expected conflict"),
        };
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "# Groceries\n\nexternal edit\n"
        );
        assert_eq!(
            fs::read_to_string(&conflict).unwrap(),
            "# Groceries\n\nmy edit\n"
        );
        assert!(
            conflict
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .contains("conflict")
        );
        assert_eq!(store.tasks.len(), 2);
        assert!(store.tasks.iter().any(|n| n.text.contains("external edit")));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn save_renames_on_title_change_and_avoids_collisions() {
        let dir = temp_dir();
        fs::write(dir.join("taken.md"), "# Taken\n").unwrap();
        let mut store = load(&dir);
        let idx = store.create(&dir, "# ").unwrap();
        assert_eq!(fs::read_to_string(dir.join("untitled.md")).unwrap(), "# ");

        assert_eq!(store.save(idx, "# Taken\nnew").unwrap(), SaveOutcome::Saved);
        assert!(!dir.join("untitled.md").exists());
        assert_eq!(store.tasks[idx].path, dir.join("taken-2.md"));
        assert_eq!(
            fs::read_to_string(dir.join("taken.md")).unwrap(),
            "# Taken\n"
        );

        // Saving again with the same title keeps the same file.
        assert_eq!(
            store.save(idx, "# Taken\nnewer").unwrap(),
            SaveOutcome::Saved
        );
        assert_eq!(store.tasks[idx].path, dir.join("taken-2.md"));
        assert!(
            !fs::read_dir(&dir)
                .unwrap()
                .any(|e| { e.unwrap().file_name().to_string_lossy().starts_with('.') })
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn trash_restore_purge_roundtrip() {
        let dir = temp_dir();
        fs::write(dir.join("a.md"), "# A\n").unwrap();
        let mut store = load(&dir);
        store.trash(0).unwrap();
        assert!(dir.join(TRASH_DIR).join("a.md").exists());
        assert!(store.tasks.is_empty() && store.trash.len() == 1);
        store.restore(0).unwrap();
        assert!(dir.join("a.md").exists());
        store.trash(0).unwrap();
        store.purge(0).unwrap();
        assert!(!dir.join(TRASH_DIR).join("a.md").exists());
        assert!(store.trash.is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reload_path_ignores_tmp_and_tracks_changes() {
        let dir = temp_dir();
        let mut store = load(&dir);
        assert_eq!(store.reload_path(&dir.join(".x.md.tmp-1")), Reload::Ignored);
        assert_eq!(
            store.reload_path(&dir.join(".git").join("x")),
            Reload::Ignored
        );
        assert_eq!(store.reload_path(&dir.join("sub")), Reload::Rescan);
        let p = dir.join("n.md");
        fs::write(&p, "# N\n").unwrap();
        assert_eq!(store.reload_path(&p), Reload::Added);
        assert_eq!(store.reload_path(&p), Reload::Ignored);
        fs::remove_file(&p).unwrap();
        assert_eq!(store.reload_path(&p), Reload::Removed);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn trash_mirrors_relative_path() {
        let dir = temp_dir();
        let nested = dir.join("a").join("b");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("x.md"), "# X\n").unwrap();
        let mut store = load(&dir);
        assert_eq!(store.folders, vec![dir.join("a"), nested.clone()]);
        store.trash(0).unwrap();
        let trashed = dir.join(TRASH_DIR).join("a").join("b").join("x.md");
        assert!(trashed.exists());
        assert_eq!(store.trash[0].path, trashed);
        fs::remove_dir_all(&nested).unwrap();
        store.restore(0).unwrap();
        assert!(nested.join("x.md").exists());
        assert_eq!(store.tasks[0].path, nested.join("x.md"));
        assert!(store.folders.contains(&nested));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn delete_folder_moves_tasks_to_trash() {
        let dir = temp_dir();
        let mut store = load(&dir);
        let work = store.create_folder(&dir, "work").unwrap();
        let empty = store.create_folder(&work, "empty").unwrap();
        assert!(store.create_folder(&dir, ".hidden").is_err());
        fs::write(work.join("p.md"), "# P\n").unwrap();
        assert_eq!(store.reload_path(&work.join("p.md")), Reload::Added);

        store.delete_folder(&empty).unwrap();
        assert!(!empty.exists());
        assert_eq!(store.folders, vec![work.clone()]);

        store.delete_folder(&work).unwrap();
        assert!(!work.exists());
        assert!(dir.join(TRASH_DIR).join("work").join("p.md").exists());
        assert!(store.tasks.is_empty());
        assert_eq!(
            store.trash[0].path,
            dir.join(TRASH_DIR).join("work").join("p.md")
        );
        assert!(store.folders.is_empty());

        store.restore(0).unwrap();
        assert!(work.join("p.md").exists());
        assert_eq!(store.folders, vec![work]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn move_task_updates_root_and_path() {
        let a = temp_dir();
        let b = temp_dir();
        fs::write(a.join("n.md"), "# N\n").unwrap();
        let mut store = Store::load(&[a.clone(), b.clone()]).unwrap();
        assert_eq!(store.tasks[0].root, 0);
        assert!(store.move_task(0, &a).is_err());
        store.move_task(0, &b).unwrap();
        assert_eq!(store.tasks[0].root, 1);
        assert_eq!(store.tasks[0].path, b.join("n.md"));
        assert!(b.join("n.md").exists() && !a.join("n.md").exists());
        assert_eq!(store.classify(&b.join("n.md")), Some((1, false)));
        assert_eq!(
            store.classify(&b.join(TRASH_DIR).join("n.md")),
            Some((1, true))
        );
        assert_eq!(store.classify(&b.join(TRASH_DIR).join(".x")), None);
        fs::remove_dir_all(&a).unwrap();
        fs::remove_dir_all(&b).unwrap();
    }

    #[test]
    fn rename_folder_rewrites_paths() {
        let dir = temp_dir();
        let mut store = load(&dir);
        let work = store.create_folder(&dir, "work").unwrap();
        let sub = store.create_folder(&work, "sub").unwrap();
        fs::write(sub.join("n.md"), "# N\n").unwrap();
        store.reload_path(&sub.join("n.md"));
        let new = store.rename_folder(&work, "mtg").unwrap();
        assert_eq!(new, dir.join("mtg"));
        assert_eq!(store.tasks[0].path, new.join("sub").join("n.md"));
        assert_eq!(store.folders, vec![new.clone(), new.join("sub")]);
        assert!(new.join("sub").join("n.md").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sync_artefacts_are_skipped_but_conflict_copies_are_tasks() {
        let dir = temp_dir();
        for d in [".stfolder", ".git", ".stversions"] {
            fs::create_dir(dir.join(d)).unwrap();
        }
        fs::write(dir.join("plan.md"), "# Plan\n").unwrap();
        fs::write(
            dir.join("plan.sync-conflict-20260922-101010-ABC.md"),
            "# Other\n",
        )
        .unwrap();
        fs::write(dir.join(".plan.md.icloud"), "").unwrap();
        fs::write(dir.join("~syncthing~plan.md.tmp"), "x").unwrap();
        let store = load(&dir);
        let mut titles: Vec<&str> = store.tasks.iter().map(|n| n.title.as_str()).collect();
        titles.sort();
        assert_eq!(titles, ["Other", "Plan"]);
        assert!(store.folders.is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn repo_meta_markdown_is_not_loaded_as_tasks() {
        let dir = temp_dir();
        fs::write(dir.join("README.md"), "# Vault docs\n").unwrap();
        fs::write(dir.join("CHANGELOG.md"), "# Changes\n").unwrap();
        fs::write(dir.join("real-task.md"), "# Real task\n").unwrap();
        let store = load(&dir);
        assert_eq!(store.tasks.len(), 1);
        assert_eq!(store.tasks[0].title, "Real task");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn set_meta_updates_frontmatter_and_saves() {
        let dir = temp_dir();
        let mut store = load(&dir);
        let i = store.create(&dir, "# Groceries\n").unwrap();
        store
            .set_meta(i, |m| {
                m.done = true;
                m.priority = Some(task::Priority::High);
            })
            .unwrap();
        assert!(store.tasks[i].done);
        assert_eq!(store.tasks[i].priority, Some(task::Priority::High));
        let on_disk = fs::read_to_string(&store.tasks[i].path).unwrap();
        assert!(on_disk.contains("done = true"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn create_names_the_file_after_the_title() {
        let dir = temp_dir();
        let mut store = load(&dir);
        let i = store.create(&dir, "# Groceries\n").unwrap();
        assert_eq!(store.tasks[i].path, dir.join("groceries.md"));
        assert_eq!(
            store.task_id(&store.tasks[i]),
            format!("{}/groceries", store.roots[0].name)
        );
        let i = store.create(&dir, "# ").unwrap();
        assert_eq!(store.tasks[i].path, dir.join("untitled.md"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn backfill_ids_keeps_the_body_and_is_stable() {
        let dir = temp_dir();
        fs::write(dir.join("keep.md"), "# Keep me\n\nnotes stay\n").unwrap();
        let mut store = load(&dir);
        assert!(store.tasks[0].id.is_empty());
        assert_eq!(store.backfill_ids().unwrap(), 1);
        let text = fs::read_to_string(dir.join("keep.md")).unwrap();
        assert!(text.contains("Keep me"));
        assert!(text.contains("notes stay"));
        assert!(text.contains("id = "));
        let id = store.tasks[0].id.clone();
        assert!(!id.is_empty());
        assert_eq!(store.backfill_ids().unwrap(), 0);
        assert_eq!(store.tasks[0].id, id);
        fs::remove_dir_all(&dir).unwrap();
    }
}
