use std::path::PathBuf;
use std::time::SystemTime;

use chrono::{NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};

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
                NaiveDate::from_ymd_opt(ny, nm, due.day())
                    .or_else(|| NaiveDate::from_ymd_opt(ny, nm + 1, 1))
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Meta {
    pub due: Option<NaiveDate>,
    pub time: Option<NaiveTime>,
    pub priority: Option<Priority>,
    pub done: bool,
    pub recur: Option<Recur>,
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
}

fn parse_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok()
}

/// `HH:MM` or `HH:MM:SS`.
pub fn parse_time(s: &str) -> Option<NaiveTime> {
    let s = s.trim();
    NaiveTime::parse_from_str(s, "%H:%M:%S")
        .or_else(|_| NaiveTime::parse_from_str(s, "%H:%M"))
        .ok()
}

/// `YYYY-MM-DD`, `today`, `tomorrow`, or a weekday name (the next occurrence, strictly after
/// `today`). Case-insensitive; `None` when nothing matches.
pub fn parse_relaxed_date(s: &str, today: NaiveDate) -> Option<NaiveDate> {
    let s = s.trim().to_lowercase();
    if let Some(d) = parse_date(&s) {
        return Some(d);
    }
    match s.as_str() {
        "today" => return Some(today),
        "tomorrow" | "tmrw" => return today.succ_opt(),
        _ => {}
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

impl Meta {
    fn from_raw(r: &RawMeta) -> Meta {
        Meta {
            due: r.due.as_deref().and_then(parse_date),
            time: r.time.as_deref().and_then(parse_time),
            priority: r.priority.as_deref().and_then(Priority::parse),
            done: r.done,
            recur: r.recur.as_deref().and_then(Recur::parse),
        }
    }

    fn to_raw(self) -> RawMeta {
        RawMeta {
            due: self.due.map(|d| d.format("%Y-%m-%d").to_string()),
            time: self.time.map(|t| t.format("%H:%M").to_string()),
            priority: self.priority.map(|p| p.as_str().to_string()),
            done: self.done,
            recur: self.recur.map(|r| r.as_str().to_string()),
        }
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

/// Recomposes `meta` and `body` into file text; a default `meta` produces the bare body with
/// no frontmatter block at all.
pub fn compose(meta: Meta, body: &str) -> String {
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
        }
    }

    pub fn body(&self) -> &str {
        split_frontmatter(&self.text).1
    }

    /// `text` with `meta` applied in place of the current frontmatter (the body is untouched).
    pub fn with_meta(&self, meta: Meta) -> String {
        compose(meta, self.body())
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

    /// Where this task's due date/time sits relative to `today`/`now`; `None` when it has no
    /// due date or is already done (completed tasks drop out of the due-date views).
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
    title_of(split_frontmatter(text).1)
}

/// First line with content once heading markers are stripped (so `# ` alone is skipped
/// and the text below becomes the title). Nothing → `Untitled`.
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
        let text = compose(Meta::default(), "# Buy milk\n");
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
        };
        let text = compose(meta, "# Water the plants\n\nFront porch too.\n");
        assert!(text.starts_with("+++\n"));
        let t = SystemTime::UNIX_EPOCH;
        let task = Task::from_text(0, "/x.md".into(), text, t, t);
        assert_eq!(task.title, "Water the plants");
        assert_eq!(task.due, meta.due);
        assert_eq!(task.time, meta.time);
        assert_eq!(task.priority, Some(Priority::High));
        assert_eq!(task.recur, Some(Recur::Weekly));
        assert_eq!(task.body(), "# Water the plants\n\nFront porch too.\n");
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
            };
            Task::from_text(0, "/x.md".into(), compose(meta, "# T\n"), t, t)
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
