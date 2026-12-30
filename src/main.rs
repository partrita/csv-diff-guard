use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = csv_diff_guard::cli::run(&args);
    ExitCode::from(code as u8)
}
