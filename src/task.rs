use std::path::PathBuf;
use std::time::SystemTime;

use std::sync::atomic::{AtomicU64, Ordering};

use chrono::{NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};

/// Stable id for a task file. Time plus a process counter, so a batch created in one
/// instant still gets distinct ids. Persisted in frontmatter; empty until assigned.
pub fn new_id() -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    let t = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    format!("{t:x}{n:x}")
}

/// Task priority, lowest to highest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Low,
    Medium,
    High,
}

impl Priority {
    pub fn parse(s: &str) -> Option<Priority> {
        match s.trim().to_lowercase().as_str() {
            "low" | "l" => Some(Priority::Low),
            "medium" | "med" | "m" => Some(Priority::Medium),
            "high" | "h" => Some(Priority::High),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Priority::Low => "low",
            Priority::Medium => "medium",
            Priority::High => "high",
        }
    }

    /// Single glyph shown in the task list.
    pub fn glyph(self) -> &'static str {
        match self {
            Priority::Low => "▾",
            Priority::Medium => "▸",
            Priority::High => "▴",
        }
    }
}

/// How a task repeats once completed. Applying the recurrence (advancing `due` and clearing
/// `done`) is done by the caller; this only names the interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recur {
    Daily,
    Weekly,
    Monthly,
}

impl Recur {
    pub fn parse(s: &str) -> Option<Recur> {
        match s.trim().to_lowercase().as_str() {
            "daily" | "day" => Some(Recur::Daily),
            "weekly" | "week" => Some(Recur::Weekly),
            "monthly" | "month" => Some(Recur::Monthly),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Recur::Daily => "daily",
            Recur::Weekly => "weekly",
            Recur::Monthly => "monthly",
        }
    }

    /// Next occurrence of `due` once the current one is completed.
    pub fn advance(self, due: NaiveDate) -> NaiveDate {
        match self {
            Recur::Daily => due.succ_opt().unwrap_or(due),
            Recur::Weekly => due + chrono::Duration::days(7),
            Recur::Monthly => {
                let (y, m) = (due.year(), due.month());
                let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
                // Clamp to the last valid day of the target month (Jan 31 → Feb 28/29).
                (1..=due.day())
                    .rev()
                    .find_map(|day| NaiveDate::from_ymd_opt(ny, nm, day))
                    .unwrap_or(due)
            }
        }
    }
}

use chrono::Datelike;

/// Where a task's due date/time sits relative to `today`/`now`; `None` (no row returned) when
/// the task has no due date or is already done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DueStatus {
    Overdue,
    DueToday,
    Upcoming,
}

/// Structured task metadata, parsed out of a leading `+++ ... +++` TOML block. Every field is
/// optional: a task with none of them is a bare title and round-trips with no frontmatter at all.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Meta {
    pub due: Option<NaiveDate>,
    pub time: Option<NaiveTime>,
    pub priority: Option<Priority>,
    pub done: bool,
    pub recur: Option<Recur>,
    /// Empty until [`new_id`] (or a migration) assigns one.
    pub id: String,
    /// Unix seconds, UTC. Set when the task is marked complete; cleared on reopen.
    pub completed_at: Option<i64>,
    /// Unix seconds, UTC. File birth time is the fallback when this is absent.
    pub created_at: Option<i64>,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct RawMeta {
    #[serde(skip_serializing_if = "Option::is_none")]
    due: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    priority: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    done: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    recur: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    completed: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    created: Option<i64>,
}

fn parse_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok()
}

/// `HH:MM`, `HH:MM:SS`, bare hour `17`, or 12-hour forms like `5pm` / `5:30pm`.
pub fn parse_time(s: &str) -> Option<NaiveTime> {
    let s = s.trim().to_lowercase();
    if s.is_empty() {
        return None;
    }
    if let Ok(t) = NaiveTime::parse_from_str(&s, "%H:%M:%S") {
        return Some(t);
    }
    if let Ok(t) = NaiveTime::parse_from_str(&s, "%H:%M") {
        return Some(t);
    }
    if let Ok(h) = s.parse::<u32>()
        && h < 24
    {
        return NaiveTime::from_hms_opt(h, 0, 0);
    }
    let (digits, am) = if let Some(rest) = s.strip_suffix("am") {
        (rest.trim(), Some(true))
    } else if let Some(rest) = s.strip_suffix("pm") {
        (rest.trim(), Some(false))
    } else {
        (s.as_str(), None)
    };
    let am = am?;
    let (h, m) = if let Some((hs, ms)) = digits.split_once(':') {
        (hs.parse::<u32>().ok()?, ms.parse::<u32>().ok()?)
    } else {
        (digits.parse::<u32>().ok()?, 0)
    };
    if !(1..=12).contains(&h) || m >= 60 {
        return None;
    }
    let hour = match (h, am) {
        (12, true) => 0,
        (12, false) => 12,
        (h, true) => h,
        (h, false) => h + 12,
    };
    NaiveTime::from_hms_opt(hour, m, 0)
}

