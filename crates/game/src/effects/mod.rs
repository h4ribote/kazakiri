//! Smoke, fire, spray, dust, tracers, chaff and wakes. They follow from events and states of the simulation and never act on it.

mod gunfire;
mod sprites;

use crate::combat::is_cannon;
use crate::models::Posts;
use crate::place::{Origin, Screen, Stage, Viewpoint};
use crate::scenery::{ChangedThings, FallenTrees, Hour, is_paved, lamps};
use crate::session::{Session, Tick, begin};
use crate::view::{Subject, View, extent};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use kazakiri_data::unit::{Class, Component as Spec, Motion};
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::random::Random;
use kazakiri_sim::unit::MotionState;
use kazakiri_sim::{Event, Kind, Unit, UnitId};
use kazakiri_terrain::Terrain;
use sprites::{Batch, Puff, SHADER, SpriteMaterial, Tint, Trail, TrailStyle};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Slow drift of all smoke.
const WIND: DVec3 = DVec3::new(2.6, 0.0, 1.1);
/// Highest numbers of free sprites, and of those that belong to rounds of guns. The oldest ones give way.
const MOST_PUFFS: usize = 1900;
const MOST_GUNFIRE: usize = 700;

const ROCKET: TrailStyle = TrailStyle { interval: 0.07, life: 14.0, radius: 0.6, growth: 1.0, tint: [Tint::new(0.86, 0.86, 0.87, 0.75), Tint::new(0.72, 0.75, 0.79, 0.4)], flat: false };
/// Thin smoke of rockets, of which dozens follow the same path.
const SALVO: TrailStyle = TrailStyle { interval: 0.06, life: 5.0, radius: 0.35, growth: 0.45, tint: [Tint::new(0.86, 0.86, 0.87, 0.35), Tint::new(0.76, 0.78, 0.81, 0.12)], flat: false };
const JET: TrailStyle = TrailStyle { interval: 0.1, life: 2.5, radius: 0.3, growth: 0.5, tint: [Tint::new(0.55, 0.55, 0.57, 0.22), Tint::new(0.6, 0.62, 0.65, 0.1)], flat: false };
const LEAK: TrailStyle = TrailStyle { interval: 0.1, life: 7.0, radius: 0.6, growth: 1.3, tint: [Tint::new(0.34, 0.34, 0.36, 0.45), Tint::new(0.5, 0.5, 0.53, 0.3)], flat: false };
const FALL: TrailStyle = TrailStyle { interval: 0.1, life: 18.0, radius: 1.8, growth: 2.2, tint: [Tint::new(0.03, 0.03, 0.03, 0.85), Tint::new(0.16, 0.16, 0.17, 0.6)], flat: false };
const WAKE: TrailStyle = TrailStyle { interval: 0.8, life: 40.0, radius: 1.0, growth: 0.45, tint: [Tint::new(0.55, 0.70, 0.76, 0.45), Tint::new(0.30, 0.48, 0.56, 0.2)], flat: true };

/// Depth in metres of a noisemaker down to which its bubbles are seen at the surface, and depth from which an explosion shows no fire.
const FOAMS: f64 = 25.0;
const SMOTHERED: f64 = 0.5;
/// Speed in metres per second away from the launcher below which a unit is only dropped, without fire or smoke.
const DROPPED: f64 = 5.0;
const FOAM: Tint = Tint::new(0.80, 0.90, 0.93, 0.75);
const FIRE: Tint = Tint::glowing(1.0, 0.42, 0.10, 0.9);
const RUNWAY_LAMP: Tint = Tint::glowing(1.0, 0.82, 0.50, 0.9);
/// Dust that rises from the ground, and what is left of it in the air.
const DUST: [Tint; 2] = [Tint::new(0.36, 0.31, 0.23, 0.5), Tint::new(0.47, 0.43, 0.36, 0.0)];

#[derive(Resource)]
pub struct Effects {
    puffs: Vec<Puff>,
    /// Flashes, smoke and impacts of the rounds of guns, which are many and short.
    gunfire: Vec<Puff>,
    /// Place of the viewer, on which the detail of gunfire depends.
    eye: DVec3,
    trails: BTreeMap<UnitId, Trail>,
    /// Shells of cannons in flight, which glow.
    shells: BTreeSet<UnitId>,
    /// Torpedoes, noisemakers and other units that go below the water and have not fallen into it yet.
    dry: BTreeSet<UnitId>,
    /// Units that existed after the previous step, because events can name units that are already gone.
    roster: BTreeMap<UnitId, Arc<Kind>>,
    random: Random,
}

impl Default for Effects {
    fn default() -> Self {
        Effects { puffs: vec![], gunfire: vec![], eye: DVec3::ZERO, trails: BTreeMap::new(), shells: BTreeSet::new(), dry: BTreeSet::new(), roster: BTreeMap::new(), random: Random::new(1) }
    }
}

/// How often something with a steady rate happened during the last `elapsed` seconds before `now`.
fn beats(now: f64, elapsed: f64, rate: f64) -> usize {
    ((now * rate).floor() - ((now - elapsed) * rate).floor()) as usize
}

fn between(random: &mut Random, low: f64, high: f64) -> f64 {
    low + (high - low) * random.roll()
}

/// Random point within a ball of radius 1.
fn scatter(random: &mut Random) -> DVec3 {
    loop {
        let p = DVec3::from_array(std::array::from_fn(|_| random.roll() * 2.0 - 1.0));
        if p.length_squared() <= 1.0 {
            return p;
        }
    }
}

impl Effects {
    /// Reacts to the last advance of the world, as seen from the place of the last picture.
    pub fn step(&mut self, session: &Session, eye: DVec3) {
        let (now, dt) = (session.time(), session.elapsed);
        self.eye = eye;
        self.puffs.retain_mut(|p| p.step(dt));
        self.gunfire.retain_mut(|p| p.step(dt));
        self.trails.values_mut().for_each(|t| t.fed = false);
        session.events.iter().for_each(|e| self.react(session, e));
        self.roster = session.world.units().iter().map(|u| (u.id, u.kind.clone())).collect();
        self.shells.retain(|s| session.world.get(*s).is_some());
        self.dry.retain(|d| session.world.get(*d).is_some());
        for unit in session.world.units() {
            self.accompany(session, unit, now, dt);
        }
        self.trails.retain(|_, t| t.trim(now));
        for (puffs, most) in [(&mut self.puffs, MOST_PUFFS), (&mut self.gunfire, MOST_GUNFIRE)] {
            let excess = puffs.len().saturating_sub(most);
            puffs.drain(..excess);
        }
    }

