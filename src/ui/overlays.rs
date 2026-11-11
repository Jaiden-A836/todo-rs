//! Centered overlays: help, confirm, prompt, picker, settings, context menu.

use super::*;

pub(super) fn draw_confirm(
    f: &mut Frame,
    app: &App,
    area: Rect,
    action: &ConfirmAction,
    hits: &mut Hits,
) {
    let question = match action {
        ConfirmAction::Purge(_) => "delete this task permanently?".to_string(),
        ConfirmAction::TrashMany(paths) => {
            let n = paths.len();
            if n == 1 {
                "move 1 task to trash?".to_string()
            } else {
                format!("move {n} tasks to trash?")
            }
        }
        ConfirmAction::DeleteFolder(d) => format!(
            "delete folder \"{}\" and move its tasks to trash?",
            d.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        ),
        ConfirmAction::RemoveRoot(i) => format!(
            "remove \"{}\" from todo-rs? (files stay on disk)",
            app.store
                .roots
                .get(*i)
                .map(|r| r.name.clone())
                .unwrap_or_default()
        ),
    };
    let yes = " enter / y · yes ";
    let no = " n / esc · no ";
    let w = area
        .width
        .min(56)
        .max(yes.len() as u16 + no.len() as u16 + 6);
    let wrap_w = (w as usize).saturating_sub(4).max(12);
    let lines = wrap_text(&question, wrap_w);
    let h = (lines.len() as u16 + 4).min(area.height);
    let rect = centered(area, w, h);
    f.render_widget(Clear, rect);
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(err()))
        .style(Style::new().bg(surface()));
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    hits.overlay = rect;
    hits.overlay_rows.clear();
    let text_h = inner.height.saturating_sub(2);
    let mut para = Vec::with_capacity(lines.len());
    for line in lines.iter().take(text_h as usize) {
        para.push(Line::from(Span::styled(
            format!(" {line}"),
            Style::new().fg(text_primary()),
        )));
    }
    f.render_widget(
        Paragraph::new(para),
        Rect::new(inner.x, inner.y, inner.width, text_h),
    );
    let by = inner.y + text_h;
    let yes_rect = Rect::new(inner.x + 1, by, yes.len() as u16, 1);
    let no_rect = Rect::new(yes_rect.right() + 2, by, no.len() as u16, 1);
    f.render_widget(
        Span::styled(
            yes,
            Style::new()
                .bg(err())
                .fg(background())
                .add_modifier(Modifier::BOLD),
        ),
        yes_rect,
    );
    f.render_widget(Span::styled(no, Style::new().bg(surface_raised())), no_rect);
    hits.overlay_rows.push((0, yes_rect));
    hits.overlay_rows.push((1, no_rect));
}

pub(super) fn draw_prompt(
    f: &mut Frame,
    app: &mut App,
    area: Rect,
    kind: &PromptKind,
    hits: &mut Hits,
) {
    let name = |p: &std::path::Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let title = match kind {
        PromptKind::NewFolder(d) => format!(" new folder in {} ", app.store.folder_label(d)),
        PromptKind::RenameFolder(d) => format!(" rename {} ", name(d)),
        PromptKind::NewRoot(p) => format!(" new folder in {} ", config::contract_tilde(p)),
        PromptKind::Template => " new task template (\\n for newline) ".to_string(),
        PromptKind::IngestFile => " ingest file (.txt / .md / image) ".to_string(),
    };
    let rect = centered(area, 60, 5);
    f.render_widget(Clear, rect);
    let block = overlay_block(title, " enter ok · esc cancel · or click ".into());
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    hits.overlay = rect;
    if inner.width < 3 || inner.height < 2 {
        return;
    }
    let field = Rect::new(inner.x + 1, inner.y, inner.width.saturating_sub(2), 1);
    render_field(f, &mut app.prompt, field);
    draw_prompt_buttons(f, inner, hits, "ok");
}

pub(super) fn draw_picker(
    f: &mut Frame,
    app: &mut App,
    area: Rect,
    task: &std::path::Path,
    hits: &mut Hits,
) {
    let title = app
        .task_by_path(task)
        .map(|(n, _)| n.title.clone())
        .unwrap_or_default();
    let rect = centered(area, 60, 14);
    f.render_widget(Clear, rect);
    let block = overlay_block(
        format!(" move \"{}\" to ", truncate(&title, 40)),
        " enter move · esc cancel ".into(),
    );
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    hits.overlay = rect;
    hits.overlay_rows.clear();
    if inner.width < 5 || inner.height < 2 {
        return;
    }
    f.render_widget(
        Span::styled(" / ", Style::new().fg(accent())),
        Rect::new(inner.x, inner.y, 3, 1),
    );
    render_field(
        f,
        &mut app.picker_query,
        Rect::new(inner.x + 3, inner.y, inner.width - 3, 1),
    );
    let body = Rect::new(inner.x, inner.y + 1, inner.width, inner.height - 1);
    let cap = body.height as usize;
    let offset = app.picker_sel.saturating_sub(cap - 1);
    let mut lines = Vec::with_capacity(cap);
    for (i, dir) in app.picker_rows.iter().enumerate().skip(offset).take(cap) {
        let label = truncate(&app.store.folder_label(dir), inner.width as usize - 2);
        if i == app.picker_sel {
            lines.push(Line::from(vec![
                Span::styled(" ▎", Style::new().fg(accent())),
                Span::styled(
                    label,
                    Style::new().fg(accent()).add_modifier(Modifier::BOLD),
                ),
            ]));
        } else {
            lines.push(Line::from(Span::raw(format!("  {label}"))));
        }
        hits.overlay_rows.push((
            i,
            Rect::new(body.x, body.y + (i - offset) as u16, body.width, 1),
        ));
    }
    if app.picker_rows.is_empty() {
        lines.push(Line::from(Span::styled(
            "  no other folders",
            Style::new().fg(muted()),
        )));
    }
    f.render_widget(Paragraph::new(lines), body);
}

