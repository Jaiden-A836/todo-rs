//! Form field helpers: cursors, choice chips, date/time steppers.

use chrono::Timelike;

use super::super::*;
use super::*;

pub(in crate::app) fn with_field(form: &mut TaskForm, f: impl FnOnce(&mut String, &mut usize)) {
    let TaskForm {
        name,
        date,
        time,
        description,
        cursor,
        field,
        batch,
        rows,
        row,
        ..
    } = form;
    let text = if *batch {
        let Some(line) = rows.get_mut(*row) else {
            return;
        };
        match *field {
            FormField::Name => &mut line.name,
            FormField::Date => &mut line.date,
            FormField::Time => &mut line.time,
            FormField::Description => &mut line.description,
            FormField::Priority | FormField::Recur | FormField::Status | FormField::Folder => {
                return;
            }
        }
    } else {
        match *field {
            FormField::Name => name,
            FormField::Date => date,
            FormField::Time => time,
            FormField::Description => description,
            FormField::Priority | FormField::Recur | FormField::Status | FormField::Folder => {
                return;
            }
        }
    };
    f(text, cursor);
}

pub(in crate::app) fn current_text(form: &TaskForm) -> &str {
    if form.batch {
        let Some(row) = form.rows.get(form.row) else {
            return "";
        };
        match form.field {
            FormField::Name => &row.name,
            FormField::Date => &row.date,
            FormField::Time => &row.time,
            FormField::Description => &row.description,
            FormField::Priority | FormField::Recur | FormField::Status | FormField::Folder => "",
        }
    } else {
        match form.field {
            FormField::Name => &form.name,
            FormField::Date => &form.date,
            FormField::Time => &form.time,
            FormField::Description => &form.description,
            FormField::Priority | FormField::Recur | FormField::Status | FormField::Folder => "",
        }
    }
}

pub(in crate::app) fn insert_at(text: &mut String, cursor: &mut usize, c: char) {
    let i = snap(*cursor, text);
    text.insert(i, c);
    *cursor = i + c.len_utf8();
}

pub(in crate::app) fn snap(cursor: usize, text: &str) -> usize {
    if cursor >= text.len() {
        return text.len();
    }
    if text.is_char_boundary(cursor) {
        cursor
    } else {
        text.char_indices()
            .map(|(i, _)| i)
            .take_while(|i| *i <= cursor)
            .last()
            .unwrap_or(0)
    }
}

pub(in crate::app) fn prev_boundary(text: &str, cursor: usize) -> usize {
    let cursor = snap(cursor, text);
    text[..cursor]
        .char_indices()
        .last()
        .map(|(i, _)| i)
        .unwrap_or(0)
}

pub(in crate::app) fn next_boundary(text: &str, cursor: usize) -> usize {
    let cursor = snap(cursor, text);
    if cursor >= text.len() {
        return text.len();
    }
    let ch = text[cursor..]
        .chars()
        .next()
        .map(|c| c.len_utf8())
        .unwrap_or(0);
    cursor + ch
}

pub(in crate::app) fn apply_choice_char(form: &mut TaskForm, c: char) -> bool {
    let c = c.to_ascii_lowercase();
    match form.field {
        FormField::Priority => {
            let v = match c {
                'l' => Some(task::Priority::Low),
                'm' => Some(task::Priority::Medium),
                'h' => Some(task::Priority::High),
                'n' | '0' => None,
                _ => return false,
            };
            if form.batch {
                if let Some(row) = form.rows.get_mut(form.row) {
                    row.priority = v;
                }
            } else {
                form.priority = v;
            }
            true
        }
        FormField::Recur => {
            let v = match c {
                'd' => Some(task::Recur::Daily),
                'w' => Some(task::Recur::Weekly),
                'm' => Some(task::Recur::Monthly),
                'n' | '0' => None,
                _ => return false,
            };
            if form.batch {
                if let Some(row) = form.rows.get_mut(form.row) {
                    row.recur = v;
                }
            } else {
                form.recur = v;
            }
            true
        }
        FormField::Status => {
            let done = match c {
                'd' | 'x' | '1' => true,
                'o' | '0' => false,
                _ => return false,
            };
            if form.batch {
                if let Some(row) = form.rows.get_mut(form.row) {
                    row.done = done;
                }
            } else {
                form.done = done;
            }
            true
        }
        _ => false,
    }
}

pub(in crate::app) fn cycle_folder(form: &mut TaskForm, delta: isize) {
    let idx = form
        .folder_choices
        .iter()
        .position(|c| c == &form.folder)
        .unwrap_or(0);
    let n = form.folder_choices.len();
    if n == 0 {
        return;
    }
    let next = (idx as isize + delta.signum()).rem_euclid(n as isize) as usize;
    form.folder = form.folder_choices[next].clone();
    form.dir = form.folder.clone();
}

pub(in crate::app) fn apply_pick(form: &mut TaskForm, field: FormField, i: u8) {
    match field {
        FormField::Priority => {
            const OPTS: [Option<task::Priority>; 4] = [
                None,
                Some(task::Priority::Low),
                Some(task::Priority::Medium),
                Some(task::Priority::High),
            ];
            let Some(v) = OPTS.get(i as usize).copied() else {
                return;
            };
            if form.batch {
                if let Some(row) = form.rows.get_mut(form.row) {
                    row.priority = v;
                }
            } else {
                form.priority = v;
            }
        }
        FormField::Recur => {
            const OPTS: [Option<task::Recur>; 4] = [
                None,
                Some(task::Recur::Daily),
                Some(task::Recur::Weekly),
                Some(task::Recur::Monthly),
            ];
            let Some(v) = OPTS.get(i as usize).copied() else {
                return;
            };
            if form.batch {
                if let Some(row) = form.rows.get_mut(form.row) {
                    row.recur = v;
                }
            } else {
                form.recur = v;
            }
        }
        FormField::Status => {
            let done = i != 0;
            if form.batch {
                if let Some(row) = form.rows.get_mut(form.row) {
                    row.done = done;
                }
            } else {
                form.done = done;
            }
        }
        FormField::Folder => {
            if let Some(dir) = form.folder_choices.get(i as usize) {
                form.folder = dir.clone();
                form.dir = form.folder.clone();
            }
        }
        _ => {}
    }
}

