//! Command line interface for csv-diff-guard (argparse-compatible flags and exit codes).

use std::io::{IsTerminal, Write};
use std::path::Path;

use crate::checks::{build_report, report_exit_code};
use crate::config::{load_config_file, resolve_config, CfgVal};
use crate::json::py_repr_str;
use crate::loader::{load_dataset, GuardError};
use crate::patterns::all_patterns;
use crate::render::render_report;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const HELP: &str = include_str!("help.txt");
const FORMAT_CHOICES: [&str; 3] = ["text", "json", "markdown"];

struct CliOptions {
    before: String,
    after: String,
    config: Option<String>,
    overrides: Vec<(String, CfgVal)>,
    format: String,
    output: Option<String>,
    quiet: bool,
    no_color: bool,
}

enum Action {
    Run(CliOptions),
    PrintHelp,
    Version,
}

struct ParseError {
    message: String,
}

fn usage() -> &'static str {
    HELP.split("\n\n").next().unwrap_or("")
}

fn parse_float(option: &str, value: &str) -> Result<f64, ParseError> {
    let trimmed = value.trim();
    let lower = trimmed.to_lowercase();
    let special = match lower.as_str() {
        "inf" | "+inf" | "infinity" | "+infinity" => Some(f64::INFINITY),
        "-inf" | "-infinity" => Some(f64::NEG_INFINITY),
        "nan" | "+nan" | "-nan" => Some(f64::NAN),
        _ => None,
    };
    if let Some(v) = special {
        return Ok(v);
    }
    let cleaned: String = trimmed.chars().filter(|c| *c != '_').collect();
    match cleaned.parse::<f64>() {
        Ok(v) => Ok(v),
        Err(_) => Err(ParseError {
            message: format!("argument {}: invalid float value: '{}'", option, value),
        }),
    }
}

fn parse_int(option: &str, value: &str) -> Result<i64, ParseError> {
    let trimmed = value.trim();
    let cleaned: String = trimmed.chars().filter(|c| *c != '_').collect();
    let valid_chars = cleaned
        .strip_prefix(['+', '-'])
        .unwrap_or(&cleaned)
        .chars()
        .all(|c| c.is_ascii_digit());
    if valid_chars && !cleaned.is_empty() {
        if let Ok(v) = cleaned.parse::<i64>() {
            return Ok(v);
        }
    }
    Err(ParseError {
        message: format!("argument {}: invalid int value: '{}'", option, value),
    })
}

fn split_option(arg: &str) -> (&str, Option<&str>) {
    match arg.split_once('=') {
        Some((name, value)) => (name, Some(value)),
        None => (arg, None),
    }
}

struct Parser {
    args: Vec<String>,
    index: usize,
}

impl Parser {
    fn new(args: &[String]) -> Self {
        Parser {
            args: args.to_vec(),
            index: 0,
        }
    }

    fn take_value(&mut self, option: &str, inline: Option<&str>) -> Result<String, ParseError> {
        if let Some(value) = inline {
            return Ok(value.to_string());
        }
        if self.index + 1 < self.args.len() {
            self.index += 1;
            Ok(self.args[self.index].clone())
        } else {
            Err(ParseError {
                message: format!("argument {}: expected one argument", option),
            })
        }
    }

    fn flag(inline: Option<&str>, option: &str) -> Result<(), ParseError> {
        if let Some(value) = inline {
            return Err(ParseError {
                message: format!("argument {}: ignored explicit argument '{}'", option, value),
            });
        }
        Ok(())
    }

