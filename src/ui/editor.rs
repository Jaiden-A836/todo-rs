//! Editor pane: structured task view/form, optional source editor, and the tag popup.

use super::*;
use crate::app::form::{FormField, FormTarget};

pub(super) fn draw_editor(f: &mut Frame, app: &mut App, area: Rect, hits: &mut Hits) {
    let focused = app.focus == Pane::Editor;
    let in_trash = app.tab_in_trash(app.active);
    if area.width < 4 || area.height < 2 {
        return;
    }
    // One blank row under the tab bar, padding on each side, then the text column
    // limited to `editor.width` and placed per `editor.align`.
    let m: u16 = if app.layout == Layout::Narrow { 1 } else { 2 };
    let full = Rect::new(area.x + m, area.y + 1, area.width - 2 * m, area.height - 1);
    let max = app.cfg.editor.width;
    let w = if max == 0 {
        full.width
    } else {
        full.width.min(max)
    };
    let x = match app.cfg.editor.align {
        config::Align::Left => full.x,
        config::Align::Center => full.x + (full.width - w) / 2,
    };
    let inner = Rect::new(x, full.y, w, full.height);
    hits.editor = inner;
    app.form_zones.clear();
    if app.form.is_some() {
        draw_task_form(f, app, inner);
        return;
    }
    let Some(task) = app.current_task().cloned() else {
        centered_text(f, inner, vec!["no open tasks · ctrl+t to create".into()]);
        return;
    };
    let source = !in_trash && app.active_tab().is_some_and(|t| !t.preview);
    if !source {
        draw_task_card(f, app, inner, &task, in_trash);
        return;
    }
    let wrap = app.cfg.editor.wrap;
    let native = app.cfg.editor.cursor != config::CursorShape::Drawn;

    let tab = app.active_tab_mut().expect("checked above");
    let cursor = if focused && !native {
        emphasis_style()
    } else {
        Style::reset()
    };
    EditorView::new(&mut tab.editor)
        .wrap(wrap)
        .theme(
            EditorTheme::default()
                .base(Style::new().fg(text_primary()))
                .cursor_style(cursor)
                .selection_style(
                    Style::new()
                        .bg(surface_raised())
                        .add_modifier(highlight_mod()),
                )
                .hide_status_line(),
        )
        .render(inner, f.buffer_mut());
    if focused
        && native
        && let Some(pos) = tab.editor.cursor_screen_position()
    {
        f.set_cursor_position(pos);
    }
}

pub(super) fn draw_popup(f: &mut Frame, app: &App, area: Rect, hits: &mut Hits) {
    let Some(popup) = &app.popup else { return };
    let Some(pos) = app
        .active_tab()
        .and_then(|t| t.editor.cursor_screen_position())
    else {
        return;
    };
    let longest = popup
        .candidates
        .iter()
        .map(|c| c.chars().count())
        .max()
        .unwrap_or(0);
    let w = (longest as u16 + 3).min(area.width);
    let h = popup.candidates.len() as u16 + 2;
    let x = pos.x.min(area.right().saturating_sub(w));
    let y = if pos.y + 1 + h <= area.bottom() {
        pos.y + 1
    } else {
        pos.y.saturating_sub(h)
    };
    let rect = Rect::new(x, y, w, h.min(area.height));
    f.render_widget(Clear, rect);
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(border()))
        .style(Style::new().bg(surface()));
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    let lines: Vec<Line> = popup
        .candidates
        .iter()
        .enumerate()
        .map(|(i, c)| {
            if i == popup.sel {
                Line::from(vec![
                    Span::styled("▎", Style::new().fg(accent())),
                    Span::styled(c.clone(), Style::new().fg(text_primary())),
                ])
            } else {
                Line::from(Span::styled(format!(" {c}"), Style::new().fg(muted())))
            }
        })
        .collect();
    hits.popup_rows = (0..popup.candidates.len() as u16)
        .map(|i| Rect::new(inner.x, inner.y + i, inner.width, 1))
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}

const LABEL_W: usize = 12;

