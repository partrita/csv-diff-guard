"""Command line interface for csv-diff-guard."""

from __future__ import annotations

import argparse
import os
import sys
from collections.abc import Sequence
from pathlib import Path

from . import __version__
from .checks import build_report
from .config import load_config_file, resolve_config
from .loader import GuardError, load_dataset
from .patterns import all_patterns
from .render import render_report


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="csv-diff-guard",
        description=(
            "Catch silent data corruption between two pipeline outputs: dropped rows, missing IDs, "
            "schema drift, null spikes, string-length jumps and leaked tokens such as "
            "'StringElement(' or 'None'. Exits 1 when a guard trips, 0 otherwise, 2 on usage errors."
        ),
    )
    parser.add_argument("--version", action="version", version=f"%(prog)s {__version__}")
    parser.add_argument("before", help="baseline table (CSV/TSV/JSON/JSONL)")
    parser.add_argument("after", help="new table to validate against the baseline")

    parser.add_argument("--config", metavar="FILE", help="TOML config file (e.g. guard.toml)")
    parser.add_argument("--id-col", default=None, metavar="COLUMN", help="unique ID column for the ID diff")
    parser.add_argument(
        "--max-drop-pct", type=float, default=None, metavar="PCT", help="max allowed row drop %% (default 5)"
    )
    parser.add_argument(
        "--max-growth-pct",
        type=float,
        default=None,
        metavar="PCT",
        help="max allowed row growth %% (default: no limit)",
    )
    parser.add_argument(
        "--max-missing-ids",
        type=int,
        default=None,
        metavar="N",
        help="max allowed disappeared IDs (default 0)",
    )
    parser.add_argument(
        "--fail-on-removed-columns",
        action=argparse.BooleanOptionalAction,
        default=None,
        help="fail when a column disappears (default: on)",
    )
    parser.add_argument(
        "--fail-on-added-columns",
        action=argparse.BooleanOptionalAction,
        default=None,
        help="fail when a new column appears (default: off)",
    )
    parser.add_argument(
        "--null-increase-pp",
        type=float,
        default=None,
        metavar="PP",
        help="max allowed null-rate increase in percentage points (default 10)",
    )
    parser.add_argument(
        "--median-len-jump-pct",
        type=float,
        default=None,
        metavar="PCT",
        help="max relative change of a column's median string length (default 50)",
    )
    parser.add_argument(
        "--max-len-jump-pct",
        type=float,
        default=None,
        metavar="PCT",
        help="max relative change of a column's max string length (default 100)",
    )
    parser.add_argument(
        "--min-median-abs-change",
        type=float,
        default=None,
        metavar="CHARS",
        help="minimum absolute median-length change before the median rule can fail (default 2)",
    )
    parser.add_argument(
        "--min-max-abs-change",
        type=float,
        default=None,
        metavar="CHARS",
        help="minimum absolute max-length change before the max rule can fail (default 10)",
    )
    parser.add_argument(
        "--only-new",
        action=argparse.BooleanOptionalAction,
        default=None,
        help="only fail on suspicious tokens newly introduced in after (default: off)",
    )
    parser.add_argument(
        "--forbid-regex",
        action="append",
        default=None,
        metavar="REGEX",
        help="extra regex to forbid (repeatable; added to patterns from --config)",
    )
    parser.add_argument(
        "--ignore-column",
        action="append",
        default=None,
        metavar="COLUMN",
        help="skip a column in null, length and token checks (repeatable)",
    )
    parser.add_argument(
        "--format",
        choices=["text", "json", "markdown"],
        default="text",
        help="report format: text (default), json, markdown",
    )
    parser.add_argument("--output", metavar="FILE", help="also write the report to FILE")
    parser.add_argument("--quiet", action="store_true", help="do not print the report to stdout")
    parser.add_argument("--no-color", action="store_true", help="disable ANSI colors in text output")
    return parser


def _color_enabled(args: argparse.Namespace) -> bool:
    if args.no_color or args.format != "text":
        return False
    if os.environ.get("NO_COLOR") is not None:
        return False
    return bool(getattr(sys.stdout, "isatty", lambda: False)())


def main(argv: Sequence[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)

    try:
        file_values = load_config_file(args.config) if args.config else {}
        overrides = {
            "id_col": args.id_col,
            "max_drop_pct": args.max_drop_pct,
            "max_growth_pct": args.max_growth_pct,
            "max_missing_ids": args.max_missing_ids,
            "fail_on_removed_columns": args.fail_on_removed_columns,
            "fail_on_added_columns": args.fail_on_added_columns,
            "null_increase_pp": args.null_increase_pp,
            "median_len_jump_pct": args.median_len_jump_pct,
            "max_len_jump_pct": args.max_len_jump_pct,
            "min_median_abs_change": args.min_median_abs_change,
            "min_max_abs_change": args.min_max_abs_change,
            "only_new": args.only_new,
            "forbid_regex": args.forbid_regex,
            "ignore_columns": args.ignore_column,
        }
        cfg = resolve_config(file_values, overrides)
        patterns = all_patterns(cfg.forbid_regex)
        before = load_dataset(args.before)
        after = load_dataset(args.after)
        report = build_report(before, after, cfg, __version__, patterns=patterns)
    except GuardError as exc:
        print(f"csv-diff-guard: error: {exc}", file=sys.stderr)
        return 2

    try:
        if args.output:
            target = Path(args.output)
            if str(target.parent) not in {"", "."}:
                target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(render_report(report, args.format, color=False), encoding="utf-8")
        if not args.quiet:
            sys.stdout.write(render_report(report, args.format, color=_color_enabled(args)))
    except OSError as exc:
        print(f"csv-diff-guard: error: cannot write output: {exc}", file=sys.stderr)
        return 2

    return int(report["exit_code"])