    fn react(&mut self, session: &Session, event: &Event) {
        let world = &session.world;
        match event {
            Event::Launched { by, component, unit } => {
                let (Some(shooter), Some(launched)) = (world.get(*by), world.get(*unit)) else { return };
                let first = self.puffs.len();
                if !has_engine(launched) && !sinks(launched) && matches!(&shooter.kind.equipment[*component].spec, Spec::Launcher(l) if is_cannon(l, &world.kinds)) {
                    self.shells.insert(*unit);
                    let (muzzle, along) = shooter.muzzle(*component);
                    self.blast(shooter, (muzzle, along), caliber(&launched.kind), world.terrain.ground(muzzle.x, muzzle.z));
                } else {
                    self.launch(shooter, launched);
                }
                self.puffs[first..].iter_mut().for_each(|p| p.source = Some(*by));
            }
            Event::Fired { by, component, from, direction } => {
                let Some(shooter) = world.get(*by) else { return };
                let shown = *from + lag(session, shooter, *component, *from);
                self.fire(shooter, *component, [*from, shown], *direction, world.terrain.ground(from.x, from.z));
            }
            Event::Struck { by, at, velocity, caliber, color, what } => self.strike(session, *at, *velocity, (*caliber, *color), *what, *by == world.player()),
            Event::Exploded { at, radius, on_water } => {
                let size = (radius * 0.35).clamp(0.5, 20.0);
                self.explode(*at, size, world.terrain.surface(at.x, at.z), *on_water);
            }
            Event::Destroyed { unit: id, .. } => {
                let unit = world.get(*id);
                let Some(kind) = unit.map(|u| &u.kind).or(self.roster.get(id)).cloned() else { return };
                let size = match kind.def.class {
                    Class::Decoy => return,
                    Class::Missile | Class::Torpedo | Class::Mine | Class::Shell => 1.5,
                    _ => (extent(&kind) * 0.18).clamp(4.0, 20.0),
                };
                let gone = session.events.iter().find_map(|e| if let Event::Gone { unit, at } = e { (unit == id).then_some(*at) } else { None });
                let places = match unit {
                    // Several parts of a ship blow up at once.
                    Some(u) if matches!(u.class(), Class::Ship | Class::Submarine) => fires(u, |at| u.place(at)).into_iter().take(3).collect(),
                    _ => Vec::from_iter(unit.map(|u| u.position).or(gone)),
                };
                let lift = if kind.def.class == Class::Structure { size * 0.7 } else { 0.0 };
                for at in places {
                    self.explode(at + DVec3::Y * lift, size, world.terrain.surface(at.x, at.z), false);
                }
            }
            Event::Gone { unit, at } => {
                let missile = self.roster.get(unit).is_some_and(|k| matches!(k.def.class, Class::Missile | Class::Shell));
                // An explosion throws up a column of its own.
                let burst = session.events.iter().any(|e| matches!(e, Event::Exploded { at: other, .. } if other.distance(*at) < 5.0));
                if missile && !burst && at.y.abs() < 8.0 && world.terrain.ground(at.x, at.z) < 0.0 {
                    self.splash(*at, 1.4);
                }
            }
            _ => {}
        }
    }

    /// Smoke at the launcher, blown against the direction of the launch.
    fn launch(&mut self, shooter: &Unit, launched: &Unit) {
        let at = launched.position;
        // Torpedoes, mines, what makes noise in the water and what is only dropped into it leave without any fire.
        let silent = matches!(launched.motion, MotionState::Torpedo(_) | MotionState::Buoy) || launched.kind.def.noise.is_some() || (sinks(launched) && launched.velocity.distance(shooter.velocity) < DROPPED);
        if at.y >= 0.0 && (silent || sinks(launched)) {
            self.dry.insert(launched.id);
        }
        if silent {
            return;
        }
        // Bombs only fall.
        if launched.class() == Class::Shell && !has_engine(launched) && !sinks(launched) {
            return;
        }
        if launched.class() != Class::Missile && !has_engine(launched) && !sinks(launched) {
            self.puffs.push(Puff { at, velocity: shooter.velocity * 0.6, drag: 3.0, life: 0.25, radius: [0.4, 1.2], tint: [Tint::glowing(1.0, 0.8, 0.5, 0.8), FIRE.faded(0.0)], ..default() });
            return;
        }
        let flying = shooter.flies();
        // Rockets leave in quick succession, and each adds a little to the same cloud.
        let (count, spread, life, alpha) = if flying { (5, 0.7, 0.8, 0.25) } else if launched.class() == Class::Shell { (4, 2.2, 3.0, 0.25) } else { (18, 3.4, 5.0, 0.7) };
        for i in 0..count {
            // In flight the smoke is drawn out along the path.
            let at = at - launched.forward() * if flying { i as f64 * 0.6 } else { 0.0 };
            let back = -launched.forward() * between(&mut self.random, 0.0, if flying { 4.0 } else { 9.0 });
            let velocity = shooter.velocity * 0.9 + back + scatter(&mut self.random) * spread * 2.0 + WIND;
            let life = (life * between(&mut self.random, 0.6, 1.2)) as f32;
            self.puffs.push(Puff { at: at + scatter(&mut self.random) * spread * 0.4, velocity, drag: 0.9, lift: 0.4, life, radius: [spread as f32 * 0.4, spread as f32 * 2.0], tint: [Tint::new(0.88, 0.87, 0.85, alpha), Tint::new(0.75, 0.77, 0.8, 0.0)], ..default() });
        }
        if !flying {
            self.puffs.push(Puff { at, life: 0.35, radius: [2.0, 5.0], tint: [FIRE, FIRE.faded(0.0)], ..default() });
        }
    }

    /// Flash and smoke of a cannon, which grow with the size `k` of its shell, and what the blast raises from the surface below.
    fn blast(&mut self, shooter: &Unit, (muzzle, along): (DVec3, DVec3), k: f64, ground: f64) {
        let s = k as f32;
        self.puffs.push(Puff { at: muzzle, life: 0.09, radius: [1.6 * s, 3.2 * s], tint: [Tint::glowing(1.0, 0.85, 0.6, 1.0), FIRE.faded(0.0)], ..default() });
        for i in 0..5 {
            let at = muzzle + along * (0.5 + i as f64 * 0.7) * k;
            self.puffs.push(Puff { at, velocity: along * 14.0 * k, drag: 4.0, life: 0.13, radius: [(1.1 - i as f32 * 0.16) * s, 1.3 * s], tint: [Tint::glowing(1.0, 0.62, 0.24, 0.95), FIRE.faded(0.0)], ..default() });
        }
        for _ in 0..(5.0 + 9.0 * k) as usize {
            let velocity = shooter.velocity * 0.6 + along * between(&mut self.random, 3.0, 30.0) * k + scatter(&mut self.random) * 3.5 * k + WIND;
            let life = (between(&mut self.random, 1.2, 3.4) * k.sqrt()) as f32;
            self.puffs.push(Puff { at: muzzle + along * k, velocity, drag: 2.6, lift: 0.3, life, radius: [0.5 * s, 2.8 * s], tint: [Tint::new(0.62, 0.61, 0.59, 0.42), Tint::new(0.74, 0.75, 0.77, 0.0)], ..default() });
        }
        if muzzle.y - ground.max(0.0) < 3.5 * k + 1.0 {
            for _ in 0..(10.0 * k) as usize {
                let side = scatter(&mut self.random).with_y(0.0) * 9.0 * k + along.with_y(0.0) * 5.0 * k;
                let at = (muzzle + along * k * 2.0).with_y(ground.max(0.0) + 0.3) + side * 0.1;
                let life = between(&mut self.random, 1.2, 2.6) as f32;
                let tint = if ground < 0.0 { [FOAM.faded(0.5), FOAM.faded(0.0)] } else { DUST };
                self.puffs.push(Puff { at, velocity: side + DVec3::Y * 0.8, drag: 2.4, life, radius: [0.5 * s, 2.6 * s], tint, ..default() });
            }
        }
    }