fn draw_task_card(f: &mut Frame, app: &mut App, area: Rect, task: &Task, locked: bool) {
    app.form_zones.clear();
    let folder = task
        .path
        .parent()
        .map(|p| app.store.folder_label(p))
        .unwrap_or_default();
    let mut y = area.y;
    let w = area.width;
    draw_heading(
        f,
        area,
        y,
        if locked {
            " task · read-only"
        } else {
            " task"
        },
    );
    y += 1;
    y = draw_name_row(f, app, area, y, &task.title, false, 0, !locked);
    y = draw_step_row(
        f,
        app,
        area,
        y,
        FormField::Date,
        "date",
        task.due
            .map(|d| d.format("%Y-%m-%d").to_string())
            .unwrap_or_default(),
        false,
        !locked,
    );
    y = draw_step_row(
        f,
        app,
        area,
        y,
        FormField::Time,
        "time",
        task.time
            .map(|t| t.format("%H:%M").to_string())
            .unwrap_or_default(),
        false,
        !locked,
    );
    y = draw_choice_row(
        f,
        app,
        area,
        y,
        FormField::Priority,
        "priority",
        &["none", "low", "medium", "high"],
        match task.priority {
            None => 0,
            Some(task::Priority::Low) => 1,
            Some(task::Priority::Medium) => 2,
            Some(task::Priority::High) => 3,
        },
        false,
        !locked,
    );
    y = draw_choice_row(
        f,
        app,
        area,
        y,
        FormField::Recur,
        "repeats",
        &["none", "daily", "weekly", "monthly"],
        match task.recur {
            None => 0,
            Some(task::Recur::Daily) => 1,
            Some(task::Recur::Weekly) => 2,
            Some(task::Recur::Monthly) => 3,
        },
        false,
        !locked,
    );
    y = draw_choice_row(
        f,
        app,
        area,
        y,
        FormField::Status,
        "status",
        &["open", "done"],
        if task.done { 1 } else { 0 },
        false,
        !locked,
    );
    y = draw_step_row(
        f,
        app,
        area,
        y,
        FormField::Folder,
        "folder",
        folder,
        false,
        !locked,
    );
    y = draw_description_row(f, app, area, y, &task.description(), false, 0, !locked);
    if y < area.bottom() {
        let file = app.store.task_id(task);
        f.render_widget(
            Span::styled(
                truncate(&format!(" file         {file}"), w as usize),
                Style::new().fg(muted()),
            ),
            Rect::new(area.x, y, w, 1),
        );
        y += 1;
    }
    if y < area.bottom() {
        let hint = if locked {
            " read-only"
        } else {
            " enter edit · click a field · esc list"
        };
        f.render_widget(
            Span::styled(truncate(hint, w as usize), Style::new().fg(muted())),
            Rect::new(area.x, y, w, 1),
        );
    }
}

