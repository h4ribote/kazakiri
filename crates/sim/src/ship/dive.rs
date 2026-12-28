//! Diving: the stages of depth, how a submarine gets to them, and what of it is above the water meanwhile.
//!
//! Every depth is measured from the hull afloat, so that it is zero on the surface.

use super::{CLEARANCE, FREEBOARD, ShipState, along, below, outline};
use crate::flight::STEP;
use crate::setup::dives;
use crate::unit::{MotionState, Unit};
use glam::DVec3;
use kazakiri_data::unit::Motion;
use kazakiri_data::unit::motion::{Dive as Spec, Ship};
use kazakiri_terrain::Terrain;

/// Water that a boat keeps below its keel while it follows the ground, and at the stage `Deep`.
const KEPT: f64 = 8.0;
const DEEP: f64 = 15.0;
/// Least difference between the stages below periscope depth.
const APART: f64 = 8.0;
/// Distances from the layer to the stages above and below it, at which the whole hull lies on one side.
const ABOVE: f64 = 20.0;
const BELOW: f64 = 25.0;
/// Time constant with which the vertical speed changes, and time to the ordered depth from which the boat slows down.
const LAG: f64 = 4.0;
const EASING: f64 = 14.0;
/// The same time while it climbs to get over the ground.
const HASTE: f64 = 4.0;
/// Share of the fastest change of the depth that the tanks alone reach, and speed from which the planes add the rest.
const TANKS: f64 = 1.0 / 3.0;
const STEERAGE: f64 = 3.1;
/// Speed at which the water that sinks the boat pulls it down, as a share of the fastest change of the depth, and the part of it that the planes carry.
const HEAVY: f64 = 0.6;
const LIFT: f64 = 0.8;
/// Depth at which the hull breaks, as a multiple of the greatest one.
const CRUSHES: f64 = 1.15;
/// Steepest trim while the depth changes, and speed from which the planes can hold it.
const STEEPEST: f64 = 0.26;
const TRIMMING: f64 = 3.0;
/// Change of the planes per second, from the middle to the stop as 1.
const PLANE_RATE: f64 = 0.5;
/// Speed below which a boat settles on the ground, and time in which it breaks free from there.
const SETTLING: f64 = 0.5;
const BREAKING: f64 = 20.0;
/// Distance to a depth at which it counts as reached.
const REACHED: f64 = 0.1;
/// Depth below that of the periscope down to which masts stay out.
const MAST_SLACK: f64 = 1.0;
/// Steps between two looks at the ground ahead, and distance between the places that are looked at.
pub(super) const SOUNDING: u64 = 30;
const STRIDE: f64 = 20.0;

/// Depth to which a submarine can be ordered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Surface,
    /// Only the masts reach out of the water.
    Periscope,
    /// In the warm water above the layer, and in the cold water below it.
    AboveLayer,
    BelowLayer,
    /// Far below the surface and well above the ground.
    Deep,
    /// The boat follows the ground closely, and rests on it when it stops.
    Bottom,
}

/// State of a submarine that dives.
#[derive(Clone, Debug)]
pub struct Dive {
    /// Present and ordered depth. The order is infinite for `Stage::Bottom`.
    pub sunk: f64,
    pub ordered: f64,
    /// An automatic crew keeps the boat on the surface because of its holes, whatever is ordered.
    pub(super) surfaces: bool,
    /// The boat rests on the ground.
    pub bottomed: bool,
    /// Horizontal rudders from -1 to 1, positive for the bow up.
    pub planes: f64,
    /// Speed downward.
    sinking: f64,
    /// The engines have an order to move the boat.
    under_way: bool,
    /// Time that the boat has already worked to break free from the ground.
    freeing: f64,
    /// Depth at which the keel touches the ground below, and greatest one that the ground below and ahead allows under way.
    ground: f64,
    allowed: f64,
    /// Depth of the border between warm and cold water, if there is one.
    pub layer: Option<f64>,
}