    /// Fireball of about the given radius, with what the surface below adds to it.
    fn explode(&mut self, at: DVec3, size: f64, surface: f64, on_water: bool) {
        let s = size as f32;
        if at.y < -SMOTHERED {
            return self.explode_below(at, size);
        }
        self.puffs.push(Puff { at, life: 0.14, radius: [s * 2.2, s * 3.2], tint: [Tint::glowing(1.0, 0.86, 0.62, 1.0), FIRE.faded(0.0)], ..default() });
        for _ in 0..9 {
            let velocity = scatter(&mut self.random) * size * 2.4 + DVec3::Y * size * 0.3;
            let life = between(&mut self.random, 0.5, 1.1) as f32;
            self.puffs.push(Puff { at: at + scatter(&mut self.random) * size * 0.3, velocity, drag: 1.8, life, radius: [s * 0.35, s * 1.0], tint: [Tint::glowing(1.0, 0.56, 0.16, 0.95), Tint::new(0.10, 0.08, 0.07, 0.0)], ..default() });
        }
        for _ in 0..8 {
            let velocity = scatter(&mut self.random) * size * 1.5 + DVec3::Y * size * 0.35 + WIND;
            let life = between(&mut self.random, 3.5, 7.5) as f32;
            self.puffs.push(Puff { at: at + scatter(&mut self.random) * size * 0.5, velocity, drag: 0.8, lift: 0.3, life, radius: [s * 0.5, s * 2.1], tint: [Tint::new(0.13, 0.125, 0.12, 0.7), Tint::new(0.36, 0.36, 0.38, 0.0)], ..default() });
        }
        for _ in 0..12 {
            let velocity = scatter(&mut self.random) * size * 9.0 + DVec3::Y * size;
            let life = between(&mut self.random, 0.6, 1.5) as f32;
            self.puffs.push(Puff { at, velocity, drag: 0.5, lift: -9.8, life, radius: [0.025 * s; 2], tint: [Tint::glowing(1.0, 0.7, 0.3, 1.0), FIRE.faded(0.0)], streak: 0.06, ..default() });
        }
        let low = at.y - surface < size * 1.2;
        if on_water || (low && surface <= 0.0) {
            self.splash(at, size);
        } else if low {
            for _ in 0..10 {
                let side = scatter(&mut self.random).with_y(0.0) * size * 3.0;
                let velocity = side + DVec3::Y * between(&mut self.random, 0.6, 2.4) * size + WIND;
                let life = between(&mut self.random, 3.0, 6.0) as f32;
                self.puffs.push(Puff { at: at.with_y(surface + 0.5), velocity, drag: 1.4, lift: -0.8, life, radius: [s * 0.4, s * 1.7], tint: [Tint::new(0.25, 0.20, 0.13, 0.75), Tint::new(0.42, 0.37, 0.29, 0.0)], ..default() });
            }
        }
    }

    /// Bubble of gas in the water that breaks up while it rises, and the column that it throws up, which is lower the deeper it was.
    fn explode_below(&mut self, at: DVec3, size: f64) {
        let s = size as f32;
        for _ in 0..26 {
            let out = scatter(&mut self.random);
            let life = between(&mut self.random, 1.5, 4.5) as f32;
            let tint = Tint::new(0.62, 0.80, 0.86, 0.55);
            self.puffs.push(Puff { at: at + out * size * 0.4, velocity: out * size * 2.2, drag: 2.4, lift: 1.6, life, radius: [s * 0.25, s * 0.9], tint: [tint, tint.faded(0.0)], ..default() });
        }
        let left = (at.y / 30.0).exp();
        if left > 0.1 {
            self.splash(at, 1.4 * size * left);
        }
    }

    /// Column of spray with foam around its foot.
    fn splash(&mut self, at: DVec3, size: f64) {
        let s = size as f32;
        let fastest = (2.0 * 9.8 * size * 5.0).sqrt();
        for i in 0..16 {
            let up = fastest * (0.35 + 0.65 * i as f64 / 15.0);
            let velocity = DVec3::Y * up + scatter(&mut self.random).with_y(0.0) * size * 0.5;
            let place = at.with_y(0.0) + scatter(&mut self.random).with_y(0.0) * size * 0.4;
            let clear = Tint { alpha: 0.0, ..FOAM };
            self.puffs.push(Puff { at: place, velocity, lift: -9.8, life: (2.0 * up / 9.8) as f32, radius: [s * 0.28, s * 0.85], tint: [FOAM, clear], streak: 0.12, ..default() });
        }
        for _ in 0..7 {
            let offset = scatter(&mut self.random).with_y(0.0) * size;
            let life = between(&mut self.random, 5.0, 10.0) as f32;
            self.puffs.push(Puff { at: at.with_y(0.3) + offset, velocity: offset * 0.25, drag: 0.3, life, radius: [s * 0.7, s * 2.4], tint: [FOAM.faded(0.8), Tint { alpha: 0.0, ..FOAM }], flat: true, ..default() });
        }
    }

