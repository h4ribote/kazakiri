//! Motion of vehicles over land.

pub(crate) mod block;
pub(crate) mod driver;
pub(crate) mod duty;
pub(crate) mod errand;
pub(crate) mod lane;
pub(crate) mod maneuver;
pub(crate) mod plane;
pub(crate) mod way;

use crate::air::GRAVITY;
use crate::event::Drive;
use crate::flight::STEP;
use crate::kind::Kind;
use crate::ship::{heading, wrap};
use crate::unit::{MotionState, Unit, UnitId};
use crate::world::{STEPS_PER_TICK, TICK, World};
use block::{Block, ahead, flat, right_of};
use glam::{DMat3, DQuat, DVec2, DVec3};
use kazakiri_data::Prop;
use kazakiri_data::prop::Obstacle;
use kazakiri_data::unit::Motion;
use kazakiri_data::unit::motion::{Steering, Vehicle};
use kazakiri_terrain::layout::ThingId;
use kazakiri_terrain::{Terrain, Tree};
use std::f64::consts::PI;

/// Height above the sea below which the ground is sand or mud.
const SAND: f64 = 3.0;
/// Resistance of natural ground and of sand at the highest speed relative to that of firm ground, for wheels. Tracks suffer half of the difference.
const NATURAL: f64 = 1.3;
const SOFT: f64 = 2.0;
/// Speed below which a vehicle that shall stand is held in place.
pub(crate) const CRAWL: f64 = 0.3;
/// Change of the speed per second for every m/s that is missing, as far as the engine is able to.
const GOVERNOR: f64 = 4.0;
/// Deceleration by the engine, and that of a wreck.
const ENGINE_BRAKE: f64 = 1.5;
const WRECK_BRAKE: f64 = 3.0;
/// Smallest deceleration of the brakes on level ground. Slopes that pull harder let a standing vehicle slide.
const BRAKES: f64 = 6.0;
/// Highest acceleration in turns.
const CORNERING: f64 = 5.0;
/// Share of the acceleration in a turn that slows the vehicle down.
const SCRUBBING: f64 = 0.2;
/// Travel of front wheels and of the steering of tracks from the middle to the stop per second.
const WHEEL_RATE: f64 = 2.0;
const TRACK_RATE: f64 = 4.0;
/// Frequency of the suspension in radians per second.
const SUSPENSION: f64 = 15.0;
/// Lean of the body for every m/s2 of acceleration, and the highest acceleration that it follows.
const LEAN: f64 = 0.004;
const JOLT: f64 = 10.0;
/// Speed from which vehicles on tracks and on wheels run trees over, and the speed that they lose for every metre of its height.
const TRACKS_FELL: (f64, f64) = (0.5, 0.03);
const WHEELS_FELL: (f64, f64) = (2.0, 0.25);
/// The same for things of the map that fall, with the loss for every point of their health, and the most health that a vehicle on wheels runs over.
const TRACKS_BREAK: (f64, f64) = (0.5, 0.03);
const WHEELS_BREAK: (f64, f64) = (2.0, 0.3);
const WHEELS_HEAVIEST: f64 = 10.0;
/// Speed to which the push of tracks against something at rest is equal at most.
const PUSH: f64 = 1.5;
/// Time in which a swimming vehicle gets most of the way to the wanted speed, and its highest deceleration by the water.
const SETTLING: f64 = 2.2;
const PLOWING: f64 = 5.0;
/// Highest speed while the water carries only a part of the vehicle, at the shore.
const LANDING: f64 = 3.0;
/// Fastest turn in the water in radians per second.
const WATER_TURN: f64 = 0.3;
/// Share of the draft from which the crew gets the vehicle ready for the water, and the time that it takes.
const WET: f64 = 0.4;
const READYING: f64 = 2.0;
/// Speed at which a wreck sinks.
const SINKING: f64 = 0.8;
/// Half of the width of a trunk.
const TRUNK: f64 = 0.15;
/// Passes over all touched boxes within a step.
const PASSES: usize = 4;
/// Depth to which boxes may stay in each other.
const OVERLAP: f64 = 0.02;
/// Speed up to which two vehicles that approach each other are noticed in time.
const FASTEST: f64 = 60.0;

