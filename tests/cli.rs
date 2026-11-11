use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

struct Vault {
    home: PathBuf,
    dir: PathBuf,
}

impl Vault {
    fn new() -> Self {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let home = std::env::temp_dir().join(format!(
            "todo-rs-cli-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let dir = home.join("vault");
        fs::create_dir_all(&dir).unwrap();
        Vault { home, dir }
    }

    fn write(&self, rel: &str, text: &str) {
        let p = self.dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_todo-rs"));
        c.env("XDG_CONFIG_HOME", self.home.join(".config"))
            .env("XDG_STATE_HOME", self.home.join(".state"))
            .arg("--dir")
            .arg(&self.dir)
            .args(args);
        c
    }

    fn run(&self, args: &[&str]) -> Output {
        self.cmd(args).output().unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "{args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    /// Run with `input` on stdin; asserts success and returns stdout.
    fn ok_stdin(&self, args: &[&str], input: &str) -> String {
        let mut child = self
            .cmd(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.home);
    }
}

fn path_str(p: &Path) -> &str {
    p.to_str().unwrap()
}

#[test]
fn new_ls_cat_trash_roundtrip() {
    let v = Vault::new();
    assert_eq!(
        v.ok(&["new", "Weekly plan", "--tag", "work"]),
        "vault/weekly-plan\n"
    );
    assert_eq!(v.ok(&["ls"]), "[ ] vault/weekly-plan\tWeekly plan\t#work\n");
    let cat = v.ok(&["cat", "weekly-plan"]);
    assert!(cat.contains("Weekly plan"));
    assert!(cat.contains("status: open"));
    assert!(cat.contains("tags: work"));
    assert!(!cat.contains("id = "));
    let raw = v.ok(&["cat", "weekly-plan", "--raw"]);
    assert!(raw.contains("# Weekly plan\n\n#work\n"));
    assert!(raw.contains("id = "));
    assert_eq!(
        v.ok(&["trash", "weekly-plan"]),
        "trashed vault/weekly-plan\n"
    );
    assert!(v.dir.join(".Trash").join("weekly-plan.md").exists());
    assert_eq!(v.ok(&["ls"]), "");
}

#[test]
fn new_with_schedule_and_done_roundtrip() {
    let v = Vault::new();
    assert_eq!(
        v.ok(&[
            "new",
            "Water plants",
            "--due",
            "2026-11-02",
            "--time",
            "19:30",
            "--priority",
            "high",
            "--recur",
            "weekly",
        ]),
        "vault/water-plants\n"
    );
    let one: serde_json::Value =
        serde_json::from_str(&v.ok(&["cat", "water-plants", "--json"])).unwrap();
    assert_eq!(one["due"], "2026-11-02");
    assert_eq!(one["time"], "19:30");
    assert_eq!(one["priority"], "high");
    assert_eq!(one["recur"], "weekly");
    assert_eq!(one["done"], false);
    assert_eq!(one["folder"], "vault");
    let text = one["text"].as_str().unwrap();
    assert!(text.contains("# Water plants"));
    assert!(!text.contains("id ="));

    assert_eq!(
        v.ok(&["done", "water-plants"]),
        "rescheduled vault/water-plants to 2026-11-09\n"
    );
    let out: serde_json::Value = serde_json::from_str(&v.ok(&["ls", "--json"])).unwrap();
    assert_eq!(out[0]["done"], false);
    assert_eq!(out[0]["due"], "2026-11-09");

    v.ok(&["new", "One-shot", "--due", "2026-11-02"]);
    assert_eq!(v.ok(&["done", "one-shot"]), "completed vault/one-shot\n");
    let one_shot: serde_json::Value =
        serde_json::from_str(&v.ok(&["cat", "one-shot", "--json"])).unwrap();
    assert_eq!(one_shot["done"], true);

    assert_eq!(v.ok(&["reopen", "one-shot"]), "reopened vault/one-shot\n");
    let one_shot: serde_json::Value =
        serde_json::from_str(&v.ok(&["cat", "one-shot", "--json"])).unwrap();
    assert_eq!(one_shot["done"], false);

    // The global flag works before the subcommand too.
    let out2 = v.ok(&["--json", "ls"]);
    assert!(out2.trim_start().starts_with('['));
}

#[test]
fn new_parses_quick_add_schedule_from_title() {
    let v = Vault::new();
    assert_eq!(
        v.ok(&["new", "Buy milk friday high weekly"]),
        "vault/buy-milk\n"
    );
    let one: serde_json::Value =
        serde_json::from_str(&v.ok(&["cat", "buy-milk", "--json"])).unwrap();
    assert_eq!(one["title"], "Buy milk");
    assert_eq!(one["priority"], "high");
    assert_eq!(one["recur"], "weekly");
    assert!(one["due"].as_str().is_some());
}

#[test]
fn new_normalises_tags_and_rejects_blank_titles() {
    let v = Vault::new();
    v.ok(&[
        "new", "T", "--tag", "#work", "--tag", " ", "--tag", " home ",
    ]);
    let cat = v.ok(&["cat", "t"]);
    assert!(cat.contains("T\n"));
    assert!(cat.contains("tags: home, work"));
    assert!(!cat.contains("id = "));
    for title in ["", "   "] {
        let out = v.run(&["new", title]);
        assert_eq!(out.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&out.stderr).contains("give a title"));
    }
    assert_eq!(v.ok(&["ls"]).lines().count(), 1);
}

#[test]
fn ambiguous_stem_is_an_error() {
    let v = Vault::new();
    v.write("x.md", "# Root x\n");
    v.write("sub/x.md", "# Sub x\n");
    let out = v.run(&["cat", "x"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("ambiguous"));
    assert!(v.ok(&["cat", "vault/sub/x"]).contains("Sub x"));
    assert!(
        v.ok(&["cat", path_str(&v.dir.join("x.md"))])
            .contains("Root x")
    );
    let out = v.run(&["cat", "nope"]);
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn search_ranks_matches() {
    let v = Vault::new();
    v.write("groceries.md", "# Groceries\n\nmilk\n");
    v.write("plan.md", "# Plan\n");
    assert_eq!(
        v.ok(&["search", "milk"]),
        "[ ] vault/groceries\tGroceries\t\n"
    );
    assert_eq!(v.ok(&["ls", "--folder", "vault"]).lines().count(), 2);
}

#[test]
fn new_from_stdin_without_title() {
    let v = Vault::new();
    let mut child = v
        .cmd(&["new", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"# Piped\n\nbody\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let piped = fs::read_to_string(v.dir.join("piped.md")).unwrap();
    assert!(piped.contains("# Piped\n\nbody\n"));
    let out = v.run(&["new"]);
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn write_replaces_text_and_renames_on_title_change() {
    let v = Vault::new();
    v.write("b.md", "# B\n");
    assert_eq!(
        v.ok_stdin(&["write", "b", "--stdin"], "# Bee\n\nbody\n"),
        "wrote vault/bee\n"
    );
    assert!(v.dir.join("bee.md").exists());
    assert!(!v.dir.join("b.md").exists());
    let one: serde_json::Value =
        serde_json::from_str(&v.ok_stdin(&["write", "bee", "--stdin", "--json"], "# Bee\n\nv2\n"))
            .unwrap();
    assert!(one["text"].as_str().unwrap().contains("# Bee\n\nv2\n"));
    // --stdin is mandatory for write.
    assert_eq!(v.run(&["write", "bee"]).status.code(), Some(2));
}

#[test]
fn append_adds_lines_with_single_newlines() {
    let v = Vault::new();
    v.write("plan.md", "# Plan\n\n- [ ] a");
    assert_eq!(
        v.ok(&["append", "plan", "- [ ] b"]),
        "appended to vault/plan\n"
    );
    v.ok_stdin(&["append", "plan", "--stdin"], "- [ ] c\n");
    let plan = fs::read_to_string(v.dir.join("plan.md")).unwrap();
    assert!(plan.contains("# Plan\n\n- [ ] a\n- [ ] b\n- [ ] c\n"));
    let out = v.run(&["append", "plan"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("give text or --stdin"));
}

#[test]
fn restore_brings_a_task_back() {
    let v = Vault::new();
    v.write("sub/x.md", "# X\n");
    v.ok(&["trash", "x"]);
    assert!(v.dir.join(".Trash/sub/x.md").exists());
    assert_eq!(v.ok(&["restore", "vault/sub/x"]), "restored vault/sub/x\n");
    assert!(v.dir.join("sub/x.md").exists());
    assert_eq!(v.ok(&["ls"]).lines().count(), 1);
    v.ok(&["trash", "x"]);
    assert_eq!(
        v.ok(&["restore", "vault/.Trash/sub/x"]),
        "restored vault/sub/x\n"
    );
    assert_eq!(v.run(&["restore", "x"]).status.code(), Some(1));
}

#[test]
fn limit_caps_the_list() {
    let v = Vault::new();
    for n in ["a", "b", "c"] {
        v.write(&format!("{n}.md"), &format!("# {n}\n"));
    }
    assert_eq!(v.ok(&["ls", "--limit", "2"]).lines().count(), 2);
    assert_eq!(v.ok(&["search", "a", "--limit", "1"]).lines().count(), 1);
    assert_eq!(v.ok(&["ls", "--limit", "0"]), "");
}

#[test]
fn new_refuses_duplicate_titles_unless_forced() {
    let v = Vault::new();
    v.ok(&["new", "Plan"]);
    let out = v.run(&["new", "plan"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("already exists: vault/plan"));
    assert_eq!(v.ok(&["new", "Plan", "--duplicate"]), "vault/plan-2\n");
}

#[test]
fn new_rejects_bad_schedule_values() {
    let v = Vault::new();
    let due = v.run(&["new", "X", "--due", "friday-ish"]);
    assert_eq!(due.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&due.stderr).contains("invalid date"));
    let pri = v.run(&["new", "X", "--priority", "urgent"]);
    assert_eq!(pri.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&pri.stderr).contains("invalid priority"));
    let time = v.run(&["new", "X", "--time", "19:30"]);
    assert_eq!(time.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&time.stderr).contains("requires a due date"));
}

#[test]
fn write_rejects_invalid_frontmatter() {
    let v = Vault::new();
    v.write("a.md", "# A\n");
    let mut child = v
        .cmd(&["write", "a", "--stdin"])
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"+++\ndue = \"nope\"\n+++\n\n# A\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("invalid due date"));
    let kept = fs::read_to_string(v.dir.join("a.md")).unwrap();
    assert!(kept.contains("# A\n"), "{kept}");
    assert!(!kept.contains("nope"), "{kept}");
}

#[test]
fn write_refuses_empty_text() {
    let v = Vault::new();
    v.write("a.md", "# A\n");
    let mut child = v
        .cmd(&["write", "a", "--stdin"])
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"  \n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("empty text"));
    let kept = fs::read_to_string(v.dir.join("a.md")).unwrap();
    assert!(kept.contains("# A\n"));
    assert!(!kept.trim().is_empty());
}

#[test]
fn export_json_round_trips_through_import() {
    let v1 = Vault::new();
    v1.ok(&[
        "new",
        "Water plants",
        "--due",
        "2026-11-02",
        "--priority",
        "high",
    ]);
    let exported = v1.ok(&["export", "--json"]);
    let items: serde_json::Value = serde_json::from_str(&exported).unwrap();
    assert_eq!(items[0]["title"], "Water plants");
    assert!(items[0]["text"].as_str().unwrap().contains("due ="));

    let v2 = Vault::new();
    let report = v2.ok_stdin(&["import"], &exported);
    assert!(report.contains("1 created"));
    assert_eq!(
        v2.ok(&["cat", "water-plants"]),
        v1.ok(&["cat", "water-plants"])
    );

    // Importing again without --overwrite skips the now-existing title.
    let report = v2.ok_stdin(&["import"], &exported);
    assert!(report.contains("0 created"));
    assert!(report.contains("1 skipped"));
    assert!(report.contains("skipped: vault/water-plants"));

    let report = v2.ok_stdin(&["import", "--overwrite"], &exported);
    assert!(report.contains("1 overwritten"));
}

#[test]
fn export_markdown_is_human_readable() {
    let v = Vault::new();
    v.ok(&["new", "Groceries"]);
    let out = v.ok(&["export"]);
    assert!(out.contains("<!-- vault/groceries -->"));
    assert!(out.contains("# Groceries"));
}

#[test]
fn ingest_checklist_creates_tasks_and_ocr_needs_tesseract_or_valid_image() {
    let v = Vault::new();
    // Source outside the vault so Store::backfill_ids does not rewrite it mid-test.
    let list = v.home.join("list.md");
    fs::write(
        &list,
        "# Shop\n\n- [ ] Milk friday high\n- [x] Eggs\n* Bread\n",
    )
    .unwrap();
    let dry = v.ok(&["ingest", path_str(&list), "--dry-run"]);
    assert!(dry.contains("3 candidate"), "{dry}");
    assert!(dry.contains("Milk"));
    let out = v.ok(&["ingest", path_str(&list)]);
    assert!(out.contains("3 created"));
    let milk: serde_json::Value = serde_json::from_str(&v.ok(&["cat", "milk", "--json"])).unwrap();
    assert_eq!(milk["title"], "Milk");
    assert_eq!(milk["priority"], "high");
    assert!(milk["due"].as_str().is_some());
    let eggs: serde_json::Value = serde_json::from_str(&v.ok(&["cat", "eggs", "--json"])).unwrap();
    assert_eq!(eggs["done"], true);
    let img = v.home.join("shot.png");
    fs::write(&img, b"not really an image").unwrap();
    let bad = v.run(&["ingest", path_str(&img)]);
    assert_eq!(bad.status.code(), Some(1));
    let err = String::from_utf8_lossy(&bad.stderr);
    assert!(
        err.contains("tesseract")
            || err.contains("failed")
            || err.contains("reading image")
            || err.contains("leptonica")
            || err.contains("Pix")
            || err.contains("disabled in this build")
            || err.contains("OCR"),
        "{err}"
    );
}

#[test]
fn ingest_image_ocr_when_tesseract_available() {
    if std::process::Command::new("tesseract")
        .arg("--version")
        .output()
        .map(|o| !o.status.success())
        .unwrap_or(true)
    {
        eprintln!("skip: tesseract not available");
        return;
    }
    // Render a simple checklist PNG with ImageMagick if present; otherwise skip.
    let v = Vault::new();
    let img = v.home.join("checklist.png");
    let convert = std::process::Command::new("convert")
        .args([
            "-size",
            "800x300",
            "xc:white",
            "-font",
            "DejaVu-Sans",
            "-pointsize",
            "28",
            "-fill",
            "black",
            "-draw",
            "text 40,80 '- [ ] Buy milk'",
            "-draw",
            "text 40,140 '- [ ] Walk dog'",
            path_str(&img),
        ])
        .output();
    let Ok(out) = convert else {
        eprintln!("skip: ImageMagick convert not available");
        return;
    };
    if !out.status.success() {
        // Retry without an explicit font (macOS often lacks DejaVu).
        let out = std::process::Command::new("convert")
            .args([
                "-size",
                "800x300",
                "xc:white",
                "-pointsize",
                "28",
                "-fill",
                "black",
                "-draw",
                "text 40,80 '- Buy milk'",
                "-draw",
                "text 40,140 '- Walk dog'",
                path_str(&img),
            ])
            .output()
            .expect("convert");
        if !out.status.success() {
            eprintln!("skip: could not render checklist image");
            return;
        }
    }
    let dry = v.ok(&["ingest", path_str(&img), "--dry-run", "--lang", "eng"]);
    assert!(
        dry.to_lowercase().contains("milk") || dry.to_lowercase().contains("dog"),
        "OCR dry-run missed checklist text: {dry}"
    );
}

#[test]
fn import_rejects_invalid_json() {
    let v = Vault::new();
    let mut child = v
        .cmd(&["import"])
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"not json").unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("invalid import JSON"));
}