fn draw_task_form(f: &mut Frame, app: &mut App, area: Rect) {
    use crate::app::form::FormZone;
    app.form_zones.clear();
    let Some(form) = app.form.clone() else {
        return;
    };
    let w = area.width;
    let mut y = area.y;
    if form.batch {
        draw_batch_form(f, app, area, &form, &mut y);
    } else {
        let title = if form.existing.is_some() {
            " edit task"
        } else {
            " new task"
        };
        draw_heading(f, area, y, title);
        y += 1;
        y = draw_name_row(
            f,
            app,
            area,
            y,
            &form.name,
            form.field == FormField::Name,
            form.cursor,
            true,
        );
        y = draw_step_row(
            f,
            app,
            area,
            y,
            FormField::Date,
            "date",
            form.date.clone(),
            form.field == FormField::Date,
            true,
        );
        y = draw_step_row(
            f,
            app,
            area,
            y,
            FormField::Time,
            "time",
            form.time.clone(),
            form.field == FormField::Time,
            true,
        );
        y = draw_choice_row(
            f,
            app,
            area,
            y,
            FormField::Priority,
            "priority",
            &["none", "low", "medium", "high"],
            match form.priority {
                None => 0,
                Some(task::Priority::Low) => 1,
                Some(task::Priority::Medium) => 2,
                Some(task::Priority::High) => 3,
            },
            form.field == FormField::Priority,
            true,
        );
        y = draw_choice_row(
            f,
            app,
            area,
            y,
            FormField::Recur,
            "repeats",
            &["none", "daily", "weekly", "monthly"],
            match form.recur {
                None => 0,
                Some(task::Recur::Daily) => 1,
                Some(task::Recur::Weekly) => 2,
                Some(task::Recur::Monthly) => 3,
            },
            form.field == FormField::Recur,
            true,
        );
        y = draw_choice_row(
            f,
            app,
            area,
            y,
            FormField::Status,
            "status",
            &["open", "done"],
            if form.done { 1 } else { 0 },
            form.field == FormField::Status,
            true,
        );
        y = draw_step_row(
            f,
            app,
            area,
            y,
            FormField::Folder,
            "folder",
            app.store.folder_label(&form.folder),
            form.field == FormField::Folder,
            true,
        );
        y = draw_description_row(
            f,
            app,
            area,
            y,
            &form.description,
            form.field == FormField::Description,
            form.cursor,
            true,
        );
    }
    if let Some(message) = &form.error
        && y < area.bottom()
    {
        f.render_widget(
            Span::styled(
                truncate(&format!(" {message}"), w as usize),
                Style::new().fg(err()),
            ),
            Rect::new(area.x, y, w, 1),
        );
        y += 1;
    }
    if y < area.bottom() {
        let hint = if form.batch {
            " enter new row · ctrl+enter save · esc cancel"
        } else if form.field == FormField::Description {
            " enter newline · ctrl+s save · esc cancel"
        } else {
            " enter save · tab next · ←/→ change · esc cancel"
        };
        f.render_widget(
            Span::styled(truncate(hint, w as usize), Style::new().fg(muted())),
            Rect::new(area.x, y, w, 1),
        );
        y += 1;
    }
    if y < area.bottom() {
        let save = Rect::new(area.x, y, 8.min(w), 1);
        let cancel = Rect::new(area.x + 9, y, 8.min(w.saturating_sub(9)), 1);
        f.render_widget(
            Span::styled(" save ", Style::new().fg(background()).bg(accent())),
            save,
        );
        f.render_widget(Span::styled(" cancel ", Style::new().fg(muted())), cancel);
        app.form_zones.push(FormZone {
            rect: save,
            target: FormTarget::Save,
        });
        app.form_zones.push(FormZone {
            rect: cancel,
            target: FormTarget::Cancel,
        });
    }
}