    /// Trails, fires and wakes of units, which last as long as their cause.
    fn accompany(&mut self, session: &Session, unit: &Unit, now: f64, dt: f64) {
        let (position, attitude) = session.shown(unit);
        let place = |at: DVec3| position + attitude * at;
        let surface = || session.world.terrain.surface(position.x, position.z);
        let damage = 1.0 - unit.health / unit.kind.def.health;
        if position.y < 0.0 && self.dry.remove(&unit.id) {
            self.splash(position, 0.9);
        }
        match &unit.kind.def.motion {
            // Bubbles rise from a torpedo that runs near the surface.
            Motion::Torpedo(_) if unit.alive() && position.y < 0.0 => {
                let tint = WAKE.tint.map(|t| t.faded((1.2 + position.y / 25.0).clamp(0.0, 1.0) as f32));
                self.feed(unit.id, TrailStyle { interval: 0.4, life: 16.0, radius: 0.45, growth: 0.12, tint, ..WAKE }, position.with_y(0.25), now);
            }
            // Those of a noisemaker boil at the surface.
            Motion::Cloud(_) if position.y < 0.0 && position.y > -FOAMS => {
                for _ in 0..beats(now, dt, 6.0) {
                    let at = position.with_y(0.25) + scatter(&mut self.random).with_y(0.0) * 4.0;
                    let tint = FOAM.faded((1.0 + position.y / FOAMS) as f32 * 0.8);
                    self.puffs.push(Puff { at, life: 2.5, radius: [0.4, 2.2], tint: [tint, tint.faded(0.0)], flat: true, ..default() });
                }
            }
            Motion::Missile(m) if unit.alive() && unit.input("power").unwrap_or(0.0) > 0.0 => {
                // Engines that hold a speed are jets, which hardly smoke.
                let mut left = now - unit.born;
                let stage = m.stages.iter().find(|s| {
                    left -= *s.time;
                    left < 0.0
                });
                let style = match stage.or(m.stages.last()) {
                    Some(s) if s.speed.is_some() => JET,
                    _ if unit.class() == Class::Shell => SALVO,
                    _ => ROCKET,
                };
                self.feed(unit.id, style, place(nozzle(unit)), now);
            }
            Motion::Helicopter(h) if unit.alive() => {
                self.downwash(session, unit, h.rotor.at - h.center, *h.rotor.radius, now, dt);
                if damage > 0.3 {
                    self.feed(unit.id, LEAK, place(nozzle(unit)), now);
                }
            }
            Motion::Aircraft(_) | Motion::Helicopter(_) => {
                let flying = position.y > surface() + 4.0;
                if !unit.alive() && flying {
                    self.feed(unit.id, FALL, position, now);
                    for _ in 0..beats(now, dt, 14.0) {
                        let velocity = unit.velocity * 0.75 + scatter(&mut self.random) * 3.0;
                        self.puffs.push(Puff { at: position + scatter(&mut self.random) * 1.2, velocity, drag: 1.0, life: 0.6, radius: [2.2, 0.8], tint: [FIRE, FIRE.faded(0.0)], ..default() });
                    }
                } else if unit.alive() && damage > 0.3 {
                    self.feed(unit.id, LEAK, place(nozzle(unit)), now);
                } else if !unit.alive() {
                    self.burn(unit, &[position], 1.0, 0.45, now, dt);
                }
            }
            Motion::Ship(s) => {
                let speed = unit.velocity.with_y(0.0).length();
                if sunk(unit) >= 1.0 {
                    if let Some(mast) = unit.masts().next().filter(|_| speed > 1.0 && unit.alive()) {
                        let tint = WAKE.tint.map(|t| t.faded((speed / 5.0).min(1.0) as f32));
                        self.feed(unit.id, TrailStyle { interval: 0.4, life: 14.0, radius: 0.5, growth: 0.25, tint, ..WAKE }, mast.with_y(0.25), now);
                    }
                } else if speed > 1.5 && position.y > -*s.draft && unit.hovers().is_none_or(|height| height <= 0.0) {
                    self.wake(session, unit, [*s.beam, *s.length], 12.0, now, dt);
                }
                if unit.alive() {
                    self.blow_out(session, unit, [*s.beam, *s.length], now, dt);
                }
                let funnels = unit.kind.model.iter().filter(|_| unit.alive()).flat_map(|m| &m.mounts).filter(|(name, _)| name.starts_with("funnel"));
                let size = (*s.length / 130.0).clamp(0.25, 1.3);
                for (_, funnel) in funnels {
                    for _ in 0..beats(now, dt, 2.0) {
                        let velocity = unit.velocity * 0.4 + attitude * funnel.direction * between(&mut self.random, 4.0, 6.0) * size.sqrt() + WIND + scatter(&mut self.random) * 0.6 * size;
                        let radius = [1.2, 6.0].map(|r| (r * size) as f32);
                        self.puffs.push(Puff { at: place(funnel.at - unit.kind.center), velocity, drag: 0.3, life: 4.5, radius, tint: [Tint::new(0.20, 0.20, 0.21, 0.20), Tint::new(0.4, 0.4, 0.42, 0.0)], ..default() });
                    }
                }
                self.burn(unit, &fires(unit, place), if unit.alive() { damage } else { 1.0 }, size, now, dt);
            }
            Motion::Vehicle(v) => {
                let middle = place(DVec3::Y * unit.kind.hull.high.y * 0.5);
                if !unit.alive() {
                    return self.burn(unit, &[middle], 1.0, 0.45, now, dt);
                }
                // A tank that is hardly scratched does not smoke.
                self.burn(unit, &[middle], damage - 0.2, 0.25, now, dt);
                if matches!(&unit.motion, MotionState::Vehicle(state) if state.is_afloat() && state.speed.abs() > 0.4) {
                    self.wake(session, unit, [*v.width, *v.length], 3.0, now, dt);
                }
                self.churn(session, unit, [*v.width * 0.4, *v.length * 0.45], now, dt);
                let effort = unit.drive.throttle.abs().max(unit.velocity.length() / *v.max_speed).min(1.0);
                for (_, pipe) in unit.kind.model.iter().flat_map(|m| &m.mounts).filter(|(name, _)| name.starts_with("exhaust")) {
                    for _ in 0..beats(now, dt, 4.0 + 8.0 * effort) {
                        let velocity = unit.velocity * 0.6 + attitude * pipe.direction * 2.5 + DVec3::Y * 0.8 + WIND * 0.5 + scatter(&mut self.random) * 0.4;
                        let alpha = 0.10 + 0.22 * effort as f32;
                        self.puffs.push(Puff { at: place(pipe.at - unit.kind.center), velocity, drag: 0.9, lift: 0.4, life: 1.6, radius: [0.16, 1.1], tint: [Tint::new(0.17, 0.17, 0.18, alpha), Tint::new(0.42, 0.42, 0.44, 0.0)], ..default() });
                    }
                }
            }
            Motion::Fixed(_) => self.burn(unit, &[position + DVec3::Y * 4.0], if unit.alive() { damage } else { 1.0 }, 0.6, now, dt),
            _ => {}
        }
    }

    /// Wake of a hull with a width and a length that is strongest from a speed on, and weaker the deeper a submarine has sunk. It begins at the end that moves last, and only the bow throws waves aside.
    fn wake(&mut self, session: &Session, unit: &Unit, [beam, length]: [f64; 2], full: f64, now: f64, dt: f64) {
        let (position, attitude) = session.shown(unit);
        let place = |at: DVec3| position + attitude * at;
        let speed = unit.velocity.with_y(0.0).length();
        let astern = unit.velocity.dot(unit.forward()) < 0.0;
        let strength = ((speed / full).min(1.0) * (1.0 - sunk(unit))) as f32;
        let tint = WAKE.tint.map(|t| t.faded(strength));
        let (half, end) = (length / 2.0, if astern { -0.93 } else { 0.93 });
        self.feed(unit.id, TrailStyle { radius: beam as f32 * 0.42, tint, ..WAKE }, place(DVec3::Z * half * end).with_y(0.25), now);
        for _ in 0..if astern { 0 } else { beats(now, dt, 5.0) } {
            for side in [-1.0, 1.0] {
                let at = place(DVec3::new(side * beam * 0.16, 0.0, -half * between(&mut self.random, 0.7, 0.88))).with_y(0.3);
                let velocity = attitude * DVec3::X * side * speed * 0.16 + unit.velocity * 0.15;
                let beam = beam as f32;
                self.puffs.push(Puff { at, velocity, drag: 0.4, life: 5.0, radius: [beam * 0.08, beam * 0.30], tint: [FOAM.faded(0.9 * strength), Tint { alpha: 0.0, ..FOAM }], flat: true, ..default() });
            }
        }
    }

