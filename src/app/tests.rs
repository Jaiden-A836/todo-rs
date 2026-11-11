//! Headless behaviour tests: drive `App` through `on_key`/`on_external` with a temp vault.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::time::SystemTime;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::*;
use crate::config::{Appearance, Config, Editor};
use crate::store::Store;
use crate::ui::theme::Palette;
use std::collections::BTreeMap;

/// Temp vault + app. The `Sender` keeps the watch channel open; drop order is irrelevant.
pub(super) struct Fixture {
    pub app: App,
    pub dir: PathBuf,
    _tx: Sender<PathBuf>,
}

pub(super) fn config(dir: &Path) -> Config {
    Config {
        roots: vec![dir.to_path_buf()],
        roots_fixed: false,
        first_run: false,
        path: None,
        auto_catch_up_recurring: true,
        appearance: Appearance::default(),
        editor: Editor::default(),
        keys: BTreeMap::new(),
        theme: Palette::default(),
    }
}

pub(super) fn fixture(tasks: &[(&str, &str)]) -> Fixture {
    let dir = std::env::temp_dir().join(format!(
        "todo-rs-app-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    for (name, text) in tasks {
        fs::write(dir.join(name), text).unwrap();
    }
    let store = Store::load(std::slice::from_ref(&dir)).unwrap();
    let (tx, rx) = channel();
    let app = App::new(config(&dir), store, rx, Vec::new());
    Fixture { app, dir, _tx: tx }
}

pub(super) fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}
pub(super) fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}
pub(super) fn alt(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::ALT)
}
pub(super) fn type_str(app: &mut App, s: &str) {
    for c in s.chars() {
        app.on_key(key(KeyCode::Char(c)));
    }
}

fn task_path(app: &App, name: &str) -> PathBuf {
    app.store
        .tasks
        .iter()
        .map(|n| n.path.clone())
        .find(|p| p.file_name().is_some_and(|f| f == name))
        .unwrap_or_else(|| panic!("no task {name}"))
}

/// Visible-list index of the task called `name`.
fn list_index(app: &App, name: &str) -> usize {
    let p = task_path(app, name);
    app.visible
        .iter()
        .position(|&i| app.store.tasks[i].path == p)
        .unwrap()
}

fn open_pinned(app: &mut App, name: &str) {
    app.focus = Pane::List;
    let i = list_index(app, name);
    app.select_list(i);
    app.pin_active();
    app.form = None;
    app.focus = Pane::Editor;
    if let Some(t) = app.active_tab_mut() {
        t.preview = false;
    }
}

fn line(app: &App, row: usize) -> String {
    app.tabs[app.active]
        .editor
        .lines
        .get(RowIndex::new(row))
        .map(|l| l.iter().collect())
        .unwrap_or_default()
}

#[test]
fn enter_pins_the_preview_tab() {
    let mut f = fixture(&[("a.md", "# A\n"), ("b.md", "# B\n")]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.select_list(0);
    assert_eq!(app.tabs.len(), 1);
    assert!(!app.tabs[0].pinned);
    app.on_key(key(KeyCode::Enter));
    assert!(app.tabs[0].pinned);
    assert_eq!(app.focus, Pane::Editor);
}

#[test]
fn selecting_another_task_replaces_the_preview_tab() {
    let mut f = fixture(&[("a.md", "# A\n"), ("b.md", "# B\n")]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.select_list(0);
    app.select_list(1);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].path, app.store.tasks[app.visible[1]].path);
}

#[test]
fn editing_pins_and_autosave_renames_by_title() {
    let mut f = fixture(&[("untitled.md", "# \n")]);
    let app = &mut f.app;
    open_pinned(app, "untitled.md");
    app.tabs[0].editor.cursor = Index2::new(0, 2);
    type_str(app, "Groceries");
    assert!(app.tabs[0].dirty && app.tabs[0].pinned);
    app.save_tab(0);
    assert_eq!(app.tabs[0].path, f.dir.join("groceries.md"));
    assert!(!f.dir.join("untitled.md").exists());
}