impl Dive {
    pub(crate) fn new(sunk: f64, layer: Option<f64>) -> Dive {
        Dive { sunk, ordered: sunk, surfaces: false, bottomed: false, planes: 0.0, sinking: 0.0, under_way: false, freeing: 0.0, ground: f64::INFINITY, allowed: f64::INFINITY, layer }
    }

    /// Takes the order of a human for the depth.
    pub(crate) fn order(&mut self, depth: f64) {
        (self.ordered, self.surfaces) = (depth.max(0.0), false);
    }

    /// Depth to which the boat goes, as far as the ground allows it.
    pub(super) fn wanted(&self) -> f64 {
        if self.surfaces { 0.0 } else { self.ordered }
    }

    /// Stages that the water here is deep enough for, from the surface down, each with the depth to order.
    pub fn stages(&self, spec: &Spec) -> Vec<(Stage, f64)> {
        let mut stages = vec![(Stage::Surface, 0.0)];
        if self.ground - CLEARANCE >= *spec.periscope {
            stages.push((Stage::Periscope, *spec.periscope));
            let deep = spec.limit.min(self.ground - DEEP);
            let beside = self.layer.map_or(vec![], |layer| vec![(Stage::AboveLayer, layer - ABOVE), (Stage::BelowLayer, layer + BELOW)]);
            for (stage, depth) in beside.into_iter().chain([(Stage::Deep, deep)]) {
                if depth <= deep && depth >= stages.last().unwrap().1 + APART {
                    stages.push((stage, depth));
                }
            }
            if self.ground <= *spec.limit {
                stages.push((Stage::Bottom, f64::INFINITY));
            }
        }
        stages
    }

    /// Depth to order for the next stage below or above the ordered depth, or `None` behind the last one.
    pub fn next(&self, spec: &Spec, deeper: bool) -> Option<f64> {
        let depths = self.stages(spec).into_iter().map(|(_, depth)| depth);
        let mut ahead = depths.filter(|d| if deeper { *d > self.ordered + APART / 2.0 } else { *d < self.ordered - APART / 2.0 });
        if deeper { ahead.next() } else { ahead.next_back() }
    }

    /// Stage of the ordered depth.
    pub fn stage(&self, spec: &Spec) -> Stage {
        match self.ordered {
            d if d.is_infinite() => Stage::Bottom,
            d if d > *spec.periscope + APART / 2.0 => match self.layer {
                Some(layer) if d < layer => Stage::AboveLayer,
                Some(layer) if d < layer + BELOW + APART / 2.0 => Stage::BelowLayer,
                _ => Stage::Deep,
            },
            d if d > *spec.periscope / 2.0 => Stage::Periscope,
            _ => Stage::Surface,
        }
    }

    /// Depth at which the keel would touch the ground below the boat.
    pub fn ground(&self) -> f64 {
        self.ground
    }

    /// Seconds until a boat that works to break free from the ground is free.
    pub fn breaking_free(&self) -> Option<f64> {
        (self.bottomed && self.freeing > 0.0).then_some(BREAKING - self.freeing)
    }

    /// Fastest change of the depth at a speed.
    fn rate(spec: &Spec, speed: f64) -> f64 {
        spec.rate * (TANKS + (1.0 - TANKS) * (speed.abs() / STEERAGE).min(1.0))
    }

    /// Least depth that the boat can reach after a way at a speed.
    pub(super) fn climbed(&self, spec: &Spec, speed: f64, way: f64) -> f64 {
        (self.sunk - Dive::rate(spec, speed) * (way / speed.abs().max(1.0) - 3.0 * LAG).max(0.0)).max(0.0)
    }

    /// Depth in which an automatic pilot expects the boat after a way, if the ground rises there. It climbs as far as periscope depth, or to the surface if that is ordered.
    pub(super) fn expected(&self, spec: &Spec, speed: f64, way: f64) -> f64 {
        self.climbed(spec, speed, way).max(self.wanted().min(*spec.periscope))
    }

