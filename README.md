# todo-rs

A lightweight, offline-first terminal task manager. todo-rs stores every task as a
plain Markdown file on your own disk — no accounts, no cloud, no background daemon —
and gives you a fast hybrid interface for managing them: a mouse-and-keyboard TUI for
day-to-day use, and a scriptable CLI for everything else.

todo-rs is a sibling project to [notes-rs](https://github.com/Jaiden-A836/notes-rs),
reusing its TUI, storage and theming and adapting them for scheduled, completable tasks
instead of free-form notes.

## Installing

Recommended (detects your OS/CPU/package manager, installs OCR build libs when
available, then builds and installs the binary):

```bash
git clone https://github.com/Jaiden-A836/todo-rs
cd todo-rs
./install.sh
```

Useful flags:

```bash
./install.sh --deps-only   # system packages / rustup only
./install.sh --no-ocr      # skip Tesseract; text ingest still works
./install.sh -y            # non-interactive sudo for apt/dnf/pacman/…
```

Manual build:

```bash
cargo build --release                # default: OCR enabled
cargo build --release --no-default-features   # without OCR
./target/release/todo-rs
```

Requires a recent stable Rust toolchain (edition 2024). Image OCR is a Cargo
feature (`ocr`, on by default) that links system Tesseract + Leptonica; the
install script installs those through Homebrew, apt, dnf, pacman, zypper, or apk.

## Launching

```bash
todo-rs                  # open the TUI (asks where your tasks live, the first time)
todo-rs ~/todos           # open / add the recommended cross-device vault root
todo-rs --dir /tmp/demo   # open a folder for this session only, without touching config
```

The first-run default folder is `~/todos`. For cross-machine sync, keep that directory as a
private Git clone (see [Jaiden-A836/todos](https://github.com/Jaiden-A836/todos) when using
the companion vault) and pull/push between computers. `README.md` and similar repo docs in
the vault root are ignored so they do not become tasks. App settings stay in the local
`todo-rs` config directory and are not part of the vault.

## The basics

Creating a task only ever requires a title — everything else (due date, time, priority,
description, recurrence) is optional and can be added later or never at all.

- **Create**: `ctrl+t` opens a task form on the name field. Type a name and press
  `enter` — date, time, and description are optional. Schedule tokens in the title
  (`friday`, `+3d`, `5pm`, `high`, `weekly`, `next week`) are parsed automatically.
  `tab` moves between fields. Paste several lines (or press `B`) to create one task
  per line; `ctrl+d` removes a batch row; `ctrl+enter` saves the batch and `esc`
  cancels it.
- **Complete / reopen**: select a task in the list and press `space`, or click its
  `[ ]`/`[x]` checkbox. A task with a recurrence instead advances its due date and stays
  open (same in the form Status field and `todo-rs done`). Overdue recurring tasks are
  caught up to today when the app opens (toggle under Settings → appearance).
- **View / edit**: selecting a task shows its fields (name, date, time, priority,
  status, folder, notes). `enter` or `l` edits them with date steppers, choice
  chips, and text fields. Internal file ids stay hidden. `esc` cancels; `ctrl+s`
  or **save** writes.
- **Delete**: `d` moves a task to `.Trash`; `u` undoes that within a few seconds; `r`
  restores a trashed task.
- **Organize**: folders under each root are categories — `N`/`R`/`D` on the folder tree
  create, rename and delete them. `#tags` typed anywhere in a task's text are a second,
  lighter-weight way to group tasks across folders.

### Scheduling a task

Due date, time, priority and recurrence live in an optional block at the top of a
task's file:

```
+++
due = "2026-11-02"
time = "19:30"
priority = "high"
recur = "weekly"
+++

# Water the plants

Front porch too.
```

The TUI sets these through the task form, not by editing that block as text. The
CLI flags (`--due`, `--time`, `--priority`, `--recur`) write the same fields.
Invalid values are rejected. Every field is independent and optional.

### Sidebar views

The sidebar lists, in order: **Today**, **Upcoming**, **Overdue**, **Unscheduled**,
**All tasks**, **Completed**, your folders, **Trash**, and (once any task has one)
your `#tags`. These are views over the same tasks, not copies. Each shows a live
count; Overdue is highlighted in red, Today in amber. A date-only task stays in
Today until that local date has passed. A task with a time today moves to Overdue
once that time has passed. Completed and cancelled-recurrence tasks drop out of
Today/Upcoming/Overdue automatically. Unscheduled is every incomplete task with no
due date. A task in a folder still appears in Today when it is due today.

## Keyboard & mouse

| Key | Action |
| --- | --- |
| `ctrl+t` | New task |
| `ctrl+l` | Toggle preview / edit |
| `ctrl+w` | Close tab |
| `alt+.` / `alt+,` | Next / previous tab |
| `1`–`9` | Jump to tab (outside the editor) |
| `ctrl+b` | Toggle sidebar |
| `tab` / `shift+tab` | Next / previous pane |
| `F2` | Settings |
| `F1` or `?` | Help |
| `ctrl+c` / `ctrl+x` / `ctrl+v` | Copy / cut / paste |
| `ctrl+q` or `q` (list/tree) | Quit |

**Task list**: `j`/`k` move, `enter`/`l` edit the structured fields, `space`
complete/reopen, `v` select, `V` select all visible, `J`/`K` extend the selection,
`e` batch-edit date/time/priority/recur/status/folder on the selection (blank fields
are left alone; `alt+d` / `alt+t` clear date/time), `/` search, `d` trash (asks with
`y`/`n`), `u` undo, `r` restore, `m` move to folder, `B` batch create, `I` ingest
checklist file, `s` cycle sort, `gg`/`G` top/bottom.

**Folder tree**: `enter` filter, `space` fold, `N`/`R`/`D` new/rename/delete folder,
`h`/`l` move between tree and list.

**Task form**: `tab` / `shift+tab` move between name, date, time, priority, repeats,
status, folder, and notes. `←`/`→` (or click `‹` `›` / chips) change date, time,
priority, status, and folder; letter keys also set choices (`h`/`m`/`l` priority,
`d`/`w`/`m` recur). `Home`/`End` jump in text fields. `enter` saves from the name
field and inserts a newline in notes. `ctrl+s` / `ctrl+enter` save from any field;
`esc` or **cancel** discards. In a batch, each row has the same fields; `enter` on
the name adds a row, backspace on an empty name (or `ctrl+d`) removes a row, and
`ctrl+enter` creates every nonempty row. Invalid dates, times, and combinations
(a time with no date) are reported and nothing is written. Recurrence without a due
date defaults due to today.

Mouse: click to select, double-click to pin and edit, right-click for a context menu,
drag to select text (copied on release), drag a task onto a folder to move it, or drag
the sidebar separator to resize. `ctrl+c` copies; it does not quit.

## CLI

Every CLI command works on the same files the TUI uses, so a running TUI picks up the
change immediately.

```bash
todo-rs new "Buy groceries"                                  # just a title
todo-rs new "Submit report" --due friday --time 17:00 --priority high
todo-rs new "Pay rent" --due 2026-12-01 --recur monthly
todo-rs ls                                                    # newest first
todo-rs ls --status overdue                                   # today | upcoming | overdue | unscheduled | done
todo-rs search milk --folder groceries
todo-rs done water-plants
todo-rs reopen water-plants
todo-rs cat water-plants
todo-rs cat water-plants --raw                             # on-disk file
todo-rs write water-plants --stdin < edited.md
todo-rs append water-plants "- [ ] buy fertilizer"
todo-rs trash water-plants
todo-rs restore water-plants
```

`--due` accepts `YYYY-MM-DD`, `today`, `tomorrow`, `+3d`/`+2w`, `next week` /
`next month`, or a weekday name (the next occurrence). `--time` also accepts
`5pm` / `5:30pm`. A bare title like `todo-rs new "Buy milk friday 5pm high"` parses
those schedule tokens when flags are omitted. Add `--json` before or after the
subcommand for machine-readable output.

### Import / export

```bash
todo-rs export --json > tasks.json      # lossless: every field, every task's full text
todo-rs export > tasks.md               # human-readable Markdown, one block per task
todo-rs import tasks.json               # re-create tasks from a JSON export
todo-rs import tasks.json --overwrite   # replace tasks whose title already exists
```

Import never silently overwrites an existing task: a title that already exists in the
target folder is skipped and reported unless `--overwrite` is given.

### Ingest a checklist file (or image)

Turn a Markdown/text checklist into tasks (one line → one task). Prefer `- [ ]` /
`- [x]` / bullets / numbered lines when present; otherwise each nonempty non-heading
line is a task. Trailing quick-add tokens (`friday`, `+3d`, `high`, …) work the same
as `new`. Headings become a `#tag` on the description.

Images go through the same command when built with the `ocr` feature (default):
the **`tesseract` crate** links system Tesseract + Leptonica, then the checklist
parser runs on the OCR text.

```bash
todo-rs ingest shopping.md
todo-rs ingest shopping.md --dry-run
todo-rs ingest shopping.md --folder groceries --duplicate
todo-rs ingest photo.png                  # needs OCR-enabled build
todo-rs ingest photo.png --lang eng --dry-run
```

Prefer `./install.sh` for deps. Set `TESSDATA_PREFIX` if language data is not in a
default path. In the TUI, press `I` (or right-click **All tasks** → ingest file…)
and enter a path; candidates open in the batch create form so you can edit before
`ctrl+enter`.

## Storage & configuration

Tasks are plain Markdown files, one per task, organized under one or more root
folders you choose (shown as top-level entries in the sidebar). Deleting a task moves
it to a `.Trash` folder next to it rather than deleting it outright. Saves are atomic
and a concurrent edit becomes a conflict copy rather than lost data.

- Config: `config.toml` under your OS config directory (e.g.
  `~/.config/todo-rs/config.toml` on Linux, `~/Library/Application Support/todo-rs` on
  macOS) — root folders, appearance, editor and theme settings. Open it from the app
  with `F2`. Optional `[keys]` overrides (for example `quit = "ctrl+q"`) replace
  default chords.
- Session state (open tabs, filters, sort, fold state): `state.toml` under your OS
  state/data directory.
- `[theme]` in `config.toml` overrides any of the "Industrial Forge" palette's colors
  by name or `#rrggbb`.

## Cross-platform notes

todo-rs has no platform-specific commands or hardcoded paths: folders resolve through
`dirs`, and a terminal's color capability (truecolor / 256-color / basic / no color) is
detected and adapted to automatically — see `todo-rs --diagnose-colors`. Mouse support,
file watching and the editor all come from cross-platform crates (`ratatui`, `notify`,
`crossterm`).

## Limitations

- No OS-level notifications; reminders are the sidebar's Today/Upcoming/Overdue counts
  and coloring, plus optional catch-up of overdue recurring tasks on open — not a
  background daemon.
- Recurrence supports daily/weekly/monthly only.
- Image ingest links `libtesseract`; OCR quality depends on the photo/screenshot
  and installed language packs.

## Third-party code

todo-rs's foundation — including its vendored editor widget — is adapted from
[notes-rs](https://github.com/Jaiden-A836/notes-rs), itself adapted from upstream
projects. Full attribution and license texts are in `THIRD_PARTY_NOTICES.md`.