#[test]
fn trash_after_title_change_uses_the_renamed_path() {
    let mut f = fixture(&[("untitled.md", "# \n")]);
    let app = &mut f.app;
    open_pinned(app, "untitled.md");
    app.tabs[0].editor.cursor = Index2::new(0, 2);
    type_str(app, "Groceries");
    app.focus = Pane::List;
    app.on_key(key(KeyCode::Char('d')));
    assert_eq!(app.store.tasks.len(), 1);
    app.on_key(key(KeyCode::Char('y')));
    assert!(app.store.tasks.is_empty());
    assert_eq!(app.store.trash.len(), 1);
    assert!(f.dir.join(".Trash/groceries.md").exists());
    assert!(app.tabs.is_empty());
}

#[test]
fn close_tab_keeps_the_active_task() {
    let mut f = fixture(&[("a.md", "# A\n"), ("b.md", "# B\n"), ("c.md", "# C\n")]);
    let app = &mut f.app;
    app.focus = Pane::List;
    for i in 0..3 {
        app.select_list(i);
        app.pin_active();
    }
    assert_eq!(app.tabs.len(), 3);
    assert_eq!(app.active, 2);
    let p = app.tabs[2].path.clone();
    app.close_tab(0);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.tabs[app.active].path, p);
}

#[test]
fn session_roundtrip_keeps_tab_order_and_pinning() {
    let mut f = fixture(&[("a.md", "# A\n"), ("b.md", "# B\n")]);
    let (a, b) = (task_path(&f.app, "a.md"), task_path(&f.app, "b.md"));
    let app = &mut f.app;
    app.push_tab(a.clone(), false);
    app.push_tab(b.clone(), true);
    app.active = 1;
    app.sort = SortMode::Title;
    app.collapsed.insert(TAGS_KEY.into());
    let s = app.session_snapshot();

    let store = Store::load(&[f.dir.clone()]).unwrap();
    let (_tx, rx) = channel();
    let mut app = App::new(config(&f.dir), store, rx, Vec::new());
    app.apply_session(s);
    assert_eq!(app.tabs.len(), 2);
    assert!(app.tabs[0].path == a && !app.tabs[0].pinned);
    assert!(app.tabs[1].path == b && app.tabs[1].pinned);
    assert_eq!(app.active, 1);
    assert_eq!(app.sort, SortMode::Title);
    assert!(app.collapsed.contains(TAGS_KEY));
}

#[test]
fn enter_continues_and_ends_lists() {
    let mut f = fixture(&[("t.md", "# T\n\n- item")]);
    let app = &mut f.app;
    open_pinned(app, "t.md");
    app.tabs[0].editor.cursor = Index2::new(2, 6);
    app.on_key(key(KeyCode::Enter));
    assert_eq!(line(app, 3), "- ");
    app.on_key(key(KeyCode::Enter));
    assert_eq!(line(app, 3), "");
    assert_eq!(app.tabs[0].editor.lines.len(), 4);
}

#[test]
fn alt_x_toggles_the_checkbox() {
    let mut f = fixture(&[("t.md", "- [ ] task")]);
    let app = &mut f.app;
    open_pinned(app, "t.md");
    app.tabs[0].editor.cursor = Index2::new(0, 0);
    app.on_key(alt(KeyCode::Char('x')));
    assert!(line(app, 0).starts_with("- [x] "));
    app.on_key(alt(KeyCode::Char('x')));
    assert!(line(app, 0).starts_with("- [ ] "));
}

