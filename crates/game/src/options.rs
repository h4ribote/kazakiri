//! Command line and the place of the content.

use anyhow::{Context, Result, bail};
use kazakiri_data::{Id, Library, Problem};
use std::path::{Path, PathBuf};

const USAGE: &str = "usage: kazakiri [--igpu] [--fullscreen] [--no-vsync] [--mission <pack:name>] [--shots <directory> [--camera <east>,<north>,<altitude>,<heading>,<pitch>] [--after <seconds>]]";

#[derive(Default)]
pub struct Options {
    /// Prefers the integrated graphics processor.
    pub igpu: bool,
    pub fullscreen: bool,
    pub no_vsync: bool,
    /// Starts this mission instead of showing the menu.
    pub mission: Option<Id>,
    pub shots: Option<PathBuf>,
    /// Fixed camera of the picture: east, north and altitude in metres, heading and pitch in degrees.
    pub camera: Option<[f64; 5]>,
    /// Simulated time before the picture is taken.
    pub after: f64,
}

impl Options {
    pub fn first_mission(&self, library: &Library) -> Result<Id> {
        self.mission.clone().or_else(|| library.missions.keys().next().cloned()).context("no pack contains a mission")
    }
}

pub fn read() -> Result<Options> {
    let mut o = Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().context(USAGE);
        match arg.as_str() {
            "--igpu" => o.igpu = true,
            "--fullscreen" => o.fullscreen = true,
            "--no-vsync" => o.no_vsync = true,
            "--mission" => o.mission = Some(Id(value()?)),
            "--after" => o.after = value()?.parse().context(USAGE)?,
            "--camera" => {
                let numbers = value()?.split(',').map(|n| n.trim().parse::<f64>()).collect::<Result<Vec<_>, _>>().context(USAGE)?;
                o.camera = Some(numbers.try_into().ok().context(USAGE)?);
            }
            "--shots" => {
                let folder: PathBuf = value()?.into();
                std::fs::create_dir_all(&folder).with_context(|| folder.display().to_string())?;
                o.shots = Some(folder);
            }
            _ => bail!("unknown option {arg}\n{USAGE}"),
        }
    }
    Ok(o)
}

/// Fails with all names in the packs that refer to nothing.
pub fn check(library: &Library) -> Result<()> {
    let mut problems = library.check();
    Problem::tidy(&mut problems);
    if problems.is_empty() {
        return Ok(());
    }
    bail!("{}", problems.iter().map(Problem::to_string).collect::<Vec<_>>().join("\n"))
}

/// The folder with the packs, next to the program or in the working directory.
pub fn packs() -> Result<PathBuf> {
    let program = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    let places: Vec<PathBuf> = program.into_iter().chain(std::env::current_dir()).map(|p| p.join("packs")).collect();
    places.iter().find(|p| p.join("std").is_dir()).cloned().with_context(|| format!("the packs directory is missing; looked for {places:?}"))
}
