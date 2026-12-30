//! Guard configuration: defaults, `guard.toml` loading (small TOML subset), CLI overrides.

use std::fs;
use std::path::Path;

use crate::json::JsonValue;
use crate::loader::GuardError;

#[derive(Debug, Clone, PartialEq)]
pub struct GuardConfig {
    pub id_col: Option<String>,
    pub max_drop_pct: f64,
    pub max_growth_pct: Option<f64>,
    pub max_missing_ids: i64,
    pub fail_on_removed_columns: bool,
    pub fail_on_added_columns: bool,
    pub null_increase_pp: f64,
    pub median_len_jump_pct: f64,
    pub max_len_jump_pct: f64,
    pub min_median_abs_change: f64,
    pub min_max_abs_change: f64,
    pub only_new: bool,
    pub forbid_regex: Vec<String>,
    pub ignore_columns: Vec<String>,
}

impl Default for GuardConfig {
    fn default() -> Self {
        GuardConfig {
            id_col: None,
            max_drop_pct: 5.0,
            max_growth_pct: None,
            max_missing_ids: 0,
            fail_on_removed_columns: true,
            fail_on_added_columns: false,
            null_increase_pp: 10.0,
            median_len_jump_pct: 50.0,
            max_len_jump_pct: 100.0,
            min_median_abs_change: 2.0,
            min_max_abs_change: 10.0,
            only_new: false,
            forbid_regex: Vec::new(),
            ignore_columns: Vec::new(),
        }
    }
}

impl GuardConfig {
    /// JSON-serialisable config in dataclass field order.
    pub fn to_dict(&self) -> JsonValue {
        JsonValue::Object(vec![
            (
                "id_col".to_string(),
                match &self.id_col {
                    Some(v) => JsonValue::Str(v.clone()),
                    None => JsonValue::Null,
                },
            ),
            (
                "max_drop_pct".to_string(),
                JsonValue::Float(self.max_drop_pct),
            ),
            (
                "max_growth_pct".to_string(),
                match self.max_growth_pct {
                    Some(v) => JsonValue::Float(v),
                    None => JsonValue::Null,
                },
            ),
            (
                "max_missing_ids".to_string(),
                JsonValue::Int(self.max_missing_ids),
            ),
            (
                "fail_on_removed_columns".to_string(),
                JsonValue::Bool(self.fail_on_removed_columns),
            ),
            (
                "fail_on_added_columns".to_string(),
                JsonValue::Bool(self.fail_on_added_columns),
            ),
            (
                "null_increase_pp".to_string(),
                JsonValue::Float(self.null_increase_pp),
            ),
            (
                "median_len_jump_pct".to_string(),
                JsonValue::Float(self.median_len_jump_pct),
            ),
            (
                "max_len_jump_pct".to_string(),
                JsonValue::Float(self.max_len_jump_pct),
            ),
            (
                "min_median_abs_change".to_string(),
                JsonValue::Float(self.min_median_abs_change),
            ),
            (
                "min_max_abs_change".to_string(),
                JsonValue::Float(self.min_max_abs_change),
            ),
            ("only_new".to_string(), JsonValue::Bool(self.only_new)),
            (
                "forbid_regex".to_string(),
                JsonValue::Array(
                    self.forbid_regex
                        .iter()
                        .cloned()
                        .map(JsonValue::Str)
                        .collect(),
                ),
            ),
            (
                "ignore_columns".to_string(),
                JsonValue::Array(
                    self.ignore_columns
                        .iter()
                        .cloned()
                        .map(JsonValue::Str)
                        .collect(),
                ),
            ),
        ])
    }
}

const CONFIG_KEYS_SORTED: [&str; 14] = [
    "fail_on_added_columns",
    "fail_on_removed_columns",
    "forbid_regex",
    "id_col",
    "ignore_columns",
    "max_drop_pct",
    "max_growth_pct",
    "max_len_jump_pct",
    "max_missing_ids",
    "median_len_jump_pct",
    "min_max_abs_change",
    "min_median_abs_change",
    "null_increase_pp",
    "only_new",
];

