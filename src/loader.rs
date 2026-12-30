//! Load CSV, TSV, JSON and JSONL tables as string cells.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use crate::csv::{parse_csv_text, sniff_delimiter, splitlines};
use crate::json::{self, as_array, as_object, py_repr_str, to_cell, JsonValue};

/// Usage / input error (reported with exit code 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardError(pub String);

impl GuardError {
    pub fn new(message: impl Into<String>) -> Self {
        GuardError(message.into())
    }
}

impl std::fmt::Display for GuardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for GuardError {}

/// A table whose cells are plain strings ("" represents a missing value).
#[derive(Debug, Clone, Default)]
pub struct Dataset {
    pub path: String,
    /// "csv" | "tsv" | "json" | "jsonl"
    pub fmt: String,
    pub columns: Vec<String>,
    /// Rows aligned to `columns`.
    pub rows: Vec<Vec<String>>,
    pub warnings: Vec<String>,
}

impl Dataset {
    pub fn n_rows(&self) -> usize {
        self.rows.len()
    }

    pub fn column_index(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|c| c == name)
    }

    pub fn rows_on(&self, col: &str) -> impl Iterator<Item = &str> {
        let idx = self.column_index(col);
        self.rows.iter().map(move |row| match idx {
            Some(i) => row.get(i).map(|s| s.as_str()).unwrap_or(""),
            None => "",
        })
    }
}

/// Python `Path(path).suffix` (original case, "" when absent).
fn python_suffix(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    let name = trimmed.rsplit('/').next().unwrap_or(trimmed);
    if name.is_empty() || name == "." || name == ".." {
        return String::new();
    }
    match name.rfind('.') {
        Some(idx) if idx > 0 && idx < name.len() - 1 => name[idx..].to_string(),
        _ => String::new(),
    }
}

fn detect_format(path: &str) -> Result<&'static str, GuardError> {
    let suffix = python_suffix(path);
    match suffix.to_lowercase().as_str() {
        ".tsv" | ".tab" => Ok("tsv"),
        ".jsonl" | ".ndjson" => Ok("jsonl"),
        ".json" => Ok("json"),
        ".csv" | ".txt" => Ok("csv"),
        _ => Err(GuardError::new(format!(
            "unsupported file extension '{}' for {}; expected .csv, .tsv, .json or .jsonl",
            suffix, path
        ))),
    }
}

fn io_err_message(err: &std::io::Error, path: &str) -> String {
    if let Some(code) = err.raw_os_error() {
        let msg = match code {
            2 => "No such file or directory",
            13 => "Permission denied",
            20 => "Not a directory",
            21 => "Is a directory",
            28 => "No space left on device",
            30 => "Read-only file system",
            _ => "",
        };
        if !msg.is_empty() {
            return format!("[Errno {}] {}: {}", code, msg, py_repr_str(path));
        }
    }
    err.to_string()
}

fn read_text(path: &str) -> Result<String, GuardError> {
    let bytes = fs::read(path).map_err(|e| {
        GuardError::new(format!(
            "cannot read {}: {}",
            path,
            io_err_message(&e, path)
        ))
    })?;
    let bytes = if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        &bytes[3..]
    } else {
        &bytes[..]
    };
    match std::str::from_utf8(bytes) {
        Ok(text) => Ok(text.to_string()),
        Err(err) => {
            let bad_index = err.valid_up_to();
            let bad = *bytes.get(bad_index).unwrap_or(&0);
            let reason = if err.error_len().is_none() {
                "unexpected end of data"
            } else if bad < 0x80 || (0xc2..=0xf4).contains(&bad) {
                "invalid continuation byte"
            } else {
                "invalid start byte"
            };
            Err(GuardError::new(format!(
                "{}: not valid UTF-8 text ('utf-8' codec can't decode byte 0x{:02x} in position {}: {})",
                path, bad, bad_index, reason
            )))
        }
    }
}