fn draw_batch_form(
    f: &mut Frame,
    app: &mut App,
    area: Rect,
    form: &crate::app::form::TaskForm,
    y: &mut u16,
) {
    use crate::app::form::FormZone;
    let w = area.width;
    let n = form
        .rows
        .iter()
        .filter(|r| !r.name.trim().is_empty())
        .count();
    draw_heading(f, area, *y, &format!(" new tasks · {n} ready"));
    *y += 1;
    let fields_h = 12u16;
    let room = area.bottom().saturating_sub(*y + 3 + fields_h).max(1) as usize;
    let start = form.row.saturating_sub(room / 2);
    for (i, row) in form.rows.iter().enumerate().skip(start).take(room.max(1)) {
        if *y >= area.bottom() {
            break;
        }
        let on = i == form.row;
        let style = if on {
            Style::new().fg(accent()).add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(text_primary())
        };
        let text = format!(" {:>2}  {}", i + 1, row.name);
        let rect = Rect::new(area.x, *y, w, 1);
        f.render_widget(Span::styled(truncate(&text, w as usize), style), rect);
        app.form_zones.push(FormZone {
            rect,
            target: FormTarget::Batch(i, FormField::Name),
        });
        *y += 1;
    }
    let Some(row) = form.rows.get(form.row).cloned() else {
        return;
    };
    *y = draw_step_row(
        f,
        app,
        area,
        *y,
        FormField::Date,
        "date",
        row.date,
        form.field == FormField::Date,
        true,
    );
    *y = draw_step_row(
        f,
        app,
        area,
        *y,
        FormField::Time,
        "time",
        row.time,
        form.field == FormField::Time,
        true,
    );
    *y = draw_choice_row(
        f,
        app,
        area,
        *y,
        FormField::Priority,
        "priority",
        &["none", "low", "medium", "high"],
        match row.priority {
            None => 0,
            Some(task::Priority::Low) => 1,
            Some(task::Priority::Medium) => 2,
            Some(task::Priority::High) => 3,
        },
        form.field == FormField::Priority,
        true,
    );
    *y = draw_choice_row(
        f,
        app,
        area,
        *y,
        FormField::Recur,
        "repeats",
        &["none", "daily", "weekly", "monthly"],
        match row.recur {
            None => 0,
            Some(task::Recur::Daily) => 1,
            Some(task::Recur::Weekly) => 2,
            Some(task::Recur::Monthly) => 3,
        },
        form.field == FormField::Recur,
        true,
    );
    *y = draw_choice_row(
        f,
        app,
        area,
        *y,
        FormField::Status,
        "status",
        &["open", "done"],
        if row.done { 1 } else { 0 },
        form.field == FormField::Status,
        true,
    );
    *y = draw_step_row(
        f,
        app,
        area,
        *y,
        FormField::Folder,
        "folder",
        app.store.folder_label(&form.folder),
        form.field == FormField::Folder,
        true,
    );
    *y = draw_description_row(
        f,
        app,
        area,
        *y,
        &row.description,
        form.field == FormField::Description,
        form.cursor,
        true,
    );
}

fn draw_heading(f: &mut Frame, area: Rect, y: u16, title: &str) {
    if y >= area.bottom() {
        return;
    }
    f.render_widget(
        Span::styled(
            truncate(title, area.width as usize),
            Style::new().fg(muted()),
        ),
        Rect::new(area.x, y, area.width, 1),
    );
}

fn draw_label(f: &mut Frame, area: Rect, y: u16, name: &str, on: bool) -> u16 {
    let style = if on {
        Style::new().fg(accent()).add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(muted())
    };
    let text = format!(" {name:<w$}", w = LABEL_W);
    let width = text.chars().count() as u16;
    f.render_widget(Span::styled(text, style), Rect::new(area.x, y, width, 1));
    area.x + width
}

fn put(f: &mut Frame, x: u16, y: u16, right: u16, text: &str, style: Style) -> (Rect, u16) {
    if x >= right {
        return (Rect::new(x, y, 0, 1), x);
    }
    let width = (text.chars().count() as u16).min(right.saturating_sub(x));
    let rect = Rect::new(x, y, width, 1);
    f.render_widget(Span::styled(truncate(text, width as usize), style), rect);
    (rect, x + width)
}

