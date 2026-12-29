from __future__ import annotations

import pytest

from csv_diff_guard.checks import (
    build_report,
    check_length_jump,
    check_null_spike,
    check_row_count,
    check_schema,
    check_suspicious_tokens,
    check_unique_id,
    run_checks,
)
from csv_diff_guard.config import GuardConfig
from csv_diff_guard.loader import GuardError, load_dataset
from csv_diff_guard.patterns import all_patterns, builtin_patterns, compile_user_patterns


def _ds(tmp_path, name, text):
    path = tmp_path / name
    path.write_text(text, encoding="utf-8")
    return load_dataset(path)


def test_row_count_thresholds(tmp_path):
    before = _ds(tmp_path, "b.csv", "id\n" + "".join(f"{i}\n" for i in range(100)))
    at_limit = _ds(tmp_path, "a1.csv", "id\n" + "".join(f"{i}\n" for i in range(95)))  # exactly 5% drop
    over_limit = _ds(tmp_path, "a2.csv", "id\n" + "".join(f"{i}\n" for i in range(94)))
    grown = _ds(tmp_path, "a3.csv", "id\n" + "".join(f"{i}\n" for i in range(150)))

    cfg = GuardConfig()
    assert check_row_count(before, at_limit, cfg).status == "pass"  # thresholds are exceeded when greater
    outcome = check_row_count(before, over_limit, cfg)
    assert outcome.status == "fail"
    assert outcome.details["drop_pct"] == pytest.approx(6.0)
    assert outcome.details["delta"] == -6
    assert check_row_count(before, grown, cfg).status == "pass"  # growth unlimited by default

    cfg_growth = GuardConfig(max_growth_pct=25.0)
    assert check_row_count(before, grown, cfg_growth).status == "fail"
    assert check_row_count(before, grown, cfg_growth).details["growth_pct"] == pytest.approx(50.0)

    cfg_loose = GuardConfig(max_drop_pct=10.0)
    assert check_row_count(before, over_limit, cfg_loose).status == "pass"


def test_unique_id_skipped_without_id_col(tmp_path):
    ds = _ds(tmp_path, "a.csv", "id\n1\n")
    assert check_unique_id(ds, ds, GuardConfig()).status == "skip"


def test_unique_id_missing_and_added(tmp_path):
    before = _ds(tmp_path, "b.csv", "id,v\nA,1\nB,2\nC,3\nD,4\n")
    after = _ds(tmp_path, "a.csv", "id,v\nA,1\nB,2\nC,3\nX,9\nY,8\n")
    outcome = check_unique_id(before, after, GuardConfig(id_col="id"))
    assert outcome.status == "fail"
    assert outcome.details["missing_count"] == 1
    assert outcome.details["missing_sample"] == ["D"]
    assert outcome.details["added_count"] == 2
    assert outcome.details["added_sample"] == ["X", "Y"]

    # allowing one missing ID passes
    ok = check_unique_id(before, after, GuardConfig(id_col="id", max_missing_ids=1))
    assert ok.status == "pass"


def test_unique_id_duplicates_and_missing_columns(tmp_path):
    before = _ds(tmp_path, "b.csv", "id\nA\nA\nB\n")
    after = _ds(tmp_path, "a.csv", "id\nA\nB\nB\n")
    outcome = check_unique_id(before, after, GuardConfig(id_col="id"))
    assert outcome.status == "pass"
    assert outcome.details["duplicates_before"] == 1
    assert outcome.details["duplicates_after"] == 1
    assert any("duplicate" in note for note in outcome.notes)

    with pytest.raises(GuardError):
        check_unique_id(before, after, GuardConfig(id_col="nope"))

    renamed = _ds(tmp_path, "c.csv", "other\nA\n")
    missing = check_unique_id(before, renamed, GuardConfig(id_col="id"))
    assert missing.status == "fail"
    assert "missing" in missing.summary


def test_schema_removed_added_and_order(tmp_path):
    before = _ds(tmp_path, "b.csv", "a,b,c\n1,2,3\n")
    removed = _ds(tmp_path, "r.csv", "a,c\n1,3\n")
    added = _ds(tmp_path, "ad.csv", "a,b,c,d\n1,2,3,4\n")
    reordered = _ds(tmp_path, "o.csv", "a,c,b\n1,3,2\n")

    assert check_schema(before, before, GuardConfig()).status == "pass"
    res = check_schema(before, removed, GuardConfig())
    assert res.status == "fail" and res.details["removed_columns"] == ["b"]
    assert check_schema(before, removed, GuardConfig(fail_on_removed_columns=False)).status == "pass"

    res_added = check_schema(before, added, GuardConfig())
    assert res_added.status == "pass"
    assert res_added.details["added_columns"] == ["d"]
    assert check_schema(before, added, GuardConfig(fail_on_added_columns=True)).status == "fail"

    res_order = check_schema(before, reordered, GuardConfig())
    assert res_order.status == "pass"
    assert res_order.details["order_changed"] is True


