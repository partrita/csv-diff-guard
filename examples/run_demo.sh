#!/usr/bin/env bash
# Regenerate the committed examples/ reports (report.txt, report.md, report.json)
# from the bundled before/after sample pair and guard.toml. Inputs, thresholds and
# paths are fixed, so every output is byte-for-byte reproducible. Used by CI:
# after running, `git diff --exit-code -- examples/` must be clean.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT_DIR="${CSV_DIFF_GUARD_DEMO_OUT:-$ROOT/examples}"
mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"

if [ -n "${CSV_DIFF_GUARD_BIN:-}" ]; then
  BIN="$CSV_DIFF_GUARD_BIN"
elif [ -x "$ROOT/target/release/csv-diff-guard" ]; then
  BIN="$ROOT/target/release/csv-diff-guard"
elif [ -x "$ROOT/target/x86_64-unknown-linux-musl/release/csv-diff-guard" ]; then
  BIN="$ROOT/target/x86_64-unknown-linux-musl/release/csv-diff-guard"
elif command -v cargo >/dev/null 2>&1; then
  cargo build --release --quiet --manifest-path "$ROOT/Cargo.toml"
  BIN="$ROOT/target/release/csv-diff-guard"
else
  echo "::error::no csv-diff-guard binary found — set CSV_DIFF_GUARD_BIN or run 'cargo build --release'" >&2
  exit 1
fi

run() { $BIN "$@"; }

expect_exit() {
  local expected="$1"
  shift
  local status=0
  run "$@" >/dev/null 2>&1 || status=$?
  if [ "$status" -ne "$expected" ]; then
    echo "::error::expected exit $expected from '$*' but got $status" >&2
    exit 1
  fi
}

# Work inside a scratch directory whose relative layout is exactly "examples/<sample>",
# so reports always show the same relative paths no matter where the repo is checked out.
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/examples"
cp "$ROOT/examples/before.csv" "$ROOT/examples/after.csv" "$ROOT/examples/guard.toml" "$WORK/examples/"
cd "$WORK"

# 1) the three committed reports for the example pair (exit 1 — 5 violations)
expect_exit 1 examples/before.csv examples/after.csv --config examples/guard.toml --no-color --format text --output examples/report.txt
expect_exit 1 examples/before.csv examples/after.csv --config examples/guard.toml --no-color --format markdown --output examples/report.md
expect_exit 1 examples/before.csv examples/after.csv --config examples/guard.toml --no-color --format json --output examples/report.json

# 2) exit codes: clean pair passes, --id-col flag, errors
expect_exit 0 examples/before.csv examples/before.csv --config examples/guard.toml --no-color
status=0; run examples/before.csv examples/after.csv --no-color > no_id.txt 2>/dev/null || status=$?
[ "$status" -eq 1 ] || { echo "::error::expected exit 1 without --id-col, got $status" >&2; exit 1; }
grep -q '\[SKIP\] unique-id' no_id.txt
expect_exit 1 examples/before.csv examples/after.csv --config examples/guard.toml --max-drop-pct 20 --no-color
expect_exit 2 examples/missing.csv examples/after.csv --no-color
printf 'unknown_key = 1\n' > bad.toml
expect_exit 2 examples/before.csv examples/after.csv --config bad.toml --no-color
expect_exit 2 examples/before.csv examples/after.csv --forbid-regex '(unclosed' --no-color
expect_exit 2 examples/before.csv examples/after.csv --format yaml --no-color
expect_exit 0 --version

# 3) sanity checks on the generated reports
grep -q 'Result: FAIL — 5 violation(s)' examples/report.txt
grep -q '## csv-diff-guard: ❌ FAIL (5 violation(s))' examples/report.md
grep -q '"violations": 5,' examples/report.json

# 4) no ANSI escape codes in any committed report
for name in report.txt report.md report.json; do
  if grep -q $'\x1b\[' "examples/$name"; then
    echo "::error::ANSI escape found in examples/$name" >&2
    exit 1
  fi
done

for name in report.txt report.md report.json; do
  cp "examples/$name" "$OUT_DIR/$name"
done

echo "examples regenerated: report.txt report.md report.json"
