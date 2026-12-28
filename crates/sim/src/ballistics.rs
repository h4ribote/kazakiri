//! Flight of shells and rounds, and the direction in which a barrel has to point so that they meet a mark.

use crate::air::{self, GRAVITY};
use crate::flight::STEP;
use crate::gunnery::Mark;
use glam::{DVec2, DVec3};
use kazakiri_data::unit::motion::{Brake, Stage};

/// Change of height in metres for which the density of the air counts as the same while a flight is calculated.
const LAYER: f64 = 30.0;
/// Fewest and most steps in which the flight of a shell to its target is calculated, as long as it keeps its speed, and the longest time in seconds of one step between them.
const STRIDES: [f64; 2] = [5.0, 20.0];
const STRIDE: f64 = 0.25;
/// Largest angle between the barrel and the line to the target.
const STEEPEST: f64 = 0.8;
/// Difference in metres between the expected and the calculated place of a moving target below which the search for the height of the barrel uses what it has learned.
const TIMELY: f64 = 1.0;

/// Longest time in seconds of one step of a calculated flight while an engine burns.
const BURNING: f64 = 0.05;

/// Properties of a shell, of a rocket or of a round of a gun that decide about its flight.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shell<'a> {
    /// Speed that the barrel gives to it.
    pub speed: f64,
    pub drag: f64,
    pub lifetime: f64,
    /// Engine of a rocket.
    pub stages: &'a [Stage],
}

impl<'a> Shell<'a> {
    /// Speed at the muzzle with a share of the full charge. Rockets leave their rail with all of it.
    pub fn leaves(&self, charge: f64) -> f64 {
        if self.stages.is_empty() { self.speed * charge } else { self.speed }
    }

    /// Flight in a vertical plane from a height above the sea. The charge of a rocket is the share of the time for which its engine burns.
    pub fn flight(&self, altitude: f64, charge: f64) -> Flight<'a> {
        Flight { fall: Fall { altitude, up: DVec2::Y, drag: self.drag, push: 0.0 }, stages: self.stages, burns: charge * burning(self.stages), brake: None }
    }
}

/// Time in seconds for which all stages of an engine burn.
pub(crate) fn burning(stages: &[Stage]) -> f64 {
    stages.iter().map(|s| *s.time).sum()
}

/// Stage that burns at an age, with the age at which it ends.
pub(crate) fn stage_at(stages: &[Stage], age: f64) -> Option<(&Stage, f64)> {
    let mut end = 0.0;
    stages.iter().find_map(|s| {
        end += *s.time;
        (age < end).then_some((s, end))
    })
}

/// Way of a shell or rocket in a vertical plane.
pub(crate) struct Flight<'a> {
    fall: Fall,
    stages: &'a [Stage],
    /// Time at which the engine stops.
    burns: f64,
    /// What slows a bomb down after a while.
    brake: Option<Brake>,
}

impl Flight<'_> {
    pub fn braked(self, brake: Option<Brake>) -> Self {
        Flight { brake, ..self }
    }

    pub fn advance(&self, path: &mut Path, time: f64) {
        let Some(brake) = self.brake else { return self.go_on(path, time) };
        // The step in which the brake opens has two parts.
        let folded = (*brake.after - path.time).clamp(0.0, time);
        if folded > 0.0 {
            self.go_on(path, folded);
        }
        if folded < time {
            Flight { fall: Fall { drag: brake.drag, ..self.fall }, stages: self.stages, burns: self.burns, brake: None }.go_on(path, time - folded);
        }
    }

    fn go_on(&self, path: &mut Path, time: f64) {
        let end = path.time + time;
        while path.time < end.min(self.burns)
            && let Some((stage, over)) = stage_at(self.stages, path.time)
        {
            // What is too short to move the time on counts as over.
            let step = (end.min(self.burns).min(over) - path.time).clamp(1e-9, BURNING);
            Fall { push: *stage.acceleration, ..self.fall }.advance(path, step);
        }
        let rest = if self.burns > 0.0 { end - path.time } else { time };
        if rest > 0.0 {
            self.fall.advance(path, rest);
        }
    }
}

/// Flight within a vertical plane, along an axis and across it.
#[derive(Clone, Copy)]
pub(crate) struct Path {
    pub at: DVec2,
    pub velocity: DVec2,
    pub time: f64,
    /// Density of the air, and the height for which it was calculated.
    density: f64,
    height: f64,
}

