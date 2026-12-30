//! The six silent-corruption checks run between a before and an after table.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::config::GuardConfig;
use crate::json::{as_array, char_len, JsonValue};
use crate::loader::{Dataset, GuardError};
use crate::patterns::{all_patterns, PatternSpec};
use crate::pyfmt::{fmt_g, signed_pct, signed_thousands, thousands};

pub const SAMPLE_LIMIT: usize = 5;

/// Result of one check.
#[derive(Debug, Clone)]
pub struct CheckOutcome {
    pub name: &'static str,
    /// "pass" | "fail" | "skip"
    pub status: &'static str,
    pub summary: String,
    pub details: JsonValue,
    pub notes: Vec<String>,
}

impl CheckOutcome {
    pub fn to_dict(&self) -> JsonValue {
        JsonValue::Object(vec![
            ("name".to_string(), JsonValue::Str(self.name.to_string())),
            (
                "status".to_string(),
                JsonValue::Str(self.status.to_string()),
            ),
            ("summary".to_string(), JsonValue::Str(self.summary.clone())),
            ("details".to_string(), self.details.clone()),
            (
                "notes".to_string(),
                JsonValue::Array(self.notes.iter().cloned().map(JsonValue::Str).collect()),
            ),
        ])
    }
}

fn obj(pairs: Vec<(&str, JsonValue)>) -> JsonValue {
    JsonValue::Object(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn jstr(s: &str) -> JsonValue {
    JsonValue::Str(s.to_string())
}

fn jint(n: i64) -> JsonValue {
    JsonValue::Int(n)
}

fn jstr_array(items: &[String]) -> JsonValue {
    JsonValue::Array(items.iter().map(|s| JsonValue::Str(s.clone())).collect())
}

fn median(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = values.len();
    let mid = n / 2;
    if n % 2 == 1 {
        values[mid]
    } else {
        0.5 * (values[mid - 1] + values[mid])
    }
}

fn first_chars(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}

pub fn check_row_count(before: &Dataset, after: &Dataset, cfg: &GuardConfig) -> CheckOutcome {
    let b = before.n_rows() as i64;
    let a = after.n_rows() as i64;
    let delta = a - b;
    let pct = if b != 0 {
        delta as f64 / b as f64 * 100.0
    } else {
        0.0
    };
    let drop_pct = if delta < 0 { -pct } else { 0.0 };
    let growth_pct = if delta > 0 { pct } else { 0.0 };
    let mut reasons: Vec<String> = Vec::new();
    if b != 0 && drop_pct > cfg.max_drop_pct {
        reasons.push(format!(
            "row drop {:.1}% exceeds max drop {}%",
            drop_pct,
            fmt_g(cfg.max_drop_pct)
        ));
    }
    if b != 0 {
        if let Some(max_growth) = cfg.max_growth_pct {
            if growth_pct > max_growth {
                reasons.push(format!(
                    "row growth {:.1}% exceeds max growth {}%",
                    growth_pct,
                    fmt_g(max_growth)
                ));
            }
        }
    }
    let failed = !reasons.is_empty();
    let mut summary = format!(
        "rows {} → {} ({}, {}); limits: max drop {}%",
        thousands(b),
        thousands(a),
        signed_thousands(delta),
        signed_pct(pct),
        fmt_g(cfg.max_drop_pct)
    );
    if let Some(max_growth) = cfg.max_growth_pct {
        summary.push_str(&format!(", max growth {}%", fmt_g(max_growth)));
    }
    if failed {
        summary = format!(
            "{} — rows {} → {} ({}, {})",
            reasons[0],
            thousands(b),
            thousands(a),
            signed_thousands(delta),
            signed_pct(pct)
        );
    }
    CheckOutcome {
        name: "row-count",
        status: if failed { "fail" } else { "pass" },
        summary,
        details: obj(vec![
            ("before_rows", jint(b)),
            ("after_rows", jint(a)),
            ("delta", jint(delta)),
            ("change_pct", JsonValue::Float(pct)),
            ("drop_pct", JsonValue::Float(drop_pct)),
            ("growth_pct", JsonValue::Float(growth_pct)),
            ("max_drop_pct", JsonValue::Float(cfg.max_drop_pct)),
            (
                "max_growth_pct",
                match cfg.max_growth_pct {
                    Some(v) => JsonValue::Float(v),
                    None => JsonValue::Null,
                },
            ),
            ("reasons", jstr_array(&reasons)),
        ]),
        notes: Vec::new(),
    }
}

pub fn check_unique_id(
    before: &Dataset,
    after: &Dataset,
    cfg: &GuardConfig,
) -> Result<CheckOutcome, GuardError> {
    let Some(id_col) = cfg.id_col.as_deref().filter(|s| !s.is_empty()) else {
        return Ok(CheckOutcome {
            name: "unique-id",
            status: "skip",
            summary: "skipped (no --id-col / id_col configured)".to_string(),
            details: JsonValue::Object(Vec::new()),
            notes: Vec::new(),
        });
    };
    if before.column_index(id_col).is_none() {
        return Err(GuardError::new(format!(
            "id column '{}' not found in {}. Available columns: {}",
            id_col,
            before.path,
            before.columns.join(", ")
        )));
    }
    if after.column_index(id_col).is_none() {
        return Ok(CheckOutcome {
            name: "unique-id",
            status: "fail",
            summary: format!("ID column '{}' is missing from {}", id_col, after.path),
            details: obj(vec![
                ("id_col", jstr(id_col)),
                ("column_missing_in_after", JsonValue::Bool(true)),
            ]),
            notes: Vec::new(),
        });
    }
    let before_ids: Vec<&str> = before.rows_on(id_col).collect();
    let after_ids: Vec<&str> = after.rows_on(id_col).collect();
    let before_set: HashSet<&str> = before_ids.iter().copied().collect();
    let after_set: HashSet<&str> = after_ids.iter().copied().collect();
    let missing: Vec<String> = {
        let mut v: Vec<String> = before_set
            .iter()
            .filter(|i| !after_set.contains(*i) && !i.is_empty())
            .map(|s| s.to_string())
            .collect();
        v.sort();
        v
    };
    let added: Vec<String> = {
        let mut v: Vec<String> = after_set
            .iter()
            .filter(|i| !before_set.contains(*i) && !i.is_empty())
            .map(|s| s.to_string())
            .collect();
        v.sort();
        v
    };
    let dups_before = before_ids.len() as i64 - before_set.len() as i64;
    let dups_after = after_ids.len() as i64 - after_set.len() as i64;
    let empty_after = after_ids.iter().filter(|i| i.trim().is_empty()).count() as i64;
    let failed = missing.len() as i64 > cfg.max_missing_ids;

    let mut summary = format!(
        "{} of {} IDs disappeared (max {}), {} new IDs",
        thousands(missing.len() as i64),
        thousands(before_set.len() as i64),
        cfg.max_missing_ids,
        thousands(added.len() as i64)
    );
    if failed {
        let sample = missing
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        let ellipsis = if missing.len() > 3 { " …" } else { "" };
        summary = format!(
            "{} of {} IDs disappeared (max {}): {}{}",
            thousands(missing.len() as i64),
            thousands(before_set.len() as i64),
            cfg.max_missing_ids,
            sample,
            ellipsis
        );
    }
    let mut notes: Vec<String> = Vec::new();
    if dups_before != 0 || dups_after != 0 {
        notes.push(format!(
            "duplicate IDs: before {}, after {}",
            dups_before, dups_after
        ));
    }
    if empty_after != 0 {
        notes.push(format!("{} row(s) have an empty ID after", empty_after));
    }
    Ok(CheckOutcome {
        name: "unique-id",
        status: if failed { "fail" } else { "pass" },
        summary,
        details: obj(vec![
            ("id_col", jstr(id_col)),
            ("before_unique_ids", jint(before_set.len() as i64)),
            ("after_unique_ids", jint(after_set.len() as i64)),
            ("missing_count", jint(missing.len() as i64)),
            (
                "missing_sample",
                jstr_array(&missing.iter().take(10).cloned().collect::<Vec<_>>()),
            ),
            ("added_count", jint(added.len() as i64)),
            (
                "added_sample",
                jstr_array(&added.iter().take(10).cloned().collect::<Vec<_>>()),
            ),
            ("max_missing_ids", jint(cfg.max_missing_ids)),
            ("duplicates_before", jint(dups_before)),
            ("duplicates_after", jint(dups_after)),
            ("empty_ids_after", jint(empty_after)),
        ]),
        notes,
    })
}

pub fn check_schema(before: &Dataset, after: &Dataset, cfg: &GuardConfig) -> CheckOutcome {
    let removed: Vec<String> = before
        .columns
        .iter()
        .filter(|c| !after.columns.contains(c))
        .cloned()
        .collect();
    let added: Vec<String> = after
        .columns
        .iter()
        .filter(|c| !before.columns.contains(c))
        .cloned()
        .collect();
    let shared_before: Vec<&String> = before
        .columns
        .iter()
        .filter(|c| after.columns.contains(c))
        .collect();
    let shared_after: Vec<&String> = after
        .columns
        .iter()
        .filter(|c| before.columns.contains(c))
        .collect();
    let order_changed = shared_before != shared_after;
    let failed = (!removed.is_empty() && cfg.fail_on_removed_columns)
        || (!added.is_empty() && cfg.fail_on_added_columns);

    let mut parts: Vec<String> = Vec::new();
    if !removed.is_empty() {
        parts.push(format!("removed: {}", removed.join(", ")));
    }
    if !added.is_empty() {
        parts.push(format!("added: {}", added.join(", ")));
    }
    if order_changed {
        parts.push("column order changed".to_string());
    }
    let summary = if !parts.is_empty() {
        format!(
            "{} → {} columns; {}",
            before.columns.len(),
            after.columns.len(),
            parts.join("; ")
        )
    } else {
        format!("{} columns unchanged", after.columns.len())
    };
    let mut notes: Vec<String> = Vec::new();
    if !added.is_empty() && !cfg.fail_on_added_columns {
        notes.push(
            "added columns are allowed by default (fail_on_added_columns = false)".to_string(),
        );
    }
    if !removed.is_empty() && !cfg.fail_on_removed_columns {
        notes.push("removed columns are allowed by current config".to_string());
    }
    CheckOutcome {
        name: "schema",
        status: if failed { "fail" } else { "pass" },
        summary,
        details: obj(vec![
            ("before_columns", jstr_array(&before.columns)),
            ("after_columns", jstr_array(&after.columns)),
            ("removed_columns", jstr_array(&removed)),
            ("added_columns", jstr_array(&added)),
            ("order_changed", JsonValue::Bool(order_changed)),
            (
                "fail_on_removed_columns",
                JsonValue::Bool(cfg.fail_on_removed_columns),
            ),
            (
                "fail_on_added_columns",
                JsonValue::Bool(cfg.fail_on_added_columns),
            ),
        ]),
        notes,
    }
}

fn common_columns<'a>(before: &'a Dataset, after: &Dataset, ignore: &[String]) -> Vec<&'a String> {
    before
        .columns
        .iter()
        .filter(|c| after.columns.contains(c) && !ignore.contains(c))
        .collect()
}

