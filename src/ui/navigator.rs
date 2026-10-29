//! Left column: folder/tag tree and the tasks list.

use super::*;

pub(super) fn draw_navigator(f: &mut Frame, app: &mut App, area: Rect, hits: &mut Hits) {
    if area.width < 4 || area.height < 3 {
        return;
    }
    f.render_widget(Block::new().style(Style::new().bg(surface())), area);
    let mut inner = area;
    let narrow = app.layout == Layout::Narrow;
    if narrow {
        // Header row: current filter; tap folds/unfolds the tree underneath.
        let glyph = if app.tree_folded { "▸" } else { "▾" };
        let text = format!(" {glyph} {}", app.filter_label());
        let header = Rect::new(inner.x, inner.y, inner.width, 1);
        f.render_widget(
            Span::styled(
                truncate(&text, inner.width as usize),
                Style::new().fg(muted()),
            ),
            header,
        );
        hits.tree_header = header;
        inner = Rect::new(inner.x, inner.y + 1, inner.width, inner.height - 1);
    }
    let tree_h = if narrow && app.tree_folded {
        0
    } else {
        (app.tree_rows.len() as u16).min(inner.height / 2)
    };
    if tree_h > 0 {
        draw_tree(
            f,
            app,
            Rect::new(inner.x, inner.y, inner.width, tree_h),
            hits,
        );
    }
    let sep = Rect::new(inner.x, inner.y + tree_h, inner.width, 1);
    f.render_widget(
        Span::styled(
            format!(" {}", "─".repeat(inner.width as usize - 2)),
            Style::new().fg(border()),
        ),
        sep,
    );
    let list = Rect::new(inner.x, sep.y + 1, inner.width, inner.height - tree_h - 1);
    draw_list(f, app, list, hits);
}

pub(super) fn draw_tree(f: &mut Frame, app: &mut App, area: Rect, hits: &mut Hits) {
    let height = area.height as usize;
    if height == 0 {
        return;
    }
    if app.tree_sel < app.tree_offset {
        app.tree_offset = app.tree_sel;
    } else if app.tree_sel >= app.tree_offset + height {
        app.tree_offset = app.tree_sel + 1 - height;
    }
    let offset = app.tree_offset.min(app.tree_rows.len().saturating_sub(1));
    app.tree_offset = offset;

    let focused = app.focus == Pane::Tree;
    let inner_w = area.width as usize - 1;
    let mut lines: Vec<Line> = Vec::with_capacity(height);
    hits.tree = area;
    hits.tree_rows.clear();
    for (i, row) in app.tree_rows.iter().enumerate().skip(offset).take(height) {
        let active = row.filter().as_ref() == Some(&app.filter);
        let marker = if active {
            Span::styled("▎", Style::new().bg(surface()).fg(accent()))
        } else {
            Span::styled(" ", Style::new().bg(surface()))
        };
        let glyph = |has: bool, key: String, depth: usize| {
            let g = if !has {
                "  "
            } else if app.collapsed.contains(&key) {
                "▸ "
            } else {
                "▾ "
            };
            format!("{}{g}", " ".repeat(depth * TREE_INDENT as usize))
        };
        let row_bg = Style::new().bg(surface());
        let (now_t, today) = app.now();
        let status_count = |want: crate::task::DueStatus| {
            app.store
                .tasks
                .iter()
                .filter(|t| t.due_status(today, now_t) == Some(want))
                .count()
        };
        let (label, count, style): (String, Option<usize>, Style) = match row {
            TreeRow::Today => (
                "Today".into(),
                Some(status_count(crate::task::DueStatus::DueToday)),
                row_bg.fg(warn()),
            ),
            TreeRow::Upcoming => (
                "Upcoming".into(),
                Some(status_count(crate::task::DueStatus::Upcoming)),
                row_bg,
            ),
            TreeRow::Overdue => (
                "Overdue".into(),
                Some(status_count(crate::task::DueStatus::Overdue)),
                row_bg.fg(err()),
            ),
            TreeRow::Unscheduled => (
                "Unscheduled".into(),
                Some(
                    app.store
                        .tasks
                        .iter()
                        .filter(|t| !t.done && t.due.is_none())
                        .count(),
                ),
                row_bg,
            ),
            TreeRow::Completed => (
                "Completed".into(),
                Some(app.store.tasks.iter().filter(|t| t.done).count()),
                row_bg,
            ),
            TreeRow::All => ("All tasks".into(), Some(app.store.tasks.len()), row_bg),
            TreeRow::Trash => ("Trash".into(), Some(app.store.trash.len()), row_bg),
            TreeRow::Header("tags") => (
                format!(
                    "{} tags",
                    if app.collapsed.contains(crate::app::TAGS_KEY) {
                        "▸"
                    } else {
                        "▾"
                    }
                ),
                None,
                row_bg.fg(muted()),
            ),
            TreeRow::Header(h) => (h.to_string(), None, row_bg.fg(muted())),
            TreeRow::Folder(d) => (
                format!(
                    "{}{}",
                    glyph(d.has_children, crate::index::dir_key(&d.dir), d.depth),
                    d.name
                ),
                Some(d.count),
                row_bg,
            ),
            TreeRow::Tag(t) => (
                format!(
                    "{}{}",
                    glyph(t.has_children, crate::index::tag_key(&t.path), t.depth),
                    t.name
                ),
                Some(t.count),
                row_bg,
            ),
        };
        let count_s = if app.cfg.appearance.counts {
            count.map(|c| c.to_string()).unwrap_or_default()
        } else {
            String::new()
        };
        let label_w = inner_w.saturating_sub(1 + count_s.len() + 1);
        let label = truncate(&label, label_w);
        let pad = label_w.saturating_sub(label.chars().count());
        let mut style = style;
        // Selection is a raised slate block with an orange-tinted label; never combine it
        // with muted text (muted on muted vanishes).
        let y = area.y + (i - offset) as u16;
        let rect = Rect::new(area.x, y, area.width, 1);
        let drag = app.drag.as_ref().filter(|d| d.active);
        let hovered = drag.is_some_and(|d| rect.contains(d.pos));
        let droppable = match row {
            TreeRow::Folder(f) => {
                drag.is_some_and(|d| crate::app::dest_allowed(&d.sources, &f.dir))
            }
            TreeRow::Trash => drag.is_some(),
            _ => false,
        };
        let selected = focused && i == app.tree_sel && row.selectable();
        let count_style = if selected {
            Style::new()
                .bg(surface_raised())
                .fg(muted())
                .add_modifier(highlight_mod())
        } else {
            row_bg.fg(muted())
        };
        if selected {
            style = Style::new()
                .bg(surface_raised())
                .fg(accent())
                .add_modifier(Modifier::BOLD | highlight_mod());
        }
        if hovered && drag.is_some() {
            style = if droppable {
                Style::new()
                    .bg(surface_raised())
                    .fg(accent())
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::new().bg(surface_raised()).fg(err())
            };
        }
        lines.push(Line::from(vec![
            marker,
            Span::styled(format!("{label}{} ", " ".repeat(pad)), style),
            Span::styled(count_s, count_style),
        ]));
        hits.tree_rows.push(rect);
    }
    f.render_widget(Paragraph::new(lines), area);
}

