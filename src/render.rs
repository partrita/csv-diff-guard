//! Render a csv-diff-guard report as terminal text, Markdown (PR/Step Summary) or JSON.

use crate::checks::get_array;
use crate::checks::get_str;
use crate::json::{char_len, dump_pretty, JsonValue};
use crate::pyfmt::{fmt_g, signed_pct, thousands};

const ANSI_BOLD: &str = "\x1b[1m";
const ANSI_RESET: &str = "\x1b[0m";
const ANSI_RED: &str = "\x1b[31m";
const ANSI_GREEN: &str = "\x1b[32m";
const ANSI_YELLOW: &str = "\x1b[33m";

fn status_tag(status: &str) -> &'static str {
    match status {
        "pass" => "[PASS]",
        "fail" => "[FAIL]",
        "skip" => "[SKIP]",
        _ => "[?]",
    }
}

fn status_emoji(status: &str) -> &'static str {
    match status {
        "pass" => "✅ PASS",
        "fail" => "❌ FAIL",
        "skip" => "⏭️ SKIP",
        _ => "?",
    }
}

fn status_color(status: &str) -> &'static str {
    match status {
        "pass" => ANSI_GREEN,
        "fail" => ANSI_RED,
        "skip" => ANSI_YELLOW,
        _ => ANSI_RESET,
    }
}

fn paint(text: &str, color: &str, enabled: bool) -> String {
    if !enabled {
        return text.to_string();
    }
    format!("{}{}{}", color, text, ANSI_RESET)
}

fn get_int(value: &JsonValue, key: &str) -> i64 {
    match value.get(key) {
        Some(JsonValue::Int(v)) => *v,
        Some(JsonValue::BigInt(s)) => s.parse().unwrap_or(0),
        _ => 0,
    }
}

fn get_float(value: &JsonValue, key: &str) -> f64 {
    match value.get(key) {
        Some(JsonValue::Float(v)) => *v,
        Some(JsonValue::Int(v)) => *v as f64,
        _ => 0.0,
    }
}

fn get_bool(value: &JsonValue, key: &str) -> bool {
    matches!(value.get(key), Some(JsonValue::Bool(true)))
}

fn get_str_array(value: &JsonValue, key: &str) -> Vec<String> {
    get_array(value, key)
        .iter()
        .filter_map(|v| v.as_str().map(|s| s.to_string()))
        .collect()
}

fn first_chars(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}