pub(super) fn draw_menu(f: &mut Frame, area: Rect, menu: &Menu, hits: &mut Hits) {
    let label_w = menu
        .items
        .iter()
        .map(|i| i.label.chars().count())
        .max()
        .unwrap_or(0);
    let has_keys = menu.items.iter().any(|i| i.key.is_some());
    // " label   k " + borders
    let inner_w = label_w + 2 + if has_keys { 4 } else { 0 };
    let w = (inner_w as u16 + 2).min(area.width);
    let h = (menu.items.len() as u16 + 2).min(area.height);
    let x = menu.at.x.min(area.right().saturating_sub(w));
    let y = if menu.at.y + 1 + h <= area.bottom() {
        menu.at.y + 1
    } else {
        menu.at.y.saturating_sub(h)
    };
    let rect = Rect::new(x, y.max(area.y), w, h);
    f.render_widget(Clear, rect);
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(border()))
        .style(Style::new().bg(surface()));
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    hits.overlay = rect;
    hits.overlay_rows.clear();
    let lines: Vec<Line> = menu
        .items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let selected = i == menu.sel;
            let base = if selected {
                Style::new().bg(surface_raised()).fg(accent())
            } else {
                Style::new()
            };
            let key = it
                .key
                .map(|k| {
                    if k == ' ' {
                        "␣".to_string()
                    } else {
                        k.to_string()
                    }
                })
                .unwrap_or_default();
            let pad = label_w.saturating_sub(it.label.chars().count());
            let mut spans = vec![Span::styled(
                format!(" {}{} ", it.label, " ".repeat(pad)),
                base,
            )];
            if has_keys {
                let key_style = if selected {
                    base
                } else {
                    Style::new().fg(muted())
                };
                spans.push(Span::styled(format!("{key:>3} "), key_style));
            }
            hits.overlay_rows
                .push((i, Rect::new(inner.x, inner.y + i as u16, inner.width, 1)));
            Line::from(spans)
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}