/// `YYYY-MM-DD`, `today`, `tomorrow`, `+Nd`/`+Nw`, `next week`/`next month`, or a weekday
/// name (the next occurrence, strictly after `today`). Case-insensitive; `None` when nothing
/// matches.
pub fn parse_relaxed_date(s: &str, today: NaiveDate) -> Option<NaiveDate> {
    let s = s.trim().to_lowercase();
    if let Some(d) = parse_date(&s) {
        return Some(d);
    }
    match s.as_str() {
        "today" => return Some(today),
        "tomorrow" | "tmrw" => return today.succ_opt(),
        "next week" => return Some(today + chrono::Duration::days(7)),
        "next month" => return Some(Recur::Monthly.advance(today)),
        _ => {}
    }
    if let Some(rest) = s.strip_prefix('+') {
        let rest = rest.trim();
        if let Some(n) = rest.strip_suffix('d').and_then(|n| n.parse::<i64>().ok()) {
            return Some(today + chrono::Duration::days(n));
        }
        if let Some(n) = rest.strip_suffix('w').and_then(|n| n.parse::<i64>().ok()) {
            return Some(today + chrono::Duration::days(n * 7));
        }
    }
    const WEEKDAYS: [(&str, chrono::Weekday); 14] = [
        ("monday", chrono::Weekday::Mon),
        ("mon", chrono::Weekday::Mon),
        ("tuesday", chrono::Weekday::Tue),
        ("tue", chrono::Weekday::Tue),
        ("wednesday", chrono::Weekday::Wed),
        ("wed", chrono::Weekday::Wed),
        ("thursday", chrono::Weekday::Thu),
        ("thu", chrono::Weekday::Thu),
        ("friday", chrono::Weekday::Fri),
        ("fri", chrono::Weekday::Fri),
        ("saturday", chrono::Weekday::Sat),
        ("sat", chrono::Weekday::Sat),
        ("sunday", chrono::Weekday::Sun),
        ("sun", chrono::Weekday::Sun),
    ];
    let (_, wanted) = WEEKDAYS.iter().find(|(name, _)| *name == s)?;
    let mut d = today.succ_opt()?;
    while d.weekday() != *wanted {
        d = d.succ_opt()?;
    }
    Some(d)
}

/// Schedule fields stripped from a quick-add title.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QuickAdd {
    pub title: String,
    pub due: Option<NaiveDate>,
    pub time: Option<NaiveTime>,
    pub priority: Option<Priority>,
    pub recur: Option<Recur>,
}

/// Pull trailing schedule tokens out of `title` (`friday`, `5pm`, `high`, `weekly`, `+3d`,
/// `next week`, …). Only the suffix is considered so titles like `Weekly plan` stay intact.
/// Later (righter) tokens win for each field.
pub fn parse_quick_add(title: &str, today: NaiveDate) -> QuickAdd {
    let tokens: Vec<&str> = title.split_whitespace().collect();
    let mut due = None;
    let mut time = None;
    let mut priority = None;
    let mut recur = None;
    let mut end = tokens.len();
    while end > 0 {
        if end >= 2 {
            let two = format!(
                "{} {}",
                tokens[end - 2].to_lowercase(),
                tokens[end - 1].to_lowercase()
            );
            if let Some(d) = parse_relaxed_date(&two, today) {
                due = Some(d);
                end -= 2;
                continue;
            }
        }
        let lower = tokens[end - 1].to_lowercase();
        if let Some(d) = parse_relaxed_date(&lower, today) {
            due = Some(d);
            end -= 1;
            continue;
        }
        if let Some(t) = parse_time(&lower) {
            // Bare numbers stay in the title ("buy 2 milk"); require : or am/pm.
            if !lower.chars().all(|c| c.is_ascii_digit()) {
                time = Some(t);
                end -= 1;
                continue;
            }
        }
        if matches!(lower.as_str(), "low" | "medium" | "med" | "high")
            && let Some(p) = Priority::parse(&lower)
        {
            priority = Some(p);
            end -= 1;
            continue;
        }
        if matches!(lower.as_str(), "daily" | "weekly" | "monthly")
            && let Some(r) = Recur::parse(&lower)
        {
            recur = Some(r);
            end -= 1;
            continue;
        }
        break;
    }
    let mut out = QuickAdd {
        title: tokens[..end].join(" "),
        due,
        time,
        priority,
        recur,
    };
    if out.recur.is_some() && out.due.is_none() {
        out.due = Some(today);
    }
    out
}