const FLOAT_KEYS: [&str; 6] = [
    "max_drop_pct",
    "null_increase_pp",
    "median_len_jump_pct",
    "max_len_jump_pct",
    "min_median_abs_change",
    "min_max_abs_change",
];
const INT_KEYS: [&str; 1] = ["max_missing_ids"];
const BOOL_KEYS: [&str; 3] = [
    "fail_on_removed_columns",
    "fail_on_added_columns",
    "only_new",
];
const OPTIONAL_FLOAT_KEYS: [&str; 1] = ["max_growth_pct"];
const LIST_KEYS: [&str; 2] = ["forbid_regex", "ignore_columns"];
const STR_KEYS: [&str; 1] = ["id_col"];

/// A validated configuration value (from a TOML file or CLI override).
#[derive(Debug, Clone, PartialEq)]
pub enum CfgVal {
    Str(String),
    Float(f64),
    Int(i64),
    Bool(bool),
    List(Vec<String>),
    Null,
}

// --------------------------------------------------------------------------- TOML subset

#[derive(Debug, Clone, PartialEq)]
enum TomlValue {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Array(Vec<TomlValue>),
    Table(Vec<(String, TomlValue)>),
}

struct TomlParser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> TomlParser<'a> {
    fn new(text: &'a str) -> Self {
        TomlParser {
            text,
            bytes: text.as_bytes(),
            pos: 0,
        }
    }

    fn err(&self, msg: &str, byte_pos: usize) -> GuardError {
        if byte_pos >= self.text.len() {
            return GuardError::new(format!("{} (at end of document)", msg));
        }
        let mut boundary = byte_pos.min(self.text.len());
        while boundary > 0 && !self.text.is_char_boundary(boundary) {
            boundary -= 1;
        }
        let prefix = &self.text[..boundary];
        let mut line = 1usize;
        let mut col = 1usize;
        for ch in prefix.chars() {
            if ch == '\n' {
                line += 1;
                col = 1;
            } else {
                col += 1;
            }
        }
        GuardError::new(format!("{} (at line {}, column {})", msg, line, col))
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_spaces(&mut self) {
        while let Some(b) = self.peek() {
            if b == b' ' || b == b'\t' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn skip_comment(&mut self) {
        if self.peek() == Some(b'#') {
            while let Some(b) = self.peek() {
                if b == b'\n' {
                    break;
                }
                self.pos += 1;
            }
        }
    }

    fn skip_ws_comments_newlines(&mut self) {
        loop {
            match self.peek() {
                Some(b' ') | Some(b'\t') | Some(b'\r') | Some(b'\n') => self.pos += 1,
                Some(b'#') => self.skip_comment(),
                _ => break,
            }
        }
    }

    fn parse_key(&mut self) -> Result<String, GuardError> {
        self.skip_spaces();
        match self.peek() {
            Some(b'"') => self.parse_basic_string(),
            Some(b'\'') => self.parse_literal_string(),
            Some(_) => {
                let start = self.pos;
                while let Some(b) = self.peek() {
                    if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                if self.pos == start {
                    return Err(self.err("Invalid statement", start));
                }
                Ok(self.text[start..self.pos].to_string())
            }
            None => Err(self.err("Invalid statement", self.pos)),
        }
    }

    fn parse_basic_string(&mut self) -> Result<String, GuardError> {
        let start = self.pos;
        self.pos += 1; // opening quote
        let mut out = String::new();
        loop {
            match self.peek() {
                None | Some(b'\n') | Some(b'\r') => {
                    return Err(self.err("Unterminated string", start))
                }
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.pos += 1;
                    let Some(esc) = self.peek() else {
                        return Err(self.err("Unterminated string", start));
                    };
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'b' => out.push('\u{08}'),
                        b'f' => out.push('\u{0c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' | b'U' => {
                            let len = if esc == b'u' { 4 } else { 8 };
                            if self.pos + len > self.bytes.len() {
                                return Err(self.err("Invalid escape sequence", self.pos - 2));
                            }
                            let hex = &self.text[self.pos..self.pos + len];
                            let code = u32::from_str_radix(hex, 16)
                                .map_err(|_| self.err("Invalid escape sequence", self.pos - 2))?;
                            let ch = char::from_u32(code)
                                .ok_or_else(|| self.err("Invalid escape sequence", self.pos - 2))?;
                            out.push(ch);
                            self.pos += len;
                        }
                        _ => return Err(self.err("Invalid escape sequence", self.pos - 2)),
                    }
                }
                Some(_) => {
                    let ch = self.text[self.pos..].chars().next().unwrap();
                    out.push(ch);
                    self.pos += ch.len_utf8();
                }
            }
        }
    }

    fn parse_literal_string(&mut self) -> Result<String, GuardError> {
        let start = self.pos;
        self.pos += 1;
        let content_start = self.pos;
        loop {
            match self.peek() {
                None | Some(b'\n') | Some(b'\r') => {
                    return Err(self.err("Unterminated string", start))
                }
                Some(b'\'') => {
                    let content = self.text[content_start..self.pos].to_string();
                    self.pos += 1;
                    return Ok(content);
                }
                Some(_) => self.pos += 1,
            }
        }
    }

    fn parse_value(&mut self) -> Result<TomlValue, GuardError> {
        self.skip_spaces();
        match self.peek() {
            Some(b'"') => Ok(TomlValue::Str(self.parse_basic_string()?)),
            Some(b'\'') => Ok(TomlValue::Str(self.parse_literal_string()?)),
            Some(b'[') => self.parse_array(),
            Some(b'{') => self.parse_inline_table(),
            Some(_) => {
                // Bare scalar: boolean, number, or inf/nan.
                let start = self.pos;
                while let Some(b) = self.peek() {
                    if b == b' '
                        || b == b'\t'
                        || b == b'\r'
                        || b == b'\n'
                        || b == b'#'
                        || b == b','
                        || b == b']'
                        || b == b'}'
                    {
                        break;
                    }
                    self.pos += 1;
                }
                let token = &self.text[start..self.pos];
                let cleaned: String = token.chars().filter(|c| *c != '_').collect();
                match cleaned.as_str() {
                    "true" => Ok(TomlValue::Bool(true)),
                    "false" => Ok(TomlValue::Bool(false)),
                    "inf" | "+inf" => Ok(TomlValue::Float(f64::INFINITY)),
                    "-inf" => Ok(TomlValue::Float(f64::NEG_INFINITY)),
                    "nan" | "+nan" | "-nan" => Ok(TomlValue::Float(f64::NAN)),
                    _ => {
                        let is_float = cleaned.contains('.')
                            || ((cleaned.contains('e') || cleaned.contains('E'))
                                && !cleaned.starts_with("0x"));
                        if is_float {
                            match cleaned.parse::<f64>() {
                                Ok(v) => Ok(TomlValue::Float(v)),
                                Err(_) => Err(self.err("Invalid value", start)),
                            }
                        } else {
                            let parsed = if let Some(hex) = cleaned.strip_prefix("0x") {
                                i64::from_str_radix(hex, 16).ok()
                            } else if let Some(oct) = cleaned.strip_prefix("0o") {
                                i64::from_str_radix(oct, 8).ok()
                            } else if let Some(bin) = cleaned.strip_prefix("0b") {
                                i64::from_str_radix(bin, 2).ok()
                            } else {
                                cleaned.parse::<i64>().ok()
                            };
                            match parsed {
                                Some(v) => Ok(TomlValue::Int(v)),
                                None => Err(self.err("Invalid value", start)),
                            }
                        }
                    }
                }
            }
            None => Err(self.err("Invalid value", self.pos)),
        }
    }

    fn parse_array(&mut self) -> Result<TomlValue, GuardError> {
        let start = self.pos;
        self.pos += 1; // '['
        let mut items = Vec::new();
        loop {
            self.skip_ws_comments_newlines();
            if self.peek() == Some(b']') {
                self.pos += 1;
                return Ok(TomlValue::Array(items));
            }
            if self.peek().is_none() {
                return Err(self.err("Unclosed array", start));
            }
            items.push(self.parse_value()?);
            self.skip_ws_comments_newlines();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b']') => {
                    self.pos += 1;
                    return Ok(TomlValue::Array(items));
                }
                _ => return Err(self.err("Unclosed array", start)),
            }
        }
    }

    fn parse_inline_table(&mut self) -> Result<TomlValue, GuardError> {
        let start = self.pos;
        self.pos += 1; // '{'
        let mut entries: Vec<(String, TomlValue)> = Vec::new();
        loop {
            self.skip_spaces();
            if self.peek() == Some(b'}') {
                self.pos += 1;
                return Ok(TomlValue::Table(entries));
            }
            if self.peek().is_none() || self.peek() == Some(b'\n') {
                return Err(self.err("Unclosed inline table", start));
            }
            let key = self.parse_key()?;
            self.skip_spaces();
            if self.peek() != Some(b'=') {
                return Err(self.err("Expected '=' after a key in a key/value pair", self.pos));
            }
            self.pos += 1;
            let value = self.parse_value()?;
            if entries.iter().any(|(k, _)| *k == key) {
                return Err(self.err("Cannot overwrite a value", self.pos));
            }
            entries.push((key, value));
            self.skip_spaces();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(TomlValue::Table(entries));
                }
                _ => return Err(self.err("Unclosed inline table", start)),
            }
        }
    }

    fn parse_document(&mut self) -> Result<Vec<(String, TomlValue)>, GuardError> {
        let mut root: Vec<(String, TomlValue)> = Vec::new();
        // Path of the current table as indices into nested tables ("" = root).
        let mut current: Vec<String> = Vec::new();
        loop {
            self.skip_ws_comments_newlines();
            match self.peek() {
                None => break,
                Some(b'[') => {
                    self.pos += 1;
                    let name = self.parse_key()?;
                    self.skip_spaces();
                    if self.peek() != Some(b']') {
                        return Err(
                            self.err("Expected ']' at the end of a table declaration", self.pos)
                        );
                    }
                    self.pos += 1;
                    current = vec![name];
                    // Create the table if it does not exist yet.
                    ensure_table(&mut root, &current, self.pos, self)?;
                }
                Some(_) => {
                    let key = self.parse_key()?;
                    self.skip_spaces();
                    if self.peek() != Some(b'=') {
                        return Err(
                            self.err("Expected '=' after a key in a key/value pair", self.pos)
                        );
                    }
                    self.pos += 1;
                    let value = self.parse_value()?;
                    let table = if current.is_empty() {
                        &mut root
                    } else {
                        get_table_mut(&mut root, &current).expect("current table exists")
                    };
                    if table.iter().any(|(k, _)| *k == key) {
                        return Err(self.err("Cannot overwrite a value", self.pos));
                    }
                    table.push((key, value));
                    // After a value: optional spaces, comment, then newline or EOF.
                    self.skip_spaces();
                    self.skip_comment();
                    match self.peek() {
                        None => {}
                        Some(b'\n') => self.pos += 1,
                        Some(b'\r') => {
                            self.pos += 1;
                            if self.peek() == Some(b'\n') {
                                self.pos += 1;
                            }
                        }
                        Some(_) => {
                            return Err(self.err(
                                "Expected newline or end of document after a statement",
                                self.pos,
                            ))
                        }
                    }
                }
            }
        }
        Ok(root)
    }
}