fn read_delimited(path: &str, fmt: &str, text: &str) -> Result<Dataset, GuardError> {
    if text.trim().is_empty() {
        return Ok(Dataset {
            path: path.to_string(),
            fmt: fmt.to_string(),
            columns: Vec::new(),
            rows: Vec::new(),
            warnings: vec!["file is empty".to_string()],
        });
    }
    let delimiter = if fmt == "tsv" {
        b'\t'
    } else {
        sniff_delimiter(text)
    };
    let records = parse_csv_text(text, delimiter).map_err(|e| GuardError::new(e.to_string()))?;
    let mut it = records.into_iter();
    let Some(header) = it.next() else {
        return Err(GuardError::new(format!("{}: no header row", path)));
    };
    let columns: Vec<String> = header.iter().map(|h| h.trim().to_string()).collect();
    let mut seen: HashSet<String> = HashSet::new();
    for col in &columns {
        if !seen.insert(col.clone()) {
            return Err(GuardError::new(format!(
                "{}: duplicate column name '{}'",
                path, col
            )));
        }
    }
    let mut warnings: Vec<String> = Vec::new();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut skipped = 0usize;
    let mut extra_cells = 0usize;
    for raw in it {
        if raw.is_empty() || raw.iter().all(|c| c.trim().is_empty()) {
            skipped += 1;
            continue;
        }
        if raw.len() > columns.len() {
            extra_cells += raw.len() - columns.len();
        }
        let mut row: Vec<String> = Vec::with_capacity(columns.len());
        for i in 0..columns.len() {
            row.push(raw.get(i).map(|c| c.trim().to_string()).unwrap_or_default());
        }
        rows.push(row);
    }
    if skipped > 0 {
        warnings.push(format!("{} blank line(s) skipped", skipped));
    }
    if extra_cells > 0 {
        warnings.push(format!(
            "{} extra cell(s) beyond the header were ignored",
            extra_cells
        ));
    }
    Ok(Dataset {
        path: path.to_string(),
        fmt: fmt.to_string(),
        columns,
        rows,
        warnings,
    })
}

fn records_to_dataset(records: &[JsonValue], path: &str, fmt: &str) -> Result<Dataset, GuardError> {
    let mut columns: Vec<String> = Vec::new();
    let mut col_index: HashMap<String, usize> = HashMap::new();
    let mut rows: Vec<Vec<String>> = Vec::with_capacity(records.len());
    for (idx, item) in records.iter().enumerate() {
        let Some(entries) = as_object(item) else {
            return Err(GuardError::new(format!(
                "{}: record {} is not a JSON object",
                path,
                idx + 1
            )));
        };
        let mut row: Vec<String> = vec![String::new(); columns.len()];
        for (key, value) in entries {
            let key_str = key.trim().to_string();
            let col = match col_index.get(&key_str) {
                Some(&i) => i,
                None => {
                    let i = columns.len();
                    columns.push(key_str.clone());
                    col_index.insert(key_str, i);
                    for existing in &mut rows {
                        existing.push(String::new());
                    }
                    row.push(String::new());
                    i
                }
            };
            let cell = to_cell(value);
            row[col] = if matches!(value, JsonValue::Str(_)) {
                cell.trim().to_string()
            } else {
                cell
            };
        }
        rows.push(row);
    }
    Ok(Dataset {
        path: path.to_string(),
        fmt: fmt.to_string(),
        columns,
        rows,
        warnings: Vec::new(),
    })
}

fn read_json(path: &str, text: &str) -> Result<Dataset, GuardError> {
    if text.trim().is_empty() {
        return Ok(Dataset {
            path: path.to_string(),
            fmt: "json".to_string(),
            columns: Vec::new(),
            rows: Vec::new(),
            warnings: vec!["file is empty".to_string()],
        });
    }
    let data = json::parse(text)
        .map_err(|err| GuardError::new(format!("{}: invalid JSON ({})", path, err)))?;
    let list: Vec<JsonValue> = if let Some(entries) = as_object(&data) {
        let mut found: Option<&Vec<JsonValue>> = None;
        for key in ["results", "data", "rows", "records", "items"] {
            if let Some(value) = data.get(key) {
                if let Some(items) = as_array(value) {
                    found = Some(items);
                    break;
                }
            }
        }
        if found.is_none() {
            for (_, value) in entries {
                if let Some(items) = as_array(value) {
                    found = Some(items);
                    break;
                }
            }
        }
        match found {
            Some(items) => items.clone(),
            None => {
                return Err(GuardError::new(format!(
                    "{}: JSON object has no list of records",
                    path
                )))
            }
        }
    } else if let Some(items) = as_array(&data) {
        items.clone()
    } else {
        return Err(GuardError::new(format!(
            "{}: expected a JSON array of objects",
            path
        )));
    };
    records_to_dataset(&list, path, "json")
}

