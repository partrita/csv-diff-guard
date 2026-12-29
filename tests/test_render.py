from __future__ import annotations

import json

from csv_diff_guard.checks import build_report
from csv_diff_guard.config import GuardConfig
from csv_diff_guard.loader import load_dataset
from csv_diff_guard.render import render_json, render_markdown, render_report, render_text


def _report(tmp_path):
    before = tmp_path / "b.csv"
    after = tmp_path / "a.csv"
    before.write_text("id,note\nA|B,ok\nC|D,None\nE,ok\nG|H,ok\n", encoding="utf-8")
    after.write_text("id,note\nA|B,\nC|D,None\n", encoding="utf-8")
    return build_report(load_dataset(before), load_dataset(after), GuardConfig(id_col="id"), "0.1.0")


def test_text_plain_and_color(tmp_path):
    report = _report(tmp_path)
    plain = render_text(report, color=False)
    assert "\x1b[" not in plain
    assert "[FAIL] suspicious-tokens" in plain
    assert "Result: FAIL" in plain
    colored = render_text(report, color=True)
    assert "\x1b[31m" in colored and "\x1b[0m" in colored
    assert "FAIL" in colored


def test_text_skips_missing_id_check(tmp_path):
    before = tmp_path / "b.csv"
    before.write_text("id\n1\n", encoding="utf-8")
    report = build_report(load_dataset(before), load_dataset(before), GuardConfig(), "0.1.0")
    text = render_text(report)
    assert "[SKIP] unique-id" in text
    assert "Result: PASS — all checks passed (1 skipped)" in text


def test_markdown_escapes_pipes_and_shows_details(tmp_path):
    report = _report(tmp_path)
    md = render_markdown(report)
    assert md.startswith("## csv-diff-guard: ❌ FAIL")
    assert "G\\|H" in md
    assert "| Check | Status | Summary |" in md
    assert "<sub>csv-diff-guard v0.1.0</sub>" in md


def test_json_roundtrip_and_dispatch(tmp_path):
    report = _report(tmp_path)
    payload = json.loads(render_json(report))
    assert payload["tool"] == "csv-diff-guard"
    assert payload["status"] == "fail"
    assert render_report(report, "json") == render_json(report)
    assert render_report(report, "markdown") == render_markdown(report)
    assert render_report(report, "text", color=False) == render_text(report, color=False)
