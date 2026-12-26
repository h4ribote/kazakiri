//! Command line and the place of the content.

use anyhow::{Context, Result, bail, ensure};
use kazakiri_data::Id;
use std::path::{Path, PathBuf};

const USAGE: &str = "usage: kazakiri [--igpu] [--fullscreen] [--no-vsync] [--mission <pack:name>] [--seed <number>] [--bench | --shots <directory> | --film <directory> | --tour <directory>]
  --shots takes one picture: [--after <seconds>] [--camera <east>,<north>,<altitude>,<heading>,<pitch> | --follow <unit>] [--screen mission|cockpit|help|menu|problems|pause|result]
  --film checks consecutive frames for flashes: [--after <seconds>] [--follow <unit>]
  --tour lets the automatic pilot fly the mission and takes pictures of what happens
  pictures: [--size <width>x<height>[@<scale factor>]]";

/// Folder of the pack that must exist and whose missions are listed without its name.
pub const STANDARD_PACK: &str = "std";

/// What the program does instead of letting a human play.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Task {
    #[default]
    Play,
    Bench,
    Shots(PathBuf),
    Film(PathBuf),
    Tour(PathBuf),
}

/// Part of the interface that a picture shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Scene {
    #[default]
    Mission,
    Cockpit,
    Help,
    Menu,
    /// List of the problems in the packs.
    Problems,
    Pause,
    Result,
}

/// Size of pictures in pixels with the scale factor of the interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
}

#[derive(Default)]
pub struct Options {
    /// Prefers the integrated graphics processor.
    pub igpu: bool,
    pub fullscreen: bool,
    pub no_vsync: bool,
    /// Starts this mission instead of showing the menu.
    pub mission: Option<Id>,
    /// Start of the random numbers. Equal seeds give equal scripted missions.
    pub seed: Option<u64>,
    pub task: Task,
    /// Fixed camera of the picture: east, north and altitude in metres, heading and pitch in degrees.
    pub camera: Option<[f64; 5]>,
    /// Unit that the camera stays near, by its name in the mission.
    pub follow: Option<String>,
    /// Simulated time before the first picture is taken.
    pub after: f64,
    pub scene: Scene,
    pub size: Option<Size>,
}

impl Options {
    pub fn headless(&self) -> bool {
        matches!(self.task, Task::Shots(_) | Task::Film(_) | Task::Tour(_))
    }
}

pub fn read(mut args: impl Iterator<Item = String>) -> Result<Options> {
    let mut o = Options::default();
    while let Some(arg) = args.next() {
        let mut value = || args.next().context(USAGE);
        match arg.as_str() {
            "--igpu" => o.igpu = true,
            "--fullscreen" => o.fullscreen = true,
            "--no-vsync" => o.no_vsync = true,
            "--mission" => o.mission = Some(Id(value()?)),
            "--seed" => o.seed = Some(value()?.parse().context(USAGE)?),
            "--after" => o.after = value()?.parse().context(USAGE)?,
            "--follow" => o.follow = Some(value()?),
            "--camera" => {
                let numbers = value()?.split(',').map(|n| n.trim().parse::<f64>()).collect::<Result<Vec<_>, _>>().context(USAGE)?;
                o.camera = Some(numbers.try_into().ok().context(USAGE)?);
            }
            "--screen" => {
                o.scene = match value()?.as_str() {
                    "mission" => Scene::Mission,
                    "cockpit" => Scene::Cockpit,
                    "help" => Scene::Help,
                    "menu" => Scene::Menu,
                    "problems" => Scene::Problems,
                    "pause" => Scene::Pause,
                    "result" => Scene::Result,
                    other => bail!("unknown screen {other}\n{USAGE}"),
                }
            }
            "--size" => o.size = Some(size(&value()?).context(USAGE)?),
            "--bench" | "--shots" | "--film" | "--tour" => {
                ensure!(o.task == Task::Play, "{arg} cannot be combined with another task\n{USAGE}");
                o.task = match arg.as_str() {
                    "--bench" => Task::Bench,
                    "--shots" => Task::Shots(value()?.into()),
                    "--film" => Task::Film(value()?.into()),
                    _ => Task::Tour(value()?.into()),
                };
            }
            _ => bail!("unknown option {arg}\n{USAGE}"),
        }
    }
    ensure!(o.camera.is_none() || o.follow.is_none(), "--camera and --follow exclude each other\n{USAGE}");
    Ok(o)
}

fn size(text: &str) -> Option<Size> {
    let (pixels, scale) = text.split_once('@').unwrap_or((text, "1"));
    let (width, height) = pixels.split_once('x')?;
    let size = Size { width: width.parse().ok()?, height: height.parse().ok()?, scale: scale.parse().ok()? };
    (size.width > 0 && size.height > 0 && size.scale > 0.0).then_some(size)
}

/// The folder with the packs, next to the program or in the working directory.
pub fn packs() -> Result<PathBuf> {
    let program = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    let places: Vec<PathBuf> = program.into_iter().chain(std::env::current_dir()).map(|p| p.join("packs")).collect();
    places.iter().find(|p| p.join(STANDARD_PACK).is_dir()).cloned().with_context(|| format!("the packs directory is missing; looked for {places:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Options> {
        read(line.split_whitespace().map(str::to_string))
    }

    #[test]
    fn options_are_understood() {
        let o = parse("--mission a:b --shots out --camera 1,-2,300,90,-5 --after 2.5 --screen pause --size 2400x1350@1.5").unwrap();
        assert_eq!((o.mission, o.task, o.camera, o.after), (Some(Id("a:b".into())), Task::Shots("out".into()), Some([1.0, -2.0, 300.0, 90.0, -5.0]), 2.5));
        assert_eq!((o.scene, o.size), (Scene::Pause, Some(Size { width: 2400, height: 1350, scale: 1.5 })));
        assert_eq!(parse("").unwrap().task, Task::Play);
    }

    #[test]
    fn mistakes_are_refused() {
        for line in ["--shot x", "--shots", "--camera 1,2", "--size 100", "--size 0x10", "--bench --film x", "--shots x --screen map", "--shots x --follow a --camera 1,2,3,4,5"] {
            assert!(parse(line).is_err(), "{line}");
        }
    }
}