    fn parse(&mut self) -> Result<Action, ParseError> {
        let mut positionals: Vec<String> = Vec::new();
        let mut extras: Vec<String> = Vec::new();
        let mut config: Option<String> = None;
        let mut overrides: Vec<(String, CfgVal)> = Vec::new();
        let mut forbid: Vec<String> = Vec::new();
        let mut ignore: Vec<String> = Vec::new();
        let mut format: Option<String> = None;
        let mut output: Option<String> = None;
        let mut quiet = false;
        let mut no_color = false;
        let mut only_positional = false;

        while self.index < self.args.len() {
            let arg = self.args[self.index].clone();
            if only_positional {
                positionals.push(arg);
                self.index += 1;
                continue;
            }
            if arg == "--" {
                only_positional = true;
                self.index += 1;
                continue;
            }
            if arg == "-h" || arg == "--help" {
                return Ok(Action::PrintHelp);
            }
            if arg == "--version" {
                return Ok(Action::Version);
            }
            if arg.starts_with("--") {
                let (name, inline) = split_option(&arg);
                match name {
                    "--config" => {
                        config = Some(self.take_value("--config", inline)?);
                    }
                    "--id-col" => {
                        let value = self.take_value("--id-col", inline)?;
                        overrides.push(("id_col".to_string(), CfgVal::Str(value)));
                    }
                    "--max-drop-pct" => {
                        let value = self.take_value("--max-drop-pct", inline)?;
                        overrides.push((
                            "max_drop_pct".to_string(),
                            CfgVal::Float(parse_float("--max-drop-pct", &value)?),
                        ));
                    }
                    "--max-growth-pct" => {
                        let value = self.take_value("--max-growth-pct", inline)?;
                        overrides.push((
                            "max_growth_pct".to_string(),
                            CfgVal::Float(parse_float("--max-growth-pct", &value)?),
                        ));
                    }
                    "--max-missing-ids" => {
                        let value = self.take_value("--max-missing-ids", inline)?;
                        overrides.push((
                            "max_missing_ids".to_string(),
                            CfgVal::Int(parse_int("--max-missing-ids", &value)?),
                        ));
                    }
                    "--fail-on-removed-columns" => {
                        Self::flag(inline, "--fail-on-removed-columns")?;
                        overrides.push(("fail_on_removed_columns".to_string(), CfgVal::Bool(true)));
                    }
                    "--no-fail-on-removed-columns" => {
                        Self::flag(inline, "--no-fail-on-removed-columns")?;
                        overrides
                            .push(("fail_on_removed_columns".to_string(), CfgVal::Bool(false)));
                    }
                    "--fail-on-added-columns" => {
                        Self::flag(inline, "--fail-on-added-columns")?;
                        overrides.push(("fail_on_added_columns".to_string(), CfgVal::Bool(true)));
                    }
                    "--no-fail-on-added-columns" => {
                        Self::flag(inline, "--no-fail-on-added-columns")?;
                        overrides.push(("fail_on_added_columns".to_string(), CfgVal::Bool(false)));
                    }
                    "--null-increase-pp" => {
                        let value = self.take_value("--null-increase-pp", inline)?;
                        overrides.push((
                            "null_increase_pp".to_string(),
                            CfgVal::Float(parse_float("--null-increase-pp", &value)?),
                        ));
                    }
                    "--median-len-jump-pct" => {
                        let value = self.take_value("--median-len-jump-pct", inline)?;
                        overrides.push((
                            "median_len_jump_pct".to_string(),
                            CfgVal::Float(parse_float("--median-len-jump-pct", &value)?),
                        ));
                    }
                    "--max-len-jump-pct" => {
                        let value = self.take_value("--max-len-jump-pct", inline)?;
                        overrides.push((
                            "max_len_jump_pct".to_string(),
                            CfgVal::Float(parse_float("--max-len-jump-pct", &value)?),
                        ));
                    }
                    "--min-median-abs-change" => {
                        let value = self.take_value("--min-median-abs-change", inline)?;
                        overrides.push((
                            "min_median_abs_change".to_string(),
                            CfgVal::Float(parse_float("--min-median-abs-change", &value)?),
                        ));
                    }
                    "--min-max-abs-change" => {
                        let value = self.take_value("--min-max-abs-change", inline)?;
                        overrides.push((
                            "min_max_abs_change".to_string(),
                            CfgVal::Float(parse_float("--min-max-abs-change", &value)?),
                        ));
                    }
                    "--only-new" => {
                        Self::flag(inline, "--only-new")?;
                        overrides.push(("only_new".to_string(), CfgVal::Bool(true)));
                    }
                    "--no-only-new" => {
                        Self::flag(inline, "--no-only-new")?;
                        overrides.push(("only_new".to_string(), CfgVal::Bool(false)));
                    }
                    "--forbid-regex" => {
                        forbid.push(self.take_value("--forbid-regex", inline)?);
                    }
                    "--ignore-column" => {
                        ignore.push(self.take_value("--ignore-column", inline)?);
                    }
                    "--format" => {
                        let value = self.take_value("--format", inline)?;
                        if !FORMAT_CHOICES.contains(&value.as_str()) {
                            return Err(ParseError {
                                message: format!(
                                    "argument --format: invalid choice: '{}' (choose from {})",
                                    value,
                                    FORMAT_CHOICES.join(", ")
                                ),
                            });
                        }
                        format = Some(value);
                    }
                    "--output" => {
                        output = Some(self.take_value("--output", inline)?);
                    }
                    "--quiet" => {
                        Self::flag(inline, "--quiet")?;
                        quiet = true;
                    }
                    "--no-color" => {
                        Self::flag(inline, "--no-color")?;
                        no_color = true;
                    }
                    _ => extras.push(arg.clone()),
                }
                self.index += 1;
                continue;
            }
            if arg.starts_with('-') && arg.len() > 1 {
                extras.push(arg);
                self.index += 1;
                continue;
            }
            positionals.push(arg);
            self.index += 1;
        }

        if positionals.len() < 2 {
            let mut missing: Vec<&str> = Vec::new();
            if positionals.is_empty() {
                missing.push("before");
            }
            missing.push("after");
            return Err(ParseError {
                message: format!(
                    "the following arguments are required: {}",
                    missing.join(", ")
                ),
            });
        }
        let before = positionals[0].clone();
        let after = positionals[1].clone();
        if positionals.len() > 2 {
            extras.extend(positionals[2..].iter().cloned());
        }
        if !extras.is_empty() {
            return Err(ParseError {
                message: format!("unrecognized arguments: {}", extras.join(" ")),
            });
        }
        if !forbid.is_empty() {
            overrides.push(("forbid_regex".to_string(), CfgVal::List(forbid)));
        }
        if !ignore.is_empty() {
            overrides.push(("ignore_columns".to_string(), CfgVal::List(ignore)));
        }
        Ok(Action::Run(CliOptions {
            before,
            after,
            config,
            overrides,
            format: format.unwrap_or_else(|| "text".to_string()),
            output,
            quiet,
            no_color,
        }))
    }
}

