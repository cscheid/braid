//! e2e tests for reading prose fields from a file or stdin (`--<field>-file`,
//! `comment -F`). Text must round-trip byte for byte: no trimming, no newline
//! translation. All offline (dead server).

use std::path::{Path, PathBuf};

use predicates::prelude::*;

const DEAD_SERVER: &str = "tcp://127.0.0.1:1";

/// Text that shells mangle: a doubled backslash (Windows verbatim path), a
/// line starting with `/` (MSYS path conversion), several lines, one CRLF
/// line ending and a trailing newline.
const TRICKY: &str = "verbatim path: \\\\?\\C:\\x\n/proj starts this line\r\nlast line\n";

struct Skein {
    home: PathBuf,
    work: PathBuf,
}

impl Skein {
    fn new() -> (tempfile::TempDir, Skein) {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        let work = tmp.path().join("work");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        let t = Skein { home, work };
        t.braid().args(["init", "--name", "text", "--sync-server", DEAD_SERVER]).assert().success();
        (tmp, t)
    }

    fn braid(&self) -> assert_cmd::Command {
        let mut c = assert_cmd::Command::cargo_bin("braid").unwrap();
        c.current_dir(&self.work)
            .env_clear()
            .env("PATH", std::env::var("PATH").unwrap())
            .env("HOME", &self.home)
            .env("BRAID_SYNC_TIMEOUT", "0.3");
        c
    }

    fn create(&self, args: &[&str]) -> String {
        let out = self.braid().arg("create").args(args).assert().success();
        String::from_utf8(out.get_output().stdout.clone()).unwrap().trim().to_string()
    }

    fn show_json(&self, id: &str) -> serde_json::Value {
        let out = self.braid().args(["show", id, "--json"]).assert().success();
        serde_json::from_slice(&out.get_output().stdout).unwrap()
    }

    /// Write `text` to `name` in the working directory, returning its path.
    fn write(&self, name: &str, text: &str) -> String {
        let p = self.work.join(name);
        std::fs::write(&p, text).unwrap();
        p.to_str().unwrap().to_string()
    }
}

fn single_comment_text(json: &serde_json::Value) -> String {
    let comments = json["comments"].as_object().unwrap();
    assert_eq!(comments.len(), 1, "expected exactly one comment: {json}");
    comments.values().next().unwrap()["text"].as_str().unwrap().to_string()
}

#[test]
fn create_description_from_file_and_stdin() {
    let (_tmp, t) = Skein::new();
    let f = t.write("desc.txt", TRICKY);

    let from_file = t.create(&["from file", "--description-file", &f]);
    assert_eq!(t.show_json(&from_file)["description"], TRICKY);

    let out = t
        .braid()
        .args(["create", "from stdin", "--description-file", "-"])
        .write_stdin(TRICKY)
        .assert()
        .success();
    let from_stdin = String::from_utf8(out.get_output().stdout.clone()).unwrap().trim().to_string();
    assert_eq!(t.show_json(&from_stdin)["description"], TRICKY);
}

#[test]
fn update_prose_fields_from_files_and_stdin() {
    let (_tmp, t) = Skein::new();
    let id = t.create(&["target"]);
    let desc = t.write("desc.txt", &format!("desc {TRICKY}"));
    let design = t.write("design.txt", &format!("design {TRICKY}"));
    let ac = t.write("ac.txt", &format!("ac {TRICKY}"));

    t.braid()
        .args(["update", &id, "--description-file", &desc, "--design-file", &design])
        .args(["--acceptance-criteria-file", &ac, "--notes-file", "-"])
        .write_stdin(format!("notes {TRICKY}"))
        .assert()
        .success();

    let json = t.show_json(&id);
    assert_eq!(json["description"], format!("desc {TRICKY}"));
    assert_eq!(json["design"], format!("design {TRICKY}"));
    assert_eq!(json["acceptance_criteria"], format!("ac {TRICKY}"));
    assert_eq!(json["notes"], format!("notes {TRICKY}"));
}