#[test]
fn space_in_list_toggles_completion_and_advances_recurring_due_dates() {
    let mut f = fixture(&[
        ("a.md", "# A\n"),
        (
            "b.md",
            "+++\ndue = \"2099-01-01\"\nrecur = \"weekly\"\n+++\n\n# B\n",
        ),
    ]);
    let app = &mut f.app;
    app.focus = Pane::List;

    let i = list_index(app, "a.md");
    app.select_list(i);
    app.on_key(key(KeyCode::Char(' ')));
    let a = app
        .store
        .tasks
        .iter()
        .find(|t| t.path.file_name().unwrap() == "a.md")
        .unwrap();
    assert!(a.done);
    app.on_key(key(KeyCode::Char(' ')));
    let a = app
        .store
        .tasks
        .iter()
        .find(|t| t.path.file_name().unwrap() == "a.md")
        .unwrap();
    assert!(!a.done);

    // A recurring task advances its due date instead of being marked done.
    let i = list_index(app, "b.md");
    app.select_list(i);
    app.on_key(key(KeyCode::Char(' ')));
    let b = app
        .store
        .tasks
        .iter()
        .find(|t| t.path.file_name().unwrap() == "b.md")
        .unwrap();
    assert!(!b.done);
    assert_eq!(b.due, chrono::NaiveDate::from_ymd_opt(2099, 1, 8));
}

#[test]
fn ctrl_t_opens_a_form_and_enter_creates_a_named_task() {
    let mut f = fixture(&[("a.md", "# A\n")]);
    let app = &mut f.app;
    open_pinned(app, "a.md");
    app.on_key(ctrl('t'));
    assert_eq!(app.store.tasks.len(), 1);
    assert!(app.form.is_some());
    type_str(app, "Buy milk");
    app.on_key(key(KeyCode::Enter));
    assert!(app.form.is_none());
    assert!(app.store.tasks.iter().any(|t| t.title == "Buy milk"));
    assert!(
        app.store
            .tasks
            .iter()
            .any(|t| t.title == "Buy milk" && !t.id.is_empty())
    );
}

#[test]
fn external_delete_of_a_dirty_tab_recreates_the_file() {
    let mut f = fixture(&[("a.md", "# A\n")]);
    let app = &mut f.app;
    open_pinned(app, "a.md");
    let path = app.tabs[0].path.clone();
    app.tabs[0].editor.cursor = Index2::new(0, 0);
    type_str(app, "x");
    assert!(app.tabs[0].dirty);
    fs::remove_file(&path).unwrap();
    app.on_external(path.clone());
    assert!(path.exists());
    assert!(fs::read_to_string(&path).unwrap().starts_with('x'));
    assert!(!app.tabs[0].dirty);
}

