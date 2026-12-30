use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use csv_diff_guard::json::{self, JsonValue};

const REPORTS: [&str; 3] = ["report.txt", "report.md", "report.json"];

fn examples_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples")
}

fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn temp_out_dir() -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let path =
        std::env::temp_dir().join(format!("csv_diff_guard_demo_{}_{}", std::process::id(), n));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

fn run_demo(out_dir: &Path) -> std::process::Output {
    Command::new("bash")
        .arg(examples_dir().join("run_demo.sh"))
        .env("CSV_DIFF_GUARD_DEMO_OUT", out_dir)
        .env("CSV_DIFF_GUARD_BIN", env!("CARGO_BIN_EXE_csv-diff-guard"))
        .env("NO_COLOR", "1")
        .output()
        .unwrap()
}

#[test]
fn run_demo_reproduces_committed_examples() {
    let out_dir = temp_out_dir();
    let result = run_demo(&out_dir);
    assert!(
        result.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(String::from_utf8_lossy(&result.stdout).contains("examples regenerated"));
    for name in REPORTS {
        let fresh = fs::read_to_string(out_dir.join(name)).unwrap();
        let committed = fs::read_to_string(examples_dir().join(name)).unwrap();
        assert_eq!(
            fresh, committed,
            "{} is stale — rerun examples/run_demo.sh",
            name
        );
    }
    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn committed_reports_are_clean_and_consistent() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .to_string_lossy()
        .to_string();
    for name in REPORTS {
        let text = fs::read_to_string(examples_dir().join(name)).unwrap();
        assert!(!text.contains("\x1b["), "{} contains ANSI escapes", name);
        assert!(!text.contains("/tmp"), "{} leaks a temp path", name);
        assert!(!text.contains(&root), "{} leaks the repository path", name);
    }
    let text = fs::read_to_string(examples_dir().join("report.txt")).unwrap();
    assert!(text.contains("Result: FAIL — 5 violation(s)"));
    assert!(text.contains("csv-diff-guard · examples/before.csv → examples/after.csv"));
    assert!(text.contains("47 of 400 IDs disappeared"));

    let md = fs::read_to_string(examples_dir().join("report.md")).unwrap();
    assert!(md.starts_with("## csv-diff-guard: ❌ FAIL (5 violation(s))"));
    assert!(md.contains(&format!("<sub>csv-diff-guard v{}</sub>", version())));
    assert!(md.contains("#### `unique-id` — ❌ FAIL"));
    assert!(md.contains("G\\|H") || md.contains("result_text"));

    let report =
        json::parse(&fs::read_to_string(examples_dir().join("report.json")).unwrap()).unwrap();
    assert_eq!(report.get("tool").unwrap().as_str(), Some("csv-diff-guard"));
    assert_eq!(report.get("version").unwrap().as_str(), Some(version()));
    assert_eq!(report.get("status").unwrap().as_str(), Some("fail"));
    assert_eq!(report.get("exit_code").unwrap(), &JsonValue::Int(1));
    assert_eq!(report.get("violations").unwrap(), &JsonValue::Int(5));
    let checks = match report.get("checks").unwrap() {
        JsonValue::Array(items) => items,
        _ => panic!("checks"),
    };
    assert_eq!(checks.len(), 6);
    let names: Vec<&str> = checks
        .iter()
        .map(|c| c.get("name").unwrap().as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        vec![
            "row-count",
            "unique-id",
            "schema",
            "null-spike",
            "length-jump",
            "suspicious-tokens"
        ]
    );
    let statuses: Vec<&str> = checks
        .iter()
        .map(|c| c.get("status").unwrap().as_str().unwrap())
        .collect();
    assert_eq!(
        statuses,
        vec!["fail", "fail", "pass", "fail", "fail", "fail"]
    );
    assert_eq!(
        report.get("rows").unwrap().get("before").unwrap(),
        &JsonValue::Int(400)
    );
    assert_eq!(
        report.get("rows").unwrap().get("after").unwrap(),
        &JsonValue::Int(356)
    );
    assert_eq!(
        report.get("config").unwrap().get("only_new").unwrap(),
        &JsonValue::Bool(true)
    );
    assert_eq!(
        report.get("config").unwrap().get("forbid_regex").unwrap(),
        &JsonValue::Array(vec![
            JsonValue::Str("SECRET_[A-Z0-9]+".to_string()),
            JsonValue::Str("\\bTODO\\b".to_string())
        ])
    );
}
