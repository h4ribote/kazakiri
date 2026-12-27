//! Measurement of the speed of the display: flights with growing numbers of units, the largest town of all maps, and the bottom of the sea.

use super::Calm;
use super::scenario::{self, CROWDS};
use crate::hud::Show;
use crate::place::{Phase, Screen, Stage};
use crate::scenery::Pending;
use crate::session::{Chosen, Scripted, tick};
use crate::view::{Subject, View};
use bevy::prelude::*;
use bevy::render::renderer::RenderAdapterInfo;
use bevy::window::PrimaryWindow;
use kazakiri_data::Id;
use kazakiri_sim::glam::{DQuat, DVec3};

const PHASE_SECONDS: f64 = 14.0;
/// Time at the beginning of every phase that does not count.
const WARM_UP: f64 = 1.0;

/// What one phase shows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sight {
    /// The built-in mission by its place among the crowds, and whether it is seen from the cockpit.
    Flight { crowd: usize, inside: bool },
    /// All around from a height in metres above a crossing in the town, looking down by an angle in degrees.
    Town { height: f64, down: f64 },
    /// The same above the bottom of shallow water.
    Bottom { height: f64, down: f64 },
}

const SIGHTS: [Sight; 7] = [
    Sight::Flight { crowd: 0, inside: false },
    Sight::Flight { crowd: 0, inside: true },
    Sight::Flight { crowd: 1, inside: false },
    Sight::Flight { crowd: 2, inside: false },
    Sight::Town { height: 2.0, down: 0.0 },
    Sight::Town { height: 150.0, down: 15.0 },
    Sight::Bottom { height: 12.0, down: 5.0 },
];

impl Sight {
    fn mission(self) -> Id {
        match self {
            Sight::Flight { crowd, .. } => scenario::id(crowd),
            Sight::Town { .. } => scenario::town(),
            Sight::Bottom { .. } => scenario::id(0),
        }
    }

    /// Place, height above it and angle downward of a camera that turns around while it stands still.
    fn stand(self, places: Places) -> Option<(Option<DVec3>, f64, f64)> {
        match self {
            Sight::Flight { .. } => None,
            Sight::Town { height, down } => Some((places.town, height, down)),
            Sight::Bottom { height, down } => Some((places.bottom, height, down)),
        }
    }

    fn title(self) -> String {
        match self {
            Sight::Flight { crowd, inside } => {
                let (count, hostile) = CROWDS[crowd];
                format!("{:>2} in the air{}{}", count + 1, if hostile { ", fighting" } else { "" }, if inside { ", cockpit" } else { "" })
            }
            Sight::Town { height, .. } => format!("town from {height:.0} m"),
            Sight::Bottom { .. } => "bottom of the sea".into(),
        }
    }
}

/// Where the camera stands still. What has no place is left out.
#[derive(Clone, Copy)]
pub struct Places {
    /// Crossing in the mission `scenario::town`.
    pub town: Option<DVec3>,
    /// Place on the bottom of the sea on the map of the flights.
    pub bottom: Option<DVec3>,
}

#[derive(Resource)]
struct Bench {
    places: Places,
    /// What is still to be shown, the present one first.
    sights: Vec<Sight>,
    time: f64,
    calm: Calm,
    frames: Vec<f32>,
    report: String,
}

/// Shows the built-in missions one after the other and writes the frame times to `bench.txt`.
pub struct BenchPlugin(pub Places);

impl Plugin for BenchPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Scripted).insert_resource(Show { details: true, ..default() });
        app.insert_resource(Bench { places: self.0, sights: sights(self.0), time: 0.0, calm: default(), frames: vec![], report: String::new() });
        app.add_systems(Update, run.in_set(Stage::Simulate).run_if(in_state(Phase::Running)));
    }
}

fn sights(places: Places) -> Vec<Sight> {
    SIGHTS.into_iter().filter(|s| s.stand(places).is_none_or(|(at, ..)| at.is_some())).collect()
}

/// Places the camera of a phase, which turns once around where it stands still.
fn look(view: &mut View, sight: Sight, places: Places, time: f64) {
    view.cockpit = sight == Sight::Flight { crowd: 0, inside: true };
    view.subject = match sight.stand(places) {
        Some((Some(at), height, down)) => {
            let turn = DQuat::from_rotation_y(-std::f64::consts::TAU * time / PHASE_SECONDS) * DQuat::from_rotation_x(-down.to_radians());
            Subject::Place { eye: at + DVec3::Y * height, turn }
        }
        _ => Subject::Player,
    };
}