    /// Finds how deep the boat can go here, and how deep it may be to get over the ground on its present way.
    pub(super) fn sound(&mut self, terrain: &Terrain, ship: &Ship, spec: &Spec, (at, heading): (DVec3, f64), (speed, turn): (f64, f64)) {
        let draft = *ship.draft;
        let highest = outline(ship).into_iter().chain([(0.0, 0.0)]).map(|p| below(terrain, (at, heading), p)).fold(f64::MIN, f64::max);
        self.ground = -highest - draft;
        // Near the surface less water below the keel is enough.
        let leaves = |ground: f64| (-ground - draft - KEPT).max((-ground - draft - CLEARANCE).min(*spec.periscope)).max(0.0);
        self.allowed = leaves(highest);
        let (fast, rate) = (speed.abs().max(1.0), Dive::rate(spec, speed));
        let reach = fast * (self.sunk / rate + 4.0 * LAG);
        let mut course = if speed < 0.0 { heading + std::f64::consts::PI } else { heading };
        let mut p = at + along(course) * (ship.length / 2.0);
        let mut way = 0.0;
        while way < reach {
            let ahead = along(course);
            let side = DVec3::new(-ahead.z, 0.0, ahead.x) * *ship.beam;
            // The way that is left until there serves for climbing.
            let climb = rate * (way / fast - 3.0 * LAG).max(0.0);
            for q in [p, p + side, p - side] {
                if leaves(terrain.ceiling(q.x, q.z)) + climb < self.allowed {
                    self.allowed = self.allowed.min(leaves(terrain.ground(q.x, q.z)) + climb);
                }
            }
            course += turn / fast * STRIDE;
            p += ahead * STRIDE;
            way += STRIDE;
        }
    }

    /// Whether the ground holds the boat, which works to break free as long as it has an order to go or to rise.
    pub(super) fn held(&mut self, order: f64) -> bool {
        self.under_way = order.abs() > 0.1;
        if self.bottomed {
            self.freeing = if self.under_way || self.wanted() < self.sunk { self.freeing + STEP } else { 0.0 };
            self.bottomed = self.freeing < BREAKING;
        } else {
            self.freeing = 0.0;
        }
        self.bottomed
    }

    /// Whether the water around the boat breaks its hull.
    pub(super) fn is_crushed(&self, spec: &Spec) -> bool {
        self.sunk > CRUSHES * *spec.limit
    }

    /// Changes the depth during one step. Water in the hull, given as a share of what sinks the boat, pulls it down as soon as it is submerged, and so much the more the less the planes carry it.
    pub(super) fn step(&mut self, spec: &Spec, speed: f64, water: f64) {
        let fastest = Dive::rate(spec, speed);
        let carried = LIFT * (speed.abs() / STEERAGE).min(1.0);
        let pull = if self.sunk <= REACHED || self.bottomed { 0.0 } else { HEAVY * water * *spec.rate * (1.0 - carried) };
        let rests = self.wanted().is_infinite() && !self.under_way && speed.abs() < SETTLING && self.ground <= *spec.limit;
        // The boat arrives at the surface and on the ground with some speed.
        let (goal, time) = match self.wanted().min(*spec.limit).min(self.allowed) {
            _ if self.bottomed => (self.sunk, EASING),
            _ if rests => (self.ground + 2.0, EASING),
            depth if depth <= REACHED => (-1.0, EASING),
            depth => (depth, if self.allowed < self.sunk { HASTE } else { EASING }),
        };
        let wish = ((goal - self.sunk) / time).clamp(pull - fastest, fastest.max(pull));
        let planes = ((self.sinking - wish) / (0.5 * *spec.rate)).clamp(-1.0, 1.0);
        self.planes += (planes - self.planes).clamp(-PLANE_RATE * STEP, PLANE_RATE * STEP);
        self.sinking += (wish - self.sinking) * STEP / LAG;
        self.sunk += self.sinking * STEP;
        if self.sunk <= 0.0 {
            (self.sunk, self.sinking) = (0.0, self.sinking.max(0.0));
        }
        if (rests || pull > fastest) && self.sunk >= self.ground - REACHED {
            (self.sunk, self.sinking, self.bottomed) = (self.ground.max(0.0), 0.0, true);
        }
    }

