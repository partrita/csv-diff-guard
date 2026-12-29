"""The six silent-corruption checks run between a before and an after table."""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import asdict, dataclass, field
from typing import Any

from .config import GuardConfig
from .loader import Dataset, GuardError
from .patterns import PatternSpec, all_patterns

SAMPLE_LIMIT = 5


@dataclass
class CheckOutcome:
    """Result of one check."""

    name: str
    status: str  # "pass" | "fail" | "skip"
    summary: str
    details: dict[str, Any] = field(default_factory=dict)
    notes: list[str] = field(default_factory=list)

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


def _median(values: Sequence[float]) -> float:
    if not values:
        return 0.0
    ordered = sorted(values)
    n = len(ordered)
    mid = n // 2
    if n % 2 == 1:
        return float(ordered[mid])
    return 0.5 * (ordered[mid - 1] + ordered[mid])


def _signed_pct(value: float) -> str:
    return f"{value:+.1f}%"


def _unique_sorted(values: Sequence[str]) -> list[str]:
    return sorted(set(values))


def check_row_count(before: Dataset, after: Dataset, cfg: GuardConfig) -> CheckOutcome:
    b, a = before.n_rows, after.n_rows
    delta = a - b
    pct = (delta / b * 100.0) if b else 0.0
    drop_pct = -pct if delta < 0 else 0.0
    growth_pct = pct if delta > 0 else 0.0
    reasons: list[str] = []
    if b and drop_pct > cfg.max_drop_pct:
        reasons.append(f"row drop {drop_pct:.1f}% exceeds max drop {cfg.max_drop_pct:g}%")
    if b and cfg.max_growth_pct is not None and growth_pct > cfg.max_growth_pct:
        reasons.append(f"row growth {growth_pct:.1f}% exceeds max growth {cfg.max_growth_pct:g}%")
    failed = bool(reasons)
    summary = f"rows {b:,} → {a:,} ({delta:+,}, {_signed_pct(pct)}); limits: max drop {cfg.max_drop_pct:g}%"
    if cfg.max_growth_pct is not None:
        summary += f", max growth {cfg.max_growth_pct:g}%"
    if failed:
        summary = f"{reasons[0]} — rows {b:,} → {a:,} ({delta:+,}, {_signed_pct(pct)})"
    return CheckOutcome(
        name="row-count",
        status="fail" if failed else "pass",
        summary=summary,
        details={
            "before_rows": b,
            "after_rows": a,
            "delta": delta,
            "change_pct": pct,
            "drop_pct": drop_pct,
            "growth_pct": growth_pct,
            "max_drop_pct": cfg.max_drop_pct,
            "max_growth_pct": cfg.max_growth_pct,
            "reasons": reasons,
        },
    )


def check_unique_id(before: Dataset, after: Dataset, cfg: GuardConfig) -> CheckOutcome:
    if not cfg.id_col:
        return CheckOutcome(
            name="unique-id",
            status="skip",
            summary="skipped (no --id-col / id_col configured)",
        )
    id_col = cfg.id_col
    if id_col not in before.columns:
        raise GuardError(
            f"id column '{id_col}' not found in {before.path}. Available columns: {', '.join(before.columns)}"
        )
    if id_col not in after.columns:
        return CheckOutcome(
            name="unique-id",
            status="fail",
            summary=f"ID column '{id_col}' is missing from {after.path}",
            details={"id_col": id_col, "column_missing_in_after": True},
        )

    before_ids = [row.get(id_col, "") for row in before.rows]
    after_ids = [row.get(id_col, "") for row in after.rows]
    before_set = set(before_ids)
    after_set = set(after_ids)
    missing = _unique_sorted([i for i in before_set - after_set if i != ""])
    added = _unique_sorted([i for i in after_set - before_set if i != ""])
    dups_before = len(before_ids) - len(before_set)
    dups_after = len(after_ids) - len(after_set)
    empty_after = sum(1 for i in after_ids if i.strip() == "")
    failed = len(missing) > cfg.max_missing_ids

    summary = (
        f"{len(missing):,} of {len(before_set):,} IDs disappeared (max {cfg.max_missing_ids}), "
        f"{len(added):,} new IDs"
    )
    if failed:
        sample = ", ".join(missing[:3])
        summary = (
            f"{len(missing):,} of {len(before_set):,} IDs disappeared (max {cfg.max_missing_ids}): "
            f"{sample}{' …' if len(missing) > 3 else ''}"
        )
    notes: list[str] = []
    if dups_before or dups_after:
        notes.append(f"duplicate IDs: before {dups_before}, after {dups_after}")
    if empty_after:
        notes.append(f"{empty_after} row(s) have an empty ID after")
    return CheckOutcome(
        name="unique-id",
        status="fail" if failed else "pass",
        summary=summary,
        details={
            "id_col": id_col,
            "before_unique_ids": len(before_set),
            "after_unique_ids": len(after_set),
            "missing_count": len(missing),
            "missing_sample": missing[:10],
            "added_count": len(added),
            "added_sample": added[:10],
            "max_missing_ids": cfg.max_missing_ids,
            "duplicates_before": dups_before,
            "duplicates_after": dups_after,
            "empty_ids_after": empty_after,
        },
        notes=notes,
    )


