#!/usr/bin/env python3
"""Generate the synthetic example pair in ``examples/``.

``before.csv`` is a clean 400-row assay export. ``after.csv`` simulates a
plausible "exit 0 but silently broken" pipeline run:

* 47 rows silently dropped, 3 re-keyed rows added (400 → 356 rows)
* a new ``llm_summary`` column was added
* 353 ``result_text`` cells were wrapped with a leaked Python repr
  (``StringElement('CYS', 42) | ...``) → length jump + token leak
* ``notes`` was blanked for about a third of the rows → null spike
* four literal ``None`` notes already existed in ``before`` and are carried over
* one row carries a leaked ``SECRET_TOKEN_...`` string caught by the example config

Usage::

    python scripts/make_examples.py
"""

from __future__ import annotations

import csv
import random
from pathlib import Path

SEED = 20261229
N_ROWS = 400
N_DROP = 47
N_ADDED = 3
OUT_DIR = Path(__file__).resolve().parent.parent / "examples"

ASSAYS = ["ELISA", "SPR", "BLI", "Flow cytometry"]
NOTES = [
    "ok",
    "repeat requested",
    "hemolysis observed",
    "plate batch B",
    "low volume",
    "dilution 1:4",
    "re-check next week",
    "diluted 1:2",
    "operator: J. Kim",
]
SUMMARY_TEMPLATES = [
    "Binding confirmed; recommend repeat.",
    "Weak signal; consider re-test.",
    "High affinity hit.",
    "Inconclusive; review raw trace.",
]
RESIDUES = ["ALA", "CYS", "GLY", "SER", "TYR", "TRP", "LYS"]


def _result_text(rng: random.Random) -> str:
    kind = rng.random()
    if kind < 0.30:
        return f"KD {rng.uniform(0.5, 80.0):.1f} nM"
    if kind < 0.55:
        return f"IC50 {rng.uniform(0.1, 50.0):.2f} uM"
    if kind < 0.78:
        return f"titer 1:{rng.choice([80, 160, 320, 640, 1280])}"
    if kind < 0.94:
        return f"EC50 {rng.uniform(0.2, 5.0):.2f} nM"
    return f"KD {rng.uniform(100.0, 999.0):.1f} nM (repeat run)"


def main() -> None:
    rng = random.Random(SEED)
    OUT_DIR.mkdir(parents=True, exist_ok=True)

    # Four rows whose notes already hold the literal string "None" in before.csv.
    none_notes_rows = {50, 150, 250, 350}

    before_rows: list[dict[str, str]] = []
    for i in range(1, N_ROWS + 1):
        notes = rng.choice(NOTES)
        if i - 1 in none_notes_rows:
            notes = "None"
        elif rng.random() < 0.02:
            notes = ""
        before_rows.append(
            {
                "record_id": f"AS-{i:06d}",
                "sample_code": f"S26-{i:04d}",
                "assay": rng.choice(ASSAYS),
                "result_text": _result_text(rng),
                "notes": notes,
                "updated_at": f"2026-12-01 {(8 + i % 9):02d}:{(i * 7) % 60:02d}",
            }
        )

    # Drop 47 rows that are not the protected "None" rows.
    # none_notes_rows uses i-1, i.e. the 0-based row index.
    protected = set(none_notes_rows)
    candidates = [idx for idx in range(N_ROWS) if idx not in protected]
    drop_indices = set(rng.sample(candidates, N_DROP))
    kept = [(idx, row) for idx, row in enumerate(before_rows) if idx not in drop_indices]

    # Pick one kept row for the leaked secret in notes (not a None row).
    secret_candidates = [pos for pos, (idx, _row) in enumerate(kept) if idx not in protected]
    secret_pos = rng.choice(secret_candidates)

    after_rows: list[dict[str, str]] = []
    for pos, (_idx, row) in enumerate(kept):
        out = dict(row)
        residue = rng.choice(RESIDUES)
        out["result_text"] = f"StringElement('{residue}', {rng.randint(1, 300)}) | {row['result_text']}"
        if pos == secret_pos:
            out["notes"] = "debug: SECRET_TOKEN_9F3A2B"
        elif _idx not in protected and rng.random() < 0.32:
            out["notes"] = ""
        out["llm_summary"] = rng.choice(SUMMARY_TEMPLATES)
        after_rows.append(out)

    for extra in range(1, N_ADDED + 1):
        number = N_ROWS + extra
        after_rows.append(
            {
                "record_id": f"AS-{number:06d}",
                "sample_code": f"S26-{number:04d}",
                "assay": rng.choice(ASSAYS),
                "result_text": _result_text(rng),
                "notes": "re-ingested",
                "updated_at": "2026-12-02 06:30",
                "llm_summary": "New record from re-ingest.",
            }
        )
    after_rows.sort(key=lambda row: row["record_id"])

    before_columns = ["record_id", "sample_code", "assay", "result_text", "notes", "updated_at"]
    after_columns = before_columns + ["llm_summary"]

    with (OUT_DIR / "before.csv").open("w", newline="", encoding="utf-8") as fh:
        writer = csv.DictWriter(fh, fieldnames=before_columns, lineterminator="\n")
        writer.writeheader()
        writer.writerows(before_rows)
    with (OUT_DIR / "after.csv").open("w", newline="", encoding="utf-8") as fh:
        writer = csv.DictWriter(fh, fieldnames=after_columns, lineterminator="\n")
        writer.writeheader()
        writer.writerows(after_rows)

    print(f"wrote {len(before_rows)} rows -> {OUT_DIR / 'before.csv'}")
    print(f"wrote {len(after_rows)} rows -> {OUT_DIR / 'after.csv'}")


if __name__ == "__main__":
    main()