/// Forces of a vehicle per mass, derived from its definition.
#[derive(Clone, Debug)]
pub struct Drivetrain {
    /// Resistance of firm ground.
    drag: f64,
    /// Pull at rest, and the speed from which it falls because the power is limited.
    pull: f64,
    knee: f64,
    top_speed: f64,
    brakes: f64,
    cornering: f64,
    /// Contacts to the right of the center and ahead of it.
    contacts: Vec<DVec2>,
    /// Shares of the ground heights under the contacts in the height of the center, the slope ahead and the slope to the right.
    fit: Vec<DVec3>,
    /// Half of the distance between the left and the right side.
    track: f64,
    /// Square of the radius at which the mass counts against turning.
    inertia: f64,
    /// Depth of the contacts at which the vehicle floats, if it swims.
    draft: Option<f64>,
}

/// Pull at rest and its knee with which a vehicle just climbs a slope and reaches its highest speed on level ground. The second argument is the acceleration by gravity along the slope.
fn pull(drag: f64, climb: f64, top_speed: f64) -> (f64, f64) {
    let pull = drag + climb;
    (pull, top_speed / ((pull / drag).powi(2) - 1.0).sqrt())
}

fn pull_at(pull: f64, knee: f64, speed: f64) -> f64 {
    pull / (1.0 + (speed / knee).powi(2)).sqrt()
}

/// Time from rest to nine tenths of the highest speed.
fn gain_time(drag: f64, climb: f64, top_speed: f64) -> f64 {
    const PARTS: usize = 400;
    let (pull, knee) = pull(drag, climb, top_speed);
    let part = 0.9 * top_speed / PARTS as f64;
    (0..PARTS).map(|i| part / (pull_at(pull, knee, (i as f64 + 0.5) * part) - drag)).sum()
}

impl Drivetrain {
    /// Finds the forces that give the stated performance, or the entry that makes them impossible.
    pub fn new(spec: &Vehicle) -> Result<Drivetrain, (&'static str, String)> {
        let (climb, top_speed) = (GRAVITY * spec.climb.sin(), *spec.max_speed);
        // More drag needs more power for the same highest speed, which shortens the time to gain it.
        let (mut low, mut high) = (1e-4, 1e3);
        let least = gain_time(high, climb, top_speed);
        if *spec.response < least {
            let slope = spec.climb.to_degrees();
            return Err(("response", format!("the pull that just climbs a slope of {slope:.0}deg needs at least {:.1}s to gain the highest speed; allow more time, a steeper \"climb\" or a lower \"max_speed\"", least + 0.05)));
        }
        for _ in 0..60 {
            let middle = f64::sqrt(low * high);
            if gain_time(middle, climb, top_speed) > *spec.response { low = middle } else { high = middle }
        }
        let drag = high;
        let (pull, knee) = pull(drag, climb, top_speed);

        let contacts: Vec<DVec2> = spec.contacts.iter().map(|c| DVec2::new(c.x - spec.center.x, spec.center.z - c.z)).collect();
        let row = |c: &DVec2| DVec3::new(1.0, c.y, c.x);
        let squares = contacts.iter().map(row).fold(DMat3::ZERO, |sum, r| sum + DMat3::from_cols(r * r.x, r * r.y, r * r.z));
        if squares.determinant() < 1e-3 {
            return Err(("contacts", "all contacts lie on one line, on which the vehicle cannot stand".into()));
        }
        let solved = squares.inverse();
        Ok(Drivetrain {
            drag,
            pull,
            knee,
            top_speed,
            brakes: BRAKES.max(1.1 * climb),
            // Half of the acceleration that would lift the inner side.
            cornering: CORNERING.min(0.5 * GRAVITY * *spec.width / *spec.height),
            fit: contacts.iter().map(|c| solved * row(c)).collect(),
            track: contacts.iter().map(|c| c.x.abs()).fold(0.0, f64::max),
            contacts,
            inertia: (spec.length.powi(2) + spec.width.powi(2)) / 12.0,
            draft: spec.swims.map(|s| *s.draft),
        })
    }

