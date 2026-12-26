//! Command line of the checking tool.

use anyhow::{Context, Result};
use kazakiri_check::chart;
use kazakiri_data::quantity::Point;
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: kazakiri-check [<packs directory>]
       kazakiri-check [<packs directory>] --map <map> <file.png>
       kazakiri-check [<packs directory>] --map <map> <east> <north>
       kazakiri-check --schemas <directory>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if let ["--schemas", folder] = args.as_slice() {
        return finish(kazakiri_check::write_schemas(Path::new(folder)));
    }
    let (packs, task) = match args.as_slice() {
        [packs, task @ ..] if !packs.starts_with('-') => (Path::new(packs), task),
        task => (Path::new("packs"), task),
    };
    match task {
        [] => check(packs),
        ["--map", map, file] if file.to_lowercase().ends_with(".png") => finish(draw(packs, map, Path::new(file))),
        ["--map", map, east, north] => finish(point(east, north).and_then(|at| chart::height(packs, map, at)).map(|text| println!("{text}"))),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn finish(result: Result<()>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// Reads a position as it is written in packs: metres, or lengths with units.
fn point(east: &str, north: &str) -> Result<Point> {
    let side = |text: &str| text.parse::<f64>().map_or_else(|_| text.into(), serde_json::Value::from);
    serde_json::from_value([east, north].map(side).to_vec().into()).with_context(|| format!("[{east}, {north}]"))
}

fn draw(packs: &Path, map: &str, file: &Path) -> Result<()> {
    chart::draw(packs, map, file)?.iter().for_each(|note| println!("{note}"));
    println!("{}", file.display());
    Ok(())
}

fn check(packs: &Path) -> ExitCode {
    let report = kazakiri_check::check(packs);
    for problem in &report.problems {
        println!("{problem}");
    }
    println!("{}", report.summary);
    if report.problems.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