fn ensure_table(
    root: &mut Vec<(String, TomlValue)>,
    path: &[String],
    pos: usize,
    parser: &TomlParser<'_>,
) -> Result<(), GuardError> {
    let key = &path[0];
    if !root.iter().any(|(k, _)| k == key) {
        root.push((key.clone(), TomlValue::Table(Vec::new())));
    }
    let slot = root.iter_mut().find(|(k, _)| k == key).unwrap();
    if path.len() == 1 {
        if !matches!(slot.1, TomlValue::Table(_)) {
            return Err(parser.err("Cannot declare a table over a value", pos));
        }
        return Ok(());
    }
    match &mut slot.1 {
        TomlValue::Table(entries) => ensure_table(entries, &path[1..], pos, parser),
        _ => Err(parser.err("Cannot declare a table over a value", pos)),
    }
}

fn get_table_mut<'a>(
    root: &'a mut [(String, TomlValue)],
    path: &[String],
) -> Option<&'a mut Vec<(String, TomlValue)>> {
    let key = &path[0];
    let slot = root.iter_mut().find(|(k, _)| k == key)?;
    match &mut slot.1 {
        TomlValue::Table(entries) => {
            if path.len() == 1 {
                Some(entries)
            } else {
                get_table_mut(entries, &path[1..])
            }
        }
        _ => None,
    }
}