pub fn check_null_spike(before: &Dataset, after: &Dataset, cfg: &GuardConfig) -> CheckOutcome {
    let columns = common_columns(before, after, &cfg.ignore_columns);
    let mut flagged: Vec<(String, usize, usize, f64, f64, f64)> = Vec::new();
    for col in &columns {
        let b_idx = before.column_index(col);
        let a_idx = after.column_index(col);
        let count_nulls = |ds: &Dataset, idx: Option<usize>| -> usize {
            match idx {
                Some(i) => ds.rows.iter().filter(|r| r[i].trim().is_empty()).count(),
                None => ds.rows.len(),
            }
        };
        let b_nulls = count_nulls(before, b_idx);
        let a_nulls = count_nulls(after, a_idx);
        let b_rate = if before.n_rows() > 0 {
            b_nulls as f64 / before.n_rows() as f64
        } else {
            0.0
        };
        let a_rate = if after.n_rows() > 0 {
            a_nulls as f64 / after.n_rows() as f64
        } else {
            0.0
        };
        let increase_pp = (a_rate - b_rate) * 100.0;
        if increase_pp > cfg.null_increase_pp && a_nulls > b_nulls {
            flagged.push((
                (*col).clone(),
                b_nulls,
                a_nulls,
                b_rate,
                a_rate,
                increase_pp,
            ));
        }
    }
    flagged.sort_by(|a, b| b.5.partial_cmp(&a.5).unwrap_or(std::cmp::Ordering::Equal));
    let failed = !flagged.is_empty();
    let summary = if failed {
        let worst = &flagged[0];
        format!(
            "{} column(s) gained nulls: {} +{:.1} pp (max {} pp allowed)",
            flagged.len(),
            worst.0,
            worst.5,
            fmt_g(cfg.null_increase_pp)
        )
    } else {
        format!(
            "no column gained more than {} pp of nulls",
            fmt_g(cfg.null_increase_pp)
        )
    };
    let flagged_json: Vec<JsonValue> = flagged
        .iter()
        .map(|(col, b_nulls, a_nulls, b_rate, a_rate, increase_pp)| {
            obj(vec![
                ("column", jstr(col)),
                ("before_nulls", jint(*b_nulls as i64)),
                ("after_nulls", jint(*a_nulls as i64)),
                ("before_rate", JsonValue::Float(*b_rate)),
                ("after_rate", JsonValue::Float(*a_rate)),
                ("increase_pp", JsonValue::Float(*increase_pp)),
            ])
        })
        .collect();
    CheckOutcome {
        name: "null-spike",
        status: if failed { "fail" } else { "pass" },
        summary,
        details: obj(vec![
            ("threshold_pp", JsonValue::Float(cfg.null_increase_pp)),
            ("columns_checked", jint(columns.len() as i64)),
            ("flagged_columns", JsonValue::Array(flagged_json)),
        ]),
        notes: Vec::new(),
    }
}