    /// Dust or spray that a rotor near the ground blows outward in a ring.
    fn downwash(&mut self, session: &Session, unit: &Unit, hub: DVec3, radius: f64, now: f64, dt: f64) {
        /// Height of the rotor in radii up to which its wind is felt on the ground.
        const REACH: f64 = 3.0;
        let (position, attitude) = session.shown(unit);
        let (hub, terrain) = (position + attitude * hub, &session.world.terrain);
        let height = (hub.y - terrain.surface(hub.x, hub.z)) / radius;
        // A parked helicopter whose blades hardly carry anything raises nothing.
        let lift = unit.hover().map_or(0.0, |s| s.effort * s.rotor);
        let strength = (1.0 - height / REACH) * (lift / 0.5).min(1.0) * (1.0 - unit.velocity.with_y(0.0).length() / 30.0).max(0.0);
        if strength <= 0.05 {
            return;
        }
        // The player looks through the own dust.
        let clear = if unit.id == session.world.player() { 0.7 } else { 1.0 };
        for _ in 0..beats(now, dt, 90.0 * strength) {
            let angle = between(&mut self.random, 0.0, std::f64::consts::TAU);
            let out = DVec3::new(angle.cos(), 0.0, angle.sin());
            let at = hub + out * radius * between(&mut self.random, 0.8, 1.3);
            let ground = terrain.ground(at.x, at.z);
            let velocity = out * between(&mut self.random, 9.0, 16.0) * strength + DVec3::Y * between(&mut self.random, 0.2, 1.4) + WIND * 0.5;
            let life = between(&mut self.random, 1.0, 2.2) as f32;
            let puff = Puff { at: at.with_y(ground.max(0.0) + 0.3), velocity, drag: 1.1, life, radius: [0.6, 3.2], ..default() };
            let faint = strength as f32 * clear;
            if ground < 0.0 {
                self.puffs.push(Puff { tint: [FOAM.faded(0.7 * faint), FOAM.faded(0.0)], life: life * 0.7, ..puff });
                self.puffs.push(Puff { at: at.with_y(0.15), velocity: out * 3.0, tint: [FOAM.faded(0.8 * faint), FOAM.faded(0.0)], flat: true, radius: [0.5, 2.6], ..puff });
                continue;
            }
            let share = dustiness(terrain, at.x, at.z).sqrt();
            if self.random.roll() < share {
                self.puffs.push(Puff { tint: DUST.map(|t| t.faded(0.8 * share as f32 * faint)), ..puff });
            }
        }
    }

    /// Spray or dust that the air under a hovercraft blows out on all sides, more of it at speed.
    fn blow_out(&mut self, session: &Session, unit: &Unit, [beam, length]: [f64; 2], now: f64, dt: f64) {
        let lift = unit.input("lift").unwrap_or(0.0);
        if lift < 0.3 {
            return;
        }
        let ((position, attitude), terrain) = (session.shown(unit), &session.world.terrain);
        let clear = if unit.id == session.world.player() { 0.6 } else { 1.0 };
        let pace = (unit.velocity.length() / 20.0).min(1.0);
        for _ in 0..beats(now, dt, (24.0 + 60.0 * pace) * lift) {
            // Most of it leaves behind.
            let angle = between(&mut self.random, 0.0, std::f64::consts::TAU);
            let out = DVec3::new(angle.sin(), 0.0, angle.cos() + 0.4 * pace);
            let at = position + attitude * DVec3::new(out.x * beam / 2.0, 0.0, out.z.clamp(-1.0, 1.0) * length / 2.0);
            let ground = terrain.ground(at.x, at.z);
            let velocity = attitude * out * between(&mut self.random, 3.0, 7.0) + unit.velocity * 0.35 + DVec3::Y * between(&mut self.random, 0.3, 1.6) + WIND * 0.5;
            let life = between(&mut self.random, 0.9, 2.0) as f32;
            let puff = Puff { at: at.with_y(ground.max(0.0) + 0.3), velocity, drag: 1.2, life, radius: [0.6, 2.8], ..default() };
            if ground < 0.0 {
                self.puffs.push(Puff { tint: [FOAM.faded(0.55 * clear), FOAM.faded(0.0)], life: life * 0.7, ..puff });
                continue;
            }
            let share = dustiness(terrain, at.x, at.z).sqrt();
            if self.random.roll() < share {
                self.puffs.push(Puff { tint: DUST.map(|t| t.faded(0.7 * share as f32 * clear)), ..puff });
            }
        }
    }

    /// Dust from the tracks or wheels of a vehicle, or spray in water, at the end that moves last.
    fn churn(&mut self, session: &Session, unit: &Unit, [side, end]: [f64; 2], now: f64, dt: f64) {
        let speed = unit.velocity.with_y(0.0).length();
        if speed < 1.5 {
            return;
        }
        let (position, attitude) = session.shown(unit);
        let end = if unit.velocity.dot(unit.forward()) < 0.0 { -end } else { end };
        let strength = (speed / 14.0).min(1.0) as f32;
        // The player looks through the own dust.
        let clear = if unit.id == session.world.player() { 0.55 } else { 1.0 };
        for x in [-side, side] {
            for _ in 0..beats(now, dt, 4.0 + 0.6 * speed) {
                let at = position + attitude * DVec3::new(x + between(&mut self.random, -0.3, 0.3), 0.0, end);
                let ground = session.world.terrain.ground(at.x, at.z);
                let velocity = unit.velocity * 0.25 + DVec3::Y * between(&mut self.random, 0.3, 1.2) + scatter(&mut self.random) * 0.8 + WIND * 0.6;
                let life = between(&mut self.random, 1.4, 3.2) as f32;
                let puff = Puff { at: at.with_y(ground.max(0.0) + 0.2), velocity, drag: 0.9, life, radius: [0.45, 1.1 + 1.6 * strength], ..default() };
                if ground < 0.0 {
                    self.puffs.push(Puff { tint: [FOAM.faded(0.8 * strength), FOAM.faded(0.0)], lift: -5.0, life: life * 0.35, ..puff });
                    continue;
                }
                // Little dust rises in fewer and fainter puffs.
                let share = dustiness(&session.world.terrain, at.x, at.z).sqrt();
                if self.random.roll() < share {
                    self.puffs.push(Puff { tint: DUST.map(|t| t.faded((0.2 + 0.4 * strength) * share as f32 * clear)), ..puff });
                }
            }
        }
    }