fn parse_toml(text: &str) -> Result<Vec<(String, TomlValue)>, GuardError> {
    let mut parser = TomlParser::new(text);
    parser.parse_document()
}

// --------------------------------------------------------------------------- validation

fn validate_values(values: &[(String, TomlValue)]) -> Result<Vec<(String, CfgVal)>, GuardError> {
    let mut cleaned: Vec<(String, CfgVal)> = Vec::new();
    for (key, value) in values {
        if !CONFIG_KEYS_SORTED.contains(&key.as_str()) {
            return Err(GuardError::new(format!(
                "unknown config key '{}'; valid keys: {}",
                key,
                CONFIG_KEYS_SORTED.join(", ")
            )));
        }
        if BOOL_KEYS.contains(&key.as_str()) {
            match value {
                TomlValue::Bool(b) => cleaned.push((key.clone(), CfgVal::Bool(*b))),
                _ => {
                    return Err(GuardError::new(format!(
                        "config key '{}' must be true/false",
                        key
                    )))
                }
            }
        } else if FLOAT_KEYS.contains(&key.as_str()) {
            match value {
                TomlValue::Int(v) => cleaned.push((key.clone(), CfgVal::Float(*v as f64))),
                TomlValue::Float(v) => cleaned.push((key.clone(), CfgVal::Float(*v))),
                _ => {
                    return Err(GuardError::new(format!(
                        "config key '{}' must be a number",
                        key
                    )))
                }
            }
        } else if INT_KEYS.contains(&key.as_str()) {
            match value {
                TomlValue::Int(v) => cleaned.push((key.clone(), CfgVal::Int(*v))),
                _ => {
                    return Err(GuardError::new(format!(
                        "config key '{}' must be an integer",
                        key
                    )))
                }
            }
        } else if OPTIONAL_FLOAT_KEYS.contains(&key.as_str()) {
            match value {
                TomlValue::Int(v) => cleaned.push((key.clone(), CfgVal::Float(*v as f64))),
                TomlValue::Float(v) => cleaned.push((key.clone(), CfgVal::Float(*v))),
                _ => {
                    return Err(GuardError::new(format!(
                        "config key '{}' must be a number or null",
                        key
                    )))
                }
            }
        } else if LIST_KEYS.contains(&key.as_str()) {
            match value {
                TomlValue::Str(s) => cleaned.push((key.clone(), CfgVal::List(vec![s.clone()]))),
                TomlValue::Array(items) => {
                    let mut out: Vec<String> = Vec::with_capacity(items.len());
                    for item in items {
                        match item {
                            TomlValue::Str(s) => out.push(s.clone()),
                            _ => {
                                return Err(GuardError::new(format!(
                                    "config key '{}' must be a list of strings",
                                    key
                                )))
                            }
                        }
                    }
                    cleaned.push((key.clone(), CfgVal::List(out)));
                }
                _ => {
                    return Err(GuardError::new(format!(
                        "config key '{}' must be a list of strings",
                        key
                    )))
                }
            }
        } else if STR_KEYS.contains(&key.as_str()) {
            match value {
                TomlValue::Str(s) => cleaned.push((key.clone(), CfgVal::Str(s.clone()))),
                _ => {
                    return Err(GuardError::new(format!(
                        "config key '{}' must be a string",
                        key
                    )))
                }
            }
        }
    }
    Ok(cleaned)
}

