use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use csv_diff_guard::json::{self, JsonValue};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "csv_diff_guard_cli_{}_{}_{}",
            prefix,
            std::process::id(),
            n
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        TempDir { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let p = self.path.join(name);
        fs::write(&p, text).unwrap();
        p
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_csv-diff-guard")
}

fn manifest_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn run_in(cwd: &Path, args: &[&str]) -> Output {
    Command::new(bin())
        .args(args)
        .current_dir(cwd)
        .env("NO_COLOR", "1")
        .output()
        .unwrap()
}

fn run_manifest(args: &[&str]) -> Output {
    run_in(manifest_dir(), args)
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).to_string()
}

fn code(out: &Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[test]
fn version_and_help() {
    let out = run_manifest(&["--version"]);
    assert_eq!(code(&out), 0);
    assert!(stdout(&out).contains(&format!("csv-diff-guard {}", version())));
    let help = run_manifest(&["--help"]);
    assert_eq!(code(&help), 0);
    assert!(stdout(&help).contains("--forbid-regex"));
}

#[test]
fn example_with_config_fails_with_five_violations() {
    let out = run_manifest(&[
        "examples/before.csv",
        "examples/after.csv",
        "--config",
        "examples/guard.toml",
    ]);
    assert_eq!(code(&out), 1);
    let text = stdout(&out);
    assert!(text.contains("csv-diff-guard · examples/before.csv → examples/after.csv"));
    assert!(text.contains("[FAIL] row-count"));
    assert!(text.contains("[FAIL] unique-id"));
    assert!(text.contains("[PASS] schema"));
    assert!(text.contains("[FAIL] null-spike"));
    assert!(text.contains("[FAIL] length-jump"));
    assert!(text.contains("[FAIL] suspicious-tokens"));
    assert!(text.contains("47 of 400 IDs disappeared"));
    assert!(text.contains("StringElement\\("));
    assert!(text.contains("custom /SECRET_[A-Z0-9]+/"));
    assert!(text.contains("Result: FAIL — 5 violation(s)"));
}

#[test]
fn example_default_run_without_id_col_skips_id_check() {
    let out = run_manifest(&["examples/before.csv", "examples/after.csv", "--no-color"]);
    assert_eq!(code(&out), 1);
    assert!(stdout(&out).contains("[SKIP] unique-id"));
    assert!(stdout(&out).contains("Result: FAIL — 4 violation(s)"));
}

#[test]
fn json_output() {
    let out = run_manifest(&[
        "examples/before.csv",
        "examples/after.csv",
        "--config",
        "examples/guard.toml",
        "--format",
        "json",
    ]);
    assert_eq!(code(&out), 1);
    let report = json::parse(&stdout(&out)).unwrap();
    assert_eq!(report.get("tool").unwrap().as_str(), Some("csv-diff-guard"));
    assert_eq!(report.get("status").unwrap().as_str(), Some("fail"));
    assert_eq!(report.get("exit_code").unwrap(), &JsonValue::Int(1));
    assert_eq!(report.get("violations").unwrap(), &JsonValue::Int(5));
    let checks = match report.get("checks").unwrap() {
        JsonValue::Array(items) => items.clone(),
        _ => panic!("checks"),
    };
    let find = |name: &str| {
        checks
            .iter()
            .find(|c| c.get("name").unwrap().as_str() == Some(name))
            .unwrap()
            .get("details")
            .unwrap()
            .clone()
    };
    assert_eq!(
        find("unique-id").get("missing_count").unwrap(),
        &JsonValue::Int(47)
    );
    assert_eq!(
        find("unique-id").get("added_count").unwrap(),
        &JsonValue::Int(3)
    );
    assert_eq!(
        find("row-count").get("after_rows").unwrap(),
        &JsonValue::Int(356)
    );
    assert_eq!(
        find("suspicious-tokens").get("total_new").unwrap(),
        &JsonValue::Int(354)
    );
    assert_eq!(
        find("suspicious-tokens").get("total_carried_over").unwrap(),
        &JsonValue::Int(4)
    );
    assert_eq!(
        find("schema").get("added_columns").unwrap(),
        &JsonValue::Array(vec![JsonValue::Str("llm_summary".to_string())])
    );
    assert_eq!(
        report.get("config").unwrap().get("only_new").unwrap(),
        &JsonValue::Bool(true)
    );
}

#[test]
fn markdown_output_and_step_summary_shape() {
    let out = run_manifest(&[
        "examples/before.csv",
        "examples/after.csv",
        "--config",
        "examples/guard.toml",
        "--format",
        "markdown",
    ]);
    assert_eq!(code(&out), 1);
    let text = stdout(&out);
    assert!(text.starts_with("## csv-diff-guard: ❌ FAIL (5 violation(s))"));
    assert!(text.contains("| `row-count` | ❌ FAIL |"));
    assert!(text.contains("| `schema` | ✅ PASS |"));
    assert!(text.contains("### Details"));
    assert!(text.contains("#### `unique-id` — ❌ FAIL"));
    assert!(text.contains("missing IDs (47)"));
}

#[test]
fn clean_pair_passes_exit_0() {
    let out = run_manifest(&[
        "examples/before.csv",
        "examples/before.csv",
        "--config",
        "examples/guard.toml",
    ]);
    assert_eq!(code(&out), 0);
    assert!(stdout(&out).contains("Result: PASS — all checks passed"));
}

#[test]
fn identical_copy_passes() {
    let dir = TempDir::new("copy");
    let before = manifest_dir().join("examples/before.csv");
    let copy = dir.path().join("after_copy.csv");
    fs::copy(&before, &copy).unwrap();
    let out = run_manifest(&[
        "examples/before.csv",
        copy.to_str().unwrap(),
        "--id-col",
        "record_id",
        "--only-new",
        "--format",
        "json",
    ]);
    assert_eq!(code(&out), 0);
    let report = json::parse(&stdout(&out)).unwrap();
    assert_eq!(report.get("status").unwrap().as_str(), Some("pass"));
    assert_eq!(report.get("violations").unwrap(), &JsonValue::Int(0));
}

#[test]
fn cli_flag_overrides_config() {
    let out = run_manifest(&[
        "examples/before.csv",
        "examples/after.csv",
        "--config",
        "examples/guard.toml",
        "--max-drop-pct",
        "20",
        "--format",
        "json",
    ]);
    assert_eq!(code(&out), 1);
    let report = json::parse(&stdout(&out)).unwrap();
    let checks = match report.get("checks").unwrap() {
        JsonValue::Array(items) => items.clone(),
        _ => panic!("checks"),
    };
    let row_count = checks
        .iter()
        .find(|c| c.get("name").unwrap().as_str() == Some("row-count"))
        .unwrap();
    assert_eq!(row_count.get("status").unwrap().as_str(), Some("pass"));

    let out2 = run_manifest(&[
        "examples/before.csv",
        "examples/after.csv",
        "--config",
        "examples/guard.toml",
        "--fail-on-added-columns",
        "--format",
        "json",
    ]);
    let report2 = json::parse(&stdout(&out2)).unwrap();
    assert_eq!(report2.get("violations").unwrap(), &JsonValue::Int(6));
}

#[test]
fn only_new_flag() {
    let dir = TempDir::new("onlynew");
    dir.write("b.csv", "id,note\n1,None\n2,ok\n");
    dir.write("a.csv", "id,note\n1,None\n2,ok\n");
    let strict = run_in(dir.path(), &["b.csv", "a.csv", "--id-col", "id"]);
    assert_eq!(code(&strict), 1);
    let lenient = run_in(
        dir.path(),
        &["b.csv", "a.csv", "--id-col", "id", "--only-new"],
    );
    assert_eq!(code(&lenient), 0);
    assert!(stdout(&lenient).contains("carried over"));
}

#[test]
fn usage_errors_exit_2() {
    let dir = TempDir::new("errors");
    let before = manifest_dir().join("examples/before.csv");
    let before_s = before.to_str().unwrap();

    let missing = run_manifest(&["/nonexistent/nope.csv", "examples/after.csv"]);
    assert_eq!(code(&missing), 2);
    assert!(stderr(&missing).to_lowercase().contains("error"));

    let bad_regex = run_manifest(&[
        "examples/before.csv",
        "examples/before.csv",
        "--forbid-regex",
        "(unclosed",
    ]);
    assert_eq!(code(&bad_regex), 2);
    assert!(stderr(&bad_regex).contains("invalid forbid_regex"));

    let bad_config = dir.write("bad.toml", "unknown_key = 1\n");
    let res = run_manifest(&[
        "examples/before.csv",
        "examples/before.csv",
        "--config",
        bad_config.to_str().unwrap(),
    ]);
    assert_eq!(code(&res), 2);
    assert!(stderr(&res).contains("unknown config key"));

    let bad_id = run_manifest(&[
        "examples/before.csv",
        "examples/before.csv",
        "--id-col",
        "nope",
    ]);
    assert_eq!(code(&bad_id), 2);
    assert!(stderr(&bad_id).contains("not found"));

    assert_eq!(code(&run_manifest(&[before_s])), 2);
    assert_eq!(code(&run_manifest(&["--bogus"])), 2);
    assert_eq!(
        code(&run_manifest(&[
            "examples/before.csv",
            "examples/before.csv",
            "--format",
            "yaml"
        ])),
        2
    );
    assert_eq!(
        code(&run_manifest(&[
            "examples/before.csv",
            "examples/before.csv",
            "--max-drop-pct",
            "x"
        ])),
        2
    );
}

#[test]
fn output_file_and_quiet() {
    let dir = TempDir::new("output");
    let out_file = dir.path().join("reports").join("guard.md");
    let out = run_manifest(&[
        "examples/before.csv",
        "examples/after.csv",
        "--config",
        "examples/guard.toml",
        "--format",
        "markdown",
        "--output",
        out_file.to_str().unwrap(),
        "--quiet",
    ]);
    assert_eq!(code(&out), 1);
    assert_eq!(stdout(&out), "");
    let text = fs::read_to_string(&out_file).unwrap();
    assert!(text.starts_with("## csv-diff-guard: ❌ FAIL"));
    assert!(!text.contains("\x1b["));
}

#[test]
fn committed_example_reports_exist() {
    for name in ["report.txt", "report.md", "report.json"] {
        let path = manifest_dir().join("examples").join(name);
        assert!(path.exists(), "{}", name);
    }
    let report_text = fs::read_to_string(manifest_dir().join("examples/report.json")).unwrap();
    let report = json::parse(&report_text).unwrap();
    assert_eq!(report.get("violations").unwrap(), &JsonValue::Int(5));
}