pub(super) fn date_of(task: &Task, sort: SortMode, dates: Dates) -> String {
    let when = if sort == SortMode::Created {
        task.created
    } else {
        task.modified
    };
    let d = DateTime::<Local>::from(when).date_naive();
    if dates == Dates::Absolute {
        return d.format("%Y-%m-%d").to_string();
    }
    let today = Local::now().date_naive();
    if d == today {
        "today".into()
    } else if today.pred_opt() == Some(d) {
        "yesterday".into()
    } else if d.year() == today.year() {
        d.format("%d %b").to_string().to_lowercase()
    } else {
        d.format("%b %Y").to_string().to_lowercase()
    }
}

/// `(label, color)` for a task's due date, color-coded by urgency; `None` when it has no due
/// date (the caller falls back to the plain modified/created date).
fn due_badge(
    task: &Task,
    today: chrono::NaiveDate,
    now: chrono::NaiveTime,
) -> Option<(String, Style)> {
    let due = task.due?;
    let status = task.due_status(today, now);
    let label = match status {
        Some(task::DueStatus::Overdue) => format!("overdue {}", due.format("%d %b")).to_lowercase(),
        Some(task::DueStatus::DueToday) => "today".to_string(),
        _ => due.format("%d %b").to_string().to_lowercase(),
    };
    let color = match status {
        Some(task::DueStatus::Overdue) => err(),
        Some(task::DueStatus::DueToday) => warn(),
        _ => muted(),
    };
    Some((label, Style::new().fg(color)))
}

