# Changelog

All notable changes to this project are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this project adheres to [Semantic Versioning](https://semver.org/).

## [0.2.0] - 2026-12-30

### Changed

- **Rewritten in pure Rust** — the CLI is now a single statically linked binary (x86_64 Linux musl,
  2,092,600 B / 2.1 MB, stripped) with no Python runtime, no libc and no C compiler needed. The v0.1.0
  Python implementation remains in git history at tag `v0.1.0`.
- CLI parity preserved 1:1: all six checks (`row-count`, `unique-id`, `schema`, `null-spike`,
  `length-jump`, `suspicious-tokens`), every flag (`--config`, `--id-col`, thresholds, `--only-new`,
  `--forbid-regex`, `--ignore-column`, `--format`, `--output`, `--quiet`, `--no-color`, `--version`,
  `--help`), the text/Markdown/JSON reports, ANSI colouring rules and exit codes (`0`/`1`/`2`) are
  byte-identical to v0.1.0 output (only the embedded version string changed to `0.2.0`) — verified by an
  80-case Python-vs-Rust parity harness: 79/80 byte-identical stdout, stderr, exit codes and output
  files; the single remaining difference is the wording of the `invalid forbid_regex` error message
  (Rust `regex` parse error vs Python `re.error`; same exit code 2).
- Internals written in-crate (no serde, no C build scripts): Python-compatible JSON parser/serializer
  (insertion order, float `repr`, `NaN`/`Infinity` acceptance, arbitrary-size integers, `indent=2`),
  a TOML subset parser for `guard.toml` (top-level keys and `[guard]` tables, arrays, strings, numbers,
  booleans, comments), CSV delimiter sniffing over `, ; \t |` modelled on `csv.Sniffer`, and Python-style
  `splitlines`/reader semantics for quoted multiline fields. Regexes use the pure-Rust `regex` crate
  (built-in patterns unchanged; user `--forbid-regex` patterns use Rust regex syntax).
- Report number formatting reproduces Python's `:g`, `:+.1f%`, `:,` and float `json.dumps` output.
- Crate layout: `Cargo.toml`, `src/lib.rs` + `lib`/`main`, `tests/` (Rust integration tests replace the
  pytest suite), obsolete Python packaging (`pyproject.toml`, `src/csv_diff_guard/`, pytest tests) removed.
- `examples/run_demo.sh` (new) regenerates the committed `examples/report.{txt,md,json}` with the Rust
  binary; the committed reports were regenerated for `0.2.0` (content otherwise unchanged).
  `scripts/make_examples.py` stays as the deterministic fixture generator for `before.csv`/`after.csv`.
- `ci/ci.yml` rewritten for Rust CI: `cargo fmt --check`, `cargo clippy --all-targets -D warnings`,
  `cargo test --locked`, release build, fixture-reproducibility diff, demo-reproducibility diff, CLI
  exit-code smoke tests, and a static `x86_64-unknown-linux-musl` build job that uploads the binary.

### Added

- **Benchmarks (Python v0.1.0 → Rust v0.2.0, warm median of 3 runs, byte-identical output):**
  - CSV pair (150,000 before / 145,500 after rows, 10.6 → 12.5 MB), config, text: **2.649 s → 0.806 s (3.3×)**
  - same pair, JSON: **2.629 s → 0.823 s (3.2×)**
  - same pair, Markdown: **2.630 s → 0.817 s (3.2×)**
  - same pair + extra `--forbid-regex TODO`, JSON: **2.780 s → 0.852 s (3.3×)**
  - JSONL pair (60,000 rows), config, JSON: **1.307 s → 0.395 s (3.3×)**
  - JSONL pair with `--output` JSON report and `--quiet`: **1.327 s → 0.417 s (3.2×)**
- 68 Rust tests (54 unit: JSON, Python number formatting, CSV/sniffer, loader, TOML config, patterns,
  the six checks, renderers; 12 CLI; 2 bundled demo/examples) covering every check, threshold boundary,
  config validation, delimiter sniffing, JSON/JSONL/TSV loading, report rendering and CLI exit codes.
- Prebuilt static binary asset attached to the GitHub Release: `csv-diff-guard-x86_64-unknown-linux-musl`.

### Removed

- `pyproject.toml`, `src/csv_diff_guard/` (Python package), `tests/*.py` (pytest suite) and the Python
  wheel/sdist build artifacts — the Python v0.1.0 baseline lives at tag `v0.1.0`.

## [0.1.0] - 2026-12-29

### Added

- `csv-diff-guard BEFORE AFTER` command comparing CSV, TSV, JSON arrays and JSONL with exit codes `0` (pass), `1` (violations) and `2` (usage/input error).
- Six checks: `row-count`, `unique-id`, `schema`, `null-spike`, `length-jump`, `suspicious-tokens`.
- Built-in suspicious token patterns (`StringElement(`, `<html`, `<script>`, `None`, `nan`, `undefined`, `\ufffd`, Python object reprs, spreadsheet errors, tracebacks) plus user `--forbid-regex` patterns.
- `--only-new` mode counting only newly introduced tokens per (pattern, column), with pre-existing occurrences reported as carried over.
- Report formats: terminal text, GitHub Step Summary-ready Markdown and JSON; `--output FILE`, `--quiet`, `--no-color`.
- `--config guard.toml` configuration file with CLI override precedence and list extension for `forbid_regex` / `ignore_columns`.
- Example pair `examples/before.csv` → `examples/after.csv` with `examples/guard.toml` and generated `report.txt`, `report.md`, `report.json`.
- 44 pytest tests covering loaders, all checks, config validation, renderers and CLI exit codes.

[0.2.0]: https://github.com/partrita/csv-diff-guard/releases/tag/v0.2.0
[0.1.0]: https://github.com/partrita/csv-diff-guard/releases/tag/v0.1.0