pub fn check_length_jump(before: &Dataset, after: &Dataset, cfg: &GuardConfig) -> CheckOutcome {
    let columns = common_columns(before, after, &cfg.ignore_columns);
    let mut flagged: Vec<JsonValue> = Vec::new();
    let mut sort_keys: Vec<f64> = Vec::new();
    let mut skipped_empty = 0usize;
    for col in &columns {
        if before.n_rows() == 0 || after.n_rows() == 0 {
            skipped_empty += 1;
            continue;
        }
        let b_idx = before.column_index(col).unwrap();
        let a_idx = after.column_index(col).unwrap();
        let mut b_lengths: Vec<f64> = before
            .rows
            .iter()
            .map(|r| char_len(&r[b_idx]) as f64)
            .collect();
        let mut a_lengths: Vec<f64> = after
            .rows
            .iter()
            .map(|r| char_len(&r[a_idx]) as f64)
            .collect();
        let b_med = median(&mut b_lengths);
        let a_med = median(&mut a_lengths);
        let b_max = b_lengths.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let a_max = a_lengths.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let med_pct = (a_med - b_med) / b_med.max(1.0) * 100.0;
        let max_pct = (a_max - b_max) / b_max.max(1.0) * 100.0;
        let mut reasons: Vec<String> = Vec::new();
        if med_pct.abs() > cfg.median_len_jump_pct
            && (a_med - b_med).abs() >= cfg.min_median_abs_change
        {
            reasons.push("median".to_string());
        }
        if max_pct.abs() > cfg.max_len_jump_pct && (a_max - b_max).abs() >= cfg.min_max_abs_change {
            reasons.push("max".to_string());
        }
        if !reasons.is_empty() {
            sort_keys.push(med_pct.abs().max(max_pct.abs()));
            flagged.push(obj(vec![
                ("column", jstr(col)),
                ("before_median", JsonValue::Float(b_med)),
                ("after_median", JsonValue::Float(a_med)),
                ("median_change_pct", JsonValue::Float(med_pct)),
                ("before_max", jint(b_max as i64)),
                ("after_max", jint(a_max as i64)),
                ("max_change_pct", JsonValue::Float(max_pct)),
                ("reasons", jstr_array(&reasons)),
            ]));
        }
    }
    // Stable sort by max(abs(median_change_pct), abs(max_change_pct)) descending.
    let mut order: Vec<usize> = (0..flagged.len()).collect();
    order.sort_by(|&i, &j| {
        sort_keys[j]
            .partial_cmp(&sort_keys[i])
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let flagged: Vec<JsonValue> = order.into_iter().map(|i| flagged[i].clone()).collect();

    let failed = !flagged.is_empty();
    let summary = if failed {
        let worst = &flagged[0];
        let get_f = |k: &str| -> f64 {
            match worst.get(k) {
                Some(JsonValue::Float(v)) => *v,
                _ => 0.0,
            }
        };
        let get_i = |k: &str| -> i64 {
            match worst.get(k) {
                Some(JsonValue::Int(v)) => *v,
                _ => 0,
            }
        };
        let get_s = |k: &str| -> String {
            match worst.get(k) {
                Some(JsonValue::Str(v)) => v.clone(),
                _ => String::new(),
            }
        };
        format!(
            "{} column(s) changed length sharply: {} median {} → {} chars ({}), max {} → {} ({})",
            flagged.len(),
            get_s("column"),
            fmt_g(get_f("before_median")),
            fmt_g(get_f("after_median")),
            signed_pct(get_f("median_change_pct")),
            get_i("before_max"),
            get_i("after_max"),
            signed_pct(get_f("max_change_pct"))
        )
    } else {
        format!(
            "no column length jump above {}% (median) or {}% (max)",
            fmt_g(cfg.median_len_jump_pct),
            fmt_g(cfg.max_len_jump_pct)
        )
    };
    let mut notes: Vec<String> = Vec::new();
    if skipped_empty > 0 {
        notes.push(format!(
            "{} column(s) skipped because one table has no rows",
            skipped_empty
        ));
    }
    CheckOutcome {
        name: "length-jump",
        status: if failed { "fail" } else { "pass" },
        summary,
        details: obj(vec![
            (
                "median_len_jump_pct",
                JsonValue::Float(cfg.median_len_jump_pct),
            ),
            ("max_len_jump_pct", JsonValue::Float(cfg.max_len_jump_pct)),
            (
                "min_median_abs_change",
                JsonValue::Float(cfg.min_median_abs_change),
            ),
            (
                "min_max_abs_change",
                JsonValue::Float(cfg.min_max_abs_change),
            ),
            (
                "columns_checked",
                jint((columns.len() - skipped_empty) as i64),
            ),
            ("flagged_columns", JsonValue::Array(flagged)),
        ]),
        notes,
    }
}

#[derive(Clone)]
struct Sample {
    row: usize,
    column: String,
    match_text: String,
    cell: String,
}

impl Sample {
    fn to_json(&self) -> JsonValue {
        obj(vec![
            ("row", jint(self.row as i64)),
            ("column", jstr(&self.column)),
            ("match", jstr(&self.match_text)),
            ("cell", jstr(&self.cell)),
        ])
    }
}

struct ColumnRow {
    column: String,
    before: usize,
    after: usize,
    new: usize,
}

struct PatternRow {
    name: String,
    pattern: String,
    builtin: bool,
    occurrences_before: usize,
    occurrences_after: usize,
    new_occurrences: usize,
    columns: Vec<ColumnRow>,
    samples: Vec<Sample>,
}

type TokenCounts = BTreeMap<(String, String), usize>;
type SampleBuckets = HashMap<String, Vec<Sample>>;

fn scan_tokens(
    dataset: &Dataset,
    specs: &[PatternSpec],
    ignore_columns: &[String],
    collect_samples: bool,
    sample_limit: usize,
) -> (TokenCounts, SampleBuckets) {
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut samples: HashMap<String, Vec<Sample>> = HashMap::new();
    let columns: Vec<(usize, &String)> = dataset
        .columns
        .iter()
        .enumerate()
        .filter(|(_, c)| !ignore_columns.contains(c))
        .collect();
    for (row_idx, row) in dataset.rows.iter().enumerate() {
        let row_idx = row_idx + 1;
        for (col_idx, col) in &columns {
            let cell = row.get(*col_idx).map(|s| s.as_str()).unwrap_or("");
            if cell.is_empty() {
                continue;
            }
            for spec in specs {
                let mut count = 0usize;
                let mut first: Option<String> = None;
                if spec.regex.captures_len() > 1 {
                    for caps in spec.regex.captures_iter(cell) {
                        count += 1;
                        if first.is_none() {
                            let mut joined = String::new();
                            for i in 1..caps.len() {
                                if let Some(m) = caps.get(i) {
                                    joined.push_str(m.as_str());
                                }
                            }
                            first = Some(joined);
                        }
                    }
                } else {
                    for m in spec.regex.find_iter(cell) {
                        count += 1;
                        if first.is_none() {
                            first = Some(m.as_str().to_string());
                        }
                    }
                }
                if count == 0 {
                    continue;
                }
                *counts
                    .entry((spec.name.clone(), (*col).clone()))
                    .or_insert(0) += count;
                if collect_samples {
                    let bucket = samples.entry(spec.name.clone()).or_default();
                    if bucket.len() < sample_limit {
                        let first_text = first.unwrap_or_default();
                        let snippet = if char_len(cell) <= 80 {
                            cell.to_string()
                        } else {
                            format!("{}…", first_chars(cell, 77))
                        };
                        bucket.push(Sample {
                            row: row_idx,
                            column: (*col).clone(),
                            match_text: first_chars(&first_text, 60),
                            cell: snippet,
                        });
                    }
                }
            }
        }
    }
    (counts, samples)
}

pub fn check_suspicious_tokens(
    before: &Dataset,
    after: &Dataset,
    cfg: &GuardConfig,
    patterns: Option<&[PatternSpec]>,
) -> Result<CheckOutcome, GuardError> {
    let owned_specs;
    let specs: &[PatternSpec] = match patterns {
        Some(specs) => specs,
        None => {
            owned_specs = all_patterns(&cfg.forbid_regex)?;
            &owned_specs
        }
    };
    let (after_counts, samples) =
        scan_tokens(after, specs, &cfg.ignore_columns, true, SAMPLE_LIMIT);
    let before_counts: BTreeMap<(String, String), usize> = if cfg.only_new {
        scan_tokens(before, specs, &cfg.ignore_columns, false, SAMPLE_LIMIT).0
    } else {
        BTreeMap::new()
    };

    let mut pattern_rows: Vec<PatternRow> = Vec::new();
    let mut total_after = 0usize;
    let mut total_new = 0usize;
    let mut total_carried = 0usize;
    for spec in specs {
        let mut cols: Vec<ColumnRow> = Vec::new();
        let mut p_after = 0usize;
        let mut p_new = 0usize;
        let mut p_before = 0usize;
        for ((name, col), count) in &after_counts {
            if name != &spec.name {
                continue;
            }
            let before_count = before_counts
                .get(&(spec.name.clone(), col.clone()))
                .copied()
                .unwrap_or(0);
            let new_count = count.saturating_sub(before_count);
            p_after += count;
            p_before += before_count;
            p_new += new_count;
            cols.push(ColumnRow {
                column: col.clone(),
                before: before_count,
                after: *count,
                new: new_count,
            });
        }
        if p_after == 0 {
            continue;
        }
        total_after += p_after;
        total_new += p_new;
        total_carried += p_after - p_new;
        pattern_rows.push(PatternRow {
            name: spec.name.clone(),
            pattern: spec.pattern.clone(),
            builtin: spec.builtin,
            occurrences_before: p_before,
            occurrences_after: p_after,
            new_occurrences: p_new,
            columns: cols,
            samples: samples.get(&spec.name).cloned().unwrap_or_default(),
        });
    }

    pattern_rows.sort_by(|a, b| {
        (b.new_occurrences, b.occurrences_after).cmp(&(a.new_occurrences, a.occurrences_after))
    });

    let effective_count = if cfg.only_new { total_new } else { total_after };
    let failed = effective_count > 0;
    let summary = if failed {
        let top_text = match pattern_rows.first() {
            Some(top) if cfg.only_new => format!(
                "; top: {} ({} new)",
                top.pattern,
                thousands(top.new_occurrences as i64)
            ),
            Some(top) => format!(
                "; top: {} ({})",
                top.pattern,
                thousands(top.occurrences_after as i64)
            ),
            None => String::new(),
        };
        if cfg.only_new {
            format!(
                "{} new suspicious token occurrence(s) ({} pre-existing carried over, ignored){}",
                thousands(total_new as i64),
                thousands(total_carried as i64),
                top_text
            )
        } else {
            format!(
                "{} suspicious token occurrence(s) found{}",
                thousands(total_after as i64),
                top_text
            )
        }
    } else if cfg.only_new && total_after > 0 {
        format!(
            "no new suspicious tokens ({} pre-existing occurrence(s) carried over, ignored by --only-new); {} patterns scanned",
            thousands(total_after as i64),
            specs.len()
        )
    } else {
        format!(
            "no suspicious tokens found ({} patterns scanned)",
            specs.len()
        )
    };

    let patterns_json: Vec<JsonValue> = pattern_rows
        .iter()
        .map(|row| {
            let cols_json: Vec<JsonValue> = row
                .columns
                .iter()
                .map(|c| {
                    obj(vec![
                        ("column", jstr(&c.column)),
                        ("before", jint(c.before as i64)),
                        ("after", jint(c.after as i64)),
                        ("new", jint(c.new as i64)),
                    ])
                })
                .collect();
            obj(vec![
                ("name", jstr(&row.name)),
                ("pattern", jstr(&row.pattern)),
                ("builtin", JsonValue::Bool(row.builtin)),
                ("occurrences_before", jint(row.occurrences_before as i64)),
                ("occurrences_after", jint(row.occurrences_after as i64)),
                ("new_occurrences", jint(row.new_occurrences as i64)),
                ("columns", JsonValue::Array(cols_json)),
                (
                    "samples",
                    JsonValue::Array(row.samples.iter().map(|s| s.to_json()).collect()),
                ),
            ])
        })
        .collect();

    Ok(CheckOutcome {
        name: "suspicious-tokens",
        status: if failed { "fail" } else { "pass" },
        summary,
        details: obj(vec![
            ("only_new", JsonValue::Bool(cfg.only_new)),
            ("patterns_scanned", jint(specs.len() as i64)),
            ("total_occurrences_after", jint(total_after as i64)),
            ("total_new", jint(total_new as i64)),
            ("total_carried_over", jint(total_carried as i64)),
            ("effective_count", jint(effective_count as i64)),
            ("patterns", JsonValue::Array(patterns_json)),
        ]),
        notes: Vec::new(),
    })
}

/// Run all checks in report order.
pub fn run_checks(
    before: &Dataset,
    after: &Dataset,
    cfg: &GuardConfig,
    patterns: Option<&[PatternSpec]>,
) -> Result<Vec<CheckOutcome>, GuardError> {
    Ok(vec![
        check_row_count(before, after, cfg),
        check_unique_id(before, after, cfg)?,
        check_schema(before, after, cfg),
        check_null_spike(before, after, cfg),
        check_length_jump(before, after, cfg),
        check_suspicious_tokens(before, after, cfg, patterns)?,
    ])
}

/// Run checks and assemble the JSON-serializable report dict.
pub fn build_report(
    before: &Dataset,
    after: &Dataset,
    cfg: &GuardConfig,
    version: &str,
    patterns: Option<&[PatternSpec]>,
) -> Result<JsonValue, GuardError> {
    let outcomes = run_checks(before, after, cfg, patterns)?;
    let violations = outcomes.iter().filter(|o| o.status == "fail").count();
    let checks_json: Vec<JsonValue> = outcomes.iter().map(|o| o.to_dict()).collect();
    let warnings: Vec<String> = before
        .warnings
        .iter()
        .map(|w| format!("before: {}", w))
        .chain(after.warnings.iter().map(|w| format!("after: {}", w)))
        .collect();
    Ok(obj(vec![
        ("tool", jstr("csv-diff-guard")),
        ("version", jstr(version)),
        ("before", jstr(&before.path)),
        ("after", jstr(&after.path)),
        (
            "formats",
            obj(vec![
                ("before", jstr(&before.fmt)),
                ("after", jstr(&after.fmt)),
            ]),
        ),
        (
            "rows",
            obj(vec![
                ("before", jint(before.n_rows() as i64)),
                ("after", jint(after.n_rows() as i64)),
            ]),
        ),
        (
            "columns",
            obj(vec![
                ("before", jint(before.columns.len() as i64)),
                ("after", jint(after.columns.len() as i64)),
            ]),
        ),
        ("status", jstr(if violations > 0 { "fail" } else { "pass" })),
        ("exit_code", jint(if violations > 0 { 1 } else { 0 })),
        ("violations", jint(violations as i64)),
        ("checks", JsonValue::Array(checks_json)),
        ("config", cfg.to_dict()),
        (
            "warnings",
            JsonValue::Array(warnings.into_iter().map(JsonValue::Str).collect()),
        ),
    ]))
}

/// Extract the report exit code (`1` when any check failed, else `0`).
pub fn report_exit_code(report: &JsonValue) -> i32 {
    match report.get("exit_code") {
        Some(JsonValue::Int(v)) => *v as i32,
        _ => 0,
    }
}

/// Helper used by the renderer: get a string field from a JSON object.
pub fn get_str<'a>(value: &'a JsonValue, key: &str) -> Option<&'a str> {
    value.get(key).and_then(|v| v.as_str())
}