#[test]
fn close_reason_from_file_and_stdin() {
    let (_tmp, t) = Skein::new();
    let a = t.create(&["a"]);
    let b = t.create(&["b"]);
    let f = t.write("reason.txt", TRICKY);

    t.braid().args(["close", &a, "--reason-file", &f]).assert().success();
    assert_eq!(t.show_json(&a)["close_reason"], TRICKY);

    t.braid().args(["close", &b, "--reason-file", "-"]).write_stdin(TRICKY).assert().success();
    assert_eq!(t.show_json(&b)["close_reason"], TRICKY);
}

#[test]
fn comment_from_file_and_stdin() {
    let (_tmp, t) = Skein::new();
    let a = t.create(&["a"]);
    let b = t.create(&["b"]);
    let c = t.create(&["c"]);
    let f = t.write("comment.txt", TRICKY);

    t.braid().args(["comment", &a, "-F", &f]).assert().success();
    assert_eq!(single_comment_text(&t.show_json(&a)), TRICKY);

    t.braid().args(["comment", &b, "--file", "-"]).write_stdin(TRICKY).assert().success();
    assert_eq!(single_comment_text(&t.show_json(&b)), TRICKY);

    // the positional form still works
    t.braid().args(["comment", &c, "inline text"]).assert().success();
    assert_eq!(single_comment_text(&t.show_json(&c)), "inline text");
}

#[test]
fn inline_and_file_flags_are_mutually_exclusive() {
    let (_tmp, t) = Skein::new();
    let id = t.create(&["a"]);
    let f = t.write("x.txt", "x");

    t.braid()
        .args(["create", "t", "-d", "inline", "--description-file", &f])
        .assert()
        .failure()
        .stderr(predicate::str::contains("cannot be used with"));
    t.braid()
        .args(["update", &id, "--notes", "inline", "--notes-file", &f])
        .assert()
        .failure()
        .stderr(predicate::str::contains("cannot be used with"));
    t.braid()
        .args(["close", &id, "--reason", "inline", "--reason-file", &f])
        .assert()
        .failure()
        .stderr(predicate::str::contains("cannot be used with"));
    t.braid()
        .args(["comment", &id, "inline", "-F", &f])
        .assert()
        .failure()
        .stderr(predicate::str::contains("cannot be used with"));
}

#[test]
fn comment_requires_text_or_file() {
    let (_tmp, t) = Skein::new();
    let id = t.create(&["a"]);
    t.braid().args(["comment", &id]).assert().failure().stderr(predicate::str::contains("--file"));
}

#[test]
fn stdin_can_feed_only_one_field() {
    let (_tmp, t) = Skein::new();
    let id = t.create(&["a"]);
    t.braid()
        .args(["update", &id, "--design-file", "-", "--notes-file", "-"])
        .write_stdin("x")
        .assert()
        .failure()
        .stderr(predicate::str::contains("stdin"));
    // nothing was written
    let json = t.show_json(&id);
    assert!(json["design"].is_null() || json["design"] == "", "design changed: {json}");
}

#[test]
fn unreadable_file_errors_with_its_path() {
    let (_tmp, t) = Skein::new();
    let id = t.create(&["a"]);
    let missing = Path::new(&t.work).join("nope.txt");
    t.braid()
        .args(["comment", &id, "-F", missing.to_str().unwrap()])
        .assert()
        .failure()
        .stderr(predicate::str::contains("nope.txt"));
}

#[test]
fn non_utf8_file_is_rejected() {
    let (_tmp, t) = Skein::new();
    let id = t.create(&["a"]);
    let p = t.work.join("latin1.txt");
    std::fs::write(&p, b"caf\xe9\n").unwrap();
    t.braid()
        .args(["comment", &id, "-F", p.to_str().unwrap()])
        .assert()
        .failure()
        .stderr(predicate::str::contains("UTF-8"));
}