pub(super) fn draw_list(f: &mut Frame, app: &mut App, inner: Rect, hits: &mut Hits) {
    let focused = app.focus == Pane::List;
    if inner.width < 4 || inner.height < 1 {
        return;
    }
    hits.list = inner;
    hits.list_rows.clear();

    // Row 0: search field.
    let search = Rect::new(inner.x, inner.y, inner.width, 1);
    hits.search = search;
    if app.search_active {
        let field = Rect::new(search.x + 3, search.y, search.width - 3, 1);
        f.render_widget(Span::styled(" / ", Style::new().fg(accent())), search);
        render_field(f, &mut app.query, field);
    } else {
        let q = app.query_text();
        let text = if q.is_empty() {
            " / search".to_string()
        } else {
            format!(" / {q}")
        };
        f.render_widget(
            Span::styled(
                truncate(&text, inner.width as usize),
                Style::new().fg(muted()),
            ),
            search,
        );
    }

    let body = Rect::new(
        inner.x,
        inner.y + 1,
        inner.width,
        inner.height.saturating_sub(1),
    );
    if body.height == 0 {
        return;
    }
    if app.visible.is_empty() {
        let q = app.query_text();
        let msg: Vec<String> = if !q.trim().is_empty() {
            vec!["nothing matches".into()]
        } else {
            match &app.filter {
                Filter::All => vec!["no tasks yet".into(), "ctrl+t to create".into()],
                Filter::Trash => vec!["trash is empty".into()],
                Filter::Today => vec!["nothing due today".into()],
                Filter::Upcoming => vec!["nothing scheduled".into()],
                Filter::Overdue => vec!["nothing overdue".into()],
                Filter::Unscheduled => vec!["every task has a date".into()],
                Filter::Completed => vec!["nothing completed yet".into()],
                Filter::Tag(t) => vec![format!("no tasks with #{t}")],
                Filter::Folder(_) => vec!["empty folder".into(), "ctrl+t to create".into()],
            }
        };
        centered_text(f, body, msg);
        return;
    }

    let compact = app.cfg.appearance.compact;
    let item_h = if compact { 1 } else { 2 };
    let cap = (body.height as usize / item_h).max(1);
    if app.list_sel < app.list_offset {
        app.list_offset = app.list_sel;
    } else if app.list_sel >= app.list_offset + cap {
        app.list_offset = app.list_sel + 1 - cap;
    }
    let offset = app.list_offset;
    let tasks = app.active_tasks();
    let dates = app.cfg.appearance.dates;
    let w = body.width as usize - 1;
    let mut lines: Vec<Line> = Vec::with_capacity(cap * item_h);
    for (row, &idx) in app.visible.iter().enumerate().skip(offset).take(cap) {
        let task = &tasks[idx];
        let selected = row == app.list_sel;
        let hilite = selected && focused;
        let dragging = app
            .drag
            .as_ref()
            .filter(|d| d.active)
            .is_some_and(|d| d.sources.iter().any(|p| p == &task.path));
        let title_style = if dragging {
            Style::new().bg(surface_raised()).fg(muted())
        } else if hilite {
            Style::new()
                .bg(surface_raised())
                .fg(accent())
                .add_modifier(Modifier::BOLD | highlight_mod())
        } else if selected {
            Style::new().bg(surface()).add_modifier(Modifier::BOLD)
        } else {
            Style::new().bg(surface())
        };
        let sub_style = if hilite {
            Style::new()
                .bg(surface_raised())
                .fg(muted())
                .add_modifier(highlight_mod())
        } else {
            Style::new().bg(surface()).fg(muted())
        };
        let date = date_of(task, app.sort, dates);
        let (now_t, today) = app.now();
        let due = due_badge(task, today, now_t);
        let box_glyph = if task.done { "[x]" } else { "[ ]" };
        let pr_glyph = task.priority.map(|p| p.glyph()).unwrap_or(" ");
        let mark = if app.selected.contains(&task.path) {
            "●"
        } else {
            " "
        };
        let prefix = format!("{mark}{box_glyph}{pr_glyph} ");
        let title_style = if task.done {
            title_style.add_modifier(Modifier::CROSSED_OUT)
        } else {
            title_style
        };
        let tw = w.saturating_sub(prefix.chars().count());
        if compact {
            // ` [ ] title ……… due/date`
            let tail = due
                .as_ref()
                .map(|(l, _)| l.clone())
                .unwrap_or_else(|| date.clone());
            let tail_w = tail.chars().count();
            let title = truncate(&task.title, tw.saturating_sub(tail_w + 2));
            let pad = tw.saturating_sub(title.chars().count() + tail_w + 1);
            let tail_style = due.map(|(_, s)| s).unwrap_or(sub_style);
            lines.push(Line::from(vec![
                Span::styled(format!(" {prefix}{title}{}", " ".repeat(pad)), title_style),
                Span::styled(format!("{tail} "), tail_style),
            ]));
        } else {
            let title = truncate(&task.title, tw);
            let pad = tw.saturating_sub(title.chars().count());
            lines.push(Line::from(Span::styled(
                format!(" {prefix}{title}{}", " ".repeat(pad)),
                title_style,
            )));
            let preview = task.preview();
            let tail = due.map(|(l, _)| l).unwrap_or(date);
            let sub = if preview.is_empty() {
                tail
            } else {
                format!("{tail} · {preview}")
            };
            let sub = truncate(&sub, w);
            let pad = w.saturating_sub(sub.chars().count());
            lines.push(Line::from(Span::styled(
                format!(" {sub}{}", " ".repeat(pad)),
                sub_style,
            )));
        }
        let y = body.y + ((row - offset) * item_h) as u16;
        hits.list_rows.push(Rect::new(
            body.x,
            y,
            body.width,
            (item_h as u16).min(body.bottom().saturating_sub(y)),
        ));
    }
    f.render_widget(Paragraph::new(lines), body);
}

pub(super) fn centered_text(f: &mut Frame, area: Rect, lines: Vec<String>) {
    let n = lines.len() as u16;
    let top = area.y + area.height.saturating_sub(n) / 2;
    let rect = Rect::new(area.x, top, area.width, n.min(area.height));
    f.render_widget(Block::new().style(Style::new().bg(surface())), area);
    let text: Vec<Line> = lines
        .into_iter()
        .map(|l| Line::from(Span::styled(l, Style::new().bg(surface()).fg(muted()))))
        .collect();
    f.render_widget(Paragraph::new(text).alignment(Alignment::Center), rect);
}