    fn feed(&mut self, unit: UnitId, style: TrailStyle, at: DVec3, now: f64) {
        let trail = self.trails.entry(unit).or_insert_with(|| Trail::new(style));
        trail.style = style;
        trail.feed(at, now);
    }

    /// Smoke and flames that grow with the damage. Fires that are under water only foam.
    fn burn(&mut self, unit: &Unit, places: &[DVec3], damage: f64, size: f64, now: f64, dt: f64) {
        if damage < 0.25 {
            return;
        }
        let s = size as f32;
        let count = ((damage * places.len() as f64).ceil() as usize).min(places.len());
        for place in &places[..count] {
            if place.y < 0.0 {
                for _ in 0..beats(now, dt, if place.y > -12.0 { 3.0 } else { 0.0 }) {
                    let at = place.with_y(0.3) + scatter(&mut self.random).with_y(0.0) * size * 8.0;
                    self.puffs.push(Puff { at, life: 3.0, radius: [1.0 * s, 5.0 * s], tint: [FOAM.faded(0.6), Tint { alpha: 0.0, ..FOAM }], flat: true, ..default() });
                }
                continue;
            }
            for _ in 0..beats(now, dt, 3.0) {
                let velocity = unit.velocity * 0.4 + DVec3::Y * between(&mut self.random, 5.0, 9.0) + WIND * 1.6 + scatter(&mut self.random) * 1.5;
                let life = between(&mut self.random, 9.0, 15.0) as f32;
                self.puffs.push(Puff { at: *place + scatter(&mut self.random) * size, velocity, drag: 0.12, life, radius: [2.4 * s, 17.0 * s], tint: [Tint::new(0.035, 0.035, 0.04, 0.8), Tint::new(0.24, 0.24, 0.26, 0.0)], ..default() });
            }
            for _ in 0..beats(now, dt, if damage > 0.5 { 11.0 } else { 0.0 }) {
                let velocity = unit.velocity + DVec3::Y * between(&mut self.random, 3.0, 8.0) + scatter(&mut self.random) * 1.5;
                self.puffs.push(Puff { at: *place + scatter(&mut self.random) * size * 1.4, velocity, drag: 0.6, life: 0.7, radius: [2.6 * s, 0.7 * s], tint: [FIRE, FIRE.faded(0.0)], ..default() });
            }
        }
    }

    /// Adds everything to the picture of this frame.
    fn draw(&self, batch: &mut Batch, session: &Session) {
        let now = session.time();
        self.trails.values().for_each(|t| batch.trail(t, now));
        self.puffs.iter().chain(&self.gunfire).for_each(|p| batch.puff(p));
        self.draw_tracers(batch, session);
        for unit in session.world.units() {
            if let Motion::Cloud(c) = &unit.kind.def.motion {
                let (at, age) = (session.shown(unit).0, now - unit.born);
                if unit.kind.def.noise.is_some() {
                    bubbles(batch, at, unit.id, age, *c.lifetime);
                    continue;
                }
                chaff(batch, at, unit.id, age, *c.bloom, *c.lifetime);
                flares(batch, at, unit.id, age, *c.burns);
            }
            if let (Some((dive, _)), Motion::Ship(ship)) = (unit.dive(), &unit.kind.def.motion)
                && batch.eye.y > 0.0
            {
                let (position, attitude) = session.shown(unit);
                outline(batch, position, attitude * DVec3::NEG_Z, [*ship.length, *ship.beam], dive.sunk);
            }
            if self.shells.contains(&unit.id) && unit.alive() {
                let k = caliber(&unit.kind) as f32;
                let tint = Tint::glowing(1.0, 0.66, 0.28, 1.0);
                batch.puff(&Puff { at: session.shown(unit).0, velocity: unit.velocity, radius: [0.05 + 0.1 * k; 2], tint: [tint; 2], streak: 0.018, ..default() });
            }
        }
    }
}

/// Dark shape below the surface of a hull that dives, which fades with its depth.
fn outline(batch: &mut Batch, position: DVec3, forward: DVec3, [length, beam]: [f64; 2], sunk: f64) {
    let bow = forward.with_y(0.0).normalize_or(DVec3::NEG_Z);
    let strength = (sunk / 3.0).min(1.0) * 0.8 * (-sunk / 11.0).exp();
    if strength < 0.02 {
        return;
    }
    for (long, wide, share) in [(0.94, 0.5, 0.55), (0.72, 0.42, 0.6)] {
        let (way, tint) = (bow * (length * long - beam * wide * 2.0), Tint::new(0.004, 0.018, 0.034, (strength * share) as f32));
        batch.puff(&Puff { at: position.with_y(0.2) + way / 2.0, velocity: way, streak: 1.0, radius: [(beam * wide) as f32; 2], tint: [tint; 2], flat: true, ..default() });
    }
}

/// Share of a hull that dives that lies deeper than afloat, up to 1 when nothing but masts is above the water.
fn sunk(unit: &Unit) -> f64 {
    unit.dive().map_or(0.0, |(dive, spec)| (dive.sunk / *spec.top).min(1.0))
}

/// Way that a unit has moved in the picture since one of its guns fired at a place. With it, all rounds of a picture flash at the muzzle where it is shown, however far the unit has flown between them.
fn lag(session: &Session, shooter: &Unit, component: usize, from: DVec3) -> DVec3 {
    let (position, attitude) = session.shown(shooter);
    let muzzle = position + attitude * (shooter.attitude.inverse() * (shooter.muzzle(component).0 - shooter.position));
    // Several barrels count as one in their middle, so that only the way along the course tells the time.
    (muzzle - from).project_onto_normalized(shooter.velocity.try_normalize().unwrap_or(DVec3::NEG_Z)) * (shooter.velocity.length() > 1.0) as u8 as f64
}

/// Dust that vehicles raise at a place on land, relative to dry earth.
fn dustiness(terrain: &Terrain, x: f64, z: f64) -> f64 {
    /// Values for the pavement of airfields and for natural ground, which have no surface of their own.
    const PAVED: f64 = 0.03;
    const WILD: f64 = 0.6;
    if terrain.strips.iter().any(|s| is_paved(s, x, z)) {
        return PAVED;
    }
    let layout = terrain.layout();
    layout.surface_at(DVec2::new(x, z)).map_or(WILD, |i| layout.surfaces[i].value.dust)
}

/// Size of a shell relative to that of a tank gun: from its width, or else from its warhead, whose damage counts for solid shells and whose radius for explosive ones.
fn caliber(shell: &Kind) -> f64 {
    let warhead = shell.equipment.iter().find_map(|e| if let Spec::Warhead(w) = &e.spec { Some(w) } else { None });
    let guess = || warhead.map_or(0.0, |w| (w.damage / 70.0).cbrt().max(*w.radius / 14.0));
    shell.def.size.map_or_else(guess, |s| *s / 0.12).clamp(0.2, 2.5)
}

