//! Measurement of the speed of the display with growing numbers of units.

use super::scenario::{self, CROWDS};
use crate::hud::Show;
use crate::place::{Phase, Screen, Stage};
use crate::session::{Chosen, Scripted, tick};
use crate::view::View;
use bevy::prelude::*;
use bevy::render::renderer::RenderAdapterInfo;
use bevy::window::PrimaryWindow;

const PHASE_SECONDS: f64 = 14.0;
/// Time at the beginning of every phase that does not count.
const WARM_UP: f64 = 1.0;

#[derive(Resource, Default)]
struct Bench {
    phase: usize,
    time: f64,
    frames: Vec<f32>,
    report: String,
}

/// Built-in missions by their place among the crowds, and whether they are seen from the cockpit.
const PHASES: [(usize, bool); 4] = [(0, false), (0, true), (1, false), (2, false)];

/// Flies the built-in missions one after the other and writes the frame times to `bench.txt`.
pub struct BenchPlugin;

impl Plugin for BenchPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Scripted).insert_resource(Show { details: true, ..default() }).init_resource::<Bench>();
        app.add_systems(Update, run.in_set(Stage::Simulate).run_if(in_state(Phase::Running)));
    }
}

fn run(world: &mut World) {
    let dt = world.resource::<Time<Real>>().delta_secs_f64();
    // Nothing is left to measure in the frame in which the program ends.
    let Some(&(mission, inside)) = PHASES.get(world.resource::<Bench>().phase) else { return };
    world.resource_mut::<View>().cockpit = inside;
    scenario::steer(world);
    tick(world, dt);
    let mut bench = world.resource_mut::<Bench>();
    bench.time += dt;
    if bench.time > WARM_UP {
        bench.frames.push(dt as f32 * 1000.0);
    }
    if bench.time < PHASE_SECONDS {
        return;
    }
    let (count, hostile) = CROWDS[mission];
    let line = summary(&format!("{:>2} in the air{}{}", count + 1, if hostile { ", fighting" } else { "" }, if inside { ", cockpit" } else { "" }), std::mem::take(&mut bench.frames));
    bench.report += &line;
    bench.phase += 1;
    bench.time = 0.0;
    if let Some((mission, _)) = PHASES.get(bench.phase) {
        world.resource_mut::<Chosen>().0 = scenario::id(*mission);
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
        assert!((0..CROWDS.len()).all(|i| PHASES.contains(&(i, false))));
        assert_eq!(PHASES.iter().filter(|p| p.1).count(), 1);
        assert_eq!(PHASES[0].0, 0, "the program starts with the first mission");
    }

    #[test]
    fn summary_separates_typical_and_slow_frames() {
        let mut frames = vec![10.0; 97];
        frames.extend([50.0; 3]);
        let line = summary("test", frames);
        assert!(line.contains("median  10.00 ms (  100 fps)") && line.contains("1 %  50.00 ms (   20 fps)"), "{line}");
    }
}