pub(in crate::app) fn apply_clear(form: &mut TaskForm, field: FormField) {
    if form.batch {
        let Some(row) = form.rows.get_mut(form.row) else {
            return;
        };
        match field {
            FormField::Date => row.date.clear(),
            FormField::Time => row.time.clear(),
            FormField::Priority => row.priority = None,
            FormField::Recur => row.recur = None,
            FormField::Status => row.done = false,
            _ => {}
        }
        return;
    }
    match field {
        FormField::Date => form.date.clear(),
        FormField::Time => form.time.clear(),
        FormField::Priority => form.priority = None,
        FormField::Recur => form.recur = None,
        FormField::Status => form.done = false,
        _ => {}
    }
}

pub(in crate::app) fn typed_char_ok(field: FormField, c: char) -> bool {
    match field {
        FormField::Name | FormField::Description => true,
        FormField::Date => c.is_ascii_alphanumeric() || c == '-' || c == ' ' || c == '+',
        FormField::Time => c.is_ascii_alphanumeric() || c == ':',
        FormField::Priority | FormField::Recur | FormField::Status | FormField::Folder => false,
    }
}

pub(in crate::app) fn nudge_date(text: &mut String, cursor: &mut usize, days: isize) {
    let today = chrono::Local::now().date_naive();
    let current = task::parse_relaxed_date(text, today).unwrap_or(today);
    let next = current + chrono::Duration::days(days as i64);
    *text = next.format("%Y-%m-%d").to_string();
    *cursor = text.len();
}

pub(in crate::app) fn nudge_time(text: &mut String, cursor: &mut usize, minutes: isize) {
    let current =
        task::parse_time(text).unwrap_or(chrono::NaiveTime::from_hms_opt(9, 0, 0).unwrap());
    let mins = current.num_seconds_from_midnight() as i64 / 60 + minutes as i64;
    let mins = mins.rem_euclid(24 * 60) as u32;
    let next = chrono::NaiveTime::from_hms_opt(mins / 60, mins % 60, 0).unwrap();
    *text = next.format("%H:%M").to_string();
    *cursor = text.len();
}

pub(in crate::app) fn cycle_priority(
    current: Option<task::Priority>,
    delta: isize,
) -> Option<task::Priority> {
    const OPTS: [Option<task::Priority>; 4] = [
        None,
        Some(task::Priority::Low),
        Some(task::Priority::Medium),
        Some(task::Priority::High),
    ];
    cycle_opt(&OPTS, current, delta)
}

pub(in crate::app) fn cycle_recur(
    current: Option<task::Recur>,
    delta: isize,
) -> Option<task::Recur> {
    const OPTS: [Option<task::Recur>; 4] = [
        None,
        Some(task::Recur::Daily),
        Some(task::Recur::Weekly),
        Some(task::Recur::Monthly),
    ];
    cycle_opt(&OPTS, current, delta)
}

pub(in crate::app) fn cycle_opt<T: Copy + PartialEq>(
    opts: &[Option<T>],
    current: Option<T>,
    delta: isize,
) -> Option<T> {
    let i = opts.iter().position(|o| *o == current).unwrap_or(0) as isize;
    let n = opts.len() as isize;
    opts[(i + delta.signum()).rem_euclid(n) as usize]
}

pub(in crate::app) fn parse_optional_date(s: &str) -> Result<Option<chrono::NaiveDate>, String> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(None);
    }
    task::parse_relaxed_date(s, chrono::Local::now().date_naive())
        .map(Some)
        .ok_or_else(|| {
            format!("invalid date {s:?} (use YYYY-MM-DD, today, +3d, next week, or a weekday)")
        })
}

pub(in crate::app) fn parse_optional_time(s: &str) -> Result<Option<chrono::NaiveTime>, String> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(None);
    }
    task::parse_time(s)
        .map(Some)
        .ok_or_else(|| format!("invalid time {s:?} (use HH:MM or 5pm)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_and_time_steppers_wrap() {
        let mut date = "2026-01-31".into();
        let mut cur = 0;
        nudge_date(&mut date, &mut cur, 1);
        assert_eq!(date, "2026-02-01");
        let mut time = "23:50".into();
        nudge_time(&mut time, &mut cur, 15);
        assert_eq!(time, "00:05");
    }

    #[test]
    fn priority_cycles_through_none() {
        assert_eq!(cycle_priority(None, 1), Some(task::Priority::Low));
        assert_eq!(cycle_priority(Some(task::Priority::High), 1), None);
        assert_eq!(cycle_recur(None, 1), Some(task::Recur::Daily));
    }

    #[test]
    fn typed_chars_match_field() {
        assert!(typed_char_ok(FormField::Date, '2'));
        assert!(typed_char_ok(FormField::Date, 't'));
        assert!(typed_char_ok(FormField::Date, '+'));
        assert!(typed_char_ok(FormField::Time, 'p'));
        assert!(typed_char_ok(FormField::Time, ':'));
        assert!(!typed_char_ok(FormField::Priority, 'h'));
    }
}