impl Meta {
    fn from_raw(r: &RawMeta) -> Meta {
        Meta {
            due: r.due.as_deref().and_then(parse_date),
            time: r.time.as_deref().and_then(parse_time),
            priority: r.priority.as_deref().and_then(Priority::parse),
            done: r.done,
            recur: r.recur.as_deref().and_then(Recur::parse),
            id: r.id.clone().unwrap_or_default(),
            completed_at: r.completed,
            created_at: r.created,
        }
    }

    fn to_raw(&self) -> RawMeta {
        RawMeta {
            due: self.due.map(|d| d.format("%Y-%m-%d").to_string()),
            time: self.time.map(|t| t.format("%H:%M").to_string()),
            priority: self.priority.map(|p| p.as_str().to_string()),
            done: self.done,
            recur: self.recur.map(|r| r.as_str().to_string()),
            id: (!self.id.is_empty()).then(|| self.id.clone()),
            completed: self.completed_at,
            created: self.created_at,
        }
    }

    /// If recurrence is set without a due date, default due to `today`.
    pub fn ensure_due_for_recur(&mut self, today: NaiveDate) {
        if self.recur.is_some() && self.due.is_none() {
            self.due = Some(today);
        }
    }

    /// Mark complete, or advance a recurring task's due date and keep it open.
    /// Returns `true` when the due date was advanced instead of marking done.
    pub fn apply_complete(&mut self) -> bool {
        match (self.recur, self.due) {
            (Some(r), Some(d)) => {
                self.due = Some(r.advance(d));
                self.done = false;
                self.completed_at = None;
                true
            }
            _ => {
                self.done = true;
                if self.completed_at.is_none() {
                    self.completed_at = Some(chrono::Utc::now().timestamp());
                }
                false
            }
        }
    }

    /// Clear done state and completion timestamp.
    pub fn apply_reopen(&mut self) {
        self.done = false;
        self.completed_at = None;
    }

    /// Advance an open recurring task until `due >= today`. Returns how many steps were taken.
    pub fn catch_up_recurring(&mut self, today: NaiveDate) -> u32 {
        if self.done {
            return 0;
        }
        let Some(r) = self.recur else {
            return 0;
        };
        let mut n = 0u32;
        while let Some(d) = self.due {
            if d >= today {
                break;
            }
            self.due = Some(r.advance(d));
            n += 1;
            if n >= 366 {
                break;
            }
        }
        n
    }
}

/// Splits `text` into its frontmatter (defaulted when absent or unparsable) and body.
fn split_frontmatter(text: &str) -> (Meta, &str) {
    let Some(rest) = text.strip_prefix("+++\n") else {
        return (Meta::default(), text);
    };
    let Some(idx) = rest.find("\n+++") else {
        return (Meta::default(), text);
    };
    let toml_src = &rest[..idx];
    let raw: RawMeta = toml::from_str(toml_src).unwrap_or_default();
    let after = &rest[idx + 4..];
    // `compose` separates the closing `+++` from the body with one blank line; strip the
    // `+++` line's own newline and that blank line, but no more (a body may start with its
    // own blank lines, which stay intact).
    let body = after.strip_prefix('\n').unwrap_or(after);
    let body = body.strip_prefix('\n').unwrap_or(body);
    (Meta::from_raw(&raw), body)
}

/// Reject unusable frontmatter before a write. Loading stays lenient so older files still open.
pub fn validate_task_text(text: &str) -> anyhow::Result<()> {
    let Some(rest) = text.strip_prefix("+++\n") else {
        return Ok(());
    };
    let Some(idx) = rest.find("\n+++") else {
        anyhow::bail!("frontmatter is missing a closing +++");
    };
    let raw: RawMeta =
        toml::from_str(&rest[..idx]).map_err(|e| anyhow::anyhow!("invalid frontmatter: {e}"))?;
    if let Some(d) = raw.due.as_deref()
        && parse_date(d).is_none()
    {
        anyhow::bail!("invalid due date {d:?} (use YYYY-MM-DD)");
    }
    if let Some(t) = raw.time.as_deref()
        && parse_time(t).is_none()
    {
        anyhow::bail!("invalid time {t:?} (use HH:MM)");
    }
    if let Some(p) = raw.priority.as_deref()
        && Priority::parse(p).is_none()
    {
        anyhow::bail!("invalid priority {p:?} (use low, medium, or high)");
    }
    if let Some(r) = raw.recur.as_deref()
        && Recur::parse(r).is_none()
    {
        anyhow::bail!("invalid recurrence {r:?} (use daily, weekly, or monthly)");
    }
    if raw.time.is_some() && raw.due.is_none() {
        anyhow::bail!("a time requires a due date");
    }
    Ok(())
}

/// Recomposes `meta` and `body` into file text; a default `meta` produces the bare body with
/// no frontmatter block at all.
pub fn compose(meta: &Meta, body: &str) -> String {
    let raw = meta.to_raw();
    if raw == RawMeta::default() {
        return body.to_string();
    }
    let toml_src = toml::to_string(&raw).unwrap_or_default();
    format!("+++\n{toml_src}+++\n\n{body}")
}