/// Read a TOML config file (top-level keys or under a `[guard]` table).
pub fn load_config_file(path: &str) -> Result<Vec<(String, CfgVal)>, GuardError> {
    if !Path::new(path).exists() {
        return Err(GuardError::new(format!("config file not found: {}", path)));
    }
    let bytes = fs::read(path)
        .map_err(|e| GuardError::new(format!("cannot read config {}: {}", path, e)))?;
    let bytes = if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        &bytes[3..]
    } else {
        &bytes[..]
    };
    let text = std::str::from_utf8(bytes)
        .map_err(|e| GuardError::new(format!("cannot read config {}: {}", path, e)))?;
    let data = parse_toml(text)
        .map_err(|e| GuardError::new(format!("{}: invalid TOML ({})", path, e.0)))?;
    let data = if let Some((_, guard_value)) = data.iter().find(|(k, _)| k == "guard") {
        let TomlValue::Table(guard_entries) = guard_value else {
            return Err(GuardError::new(format!(
                "{}: [guard] must be a table",
                path
            )));
        };
        let mut extra: Vec<&str> = data
            .iter()
            .filter(|(k, _)| k != "guard")
            .map(|(k, _)| k.as_str())
            .collect();
        if !extra.is_empty() {
            extra.sort_unstable();
            return Err(GuardError::new(format!(
                "{}: unexpected top-level keys next to [guard]: {}",
                path,
                extra.join(", ")
            )));
        }
        guard_entries.clone()
    } else {
        data
    };
    validate_values(&data)
}