def check_schema(before: Dataset, after: Dataset, cfg: GuardConfig) -> CheckOutcome:
    removed = [c for c in before.columns if c not in after.columns]
    added = [c for c in after.columns if c not in before.columns]
    shared_before = [c for c in before.columns if c in after.columns]
    shared_after = [c for c in after.columns if c in before.columns]
    order_changed = shared_before != shared_after
    failed = (bool(removed) and cfg.fail_on_removed_columns) or (bool(added) and cfg.fail_on_added_columns)

    parts: list[str] = []
    if removed:
        parts.append(f"removed: {', '.join(removed)}")
    if added:
        parts.append(f"added: {', '.join(added)}")
    if order_changed:
        parts.append("column order changed")
    if parts:
        summary = f"{len(before.columns)} → {len(after.columns)} columns; " + "; ".join(parts)
    else:
        summary = f"{len(after.columns)} columns unchanged"
    notes: list[str] = []
    if added and not cfg.fail_on_added_columns:
        notes.append("added columns are allowed by default (fail_on_added_columns = false)")
    if removed and not cfg.fail_on_removed_columns:
        notes.append("removed columns are allowed by current config")
    return CheckOutcome(
        name="schema",
        status="fail" if failed else "pass",
        summary=summary,
        details={
            "before_columns": list(before.columns),
            "after_columns": list(after.columns),
            "removed_columns": removed,
            "added_columns": added,
            "order_changed": order_changed,
            "fail_on_removed_columns": cfg.fail_on_removed_columns,
            "fail_on_added_columns": cfg.fail_on_added_columns,
        },
        notes=notes,
    )


def _common_columns(before: Dataset, after: Dataset, ignore: Sequence[str]) -> list[str]:
    ignored = set(ignore)
    return [c for c in before.columns if c in after.columns and c not in ignored]


def check_null_spike(before: Dataset, after: Dataset, cfg: GuardConfig) -> CheckOutcome:
    columns = _common_columns(before, after, cfg.ignore_columns)
    flagged: list[dict[str, Any]] = []
    for col in columns:
        b_nulls = sum(1 for row in before.rows if row.get(col, "").strip() == "")
        a_nulls = sum(1 for row in after.rows if row.get(col, "").strip() == "")
        b_rate = (b_nulls / before.n_rows) if before.n_rows else 0.0
        a_rate = (a_nulls / after.n_rows) if after.n_rows else 0.0
        increase_pp = (a_rate - b_rate) * 100.0
        if increase_pp > cfg.null_increase_pp and a_nulls > b_nulls:
            flagged.append(
                {
                    "column": col,
                    "before_nulls": b_nulls,
                    "after_nulls": a_nulls,
                    "before_rate": b_rate,
                    "after_rate": a_rate,
                    "increase_pp": increase_pp,
                }
            )
    flagged.sort(key=lambda item: item["increase_pp"], reverse=True)
    failed = bool(flagged)
    if failed:
        worst = flagged[0]
        summary = (
            f"{len(flagged)} column(s) gained nulls: "
            f"{worst['column']} +{worst['increase_pp']:.1f} pp "
            f"(max {cfg.null_increase_pp:g} pp allowed)"
        )
    else:
        summary = f"no column gained more than {cfg.null_increase_pp:g} pp of nulls"
    return CheckOutcome(
        name="null-spike",
        status="fail" if failed else "pass",
        summary=summary,
        details={
            "threshold_pp": cfg.null_increase_pp,
            "columns_checked": len(columns),
            "flagged_columns": flagged,
        },
    )