impl Path {
    pub fn new(velocity: DVec2) -> Path {
        Path { at: DVec2::ZERO, velocity, time: 0.0, density: 0.0, height: f64::INFINITY }
    }
}

/// What acts on a shell in the plane of its flight.
#[derive(Clone, Copy)]
pub(crate) struct Fall {
    /// Height above the sea of the origin.
    pub altitude: f64,
    /// Direction of the sky in the plane.
    pub up: DVec2,
    pub drag: f64,
    /// Acceleration of an engine along the flight path.
    pub push: f64,
}

impl Fall {
    pub fn advance(&self, path: &mut Path, time: f64) {
        let height = self.altitude + (path.at + path.velocity * (time / 2.0)).dot(self.up);
        if (height - path.height).abs() > LAYER {
            (path.density, path.height) = (air::at(height).density, height);
        }
        let density = path.density;
        let pull = |v: DVec2| {
            let slows = -v * (0.5 * density * self.drag * v.length()) - self.up * GRAVITY;
            if self.push > 0.0 { slows + v.normalize_or_zero() * self.push } else { slows }
        };
        let middle = path.velocity + pull(path.velocity) * (time / 2.0);
        path.at += middle * time;
        path.velocity += pull(middle) * time;
        path.time += time;
    }

    /// Offset across the axis and time at which a shell has gone a way along it, or `None` if it does not get so far.
    fn arrive(&self, velocity: DVec2, way: f64) -> Option<(f64, f64)> {
        let mut path = Path::new(velocity);
        let time = way / velocity.x;
        let strides = (time / STRIDE).clamp(STRIDES[0], STRIDES[1]);
        let stride = time / strides;
        for _ in 0..strides as usize * 8 {
            if path.velocity.x < 1.0 {
                return None;
            }
            let left = way - path.at.x;
            if path.velocity.x * stride < left {
                self.advance(&mut path, stride);
                continue;
            }
            let last = left / path.velocity.x;
            self.advance(&mut path, last);
            // The world moves shells in steps that use the speed at the end of each.
            let at = path.at + (path.velocity - velocity) * (STEP / 2.0);
            let rest = (way - at.x) / path.velocity.x;
            return Some((at.y + path.velocity.y * rest, path.time + rest));
        }
        None
    }
}