fn apply_patch(config: &mut GuardConfig, patch: &[(String, CfgVal)], extend_lists: bool) {
    for (key, value) in patch {
        match key.as_str() {
            "id_col" => match value {
                CfgVal::Str(s) => config.id_col = Some(s.clone()),
                CfgVal::Null => config.id_col = None,
                _ => {}
            },
            "max_drop_pct" => {
                if let CfgVal::Float(v) = value {
                    config.max_drop_pct = *v;
                }
            }
            "max_growth_pct" => match value {
                CfgVal::Float(v) => config.max_growth_pct = Some(*v),
                CfgVal::Null => config.max_growth_pct = None,
                _ => {}
            },
            "max_missing_ids" => {
                if let CfgVal::Int(v) = value {
                    config.max_missing_ids = *v;
                }
            }
            "fail_on_removed_columns" => {
                if let CfgVal::Bool(v) = value {
                    config.fail_on_removed_columns = *v;
                }
            }
            "fail_on_added_columns" => {
                if let CfgVal::Bool(v) = value {
                    config.fail_on_added_columns = *v;
                }
            }
            "null_increase_pp" => {
                if let CfgVal::Float(v) = value {
                    config.null_increase_pp = *v;
                }
            }
            "median_len_jump_pct" => {
                if let CfgVal::Float(v) = value {
                    config.median_len_jump_pct = *v;
                }
            }
            "max_len_jump_pct" => {
                if let CfgVal::Float(v) = value {
                    config.max_len_jump_pct = *v;
                }
            }
            "min_median_abs_change" => {
                if let CfgVal::Float(v) = value {
                    config.min_median_abs_change = *v;
                }
            }
            "min_max_abs_change" => {
                if let CfgVal::Float(v) = value {
                    config.min_max_abs_change = *v;
                }
            }
            "only_new" => {
                if let CfgVal::Bool(v) = value {
                    config.only_new = *v;
                }
            }
            "forbid_regex" | "ignore_columns" => {
                if let CfgVal::List(items) = value {
                    let target = if key == "forbid_regex" {
                        &mut config.forbid_regex
                    } else {
                        &mut config.ignore_columns
                    };
                    if extend_lists {
                        for item in items {
                            if !target.contains(item) {
                                target.push(item.clone());
                            }
                        }
                    } else {
                        *target = items.clone();
                    }
                }
            }
            _ => {}
        }
    }
}