    /// Plane of the ground under the contacts, or of the water that carries those that would sink deeper than a draft.
    fn footing(&self, terrain: &Terrain, at: DVec2, heading: f64, draft: Option<f64>) -> Footing {
        let ahead = ahead(heading);
        let (mut plane, mut lowest, mut afloat) = (DVec3::ZERO, f64::INFINITY, 0);
        for (contact, share) in self.contacts.iter().zip(&self.fit) {
            let p = at + right_of(ahead) * contact.x + ahead * contact.y;
            let ground = terrain.ground(p.x, p.y);
            let carried = draft.filter(|d| ground < -d);
            afloat += carried.is_some() as usize;
            plane += *share * carried.map_or(ground, |d| -d);
            lowest = lowest.min(ground);
        }
        Footing { at, heading, height: plane.x, slope: plane.y, bank: plane.z, water: -lowest, afloat: afloat as f64 / self.contacts.len() as f64 }
    }
}

/// Plane of the ground or of the water under a vehicle.
#[derive(Clone, Copy, Debug)]
struct Footing {
    at: DVec2,
    heading: f64,
    /// Height below the center.
    height: f64,
    /// Rise per metre ahead and to the right.
    slope: f64,
    bank: f64,
    /// Depth of the deepest water at a contact, negative on land.
    water: f64,
    /// Share of the contacts that the water carries.
    afloat: f64,
}

impl Footing {
    /// Height of the center, rise of the bow and lean to the left of a vehicle that stands on the plane.
    fn rest(&self, center: f64) -> DVec3 {
        let pitch = self.slope.atan();
        DVec3::new(self.height + center * self.length(), pitch, (self.bank * pitch.cos()).atan())
    }

    /// Length of the normal with a height of one.
    fn length(&self) -> f64 {
        (1.0 + self.slope * self.slope + self.bank * self.bank).sqrt()
    }

    /// Acceleration by gravity along a direction in which the ground rises with a slope.
    fn fall(&self, slope: f64) -> f64 {
        -GRAVITY * slope / self.length()
    }
}

/// Position of the body on its suspension: height of the center, rise of the bow and lean to the left.
#[derive(Clone, Copy, Debug)]
struct Poise {
    now: DVec3,
    rate: DVec3,
    /// Position at rest on the ground of the last step.
    rest: DVec3,
}

impl Poise {
    fn at_rest(rest: DVec3) -> Poise {
        Poise { now: rest, rate: DVec3::ZERO, rest }
    }

    /// Follows the ground without delay at a constant slope, and leans against accelerations.
    fn follow(&mut self, rest: DVec3, lean: DVec3) {
        let carried = (rest - self.rest) / STEP;
        self.rest = rest;
        self.rate += ((rest + lean - self.now) * SUSPENSION * SUSPENSION + (carried - self.rate) * 2.0 * SUSPENSION) * STEP;
        self.now += self.rate * STEP;
    }

    fn attitude(&self, heading: f64) -> DQuat {
        DQuat::from_rotation_y(-heading) * DQuat::from_rotation_x(self.now.y) * DQuat::from_rotation_z(self.now.z)
    }
}

