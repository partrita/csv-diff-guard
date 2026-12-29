from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "src"
EXAMPLES = ROOT / "examples"
BEFORE = "examples/before.csv"
AFTER = "examples/after.csv"
CONFIG = "examples/guard.toml"
BEFORE_PATH = EXAMPLES / "before.csv"


def _run(*args: str) -> subprocess.CompletedProcess[str]:
    env = dict(os.environ)
    env["PYTHONPATH"] = str(SRC) + os.pathsep + env.get("PYTHONPATH", "")
    env["NO_COLOR"] = "1"
    return subprocess.run(
        [sys.executable, "-m", "csv_diff_guard", *args],
        capture_output=True,
        text=True,
        env=env,
        cwd=str(ROOT),
        timeout=120,
    )


def test_version_and_help():
    version = _run("--version")
    assert version.returncode == 0
    assert "csv-diff-guard 0.1.0" in version.stdout
    help_res = _run("--help")
    assert help_res.returncode == 0
    assert "--forbid-regex" in help_res.stdout


def test_example_with_config_fails_with_five_violations():
    res = _run(str(BEFORE), str(AFTER), "--config", str(CONFIG))
    assert res.returncode == 1
    out = res.stdout
    assert "csv-diff-guard · examples/before.csv → examples/after.csv" in out
    assert "[FAIL] row-count" in out
    assert "[FAIL] unique-id" in out
    assert "[PASS] schema" in out
    assert "[FAIL] null-spike" in out
    assert "[FAIL] length-jump" in out
    assert "[FAIL] suspicious-tokens" in out
    assert "47 of 400 IDs disappeared" in out
    assert "StringElement\\(" in out
    assert "custom /SECRET_[A-Z0-9]+/" in out
    assert "Result: FAIL — 5 violation(s)" in out


def test_example_default_run_without_id_col_skips_id_check():
    res = _run(str(BEFORE), str(AFTER), "--no-color")
    assert res.returncode == 1
    assert "[SKIP] unique-id" in res.stdout
    assert "Result: FAIL — 4 violation(s)" in res.stdout


def test_json_output():
    res = _run(str(BEFORE), str(AFTER), "--config", str(CONFIG), "--format", "json")
    assert res.returncode == 1
    report = json.loads(res.stdout)
    assert report["tool"] == "csv-diff-guard"
    assert report["status"] == "fail"
    assert report["exit_code"] == 1
    assert report["violations"] == 5
    checks = {c["name"]: c for c in report["checks"]}
    assert checks["unique-id"]["details"]["missing_count"] == 47
    assert checks["unique-id"]["details"]["added_count"] == 3
    assert checks["row-count"]["details"]["after_rows"] == 356
    assert checks["suspicious-tokens"]["details"]["total_new"] == 354
    assert checks["suspicious-tokens"]["details"]["total_carried_over"] == 4
    assert checks["schema"]["details"]["added_columns"] == ["llm_summary"]
    assert report["config"]["only_new"] is True


def test_markdown_output_and_step_summary_shape():
    res = _run(str(BEFORE), str(AFTER), "--config", str(CONFIG), "--format", "markdown")
    assert res.returncode == 1
    out = res.stdout
    assert out.startswith("## csv-diff-guard: ❌ FAIL (5 violation(s))")
    assert "| `row-count` | ❌ FAIL |" in out
    assert "| `schema` | ✅ PASS |" in out
    assert "### Details" in out
    assert "#### `unique-id` — ❌ FAIL" in out
    assert "missing IDs (47)" in out


def test_clean_pair_passes_exit_0(tmp_path):
    res = _run(str(BEFORE), str(BEFORE), "--config", str(CONFIG))
    assert res.returncode == 0
    assert "Result: PASS — all checks passed" in res.stdout


def test_identical_copy_passes(tmp_path):
    copy = tmp_path / "after_copy.csv"
    copy.write_text(BEFORE_PATH.read_text(encoding="utf-8"), encoding="utf-8")
    res = _run(str(BEFORE), str(copy), "--id-col", "record_id", "--only-new", "--format", "json")
    assert res.returncode == 0
    report = json.loads(res.stdout)
    assert report["status"] == "pass"
    assert report["violations"] == 0


def test_cli_flag_overrides_config(tmp_path):
    # config forbids a drop > 2%, flag raises it to 20% -> row-count passes
    res = _run(str(BEFORE), str(AFTER), "--config", str(CONFIG), "--max-drop-pct", "20", "--format", "json")
    assert res.returncode == 1  # other checks still fail
    report = json.loads(res.stdout)
    checks = {c["name"]: c for c in report["checks"]}
    assert checks["row-count"]["status"] == "pass"

    # allow removed columns via --no-fail-on-removed-columns
    removed = _run(
        str(BEFORE), str(AFTER), "--config", str(CONFIG), "--fail-on-added-columns", "--format", "json"
    )
    report2 = json.loads(removed.stdout)
    checks2 = {c["name"]: c for c in report2["checks"]}
    assert checks2["schema"]["status"] == "fail"
    assert report2["violations"] == 6


def test_only_new_flag(tmp_path):
    before = tmp_path / "b.csv"
    after = tmp_path / "a.csv"
    before.write_text("id,note\n1,None\n2,ok\n", encoding="utf-8")
    after.write_text("id,note\n1,None\n2,ok\n", encoding="utf-8")
    strict = _run(str(before), str(after), "--id-col", "id")
    assert strict.returncode == 1  # carried-over None fails without --only-new
    lenient = _run(str(before), str(after), "--id-col", "id", "--only-new")
    assert lenient.returncode == 0
    assert "carried over" in lenient.stdout


def test_usage_errors_exit_2(tmp_path):
    missing = _run(str(tmp_path / "nope.csv"), str(AFTER))
    assert missing.returncode == 2
    assert "error" in missing.stderr.lower()

    bad_regex = _run(str(BEFORE), str(BEFORE), "--forbid-regex", "(unclosed")
    assert bad_regex.returncode == 2
    assert "invalid forbid_regex" in bad_regex.stderr

    bad_config = tmp_path / "bad.toml"
    bad_config.write_text("unknown_key = 1\n", encoding="utf-8")
    res = _run(str(BEFORE), str(BEFORE), "--config", str(bad_config))
    assert res.returncode == 2
    assert "unknown config key" in res.stderr

    bad_id = _run(str(BEFORE), str(BEFORE), "--id-col", "nope")
    assert bad_id.returncode == 2
    assert "not found" in bad_id.stderr

    assert _run(str(BEFORE)).returncode == 2  # argparse missing positional


def test_output_file_and_quiet(tmp_path):
    out_file = tmp_path / "reports" / "guard.md"
    res = _run(
        str(BEFORE),
        str(AFTER),
        "--config",
        str(CONFIG),
        "--format",
        "markdown",
        "--output",
        str(out_file),
        "--quiet",
    )
    assert res.returncode == 1
    assert res.stdout == ""
    text = out_file.read_text(encoding="utf-8")
    assert text.startswith("## csv-diff-guard: ❌ FAIL")
    # files never contain ANSI escapes
    assert "\x1b[" not in text


def test_committed_example_reports_exist():
    for name in ("report.txt", "report.md", "report.json"):
        path = EXAMPLES / name
        assert path.exists(), name
    report = json.loads((EXAMPLES / "report.json").read_text(encoding="utf-8"))
    assert report["violations"] == 5