fn run(world: &mut World) {
    let dt = world.resource::<Time<Real>>().delta_secs_f64();
    let pending = world.resource::<Pending>().0;
    let mut bench = world.resource_mut::<Bench>();
    // Nothing is left to measure in the frame in which the program ends.
    let Some(&sight) = bench.sights.first() else { return };
    // Where the camera stands still, the measurement begins when everything there is drawn.
    let ready = bench.time > 0.0 || sight.stand(bench.places).is_none() || bench.calm.lasts(&Pending(pending), 30);
    if ready {
        bench.time += dt;
    }
    if bench.time > WARM_UP {
        bench.frames.push(dt as f32 * 1000.0);
    }
    let (places, time) = (bench.places, bench.time);
    look(&mut world.resource_mut::<View>(), sight, places, time);
    scenario::steer(world);
    tick(world, dt);
    if time < PHASE_SECONDS {
        return;
    }
    let mut bench = world.resource_mut::<Bench>();
    let line = summary(&sight.title(), std::mem::take(&mut bench.frames));
    bench.report += &line;
    bench.sights.remove(0);
    (bench.time, bench.calm) = (0.0, default());
    if let Some(next) = bench.sights.first().map(|s| s.mission()) {
        world.resource_mut::<Chosen>().0 = next;
        world.resource_mut::<NextState<Screen>>().set(Screen::Mission);
        world.resource_mut::<NextState<Phase>>().set(Phase::Loading);
        return;
    }
    let size = world.query_filtered::<&Window, With<PrimaryWindow>>().single(world).map_or(UVec2::ZERO, |w| w.physical_size());
    let adapter = world.resource::<RenderAdapterInfo>();
    let report = format!("adapter: {} ({:?}, {:?})\nwindow: {} x {}\n{}", adapter.name, adapter.device_type, adapter.backend, size.x, size.y, world.resource::<Bench>().report);
    println!("{report}");
    if let Err(e) = std::fs::write("bench.txt", &report) {
        eprintln!("error: bench.txt could not be written: {e}");
    }
    world.write_message(AppExit::Success);
}

fn summary(name: &str, mut frames: Vec<f32>) -> String {
    frames.sort_by(f32::total_cmp);
    let share = |k: f32| frames.get((frames.len().saturating_sub(1) as f32 * k) as usize).copied().unwrap_or(0.0);
    let (middle, slow) = (share(0.5), share(0.99));
    format!("{name:<24} median {middle:6.2} ms ({:5.0} fps)   slowest 1 % {slow:6.2} ms ({:5.0} fps)\n", 1000.0 / middle, 1000.0 / slow)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_crowd_is_measured_and_the_cockpit_once() {
        assert!((0..CROWDS.len()).all(|crowd| SIGHTS.contains(&Sight::Flight { crowd, inside: false })));
        assert_eq!(SIGHTS.iter().filter(|s| matches!(s, Sight::Flight { inside: true, .. })).count(), 1);
        assert_eq!(SIGHTS[0].mission(), scenario::id(0), "the program starts with the first mission");
        let place = Some(DVec3::ZERO);
        assert_eq!(sights(Places { town: place, bottom: place }), SIGHTS);
        assert_eq!(sights(Places { town: None, bottom: place }).len(), 5);
        assert!(sights(Places { town: None, bottom: None }).iter().all(|s| matches!(s, Sight::Flight { .. })));
    }

    #[test]
    fn the_camera_turns_once_around_above_the_crossing() {
        let (mut view, crossing) = (View::default(), DVec3::new(100.0, 5.0, -200.0));
        let places = Places { town: Some(crossing), bottom: None };
        let mut ahead = |time: f64| {
            look(&mut view, Sight::Town { height: 2.0, down: 0.0 }, places, time);
            let Subject::Place { eye, turn } = view.subject else { panic!("the camera follows a unit") };
            assert_eq!(eye, crossing + DVec3::Y * 2.0);
            turn * DVec3::NEG_Z
        };
        assert!(ahead(0.0).distance(DVec3::NEG_Z) < 1e-9 && ahead(PHASE_SECONDS / 4.0).distance(DVec3::X) < 1e-9 && ahead(PHASE_SECONDS).distance(DVec3::NEG_Z) < 1e-9);
        look(&mut view, SIGHTS[1], places, 3.0);
        assert!(view.cockpit && view.subject == Subject::Player);
    }

    #[test]
    fn summary_separates_typical_and_slow_frames() {
        let mut frames = vec![10.0; 97];
        frames.extend([50.0; 3]);
        let line = summary("test", frames);
        assert!(line.contains("median  10.00 ms (  100 fps)") && line.contains("1 %  50.00 ms (   20 fps)"), "{line}");
    }
}
