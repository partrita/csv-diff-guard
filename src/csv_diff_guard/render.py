"""Render a csv-diff-guard report as terminal text, Markdown (PR/Step Summary) or JSON."""

from __future__ import annotations

import json
from typing import Any

ANSI = {
    "reset": "\x1b[0m",
    "bold": "\x1b[1m",
    "dim": "\x1b[2m",
    "red": "\x1b[31m",
    "green": "\x1b[32m",
    "yellow": "\x1b[33m",
}

STATUS_TEXT = {"pass": "PASS", "fail": "FAIL", "skip": "SKIP"}
STATUS_TAG = {"pass": "[PASS]", "fail": "[FAIL]", "skip": "[SKIP]"}
STATUS_EMOJI = {"pass": "✅ PASS", "fail": "❌ FAIL", "skip": "⏭️ SKIP"}
STATUS_COLOR = {"pass": "green", "fail": "red", "skip": "yellow"}


def _paint(text: str, key: str, color: bool) -> str:
    if not color:
        return text
    return f"{ANSI[key]}{text}{ANSI['reset']}"


def _short_list(items: list[str], limit: int = 5) -> str:
    shown = ", ".join(items[:limit])
    if len(items) > limit:
        shown += f", … (+{len(items) - limit} more)"
    return shown


def _pattern_label(row: dict[str, Any]) -> str:
    if row.get("builtin"):
        return f"{row['name']} ({row['pattern']})"
    return f"custom /{row['pattern']}/"


def _detail_lines(check: dict[str, Any], nested: bool = False) -> list[str]:
    """Detail bullets (without indentation) for one check."""
    name = check["name"]
    d = check["details"]
    lines: list[str] = []
    if name == "unique-id" and d.get("id_col"):
        missing = d.get("missing_sample", [])
        if d.get("missing_count"):
            more = d["missing_count"] - len(missing)
            sample = ", ".join(missing) + (f", … (+{more} more)" if more > 0 else "")
            lines.append(f"missing IDs ({d['missing_count']}): {sample}")
        added = d.get("added_sample", [])
        if d.get("added_count"):
            more = d["added_count"] - len(added)
            sample = ", ".join(added) + (f", … (+{more} more)" if more > 0 else "")
            lines.append(f"new IDs ({d['added_count']}): {sample}")
    elif name == "schema":
        if d.get("removed_columns"):
            lines.append("removed columns: " + ", ".join(d["removed_columns"]))
        if d.get("added_columns"):
            lines.append("added columns: " + ", ".join(d["added_columns"]))
        if d.get("order_changed"):
            lines.append("column order changed")
    elif name == "null-spike":
        for item in d.get("flagged_columns", [])[:5]:
            lines.append(
                f"{item['column']}: nulls {item['before_nulls']:,} → {item['after_nulls']:,} "
                f"({item['before_rate'] * 100:.1f}% → {item['after_rate'] * 100:.1f}%, "
                f"+{item['increase_pp']:.1f} pp)"
            )
    elif name == "length-jump":
        for item in d.get("flagged_columns", [])[:5]:
            reasons = "+".join(item["reasons"])
            lines.append(
                f"{item['column']} [{reasons}]: median {item['before_median']:g} → {item['after_median']:g} chars "
                f"({item['median_change_pct']:+.1f}%), max {item['before_max']} → {item['after_max']} "
                f"({item['max_change_pct']:+.1f}%)"
            )
    elif name == "suspicious-tokens":
        for row in d.get("patterns", [])[:8]:
            label = _pattern_label(row)
            if d.get("only_new"):
                count_text = f"×{row['occurrences_after']:,} ({row['new_occurrences']:,} new)"
            else:
                count_text = f"×{row['occurrences_after']:,}"
            cols = ", ".join(f"{c['column']}: {c['after']:,}" for c in row.get("columns", [])[:4])
            line = f"{label} {count_text}"
            if cols:
                line += f" — {cols}"
            if row.get("samples"):
                s = row["samples"][0]
                snippet = s["cell"] if len(s["cell"]) <= 50 else s["cell"][:49] + "…"
                line += f'; e.g. row {s["row"]} [{s["column"]}]: "{snippet}"'
            lines.append(line)
    for note in check.get("notes", []):
        lines.append(f"note: {note}")
    return lines