/// Helper: get an array field.
pub fn get_array<'a>(value: &'a JsonValue, key: &str) -> &'a [JsonValue] {
    value
        .get(key)
        .and_then(as_array)
        .map(|v| v.as_slice())
        .unwrap_or(&[])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loader::load_dataset;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn ds(name: &str, text: &str) -> Dataset {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "csv_diff_guard_checks_{}_{}_{}",
            name,
            std::process::id(),
            n
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        fs::write(&path, text).unwrap();
        load_dataset(path.to_str().unwrap()).unwrap()
    }

    fn report_of(before: &str, after: &str, cfg: &GuardConfig) -> JsonValue {
        let b = ds("b.csv", before);
        let a = ds("a.csv", after);
        build_report(&b, &a, cfg, "0.1.0", None).unwrap()
    }

    #[test]
    fn row_count_thresholds() {
        let rows = |n: usize| -> String {
            let mut s = String::from("id\n");
            for i in 0..n {
                s.push_str(&format!("{}\n", i));
            }
            s
        };
        let before = ds("b.csv", &rows(100));
        let at_limit = ds("a1.csv", &rows(95));
        let over_limit = ds("a2.csv", &rows(94));
        let grown = ds("a3.csv", &rows(150));
        let cfg = GuardConfig::default();
        assert_eq!(check_row_count(&before, &at_limit, &cfg).status, "pass");
        let outcome = check_row_count(&before, &over_limit, &cfg);
        assert_eq!(outcome.status, "fail");
        assert_eq!(outcome.details.get("delta").unwrap(), &JsonValue::Int(-6));
        match outcome.details.get("drop_pct").unwrap() {
            JsonValue::Float(v) => assert!((v - 6.0).abs() < 1e-9),
            _ => panic!("drop_pct"),
        }
        assert_eq!(check_row_count(&before, &grown, &cfg).status, "pass");
        let cfg_growth = GuardConfig {
            max_growth_pct: Some(25.0),
            ..GuardConfig::default()
        };
        assert_eq!(check_row_count(&before, &grown, &cfg_growth).status, "fail");
        let cfg_loose = GuardConfig {
            max_drop_pct: 10.0,
            ..GuardConfig::default()
        };
        assert_eq!(
            check_row_count(&before, &over_limit, &cfg_loose).status,
            "pass"
        );
    }

    #[test]
    fn unique_id_skipped_without_id_col() {
        let d = ds("a.csv", "id\n1\n");
        assert_eq!(
            check_unique_id(&d, &d, &GuardConfig::default())
                .unwrap()
                .status,
            "skip"
        );
    }

    #[test]
    fn unique_id_missing_and_added() {
        let before = ds("b.csv", "id,v\nA,1\nB,2\nC,3\nD,4\n");
        let after = ds("a.csv", "id,v\nA,1\nB,2\nC,3\nX,9\nY,8\n");
        let cfg = GuardConfig {
            id_col: Some("id".to_string()),
            ..GuardConfig::default()
        };
        let outcome = check_unique_id(&before, &after, &cfg).unwrap();
        assert_eq!(outcome.status, "fail");
        assert_eq!(
            outcome.details.get("missing_count").unwrap(),
            &JsonValue::Int(1)
        );
        assert_eq!(
            outcome.details.get("missing_sample").unwrap(),
            &JsonValue::Array(vec![JsonValue::Str("D".to_string())])
        );
        assert_eq!(
            outcome.details.get("added_count").unwrap(),
            &JsonValue::Int(2)
        );
        let cfg_ok = GuardConfig {
            id_col: Some("id".to_string()),
            max_missing_ids: 1,
            ..GuardConfig::default()
        };
        assert_eq!(
            check_unique_id(&before, &after, &cfg_ok).unwrap().status,
            "pass"
        );
    }

    #[test]
    fn unique_id_duplicates_and_missing_columns() {
        let before = ds("b.csv", "id\nA\nA\nB\n");
        let after = ds("a.csv", "id\nA\nB\nB\n");
        let cfg = GuardConfig {
            id_col: Some("id".to_string()),
            ..GuardConfig::default()
        };
        let outcome = check_unique_id(&before, &after, &cfg).unwrap();
        assert_eq!(outcome.status, "pass");
        assert_eq!(
            outcome.details.get("duplicates_before").unwrap(),
            &JsonValue::Int(1)
        );
        assert_eq!(
            outcome.details.get("duplicates_after").unwrap(),
            &JsonValue::Int(1)
        );
        assert!(outcome.notes.iter().any(|n| n.contains("duplicate")));

        let cfg_bad = GuardConfig {
            id_col: Some("nope".to_string()),
            ..GuardConfig::default()
        };
        assert!(check_unique_id(&before, &after, &cfg_bad).is_err());

        let renamed = ds("c.csv", "other\nA\n");
        let missing = check_unique_id(&before, &renamed, &cfg).unwrap();
        assert_eq!(missing.status, "fail");
        assert!(missing.summary.contains("missing"));
    }

    #[test]
    fn schema_removed_added_and_order() {
        let before = ds("b.csv", "a,b,c\n1,2,3\n");
        let removed = ds("r.csv", "a,c\n1,3\n");
        let added = ds("ad.csv", "a,b,c,d\n1,2,3,4\n");
        let reordered = ds("o.csv", "a,c,b\n1,3,2\n");
        assert_eq!(
            check_schema(&before, &before, &GuardConfig::default()).status,
            "pass"
        );
        let res = check_schema(&before, &removed, &GuardConfig::default());
        assert_eq!(res.status, "fail");
        assert_eq!(
            res.details.get("removed_columns").unwrap(),
            &JsonValue::Array(vec![JsonValue::Str("b".to_string())])
        );
        let cfg = GuardConfig {
            fail_on_removed_columns: false,
            ..GuardConfig::default()
        };
        assert_eq!(check_schema(&before, &removed, &cfg).status, "pass");

        let res_added = check_schema(&before, &added, &GuardConfig::default());
        assert_eq!(res_added.status, "pass");
        assert_eq!(
            res_added.details.get("added_columns").unwrap(),
            &JsonValue::Array(vec![JsonValue::Str("d".to_string())])
        );
        let cfg_added = GuardConfig {
            fail_on_added_columns: true,
            ..GuardConfig::default()
        };
        assert_eq!(check_schema(&before, &added, &cfg_added).status, "fail");

        let res_order = check_schema(&before, &reordered, &GuardConfig::default());
        assert_eq!(res_order.status, "pass");
        assert_eq!(
            res_order.details.get("order_changed").unwrap(),
            &JsonValue::Bool(true)
        );
    }

    #[test]
    fn null_spike_cases() {
        let rows = |idx: &dyn Fn(usize) -> &'static str| -> String {
            let mut s = String::from("id,note\n");
            for i in 0..10 {
                s.push_str(&format!("{},{}\n", i, idx(i)));
            }
            s
        };
        let before = ds("b.csv", &rows(&|_| "x"));
        let after_same = ds("s.csv", &rows(&|_| "x"));
        let after_spike = ds("a.csv", &rows(&|i| if i < 4 { "" } else { "x" }));
        let cfg = GuardConfig::default();
        assert_eq!(check_null_spike(&before, &after_same, &cfg).status, "pass");
        let outcome = check_null_spike(&before, &after_spike, &cfg);
        assert_eq!(outcome.status, "fail");
        let flagged = get_array(&outcome.details, "flagged_columns");
        assert_eq!(get_str(&flagged[0], "column"), Some("note"));
        match flagged[0].get("increase_pp").unwrap() {
            JsonValue::Float(v) => assert!((v - 40.0).abs() < 1e-9),
            _ => panic!("increase_pp"),
        }
        let one_null = ds("e.csv", &rows(&|i| if i == 0 { "" } else { "x" }));
        let two_nulls = ds("f.csv", &rows(&|i| if i < 2 { "" } else { "x" }));
        assert_eq!(check_null_spike(&before, &one_null, &cfg).status, "pass");
        assert_eq!(check_null_spike(&before, &two_nulls, &cfg).status, "fail");
        assert_eq!(check_null_spike(&after_spike, &before, &cfg).status, "pass");
        let cfg_ignored = GuardConfig {
            ignore_columns: vec!["note".to_string()],
            ..GuardConfig::default()
        };
        assert_eq!(
            check_null_spike(&before, &after_spike, &cfg_ignored).status,
            "pass"
        );
    }

    #[test]
    fn length_jump_median_and_max() {
        let mut b = String::from("id,text\n");
        for i in 0..10 {
            b.push_str(&format!("{},abcdefghij\n", i));
        }
        let mut a = String::from("id,text\n");
        for i in 0..10 {
            a.push_str(&format!("{},abcdefghijXXXXXXXXXXXX\n", i));
        }
        let before = ds("b.csv", &b);
        let after = ds("a.csv", &a);
        let outcome = check_length_jump(&before, &after, &GuardConfig::default());
        assert_eq!(outcome.status, "fail");
        let flagged = get_array(&outcome.details, "flagged_columns");
        let col = &flagged[0];
        assert_eq!(get_str(col, "column"), Some("text"));
        assert_eq!(col.get("before_median").unwrap(), &JsonValue::Float(10.0));
        assert_eq!(col.get("after_median").unwrap(), &JsonValue::Float(22.0));
        match (
            col.get("median_change_pct").unwrap(),
            col.get("max_change_pct").unwrap(),
        ) {
            (JsonValue::Float(m), JsonValue::Float(x)) => {
                assert!((m - 120.0).abs() < 1e-9);
                assert!((x - 120.0).abs() < 1e-9);
            }
            _ => panic!("pct"),
        }
        assert_eq!(
            col.get("reasons").unwrap(),
            &JsonValue::Array(vec![
                JsonValue::Str("median".to_string()),
                JsonValue::Str("max".to_string())
            ])
        );

        let mut t = String::from("id,text\n");
        for i in 0..10 {
            t.push_str(&format!("{},ab\n", i));
        }
        let truncated = ds("t.csv", &t);
        let shrink = check_length_jump(&before, &truncated, &GuardConfig::default());
        assert_eq!(shrink.status, "fail");
        let flagged = get_array(&shrink.details, "flagged_columns");
        match flagged[0].get("median_change_pct").unwrap() {
            JsonValue::Float(v) => assert!((v + 80.0).abs() < 1e-9),
            _ => panic!("pct"),
        }
    }

    #[test]
    fn length_jump_ignores_small_absolute_changes() {
        let mut b = String::from("id\tt\n");
        for i in 0..9 {
            b.push_str(&format!("{}\ta\n", i));
        }
        b.push_str("9\tabcde\n");
        let mut a = String::from("id\tt\n");
        for i in 0..9 {
            a.push_str(&format!("{}\tab\n", i));
        }
        a.push_str("9\tabcdefghi\n");
        let before = ds("b.tsv", &b);
        let after = ds("a.tsv", &a);
        let outcome = check_length_jump(&before, &after, &GuardConfig::default());
        assert_eq!(outcome.status, "pass");
        let cfg = GuardConfig {
            min_median_abs_change: 1.0,
            ..GuardConfig::default()
        };
        let strict = check_length_jump(&before, &after, &cfg);
        assert_eq!(strict.status, "fail");
        let flagged = get_array(&strict.details, "flagged_columns");
        assert_eq!(
            flagged[0].get("reasons").unwrap(),
            &JsonValue::Array(vec![JsonValue::Str("median".to_string())])
        );
    }

    #[test]
    fn builtin_patterns_match_expected_tokens() {
        let a = ds(
            "a.csv",
            "id,text\n1,\"StringElement('ALA', 5) | KD 3 nM\"\n2,<html lang='en'>\n3,<script>alert(1)</script>\n4,<Foo object at 0x7fabc123>\n5,bad \u{fffd} byte\n6,None\n7,nan\n8,undefined\n9,#REF!\n10,Traceback (most recent call last):\n",
        );
        let clean = ds("clean.csv", "id,text\n1,ok\n");
        let outcome = check_suspicious_tokens(&clean, &a, &GuardConfig::default(), None).unwrap();
        assert_eq!(outcome.status, "fail");
        let patterns = get_array(&outcome.details, "patterns");
        let names: HashSet<&str> = patterns
            .iter()
            .map(|p| get_str(p, "name").unwrap())
            .collect();
        assert_eq!(names.len(), 10);
        assert_eq!(
            outcome.details.get("total_occurrences_after").unwrap(),
            &JsonValue::Int(10)
        );
        for row in patterns {
            let samples = get_array(row, "samples");
            assert!(
                !samples.is_empty(),
                "missing sample for {}",
                get_str(row, "name").unwrap()
            );
            assert!(matches!(samples[0].get("row"), Some(JsonValue::Int(v)) if *v >= 1));
        }
    }

    #[test]
    fn token_patterns_do_not_match_substrings() {
        let clean = ds("clean.csv", "id,text\n1,ok\n");
        let tricky = ds(
            "tricky.csv",
            "id,text\n1,Banana finance\n2,NoneType object\n3,StringElementList\n4,undefinedness\n",
        );
        let outcome =
            check_suspicious_tokens(&clean, &tricky, &GuardConfig::default(), None).unwrap();
        assert_eq!(outcome.status, "pass");
        assert_eq!(
            outcome.details.get("total_occurrences_after").unwrap(),
            &JsonValue::Int(0)
        );
    }

    #[test]
    fn only_new_ignores_existing_tokens() {
        let before = ds("b.csv", "id,note\n1,None\n2,None\n3,ok\n");
        let carried = ds("c.csv", "id,note\n1,None\n2,None\n3,ok\n");
        let leaked = ds(
            "l.csv",
            "id,note\n1,None\n2,None\n3,\"StringElement('GLY', 3)\"\n",
        );
        let strict =
            check_suspicious_tokens(&before, &carried, &GuardConfig::default(), None).unwrap();
        assert_eq!(strict.status, "fail");
        let cfg_new = GuardConfig {
            only_new: true,
            ..GuardConfig::default()
        };
        let only_new = check_suspicious_tokens(&before, &carried, &cfg_new, None).unwrap();
        assert_eq!(only_new.status, "pass");
        assert_eq!(
            only_new.details.get("total_occurrences_after").unwrap(),
            &JsonValue::Int(2)
        );
        assert_eq!(
            only_new.details.get("total_new").unwrap(),
            &JsonValue::Int(0)
        );
        assert_eq!(
            only_new.details.get("total_carried_over").unwrap(),
            &JsonValue::Int(2)
        );

        let mixed = check_suspicious_tokens(&before, &leaked, &cfg_new, None).unwrap();
        assert_eq!(mixed.status, "fail");
        assert_eq!(mixed.details.get("total_new").unwrap(), &JsonValue::Int(1));
        assert_eq!(
            mixed.details.get("total_carried_over").unwrap(),
            &JsonValue::Int(2)
        );
        let patterns = get_array(&mixed.details, "patterns");
        let top = &patterns[0];
        assert_eq!(get_str(top, "pattern"), Some(r"StringElement\("));
        assert_eq!(top.get("new_occurrences").unwrap(), &JsonValue::Int(1));
        let none_row = patterns
            .iter()
            .find(|r| get_str(r, "name") == Some("python-none"))
            .unwrap();
        assert_eq!(
            none_row.get("occurrences_after").unwrap(),
            &JsonValue::Int(2)
        );
        assert_eq!(none_row.get("new_occurrences").unwrap(), &JsonValue::Int(0));
    }

    #[test]
    fn custom_forbid_regex_and_ignore_columns() {
        let clean = ds("clean.csv", "id,text\n1,ok\n");
        let dirty = ds("dirty.csv", "id,text\n1,secret=SECRET_ABC123\n2,TODO fix\n");
        let user = vec![r"SECRET_[A-Z0-9]+".to_string(), r"\bTODO\b".to_string()];
        let patterns = all_patterns(&user).unwrap();
        let cfg = GuardConfig {
            forbid_regex: user.clone(),
            ..GuardConfig::default()
        };
        let outcome = check_suspicious_tokens(&clean, &dirty, &cfg, Some(&patterns)).unwrap();
        assert_eq!(outcome.status, "fail");
        let rows = get_array(&outcome.details, "patterns");
        let custom: Vec<&JsonValue> = rows
            .iter()
            .filter(|r| r.get("builtin") == Some(&JsonValue::Bool(false)))
            .collect();
        assert_eq!(custom.len(), 2);
        assert!(custom
            .iter()
            .all(|r| r.get("new_occurrences") == Some(&JsonValue::Int(1))));

        let cfg_auto = GuardConfig {
            forbid_regex: vec![r"SECRET_[A-Z0-9]+".to_string()],
            ..GuardConfig::default()
        };
        let via_config = check_suspicious_tokens(&clean, &dirty, &cfg_auto, None).unwrap();
        assert_eq!(via_config.status, "fail");

        let cfg_ignored = GuardConfig {
            forbid_regex: user,
            ignore_columns: vec!["text".to_string()],
            ..GuardConfig::default()
        };
        let ignored = check_suspicious_tokens(&clean, &dirty, &cfg_ignored, None).unwrap();
        assert_eq!(ignored.status, "pass");
    }

    #[test]
    fn jsonl_and_tsv_inputs_work() {
        let before = ds(
            "b.jsonl",
            "{\"id\": \"A\", \"v\": \"x\"}\n{\"id\": \"B\", \"v\": \"y\"}\n",
        );
        let after = ds("a.tsv", "id\tv\nA\tx\nC\tz\n");
        let cfg = GuardConfig {
            id_col: Some("id".to_string()),
            ..GuardConfig::default()
        };
        let outcomes = run_checks(&before, &after, &cfg, None).unwrap();
        let by_name = |n: &str| outcomes.iter().find(|o| o.name == n).unwrap();
        assert_eq!(by_name("row-count").status, "pass");
        assert_eq!(by_name("unique-id").status, "fail");
        assert_eq!(
            by_name("unique-id").details.get("missing_sample").unwrap(),
            &JsonValue::Array(vec![JsonValue::Str("B".to_string())])
        );
        assert_eq!(
            by_name("unique-id").details.get("added_sample").unwrap(),
            &JsonValue::Array(vec![JsonValue::Str("C".to_string())])
        );
    }

    #[test]
    fn build_report_status_and_shape() {
        let before = ds("b.csv", "id,note\n1,ok\n2,ok\n3,ok\n4,ok\n5,ok\n");
        let after = ds("a.csv", "id,note\n1,ok\n2,None\n");
        let cfg = GuardConfig {
            id_col: Some("id".to_string()),
            ..GuardConfig::default()
        };
        let report = build_report(&before, &after, &cfg, "0.1.0", None).unwrap();
        assert_eq!(get_str(&report, "tool"), Some("csv-diff-guard"));
        assert_eq!(get_str(&report, "status"), Some("fail"));
        assert_eq!(report.get("exit_code").unwrap(), &JsonValue::Int(1));
        assert_eq!(report.get("violations").unwrap(), &JsonValue::Int(3));
        let names: Vec<&str> = get_array(&report, "checks")
            .iter()
            .map(|c| get_str(c, "name").unwrap())
            .collect();
        assert_eq!(
            names,
            vec![
                "row-count",
                "unique-id",
                "schema",
                "null-spike",
                "length-jump",
                "suspicious-tokens"
            ]
        );
        assert_eq!(
            report.get("rows").unwrap().get("before").unwrap(),
            &JsonValue::Int(5)
        );
        assert_eq!(
            report.get("rows").unwrap().get("after").unwrap(),
            &JsonValue::Int(2)
        );
        assert_eq!(get_str(report.get("config").unwrap(), "id_col"), Some("id"));

        let clean = build_report(&before, &before, &cfg, "0.1.0", None).unwrap();
        assert_eq!(get_str(&clean, "status"), Some("pass"));
        assert_eq!(clean.get("exit_code").unwrap(), &JsonValue::Int(0));
        assert_eq!(clean.get("violations").unwrap(), &JsonValue::Int(0));
        let _ = report_of("id\n1\n", "id\n1\n", &GuardConfig::default());
    }
}
