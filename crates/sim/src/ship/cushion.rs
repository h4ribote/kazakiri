//! Hovercraft: how the cushion of air follows water and land, and where it does not carry them.

use super::{along, hull, hull_point, outline};
use crate::flight::STEP;
use crate::unit::{MotionState, Unit};
use crate::vehicle::trunk;
use glam::DVec3;
use kazakiri_data::unit::Motion;
use kazakiri_data::unit::motion::{Cushion, Ship};
use kazakiri_terrain::{Felled, Terrain};

/// Time constant with which the hull follows the ground, and time in which the cushion fills or empties.
const FOLLOWING: f64 = 0.4;
const FILLING: f64 = 4.0;
/// Speed of the air behind the propellers of a boat that stands on a full cushion.
const IDLING: f64 = 6.0;
/// Share of the highest speed over land, and height of the ground from which it counts as land.
const OVERLAND: f64 = 0.6;
const DRY: f64 = 0.2;
/// Share of the speed across the new course that a turn leaves.
pub(super) const SLIDE: f64 = 0.6;

/// State of the cushion.
#[derive(Clone, Copy, Debug)]
pub(super) struct Ride {
    /// How far the cushion is filled, from 0 to 1.
    lift: f64,
    /// Way in metres that the propellers have pushed the air.
    screw: f64,
    /// A ramp lies on the ground, so that the cushion empties as soon as the boat stands still.
    pub(super) ramp: bool,
    /// Depth by which the hull settles with an empty cushion.
    settles: f64,
    /// Ground or water below the hull, as the hull has followed it.
    bed: Bed,
}

/// Plane through the ground and the water below a hull.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Bed {
    pub height: f64,
    /// Rise per metre ahead and to the right.
    slope: f64,
    bank: f64,
    /// Height of the highest point above the plane.
    step: f64,
}

impl Bed {
    pub fn under(terrain: &Terrain, spec: &Ship, at: (DVec3, f64)) -> Bed {
        let points = outline(spec).map(|(right, ahead)| {
            let p = hull_point(at, (right, ahead));
            // Most of the way leads over water, where the height itself does not matter.
            let height = if terrain.ceiling(p.x, p.z) <= 0.0 { 0.0 } else { terrain.ground(p.x, p.z).max(0.0) };
            (right, ahead, height)
        });
        let sum = |f: &dyn Fn(&(f64, f64, f64)) -> f64| points.iter().map(f).sum::<f64>();
        let height = sum(&|p| p.2) / points.len() as f64;
        let slope = sum(&|p| p.1 * p.2) / sum(&|p| p.1 * p.1);
        let bank = sum(&|p| p.0 * p.2) / sum(&|p| p.0 * p.0);
        let step = points.iter().map(|(right, ahead, h)| h - height - slope * ahead - bank * right).fold(0.0, f64::max);
        Bed { height, slope, bank, step }
    }

    /// Angle of the plane.
    fn tilt(&self) -> f64 {
        self.slope.hypot(self.bank).atan()
    }

    pub fn carries(&self, cushion: &Cushion) -> bool {
        self.tilt() <= *cushion.climb && self.step <= *cushion.step
    }
}

/// Whether a hovercraft can stand at a place with a heading.
pub(crate) fn rides(terrain: &Terrain, spec: &Ship, at: DVec3, heading: f64) -> bool {
    spec.cushion.as_ref().is_some_and(|c| Bed::under(terrain, spec, (at, heading)).carries(c))
}

/// Whether a hovercraft gets from one place to another. One that stands badly gets away as long as it does not become worse.
pub(super) fn passes(terrain: &Terrain, spec: &Ship, cushion: &Cushion, from: (DVec3, f64), to: (DVec3, f64)) -> bool {
    let after = Bed::under(terrain, spec, to);
    if after.carries(cushion) {
        return true;
    }
    let before = Bed::under(terrain, spec, from);
    (after.tilt() <= *cushion.climb || after.tilt() <= before.tilt()) && (after.step <= *cushion.step || after.step <= before.step)
}

/// Whether a move leads a hovercraft into a standing tree.
pub(super) fn meets_trees(terrain: &Terrain, felled: &Felled, spec: &Ship, height: f64, from: (DVec3, f64), to: (DVec3, f64)) -> bool {
    let (before, after) = (hull(spec, -height, from), hull(spec, -height, to));
    if terrain.ceiling(to.0.x, to.0.z) <= 0.0 && terrain.ground(to.0.x, to.0.z) <= 0.0 && height <= 0.0 {
        return false;
    }
    terrain.trees_near(after.center.x, after.center.y, after.reach()).filter(|t| felled.get(t.id).is_none()).map(|t| trunk(&t)).any(|t| after.touch(&t).is_some_and(|now| before.touch(&t).is_none_or(|b| now.depth > b.depth)))
}

impl Ride {
    pub(super) fn new(cushion: &Cushion, bed: Bed) -> Ride {
        Ride { lift: 1.0, screw: 0.0, ramp: false, settles: *cushion.settles, bed }
    }

    /// Height of the ground or water below the hull.
    pub(super) fn height(&self) -> f64 {
        self.bed.height
    }

    /// Follows the ground below the hull, and turns the propellers.
    pub(super) fn follow(&mut self, bed: Bed, speed: f64) {
        let share = STEP / FOLLOWING;
        self.screw += (IDLING * self.lift + speed) * STEP;
        self.bed.height += (bed.height - self.bed.height) * share;
        self.bed.slope += (bed.slope - self.bed.slope) * share;
        self.bed.bank += (bed.bank - self.bed.bank) * share;
    }

    /// Fills or empties the cushion, and tells whether it carries the hull.
    pub(super) fn carries(&mut self, order: f64) -> bool {
        let wanted = order.abs() > 0.1 || !self.ramp;
        self.lift = (self.lift + if wanted { STEP } else { -STEP } / FILLING).clamp(0.0, 1.0);
        self.lift >= 1.0
    }

    /// Lean to the left and rise of the bow with the ground.
    pub(super) fn lean(&self) -> (f64, f64) {
        (self.bed.bank.atan(), self.bed.slope.atan())
    }

    /// Share of the highest speed that is left here.
    pub(super) fn pace(&self) -> f64 {
        if self.bed.height > DRY { OVERLAND } else { 1.0 }
    }

    /// Metres by which the hull lies deeper than on the water with a full cushion.
    pub(super) fn sunk(&self) -> f64 {
        self.settles * (1.0 - self.lift) - self.bed.height
    }
}

/// Velocity across the new course that a turn leaves.
pub(super) fn slide(before: f64, after: f64, speed: f64) -> DVec3 {
    (along(before) - along(after)) * speed * SLIDE
}

impl Unit {
    /// Filling of the cushion of a hovercraft, and the way that its propellers have pushed the air. The cushion is full before the first step.
    pub(crate) fn cushion(&self) -> Option<(f64, f64)> {
        let (MotionState::Ship(state), Motion::Ship(spec)) = (&self.motion, &self.kind.def.motion) else { return None };
        spec.cushion.as_ref().map(|_| state.ride.map_or((1.0, 0.0), |r| (r.lift, r.screw)))
    }

    /// Height of the ground or water below a hovercraft.
    pub fn hovers(&self) -> Option<f64> {
        if let MotionState::Ship(state) = &self.motion { state.ride.map(|r| r.height()) } else { None }
    }
}