    /// Rise of the bow while the depth changes.
    pub(super) fn trim(&self, speed: f64) -> f64 {
        (-self.sinking / speed.abs().max(0.1)).atan().clamp(-STEEPEST, STEEPEST) * (speed / TRIMMING).clamp(-1.0, 1.0)
    }
}

impl ShipState {
    /// Highest speed at the present depth, or over the present ground.
    pub fn fastest(&self, spec: &Ship) -> f64 {
        match self.dive.as_ref().zip(spec.dive.as_ref()) {
            Some((d, dive)) => spec.max_speed + (*dive.max_speed - *spec.max_speed) * (d.sunk / *dive.periscope).min(1.0),
            None => *spec.max_speed * self.ride.map_or(1.0, |r| r.pace()),
        }
    }

    /// Metres by which the hull lies deeper than afloat, which is negative for a hovercraft on land.
    pub(super) fn sunk(&self) -> f64 {
        self.dive.as_ref().map(|d| d.sunk).or(self.ride.map(|r| r.sunk())).unwrap_or(0.0)
    }
}

/// Lowest and highest point of a hull at a depth, relative to the surface.
pub(super) fn heights(spec: &Ship, sunk: f64) -> [f64; 2] {
    [-*spec.draft - sunk, spec.dive.as_ref().map_or(FREEBOARD, |d| *d.top) - sunk]
}

impl Unit {
    /// State and dimensions of a submarine.
    pub fn dive(&self) -> Option<(&Dive, &Spec)> {
        match (&self.motion, &self.kind.def.motion) {
            (MotionState::Ship(s), Motion::Ship(spec)) => s.dive.as_ref().zip(spec.dive.as_ref()),
            _ => None,
        }
    }

    /// Water above the highest point of the hull of a submarine, negative while its sail stands out of the water. Masts do not count.
    pub fn covered(&self) -> Option<f64> {
        self.dive().map(|(d, spec)| d.sunk - *spec.top)
    }

    /// Whether the whole hull is under water.
    pub fn submerged(&self) -> bool {
        self.covered().is_some_and(|c| c >= 0.0)
    }

    /// Whether masts can be out at the present depth, which is so for everything that does not dive below periscope depth.
    pub fn raises_masts(&self) -> bool {
        self.dive().is_none_or(|(d, spec)| d.sunk <= *spec.periscope + MAST_SLACK)
    }

    /// Whether a component of a submarine is under water, which is that of the sail for those without a mount.
    pub(crate) fn is_flooded(&self, component: usize) -> bool {
        let mounted = self.kind.equipment[component].spec.mount().is_some();
        self.dive().is_some() && if mounted { self.place(self.mount(component, 0).at).y <= 0.0 } else { self.submerged() }
    }

    /// Whether a component does its work now, which on a submarine only sonars do under water.
    pub fn works(&self, component: usize) -> bool {
        self.equipment[component].works() && (dives(&self.kind.equipment[component].spec) || !self.is_flooded(component))
    }

    /// Places of the masts and other equipment of a submarine that stand out of the water.
    pub fn masts(&self) -> impl Iterator<Item = DVec3> {
        let components = if self.dive().is_some() { 0..self.equipment.len() } else { 0..0 };
        let raised = |i: &usize| {
            let spec = &self.kind.equipment[*i].spec;
            spec.mount().is_some() && !dives(spec) && self.equipment[*i].out > 0.5
        };
        components.filter(raised).map(|i| self.place(self.mount(i, 0).at)).filter(|p| p.y > 0.0)
    }
}