fn io_message(err: &std::io::Error, path: &str) -> String {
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

fn color_enabled(opts: &CliOptions) -> bool {
    if opts.no_color || opts.format != "text" {
        return false;
    }
    if std::env::var_os("NO_COLOR").is_some() {
        return false;
    }
    std::io::stdout().is_terminal()
}

fn execute(opts: CliOptions) -> i32 {
    let report = (|| -> Result<_, GuardError> {
        let file_values = match &opts.config {
            Some(path) => load_config_file(path)?,
            None => Vec::new(),
        };
        let cfg = resolve_config(&file_values, &opts.overrides);
        let patterns = all_patterns(&cfg.forbid_regex)?;
        let before = load_dataset(&opts.before)?;
        let after = load_dataset(&opts.after)?;
        build_report(&before, &after, &cfg, VERSION, Some(&patterns))
    })();
    let report = match report {
        Ok(report) => report,
        Err(err) => {
            eprintln!("csv-diff-guard: error: {}", err);
            return 2;
        }
    };

    if let Some(output) = &opts.output {
        let target = Path::new(output);
        if let Some(parent) = target.parent() {
            let parent_text = parent.to_string_lossy();
            if !parent_text.is_empty() && parent_text != "." {
                if let Err(err) = std::fs::create_dir_all(parent) {
                    eprintln!(
                        "csv-diff-guard: error: cannot write output: {}",
                        io_message(&err, &parent_text)
                    );
                    return 2;
                }
            }
        }
        if let Err(err) = std::fs::write(target, render_report(&report, &opts.format, false)) {
            eprintln!(
                "csv-diff-guard: error: cannot write output: {}",
                io_message(&err, output)
            );
            return 2;
        }
    }
    if !opts.quiet {
        let text = render_report(&report, &opts.format, color_enabled(&opts));
        let stdout = std::io::stdout();
        let mut handle = stdout.lock();
        if let Err(err) = handle
            .write_all(text.as_bytes())
            .and_then(|_| handle.flush())
        {
            eprintln!("csv-diff-guard: error: cannot write output: {}", err);
            return 2;
        }
    }
    report_exit_code(&report)
}

/// Entry point used by `main` and the integration tests.
pub fn run(args: &[String]) -> i32 {
    let mut parser = Parser::new(args);
    match parser.parse() {
        Ok(Action::PrintHelp) => {
            print!("{}", HELP);
            let _ = std::io::stdout().flush();
            0
        }
        Ok(Action::Version) => {
            println!("csv-diff-guard {}", VERSION);
            0
        }
        Ok(Action::Run(opts)) => execute(opts),
        Err(err) => {
            eprintln!("{}", usage());
            eprintln!("csv-diff-guard: error: {}", err.message);
            2
        }
    }
}
