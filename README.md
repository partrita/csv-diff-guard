# csv-diff-guard

[![CI](https://github.com/partrita/csv-diff-guard/actions/workflows/ci.yml/badge.svg)](https://github.com/partrita/csv-diff-guard/actions/workflows/ci.yml)
[![GitHub release](https://img.shields.io/github/v/release/partrita/csv-diff-guard?color=blue)](https://github.com/partrita/csv-diff-guard/releases)
[![Python 3.10+](https://img.shields.io/badge/python-3.10%2B-3776AB.svg?logo=python&logoColor=white)](pyproject.toml)
[![dependencies: none*](https://img.shields.io/badge/dependencies-none*-brightgreen.svg)](pyproject.toml)
[![License: MIT](https://img.shields.io/badge/license-MIT-yellow.svg)](LICENSE)

**Your pipeline exited 0. Did it silently corrupt the data?**

LLM enrichment steps, re-exports and "small refactors" tend to fail *quietly*: no exception, exit code 0, but rows vanished, IDs were re-keyed, a column filled with blanks, strings got wrapped in Python reprs like `StringElement('GLY', 135) | …`, or `None` / `nan` / `undefined` leaked into cells. `csv-diff-guard` compares a `before` and an `after` table (CSV, TSV, JSON or JSONL) and **exits 1 the moment one of six guards trips** — with a terminal report, a GitHub Step Summary-ready Markdown report, or JSON.

- **Zero runtime dependencies** on Python 3.11+ (stdlib only; Python 3.10 installs `tomli` solely to read TOML config files)
- **One command, one exit code** — drop it into CI, a Makefile or a cron job
- **Fast** — the 400-row example pair runs in well under a second

<sub>`*` `pip` shows no dependencies on Python 3.11+; the `tomli` marker dependency is installed only on Python 3.10.</sub>

## What it catches

| Check | What it catches | Default trigger |
|---|---|---|
| `row-count` | Silent row deletion (or runaway growth) | row drop > `max_drop_pct` (5%) |
| `unique-id` | IDs that disappeared / were replaced by new IDs | any missing ID (`max_missing_ids = 0`) |
| `schema` | Dropped columns, added columns, column reordering | removed column fails; added column reported (fails with `--fail-on-added-columns`) |
| `null-spike` | A column suddenly filling with empty values | null-rate increase > `null_increase_pp` (10 pp) |
| `length-jump` | Truncated or bloated strings (repr leaks, concatenation bugs) | median or max string length change > 50% / 100% |
| `suspicious-tokens` | `StringElement(`, `<html`, `<script`, Python `None`, `nan`, `undefined`, `\ufffd`, `<Foo object at 0x…>`, `#REF!`, tracebacks + your own `--forbid-regex` | any occurrence (`--only-new` counts only newly introduced ones) |

## Quick start

No install needed — run straight from git with [`uvx`](https://docs.astral.sh/uv/):

```bash
uvx --from git+https://github.com/partrita/csv-diff-guard \
  csv-diff-guard examples/before.csv examples/after.csv --config examples/guard.toml
```

Or install it:

```bash
pip install git+https://github.com/partrita/csv-diff-guard
# PyPI release is planned — until then install from git (or clone + pip install -e .)
```

Try it on the bundled example pair, which simulates a plausible "exit 0 but broken" re-export:

```bash
csv-diff-guard examples/before.csv examples/after.csv --config examples/guard.toml
# exit code 1 — 5 violations
```

### In CI (GitHub Actions)

```yaml
- name: Guard the data export
  run: |
    uvx --from git+https://github.com/partrita/csv-diff-guard \
      csv-diff-guard data/before.csv data/after.csv \
      --config guard.toml --format markdown --output guard.md

- name: Publish the guard report
  if: always()
  run: cat guard.md >> "$GITHUB_STEP_SUMMARY"
```

The step fails (exit 1) when a guard trips, so the pipeline stops before the corrupted file is published; the Markdown report shows exactly which IDs vanished and which cells leaked tokens.

## The example pair

`examples/before.csv` is a clean 400-row assay export. `examples/after.csv` (356 rows, 7 columns) simulates a broken re-export:

- 47 rows silently dropped, 3 rows re-keyed (`AS-000401`…`AS-000403`)
- a new `llm_summary` column was added
- 353 `result_text` cells were wrapped with a leaked Python repr (`StringElement('GLY', 135) | KD 38.1 nM`) → **length jump + token leak**
- `notes` was blanked for about a third of the rows → **null spike**
- four literal `None` notes already existed in `before.csv` and are carried over (ignored thanks to `only_new = true`)
- one row carries a leaked `SECRET_TOKEN_...` string caught by the example `forbid_regex`

Regenerate the pair any time with `python scripts/make_examples.py` (deterministic seed).

### Actual terminal output

```text
$ csv-diff-guard examples/before.csv examples/after.csv --config examples/guard.toml
```

```text
csv-diff-guard · examples/before.csv → examples/after.csv
format: csv  ·  400 rows × 6 columns → 356 rows × 7 columns

  [FAIL] row-count          row drop 11.0% exceeds max drop 2% — rows 400 → 356 (-44, -11.0%)
  [FAIL] unique-id          47 of 400 IDs disappeared (max 0): AS-000005, AS-000009, AS-000016 …
         · missing IDs (47): AS-000005, AS-000009, AS-000016, AS-000028, AS-000036, AS-000055, AS-000058, AS-000059, AS-000066, AS-000069, … (+37 more)
         · new IDs (3): AS-000401, AS-000402, AS-000403
  [PASS] schema             6 → 7 columns; added: llm_summary
         · added columns: llm_summary
         · note: added columns are allowed by default (fail_on_added_columns = false)
  [FAIL] null-spike         1 column(s) gained nulls: notes +29.4 pp (max 5 pp allowed)
         · notes: nulls 6 → 110 (1.5% → 30.9%, +29.4 pp)
  [FAIL] length-jump        1 column(s) changed length sharply: result_text median 12 → 39 chars (+225.0%), max 24 → 52 (+116.7%)
         · result_text [median+max]: median 12 → 39 chars (+225.0%), max 24 → 52 (+116.7%)
  [FAIL] suspicious-tokens  354 new suspicious token occurrence(s) (4 pre-existing carried over, ignored); top: StringElement\( (353 new)
         · python-repr-call (StringElement\() ×353 (353 new) — result_text: 353; e.g. row 1 [result_text]: "StringElement('GLY', 135) | KD 38.1 nM"
         · custom /SECRET_[A-Z0-9]+/ ×1 (1 new) — notes: 1; e.g. row 173 [notes]: "debug: SECRET_TOKEN_9F3A2B"
         · python-none (\bNone\b) ×4 (0 new) — notes: 4; e.g. row 46 [notes]: "None"

Result: FAIL — 5 violation(s)
```

The exact files produced by the command above are committed as `examples/report.txt`, `examples/report.md` and `examples/report.json`.

### Markdown output (`--format markdown`)

Ideal for `$GITHUB_STEP_SUMMARY` or a PR comment:

```markdown
## csv-diff-guard: ❌ FAIL (5 violation(s))

`examples/before.csv` → `examples/after.csv` · 400 → 356 rows · 6 → 7 columns

| Check | Status | Summary |
|---|---|---|
| `row-count` | ❌ FAIL | row drop 11.0% exceeds max drop 2% — rows 400 → 356 (-44, -11.0%) |
| `unique-id` | ❌ FAIL | 47 of 400 IDs disappeared (max 0): AS-000005, AS-000009, AS-000016 … |
| `schema` | ✅ PASS | 6 → 7 columns; added: llm_summary |
| `null-spike` | ❌ FAIL | 1 column(s) gained nulls: notes +29.4 pp (max 5 pp allowed) |
| `length-jump` | ❌ FAIL | 1 column(s) changed length sharply: result_text median 12 → 39 chars (+225.0%), max 24 → 52 (+116.7%) |
| `suspicious-tokens` | ❌ FAIL | 354 new suspicious token occurrence(s) (4 pre-existing carried over, ignored); top: StringElement\\( (353 new) |

### Details

#### `unique-id` — ❌ FAIL

- missing IDs (47): AS-000005, AS-000009, AS-000016, AS-000028, AS-000036, AS-000055, AS-000058, AS-000059, AS-000066, AS-000069, … (+37 more)
- new IDs (3): AS-000401, AS-000402, AS-000403

#### `null-spike` — ❌ FAIL

- notes: nulls 6 → 110 (1.5% → 30.9%, +29.4 pp)
```

### JSON output (`--format json`)

```json
{
  "tool": "csv-diff-guard",
  "version": "0.1.0",
  "before": "examples/before.csv",
  "after": "examples/after.csv",
  "formats": { "before": "csv", "after": "csv" },
  "rows": { "before": 400, "after": 356 },
  "columns": { "before": 6, "after": 7 },
  "status": "fail",
  "exit_code": 1,
  "violations": 5,
  "checks": [
    {
      "name": "row-count",
      "status": "fail",
      "summary": "row drop 11.0% exceeds max drop 2% — rows 400 → 356 (-44, -11.0%)",
      "details": { "before_rows": 400, "after_rows": 356, "delta": -44, "drop_pct": 11.0 },
      "notes": []
    },
    {
      "name": "suspicious-tokens",
      "status": "fail",
      "summary": "354 new suspicious token occurrence(s) (4 pre-existing carried over, ignored); top: StringElement\\( (353 new)",
      "details": {
        "only_new": true,
        "patterns_scanned": 12,
        "total_occurrences_after": 358,
        "total_new": 354,
        "total_carried_over": 4,
        "patterns": [
          {
            "name": "custom:#1",
            "pattern": "SECRET_[A-Z0-9]+",
            "builtin": false,
            "occurrences_after": 1,
            "new_occurrences": 1,
            "columns": [ { "column": "notes", "before": 0, "after": 1, "new": 1 } ],
            "samples": [ { "row": 173, "column": "notes", "match": "SECRET_TOKEN", "cell": "debug: SECRET_TOKEN_9F3A2B" } ]
          }
        ]
      }
    }
  ],
  "config": { "id_col": "record_id", "max_drop_pct": 2.0, "only_new": true }
}
```

(Excerpt — the real file has all six checks and every flagged column.)

## CLI reference

```text
csv-diff-guard BEFORE AFTER [options]
```

| Option | Default | Description |
|---|---|---|
| `--id-col COLUMN` | none | Unique ID column; without it the `unique-id` check is skipped |
| `--max-drop-pct PCT` | `5` | Max allowed row drop (% of before rows) |
| `--max-growth-pct PCT` | no limit | Max allowed row growth (%) |
| `--max-missing-ids N` | `0` | Max allowed disappeared IDs |
| `--fail-on-removed-columns` / `--no-fail-on-removed-columns` | on | Fail when a column disappears |
| `--fail-on-added-columns` / `--no-fail-on-added-columns` | off | Fail when a new column appears |
| `--null-increase-pp PP` | `10` | Max allowed null-rate increase (percentage points) |
| `--median-len-jump-pct PCT` | `50` | Max relative change of a column's median string length |
| `--max-len-jump-pct PCT` | `100` | Max relative change of a column's max string length |
| `--min-median-abs-change CHARS` | `2` | Minimum absolute median change before the median rule applies |
| `--min-max-abs-change CHARS` | `10` | Minimum absolute max change before the max rule applies |
| `--only-new` / `--no-only-new` | off | Count only suspicious tokens **newly introduced** in `after` |
| `--forbid-regex REGEX` | — | Extra regex to forbid (repeatable; appended to config patterns) |
| `--ignore-column COLUMN` | — | Skip a column in null, length and token checks (repeatable) |
| `--config FILE` | — | TOML config file (see below) |
| `--format text\|json\|markdown` | `text` | Report format |
| `--output FILE` | — | Also write the report to a file (never contains ANSI colors) |
| `--quiet` | off | Do not print the report to stdout |
| `--no-color` | off | Disable ANSI colors in text output (also honors `NO_COLOR`) |
| `--version` | — | Show version |

**Exit codes:** `0` all checks passed · `1` one or more guards tripped · `2` usage/input error (missing file, bad config, invalid regex, unknown column).

## Configuration file (`guard.toml`)

```toml
id_col = "record_id"
max_drop_pct = 2.0
max_growth_pct = 25.0
max_missing_ids = 0
fail_on_removed_columns = true
fail_on_added_columns = false
null_increase_pp = 5.0
median_len_jump_pct = 30.0
max_len_jump_pct = 50.0
min_median_abs_change = 2.0
min_max_abs_change = 10.0
only_new = true
forbid_regex = ['SECRET_[A-Z0-9]+', '\bTODO\b']
ignore_columns = ['updated_at']
```

- Keys can live at the top level or under a `[guard]` table. Unknown keys and wrong types exit `2` with a clear message.
- **Precedence:** CLI flags override config values (`None` on the CLI means "not given").
- `--forbid-regex` and `--ignore-column` are **appended** to the lists from the config file.
- `--no-only-new` etc. can switch a config-file boolean back off.

## Built-in suspicious token patterns

| Name | Pattern | Catches |
|---|---|---|
| `python-repr-call` | `StringElement\(` | Leaked `StringElement(` reprs from Python object serialization |
| `html-tag` | `<html\b` (case-insensitive) | Raw HTML pages in cells |
| `script-tag` | `<script\b` (case-insensitive) | Injected script tags (XSS / prompt-injection artifacts) |
| `object-repr` | `<[^<>\n]{0,80}object at 0x[0-9a-fA-F]+>` | Python object reprs such as `<Foo object at 0x7f…>` |
| `replacement-char` | `\ufffd` | Mojibake / broken encoding |
| `python-none` | `\bNone\b` | Stringified Python `None` (whole word only — `NoneType` is not matched) |
| `nan` | `\bnan\b` (case-insensitive) | Stringified NaN (whole word only — `Banana` is not matched) |
| `undefined` | `\bundefined\b` (case-insensitive) | JavaScript `undefined` |
| `excel-error` | `#(REF!\|VALUE!\|DIV/0!\|N/A)` | Spreadsheet error cells |
| `python-traceback` | `Traceback \(most recent call last\)` | Error text written into a data cell |

Use `--forbid-regex` (or `forbid_regex` in config) for anything domain-specific, e.g. `--forbid-regex 'sk-[A-Za-z0-9]{20,}'` or `--forbid-regex '\bTODO\b'`. Custom patterns are labelled `custom:#1`, `custom:#2`, … with their source shown in reports.

### `--only-new` in one sentence

Without it, any occurrence in `after` fails the check — including placeholders that were already there. With `--only-new`, occurrences are counted per *(pattern, column)* in `before` and subtracted: only tokens **introduced** in `after` fail, while pre-existing ones are reported as "carried over, ignored". This is what you want when a legacy export already contains literal `None`s and you only care about new leaks.

## How each check is computed

- **Null** = a cell that is empty after trimming whitespace (`""`). Literal `None`, `nan` and `undefined` are **not** nulls — they are caught by `suspicious-tokens`.
- **Row drop %** = `(before_rows − after_rows) / before_rows × 100`. **Growth %** = `(after_rows − before_rows) / before_rows × 100`.
- **Null-rate increase (pp)** = `(after_nulls / after_rows − before_nulls / before_rows) × 100`, and the rule only fires if the absolute null count also increased.
- **String length change %** = `(after − before) / max(before, 1) × 100` for the median and the maximum of a column. The relative threshold must be exceeded **and** the absolute change must be at least `min_median_abs_change` / `min_max_abs_change` chars, so columns like 1-char flags do not trip on trivial shifts. Both growth and shrinkage (truncation) count.
- **Thresholds are exclusive upper bounds**: a value has to be *strictly greater* than the limit to fail (`drop = 5.0%` passes with `max_drop_pct = 5`; `drop = 5.1%` fails).
- **`unique-id`**: duplicates are counted and reported but not failed; an ID column missing from `before` is a usage error (exit 2), missing from `after` fails the check.
- **`schema`**: columns shared by both tables are also compared for order (`order_changed`), reported as a note but not failed by default.
- **`ignore_columns`** / `--ignore-column` removes a column from `null-spike`, `length-jump` and `suspicious-tokens` (e.g. a free-text `updated_at` or `notes` column). `row-count`, `unique-id` and `schema` still see it.
- **`suspicious-tokens` sample**: each flagged pattern reports up to 5 examples with the 1-based data row number, column, matched text and a ≤80-char cell snippet.

## Input formats & behavior

- **CSV** (`,` `;` `\t` `|` auto-sniffed), **TSV**, **JSON** (array of objects, or an object wrapping a list under `results` / `data` / `rows` / `records` / `items`), **JSONL** (`.jsonl` / `.ndjson`).
- Cells are read as text; leading/trailing whitespace and a UTF-8 BOM are stripped. JSON `null` becomes an empty cell; `true/false`, numbers and nested objects/lists are stringified (`["x", "y"]`).
- Blank lines are skipped; extra cells beyond the header are ignored with a warning; duplicate column names are a usage error.
- A completely empty file yields a warning ("file is empty") and 0 rows rather than a crash — `row-count` will then flag the drop.
- Whole files are loaded into memory; the tool is designed for benchmark/export-sized tables (up to hundreds of thousands of rows), not multi-GB warehouses.

## Development

```bash
git clone https://github.com/partrita/csv-diff-guard && cd csv-diff-guard
python -m venv .venv && . .venv/bin/activate
pip install -e ".[dev]"
pytest                 # 44 tests: CSV/TSV/JSON/JSONL, ID diff, length jump, forbid regex, --only-new, config, exit codes
ruff check .
python scripts/make_examples.py   # regenerate examples/before.csv + after.csv
```

GitHub Actions CI is defined in [`ci/ci.yml`](ci/ci.yml) — copy it to `.github/workflows/ci.yml` to enable the workflow (and the CI badge at the top of this README).

Layout:

```text
src/csv_diff_guard/
  cli.py       argparse CLI, flag/config merge, exit codes
  config.py    GuardConfig defaults + guard.toml loading/validation
  loader.py    CSV/TSV/JSON/JSONL loader (delimiter sniffing, JSONL/JSON normalization)
  patterns.py  built-in suspicious-token patterns + user regex compilation
  checks.py    the six checks, report assembly
  render.py    text / Markdown / JSON renderers
examples/      synthetic before.csv & after.csv + guard.toml + committed report.txt/.md/.json
scripts/       make_examples.py (deterministic sample data generator)
tests/         pytest suite (stdlib only)
```

## Roadmap

- [ ] Publish to PyPI (`pip install csv-diff-guard`) and a reusable GitHub Action
- [ ] `--baseline` / `--update-baseline` workflow to snapshot the last good export
- [ ] Optional column-level type inference (numbers/ISO dates) to catch subtle coercion
- [ ] Parquet / SQLite inputs via optional extras
- [ ] `--fail-on-warn` strict mode and a per-row diff CSV export

## License

MIT © 2026 Taeyoon Kim — see [LICENSE](LICENSE).