/// One task: metadata plus a Markdown body (title + optional free-text description/subtasks).
#[derive(Debug, Clone)]
pub struct Task {
    /// Index of the root folder this task lives under (`Store::roots`).
    pub root: usize,
    /// Absolute path of the file on disk.
    pub path: PathBuf,
    /// Full file text as loaded/saved, frontmatter included.
    pub text: String,
    pub title: String,
    /// Full tag paths (`work/project`), lowercase, deduped, sorted.
    pub tags: Vec<String>,
    pub due: Option<NaiveDate>,
    pub time: Option<NaiveTime>,
    pub priority: Option<Priority>,
    pub done: bool,
    pub recur: Option<Recur>,
    pub id: String,
    pub completed_at: Option<i64>,
    pub created_at: Option<i64>,
    /// Filesystem mtime after the last load/save.
    pub modified: SystemTime,
    /// Filesystem birth time; falls back to `modified` where unsupported.
    pub created: SystemTime,
}

impl Task {
    pub fn from_text(
        root: usize,
        path: PathBuf,
        text: String,
        modified: SystemTime,
        created: SystemTime,
    ) -> Self {
        let (meta, body) = split_frontmatter(&text);
        Self {
            title: title_of(body),
            tags: tags_of(body),
            due: meta.due,
            time: meta.time,
            priority: meta.priority,
            done: meta.done,
            recur: meta.recur,
            id: meta.id,
            completed_at: meta.completed_at,
            created_at: meta.created_at,
            root,
            path,
            text,
            modified,
            created,
        }
    }

    pub fn meta(&self) -> Meta {
        Meta {
            due: self.due,
            time: self.time,
            priority: self.priority,
            done: self.done,
            recur: self.recur,
            id: self.id.clone(),
            completed_at: self.completed_at,
            created_at: self.created_at,
        }
    }

    pub fn body(&self) -> &str {
        body_of(&self.text)
    }

    /// Recompose this task's metadata with a new Markdown body (title + notes).
    pub fn with_body(&self, body: &str) -> String {
        compose(&self.meta(), body)
    }

    /// `text` with `meta` applied in place of the current frontmatter (the body is untouched).
    pub fn with_meta(&self, meta: &Meta) -> String {
        compose(meta, self.body())
    }

    /// Text after the title line. A single leading blank line (the `# title` separator) is
    /// dropped; the rest, including tags and blank lines, is kept.
    pub fn description(&self) -> String {
        description_of(self.body())
    }

    /// First non-empty line after the title, with leading markdown markers stripped.
    pub fn preview(&self) -> String {
        // Skip the title line (the first line with content after `#`s are stripped);
        // a bare `# ` above it is not content and is skipped too.
        let body = self.body();
        let mut lines = body
            .lines()
            .filter(|l| !l.trim().trim_start_matches('#').trim().is_empty());
        lines.next();
        lines.next().map(strip_markers).unwrap_or_default()
    }

    /// Where this task's due date/time sits relative to local `today`/`now`. `None` when it
    /// has no due date or is already done.
    ///
    /// A date-only task stays in Today for the whole local calendar day and becomes overdue
    /// only once that date has passed. A time on today becomes overdue once `now` is past it.
    pub fn due_status(&self, today: NaiveDate, now: NaiveTime) -> Option<DueStatus> {
        if self.done {
            return None;
        }
        let due = self.due?;
        if due < today {
            return Some(DueStatus::Overdue);
        }
        if due > today {
            return Some(DueStatus::Upcoming);
        }
        match self.time {
            Some(t) if t < now => Some(DueStatus::Overdue),
            _ => Some(DueStatus::DueToday),
        }
    }
}

/// Strip leading block markers (`#`, `-`, `*`, `>`, `[ ]`) that are followed by whitespace,
/// so `#tag` at line start survives while `# Heading` / `- item` lose their prefix.
fn strip_markers(line: &str) -> String {
    let mut s = line.trim();
    loop {
        let before = s;
        let marker_len = s
            .chars()
            .take_while(|c| matches!(c, '#' | '-' | '*' | '>'))
            .count();
        if marker_len > 0 && s[marker_len..].starts_with(char::is_whitespace) {
            s = s[marker_len..].trim_start();
        }
        if let Some(rest) = s.strip_prefix("[ ]").or_else(|| s.strip_prefix("[x]")) {
            s = rest.trim_start();
        }
        if s == before {
            break;
        }
    }
    s.to_string()
}

/// `title_of`, but on full file text: frontmatter (if any) is stripped first so a scheduled
/// task's `+++` block is never mistaken for the title.
pub fn title_of_text(text: &str) -> String {
    title_of(body_of(text))
}

/// File text with the `+++` frontmatter block removed.
pub fn body_of(text: &str) -> &str {
    split_frontmatter(text).1
}

