# Changelog

All notable changes to this project are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this project adheres to [Semantic Versioning](https://semver.org/).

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

[0.1.0]: https://github.com/partrita/csv-diff-guard/releases/tag/v0.1.0