#[derive(Clone, Debug, Default)]
pub struct VehicleState {
    pub heading: f64,
    /// Speed along the heading, negative backward.
    pub speed: f64,
    /// Position of the front wheels from -1 to 1, positive to the right. For tracks it is the speed of turning as a share of the highest one.
    pub steer: f64,
    /// Way in metres that the left and the right side have rolled.
    pub travel: [f64; 2],
    /// Speed of sliding to the right on steep ground.
    drift: f64,
    /// How far a vehicle that swims has got ready for the water, from 0 to 1, and its way through the water in metres.
    pub swim: f64,
    pub screw: f64,
    /// Depth by which a wreck has sunk below its draft.
    sunk: f64,
    /// Time for which the vehicle has stood still.
    pub(crate) idle: f64,
    footing: Option<Footing>,
    poise: Option<Poise>,
    /// Units that the vehicle can touch until the next search.
    near: Vec<UnitId>,
    /// What lies around the place at which it was looked for.
    around: Option<Around>,
}

/// What a vehicle can meet within a tick, besides units.
#[derive(Clone, Debug)]
struct Around {
    at: DVec2,
    /// The vehicle has not been near the place before, and has not moved since.
    new: bool,
    trees: Vec<Tree>,
    things: Vec<ThingId>,
    /// Resistance of the road, field or other surface under the vehicle, or nothing on natural ground.
    surface: Option<f64>,
}

/// What a vehicle has run over within a step.
#[derive(Default)]
struct Fallen {
    trees: Vec<Tree>,
    things: Vec<ThingId>,
}

/// What acts on the speed of a vehicle besides its engine and its brakes.
struct Ground {
    /// Resistance relative to firm ground.
    going: f64,
    /// Acceleration ahead by gravity.
    fall: f64,
    /// Speed of turning to the right.
    turning: f64,
}

impl VehicleState {
    pub fn new(attitude: DQuat, speed: f64) -> VehicleState {
        VehicleState { heading: heading(attitude * DVec3::NEG_Z), speed, ..VehicleState::default() }
    }

    /// Whether the water carries the whole vehicle.
    pub fn is_afloat(&self) -> bool {
        self.footing.is_some_and(|f| f.afloat >= 1.0)
    }

    /// Changes the speed in deep water toward the wanted one, or lets the water stop the vehicle.
    fn paddle(&mut self, goal: f64) {
        self.speed += ((goal - self.speed) / SETTLING).clamp(-PLOWING, PLOWING) * STEP;
    }

    /// Changes the speed toward the wanted one, as far as engine, brakes and ground allow it. Without a wish it is a wreck.
    fn roll(&mut self, train: &Drivetrain, wish: Option<f64>, brake: bool, ground: &Ground) {
        let v = self.speed.abs();
        let fall = ground.fall;
        let drag = train.drag * (1.0 + (ground.going - 1.0) * (v / train.top_speed).min(1.0)) + SCRUBBING * (self.speed * ground.turning).abs();
        let goal = wish.unwrap_or(0.0);
        let against = self.speed * goal < 0.0 && v > CRAWL;
        let (force, friction) = if goal == 0.0 && v < CRAWL || brake || against {
            (0.0, train.brakes)
        } else if wish.is_none() {
            (0.0, WRECK_BRAKE)
        } else {
            let direction = if goal == 0.0 { self.speed.signum() } else { goal.signum() };
            let need = (GOVERNOR * (goal - self.speed) - fall) * direction + drag;
            // Downhill the brakes help the engine to keep the speed.
            let hold = (ENGINE_BRAKE + (fall * direction).max(0.0)).min(train.brakes);
            let most = if goal == 0.0 { 0.0 } else { pull_at(train.pull, train.knee, v) };
            (need.clamp(-hold, most) * direction, drag)
        };
        self.speed = slowed(self.speed + (force + fall) * STEP, friction * STEP);
    }