def test_null_spike(tmp_path):
    before = _ds(tmp_path, "b.csv", "id,note\n" + "".join(f"{i},x\n" for i in range(10)))
    after_same = _ds(tmp_path, "s.csv", "id,note\n" + "".join(f"{i},x\n" for i in range(10)))
    after_spike = _ds(
        tmp_path,
        "a.csv",
        "id,note\n" + "".join(f"{i},{'' if i < 4 else 'x'}\n" for i in range(10)),
    )
    cfg = GuardConfig()
    assert check_null_spike(before, after_same, cfg).status == "pass"
    outcome = check_null_spike(before, after_spike, cfg)
    assert outcome.status == "fail"
    assert outcome.details["flagged_columns"][0]["column"] == "note"
    assert outcome.details["flagged_columns"][0]["increase_pp"] == pytest.approx(40.0)

    # boundary: exactly 10 pp increase is allowed (threshold must be exceeded)
    one_null = _ds(
        tmp_path,
        "e.csv",
        "id,note\n" + "".join(f"{i},{'' if i == 0 else 'x'}\n" for i in range(10)),
    )
    two_nulls = _ds(
        tmp_path,
        "f.csv",
        "id,note\n" + "".join(f"{i},{'' if i < 2 else 'x'}\n" for i in range(10)),
    )
    assert check_null_spike(before, one_null, cfg).status == "pass"
    assert check_null_spike(before, two_nulls, cfg).status == "fail"
    # decreasing nulls never fails
    assert check_null_spike(after_spike, before, cfg).status == "pass"
    # ignore_columns excludes the column
    ignored = check_null_spike(before, after_spike, GuardConfig(ignore_columns=["note"]))
    assert ignored.status == "pass"


def test_length_jump_median_and_max(tmp_path):
    before = _ds(tmp_path, "b.csv", "id,text\n" + "".join(f"{i},abcdefghij\n" for i in range(10)))
    after = _ds(
        tmp_path,
        "a.csv",
        "id,text\n" + "".join(f"{i},{'abcdefghij' + 'X' * 12}\n" for i in range(10)),
    )
    outcome = check_length_jump(before, after, GuardConfig())
    assert outcome.status == "fail"
    col = outcome.details["flagged_columns"][0]
    assert col["column"] == "text"
    assert col["before_median"] == 10 and col["after_median"] == 22
    assert col["median_change_pct"] == pytest.approx(120.0)
    assert col["max_change_pct"] == pytest.approx(120.0)
    assert set(col["reasons"]) == {"median", "max"}

    # shrink (truncation) is caught as well
    truncated = _ds(tmp_path, "t.csv", "id,text\n" + "".join(f"{i},ab\n" for i in range(10)))
    shrink = check_length_jump(before, truncated, GuardConfig())
    assert shrink.status == "fail"
    assert shrink.details["flagged_columns"][0]["median_change_pct"] == pytest.approx(-80.0)


def test_length_jump_ignores_small_absolute_changes(tmp_path):
    # median grows from 1 to 2 chars (+100%) but absolute change is below min_median_abs_change=2
    # max grows from 5 to 9 (+80%) which is below max_len_jump_pct=100
    before = _ds(tmp_path, "b.csv", "id,t\n" + "".join(f"{i},a\n" for i in range(9)) + "9,abcde\n")
    after = _ds(tmp_path, "a.csv", "id,t\n" + "".join(f"{i},ab\n" for i in range(9)) + "9,abcdefghi\n")
    outcome = check_length_jump(before, after, GuardConfig())
    assert outcome.status == "pass"

    strict = check_length_jump(before, after, GuardConfig(min_median_abs_change=1.0))
    assert strict.status == "fail"
    assert strict.details["flagged_columns"][0]["reasons"] == ["median"]


def test_builtin_patterns_match_expected_tokens(tmp_path):
    ds = _ds(
        tmp_path,
        "a.csv",
        "id,text\n"
        "1,\"StringElement('ALA', 5) | KD 3 nM\"\n"
        "2,<html lang='en'>\n"
        "3,<script>alert(1)</script>\n"
        "4,<Foo object at 0x7fabc123>\n"
        "5,bad \ufffd byte\n"
        "6,None\n"
        "7,nan\n"
        "8,undefined\n"
        "9,#REF!\n"
        "10,Traceback (most recent call last):\n",
    )
    clean = _ds(tmp_path, "clean.csv", "id,text\n1,ok\n")
    outcome = check_suspicious_tokens(clean, ds, GuardConfig())
    assert outcome.status == "fail"
    names = {row["name"] for row in outcome.details["patterns"]}
    assert names == {
        "python-repr-call",
        "html-tag",
        "script-tag",
        "object-repr",
        "replacement-char",
        "python-none",
        "nan",
        "undefined",
        "excel-error",
        "python-traceback",
    }
    assert outcome.details["total_occurrences_after"] == 10
    for row in outcome.details["patterns"]:
        assert row["samples"], f"missing sample for {row['name']}"
        assert row["samples"][0]["row"] >= 1