fn md_escape(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

/// Detail bullets (without indentation) for one check.
pub fn detail_lines(check: &JsonValue) -> Vec<String> {
    let name = get_str(check, "name").unwrap_or("");
    let empty = JsonValue::Object(Vec::new());
    let d = check.get("details").unwrap_or(&empty);
    let mut lines: Vec<String> = Vec::new();
    match name {
        "unique-id" if get_str(d, "id_col").map(|s| !s.is_empty()).unwrap_or(false) => {
            let missing_count = get_int(d, "missing_count");
            if missing_count != 0 {
                let missing = get_str_array(d, "missing_sample");
                let more = missing_count - missing.len() as i64;
                let mut sample = missing.join(", ");
                if more > 0 {
                    sample.push_str(&format!(", … (+{} more)", more));
                }
                lines.push(format!("missing IDs ({}): {}", missing_count, sample));
            }
            let added_count = get_int(d, "added_count");
            if added_count != 0 {
                let added = get_str_array(d, "added_sample");
                let more = added_count - added.len() as i64;
                let mut sample = added.join(", ");
                if more > 0 {
                    sample.push_str(&format!(", … (+{} more)", more));
                }
                lines.push(format!("new IDs ({}): {}", added_count, sample));
            }
        }
        "schema" => {
            let removed = get_str_array(d, "removed_columns");
            if !removed.is_empty() {
                lines.push(format!("removed columns: {}", removed.join(", ")));
            }
            let added = get_str_array(d, "added_columns");
            if !added.is_empty() {
                lines.push(format!("added columns: {}", added.join(", ")));
            }
            if get_bool(d, "order_changed") {
                lines.push("column order changed".to_string());
            }
        }
        "null-spike" => {
            for item in get_array(d, "flagged_columns").iter().take(5) {
                lines.push(format!(
                    "{}: nulls {} → {} ({:.1}% → {:.1}%, +{:.1} pp)",
                    get_str(item, "column").unwrap_or(""),
                    thousands(get_int(item, "before_nulls")),
                    thousands(get_int(item, "after_nulls")),
                    get_float(item, "before_rate") * 100.0,
                    get_float(item, "after_rate") * 100.0,
                    get_float(item, "increase_pp")
                ));
            }
        }
        "length-jump" => {
            for item in get_array(d, "flagged_columns").iter().take(5) {
                let reasons = get_str_array(item, "reasons").join("+");
                lines.push(format!(
                    "{} [{}]: median {} → {} chars ({}), max {} → {} ({})",
                    get_str(item, "column").unwrap_or(""),
                    reasons,
                    fmt_g(get_float(item, "before_median")),
                    fmt_g(get_float(item, "after_median")),
                    signed_pct(get_float(item, "median_change_pct")),
                    get_int(item, "before_max"),
                    get_int(item, "after_max"),
                    signed_pct(get_float(item, "max_change_pct"))
                ));
            }
        }
        "suspicious-tokens" => {
            for row in get_array(d, "patterns").iter().take(8) {
                let builtin = get_bool(row, "builtin");
                let pattern = get_str(row, "pattern").unwrap_or("");
                let label = if builtin {
                    format!("{} ({})", get_str(row, "name").unwrap_or(""), pattern)
                } else {
                    format!("custom /{}/", pattern)
                };
                let count_text = if get_bool(d, "only_new") {
                    format!(
                        "×{} ({} new)",
                        thousands(get_int(row, "occurrences_after")),
                        thousands(get_int(row, "new_occurrences"))
                    )
                } else {
                    format!("×{}", thousands(get_int(row, "occurrences_after")))
                };
                let cols: String = get_array(row, "columns")
                    .iter()
                    .take(4)
                    .map(|c| {
                        format!(
                            "{}: {}",
                            get_str(c, "column").unwrap_or(""),
                            thousands(get_int(c, "after"))
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                let mut line = format!("{} {}", label, count_text);
                if !cols.is_empty() {
                    line.push_str(&format!(" — {}", cols));
                }
                let samples = get_array(row, "samples");
                if let Some(s) = samples.first() {
                    let cell = get_str(s, "cell").unwrap_or("");
                    let snippet = if char_len(cell) <= 50 {
                        cell.to_string()
                    } else {
                        format!("{}…", first_chars(cell, 49))
                    };
                    line.push_str(&format!(
                        "; e.g. row {} [{}]: \"{}\"",
                        get_int(s, "row"),
                        get_str(s, "column").unwrap_or(""),
                        snippet
                    ));
                }
                lines.push(line);
            }
        }
        _ => {}
    }
    for note in get_str_array(check, "notes") {
        lines.push(format!("note: {}", note));
    }
    lines
}

fn pad_right(text: &str, width: usize) -> String {
    let len = char_len(text);
    if len >= width {
        text.to_string()
    } else {
        format!("{}{}", text, " ".repeat(width - len))
    }
}

/// Terminal-friendly report with aligned [PASS]/[FAIL]/[SKIP] tags.
pub fn render_text(report: &JsonValue, color: bool) -> String {
    let mut lines: Vec<String> = Vec::new();
    let title = paint("csv-diff-guard", ANSI_BOLD, color);
    lines.push(format!(
        "{} · {} → {}",
        title,
        get_str(report, "before").unwrap_or(""),
        get_str(report, "after").unwrap_or("")
    ));
    let formats = report.get("formats");
    let rows = report.get("rows");
    let columns = report.get("columns");
    let f_before = formats.and_then(|v| get_str(v, "before")).unwrap_or("");
    let rb = rows.map(|v| get_int(v, "before")).unwrap_or(0);
    let ra = rows.map(|v| get_int(v, "after")).unwrap_or(0);
    let cb = columns.map(|v| get_int(v, "before")).unwrap_or(0);
    let ca = columns.map(|v| get_int(v, "after")).unwrap_or(0);
    lines.push(format!(
        "format: {}  ·  {} rows × {} columns → {} rows × {} columns",
        f_before,
        thousands(rb),
        cb,
        thousands(ra),
        ca
    ));
    lines.push(String::new());
    let checks = get_array(report, "checks");
    let name_width = checks
        .iter()
        .map(|c| char_len(get_str(c, "name").unwrap_or("")))
        .max()
        .unwrap_or(0);
    for check in checks {
        let status = get_str(check, "status").unwrap_or("");
        let tag = paint(status_tag(status), status_color(status), color);
        lines.push(format!(
            "  {} {}  {}",
            tag,
            pad_right(get_str(check, "name").unwrap_or(""), name_width),
            get_str(check, "summary").unwrap_or("")
        ));
        if status == "fail" || !get_array(check, "notes").is_empty() {
            for bullet in detail_lines(check) {
                lines.push(format!("         · {}", bullet));
            }
        }
    }
    lines.push(String::new());
    let report_status = get_str(report, "status").unwrap_or("");
    let result = if report_status == "fail" {
        paint(
            &format!("FAIL — {} violation(s)", get_int(report, "violations")),
            ANSI_RED,
            color,
        )
    } else {
        let skipped = checks
            .iter()
            .filter(|c| get_str(c, "status") == Some("skip"))
            .count();
        let suffix = if skipped > 0 {
            format!(" ({} skipped)", skipped)
        } else {
            String::new()
        };
        paint(
            &format!("PASS — all checks passed{}", suffix),
            ANSI_GREEN,
            color,
        )
    };
    lines.push(format!("Result: {}", result));
    for warning in get_str_array(report, "warnings") {
        lines.push(format!("warning: {}", warning));
    }
    lines.join("\n") + "\n"
}

/// GitHub Step Summary / PR comment friendly Markdown report.
pub fn render_markdown(report: &JsonValue) -> String {
    let mut lines: Vec<String> = Vec::new();
    let status = get_str(report, "status").unwrap_or("");
    if status == "fail" {
        lines.push(format!(
            "## csv-diff-guard: ❌ FAIL ({} violation(s))",
            get_int(report, "violations")
        ));
    } else {
        lines.push("## csv-diff-guard: ✅ PASS".to_string());
    }
    lines.push(String::new());
    let rows = report.get("rows");
    let columns = report.get("columns");
    lines.push(format!(
        "`{}` → `{}` · {} → {} rows · {} → {} columns",
        get_str(report, "before").unwrap_or(""),
        get_str(report, "after").unwrap_or(""),
        thousands(rows.map(|v| get_int(v, "before")).unwrap_or(0)),
        thousands(rows.map(|v| get_int(v, "after")).unwrap_or(0)),
        columns.map(|v| get_int(v, "before")).unwrap_or(0),
        columns.map(|v| get_int(v, "after")).unwrap_or(0)
    ));
    lines.push(String::new());
    lines.push("| Check | Status | Summary |".to_string());
    lines.push("|---|---|---|".to_string());
    let checks = get_array(report, "checks");
    for check in checks {
        lines.push(format!(
            "| `{}` | {} | {} |",
            get_str(check, "name").unwrap_or(""),
            status_emoji(get_str(check, "status").unwrap_or("")),
            md_escape(get_str(check, "summary").unwrap_or(""))
        ));
    }
    lines.push(String::new());
    lines.push("### Details".to_string());
    lines.push(String::new());
    for check in checks {
        let bullets = detail_lines(check);
        if bullets.is_empty() {
            continue;
        }
        lines.push(format!(
            "#### `{}` — {}",
            get_str(check, "name").unwrap_or(""),
            status_emoji(get_str(check, "status").unwrap_or(""))
        ));
        lines.push(String::new());
        for bullet in bullets {
            lines.push(format!("- {}", md_escape(&bullet)));
        }
        lines.push(String::new());
    }
    let warnings = get_str_array(report, "warnings");
    if !warnings.is_empty() {
        lines.push("### Warnings".to_string());
        lines.push(String::new());
        for warning in warnings {
            lines.push(format!("- {}", md_escape(&warning)));
        }
        lines.push(String::new());
    }
    lines.push(format!(
        "<sub>csv-diff-guard v{}</sub>",
        get_str(report, "version").unwrap_or("")
    ));
    lines.join("\n").trim_end().to_string() + "\n"
}

pub fn render_json(report: &JsonValue) -> String {
    format!("{}\n", dump_pretty(report))
}

pub fn render_report(report: &JsonValue, fmt: &str, color: bool) -> String {
    match fmt {
        "json" => render_json(report),
        "markdown" => render_markdown(report),
        _ => render_text(report, color),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::build_report;
    use crate::config::GuardConfig;
    use crate::json;
    use crate::loader::load_dataset;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn temp_file(name: &str, text: &str) -> String {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "csv_diff_guard_render_{}_{}_{}",
            name,
            std::process::id(),
            n
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        fs::write(&path, text).unwrap();
        path.to_str().unwrap().to_string()
    }

    fn sample_report() -> JsonValue {
        let b = temp_file("b.csv", "id,note\nA|B,ok\nC|D,None\nE,ok\nG|H,ok\n");
        let a = temp_file("a.csv", "id,note\nA|B,\nC|D,None\n");
        let cfg = GuardConfig {
            id_col: Some("id".to_string()),
            ..GuardConfig::default()
        };
        build_report(
            &load_dataset(&b).unwrap(),
            &load_dataset(&a).unwrap(),
            &cfg,
            "0.1.0",
            None,
        )
        .unwrap()
    }

    #[test]
    fn text_plain_and_color() {
        let report = sample_report();
        let plain = render_text(&report, false);
        assert!(!plain.contains("\x1b["));
        assert!(plain.contains("[FAIL] suspicious-tokens"));
        assert!(plain.contains("Result: FAIL"));
        let colored = render_text(&report, true);
        assert!(colored.contains("\x1b[31m") && colored.contains("\x1b[0m"));
        assert!(colored.contains("FAIL"));
    }

    #[test]
    fn text_skips_missing_id_check() {
        let f = temp_file("b.csv", "id\n1\n");
        let ds = load_dataset(&f).unwrap();
        let report = build_report(&ds, &ds, &GuardConfig::default(), "0.1.0", None).unwrap();
        let text = render_text(&report, false);
        assert!(text.contains("[SKIP] unique-id"));
        assert!(text.contains("Result: PASS — all checks passed (1 skipped)"));
    }

    #[test]
    fn markdown_escapes_pipes_and_shows_details() {
        let report = sample_report();
        let md = render_markdown(&report);
        assert!(md.starts_with("## csv-diff-guard: ❌ FAIL"));
        assert!(md.contains("G\\|H"));
        assert!(md.contains("| Check | Status | Summary |"));
        assert!(md.contains("<sub>csv-diff-guard v0.1.0</sub>"));
    }

    #[test]
    fn json_roundtrip_and_dispatch() {
        let report = sample_report();
        let payload = json::parse(&render_json(&report)).unwrap();
        assert_eq!(get_str(&payload, "tool"), Some("csv-diff-guard"));
        assert_eq!(get_str(&payload, "status"), Some("fail"));
        assert_eq!(render_report(&report, "json", false), render_json(&report));
        assert_eq!(
            render_report(&report, "markdown", false),
            render_markdown(&report)
        );
        assert_eq!(
            render_report(&report, "text", false),
            render_text(&report, false)
        );
    }
}