    /// Turns the front wheels or shifts the power between the tracks. Returns the speed of turning to the right.
    fn turn(&mut self, train: &Drivetrain, steering: Steering, wish: f64) -> f64 {
        let v = self.speed.abs();
        let (limit, rate) = match steering {
            Steering::Pivot(fastest) => (train.cornering / (v * *fastest).max(1e-6), TRACK_RATE),
            Steering::Radius(smallest) => (train.cornering * *smallest / (v * v).max(1e-6), WHEEL_RATE),
        };
        let limit = limit.min(1.0);
        self.steer += (wish.clamp(-limit, limit) - self.steer).clamp(-rate * STEP, rate * STEP);
        match steering {
            Steering::Pivot(fastest) => self.steer * *fastest,
            Steering::Radius(smallest) => self.steer * self.speed / *smallest,
        }
    }

    /// Moves the body out of the boxes that it touches. The part that hits a wall stops, while the rest moves on and turns the vehicle along the wall.
    fn push_out(&mut self, train: &Drivetrain, body: &mut Block, blocks: &[Block], mut limit: f64) {
        for _ in 0..PASSES {
            let mut free = true;
            for other in blocks {
                let Some(t) = body.touch(other).filter(|t| t.depth > OVERLAP / 2.0) else { continue };
                free = false;
                let arm = right_of(t.arm).dot(t.normal);
                let share = train.inertia / (train.inertia + arm * arm);
                let facing = t.normal.dot(body.ahead);
                self.speed -= (self.speed * facing).min(0.0) * facing * share;
                if self.drift * t.normal.dot(right_of(body.ahead)) < 0.0 {
                    self.drift = 0.0;
                }
                let out = (t.depth - OVERLAP / 2.0).min(limit);
                limit -= out;
                body.center += t.normal * out * share;
                self.heading = wrap(self.heading + out * arm / (train.inertia + arm * arm));
                body.ahead = ahead(self.heading);
            }
            if free || limit <= 0.0 {
                return;
            }
        }
    }
}

/// Speed that a vehicle loses when it runs a tree over, or `None` if the tree stops it.
fn felling(steering: Steering, speed: f64, tree: &Tree) -> Option<f64> {
    let (least, loss) = match steering {
        Steering::Pivot(_) => TRACKS_FELL,
        Steering::Radius(_) => WHEELS_FELL,
    };
    let loss = loss * tree.height;
    (speed.abs() > least.max(loss)).then_some(loss)
}

/// Speed that a vehicle loses when it runs a thing of the map over, or `None` if the thing stops it.
fn breaking(steering: Steering, speed: f64, prop: &Prop) -> Option<f64> {
    let ((least, loss), heaviest) = match steering {
        Steering::Pivot(_) => (TRACKS_BREAK, f64::INFINITY),
        Steering::Radius(_) => (WHEELS_BREAK, WHEELS_HEAVIEST),
    };
    let loss = loss * prop.health;
    (prop.vehicles == Obstacle::Falls && prop.health <= heaviest && speed.abs() > least.max(loss)).then_some(loss)
}

/// Trunk of a standing tree.
pub(crate) fn trunk(tree: &Tree) -> Block {
    Block { center: flat(tree.foot), ahead: DVec2::NEG_Y, half: DVec2::splat(TRUNK), height: [tree.foot.y, tree.foot.y + tree.height] }
}

/// Speed after friction that at most stops the motion.
fn slowed(speed: f64, friction: f64) -> f64 {
    speed - speed.clamp(-friction, friction)
}

/// Deepest overlap of a box with others.
fn depth(body: &Block, blocks: &[Block]) -> f64 {
    blocks.iter().filter_map(|b| body.touch(b)).map(|t| t.depth).fold(0.0, f64::max)
}

/// Position of the center and attitude of a vehicle that stands at a place.
pub(crate) fn standing(terrain: &Terrain, kind: &Kind, x: f64, z: f64, heading: f64) -> Option<(DVec3, DQuat)> {
    let train = kind.drivetrain.as_ref()?;
    let poise = Poise::at_rest(train.footing(terrain, DVec2::new(x, z), heading, train.draft).rest(kind.center.y));
    Some((DVec3::new(x, poise.now.x, z), poise.attitude(heading)))
}

