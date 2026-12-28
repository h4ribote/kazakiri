//! Command line of the checking tool.

use anyhow::{Context, Result, ensure};
use kazakiri_check::anatomy;
use kazakiri_check::chart::{self, View};
use kazakiri_data::quantity::Point;
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: kazakiri-check [<packs directory>]
       kazakiri-check [<packs directory>] --map <map> <file.png> [<east> <north> <width>]
       kazakiri-check [<packs directory>] --map <map> <east> <north>
       kazakiri-check [<packs directory>] --beaches <map> <ship> [<cargo> ...]
       kazakiri-check [<packs directory>] --model <model>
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
        ["--map", map, file] if is_picture(file) => finish(draw(packs, map, Path::new(file), None)),
        ["--map", map, file, east, north, width] if is_picture(file) => finish(view(east, north, width).and_then(|view| draw(packs, map, Path::new(file), Some(view)))),
        ["--map", map, east, north] => finish(point(east, north).and_then(|at| chart::height(packs, map, at)).map(|text| println!("{text}"))),
        ["--beaches", map, ship, cargo @ ..] => finish(chart::beaches(packs, map, ship, cargo).map(|lines| lines.iter().for_each(|line| println!("{line}")))),
        ["--model", model] => finish(anatomy::describe(packs, model).map(|lines| lines.iter().for_each(|line| println!("{line}")))),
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

fn is_picture(file: &str) -> bool {
    file.to_lowercase().ends_with(".png")
}

/// Reads the middle and the width of a part of a map.
fn view(east: &str, north: &str, width: &str) -> Result<View> {
    let width = point(width, "0")?.east;
    ensure!(width > 0.0, "the width of the picture must be above 0m, found {width}m");
    Ok(View { center: point(east, north)?, half: width / 2.0 })
}

fn draw(packs: &Path, map: &str, file: &Path, view: Option<View>) -> Result<()> {
    chart::draw(packs, map, file, view)?.iter().for_each(|note| println!("{note}"));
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