/// Human-readable task view: title, fields, then notes. Never includes the internal hex id.
pub fn format_task(task: &Task, folder: &str) -> String {
    let mut lines = vec![task.title.clone()];
    lines.push(format!(
        "status: {}",
        if task.done { "done" } else { "open" }
    ));
    if !folder.is_empty() {
        lines.push(format!("folder: {folder}"));
    }
    if let Some(due) = task.due {
        let mut due = format!("due: {}", due.format("%Y-%m-%d"));
        if let Some(t) = task.time {
            due.push(' ');
            due.push_str(&t.format("%H:%M").to_string());
        }
        lines.push(due);
    }
    if let Some(p) = task.priority {
        lines.push(format!("priority: {}", p.as_str()));
    }
    if let Some(r) = task.recur {
        lines.push(format!("repeats: {}", r.as_str()));
    }
    if !task.tags.is_empty() {
        lines.push(format!("tags: {}", task.tags.join(", ")));
    }
    let desc = task.description();
    if !desc.is_empty() {
        lines.push(String::new());
        lines.push(desc.trim_end().to_string());
    }
    lines.push(String::new());
    lines.join("\n")
}

/// First line with content once heading markers are stripped (so `# ` alone is skipped
/// and the text below becomes the title). Nothing → `Untitled`.
/// Body text after the first title line. See [`Task::description`].
pub fn description_of(body: &str) -> String {
    let mut seen_title = false;
    let mut out = Vec::new();
    for line in body.lines() {
        if !seen_title {
            let stripped = line.trim().trim_start_matches('#').trim();
            if stripped.is_empty() {
                continue;
            }
            seen_title = true;
            continue;
        }
        out.push(line);
    }
    let joined = out.join("\n");
    joined.strip_prefix('\n').unwrap_or(&joined).to_string()
}

/// `# title` plus an optional description. A name-only task is a single heading line.
pub fn body_from(title: &str, description: &str) -> String {
    let title = title.trim();
    let description = description.trim_end_matches('\n');
    if description.is_empty() {
        format!("# {title}\n")
    } else {
        format!("# {title}\n\n{description}\n")
    }
}

/// One task name per nonempty line. Surrounding whitespace is trimmed; the words are kept.
pub fn batch_names(text: &str) -> Vec<String> {
    text.lines()
        .map(|l| l.trim_end_matches('\r').trim())
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

/// One candidate task extracted from an ingest text file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngestLine {
    pub title: String,
    /// From a checked markdown checkbox (`[x]` / `[X]`).
    pub done: bool,
    /// Nearest preceding markdown heading, if any (for a `#tag` hint).
    pub section: Option<String>,
}

/// True for common image extensions (routed through OCR in `ingest` when enabled).
pub fn is_image_path(path: &std::path::Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "heic"
        )
    })
}

/// Strip a leading list/checkbox marker. Returns `(title, checked)`.
fn strip_task_marker(line: &str) -> Option<(String, bool)> {
    let s = line.trim();
    if s.is_empty() {
        return None;
    }
    let rest = if let Some(r) = s.strip_prefix("- ") {
        r
    } else if let Some(r) = s.strip_prefix("* ") {
        r
    } else if let Some(r) = s.strip_prefix("+ ") {
        r
    } else if matches!(s.as_bytes().first(), Some(b'-' | b'*' | b'+')) {
        s[1..].trim_start()
    } else if let Some((num, rest)) = s.split_once('.') {
        if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
            rest.trim_start()
        } else {
            return None;
        }
    } else {
        return None;
    };
    let rest = rest.trim_start();
    if let Some(after_bracket) = rest.strip_prefix('[') {
        let (mark, after) = after_bracket.split_once(']')?;
        let mark = mark.trim();
        let done = matches!(mark, "x" | "X");
        if !(mark.is_empty() || done) {
            return None;
        }
        let title = after.trim().to_string();
        if title.is_empty() {
            return None;
        }
        return Some((title, done));
    }
    let title = rest.trim().to_string();
    if title.is_empty() {
        return None;
    }
    Some((title, false))
}

fn heading_title(line: &str) -> Option<String> {
    let s = line.trim();
    if !s.starts_with('#') {
        return None;
    }
    let title = s.trim_start_matches('#').trim();
    if title.is_empty() {
        return None;
    }
    Some(title.to_string())
}