/// Build a [`GuardConfig`] from config-file values and CLI overrides.
///
/// Overrides contain only options the user passed on the command line; list options
/// (`forbid_regex`, `ignore_columns`) are appended to the config-file lists.
pub fn resolve_config(
    file_values: &[(String, CfgVal)],
    overrides: &[(String, CfgVal)],
) -> GuardConfig {
    let mut config = GuardConfig::default();
    apply_patch(&mut config, file_values, true);
    if !overrides.is_empty() {
        for (key, value) in overrides {
            let is_list = LIST_KEYS.contains(&key.as_str());
            apply_patch(&mut config, &[(key.clone(), value.clone())], is_list);
        }
    }
    config
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn write_temp(name: &str, text: &str) -> String {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "csv_diff_guard_cfg_{}_{}_{}",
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

    #[test]
    fn defaults() {
        let cfg = GuardConfig::default();
        assert_eq!(cfg.id_col, None);
        assert_eq!(cfg.max_drop_pct, 5.0);
        assert_eq!(cfg.max_growth_pct, None);
        assert_eq!(cfg.max_missing_ids, 0);
        assert!(cfg.fail_on_removed_columns);
        assert!(!cfg.fail_on_added_columns);
        assert_eq!(cfg.null_increase_pp, 10.0);
        assert_eq!(cfg.median_len_jump_pct, 50.0);
        assert_eq!(cfg.max_len_jump_pct, 100.0);
        assert!(!cfg.only_new);
        assert!(cfg.forbid_regex.is_empty() && cfg.ignore_columns.is_empty());
        assert_eq!(
            cfg.to_dict().get("max_drop_pct").unwrap(),
            &JsonValue::Float(5.0)
        );
    }

    #[test]
    fn load_config_top_level_and_guard_table() {
        let top = write_temp(
            "top.toml",
            "id_col = \"record_id\"\nmax_drop_pct = 2\nforbid_regex = [\"SECRET_\"]\nonly_new = true\n",
        );
        let values = load_config_file(&top).unwrap();
        assert_eq!(
            values,
            vec![
                ("id_col".to_string(), CfgVal::Str("record_id".to_string())),
                ("max_drop_pct".to_string(), CfgVal::Float(2.0)),
                (
                    "forbid_regex".to_string(),
                    CfgVal::List(vec!["SECRET_".to_string()])
                ),
                ("only_new".to_string(), CfgVal::Bool(true)),
            ]
        );
        let table = write_temp(
            "table.toml",
            "[guard]\nid_col = \"id\"\nignore_columns = \"updated_at\"\n",
        );
        assert_eq!(
            load_config_file(&table).unwrap(),
            vec![
                ("id_col".to_string(), CfgVal::Str("id".to_string())),
                (
                    "ignore_columns".to_string(),
                    CfgVal::List(vec!["updated_at".to_string()])
                ),
            ]
        );
    }

    #[test]
    fn config_validation_errors() {
        let err = load_config_file("/nonexistent/dir/missing.toml").unwrap_err();
        assert!(err.to_string().contains("not found"), "{}", err);

        let err = load_config_file(&write_temp("bad.toml", "max_drop_pct = ")).unwrap_err();
        assert!(err.to_string().contains("invalid TOML"), "{}", err);

        let err = load_config_file(&write_temp("unknown.toml", "nope = 1\n")).unwrap_err();
        assert!(err.to_string().contains("unknown config key"), "{}", err);

        let err =
            load_config_file(&write_temp("strnum.toml", "max_drop_pct = \"5\"\n")).unwrap_err();
        assert!(err.to_string().contains("must be a number"), "{}", err);

        let err = load_config_file(&write_temp("bools.toml", "only_new = \"yes\"\n")).unwrap_err();
        assert!(err.to_string().contains("must be true/false"), "{}", err);

        let err =
            load_config_file(&write_temp("ints.toml", "max_missing_ids = 1.5\n")).unwrap_err();
        assert!(err.to_string().contains("must be an integer"), "{}", err);

        let err =
            load_config_file(&write_temp("lists.toml", "forbid_regex = [1, 2]\n")).unwrap_err();
        assert!(
            err.to_string().contains("must be a list of strings"),
            "{}",
            err
        );

        let err = load_config_file(&write_temp(
            "mixed.toml",
            "x = 1\n[guard]\nid_col = \"id\"\n",
        ))
        .unwrap_err();
        assert!(
            err.to_string().contains("unexpected top-level keys"),
            "{}",
            err
        );

        let err = load_config_file(&write_temp("gtable.toml", "guard = \"x\"\n")).unwrap_err();
        assert!(err.to_string().contains("must be a table"), "{}", err);
    }

    #[test]
    fn resolve_config_overrides_and_list_extension() {
        let file_values = vec![
            ("id_col".to_string(), CfgVal::Str("record_id".to_string())),
            ("max_drop_pct".to_string(), CfgVal::Float(2.0)),
            (
                "forbid_regex".to_string(),
                CfgVal::List(vec!["SECRET_".to_string()]),
            ),
            ("only_new".to_string(), CfgVal::Bool(true)),
        ];
        let overrides = vec![
            ("max_drop_pct".to_string(), CfgVal::Float(3.5)),
            ("only_new".to_string(), CfgVal::Bool(false)),
        ];
        let cfg = resolve_config(&file_values, &overrides);
        assert_eq!(cfg.id_col.as_deref(), Some("record_id"));
        assert_eq!(cfg.max_drop_pct, 3.5);
        assert!(!cfg.only_new);

        let overrides2 = vec![
            (
                "forbid_regex".to_string(),
                CfgVal::List(vec!["SECRET_".to_string(), r"\bTODO\b".to_string()]),
            ),
            (
                "ignore_columns".to_string(),
                CfgVal::List(vec!["x".to_string()]),
            ),
        ];
        let cfg2 = resolve_config(&file_values, &overrides2);
        assert_eq!(cfg2.forbid_regex, vec!["SECRET_", r"\bTODO\b"]);
        assert_eq!(cfg2.ignore_columns, vec!["x"]);

        assert_eq!(resolve_config(&[], &[]), GuardConfig::default());
    }
}