/// Depth of the deepest water under a vehicle, negative on land and for everything else.
pub(crate) fn water_under(terrain: &Terrain, unit: &Unit) -> f64 {
    let MotionState::Vehicle(state) = &unit.motion else { return -1.0 };
    unit.kind.drivetrain.as_ref().map_or(-1.0, |train| train.footing(terrain, flat(unit.position), state.heading, train.draft).water)
}

/// Angle of the ground at a place, over the length of a vehicle.
pub fn steepness(terrain: &Terrain, spec: &Vehicle, x: f64, z: f64) -> f64 {
    slope(terrain, *spec.length, x, z)
}

/// Angle of the ground at a place, over a length.
pub fn slope(terrain: &Terrain, length: f64, x: f64, z: f64) -> f64 {
    let half = length / 2.0;
    let rise = |dx: f64, dz: f64| (terrain.ground(x + dx, z + dz) - terrain.ground(x - dx, z - dz)) / length;
    rise(half, 0.0).hypot(rise(0.0, half)).atan()
}

/// Resistance of the ground relative to firm ground, given that of the surface on it if there is one.
fn going(terrain: &Terrain, steering: Steering, footing: &Footing, surface: Option<f64>) -> f64 {
    if terrain.strips.iter().any(|s| s.outside(footing.at.x, footing.at.y) == 0.0) {
        return 1.0;
    }
    let wheels = surface.unwrap_or(if footing.height < SAND { SOFT } else { NATURAL });
    if matches!(steering, Steering::Pivot(_)) { (1.0 + wheels) / 2.0 } else { wheels }
}

impl World {
    /// Moves vehicles by one step, including those that are destroyed.
    pub(crate) fn move_vehicles(&mut self) {
        if self.steps.is_multiple_of(STEPS_PER_TICK) {
            self.look_around();
        }
        for i in 0..self.units.len() {
            let MotionState::Vehicle(state) = &mut self.units[i].motion else { continue };
            let mut state = std::mem::take(state);
            let mut fallen = Fallen::default();
            let (position, velocity, attitude) = self.move_vehicle(&self.units[i], &mut state, &mut fallen);
            let way = if state.speed < 0.0 { wrap(state.heading + PI) } else { state.heading };
            fallen.trees.into_iter().for_each(|tree| _ = self.felled.fell(tree, way));
            fallen.things.into_iter().for_each(|thing| self.statics.raze(thing, Some(way)));
            let unit = &mut self.units[i];
            (unit.position, unit.velocity, unit.attitude, unit.motion) = (position, velocity, attitude, MotionState::Vehicle(state));
        }
    }

    /// Lists for every vehicle the units, the trees and the things of the map that it can touch within a tick, and looks at the surface under it.
    fn look_around(&mut self) {
        if !self.units.iter().any(|u| matches!(u.motion, MotionState::Vehicle(_))) {
            return;
        }
        let mut blocks: Vec<(UnitId, DVec2, f64)> = self.units.iter().filter_map(|u| Block::of(u).map(|b| (u.id, b.center, b.reach()))).collect();
        blocks.sort_by(|a, b| a.1.x.total_cmp(&b.1.x).then(a.0.cmp(&b.0)));
        let widest = blocks.iter().map(|b| b.2).fold(0.0, f64::max);
        for unit in &mut self.units {
            let MotionState::Vehicle(state) = &mut unit.motion else { continue };
            let at = flat(unit.position);
            let room = unit.kind.hull.reach() + 2.0 * FASTEST * TICK;
            let first = blocks.partition_point(|b| b.1.x < at.x - room - widest);
            let nearby = blocks[first..].iter().take_while(|b| b.1.x <= at.x + room + widest);
            state.near.clear();
            state.near.extend(nearby.filter(|(id, center, reach)| *id != unit.id && center.distance_squared(at) < (room + reach).powi(2)).map(|b| b.0));
            if state.around.as_ref().is_none_or(|a| a.at != at) {
                let layout = self.terrain.layout();
                let surface = layout.surface_at(at).map(|s| layout.surfaces[s].value.resistance);
                let new = state.around.as_ref().is_none_or(|a| a.at.distance(at) > room);
                state.around = Some(Around { at, new, trees: self.terrain.trees_near(at.x, at.y, room).collect(), things: self.statics.near(at, room), surface });
            }
        }
    }