#[test]
fn confirm_overlay_swallows_pane_keys() {
    let mut f = fixture(&[("a.md", "# A\n"), ("b.md", "# B\n")]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.overlay = Overlay::Confirm(ConfirmAction::Purge(PathBuf::from("/nope")));
    app.on_key(key(KeyCode::Char('j')));
    assert!(matches!(app.overlay, Overlay::Confirm(_)));
    assert_eq!(app.list_sel, 0);
    app.on_key(key(KeyCode::Esc));
    assert_eq!(app.overlay, Overlay::None);
    app.on_key(key(KeyCode::Char('j')));
    assert_eq!(app.list_sel, 1);
}

#[test]
fn alt_period_switches_tabs_from_the_editor() {
    let mut f = fixture(&[("a.md", "# A\n"), ("b.md", "# B\n")]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.select_list(0);
    app.pin_active();
    app.select_list(1);
    app.pin_active();
    app.activate_tab(0);
    app.focus = Pane::Editor;
    app.on_key(alt(KeyCode::Char('.')));
    assert_eq!(app.active, 1);
    app.on_key(alt(KeyCode::Char(',')));
    assert_eq!(app.active, 0);
}

/// Render once so the editor knows its screen area, then drag-select `cols` chars on
/// editor line `row` (emacs keys).
fn drag_select(app: &mut App, row: u16, cols: u16) {
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    let mut term = ratatui::Terminal::new(TestBackend::new(100, 20)).unwrap();
    term.draw(|fr| app.hits = crate::ui::draw(fr, app)).unwrap();
    let ev = |kind, col, row| MouseEvent {
        kind,
        column: col,
        row,
        modifiers: KeyModifiers::NONE,
    };
    let (x, y) = (app.hits.editor.x, app.hits.editor.y + row);
    app.on_mouse(ev(MouseEventKind::Down(MouseButton::Left), x, y));
    // Several drag events: each one must extend the selection, not restart it.
    app.on_mouse(ev(MouseEventKind::Drag(MouseButton::Left), x + 1, y));
    app.on_mouse(ev(MouseEventKind::Drag(MouseButton::Left), x + cols - 1, y));
    app.on_mouse(ev(MouseEventKind::Up(MouseButton::Left), x + cols - 1, y));
    let ed = &app.tabs[app.active].editor;
    let sel = ed.selection.as_ref().expect("selection");
    assert_eq!((sel.start().col, sel.end().col), (0, cols as usize - 1));
    assert_eq!(ed.mode, EditorMode::Insert);
}

#[test]
fn menu_cut_removes_the_mouse_selection() {
    let mut f = fixture(&[("a.md", "# A\n\nline one here\n")]);
    let app = &mut f.app;
    app.sidebar = false;
    open_pinned(app, "a.md");
    drag_select(app, 2, 8);
    app.open_menu(Position::new(app.hits.editor.x + 5, app.hits.editor.y + 2));
    app.on_key(key(KeyCode::Char('x')));
    assert_eq!(line(app, 2), " here");
    assert!(app.tabs[0].dirty);
    // The editor is still usable afterwards.
    type_str(app, "Z");
    assert_eq!(line(app, 2), "Z here");
}

#[test]
fn typing_replaces_and_backspace_deletes_the_mouse_selection() {
    let mut f = fixture(&[("a.md", "# A\n\nline one here\n")]);
    let app = &mut f.app;
    app.sidebar = false;
    open_pinned(app, "a.md");
    drag_select(app, 2, 4);
    app.on_key(key(KeyCode::Backspace));
    assert_eq!(line(app, 2,), " one here");
    drag_select(app, 2, 4);
    type_str(app, "X");
    assert_eq!(line(app, 2), "X here");
    drag_select(app, 2, 1);
    app.on_key(key(KeyCode::Right));
    assert!(app.tabs[0].editor.selection.is_none());
    assert_eq!(line(app, 2), "X here");
}

#[test]
fn external_rename_retargets_a_clean_tab() {
    let mut f = fixture(&[("a.md", "# A\n")]);
    let (a, b) = (f.dir.join("a.md"), f.dir.join("b.md"));
    let app = &mut f.app;
    open_pinned(app, "a.md");
    fs::rename(&a, &b).unwrap();
    fs::write(&b, "# B\n").unwrap();
    app.on_external_batch(vec![a.clone(), b.clone()]);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].path, b);
    assert_eq!(line(app, 0), "# B");
    assert!(!app.tabs[0].dirty);

    // A file that merely appeared in an earlier batch is not a rename target.
    fs::write(f.dir.join("c.md"), "# C\n").unwrap();
    app.on_external_batch(vec![f.dir.join("c.md")]);
    fs::remove_file(&b).unwrap();
    app.on_external_batch(vec![b.clone()]);
    assert!(app.tabs.is_empty());
}

#[test]
fn external_rename_of_a_dirty_tab_keeps_the_edits_as_a_conflict_copy() {
    let mut f = fixture(&[("a.md", "# A\n")]);
    let (a, b) = (f.dir.join("a.md"), f.dir.join("b.md"));
    let app = &mut f.app;
    open_pinned(app, "a.md");
    app.tabs[0].editor.cursor = Index2::new(0, 3);
    type_str(app, "x");
    fs::rename(&a, &b).unwrap();
    fs::write(&b, "# B\n").unwrap();
    app.on_external_batch(vec![a.clone(), b.clone()]);
    assert_eq!(app.tabs[0].path, b);
    assert_eq!(line(app, 0), "# B");
    assert!(!app.tabs[0].dirty);
    let copies: Vec<_> = fs::read_dir(&f.dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains("conflict"))
        .collect();
    assert_eq!(copies.len(), 1);
    assert_eq!(
        fs::read_to_string(f.dir.join(&copies[0])).unwrap(),
        "# Ax\n"
    );
    assert!(app.status.as_ref().unwrap().text.contains("conflict"));
}