def check_length_jump(before: Dataset, after: Dataset, cfg: GuardConfig) -> CheckOutcome:
    columns = _common_columns(before, after, cfg.ignore_columns)
    flagged: list[dict[str, Any]] = []
    skipped_empty = 0
    for col in columns:
        if before.n_rows == 0 or after.n_rows == 0:
            skipped_empty += 1
            continue
        b_lengths = [len(row.get(col, "")) for row in before.rows]
        a_lengths = [len(row.get(col, "")) for row in after.rows]
        b_med, a_med = _median(b_lengths), _median(a_lengths)
        b_max, a_max = float(max(b_lengths)), float(max(a_lengths))
        med_pct = (a_med - b_med) / max(b_med, 1.0) * 100.0
        max_pct = (a_max - b_max) / max(b_max, 1.0) * 100.0
        reasons: list[str] = []
        if abs(med_pct) > cfg.median_len_jump_pct and abs(a_med - b_med) >= cfg.min_median_abs_change:
            reasons.append("median")
        if abs(max_pct) > cfg.max_len_jump_pct and abs(a_max - b_max) >= cfg.min_max_abs_change:
            reasons.append("max")
        if reasons:
            flagged.append(
                {
                    "column": col,
                    "before_median": b_med,
                    "after_median": a_med,
                    "median_change_pct": med_pct,
                    "before_max": int(b_max),
                    "after_max": int(a_max),
                    "max_change_pct": max_pct,
                    "reasons": reasons,
                }
            )
    flagged.sort(
        key=lambda item: max(abs(item["median_change_pct"]), abs(item["max_change_pct"])),
        reverse=True,
    )
    failed = bool(flagged)
    if failed:
        worst = flagged[0]
        summary = (
            f"{len(flagged)} column(s) changed length sharply: "
            f"{worst['column']} median {worst['before_median']:g} → {worst['after_median']:g} chars "
            f"({_signed_pct(worst['median_change_pct'])}), "
            f"max {worst['before_max']} → {worst['after_max']} ({_signed_pct(worst['max_change_pct'])})"
        )
    else:
        summary = (
            f"no column length jump above {cfg.median_len_jump_pct:g}% (median) "
            f"or {cfg.max_len_jump_pct:g}% (max)"
        )
    notes: list[str] = []
    if skipped_empty:
        notes.append(f"{skipped_empty} column(s) skipped because one table has no rows")
    return CheckOutcome(
        name="length-jump",
        status="fail" if failed else "pass",
        summary=summary,
        details={
            "median_len_jump_pct": cfg.median_len_jump_pct,
            "max_len_jump_pct": cfg.max_len_jump_pct,
            "min_median_abs_change": cfg.min_median_abs_change,
            "min_max_abs_change": cfg.min_max_abs_change,
            "columns_checked": len(columns) - skipped_empty,
            "flagged_columns": flagged,
        },
        notes=notes,
    )


def _scan_tokens(
    dataset: Dataset,
    specs: Sequence[PatternSpec],
    ignore_columns: Sequence[str],
    *,
    collect_samples: bool,
    sample_limit: int = SAMPLE_LIMIT,
) -> tuple[dict[tuple[str, str], int], dict[str, list[dict[str, Any]]]]:
    """Count pattern occurrences per (pattern name, column) and collect samples."""
    ignored = set(ignore_columns)
    columns = [c for c in dataset.columns if c not in ignored]
    counts: dict[tuple[str, str], int] = {}
    samples: dict[str, list[dict[str, Any]]] = {}
    for row_idx, row in enumerate(dataset.rows, start=1):
        for col in columns:
            cell = row.get(col, "")
            if cell == "":
                continue
            for spec in specs:
                matches = spec.regex.findall(cell)
                if not matches:
                    continue
                key = (spec.name, col)
                counts[key] = counts.get(key, 0) + len(matches)
                if collect_samples:
                    bucket = samples.setdefault(spec.name, [])
                    if len(bucket) < sample_limit:
                        first = matches[0] if isinstance(matches[0], str) else "".join(matches[0])
                        snippet = cell if len(cell) <= 80 else cell[:77] + "…"
                        bucket.append(
                            {
                                "row": row_idx,
                                "column": col,
                                "match": first[:60],
                                "cell": snippet,
                            }
                        )
    return counts, samples