    /// Moves one vehicle and returns its new position, velocity and attitude. What it runs over is added to the lists.
    fn move_vehicle(&self, unit: &Unit, state: &mut VehicleState, fallen: &mut Fallen) -> (DVec3, DVec3, DQuat) {
        let kind = &unit.kind;
        let (Motion::Vehicle(spec), Some(train)) = (&kind.def.motion, &kind.drivetrain) else { return (unit.position, unit.velocity, unit.attitude) };
        let (at, start) = (flat(unit.position), state.heading);
        // A unit that something else has moved finds its footing again.
        let known = state.footing.filter(|f| f.at == at && f.heading == start);
        let draft = train.draft.map(|d| d + state.sunk);
        let old = known.unwrap_or_else(|| train.footing(&self.terrain, at, start, draft));
        let mut poise = state.poise.filter(|_| known.is_some()).unwrap_or(Poise::at_rest(old.rest(kind.center.y)));
        let from = DVec3::new(at.x, poise.now.x, at.y);

        let before = state.speed;
        // A vehicle that is not packed stands on its brakes.
        let drive = if unit.is_packed() { unit.drive } else { Drive { brake: true, ..Drive::default() } };
        let held = drive.brake && before.abs() < CRAWL && matches!(spec.steering, Steering::Pivot(_));
        let mut turning = state.turn(train, spec.steering, if held || !unit.alive() { 0.0 } else { drive.turn.clamp(-1.0, 1.0) });
        let throttle = drive.throttle.clamp(-1.0, 1.0);
        let mut wish = unit.alive().then_some(throttle * if throttle < 0.0 { *spec.reverse_speed } else { *spec.max_speed });
        if let Some(swims) = spec.swims.filter(|_| old.afloat > 0.0) {
            let most = if old.afloat < 1.0 { LANDING } else { *swims.speed };
            wish = wish.map(|w| w.clamp(-most, most));
            turning = turning.clamp(-WATER_TURN, WATER_TURN);
        }
        if old.afloat < 1.0 {
            let surface = state.around.as_ref().and_then(|a| a.surface);
            state.roll(train, wish, drive.brake && unit.alive(), &Ground { going: going(&self.terrain, spec.steering, &old, surface), fall: old.fall(old.slope), turning });
        } else {
            state.paddle(wish.filter(|_| !drive.brake).unwrap_or(0.0));
            state.screw += state.speed * STEP;
        }
        let acceleration = ((state.speed - before) / STEP).clamp(-JOLT, JOLT);
        state.drift = slowed(state.drift + old.fall(old.bank) * STEP, train.brakes * STEP);

        let level = |slope: f64| 1.0 / (1.0 + slope * slope).sqrt();
        let nose = ahead(start);
        let step = (nose * state.speed * level(old.slope) + right_of(nose) * state.drift * level(old.bank)) * STEP;
        let mut place = at + step;
        state.heading = wrap(start + turning * STEP);
        let mut around = state.around.take();
        // Trees and things that can fall give way at once to a vehicle that appears on them.
        let appears = around.as_ref().is_some_and(|a| a.new);
        let standing = || around.iter().flat_map(|a| &a.trees).filter(|t| self.felled.get(t.id).is_none());
        let things = || around.iter().flat_map(|a| &a.things).filter_map(|t| Some((*t, self.statics.prop(*t).filter(|p| p.vehicles != Obstacle::Yields)?)));
        if (place != at || state.heading != start || appears) && (!state.near.is_empty() || standing().next().is_some() || things().next().is_some()) {
            let mut blocks: Vec<Block> = state.near.iter().filter_map(|id| Block::of(self.get(*id)?)).collect();
            let mut body = Block::new(&kind.hull, DVec3::new(place.x, from.y, place.y), state.heading);
            // Tracks push from rest as well, and in a turn on the spot with the ends of the vehicle.
            let push = if matches!(spec.steering, Steering::Pivot(_)) { wish.unwrap_or(0.0).abs().min(PUSH).max(turning.abs() * body.half.y) } else { 0.0 };
            let force = |speed: f64| speed.abs().max(push);
            for tree in standing() {
                if body.touch(&trunk(tree)).is_none() {
                    continue;
                }
                match felling(spec.steering, force(state.speed), tree) {
                    Some(loss) => {
                        state.speed = slowed(state.speed, loss);
                        fallen.trees.push(*tree);
                    }
                    None if appears => fallen.trees.push(*tree),
                    None => blocks.push(trunk(tree)),
                }
            }
            for (thing, prop) in things() {
                if !self.statics.obstacles(thing).any(|b| body.touch(b).is_some()) {
                    continue;
                }
                match breaking(spec.steering, force(state.speed), prop) {
                    Some(loss) => {
                        state.speed = slowed(state.speed, loss);
                        fallen.things.push(thing);
                    }
                    None if appears && prop.vehicles == Obstacle::Falls => fallen.things.push(thing),
                    None => blocks.extend(self.statics.obstacles(thing)),
                }
            }
            let moved = step.length() + turning.abs() * STEP * body.reach();
            state.push_out(train, &mut body, &blocks, moved + OVERLAP);
            // The box may lie beside the center of the unit.
            place = body.center - Block::new(&kind.hull, DVec3::ZERO, state.heading).center;
            let left = depth(&body, &blocks);
            if left > OVERLAP && left > depth(&Block::new(&kind.hull, from, start), &blocks) {
                (place, state.heading, state.speed, state.drift) = (at, start, 0.0, 0.0);
            }
        }
        // A ruin may stand in the place of what has just fallen.
        around.iter_mut().for_each(|a| a.new = appears && !fallen.things.is_empty());
        state.around = around;

        let mut footing = old;
        let sinks = !unit.alive() && old.afloat > 0.0;
        if sinks {
            state.sunk += SINKING * STEP;
        }
        if place != at || state.heading != start || sinks {
            let draft = train.draft.map(|d| d + state.sunk);
            let too_deep = |f: &Footing| draft.is_none() && f.water > *spec.ford && f.water > old.water;
            footing = train.footing(&self.terrain, place, state.heading, draft);
            if too_deep(&footing) {
                // The bank stops the way, but not a turn on the spot.
                (place, state.speed, state.drift) = (at, 0.0, 0.0);
                footing = train.footing(&self.terrain, at, state.heading, draft);
                if too_deep(&footing) {
                    (footing, state.heading) = (old, start);
                }
            }
        }
        let ready = train.draft.is_some_and(|d| footing.water > WET * d) && unit.alive();
        state.swim = (state.swim + if ready { STEP } else { -STEP } / READYING).clamp(0.0, 1.0);
        state.idle = if state.speed.abs() < CRAWL { state.idle + STEP } else { 0.0 };
        for (travel, side) in state.travel.iter_mut().zip([1.0, -1.0]) {
            *travel += (state.speed + side * turning * train.track) * STEP;
        }
        poise.follow(footing.rest(kind.center.y), DVec3::new(0.0, LEAN * acceleration, LEAN * (state.speed * turning).clamp(-JOLT, JOLT)));
        (state.footing, state.poise) = (Some(footing), Some(poise));
        let position = DVec3::new(place.x, poise.now.x, place.y);
        (position, (position - from) / STEP, poise.attitude(state.heading))
    }
}