/// Extract checklist / bullet / numbered lines from `text`. If the file has any of those,
/// only they are returned; otherwise each nonempty non-heading line becomes a task.
/// Code fences, `+++` frontmatter, and blank lines are skipped. Does not split freeform
/// paragraphs.
pub fn parse_ingest_text(text: &str) -> Vec<IngestLine> {
    let mut structured = Vec::new();
    let mut plain = Vec::new();
    let mut section: Option<String> = None;
    let mut in_fence = false;
    let mut in_frontmatter = false;
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed == "+++" {
            in_frontmatter = !in_frontmatter;
            continue;
        }
        if in_frontmatter {
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence || trimmed.is_empty() {
            continue;
        }
        if let Some(h) = heading_title(trimmed) {
            section = Some(h);
            continue;
        }
        if let Some((title, done)) = strip_task_marker(trimmed) {
            structured.push(IngestLine {
                title,
                done,
                section: section.clone(),
            });
            continue;
        }
        // Skip markdown rules and quote-only noise.
        if trimmed.chars().all(|c| matches!(c, '-' | '_' | '*' | ' ')) && trimmed.len() >= 3 {
            continue;
        }
        plain.push(IngestLine {
            title: trimmed.to_string(),
            done: false,
            section: section.clone(),
        });
    }
    if structured.is_empty() {
        plain
    } else {
        structured
    }
}

pub fn title_of(text: &str) -> String {
    let title = text
        .lines()
        .map(|l| l.trim().trim_start_matches('#').trim())
        .find(|l| !l.is_empty())
        .unwrap_or("");
    if title.is_empty() {
        "Untitled".to_string()
    } else {
        title.to_string()
    }
}

/// Lowercase filename stem: runs of non-alphanumerics collapse to `-`, trimmed, ≤80 chars.
pub fn slug_of(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut pending_dash = false;
    for c in title.chars() {
        if c.is_alphanumeric() {
            if pending_dash && !out.is_empty() {
                out.push('-');
            }
            pending_dash = false;
            out.extend(c.to_lowercase());
        } else {
            pending_dash = true;
        }
    }
    if out.chars().count() > 80 {
        let cut = out
            .char_indices()
            .nth(80)
            .map(|(i, _)| i)
            .unwrap_or(out.len());
        out.truncate(cut);
        while out.ends_with('-') {
            out.pop();
        }
    }
    if out.is_empty() {
        "untitled".to_string()
    } else {
        out
    }
}

pub fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '/')
}