/// Direction in which a barrel has to point so that the falling shell or round meets a moving mark, and the time of its flight. `None` if it cannot get there on a flat path, on which rockets never fly.
pub(crate) fn solve(shell: &Shell, from: DVec3, carrier: DVec3, mark: &Mark) -> Option<(DVec3, f64)> {
    if !shell.stages.is_empty() {
        return None;
    }
    let start = from.distance(mark.at).max(1.0);
    let slowing = 0.5 * air::at(from.y).density * shell.drag * start;
    let mut time = start / shell.speed * if slowing > 1e-6 { (slowing.min(3.0).exp() - 1.0) / slowing } else { 1.0 };
    let mut lift = (0.5 * GRAVITY * time * time / start).min(STEEPEST / 2.0);
    let (mut last, mut before): (Option<(f64, f64)>, Option<(f64, f64)>) = (None, None);
    for _ in 0..12 {
        let line = mark.at + mark.velocity * time - from;
        let way = line.length().max(1.0);
        let ahead = line / way;
        let level = ahead.x.hypot(ahead.z);
        let across = DVec3::Y * level - ahead.with_y(0.0).normalize_or_zero() * ahead.y;
        let out = ahead * lift.cos() + across * lift.sin();
        // The shell keeps the velocity of the unit that fires it.
        let along = carrier.dot(out);
        let square = shell.speed.powi(2) - carrier.length_squared() + along * along;
        if square <= 0.0 {
            return None;
        }
        let total = along + square.sqrt();
        let fall = Fall { altitude: from.y, up: DVec2::new(ahead.y, level), drag: shell.drag, push: 0.0 };
        let (miss, arrival) = fall.arrive(DVec2::from_angle(lift) * total, way)?;
        let delay = arrival - time;
        let late = delay * mark.velocity.length();
        if miss.abs().max(late.abs()) < 0.1 + 5e-5 * way {
            return (arrival <= shell.lifetime).then(|| ((out * total - carrier) / shell.speed, arrival));
        }
        // The flight becomes longer with the time for which a mark flies away, and almost as much if it is nearly as fast as the shell.
        let pace = before.filter(|(t, _)| (time - t).abs() > 1e-6).map_or(1.0, |(t, d)| ((d - delay) / (time - t)).clamp(0.2, 2.0));
        before = Some((time, delay));
        time += delay / pace;
        // Raising the barrel helps less and less toward the longest range. While the time still changes, the misses belong to different places and say little about that, so that a gain which makes no sense gives way to that at a short range.
        let gain = last.filter(|(l, _)| (lift - l).abs() > 1e-7 && late.abs() < TIMELY).map(|(l, m)| (miss - m) / (lift - l));
        let gain = gain.filter(|g| *g >= way * 0.1).unwrap_or(way);
        last = Some((lift, miss));
        lift -= miss / gain;
        if lift.abs() > STEEPEST {
            return None;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Moves a shell like the world does and returns its closest distance to a moving mark.
    fn miss(shell: &Shell, from: DVec3, carrier: DVec3, mark: &Mark) -> f64 {
        let (direction, time) = solve(shell, from, carrier, mark).expect("a solution");
        let (mut p, mut v, mut closest) = (from, carrier + direction * shell.speed, f64::MAX);
        for i in 1..=(time / STEP) as usize + 5 {
            v -= (v * (0.5 * air::at(p.y).density * shell.drag * v.length()) + DVec3::Y * GRAVITY) * STEP;
            // Both move during the step, so that their distance is measured in the frame of the mark.
            let before = p - mark.at - mark.velocity * ((i - 1) as f64 * STEP);
            p += v * STEP;
            let after = p - mark.at - mark.velocity * (i as f64 * STEP);
            let along = (-before.dot(after - before) / (after - before).length_squared()).clamp(0.0, 1.0);
            closest = closest.min(before.lerp(after, along).length());
        }
        closest
    }

    #[test]
    fn shells_meet_marks_at_rest_and_in_motion() {
        let naval = Shell { speed: 800.0, drag: 1.2e-4, lifetime: 90.0, stages: &[] };
        let tank = Shell { speed: 1500.0, drag: 0.5e-4, lifetime: 20.0, stages: &[] };
        let mark = |at: [f64; 3], velocity: [f64; 3]| Mark { contact: None, at: at.into(), velocity: velocity.into() };
        for (shell, m) in [
            (naval, mark([0.0, 4.0, -10_000.0], [0.0; 3])),
            (naval, mark([6000.0, 4.0, 0.0], [0.0, 0.0, 12.9])),
            (naval, mark([-3000.0, 2500.0, -4000.0], [200.0, 0.0, 30.0])),
            (tank, mark([0.0, 1.0, -2000.0], [15.0, 0.0, 0.0])),
            (tank, mark([300.0, 250.0, -900.0], [0.0; 3])),
            (tank, mark([5.0, 1.0, -40.0], [0.0; 3])),
        ] {
            let way = m.at.length();
            let miss = miss(&shell, DVec3::new(0.0, 10.0, 0.0), DVec3::new(9.0, 0.0, -9.0), &m);
            assert!(miss < 0.3 + 1e-4 * way, "misses {m:?} by {miss:.2} m");
        }
    }

    #[test]
    fn marks_beyond_the_reach_have_no_solution() {
        let mortar = Shell { speed: 200.0, drag: 0.0, lifetime: 90.0, stages: &[] };
        // A shell flies 4079 m at most without drag, and needs 45 degrees for it.
        let at = |way: f64| solve(&mortar, DVec3::ZERO, DVec3::ZERO, &Mark { contact: None, at: DVec3::NEG_Z * way, velocity: DVec3::ZERO });
        assert!(at(3500.0).is_some() && at(4300.0).is_none() && at(20_000.0).is_none());
        let short = Shell { lifetime: 5.0, ..mortar };
        assert!(solve(&short, DVec3::ZERO, DVec3::ZERO, &Mark { contact: None, at: DVec3::NEG_Z * 2000.0, velocity: DVec3::ZERO }).is_none(), "it destroys itself on the way");
    }
}
