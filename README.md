# csv-diff-guard

[![CI](https://github.com/partrita/csv-diff-guard/actions/workflows/ci.yml/badge.svg)](https://github.com/partrita/csv-diff-guard/actions/workflows/ci.yml)
[![GitHub release](https://img.shields.io/github/v/release/partrita/csv-diff-guard?color=blue)](https://github.com/partrita/csv-diff-guard/releases)
[![Rust 1.80+](https://img.shields.io/badge/rust-1.80%2B-orange.svg?logo=rust&logoColor=white)](Cargo.toml)
[![pure Rust](https://img.shields.io/badge/pure%20Rust-single%20binary-brightgreen.svg)](Cargo.toml)
[![License: MIT](https://img.shields.io/badge/license-MIT-yellow.svg)](LICENSE)

**Your pipeline exited 0. Did it silently corrupt the data?**

LLM enrichment steps, re-exports and "small refactors" tend to fail *quietly*: no exception, exit code 0, but rows vanished, IDs were re-keyed, a column filled with blanks, strings got wrapped in Python reprs like `StringElement('GLY', 135) | …`, or `None` / `nan` / `undefined` leaked into cells. `csv-diff-guard` **v0.2.0 — a pure Rust rewrite (single static binary)** — compares a `before` and an `after` table (CSV, TSV, JSON or JSONL) and **exits 1 the moment one of six guards trips** — with a terminal report, a GitHub Step Summary-ready Markdown report, or JSON.

- **Pure Rust, single static binary** — no Python runtime, no libc, no C compiler; the only dependency is the pure-Rust `regex` crate
- **One command, one exit code** — drop it into CI, a Makefile or a cron job
- **Fast** — 3–6× faster than the v0.1.0 Python CLI; the 400-row example pair runs in a few milliseconds

<sub>v0.2.0 is a pure Rust rewrite of the v0.1.0 Python CLI (the Python baseline is preserved at git tag `v0.1.0`).
The release asset is a ~2.1 MB statically linked x86_64 Linux musl binary; nothing is uploaded anywhere.</sub>

## What it catches

| Check | What it catches | Default trigger |
|---|---|---|
| `row-count` | Silent row deletion (or runaway growth) | row drop > `max_drop_pct` (5%) |
| `unique-id` | IDs that disappeared / were replaced by new IDs | any missing ID (`max_missing_ids = 0`) |
| `schema` | Dropped columns, added columns, column reordering | removed column fails; added column reported (fails with `--fail-on-added-columns`) |
| `null-spike` | A column suddenly filling with empty values | null-rate increase > `null_increase_pp` (10 pp) |
| `length-jump` | Truncated or bloated strings (repr leaks, concatenation bugs) | median or max string length change > 50% / 100% |
| `suspicious-tokens` | `StringElement(`, `<html`, `<script`, Python `None`, `nan`, `undefined`, `\ufffd`, `<Foo object at 0x…>`, `#REF!`, tracebacks + your own `--forbid-regex` | any occurrence (`--only-new` counts only newly introduced ones) |

## Install

**Prebuilt static binary (Linux x86_64, musl — no libc, no Python):** download the
`csv-diff-guard-x86_64-unknown-linux-musl` asset from the
[v0.2.0 release](https://github.com/partrita/csv-diff-guard/releases/tag/v0.2.0), `chmod +x` it and run it:

```bash
curl -LO https://github.com/partrita/csv-diff-guard/releases/download/v0.2.0/csv-diff-guard-x86_64-unknown-linux-musl
chmod +x csv-diff-guard-x86_64-unknown-linux-musl
mv csv-diff-guard-x86_64-unknown-linux-musl ~/.local/bin/csv-diff-guard
csv-diff-guard examples/before.csv examples/after.csv --config examples/guard.toml
```

**From source** (Rust 1.80+):

```bash
git clone https://github.com/partrita/csv-diff-guard && cd csv-diff-guard
cargo build --release            # target/release/csv-diff-guard
# or a fully static musl build:
rustup target add x86_64-unknown-linux-musl
cargo build --release --target x86_64-unknown-linux-musl
```

## Quick start

Try it on the bundled example pair, which simulates a plausible "exit 0 but broken" re-export:

```bash
csv-diff-guard examples/before.csv examples/after.csv --config examples/guard.toml
# exit code 1 — 5 violations
```

### In CI (GitHub Actions)

```yaml
- name: Install csv-diff-guard (static musl binary)
  run: |
    curl -LO https://github.com/partrita/csv-diff-guard/releases/download/v0.2.0/csv-diff-guard-x86_64-unknown-linux-musl
    chmod +x csv-diff-guard-x86_64-unknown-linux-musl
    mkdir -p ~/.local/bin && mv csv-diff-guard-x86_64-unknown-linux-musl ~/.local/bin/csv-diff-guard

- name: Guard the data export
  run: |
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
  "version": "0.2.0",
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

## Benchmarks — Python v0.1.0 vs Rust v0.2.0

Warm median of 3 runs, byte-identical reports verified on every run (stdout, `--output` files and exit
codes; only the embedded version string is normalised). Synthetic deterministic datasets (seed 20261230):
a 150,000-row × 6-column assay CSV pair (10.6 MB → 12.5 MB after 5,000 dropped / 500 added rows, an added
`llm_summary` column, 8 % repr-wrapped `result_text`, blanked `notes` and leaked `SECRET_TOKEN_…` cells)
and a 60,000-record JSON/JSONL pair (8.9 → 10.3 MB). Scripts and raw results live in
`work/rust-migration/benchmarks/` of the workspace that built this release.

| Workload | Python v0.1.0 | Rust v0.2.0 | Speed-up |
|---|---:|---:|---:|
| CSV pair, `guard.toml`, text | 2.649 s | 0.806 s | **3.3×** |
| CSV pair, `guard.toml`, JSON | 2.629 s | 0.823 s | **3.2×** |
| CSV pair, `guard.toml`, Markdown | 2.630 s | 0.817 s | **3.2×** |
| CSV pair + extra `--forbid-regex TODO`, JSON | 2.780 s | 0.852 s | **3.3×** |
| JSONL pair (60k rows), `guard.toml`, JSON | 1.307 s | 0.395 s | **3.3×** |
| JSONL pair with `--output` JSON report and `--quiet` | 1.327 s | 0.417 s | **3.2×** |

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
- User `--forbid-regex` patterns are compiled with the pure-Rust `regex` crate (Perl-style leftmost-first matching; lookaround and backreferences are not supported — use explicit character classes instead). Built-in patterns are unchanged from v0.1.0.
- Whole files are loaded into memory; the tool is designed for benchmark/export-sized tables (up to hundreds of thousands of rows), not multi-GB warehouses.

## Development

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                       # 68 tests
cargo build --release            # target/release/csv-diff-guard
python3 scripts/make_examples.py # regenerate examples/before.csv + after.csv (deterministic)
bash examples/run_demo.sh        # regenerate examples/report.{txt,md,json} (then `git diff --exit-code -- examples/`)
```

Layout:

```text
src/
  main.rs       binary entry point (exit code from cli::run)
  cli.rs        argparse-compatible CLI, flag/config merge, exit codes 0/1/2
  config.rs     GuardConfig defaults, `guard.toml` TOML subset parser + validation, overrides
  loader.rs     CSV/TSV/JSON/JSONL loader (delimiter sniffing, JSON/JSONL normalization)
  csv.rs        Python-compatible splitlines/CSV reader + delimiter sniffer
  patterns.rs   built-in suspicious-token patterns + user regex compilation
  checks.rs     the six checks, report assembly
  render.rs     text / Markdown / JSON renderers
  json.rs       Python-compatible JSON parser/serializer (no serde)
  pyfmt.rs      Python `:g`, `:,`, `:+.1f%` number formatting
examples/       synthetic before.csv & after.csv + guard.toml + run_demo.sh + committed report.txt/.md/.json
scripts/        make_examples.py (deterministic sample data generator)
tests/          Rust integration tests: cli.rs, examples.rs
```

## Roadmap

- [ ] Publish a reusable GitHub Action wrapping the release binary
- [ ] `--baseline` / `--update-baseline` workflow to snapshot the last good export
- [ ] Optional column-level type inference (numbers/ISO dates) to catch subtle coercion
- [ ] Parquet / SQLite inputs via optional extras
- [ ] `--fail-on-warn` strict mode and a per-row diff CSV export

## License

MIT © 2026 Taeyoon Kim — see [LICENSE](LICENSE).