def check_suspicious_tokens(
    before: Dataset,
    after: Dataset,
    cfg: GuardConfig,
    patterns: Sequence[PatternSpec] | None = None,
) -> CheckOutcome:
    specs = list(patterns) if patterns is not None else all_patterns(cfg.forbid_regex)
    after_counts, samples = _scan_tokens(after, specs, cfg.ignore_columns, collect_samples=True)
    before_counts: dict[tuple[str, str], int] = {}
    if cfg.only_new:
        before_counts, _ = _scan_tokens(before, specs, cfg.ignore_columns, collect_samples=False)

    pattern_rows: list[dict[str, Any]] = []
    total_after = 0
    total_new = 0
    total_carried = 0
    for spec in specs:
        cols: list[dict[str, Any]] = []
        p_after = 0
        p_new = 0
        p_before = 0
        for (name, col), count in sorted(after_counts.items()):
            if name != spec.name:
                continue
            before_count = before_counts.get((spec.name, col), 0)
            new_count = max(0, count - before_count)
            p_after += count
            p_before += before_count
            p_new += new_count
            cols.append(
                {
                    "column": col,
                    "before": before_count,
                    "after": count,
                    "new": new_count,
                }
            )
        if p_after == 0:
            continue
        total_after += p_after
        total_new += p_new
        total_carried += p_after - p_new
        pattern_rows.append(
            {
                "name": spec.name,
                "pattern": spec.pattern,
                "builtin": spec.builtin,
                "occurrences_before": p_before,
                "occurrences_after": p_after,
                "new_occurrences": p_new,
                "columns": cols,
                "samples": samples.get(spec.name, []),
            }
        )

    pattern_rows.sort(key=lambda item: (item["new_occurrences"], item["occurrences_after"]), reverse=True)
    effective_count = total_new if cfg.only_new else total_after
    failed = effective_count > 0
    if failed:
        top = pattern_rows[0] if pattern_rows else None
        top_text = ""
        if top is not None and cfg.only_new:
            top_text = f"; top: {top['pattern']} ({top['new_occurrences']:,} new)"
        elif top is not None:
            top_text = f"; top: {top['pattern']} ({top['occurrences_after']:,})"
        if cfg.only_new:
            summary = (
                f"{total_new:,} new suspicious token occurrence(s) "
                f"({total_carried:,} pre-existing carried over, ignored){top_text}"
            )
        else:
            summary = f"{total_after:,} suspicious token occurrence(s) found{top_text}"
    else:
        if cfg.only_new and total_after:
            summary = (
                f"no new suspicious tokens ({total_after:,} pre-existing occurrence(s) carried over, "
                f"ignored by --only-new); {len(specs)} patterns scanned"
            )
        else:
            summary = f"no suspicious tokens found ({len(specs)} patterns scanned)"

    return CheckOutcome(
        name="suspicious-tokens",
        status="fail" if failed else "pass",
        summary=summary,
        details={
            "only_new": cfg.only_new,
            "patterns_scanned": len(specs),
            "total_occurrences_after": total_after,
            "total_new": total_new,
            "total_carried_over": total_carried,
            "effective_count": effective_count,
            "patterns": pattern_rows,
        },
    )


def run_checks(
    before: Dataset,
    after: Dataset,
    cfg: GuardConfig,
    patterns: Sequence[PatternSpec] | None = None,
) -> list[CheckOutcome]:
    """Run all checks in report order."""
    return [
        check_row_count(before, after, cfg),
        check_unique_id(before, after, cfg),
        check_schema(before, after, cfg),
        check_null_spike(before, after, cfg),
        check_length_jump(before, after, cfg),
        check_suspicious_tokens(before, after, cfg, patterns=patterns),
    ]


def build_report(
    before: Dataset,
    after: Dataset,
    cfg: GuardConfig,
    version: str,
    patterns: Sequence[PatternSpec] | None = None,
) -> dict[str, Any]:
    """Run checks and assemble the JSON-serializable report dict."""
    outcomes = run_checks(before, after, cfg, patterns=patterns)
    violations = sum(1 for outcome in outcomes if outcome.status == "fail")
    return {
        "tool": "csv-diff-guard",
        "version": version,
        "before": str(before.path),
        "after": str(after.path),
        "formats": {"before": before.fmt, "after": after.fmt},
        "rows": {"before": before.n_rows, "after": after.n_rows},
        "columns": {"before": len(before.columns), "after": len(after.columns)},
        "status": "fail" if violations else "pass",
        "exit_code": 1 if violations else 0,
        "violations": violations,
        "checks": [outcome.to_dict() for outcome in outcomes],
        "config": cfg.to_dict(),
        "warnings": [f"before: {w}" for w in before.warnings] + [f"after: {w}" for w in after.warnings],
    }