fn read_jsonl(path: &str, text: &str) -> Result<Dataset, GuardError> {
    let mut records: Vec<JsonValue> = Vec::new();
    for (i, line) in splitlines(text).into_iter().enumerate() {
        let line_no = i + 1;
        if line.trim().is_empty() {
            continue;
        }
        let obj = json::parse(line).map_err(|err| {
            GuardError::new(format!("{}:{}: invalid JSON ({})", path, line_no, err))
        })?;
        records.push(obj);
    }
    records_to_dataset(&records, path, "jsonl")
}

/// Load a CSV, TSV, JSON or JSONL file into a [`Dataset`].
pub fn load_dataset(path: &str) -> Result<Dataset, GuardError> {
    let p = Path::new(path);
    match fs::metadata(p) {
        Err(_) => return Err(GuardError::new(format!("file not found: {}", path))),
        Ok(meta) => {
            if meta.is_dir() {
                return Err(GuardError::new(format!(
                    "expected a file but got a directory: {}",
                    path
                )));
            }
        }
    }
    let fmt = detect_format(path)?;
    let text = read_text(path)?;
    match fmt {
        "csv" | "tsv" => read_delimited(path, fmt, &text),
        "json" => read_json(path, &text),
        _ => read_jsonl(path, &text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn temp_file(prefix: &str, name: &str, content: &str) -> String {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "csv_diff_guard_loader_{}_{}_{}",
            prefix,
            std::process::id(),
            n
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        fs::write(&path, content).unwrap();
        path.to_str().unwrap().to_string()
    }

    fn row_map(ds: &Dataset, row: usize) -> HashMap<String, String> {
        ds.columns
            .iter()
            .cloned()
            .zip(ds.rows[row].iter().cloned())
            .collect()
    }

    #[test]
    fn load_csv_basic() {
        let path = temp_file("basic", "data.csv", "id,value\nA,1\nB,2\n");
        let ds = load_dataset(&path).unwrap();
        assert_eq!(ds.fmt, "csv");
        assert_eq!(ds.columns, vec!["id", "value"]);
        assert_eq!(ds.n_rows(), 2);
        let r = row_map(&ds, 1);
        assert_eq!(r.get("id").unwrap(), "B");
        assert_eq!(r.get("value").unwrap(), "2");
    }

    #[test]
    fn load_csv_bom_whitespace_and_quotes() {
        let path = temp_file("bom", "bom.csv", "\u{feff}id,text\n A ,\"hello, world\"\n");
        let ds = load_dataset(&path).unwrap();
        assert_eq!(ds.columns, vec!["id", "text"]);
        let r = row_map(&ds, 0);
        assert_eq!(r.get("id").unwrap(), "A");
        assert_eq!(r.get("text").unwrap(), "hello, world");
    }

    #[test]
    fn load_csv_sniffs_delimiters() {
        let semi = temp_file("semi", "semi.csv", "id;value\nA;1\n");
        let ds = load_dataset(&semi).unwrap();
        assert_eq!(row_map(&ds, 0).get("value").unwrap(), "1");
        let pipe = temp_file("pipe", "pipe.csv", "id|value\nA|1\n");
        let ds = load_dataset(&pipe).unwrap();
        assert_eq!(row_map(&ds, 0).get("value").unwrap(), "1");
    }

    #[test]
    fn load_tsv() {
        let path = temp_file("tsv", "data.tsv", "id\tvalue\nA\t1\n");
        let ds = load_dataset(&path).unwrap();
        assert_eq!(ds.fmt, "tsv");
        assert_eq!(row_map(&ds, 0).get("value").unwrap(), "1");
    }

    #[test]
    fn load_csv_blank_lines_and_extra_cells() {
        let path = temp_file("messy", "messy.csv", "id,value\n\nA,1,extra\n   \nB,2\n");
        let ds = load_dataset(&path).unwrap();
        assert_eq!(ds.n_rows(), 2);
        assert!(ds.warnings.iter().any(|w| w.contains("blank line")));
        assert!(ds.warnings.iter().any(|w| w.contains("extra cell")));
    }

    #[test]
    fn load_json_array_and_wrapped() {
        let arr = temp_file(
            "json",
            "arr.json",
            &json::dump_compact(&json::parse(r#"[{"id": "A", "value": 0.5, "flag": true, "note": null}, {"id": "B", "value": 2}]"#).unwrap()),
        );
        let ds = load_dataset(&arr).unwrap();
        assert_eq!(ds.fmt, "json");
        assert_eq!(ds.columns, vec!["id", "value", "flag", "note"]);
        let r0 = row_map(&ds, 0);
        assert_eq!(r0.get("id").unwrap(), "A");
        assert_eq!(r0.get("value").unwrap(), "0.5");
        assert_eq!(r0.get("flag").unwrap(), "true");
        assert_eq!(r0.get("note").unwrap(), "");
        let r1 = row_map(&ds, 1);
        assert_eq!(r1.get("value").unwrap(), "2");
        assert_eq!(r1.get("flag").unwrap(), "");

        let wrapped = temp_file(
            "wrapped",
            "wrapped.json",
            r#"{"meta": 1, "results": [{"id": "A", "value": "x"}]}"#,
        );
        let ds = load_dataset(&wrapped).unwrap();
        assert_eq!(row_map(&ds, 0).get("value").unwrap(), "x");
    }

    #[test]
    fn load_json_nested_values_become_json_text() {
        let path = temp_file(
            "nested",
            "nested.json",
            r#"[{"id": "A", "tags": ["x", "y"]}]"#,
        );
        let ds = load_dataset(&path).unwrap();
        assert_eq!(row_map(&ds, 0).get("tags").unwrap(), "[\"x\", \"y\"]");
    }

    #[test]
    fn load_jsonl() {
        let path = temp_file(
            "jsonl",
            "data.jsonl",
            "{\"id\": \"A\", \"value\": 1}\n\n{\"id\": \"B\", \"value\": 2, \"extra\": \"x\"}\n",
        );
        let ds = load_dataset(&path).unwrap();
        assert_eq!(ds.fmt, "jsonl");
        assert_eq!(ds.columns, vec!["id", "value", "extra"]);
        assert_eq!(ds.n_rows(), 2);
        assert_eq!(row_map(&ds, 1).get("extra").unwrap(), "x");
    }

    #[test]
    fn empty_files_are_returned_with_warning() {
        let empty = temp_file("empty", "empty.csv", "");
        let ds = load_dataset(&empty).unwrap();
        assert_eq!(ds.n_rows(), 0);
        assert!(ds.columns.is_empty());
        assert!(ds.warnings.iter().any(|w| w.contains("empty")));
        let header_only = temp_file("header", "header.csv", "id,value\n");
        let ds2 = load_dataset(&header_only).unwrap();
        assert_eq!(ds2.n_rows(), 0);
        assert_eq!(ds2.columns, vec!["id", "value"]);
    }

    #[test]
    fn loader_errors() {
        assert!(load_dataset("/nonexistent/dir/missing.csv").is_err());

        let dup = temp_file("dup", "dup.csv", "id,value,value\nA,1,2\n");
        let err = load_dataset(&dup).unwrap_err();
        assert!(err.to_string().contains("duplicate column"));

        let bad_ext = temp_file("ext", "data.xlsx", "x");
        assert!(load_dataset(&bad_ext).is_err());

        let bad_json = temp_file("badjson", "bad.json", "{nope");
        assert!(load_dataset(&bad_json).is_err());

        let bad_jsonl = temp_file("badjsonl", "bad.jsonl", "{\"a\": 1}\n[1, 2]\n");
        assert!(load_dataset(&bad_jsonl).is_err());

        let not_list = temp_file("notlist", "obj.json", "{\"a\": 1}");
        let err = load_dataset(&not_list).unwrap_err();
        assert!(err.to_string().contains("no list of records"));

        let bin = temp_file("bin", "bin.csv", "");
        fs::write(&bin, b"\xff\xfe\x00\x01").unwrap();
        let err = load_dataset(&bin).unwrap_err();
        assert!(err.to_string().contains("not valid UTF-8"));
    }
}