/// Inline `#a/b/c` tags outside fenced code blocks; lowercase, deduped, sorted.
pub fn tags_of(text: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    let mut in_fence = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let mut prev_ok = true; // start of line counts as whitespace
        let mut iter = line.char_indices().peekable();
        while let Some((i, c)) = iter.next() {
            if c == '#' && prev_ok {
                let body: String = line[i + 1..]
                    .chars()
                    .take_while(|&c| is_tag_char(c))
                    .collect();
                let body = body.trim_end_matches(['/', '-']);
                if !body.is_empty() && !body.chars().all(|c| c.is_ascii_digit()) {
                    let tag = body.to_lowercase();
                    if !tags.contains(&tag) {
                        tags.push(tag);
                    }
                }
                // skip the consumed body
                let skip = body.chars().count();
                for _ in 0..skip {
                    iter.next();
                }
                prev_ok = false;
                continue;
            }
            prev_ok = c.is_whitespace();
        }
    }
    tags.sort();
    tags
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_strips_heading_markers() {
        assert_eq!(title_of("# Sprint plan\nbody"), "Sprint plan");
        assert_eq!(title_of("\n\n  ## Two  \n"), "Two");
        assert_eq!(title_of(""), "Untitled");
        assert_eq!(title_of("#\n"), "Untitled");
    }

    #[test]
    fn slug_normalizes() {
        assert_eq!(slug_of("Sprint plan"), "sprint-plan");
        assert_eq!(slug_of("  Hello,   World! "), "hello-world");
        assert_eq!(slug_of("Привет мир"), "привет-мир");
        assert_eq!(slug_of("!!!"), "untitled");
        let long = "a".repeat(100);
        assert_eq!(slug_of(&long).chars().count(), 80);
    }

    #[test]
    fn tags_nested_and_case() {
        assert_eq!(
            tags_of("# Title\nbody #work/proj and #Work"),
            vec!["work", "work/proj"]
        );
    }

    #[test]
    fn tags_reject_numeric_heading_and_inline_hash() {
        assert_eq!(tags_of("#123 no"), Vec::<String>::new());
        assert_eq!(tags_of("# Heading"), Vec::<String>::new());
        assert_eq!(tags_of("a#b"), Vec::<String>::new());
    }

    #[test]
    fn tags_skip_fenced_blocks() {
        assert_eq!(tags_of("```\n#x\n```\n"), Vec::<String>::new());
        assert_eq!(tags_of("```\n#x\n```\n#y"), vec!["y"]);
    }

    #[test]
    fn tags_unicode_and_trailing_punct() {
        assert_eq!(tags_of("#дом/кухня."), vec!["дом/кухня"]);
        assert_eq!(tags_of("#a/ #b-"), vec!["a", "b"]);
    }

    #[test]
    fn title_falls_through_bare_heading_marker() {
        assert_eq!(title_of("# \n\nfirst line\nsecond"), "first line");
        let t = SystemTime::UNIX_EPOCH;
        let n = Task::from_text(0, "/x.md".into(), "# \n\nfirst line\nsecond\n".into(), t, t);
        assert_eq!(n.preview(), "second");
    }

    #[test]
    fn preview_strips_markers() {
        let t = SystemTime::UNIX_EPOCH;
        let n = Task::from_text(0, "/x.md".into(), "# T\n\n- [ ] milk\n".into(), t, t);
        assert_eq!(n.preview(), "milk");
        let n = Task::from_text(0, "/x.md".into(), "# T\n#work/x done\n".into(), t, t);
        assert_eq!(n.preview(), "#work/x done");
    }

    #[test]
    fn plain_task_round_trips_with_no_frontmatter() {
        let text = compose(&Meta::default(), "# Buy milk\n");
        assert_eq!(text, "# Buy milk\n");
        let t = SystemTime::UNIX_EPOCH;
        let task = Task::from_text(0, "/x.md".into(), text, t, t);
        assert_eq!(task.title, "Buy milk");
        assert_eq!(task.due, None);
        assert!(!task.done);
    }

    #[test]
    fn frontmatter_round_trips_metadata() {
        let meta = Meta {
            due: NaiveDate::from_ymd_opt(2026, 11, 2),
            time: NaiveTime::from_hms_opt(19, 30, 0),
            priority: Some(Priority::High),
            done: false,
            recur: Some(Recur::Weekly),
            ..Meta::default()
        };
        let text = compose(&meta, "# Water the plants\n\nFront porch too.\n");
        assert!(text.starts_with("+++\n"));
        let t = SystemTime::UNIX_EPOCH;
        let task = Task::from_text(0, "/x.md".into(), text, t, t);
        assert_eq!(task.title, "Water the plants");
        assert_eq!(task.due, meta.due);
        assert_eq!(task.time, meta.time);
        assert_eq!(task.priority, Some(Priority::High));
        assert_eq!(task.recur, Some(Recur::Weekly));
        assert_eq!(task.body(), "# Water the plants\n\nFront porch too.\n");
        let shown = format_task(&task, "home");
        assert!(shown.starts_with("Water the plants\n"));
        assert!(shown.contains("priority: high"));
        assert!(shown.contains("due: 2026-11-02 19:30"));
        assert!(!shown.contains("id ="));
    }

    #[test]
    fn validate_task_text_rejects_bad_frontmatter() {
        assert!(validate_task_text("# Bare\n").is_ok());
        assert!(validate_task_text("+++\ndue = \"2026-11-02\"\n+++\n\n# T\n").is_ok());
        let err = validate_task_text("+++\ndue = \"friday\"\n+++\n\n# T\n")
            .unwrap_err()
            .to_string();
        assert!(err.contains("invalid due date"), "{err}");
        let err = validate_task_text("+++\ntime = \"19:30\"\n+++\n\n# T\n")
            .unwrap_err()
            .to_string();
        assert!(err.contains("requires a due date"), "{err}");
        let err = validate_task_text("+++\npriority = \"urgent\"\n+++\n\n# T\n")
            .unwrap_err()
            .to_string();
        assert!(err.contains("invalid priority"), "{err}");
        assert!(validate_task_text("+++\ndue = \"2026-11-02\"\n").is_err());
    }

    #[test]
    fn monthly_advance_clamps_short_months() {
        let jan31 = NaiveDate::from_ymd_opt(2026, 1, 31).unwrap();
        assert_eq!(
            Recur::Monthly.advance(jan31),
            NaiveDate::from_ymd_opt(2026, 2, 28).unwrap()
        );
        let jan31_leap = NaiveDate::from_ymd_opt(2024, 1, 31).unwrap();
        assert_eq!(
            Recur::Monthly.advance(jan31_leap),
            NaiveDate::from_ymd_opt(2024, 2, 29).unwrap()
        );
    }

    #[test]
    fn apply_complete_advances_recurring() {
        let mut m = Meta {
            due: NaiveDate::from_ymd_opt(2026, 11, 2),
            recur: Some(Recur::Weekly),
            ..Meta::default()
        };
        assert!(m.apply_complete());
        assert!(!m.done);
        assert_eq!(m.due, NaiveDate::from_ymd_opt(2026, 11, 9));
        assert!(m.completed_at.is_none());
        let mut once = Meta {
            due: NaiveDate::from_ymd_opt(2026, 11, 2),
            ..Meta::default()
        };
        assert!(!once.apply_complete());
        assert!(once.done);
        assert!(once.completed_at.is_some());
        once.apply_reopen();
        assert!(!once.done);
        assert!(once.completed_at.is_none());
    }

    #[test]
    fn parse_relaxed_dates_and_times() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 10).unwrap();
        assert_eq!(
            parse_relaxed_date("+3d", today),
            NaiveDate::from_ymd_opt(2026, 11, 13)
        );
        assert_eq!(
            parse_relaxed_date("next week", today),
            NaiveDate::from_ymd_opt(2026, 11, 17)
        );
        assert_eq!(parse_time("5pm"), NaiveTime::from_hms_opt(17, 0, 0));
        assert_eq!(parse_time("5:30pm"), NaiveTime::from_hms_opt(17, 30, 0));
        assert_eq!(parse_time("17"), NaiveTime::from_hms_opt(17, 0, 0));
    }

    #[test]
    fn parse_ingest_prefers_checklists_over_plain_lines() {
        let text = "# Errands\n\nIntro line ignored when lists exist.\n\n- [ ] Buy milk friday\n- [x] Call mom\n1. Ship box\n";
        let lines = parse_ingest_text(text);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].title, "Buy milk friday");
        assert!(!lines[0].done);
        assert_eq!(lines[0].section.as_deref(), Some("Errands"));
        assert_eq!(lines[1].title, "Call mom");
        assert!(lines[1].done);
        assert_eq!(lines[2].title, "Ship box");
        let plain = parse_ingest_text("Alpha\nBeta\n");
        assert_eq!(
            plain,
            vec![
                IngestLine {
                    title: "Alpha".into(),
                    done: false,
                    section: None,
                },
                IngestLine {
                    title: "Beta".into(),
                    done: false,
                    section: None,
                },
            ]
        );
        assert!(is_image_path(std::path::Path::new("shot.PNG")));
        assert!(!is_image_path(std::path::Path::new("list.md")));
        let with_fm = parse_ingest_text("+++\nid = \"x\"\n+++\n\n- [ ] Keep\n");
        assert_eq!(with_fm.len(), 1);
        assert_eq!(with_fm[0].title, "Keep");
    }

    #[test]
    fn parse_quick_add_strips_schedule_tokens() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 10).unwrap();
        let q = parse_quick_add("Buy milk friday 5pm high weekly", today);
        assert_eq!(q.title, "Buy milk");
        assert_eq!(q.due, parse_relaxed_date("friday", today));
        assert_eq!(q.time, NaiveTime::from_hms_opt(17, 0, 0));
        assert_eq!(q.priority, Some(Priority::High));
        assert_eq!(q.recur, Some(Recur::Weekly));
        let q2 = parse_quick_add("Call mom +3d", today);
        assert_eq!(q2.title, "Call mom");
        assert_eq!(q2.due, NaiveDate::from_ymd_opt(2026, 11, 13));
        let q3 = parse_quick_add("buy 2 milk", today);
        assert_eq!(q3.title, "buy 2 milk");
        assert!(q3.time.is_none());
        let q4 = parse_quick_add("Weekly plan", today);
        assert_eq!(q4.title, "Weekly plan");
        assert!(q4.recur.is_none());
    }

    #[test]
    fn catch_up_recurring_advances_to_today() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 10).unwrap();
        let mut m = Meta {
            due: NaiveDate::from_ymd_opt(2026, 11, 1),
            recur: Some(Recur::Daily),
            ..Meta::default()
        };
        assert_eq!(m.catch_up_recurring(today), 9);
        assert_eq!(m.due, Some(today));
    }

    #[test]
    fn due_status_classifies_relative_to_now() {
        let t = SystemTime::UNIX_EPOCH;
        let today = NaiveDate::from_ymd_opt(2026, 11, 5).unwrap();
        let now = NaiveTime::from_hms_opt(12, 0, 0).unwrap();
        let make = |due: &str, time: Option<&str>, done: bool| {
            let meta = Meta {
                due: parse_date(due),
                time: time.and_then(parse_time),
                priority: None,
                done,
                recur: None,
                ..Meta::default()
            };
            Task::from_text(0, "/x.md".into(), compose(&meta, "# T\n"), t, t)
        };
        assert_eq!(
            make("2026-11-01", None, false).due_status(today, now),
            Some(DueStatus::Overdue)
        );
        assert_eq!(
            make("2026-11-05", Some("09:00"), false).due_status(today, now),
            Some(DueStatus::Overdue)
        );
        assert_eq!(
            make("2026-11-05", Some("18:00"), false).due_status(today, now),
            Some(DueStatus::DueToday)
        );
        assert_eq!(
            make("2026-11-05", None, false).due_status(today, now),
            Some(DueStatus::DueToday)
        );
        assert_eq!(
            make("2026-11-09", None, false).due_status(today, now),
            Some(DueStatus::Upcoming)
        );
        assert_eq!(make("2026-11-01", None, true).due_status(today, now), None);
        assert_eq!(
            Task::from_text(0, "/x.md".into(), "# T\n".into(), t, t).due_status(today, now),
            None
        );
    }
}