def test_token_patterns_do_not_match_substrings(tmp_path):
    clean = _ds(tmp_path, "clean.csv", "id,text\n1,ok\n")
    tricky = _ds(
        tmp_path,
        "tricky.csv",
        "id,text\n1,Banana finance\n2,NoneType object\n3,StringElementList\n4,undefinedness\n",
    )
    outcome = check_suspicious_tokens(clean, tricky, GuardConfig())
    assert outcome.status == "pass"
    assert outcome.details["total_occurrences_after"] == 0


def test_only_new_ignores_existing_tokens(tmp_path):
    before = _ds(tmp_path, "b.csv", "id,note\n1,None\n2,None\n3,ok\n")
    carried = _ds(tmp_path, "c.csv", "id,note\n1,None\n2,None\n3,ok\n")
    leaked = _ds(tmp_path, "l.csv", "id,note\n1,None\n2,None\n3,\"StringElement('GLY', 3)\"\n")

    strict = check_suspicious_tokens(before, carried, GuardConfig())
    assert strict.status == "fail"
    only_new = check_suspicious_tokens(before, carried, GuardConfig(only_new=True))
    assert only_new.status == "pass"
    assert only_new.details["total_occurrences_after"] == 2
    assert only_new.details["total_new"] == 0
    assert only_new.details["total_carried_over"] == 2

    mixed = check_suspicious_tokens(before, leaked, GuardConfig(only_new=True))
    assert mixed.status == "fail"
    assert mixed.details["total_new"] == 1
    assert mixed.details["total_carried_over"] == 2
    top = mixed.details["patterns"][0]
    assert top["pattern"] == "StringElement\\("
    assert top["new_occurrences"] == 1
    none_row = next(row for row in mixed.details["patterns"] if row["name"] == "python-none")
    assert none_row["occurrences_after"] == 2 and none_row["new_occurrences"] == 0


def test_custom_forbid_regex_and_ignore_columns(tmp_path):
    clean = _ds(tmp_path, "clean.csv", "id,text\n1,ok\n")
    dirty = _ds(tmp_path, "dirty.csv", "id,text\n1,secret=SECRET_ABC123\n2,TODO fix\n")
    patterns = all_patterns([r"SECRET_[A-Z0-9]+", r"\bTODO\b"])
    outcome = check_suspicious_tokens(
        clean, dirty, GuardConfig(forbid_regex=[r"SECRET_[A-Z0-9]+", r"\bTODO\b"]), patterns=patterns
    )
    assert outcome.status == "fail"
    custom = [row for row in outcome.details["patterns"] if not row["builtin"]]
    assert len(custom) == 2
    assert {row["new_occurrences"] for row in custom} == {1}

    # regex supplied via config only, no explicit patterns argument
    via_config = check_suspicious_tokens(clean, dirty, GuardConfig(forbid_regex=[r"SECRET_[A-Z0-9]+"]))
    assert via_config.status == "fail"
    assert via_config.details["total_new"] == 1

    ignored = check_suspicious_tokens(
        clean, dirty, GuardConfig(forbid_regex=[r"SECRET_[A-Z0-9]+", r"\bTODO\b"], ignore_columns=["text"])
    )
    assert ignored.status == "pass"

    with pytest.raises(GuardError):
        compile_user_patterns(["(unclosed"])
    with pytest.raises(GuardError):
        compile_user_patterns([""])
    assert len(builtin_patterns()) == 10


def test_jsonl_and_tsv_inputs_work(tmp_path):
    before = _ds(tmp_path, "b.jsonl", '{"id": "A", "v": "x"}\n{"id": "B", "v": "y"}\n')
    after = _ds(tmp_path, "a.tsv", "id\tv\nA\tx\nC\tz\n")
    outcomes = run_checks(before, after, GuardConfig(id_col="id"))
    by_name = {o.name: o for o in outcomes}
    assert by_name["row-count"].status == "pass"
    assert by_name["unique-id"].status == "fail"
    assert by_name["unique-id"].details["missing_sample"] == ["B"]
    assert by_name["unique-id"].details["added_sample"] == ["C"]


def test_build_report_status_and_shape(tmp_path):
    before = _ds(tmp_path, "b.csv", "id,note\n1,ok\n2,ok\n3,ok\n4,ok\n5,ok\n")
    after = _ds(tmp_path, "a.csv", "id,note\n1,ok\n2,None\n")
    report = build_report(before, after, GuardConfig(id_col="id"), version="0.1.0")
    assert report["tool"] == "csv-diff-guard"
    assert report["status"] == "fail"
    assert report["exit_code"] == 1
    assert report["violations"] == 3  # row-count, unique-id, suspicious-tokens
    assert [c["name"] for c in report["checks"]] == [
        "row-count",
        "unique-id",
        "schema",
        "null-spike",
        "length-jump",
        "suspicious-tokens",
    ]
    assert report["rows"] == {"before": 5, "after": 2}
    assert report["columns"] == {"before": 2, "after": 2}
    assert report["config"]["id_col"] == "id"

    clean_report = build_report(before, before, GuardConfig(id_col="id"), version="0.1.0")
    assert clean_report["status"] == "pass"
    assert clean_report["exit_code"] == 0
    assert clean_report["violations"] == 0
