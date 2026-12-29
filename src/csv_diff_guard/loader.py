"""Load CSV, TSV, JSON and JSONL tables as string cells (standard library only)."""

from __future__ import annotations

import csv
import json
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any


class GuardError(Exception):
    """Usage / input error (reported with exit code 2)."""


@dataclass
class Dataset:
    """A table whose cells are plain strings ("" represents a missing value)."""

    path: Path
    fmt: str
    columns: list[str]
    rows: list[dict[str, str]] = field(default_factory=list)
    warnings: list[str] = field(default_factory=list)

    @property
    def n_rows(self) -> int:
        return len(self.rows)


def _to_cell(value: Any) -> str:
    if value is None:
        return ""
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, str):
        return value
    if isinstance(value, float):
        return repr(value)
    if isinstance(value, int):
        return str(value)
    return json.dumps(value, ensure_ascii=False)


def _detect_format(path: Path) -> str:
    suffix = path.suffix.lower()
    if suffix in {".tsv", ".tab"}:
        return "tsv"
    if suffix in {".jsonl", ".ndjson"}:
        return "jsonl"
    if suffix == ".json":
        return "json"
    if suffix in {".csv", ".txt"}:
        return "csv"
    raise GuardError(
        f"unsupported file extension '{path.suffix}' for {path}; expected .csv, .tsv, .json or .jsonl"
    )


def _read_text(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8-sig")
    except UnicodeDecodeError as exc:
        raise GuardError(f"{path}: not valid UTF-8 text ({exc})") from exc
    except OSError as exc:
        raise GuardError(f"cannot read {path}: {exc}") from exc


def _read_delimited(path: Path, fmt: str) -> Dataset:
    text = _read_text(path)
    warnings: list[str] = []
    if not text.strip():
        return Dataset(path=path, fmt=fmt, columns=[], rows=[], warnings=["file is empty"])

    delimiter = "\t" if fmt == "tsv" else None
    if delimiter is None:
        try:
            dialect = csv.Sniffer().sniff(text[:16384], delimiters=",;\t|")
            delimiter = dialect.delimiter
        except csv.Error:
            delimiter = ","
        if delimiter not in {",", ";", "\t", "|"}:
            delimiter = ","

    reader = csv.reader(text.splitlines(), delimiter=delimiter)
    try:
        header = next(reader)
    except StopIteration as exc:
        raise GuardError(f"{path}: no header row") from exc
    columns = [h.strip() for h in header]
    seen: set[str] = set()
    for col in columns:
        if col in seen:
            raise GuardError(f"{path}: duplicate column name '{col}'")
        seen.add(col)

    rows: list[dict[str, str]] = []
    skipped = 0
    extra_cells = 0
    for raw in reader:
        if not raw or all(cell.strip() == "" for cell in raw):
            skipped += 1
            continue
        if len(raw) > len(columns):
            extra_cells += len(raw) - len(columns)
        cells = raw[: len(columns)] + [""] * max(0, len(columns) - len(raw))
        rows.append({col: cell.strip() for col, cell in zip(columns, cells, strict=True)})
    if skipped:
        warnings.append(f"{skipped} blank line(s) skipped")
    if extra_cells:
        warnings.append(f"{extra_cells} extra cell(s) beyond the header were ignored")
    return Dataset(path=path, fmt=fmt, columns=columns, rows=rows, warnings=warnings)


def _records_to_dataset(records: list[Any], path: Path, fmt: str) -> Dataset:
    columns: list[str] = []
    seen: set[str] = set()
    rows: list[dict[str, str]] = []
    for idx, item in enumerate(records, start=1):
        if not isinstance(item, dict):
            raise GuardError(f"{path}: record {idx} is not a JSON object")
        row: dict[str, str] = {}
        for key, value in item.items():
            key_str = str(key).strip()
            if key_str not in seen:
                seen.add(key_str)
                columns.append(key_str)
            cell = _to_cell(value)
            row[key_str] = cell.strip() if isinstance(value, str) else cell
        rows.append(row)
    for row in rows:
        for col in columns:
            row.setdefault(col, "")
    return Dataset(path=path, fmt=fmt, columns=columns, rows=rows)


def _read_json(path: Path) -> Dataset:
    text = _read_text(path)
    if not text.strip():
        return Dataset(path=path, fmt="json", columns=[], rows=[], warnings=["file is empty"])
    try:
        data = json.loads(text)
    except json.JSONDecodeError as exc:
        raise GuardError(f"{path}: invalid JSON ({exc})") from exc
    if isinstance(data, dict):
        list_value = None
        for key in ("results", "data", "rows", "records", "items"):
            if isinstance(data.get(key), list):
                list_value = data[key]
                break
        if list_value is None:
            for value in data.values():
                if isinstance(value, list):
                    list_value = value
                    break
        if list_value is None:
            raise GuardError(f"{path}: JSON object has no list of records")
        data = list_value
    if not isinstance(data, list):
        raise GuardError(f"{path}: expected a JSON array of objects")
    return _records_to_dataset(data, path, "json")


def _read_jsonl(path: Path) -> Dataset:
    text = _read_text(path)
    records: list[Any] = []
    for line_no, line in enumerate(text.splitlines(), start=1):
        if not line.strip():
            continue
        try:
            obj = json.loads(line)
        except json.JSONDecodeError as exc:
            raise GuardError(f"{path}:{line_no}: invalid JSON ({exc})") from exc
        records.append(obj)
    return _records_to_dataset(records, path, "jsonl")


def load_dataset(path: str | Path) -> Dataset:
    """Load a CSV, TSV, JSON or JSONL file into a :class:`Dataset`."""
    path = Path(path)
    if not path.exists():
        raise GuardError(f"file not found: {path}")
    if path.is_dir():
        raise GuardError(f"expected a file but got a directory: {path}")
    fmt = _detect_format(path)
    if fmt in {"csv", "tsv"}:
        return _read_delimited(path, fmt)
    if fmt == "json":
        return _read_json(path)
    return _read_jsonl(path)