pub(super) fn draw_browser(f: &mut Frame, app: &mut App, area: Rect, hits: &mut Hits) {
    let dim_s = Style::new().fg(muted());
    let rect = centered(area, 66, 20);
    f.render_widget(Clear, rect);
    let title = if app.browser.first_run {
        " where are your tasks? "
    } else {
        " add folder "
    };
    let block = overlay_block(
        title.into(),
        " enter open · tab add this folder · alt+. hidden · esc ".into(),
    );
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    hits.overlay = rect;
    hits.overlay_rows.clear();
    hits.crumbs.clear();
    if inner.width < 10 || inner.height < 4 {
        return;
    }

    // Breadcrumb: ` / › home › roma › Documents `, each segment clickable.
    let mut spans: Vec<Span> = Vec::new();
    let mut x = inner.x + 1;
    let crumbs = app.browser.crumbs.clone();
    for (i, p) in crumbs.iter().enumerate() {
        let label = Browser::crumb_label(p);
        let last = i + 1 == crumbs.len();
        let style = if last {
            Style::new().add_modifier(Modifier::BOLD)
        } else {
            dim_s
        };
        let w = label.chars().count() as u16;
        hits.crumbs.push(Rect::new(x, inner.y, w, 1));
        spans.push(Span::styled(label, style));
        x += w;
        if !last {
            spans.push(Span::styled(" › ", dim_s));
            x += 3;
        }
    }
    f.render_widget(
        Line::from(spans),
        Rect::new(inner.x + 1, inner.y, inner.width - 2, 1),
    );

    // Filter field.
    let field_y = inner.y + 1;
    f.render_widget(
        Span::styled(" / ", dim_s),
        Rect::new(inner.x, field_y, 3, 1),
    );
    render_field(
        f,
        &mut app.browser.query,
        Rect::new(inner.x + 3, field_y, inner.width - 3, 1),
    );

    // Rows.
    let body = Rect::new(inner.x, inner.y + 2, inner.width, inner.height - 2);
    let cap = body.height as usize;
    let sel = app.browser.sel;
    let offset = sel.saturating_sub(cap - 1);
    let rows = app.browser.rows.clone();
    let here = config::contract_tilde(&app.browser.dir);
    let w = body.width as usize;
    let mut lines: Vec<Line> = Vec::with_capacity(cap);
    for (i, row) in rows.iter().enumerate().skip(offset).take(cap) {
        let base = if i == sel {
            Style::new().bg(surface_raised()).fg(accent())
        } else {
            Style::new()
        };
        let marker = Span::styled(
            if i == sel { "▎" } else { " " },
            if i == sel {
                Style::new().fg(accent())
            } else {
                dim_s
            },
        );
        let line = match row {
            DirRow::AddHere => {
                let text = format!(
                    " add this folder  {}",
                    truncate(&here, w.saturating_sub(20))
                );
                Line::from(vec![
                    marker,
                    Span::styled(
                        format!("{text:<w$}", w = w - 1),
                        base.add_modifier(Modifier::BOLD),
                    ),
                ])
            }
            DirRow::Up => Line::from(vec![
                marker,
                Span::styled(format!("{:<w$}", " ..", w = w - 1), base),
            ]),
            DirRow::Dir(d) => {
                let name = d
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let count = Browser::count_label(app.browser.count(d));
                let name_w = w.saturating_sub(count.chars().count() + 3);
                let name = truncate(&name, name_w);
                let pad = name_w.saturating_sub(name.chars().count());
                Line::from(vec![
                    marker,
                    Span::styled(format!(" {name}{}", " ".repeat(pad)), base),
                    Span::styled(format!("{count} "), if i == sel { base } else { dim_s }),
                ])
            }
            DirRow::CreateDefault => {
                let text = format!(
                    " create {}  (recommended)",
                    config::contract_tilde(&config::default_tasks_dir())
                );
                Line::from(vec![
                    marker,
                    Span::styled(
                        format!("{text:<w$}", w = w - 1),
                        base.add_modifier(Modifier::BOLD),
                    ),
                ])
            }
            DirRow::NewFolder => Line::from(vec![
                marker,
                Span::styled(
                    format!("{:<w$}", " + new folder here…", w = w - 1),
                    if i == sel { base } else { dim_s },
                ),
            ]),
        };
        lines.push(line);
        hits.overlay_rows.push((
            i,
            Rect::new(body.x, body.y + (i - offset) as u16, body.width, 1),
        ));
    }
    f.render_widget(Paragraph::new(lines), body);
}

pub(super) fn draw_batch(
    f: &mut Frame,
    _app: &App,
    area: Rect,
    edit: &crate::app::form::BatchEdit,
    hits: &mut Hits,
) {
    let n = edit.targets.len();
    let title = format!("edit {n} tasks — blank fields stay as they are");
    let w = (title.chars().count() as u16 + 4).max(52).min(area.width);
    let rect = centered(area, w, 11);
    f.render_widget(Clear, rect);
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(accent()))
        .style(Style::new().bg(surface()));
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    hits.overlay = rect;
    let mut row = |text: String, y: u16, style: Style| {
        f.render_widget(
            Span::styled(truncate(&text, inner.width as usize), style),
            Rect::new(inner.x, y, inner.width, 1),
        );
    };
    let style = |field: u8| {
        if edit.field == field {
            Style::new().fg(accent())
        } else {
            Style::new().fg(text_primary())
        }
    };
    row(title, inner.y, Style::new().fg(text_primary()));
    row(
        format!(
            " date      {}",
            if edit.date.is_empty() {
                "optional"
            } else {
                edit.date.as_str()
            }
        ),
        inner.y + 1,
        style(0),
    );
    row(
        format!(
            " time      {}",
            if edit.time.is_empty() {
                "optional"
            } else {
                edit.time.as_str()
            }
        ),
        inner.y + 2,
        style(1),
    );
    let pri = match edit.priority {
        None => "optional".to_string(),
        Some(None) => "none".to_string(),
        Some(Some(p)) => p.as_str().to_string(),
    };
    row(format!(" priority  {pri}"), inner.y + 3, style(2));
    let recur = match edit.recur {
        None => "optional".to_string(),
        Some(None) => "none".to_string(),
        Some(Some(r)) => r.as_str().to_string(),
    };
    row(format!(" repeats   {recur}"), inner.y + 4, style(3));
    let status = match edit.done {
        None => "optional",
        Some(false) => "open",
        Some(true) => "done",
    };
    row(format!(" status    {status}"), inner.y + 5, style(4));
    let folder = edit
        .folder
        .as_ref()
        .map(|p| {
            p.file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.display().to_string())
        })
        .unwrap_or_else(|| "optional".into());
    row(format!(" folder    {folder}"), inner.y + 6, style(5));
    if let Some(message) = &edit.error {
        row(message.clone(), inner.y + 7, Style::new().fg(err()));
    }
    row(
        "enter apply · ←/→ cycle · alt+d/t clear date/time · esc".into(),
        inner.y + 8,
        Style::new().fg(muted()),
    );
}