fn has_engine(unit: &Unit) -> bool {
    matches!(&unit.kind.def.motion, Motion::Missile(m) if !m.stages.is_empty())
}

/// Whether a unit goes on below the surface of the sea after its flight.
fn sinks(unit: &Unit) -> bool {
    matches!(&unit.kind.def.motion, Motion::Missile(m) if m.sinks.is_some())
}

/// Where the smoke of an engine leaves a unit, relative to its center: the mount `nozzle`, or the first flame.
fn nozzle(unit: &Unit) -> DVec3 {
    let mount = unit.kind.model.as_ref().and_then(|m| m.mounts.get("nozzle").or_else(|| m.mounts.get(&m.flames.values().next()?.mount)));
    mount.map_or(DVec3::ZERO, |m| m.at - unit.kind.center)
}

/// Places on a ship that burn first: lost components, then the others in the order of the definition.
fn fires(unit: &Unit, place: impl Fn(DVec3) -> DVec3) -> Vec<DVec3> {
    let mut mounted: Vec<(bool, DVec3)> = unit.equipment.iter().zip(&unit.kind.equipment).filter(|(_, e)| e.spec.mount().is_some()).map(|(state, e)| (state.working, e.mounts[0].at)).collect();
    mounted.sort_by_key(|(working, _)| *working);
    if mounted.is_empty() {
        mounted.push((true, DVec3::Y * extent(&unit.kind) * 0.05));
    }
    mounted.into_iter().take(4).map(|(_, at)| place(at)).collect()
}

/// Cloud of glittering strips.
fn chaff(batch: &mut Batch, at: DVec3, unit: UnitId, age: f64, bloom: f64, life: f64) {
    let radius = 2.0 + 11.0 * (1.0 - (-2.0 * age / bloom.max(0.1)).exp());
    let left = (1.0 - age / life).clamp(0.0, 1.0) as f32;
    batch.dot(at, radius as f32 * 0.9, Tint::new(0.80, 0.83, 0.86, 0.16 * left));
    let mut places = Random::new(unit.0 as u64);
    let mut flicker = Random::new((unit.0 as u64) << 32 | (age * 15.0) as u64);
    for _ in 0..22 {
        let p = DVec3::from_array(std::array::from_fn(|_| places.normal() * 0.45));
        let bright = flicker.roll() as f32;
        if bright > 0.45 {
            batch.dot(at + p * radius, 0.09, Tint::glowing(0.95, 0.97, 1.0, bright * left));
        }
    }
}

/// Bubbles that rise in a widening column from a noisemaker in the water.
fn bubbles(batch: &mut Batch, at: DVec3, unit: UnitId, age: f64, life: f64) {
    /// Speed of the bubbles in metres per second, and time in seconds for which each one is seen.
    const RISE: f64 = 1.8;
    const SEEN: f64 = 5.0;
    if at.y >= 0.0 {
        return;
    }
    let left = (4.0 * (1.0 - age / life)).clamp(0.0, 1.0) as f32;
    let mut random = Random::new((unit.0 as u64) << 16);
    for _ in 0..46 {
        let (start, x, z, size) = (random.roll() * SEEN, random.normal(), random.normal(), random.roll());
        if start > age {
            continue;
        }
        let since = (age - start).rem_euclid(SEEN);
        let place = at + DVec3::new(x, 0.0, z) * (0.3 + 0.35 * since) + DVec3::Y * RISE * since;
        if place.y < 0.0 {
            batch.dot(place, (0.10 + 0.22 * size + 0.05 * since) as f32, Tint::new(0.72, 0.86, 0.90, 0.5 * left * (1.0 - since / SEEN) as f32));
        }
    }
}

/// Burning flares that fall out of a cloud, each with a glow around it and a trail of smoke above.
fn flares(batch: &mut Batch, at: DVec3, unit: UnitId, age: f64, burns: f64) {
    if age >= burns {
        return;
    }
    let left = (4.0 * (1.0 - age / burns)).min(1.0) as f32;
    let mut places = Random::new((unit.0 as u64) << 8);
    let mut flicker = Random::new((unit.0 as u64) << 33 | (age * 30.0) as u64);
    for _ in 0..3 {
        let out = DVec3::new(places.normal(), 0.3 * places.normal(), places.normal()) * 7.0;
        let place = |age: f64| at + out * (1.0 - (-1.5 * age).exp()) - DVec3::Y * 5.0 * age * age.min(1.5);
        let strength = left * (0.75 + 0.25 * flicker.roll() as f32);
        for i in 1..6 {
            let before = i as f64 * 0.16;
            if before < age {
                batch.dot(place(age - before), 0.5 + 0.25 * i as f32, Tint::new(0.75, 0.74, 0.72, 0.30 * left * (1.0 - i as f32 / 6.0)));
            }
        }
        batch.dot(place(age), 3.4, Tint::glowing(1.0, 0.55, 0.22, 0.35 * strength));
        batch.dot(place(age), 0.8, Tint::glowing(1.0, 0.93, 0.78, strength));
    }
}

/// The entity of the common mesh.
#[derive(Component)]
struct Smoke;

pub struct EffectsPlugin;

impl Plugin for EffectsPlugin {
    fn build(&self, app: &mut App) {
        app.world_mut().resource_mut::<Assets<Shader>>().insert(SHADER.id(), Shader::from_wesl(include_str!("../../assets/effects.wesl"), "kazakiri/effects.wesl")).unwrap();
        app.add_plugins(MaterialPlugin::<SpriteMaterial>::default())
            .init_resource::<Effects>()
            .add_systems(OnEnter(Screen::Mission), prepare.after(begin))
            .add_systems(Tick, (|session: Res<Session>, viewpoint: Res<Viewpoint>, mut effects: ResMut<Effects>| effects.step(&session, viewpoint.0), report_losses))
            .add_systems(Update, draw.in_set(Stage::Place));
    }
}

/// Tells the scenery which trees have been run over, and which things have fallen or were destroyed.
fn report_losses(session: Res<Session>, mut fallen: ResMut<FallenTrees>, mut changed: ResMut<ChangedThings>) {
    let (felled, losses) = (session.world.felled(), session.world.statics().losses());
    if felled.falls().len() != fallen.0.falls().len() {
        fallen.0 = felled.clone();
    }
    if losses.len() != changed.0.log().len() {
        changed.0.follow(losses);
    }
}

fn prepare(mut commands: Commands, mut effects: ResMut<Effects>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<SpriteMaterial>>) {
    *effects = Effects::default();
    let empty = Batch::new(&Origin::default(), DVec3::ZERO, Vec3::Y).mesh();
    commands.spawn((Smoke, Mesh3d(meshes.add(empty)), MeshMaterial3d(materials.add(SpriteMaterial {})), NoFrustumCulling, NotShadowCaster, NotShadowReceiver, DespawnOnExit(Screen::Mission)));
}

