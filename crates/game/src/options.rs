//! Command line and the place of the content.

use anyhow::{Context, Result, bail, ensure};
use kazakiri_data::Id;
use std::path::{Path, PathBuf};

const USAGE: &str = "usage: kazakiri [--fullscreen | --size <size>] [--no-vsync]
       kazakiri --bench [--fullscreen | --size <size>]
       kazakiri --shots <directory> [--size <size>] [--screen mission|cockpit|panel|sight|map|help|menu|problems|pause|result] [--look <right>,<up>[,<magnification>]] [--after <seconds>] [--camera <east>,<north>,<altitude>,<heading>,<pitch> | --follow <unit>]
       kazakiri --film <directory> [--after <seconds>] [--follow <unit>]
       kazakiri --tour <directory> [--size <size>]
  all of them: [--igpu] [--mission <pack:name>] [--seed <number>]
  <size>: <width>x<height>[@<scale factor>] in pixels
  --bench measures the speed, --shots takes one picture, --film checks consecutive frames for flashes, and --tour takes pictures while the automatic pilot carries out the mission";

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

impl Task {
    /// Options that have an effect on this task in addition to those that suit all.
    fn options(&self) -> &'static [&'static str] {
        match self {
            Task::Play => &["--fullscreen", "--size", "--no-vsync"],
            Task::Bench => &["--fullscreen", "--size"],
            Task::Shots(_) => &["--size", "--screen", "--look", "--after", "--camera", "--follow"],
            Task::Film(_) => &["--after", "--follow"],
            Task::Tour(_) => &["--size"],
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Task::Play => "playing",
            Task::Bench => "--bench",
            Task::Shots(_) => "--shots",
            Task::Film(_) => "--film",
            Task::Tour(_) => "--tour",
        }
    }
}

/// Part of the interface that a picture shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Scene {
    #[default]
    Mission,
    Cockpit,
    /// The cockpit with the head at the instrument panel.
    Panel,
    /// Magnified view of a ship or a vehicle.
    Sight,
    /// The large map.
    Map,
    Help,
    Menu,
    /// List of the problems in the packs.
    Problems,
    Pause,
    Result,
}

/// Width and height of the smallest window in which the displays have room.
pub const SMALLEST: [u32; 2] = [960, 540];

/// Size of the window or of pictures in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
    /// Scale factor of the interface. Without one, a window takes that of the system and a picture 1.
    pub scale: Option<f32>,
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
    /// Direction in which the pilot looks in the cockpit, in degrees to the right and up, or the place of the cursor on the large map, in kilometres from the unit to the east and north, and the magnification.
    pub look: Option<[f32; 3]>,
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
    let mut special = vec![];
    while let Some(arg) = args.next() {
        if ["--fullscreen", "--size", "--no-vsync", "--screen", "--look", "--after", "--camera", "--follow"].contains(&arg.as_str()) {
            special.push(arg.clone());
        }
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
            "--look" => {
                let numbers = value()?.split(',').map(|n| n.trim().parse::<f32>()).collect::<Result<Vec<_>, _>>().context(USAGE)?;
                o.look = Some(match numbers[..] {
                    [right, up] => [right, up, 1.0],
                    [right, up, magnification] if magnification >= 1.0 => [right, up, magnification],
                    _ => bail!(USAGE),
                });
            }
            "--screen" => {
                o.scene = match value()?.as_str() {
                    "mission" => Scene::Mission,
                    "cockpit" => Scene::Cockpit,
                    "panel" => Scene::Panel,
                    "sight" => Scene::Sight,
                    "map" => Scene::Map,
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
    if let Some(arg) = special.iter().find(|a| !o.task.options().contains(&a.as_str())) {
        bail!("{arg} has no effect on {}\n{USAGE}", o.task.name());
    }
    ensure!(o.camera.is_none() || o.follow.is_none(), "--camera and --follow exclude each other\n{USAGE}");
    ensure!(!o.fullscreen || o.size.is_none(), "--fullscreen and --size exclude each other\n{USAGE}");
    let [width, height] = SMALLEST;
    ensure!(o.task != Task::Play || o.size.is_none_or(|s| s.width >= width && s.height >= height), "a window needs at least {width}x{height} pixels, in which the displays have room\n{USAGE}");
    ensure!(o.look.is_none() || matches!(o.scene, Scene::Cockpit | Scene::Panel | Scene::Map), "--look needs --screen cockpit, --screen panel or --screen map\n{USAGE}");
    let in_menu = matches!(o.scene, Scene::Menu | Scene::Problems);
    if let Some(arg) = special.iter().find(|a| in_menu && ["--after", "--camera", "--follow"].contains(&a.as_str())) {
        bail!("{arg} has no effect on the menu\n{USAGE}");
    }
    Ok(o)
}

fn size(text: &str) -> Option<Size> {
    let (pixels, scale) = match text.split_once('@') {
        Some((pixels, scale)) => (pixels, Some(scale.parse::<f32>().ok().filter(|s| *s > 0.0 && s.is_finite())?)),
        None => (text, None),
    };
    let (width, height) = pixels.split_once('x')?;
    let size = Size { width: width.parse().ok()?, height: height.parse().ok()?, scale };
    (size.width > 0 && size.height > 0).then_some(size)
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
        assert_eq!((o.scene, o.size), (Scene::Pause, Some(Size { width: 2400, height: 1350, scale: Some(1.5) })));
        assert_eq!([parse("--shots x --screen panel --look -30,5").unwrap().look, parse("--shots x --screen cockpit --look 0,-10,2").unwrap().look], [Some([-30.0, 5.0, 1.0]), Some([0.0, -10.0, 2.0])]);
        let o = parse("--shots x --screen map --look 11.5,-4,8").unwrap();
        assert_eq!((o.scene, o.look), (Scene::Map, Some([11.5, -4.0, 8.0])));
        assert_eq!(parse("").unwrap().task, Task::Play);
        assert_eq!(parse("--size 960x540 --no-vsync").unwrap().size, Some(Size { width: 960, height: 540, scale: None }));
    }

    #[test]
    fn options_without_effect_are_refused() {
        for (line, option) in [("--after 3", "--after"), ("--screen menu", "--screen"), ("--film x --size 100x100", "--size"), ("--size 100x100 --film x", "--size"), ("--bench --no-vsync", "--no-vsync"), ("--shots x --fullscreen", "--fullscreen"), ("--tour x --follow a", "--follow"), ("--shots x --screen menu --after 2", "--after")] {
            assert!(parse(line).err().unwrap().to_string().starts_with(&format!("{option} has no effect on")), "{line}");
        }
        for line in ["--igpu --seed 3 --mission a:b --fullscreen --no-vsync", "--bench --size 800x600 --igpu", "--film x --after 2 --follow a --seed 1", "--tour x --size 800x600"] {
            assert!(parse(line).is_ok(), "{line}");
        }
    }

    #[test]
    fn mistakes_are_refused() {
        for line in ["--shot x", "--shots", "--camera 1,2", "--size 100", "--size 0x10", "--size 10x10@", "--size 10x10@0", "--size 10x10 --fullscreen", "--size 640x360", "--size 1600x500", "--bench --film x", "--shots x --screen radar", "--shots x --screen sight --look 1,2", "--shots x --follow a --camera 1,2,3,4,5", "--shots x --look 1,2", "--shots x --screen cockpit --look 1", "--shots x --screen cockpit --look 1,2,0"] {
            assert!(parse(line).is_err(), "{line}");
        }
    }
}