#[test]
fn highlight_setting_switches_live() {
    use crate::app::settings::SettingId;
    use crate::ui::theme::{code, muted};
    let mut f = fixture(&[("a.md", "# A\n\n`c`\n")]);
    let app = &mut f.app;
    open_pinned(app, "a.md");
    let fg_at = |app: &App, row, col| {
        let at = Index2::new(row, col);
        app.tabs[0]
            .editor
            .highlights
            .iter()
            .find(|h| h.start <= at && at <= h.end)
            .unwrap_or_else(|| panic!("no highlight at {row}:{col}"))
            .style
            .fg
    };
    assert_eq!(fg_at(app, 2, 1), Some(code()));
    app.set_choice(SettingId::Highlight, 1);
    assert_eq!(fg_at(app, 2, 1), Some(muted()));
    app.set_choice(SettingId::Highlight, 0);
    assert_eq!(fg_at(app, 2, 1), Some(code()));
}

#[test]
fn paste_creates_one_task_per_line_and_esc_discards() {
    let mut f = fixture(&[]);
    let app = &mut f.app;
    app.on_key(key(KeyCode::Char('B')));
    app.form_paste("Finish math homework\nStudy biology\n\nClean room\n".into());
    let n = app
        .form
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .filter(|r| !r.name.trim().is_empty())
        .count();
    assert_eq!(n, 3);
    app.on_key(key(KeyCode::Esc));
    assert!(app.form.is_none());
    assert!(app.store.tasks.is_empty());
    app.on_key(key(KeyCode::Char('B')));
    app.form_paste("One\nTwo\n".into());
    app.on_key(ctrl('s'));
    assert_eq!(app.store.tasks.len(), 2);
    let titles: Vec<_> = app.store.tasks.iter().map(|t| t.title.as_str()).collect();
    assert!(titles.contains(&"One") && titles.contains(&"Two"));
}

#[test]
fn batch_form_sets_priority_on_the_current_row() {
    let mut f = fixture(&[]);
    let app = &mut f.app;
    app.on_key(key(KeyCode::Char('B')));
    app.form_paste("One\nTwo\n".into());
    app.form.as_mut().unwrap().row = 0;
    app.form_click(form::FormTarget::Pick(form::FormField::Priority, 3));
    app.on_key(ctrl('s'));
    let one = app.store.tasks.iter().find(|t| t.title == "One").unwrap();
    let two = app.store.tasks.iter().find(|t| t.title == "Two").unwrap();
    assert_eq!(one.priority, Some(crate::task::Priority::High));
    assert_eq!(two.priority, None);
    assert!(!one.id.is_empty());
}