fn draw(session: Res<Session>, effects: Res<Effects>, (origin, hour): (Res<Origin>, Res<Hour>), (viewpoint, view, posts): (Res<Viewpoint>, Res<View>, Res<Posts>), sun: Query<&Transform, With<DirectionalLight>>, camera: Single<(&Camera, &Projection), With<Camera3d>>, smoke: Single<&Mesh3d, With<Smoke>>, mut meshes: ResMut<Assets<Mesh>>) {
    let sun = sun.iter().next().map_or(Vec3::Y, |t| t.back().as_vec3());
    let mut batch = Batch::new(&origin, viewpoint.0, sun);
    if let (Projection::Perspective(p), Some(size)) = (camera.1, camera.0.physical_viewport_size()) {
        batch.pixel = 2.0 * (p.fov / 2.0).tan() / size.y as f32;
    }
    batch.inside = view.inside(&session, &posts).then(|| session.world.player());
    let shown = match view.subject {
        Subject::Player => session.player(),
        Subject::Unit(id) => session.world.get(id),
        Subject::Place { .. } => None,
    };
    batch.carried = shown.map_or(DVec3::ZERO, |u| u.velocity);
    batch.light = hour.light;
    if let Some(visibility) = hour.lamps {
        for strip in &session.world.terrain.strips {
            lamps(strip).for_each(|[x, z]| batch.lamp(strip.place(x, z) + DVec3::Y * 0.6, RUNWAY_LAMP, visibility));
        }
    }
    effects.draw(&mut batch, &session);
    let _ = meshes.insert(smoke.0.id(), batch.mesh());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::{afloat, ashore};
    use kazakiri_sim::{Drive, Order};

    #[test]
    fn steady_rates_do_not_depend_on_the_length_of_frames() {
        for frames in [30.0, 60.0, 144.0] {
            let total: usize = (1..=(10.0 * frames) as usize).map(|i| beats(i as f64 / frames, 1.0 / frames, 7.0)).sum();
            assert!((69..=71).contains(&total), "{total} at {frames} frames per second");
        }
    }

    fn effects_after(at: DVec3, on_water: bool, surface: f64, seconds: f64) -> Effects {
        let mut effects = Effects::default();
        effects.explode(at, 6.0, surface, on_water);
        for _ in 0..(seconds * 60.0) as usize {
            effects.puffs.retain_mut(|p| p.step(1.0 / 60.0));
        }
        effects
    }

    #[test]
    fn explosions_on_water_throw_up_a_column() {
        let highest = |e: &Effects| e.puffs.iter().map(|p| p.at.y).fold(f64::MIN, f64::max);
        let water = effects_after(DVec3::Y, true, 0.0, 1.2);
        let air = effects_after(DVec3::Y * 900.0, false, 0.0, 1.2);
        assert!(water.puffs.iter().any(|p| p.flat) && !air.puffs.iter().any(|p| p.flat));
        assert!(highest(&water) > 18.0, "{:.0} m", highest(&water));
    }

    /// Drives the player's unit for some seconds and shows what follows from it.
    fn driven(session: &mut Session, throttle: f64, seconds: f64) -> Effects {
        let mut effects = Effects::default();
        let own = session.world.player();
        for _ in 0..(seconds * 30.0) as usize {
            session.order(own, Order::Drive(Drive { throttle, ..default() }));
            session.advance(1.0 / 30.0);
            effects.step(session, DVec3::ZERO);
        }
        effects
    }

    #[test]
    fn only_moving_units_leave_something_behind() {
        let dust = |e: &Effects| e.puffs.iter().filter(|p| p.tint[0].color == DUST[0].color).count();
        let mut session = ashore();
        assert_eq!(dust(&driven(&mut session, 0.0, 3.0)), 0);
        assert!(dust(&driven(&mut session, 1.0, 6.0)) > 20);

        let mut session = afloat();
        let ship = session.world.player();
        let foam = |e: &Effects| e.puffs.iter().filter(|p| p.flat).count();
        let moving = driven(&mut session, 0.5, 6.0);
        assert!(moving.trails.contains_key(&ship) && foam(&moving) > 10);
        driven(&mut session, 0.0, 400.0);
        assert!(session.player().unwrap().velocity.length() < 1.0);
        let still = driven(&mut session, 0.0, 6.0);
        assert!(!still.trails.contains_key(&ship) && foam(&still) == 0, "a ship at rest makes waves");
    }

    #[test]
    fn dust_depends_on_the_ground_below() {
        let terrain = crate::tests::ready::terrain(&kazakiri_testing::library(), "std:lowlands");
        let strip = &terrain.strips[0];
        let on = |right: f64, back: f64| {
            let p = strip.place(right, back);
            dustiness(&terrain, p.x, p.z)
        };
        assert!(on(0.0, 0.0) < 0.1 && on(strip.half_width + 60.0, 0.0) < 0.1, "runways and taxiways are paved");
        assert!(on(-strip.half_width - 60.0, 0.0) > 0.2, "the grass beside them is not");
        let layout = terrain.layout();
        let middle = |name: &str| {
            let road = layout.roads.iter().find(|r| layout.surfaces[r.surface].id.0 == name).unwrap();
            let p = road.points[road.points.len() / 2].at;
            dustiness(&terrain, p.x, p.z)
        };
        assert!(middle("std:country_road") < 0.1 && middle("std:gravel_road") > 0.4);
    }

    #[test]
    fn cannons_flash_and_their_shells_glow() {
        let mut session = ashore();
        let tank = session.world.player();
        let mut effects = Effects::default();
        let mut launched = None;
        for i in 0..120 {
            session.order(tank, Order::Aim(Some(DVec3::new(0.0, -0.004, -1.0))));
            if i == 110 {
                session.order(tank, Order::Launch("gun".into()));
            }
            session.advance(1.0 / 60.0);
            effects.step(&session, DVec3::ZERO);
            launched = session.events.iter().find_map(|e| if let Event::Launched { unit, .. } = e { Some(*unit) } else { None }).or(launched);
        }
        let shell = session.world.get(launched.expect("the cannon has fired")).unwrap();
        assert!(effects.shells.contains(&shell.id) && !effects.puffs.is_empty());
        assert!(effects.puffs.iter().filter(|p| p.source == Some(tank)).count() > 10, "the smoke belongs to the tank");
        assert!((caliber(&shell.kind) - 1.0).abs() < 1e-6, "the size of the shell decides about the flash");
        assert!(caliber(&session.player().unwrap().kind) < 0.3, "without a size and a warhead little is left");
    }

    #[test]
    fn explosions_end() {
        assert!(!effects_after(DVec3::ZERO, true, 0.0, 3.0).puffs.is_empty());
        assert!(effects_after(DVec3::ZERO, true, 0.0, 15.0).puffs.is_empty());
    }

    #[test]
    fn equal_flights_look_equal() {
        let places = || effects_after(DVec3::new(3.0, 1.0, 2.0), false, 0.0, 0.5).puffs.iter().map(|p| p.at).collect::<Vec<_>>();
        assert_eq!(places(), places());
    }
}