fn zone(app: &mut App, rect: Rect, target: FormTarget) {
    if rect.width > 0 {
        app.form_zones
            .push(crate::app::form::FormZone { rect, target });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_name_row(
    f: &mut Frame,
    app: &mut App,
    area: Rect,
    y: u16,
    name: &str,
    on: bool,
    cursor: usize,
    interactive: bool,
) -> u16 {
    if y >= area.bottom() {
        return y;
    }
    let x = draw_label(f, area, y, "name", on);
    let shown = if name.is_empty() { "" } else { name };
    let style = if on {
        Style::new().fg(accent()).add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(text_primary())
    };
    put(f, x, y, area.right(), shown, style);
    if interactive {
        zone(
            app,
            Rect::new(area.x, y, area.width, 1),
            FormTarget::Field(FormField::Name),
        );
    }
    if on && app.focus == Pane::Editor {
        let col = (x - area.x) as usize + char_index(shown, cursor);
        let cx = area.x + col as u16;
        if cx < area.right() {
            f.set_cursor_position(Position::new(cx, y));
        }
    }
    y + 1
}

#[allow(clippy::too_many_arguments)]
fn draw_step_row(
    f: &mut Frame,
    app: &mut App,
    area: Rect,
    y: u16,
    field: FormField,
    name: &str,
    value: String,
    on: bool,
    interactive: bool,
) -> u16 {
    if y >= area.bottom() {
        return y;
    }
    let mut x = draw_label(f, area, y, name, on);
    let right = area.right();
    let chip = Style::new()
        .bg(surface_raised())
        .fg(if on { accent() } else { muted() });
    let value_style = if on {
        Style::new().fg(accent()).add_modifier(Modifier::BOLD)
    } else if value.is_empty() {
        Style::new().fg(muted())
    } else {
        Style::new().fg(text_primary())
    };
    if interactive {
        let (left, nx) = put(f, x, y, right, " ‹ ", chip);
        zone(app, left, FormTarget::Nudge(field, -1));
        x = nx;
    }
    let shown = if value.is_empty() {
        "none"
    } else {
        value.as_str()
    };
    let (val, nx) = put(f, x, y, right, &format!(" {shown} "), value_style);
    if interactive {
        zone(app, val, FormTarget::Field(field));
    }
    x = nx;
    if interactive {
        let (right_btn, nx) = put(f, x, y, right, " › ", chip);
        zone(app, right_btn, FormTarget::Nudge(field, 1));
        x = nx;
        if !value.is_empty() && !matches!(field, FormField::Folder) {
            let (clear, _) = put(f, x, y, right, " × ", Style::new().fg(muted()));
            zone(app, clear, FormTarget::Clear(field));
        }
    }
    y + 1
}

#[allow(clippy::too_many_arguments)]
fn draw_choice_row(
    f: &mut Frame,
    app: &mut App,
    area: Rect,
    y: u16,
    field: FormField,
    name: &str,
    options: &[&str],
    current: usize,
    on: bool,
    interactive: bool,
) -> u16 {
    if y >= area.bottom() {
        return y;
    }
    let mut x = draw_label(f, area, y, name, on);
    let right = area.right();
    for (i, opt) in options.iter().enumerate() {
        let selected = i == current;
        let style = if selected {
            Style::new()
                .bg(surface_raised())
                .fg(accent())
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(muted())
        };
        let (rect, nx) = put(f, x, y, right, &format!(" {opt} "), style);
        if interactive {
            zone(app, rect, FormTarget::Pick(field, i as u8));
        }
        x = nx;
        let (_, nx) = put(f, x, y, right, " ", Style::new());
        x = nx;
    }
    y + 1
}

#[allow(clippy::too_many_arguments)]
fn draw_description_row(
    f: &mut Frame,
    app: &mut App,
    area: Rect,
    y: u16,
    text: &str,
    on: bool,
    cursor: usize,
    interactive: bool,
) -> u16 {
    if y >= area.bottom() {
        return y;
    }
    draw_label(f, area, y, "notes", on);
    let y = y + 1;
    let h = area.bottom().saturating_sub(y).clamp(1, 6);
    let rect = Rect::new(area.x, y, area.width, h);
    let shown = if text.is_empty() { "optional" } else { text };
    let style = if text.is_empty() {
        Style::new().fg(muted())
    } else {
        Style::new().fg(text_primary())
    };
    f.render_widget(
        Paragraph::new(shown)
            .style(style)
            .wrap(Wrap { trim: false }),
        rect,
    );
    if interactive {
        zone(app, rect, FormTarget::Field(FormField::Description));
    }
    if on && app.focus == Pane::Editor {
        let col = char_index(text, cursor);
        let cx = area.x + 1 + (col as u16).min(area.width.saturating_sub(1));
        if y < area.bottom() {
            f.set_cursor_position(Position::new(cx, y));
        }
    }
    y + h
}

fn char_index(text: &str, byte: usize) -> usize {
    let byte = byte.min(text.len());
    let byte = if text.is_char_boundary(byte) {
        byte
    } else {
        text.char_indices()
            .map(|(i, _)| i)
            .take_while(|i| *i <= byte)
            .last()
            .unwrap_or(0)
    };
    text[..byte].chars().count()
}
