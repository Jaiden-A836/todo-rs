//! Editor pane, markdown preview and the tag popup.

use super::*;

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
    if app.form.is_some() {
        draw_task_form(f, app, inner);
        return;
    }
    let Some(task) = app.current_task() else {
        centered_text(f, inner, vec!["no open tasks · ctrl+t to create".into()]);
        return;
    };
    let text = task.text.clone();
    let preview = app.active_tab().is_some_and(|t| t.preview) || in_trash;
    let wrap = app.cfg.editor.wrap;
    let highlight = app.cfg.editor.highlight;
    let native = app.cfg.editor.cursor != config::CursorShape::Drawn;

    let tab = app.active_tab_mut().expect("checked above");
    if preview {
        let md: Text = tui_markdown::from_str_with_options(
            &text,
            &tui_markdown::Options::new(MdStyle(highlight)),
        );
        let paragraph = Paragraph::new(md).wrap(Wrap { trim: false });
        // Scroll range comes from the *rendered* (wrapped) height, not the source line count,
        // and stops once the last line is on screen.
        let rendered = paragraph.line_count(inner.width);
        tab.preview_max = rendered.saturating_sub(inner.height as usize) as u16;
        tab.preview_scroll = tab.preview_scroll.min(tab.preview_max);
        f.render_widget(paragraph.scroll((tab.preview_scroll, 0)), inner);
        return;
    }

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

/// Markdown preview styles: the same colours as the editor's `markdown::Scheme` for the
/// given highlight mode.
#[derive(Clone, Copy, Debug)]
struct MdStyle(config::Highlight);

impl tui_markdown::StyleSheet for MdStyle {
    fn heading(&self, level: u8) -> Style {
        match (self.0, level) {
            (config::Highlight::Mono, _) => Style::new().add_modifier(Modifier::BOLD),
            (_, 1) => Style::new().fg(accent()).add_modifier(Modifier::BOLD),
            (_, 2) => Style::new().fg(accent()),
            _ => Style::new().fg(accent2()),
        }
    }
    fn heading_marker(&self, level: u8) -> &str {
        if level == 1 { "" } else { "#" }
    }
    fn code(&self) -> Style {
        match self.0 {
            config::Highlight::Color => Style::new().fg(code()).bg(surface_raised()),
            config::Highlight::Mono => Style::new().fg(muted()),
        }
    }
    fn link(&self) -> Style {
        let s = Style::new().add_modifier(Modifier::UNDERLINED);
        match self.0 {
            config::Highlight::Color => s.fg(muted()),
            config::Highlight::Mono => s,
        }
    }
    fn blockquote(&self) -> Style {
        let s = Style::new().add_modifier(Modifier::ITALIC);
        match self.0 {
            config::Highlight::Color => s.fg(muted()),
            config::Highlight::Mono => s,
        }
    }
    fn metadata_block(&self) -> Style {
        Style::new().fg(muted())
    }
    fn math_inline(&self) -> Style {
        Style::new()
    }
    fn math_display(&self) -> Style {
        Style::new()
    }
    fn table_header(&self) -> Style {
        Style::new().add_modifier(Modifier::BOLD)
    }
    fn table_border(&self) -> Style {
        Style::new().fg(border())
    }
    fn alert(&self, _kind: tui_markdown::AlertKind) -> Style {
        Style::new().fg(warn())
    }
}

fn draw_task_form(f: &mut Frame, app: &mut App, area: Rect) {
    use crate::app::form::{FormField, FormTarget, FormZone};
    app.form_zones.clear();
    let Some(form) = app.form.clone() else {
        return;
    };
    let label = Style::new().fg(muted());
    let value = Style::new().fg(text_primary());
    let active = Style::new().fg(accent()).add_modifier(Modifier::BOLD);
    let y0 = area.y;
    let w = area.width;
    let mut y = y0;
    let line = |f: &mut Frame, y: u16, text: String, style: Style| {
        if y < area.bottom() {
            f.render_widget(
                Span::styled(truncate(&text, w as usize), style),
                Rect::new(area.x, y, w, 1),
            );
        }
    };
    if form.batch {
        let n = form
            .rows
            .iter()
            .filter(|r| !r.name.trim().is_empty())
            .count();
        line(f, y, format!(" new tasks · {n} ready"), label);
        y += 1;
        let room = area.bottom().saturating_sub(y + 3) as usize;
        let start = form.row.saturating_sub(room / 2);
        for (i, row) in form.rows.iter().enumerate().skip(start).take(room.max(1)) {
            if y >= area.bottom() {
                break;
            }
            let on = i == form.row;
            let style = if on { active } else { value };
            let text = if on {
                match form.field {
                    FormField::Name => format!(" {:>2}  {}", i + 1, row.name),
                    FormField::Date => format!(" {:>2}  {}  date {}", i + 1, row.name, row.date),
                    FormField::Time => format!(" {:>2}  {}  time {}", i + 1, row.name, row.time),
                    FormField::Description => {
                        format!(" {:>2}  {}  {}", i + 1, row.name, row.description)
                    }
                }
            } else {
                format!(" {:>2}  {}", i + 1, row.name)
            };
            let rect = Rect::new(area.x, y, w, 1);
            f.render_widget(Span::styled(truncate(&text, w as usize), style), rect);
            app.form_zones.push(FormZone {
                rect,
                target: FormTarget::Batch(i, if on { form.field } else { FormField::Name }),
            });
            y += 1;
        }
    } else {
        line(
            f,
            y,
            if form.existing.is_some() {
                " edit task".into()
            } else {
                " new task".into()
            },
            label,
        );
        y += 1;
        let fields = [
            (FormField::Name, "name", form.name.as_str(), false),
            (FormField::Date, "date", form.date.as_str(), true),
            (FormField::Time, "time", form.time.as_str(), true),
            (
                FormField::Description,
                "description",
                form.description.as_str(),
                true,
            ),
        ];
        for (field, name, text, optional) in fields {
            if y >= area.bottom() {
                break;
            }
            let on = form.field == field;
            let shown = if text.is_empty() {
                if optional { "optional" } else { "" }
            } else {
                text
            };
            let style = if on {
                active
            } else if text.is_empty() {
                label
            } else {
                value
            };
            let text = format!(" {name:<12} {shown}");
            let h = if field == FormField::Description {
                3u16.min(area.bottom().saturating_sub(y))
            } else {
                1
            };
            let rect = Rect::new(area.x, y, w, h.max(1));
            f.render_widget(
                Span::styled(truncate(&text, w as usize), style),
                Rect::new(area.x, y, w, 1),
            );
            app.form_zones.push(FormZone {
                rect,
                target: FormTarget::Field(field),
            });
            y += h;
        }
    }
    if let Some(message) = &form.error {
        line(f, y, format!(" {message}"), Style::new().fg(err()));
        y += 1;
    }
    if y < area.bottom() {
        let hint = if form.batch {
            " enter new row · ctrl+enter save · esc cancel"
        } else if form.field == FormField::Description {
            " enter newline · ctrl+enter save · esc cancel"
        } else {
            " enter save · tab next field · esc cancel"
        };
        line(f, y, hint.into(), label);
        y += 1;
    }
    if y < area.bottom() {
        let save = Rect::new(area.x, y, 8.min(w), 1);
        let cancel = Rect::new(area.x + 9, y, 8.min(w.saturating_sub(9)), 1);
        f.render_widget(
            Span::styled(" save ", Style::new().fg(background()).bg(accent())),
            save,
        );
        f.render_widget(Span::styled(" cancel ", label), cancel);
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
