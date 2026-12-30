//! Built-in "suspicious token" patterns and user-supplied regex compilation.

use regex::Regex;

use crate::json::py_repr_str;
use crate::loader::GuardError;

/// One token/regex pattern to scan for.
#[derive(Debug)]
pub struct PatternSpec {
    pub name: String,
    /// The pattern source shown in reports (without inline `(?i)` flags).
    pub pattern: String,
    pub regex: Regex,
    pub builtin: bool,
}

/// (name, display pattern source, regex source, flags) — names are stable and shown in reports.
const BUILTIN_DEFINITIONS: [(&str, &str, &str); 10] = [
    ("python-repr-call", r"StringElement\(", r"StringElement\("),
    ("html-tag", r"<html\b", r"(?i)<html\b"),
    ("script-tag", r"<script\b", r"(?i)<script\b"),
    (
        "object-repr",
        r"<[^<>\n]{0,80}object at 0x[0-9a-fA-F]+>",
        r"<[^<>\n]{0,80}object at 0x[0-9a-fA-F]+>",
    ),
    ("replacement-char", "\u{fffd}", "\u{fffd}"),
    ("python-none", r"\bNone\b", r"\bNone\b"),
    ("nan", r"\bnan\b", r"(?i)\bnan\b"),
    ("undefined", r"\bundefined\b", r"(?i)\bundefined\b"),
    (
        "excel-error",
        r"#(?:REF!|VALUE!|DIV/0!|N/A)",
        r"(?i)#(?:REF!|VALUE!|DIV/0!|N/A)",
    ),
    (
        "python-traceback",
        r"Traceback \(most recent call last\)",
        r"Traceback \(most recent call last\)",
    ),
];

/// Return the default suspicious-token patterns.
pub fn builtin_patterns() -> Vec<PatternSpec> {
    BUILTIN_DEFINITIONS
        .iter()
        .map(|(name, display, regex)| PatternSpec {
            name: name.to_string(),
            pattern: display.to_string(),
            regex: Regex::new(regex).expect("builtin pattern regex"),
            builtin: true,
        })
        .collect()
}

/// Compile `--forbid-regex` / config patterns; raise GuardError on a bad regex.
pub fn compile_user_patterns(patterns: &[String]) -> Result<Vec<PatternSpec>, GuardError> {
    let mut specs = Vec::with_capacity(patterns.len());
    for (index, source) in patterns.iter().enumerate() {
        let number = index + 1;
        if source.is_empty() {
            return Err(GuardError::new(format!(
                "forbid_regex #{} is empty",
                number
            )));
        }
        let compiled = Regex::new(source).map_err(|err| {
            GuardError::new(format!(
                "invalid forbid_regex {}: {}",
                py_repr_str(source),
                err
            ))
        })?;
        specs.push(PatternSpec {
            name: format!("custom:#{}", number),
            pattern: source.clone(),
            regex: compiled,
            builtin: false,
        });
    }
    Ok(specs)
}

/// Built-in patterns followed by compiled user patterns.
pub fn all_patterns(user_patterns: &[String]) -> Result<Vec<PatternSpec>, GuardError> {
    let mut specs = builtin_patterns();
    specs.extend(compile_user_patterns(user_patterns)?);
    Ok(specs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_count_and_names() {
        let specs = builtin_patterns();
        assert_eq!(specs.len(), 10);
        let names: Vec<&str> = specs.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "python-repr-call",
                "html-tag",
                "script-tag",
                "object-repr",
                "replacement-char",
                "python-none",
                "nan",
                "undefined",
                "excel-error",
                "python-traceback",
            ]
        );
        assert!(specs.iter().all(|s| s.builtin));
    }

    #[test]
    fn user_patterns_are_named_and_prefixed() {
        let specs =
            all_patterns(&[r"SECRET_[A-Z0-9]+".to_string(), r"\bTODO\b".to_string()]).unwrap();
        assert_eq!(specs.len(), 12);
        assert_eq!(specs[10].name, "custom:#1");
        assert!(!specs[10].builtin);
        assert_eq!(specs[10].pattern, r"SECRET_[A-Z0-9]+");
        assert_eq!(specs[11].name, "custom:#2");
    }

    #[test]
    fn bad_user_patterns_error() {
        assert!(compile_user_patterns(&["(unclosed".to_string()]).is_err());
        let err = compile_user_patterns(&["".to_string()]).unwrap_err();
        assert!(err.to_string().contains("forbid_regex #1 is empty"));
        let err = compile_user_patterns(&["(unclosed".to_string()]).unwrap_err();
        assert!(err.to_string().contains("invalid forbid_regex"));
    }
}
