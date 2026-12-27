//! Consecutive frames that are searched for flashes, which last a single frame.

use super::{Target, draw_into_image, follow, scenario};
use crate::options::Size;
use crate::place::{Origin, Phase, Stage};
use crate::session::{Chosen, Scripted, Session, tick};
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::view::screenshot::ScreenshotCaptured;
use kazakiri_sim::Order;
use kazakiri_sim::glam::DVec3;
use std::path::PathBuf;

const FRAMES: usize = 900;
const STEP: f64 = 1.0 / 60.0;
const SIZE: UVec2 = UVec2::new(400, 225);
/// Difference of a color value from which a pixel counts as changed.
const CLEAR_CHANGE: u8 = 40;

/// What happened in a frame, to explain a sudden change.
#[derive(Clone, Default)]
struct Note {
    origin: DVec3,
    units: usize,
}

#[derive(Resource)]
struct Film {
    folder: PathBuf,
    follow: Option<String>,
    after: f64,
    started: bool,
    notes: Vec<Note>,
    frames: Vec<Option<Vec<u8>>>,
}

/// Records a mission in even steps without a window and fails when a frame differs from both neighbors.
pub struct FilmPlugin {
    pub folder: PathBuf,
    pub follow: Option<String>,
    pub after: f64,
}

impl Plugin for FilmPlugin {
    fn build(&self, app: &mut App) {
        draw_into_image(app, Size { width: SIZE.x, height: SIZE.y, scale: Some(SIZE.y as f32 / 850.0) });
        app.insert_resource(Scripted).insert_resource(Film { folder: self.folder.clone(), follow: self.follow.clone(), after: self.after, started: false, notes: vec![], frames: vec![] });
        app.add_systems(Update, roll.in_set(Stage::Simulate).run_if(in_state(Phase::Running))).add_systems(Last, take_note);
    }
}

fn roll(world: &mut World) {
    if !world.resource::<Film>().started {
        world.resource_mut::<Film>().started = true;
        if !scenario::is_built_in(&world.resource::<Chosen>().0) {
            let mut session = world.resource_mut::<Session>();
            let player = session.world.player();
            session.order(player, Order::Release);
        }
        let (after, name) = (world.resource::<Film>().after, world.resource::<Film>().follow.clone());
        for _ in 0..(after / STEP).round() as usize {
            scenario::steer(world);
            tick(world, STEP);
        }
        if name.is_some_and(|n| !follow(world, &n)) {
            return;
        }
    }
    let index = world.resource::<Film>().frames.len();
    if index < FRAMES {
        scenario::steer(world);
        tick(world, STEP);
        world.resource_mut::<Film>().frames.push(None);
        let screenshot = world.resource::<Target>().screenshot();
        world.spawn(screenshot).observe(move |captured: On<ScreenshotCaptured>, mut film: ResMut<Film>| {
            film.frames[index] = captured.image.clone().try_into_dynamic().ok().map(|i| i.to_rgb8().into_raw());
        });
    } else if world.resource::<Film>().frames.iter().all(|f| f.is_some()) {
        let flashes = world.resource::<Film>().judge();
        world.write_message(if flashes == 0 { AppExit::Success } else { AppExit::error() });
    }
}

fn take_note(mut film: ResMut<Film>, session: Option<Res<Session>>, origin: Res<Origin>) {
    if film.notes.len() < film.frames.len() {
        film.notes.push(Note { origin: origin.0, units: session.map_or(0, |s| s.world.units().len()) });
    }
}

/// Share of pixels that differ clearly between two frames, in percent.
fn change(a: &[u8], b: &[u8]) -> f32 {
    let changed = a.as_chunks::<3>().0.iter().zip(b.as_chunks::<3>().0).filter(|(p, q)| p.iter().zip(*q).any(|(p, q)| p.abs_diff(*q) > CLEAR_CHANGE)).count();
    changed as f32 * 100.0 / (a.len() / 3) as f32
}

/// Change to the frame before, to the frame after, and between these two, if the frame in the middle flashes up: it differs from both while they resemble each other.
fn flash(before: &[u8], frame: &[u8], after: &[u8]) -> Option<[f32; 3]> {
    let changes = [change(before, frame), change(frame, after), change(before, after)];
    (changes[0].min(changes[1]) > changes[2] * 1.25 + 0.15).then_some(changes)
}

impl Film {
    /// Reports every flash with pictures of the frames around it and returns their number.
    fn judge(&self) -> usize {
        let frames: Vec<&[u8]> = self.frames.iter().flatten().map(|f| f.as_slice()).collect();
        let (mut flashes, mut text) = (0, String::new());
        for (i, three) in frames.windows(3).enumerate() {
            let Some([before, after, around]) = flash(three[0], three[1], three[2]) else { continue };
            flashes += 1;
            let (last, note) = (&self.notes[i], &self.notes[i + 1]);
            text += &format!("flash in frame {}: {before:.2} % and {after:.2} % change, {around:.2} % across; origin moved: {}, units: {} before and {} now\n", i + 1, note.origin != last.origin, last.units, note.units);
            (i..i + 3).for_each(|k| self.save(k, frames[k]));
        }
        let moves = self.notes.windows(2).filter(|w| w[0].origin != w[1].origin).count();
        let appeared = self.notes.windows(2).filter(|w| w[1].units > w[0].units).count();
        text += &format!("{} frames with {moves} moves of the origin and new units in {appeared} of them: {flashes} flashes\n", frames.len());
        print!("{text}");
        // The Windows program has no console.
        let path = self.folder.join("film.txt");
        if let Err(e) = std::fs::write(&path, text) {
            eprintln!("error: {}: {e}", path.display());
        }
        // Every tenth of the film as a picture shows what has been checked.
        (0..frames.len()).step_by(FRAMES / 10).for_each(|k| self.save(k, frames[k]));
        flashes
    }

    fn save(&self, index: usize, frame: &[u8]) {
        let pixels = frame.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect();
        let image = Image::new(Extent3d { width: SIZE.x, height: SIZE.y, depth_or_array_layers: 1 }, TextureDimension::D2, pixels, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::MAIN_WORLD);
        let path = self.folder.join(format!("frame-{index:04}.png"));
        if let Err(e) = image.try_into_dynamic().map_err(|e| e.to_string()).and_then(|i| i.save(&path).map_err(|e| e.to_string())) {
            eprintln!("error: {}: {e}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gray frame with a bright square that has moved to a position.
    fn frame(position: usize, background: u8) -> Vec<u8> {
        (0..100usize).flat_map(|y| (0..100usize).map(move |x| (x, y))).flat_map(|(x, y)| if (position..position + 10).contains(&x) && y < 10 { [250; 3] } else { [background; 3] }).collect()
    }

    #[test]
    fn a_frame_that_differs_from_both_neighbors_is_a_flash() {
        assert!(flash(&frame(10, 60), &frame(11, 200), &frame(12, 60)).is_some());
        // An object that is missing in one frame.
        assert!(flash(&frame(10, 60), &frame(90, 60), &frame(12, 60)).is_some());
    }

    #[test]
    fn motion_and_lasting_changes_are_no_flashes() {
        assert_eq!(flash(&frame(10, 60), &frame(14, 60), &frame(18, 60)), None);
        assert_eq!(flash(&frame(10, 60), &frame(11, 200), &frame(12, 200)), None);
        assert_eq!(flash(&frame(10, 60), &frame(10, 60), &frame(10, 60)), None);
    }
}