def render_text(report: dict[str, Any], color: bool = False) -> str:
    """Terminal-friendly report with aligned [PASS]/[FAIL]/[SKIP] tags."""
    lines: list[str] = []
    title = _paint("csv-diff-guard", "bold", color)
    lines.append(f"{title} · {report['before']} → {report['after']}")
    lines.append(
        f"format: {report['formats']['before']}  ·  "
        f"{report['rows']['before']:,} rows × {report['columns']['before']} columns → "
        f"{report['rows']['after']:,} rows × {report['columns']['after']} columns"
    )
    lines.append("")
    name_width = max(len(check["name"]) for check in report["checks"])
    for check in report["checks"]:
        status = check["status"]
        tag = _paint(STATUS_TAG[status], STATUS_COLOR[status], color)
        lines.append(f"  {tag} {check['name']:<{name_width}}  {check['summary']}")
        if status == "fail" or check.get("notes"):
            for bullet in _detail_lines(check):
                lines.append(f"         · {bullet}")
    lines.append("")
    if report["status"] == "fail":
        result = _paint(f"FAIL — {report['violations']} violation(s)", "red", color)
    else:
        skipped = sum(1 for c in report["checks"] if c["status"] == "skip")
        suffix = f" ({skipped} skipped)" if skipped else ""
        result = _paint(f"PASS — all checks passed{suffix}", "green", color)
    lines.append(f"Result: {result}")
    for warning in report.get("warnings", []):
        lines.append(f"warning: {warning}")
    return "\n".join(lines) + "\n"


def _md_escape(text: str) -> str:
    return str(text).replace("|", "\\|").replace("\n", " ")


def render_markdown(report: dict[str, Any]) -> str:
    """GitHub Step Summary / PR comment friendly Markdown report."""
    lines: list[str] = []
    status = report["status"]
    if status == "fail":
        lines.append(f"## csv-diff-guard: ❌ FAIL ({report['violations']} violation(s))")
    else:
        lines.append("## csv-diff-guard: ✅ PASS")
    lines.append("")
    lines.append(
        f"`{report['before']}` → `{report['after']}` · "
        f"{report['rows']['before']:,} → {report['rows']['after']:,} rows · "
        f"{report['columns']['before']} → {report['columns']['after']} columns"
    )
    lines.append("")
    lines.append("| Check | Status | Summary |")
    lines.append("|---|---|---|")
    for check in report["checks"]:
        lines.append(
            f"| `{check['name']}` | {STATUS_EMOJI[check['status']]} | {_md_escape(check['summary'])} |"
        )
    lines.append("")
    lines.append("### Details")
    lines.append("")
    for check in report["checks"]:
        bullets = _detail_lines(check)
        if not bullets:
            continue
        headline = f"#### `{check['name']}` — {STATUS_EMOJI[check['status']]}"
        lines.append(headline)
        lines.append("")
        for bullet in bullets:
            lines.append(f"- {_md_escape(bullet)}")
        lines.append("")
    if report.get("warnings"):
        lines.append("### Warnings")
        lines.append("")
        for warning in report["warnings"]:
            lines.append(f"- {_md_escape(warning)}")
        lines.append("")
    lines.append(f"<sub>csv-diff-guard v{report.get('version', '')}</sub>")
    return "\n".join(lines).rstrip() + "\n"


def render_json(report: dict[str, Any]) -> str:
    return json.dumps(report, indent=2, ensure_ascii=False) + "\n"


def render_report(report: dict[str, Any], fmt: str, *, color: bool = False) -> str:
    if fmt == "json":
        return render_json(report)
    if fmt == "markdown":
        return render_markdown(report)
    return render_text(report, color=color)
