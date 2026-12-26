//! Command line of the checking tool.

use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: kazakiri-check [<packs directory>]\n       kazakiri-check --schemas <directory>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        [] => check(Path::new("packs")),
        ["--schemas", folder] => match kazakiri_check::write_schemas(Path::new(folder)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("error: {e:#}");
                ExitCode::FAILURE
            }
        },
        [packs] if !packs.starts_with('-') => check(Path::new(packs)),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn check(packs: &Path) -> ExitCode {
    let report = kazakiri_check::check(packs);
    for problem in &report.problems {
        println!("{problem}");
    }
    println!("{}", report.summary);
    if report.problems.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