#[test]
fn selection_completes_and_date_edit_leaves_names() {
    let mut f = fixture(&[
        ("a.md", "# Alpha\n\nkeep a\n"),
        ("b.md", "# Beta\n\nkeep b\n"),
    ]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.on_key(key(KeyCode::Char('V')));
    assert_eq!(app.selected.len(), 2);
    app.on_key(key(KeyCode::Char(' ')));
    assert!(app.store.tasks.iter().all(|t| t.done));
    app.on_key(key(KeyCode::Char('V')));
    app.on_key(key(KeyCode::Char('e')));
    type_str(app, "2026-12-01");
    app.on_key(key(KeyCode::Enter));
    assert!(app.store.tasks.iter().all(|t| t.due.is_some()));
    assert!(
        app.store
            .tasks
            .iter()
            .any(|t| t.title == "Alpha" && t.description().contains("keep a"))
    );
    assert!(
        app.store
            .tasks
            .iter()
            .any(|t| t.title == "Beta" && t.description().contains("keep b"))
    );
}

#[test]
fn clearing_a_date_keeps_the_task() {
    let mut f = fixture(&[(
        "a.md",
        "+++\ndue = \"2026-01-02\"\n+++\n\n# Dated\n\nbody\n",
    )]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.select_list(0);
    app.on_key(key(KeyCode::Enter));
    assert_eq!(app.form.as_ref().unwrap().date, "2026-01-02");
    app.on_key(key(KeyCode::Tab));
    app.on_key(key(KeyCode::Backspace));
    app.on_key(key(KeyCode::Backspace));
    app.on_key(key(KeyCode::Backspace));
    app.on_key(key(KeyCode::Backspace));
    app.on_key(key(KeyCode::Backspace));
    app.on_key(key(KeyCode::Backspace));
    app.on_key(key(KeyCode::Backspace));
    app.on_key(key(KeyCode::Backspace));
    app.on_key(key(KeyCode::Backspace));
    app.on_key(key(KeyCode::Backspace));
    assert!(app.form.as_ref().unwrap().date.is_empty());
    app.on_key(ctrl('s'));
    let task = &app.store.tasks[0];
    assert_eq!(task.title, "Dated");
    assert!(task.due.is_none());
    assert!(task.description().contains("body"));
}

#[test]
fn trash_one_confirms_and_esc_keeps_the_task() {
    let mut f = fixture(&[("a.md", "# A\n")]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.on_key(key(KeyCode::Char('d')));
    assert_eq!(app.store.tasks.len(), 1);
    assert!(matches!(
        app.overlay,
        Overlay::Confirm(ConfirmAction::TrashMany(ref p)) if p.len() == 1
    ));
    app.on_key(key(KeyCode::Esc));
    assert_eq!(app.store.tasks.len(), 1);
    assert!(app.store.trash.is_empty());
    app.on_key(key(KeyCode::Char('d')));
    app.on_key(key(KeyCode::Char('y')));
    assert!(app.store.tasks.is_empty());
    assert_eq!(app.store.trash.len(), 1);
}

#[test]
fn trash_many_confirms_before_deleting() {
    let mut f = fixture(&[("a.md", "# A\n"), ("b.md", "# B\n")]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.on_key(key(KeyCode::Char('V')));
    app.on_key(key(KeyCode::Char('d')));
    assert_eq!(app.store.tasks.len(), 2);
    assert!(matches!(
        app.overlay,
        Overlay::Confirm(ConfirmAction::TrashMany(_))
    ));
    app.on_key(key(KeyCode::Esc));
    assert_eq!(app.store.tasks.len(), 2);
    app.on_key(key(KeyCode::Char('d')));
    app.on_key(key(KeyCode::Char('y')));
    assert!(app.store.tasks.is_empty());
    assert_eq!(app.store.trash.len(), 2);
}

#[test]
fn dragging_the_separator_resizes_the_sidebar() {
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    let mut f = fixture(&[("a.md", "# A\n")]);
    let app = &mut f.app;
    let mut term = ratatui::Terminal::new(TestBackend::new(100, 20)).unwrap();
    term.draw(|fr| app.hits = crate::ui::draw(fr, app)).unwrap();
    let ev = |kind, col| MouseEvent {
        kind,
        column: col,
        row: 5,
        modifiers: KeyModifiers::NONE,
    };
    let sep = app.hits.separator.x + 1;
    assert_eq!(sep, 32);
    app.on_mouse(ev(MouseEventKind::Down(MouseButton::Left), sep));
    app.on_mouse(ev(MouseEventKind::Drag(MouseButton::Left), sep + 6));
    assert_eq!(app.cfg.appearance.sidebar_width, 38);
    // Redraw moves the separator; the next drag is still relative to the sidebar's left edge.
    term.draw(|fr| app.hits = crate::ui::draw(fr, app)).unwrap();
    assert_eq!(app.hits.separator.x + 1, 38);
    app.on_mouse(ev(MouseEventKind::Drag(MouseButton::Left), 90));
    assert_eq!(app.cfg.appearance.sidebar_width, 48);
    app.on_mouse(ev(MouseEventKind::Drag(MouseButton::Left), 3));
    assert_eq!(app.cfg.appearance.sidebar_width, 24);
    app.on_mouse(ev(MouseEventKind::Up(MouseButton::Left), 3));
    assert!(app.sidebar_drag.is_none());
    // Clicks off the separator do not start a drag.
    app.on_mouse(ev(MouseEventKind::Down(MouseButton::Left), 60));
    assert!(app.sidebar_drag.is_none());
}

#[test]
fn ctrl_c_copies_and_does_not_quit() {
    let mut f = fixture(&[("a.md", "# A\n")]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.on_key(ctrl('c'));
    assert!(!app.quit);
    app.on_key(ctrl('q'));
    assert!(app.quit);
}

fn screen(term: &ratatui::Terminal<ratatui::backend::TestBackend>) -> String {
    let buf = term.backend().buffer();
    let mut out = String::new();
    for y in 0..buf.area.height {
        for x in 0..buf.area.width {
            out.push_str(buf[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

#[test]
fn task_view_hides_internal_id_and_form_preserves_it() {
    let id = "abc123deadbeef";
    let text = format!(
        "+++\nid = \"{id}\"\ndue = \"2026-11-02\"\npriority = \"high\"\n+++\n\n# Secret\n\nbody\n"
    );
    let mut f = fixture(&[("a.md", &text)]);
    let app = &mut f.app;
    app.select_list(0);
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(90, 24)).unwrap();
    term.draw(|fr| app.hits = crate::ui::draw(fr, app)).unwrap();
    let shown = screen(&term);
    assert!(!shown.contains(id), "{shown}");
    assert!(shown.contains("Secret"), "{shown}");
    assert!(shown.contains("priority"), "{shown}");
    assert!(shown.contains("high"), "{shown}");
    app.focus = Pane::List;
    app.on_key(key(KeyCode::Enter));
    let form = app.form.as_ref().unwrap();
    assert_eq!(form.id, id);
    assert_eq!(form.name, "Secret");
    assert!(!form.description.contains(id));
    app.on_key(key(KeyCode::Tab));
    app.on_key(key(KeyCode::Tab));
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.form.as_ref().unwrap().field, form::FormField::Priority);
    app.on_key(key(KeyCode::Right));
    assert_eq!(app.form.as_ref().unwrap().priority, None);
    app.on_key(key(KeyCode::Right));
    assert_eq!(
        app.form.as_ref().unwrap().priority,
        Some(crate::task::Priority::Low)
    );
    app.on_key(ctrl('s'));
    assert!(app.form.is_none());
    assert_eq!(app.store.tasks[0].id, id);
    assert_eq!(
        app.store.tasks[0].priority,
        Some(crate::task::Priority::Low)
    );
    assert_eq!(app.store.tasks[0].title, "Secret");
}

#[test]
fn source_editor_loads_body_without_internal_id() {
    let id = "abc123deadbeef";
    let text = format!("+++\nid = \"{id}\"\n+++\n\n# Secret\n\nbody\n");
    let mut f = fixture(&[("a.md", &text)]);
    let app = &mut f.app;
    open_pinned(app, "a.md");
    assert!(!line(app, 0).contains(id));
    assert_eq!(line(app, 0), "# Secret");
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(90, 24)).unwrap();
    term.draw(|fr| app.hits = crate::ui::draw(fr, app)).unwrap();
    let shown = screen(&term);
    assert!(!shown.contains(id), "{shown}");
}

#[test]
fn form_rejects_invalid_date_and_time_without_date() {
    let mut f = fixture(&[("a.md", "# Keep\n")]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.select_list(0);
    app.on_key(key(KeyCode::Enter));
    app.on_key(key(KeyCode::Tab));
    type_str(app, "not-a-date");
    app.on_key(ctrl('s'));
    assert!(
        app.form
            .as_ref()
            .unwrap()
            .error
            .as_ref()
            .is_some_and(|e| e.contains("invalid date")),
        "{:?}",
        app.form.as_ref().unwrap().error
    );
    assert!(app.store.tasks[0].due.is_none());
    app.form.as_mut().unwrap().date.clear();
    app.form.as_mut().unwrap().field = form::FormField::Time;
    app.form.as_mut().unwrap().time = "19:30".into();
    app.on_key(ctrl('s'));
    assert!(
        app.form
            .as_ref()
            .unwrap()
            .error
            .as_ref()
            .is_some_and(|e| e.contains("requires a due date")),
        "{:?}",
        app.form.as_ref().unwrap().error
    );
    assert_eq!(app.store.tasks[0].title, "Keep");
}

#[test]
fn dest_allowed_rejects_the_same_folder() {
    let file = PathBuf::from("/tmp/tasks/a.md");
    let folder = PathBuf::from("/tmp/tasks");
    assert!(!dest_allowed(std::slice::from_ref(&file), &folder));
    assert!(dest_allowed(
        std::slice::from_ref(&file),
        Path::new("/tmp/other")
    ));
}

#[test]
fn dropping_a_task_on_a_folder_moves_it() {
    let mut f = fixture(&[("a.md", "# A\n")]);
    let dest = f.dir.join("work");
    fs::create_dir_all(&dest).unwrap();
    f.app.store = Store::load(std::slice::from_ref(&f.dir)).unwrap();
    f.app.refresh();
    let src = task_path(&f.app, "a.md");
    f.app.begin_drag_for_test(src.clone());
    f.app.finish_drop_for_test(dest.clone());
    assert!(dest.join("a.md").exists());
    assert!(!src.exists());
}

#[test]
fn new_task_in_prefills_folder_and_dir() {
    let mut f = fixture(&[("a.md", "# A\n")]);
    let dest = f.dir.join("work");
    fs::create_dir_all(&dest).unwrap();
    f.app.store = Store::load(std::slice::from_ref(&f.dir)).unwrap();
    f.app.refresh();
    f.app.new_task_in(Some(dest.clone()), None);
    let form = f.app.form.as_ref().unwrap();
    assert_eq!(form.dir, dest);
    assert_eq!(form.folder, dest);
}

#[test]
fn quick_add_title_sets_schedule_on_create() {
    let mut f = fixture(&[]);
    let app = &mut f.app;
    app.focus = Pane::List;
    app.on_key(ctrl('t'));
    type_str(app, "Buy milk +3d high");
    app.on_key(key(KeyCode::Enter));
    let task = app
        .store
        .tasks
        .iter()
        .find(|t| t.title == "Buy milk")
        .expect("created");
    let today = chrono::Local::now().date_naive();
    assert_eq!(task.due, Some(today + chrono::Duration::days(3)));
    assert_eq!(task.priority, Some(task::Priority::High));
}

#[test]
fn catch_up_advances_overdue_recurring_on_open() {
    let yesterday = chrono::Local::now().date_naive() - chrono::Duration::days(3);
    let body = format!(
        "+++\ndue = \"{}\"\nrecur = \"daily\"\n+++\n\n# Water\n",
        yesterday.format("%Y-%m-%d")
    );
    let f = fixture(&[("water.md", &body)]);
    let today = chrono::Local::now().date_naive();
    let task = f
        .app
        .store
        .tasks
        .iter()
        .find(|t| t.title == "Water")
        .unwrap();
    assert_eq!(task.due, Some(today));
    assert!(!task.done);
}
