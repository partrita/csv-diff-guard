from __future__ import annotations

import json

import pytest

from csv_diff_guard.loader import GuardError, load_dataset


def test_load_csv_basic(tmp_path):
    path = tmp_path / "data.csv"
    path.write_text("id,value\nA,1\nB,2\n", encoding="utf-8")
    ds = load_dataset(path)
    assert ds.fmt == "csv"
    assert ds.columns == ["id", "value"]
    assert ds.n_rows == 2
    assert ds.rows[1] == {"id": "B", "value": "2"}


def test_load_csv_bom_whitespace_and_quotes(tmp_path):
    path = tmp_path / "bom.csv"
    path.write_bytes('\ufeffid,text\n A ,"hello, world"\n'.encode())
    ds = load_dataset(path)
    assert ds.columns == ["id", "text"]
    assert ds.rows == [{"id": "A", "text": "hello, world"}]


def test_load_csv_sniffs_delimiters(tmp_path):
    semi = tmp_path / "semi.csv"
    semi.write_text("id;value\nA;1\n", encoding="utf-8")
    assert load_dataset(semi).rows == [{"id": "A", "value": "1"}]

    pipe = tmp_path / "pipe.csv"
    pipe.write_text("id|value\nA|1\n", encoding="utf-8")
    assert load_dataset(pipe).rows == [{"id": "A", "value": "1"}]


def test_load_tsv(tmp_path):
    path = tmp_path / "data.tsv"
    path.write_text("id\tvalue\nA\t1\n", encoding="utf-8")
    ds = load_dataset(path)
    assert ds.fmt == "tsv"
    assert ds.rows == [{"id": "A", "value": "1"}]


def test_load_csv_blank_lines_and_extra_cells(tmp_path):
    path = tmp_path / "messy.csv"
    path.write_text("id,value\n\nA,1,extra\n   \nB,2\n", encoding="utf-8")
    ds = load_dataset(path)
    assert ds.n_rows == 2
    assert any("blank line" in w for w in ds.warnings)
    assert any("extra cell" in w for w in ds.warnings)


def test_load_json_array_and_wrapped(tmp_path):
    arr = tmp_path / "arr.json"
    arr.write_text(
        json.dumps([{"id": "A", "value": 0.5, "flag": True, "note": None}, {"id": "B", "value": 2}]),
        encoding="utf-8",
    )
    ds = load_dataset(arr)
    assert ds.fmt == "json"
    assert ds.columns == ["id", "value", "flag", "note"]
    assert ds.rows[0] == {"id": "A", "value": "0.5", "flag": "true", "note": ""}
    assert ds.rows[1] == {"id": "B", "value": "2", "flag": "", "note": ""}

    wrapped = tmp_path / "wrapped.json"
    wrapped.write_text(json.dumps({"meta": 1, "results": [{"id": "A", "value": "x"}]}), encoding="utf-8")
    assert load_dataset(wrapped).rows == [{"id": "A", "value": "x"}]


def test_load_json_nested_values_become_json_text(tmp_path):
    path = tmp_path / "nested.json"
    path.write_text(json.dumps([{"id": "A", "tags": ["x", "y"]}]), encoding="utf-8")
    ds = load_dataset(path)
    assert ds.rows[0]["tags"] == '["x", "y"]'


def test_load_jsonl(tmp_path):
    path = tmp_path / "data.jsonl"
    path.write_text('{"id": "A", "value": 1}\n\n{"id": "B", "value": 2, "extra": "x"}\n', encoding="utf-8")
    ds = load_dataset(path)
    assert ds.fmt == "jsonl"
    assert ds.columns == ["id", "value", "extra"]
    assert ds.n_rows == 2
    assert ds.rows[1]["extra"] == "x"


def test_empty_files_are_returned_with_warning(tmp_path):
    empty = tmp_path / "empty.csv"
    empty.write_text("", encoding="utf-8")
    ds = load_dataset(empty)
    assert ds.n_rows == 0 and ds.columns == []
    assert any("empty" in w for w in ds.warnings)

    header_only = tmp_path / "header.csv"
    header_only.write_text("id,value\n", encoding="utf-8")
    ds2 = load_dataset(header_only)
    assert ds2.n_rows == 0 and ds2.columns == ["id", "value"]


def test_loader_errors(tmp_path):
    with pytest.raises(GuardError):
        load_dataset(tmp_path / "missing.csv")

    dup = tmp_path / "dup.csv"
    dup.write_text("id,value,value\nA,1,2\n", encoding="utf-8")
    with pytest.raises(GuardError, match="duplicate column"):
        load_dataset(dup)

    bad_ext = tmp_path / "data.xlsx"
    bad_ext.write_text("x", encoding="utf-8")
    with pytest.raises(GuardError):
        load_dataset(bad_ext)

    bad_json = tmp_path / "bad.json"
    bad_json.write_text("{nope", encoding="utf-8")
    with pytest.raises(GuardError):
        load_dataset(bad_json)

    bad_jsonl = tmp_path / "bad.jsonl"
    bad_jsonl.write_text('{"a": 1}\n[1, 2]\n', encoding="utf-8")
    with pytest.raises(GuardError):
        load_dataset(bad_jsonl)

    not_list = tmp_path / "obj.json"
    not_list.write_text('{"a": 1}', encoding="utf-8")
    with pytest.raises(GuardError):
        load_dataset(not_list)

    binary = tmp_path / "bin.csv"
    binary.write_bytes(b"\xff\xfe\x00\x01")
    with pytest.raises(GuardError):
        load_dataset(binary)
