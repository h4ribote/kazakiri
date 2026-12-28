//! Automatic pilots, and the orders that automatic captains and drivers share with them: they follow routes and carry out attacks with the same controls and launches that a human has.

mod attack;
mod evade;
mod fight;
mod ground;
mod guide;
mod hover;
mod land;
mod rescue;
mod route;
mod sneak;
mod stalk;

pub use guide::orbit_radius;
pub use land::{Approach, Field, Landing, SLOPE, TOUCHDOWN};
pub(crate) use land::runway_needed;
pub(crate) use attack::{LAUNCH_SHARE, STALE};
pub(crate) use route::circle;

use crate::air;
use crate::deck::Act;
use crate::evasion::Alarm;
use crate::flight::Controls;
use crate::picture::{Contact, ContactId, Threat};
use crate::ship::beach::Stage;
use crate::ship::{Chase, Dodge, heading};
use crate::unit::{MotionState, Unit, UnitId};
use crate::vehicle::driver::Driver;
use crate::world::World;
use evade::{Danger, escape, evade, hides_heat};
use fight::{Fight, Way, is_armed};
use glam::DVec3;
use ground::taxi;
use hover::Swerve;
use kazakiri_data::unit::component::{Launcher, RadarRole};
use kazakiri_data::unit::{Class, Component};
use rescue::rescue;
use route::{navigate, pace};
use stalk::Stalk;

/// Height above the ground at which a takeoff is over.
const TAKEOFF_HEIGHT: f64 = 120.0;
/// Altitude below the horizon of radars, for attacks and for escapes from missiles.
const LOW: f64 = 45.0;
/// Distance to the ground that is kept in low flight.
const LOW_CLEARANCE: f64 = 45.0;
/// Slope of descents on a route.
const DIVE: f64 = 0.2;
/// Speed of attacks and escapes relative to that of sound.
const ATTACK_MACH: f64 = 0.85;
/// Largest angle by which the autopilot is led around at once. Hard turns are for evasions, because they throw the aircraft up into view.
const GENTLE: f64 = 0.2;
/// Time between two releases of chaff while a missile is near, and while only a fire radar looks at the aircraft.
const CHAFF_INTERVAL: f64 = 1.5;
const CHAFF_RESERVE: f64 = 6.0;

/// Orders of a unit that no human controls, and how far they are carried out.
#[derive(Clone, Debug, Default)]
pub struct Orders {
    pub given: kazakiri_data::mission::Orders,
    /// Index of the next point of the route.
    pub next: usize,
    phase: Phase,
    /// Place around which an aircraft without a destination waits.
    waiting: Option<DVec3>,
    /// Time from which chaff may be released again.
    chaff: f64,
    /// Progress of the fights with other aircraft.
    fight: Fight,
    /// The unit that a ship hunts, with the place where it was last seen.
    pub(crate) sought: Option<(UnitId, DVec3)>,
    /// Progress of a ship or a submarine that hunts in a zone.
    pub(crate) chase: Chase,
    /// Where a ship has laid its last mine.
    pub(crate) laid: Option<DVec3>,
    /// Attack on a ship by missiles.
    pub(crate) alarm: Alarm,
    /// The same by torpedoes.
    pub(crate) dodge: Dodge,
    /// How far a ship has landed on its beach.
    pub(crate) landing: Stage,
    /// Progress of the driver of a vehicle.
    pub(crate) driver: Driver,
    /// The aircraft goes to its airfield, because its fuel or its weapons are used up. A helicopter that has had enough of a fight does so as well.
    homeward: bool,
    /// Place on the deck of a ship that a helicopter has chosen.
    berth: Option<(UnitId, String)>,
    /// Fight of a helicopter from cover.
    stalk: Stalk,
    /// How a helicopter evades a missile.
    swerve: Option<Swerve>,
}

#[derive(Clone, Debug, Default, PartialEq)]
enum Phase {
    #[default]
    Follow,
    /// Rolls to the beginning of its takeoff.
    LineUp { heading: f64 },
    /// Rolls and climbs straight ahead.
    Takeoff { heading: f64 },
    /// Flies toward a target and launches the given number of missiles.
    Attack { target: ContactId, launches: u32 },
    /// Fights with another aircraft, as `Orders::fight` tells.
    Fight { target: ContactId },
    /// Flies away from the place of a target until the result of the attack is known.
    Escape { from: DVec3, until: f64 },
    /// Runs from a fire radar, or crosses the line of sight of a missile that is near.
    Evade { danger: Danger, until: f64 },
}

impl Orders {
    pub fn new(given: kazakiri_data::mission::Orders) -> Orders {
        Orders { given, ..Orders::default() }
    }

    /// Whether an aircraft on the ground has a reason to take off.
    fn lead_away(&self) -> bool {
        let given = &self.given;
        given.route.is_some() || given.orbit.is_some() || !given.attack.is_empty() || given.hunt.is_some() || given.escort.is_some()
    }
}

/// Where an aircraft shall fly.
struct Leg {
    /// Horizontal direction.
    direction: DVec3,
    altitude: f64,
    speed: f64,
    clearance: f64,
    /// Steepest slope of a descent.
    dive: f64,
    /// Largest angle between the present path and the direction given to the autopilot.
    turn: f64,
}

/// Everything that a pilot does in one moment.
struct Decision {
    controls: Controls,
    orders: Orders,
    target: Option<ContactId>,
    launches: Vec<usize>,
    /// Gun that fires until the next moment, and its target.
    fire: Option<(usize, ContactId)>,
    /// Position of the switch of jammers.
    jam: bool,
    /// The search radars stay silent, because others report the target.
    silent: bool,
}

pub(crate) fn launchers(unit: &Unit) -> impl Iterator<Item = (usize, &Launcher)> {
    unit.kind.equipment.iter().enumerate().filter(|(i, _)| unit.equipment[*i].active() && unit.equipment[*i].count > 0).filter_map(|(i, e)| if let Component::Launcher(l) = &e.spec { Some((i, l)) } else { None })
}

impl World {
    /// Decides about course, speed and attacks of every unit without a human.
    pub(crate) fn steer(&mut self) {
        let guided: Vec<(UnitId, bool)> = self.units.iter().filter(|u| u.alive() && u.manned && (u.controls.course.is_some() || u.controls.landing.is_some())).map(|u| (u.id, u.controls.landing.is_some())).collect();
        for (id, lands) in guided {
            match self.get(id).unwrap().motion {
                MotionState::Helicopter(_) => self.fly_helicopter(id),
                _ if lands => self.land_for_human(id),
                _ => self.guide(id),
            }
        }
        let ids: Vec<UnitId> = self.units.iter().filter(|u| u.alive() && !u.manned).map(|u| u.id).collect();
        for id in ids {
            match self.get(id).unwrap().motion {
                MotionState::Aircraft(_) => {
                    let threats = self.threats(id);
                    self.fly(id, &threats);
                }
                MotionState::Helicopter(_) => self.fly_helicopter(id),
                MotionState::Ship(_) => self.sail(id),
                _ => {}
            }
        }
        self.drive_by_orders();
    }

    /// Targets of the orders to attack that have appeared and that the unit has not seen perish.
    pub(crate) fn assigned<'a>(&'a self, unit: &'a Unit) -> impl Iterator<Item = UnitId> + 'a {
        unit.orders.given.attack.iter().filter_map(|name| self.progress.appeared.get(name).copied()).filter(|id| !unit.senses.lost.contains(id))
    }

    /// Those of them that the unit knows a place of and that are not under water.
    pub(crate) fn attackable<'a>(&'a self, unit: &'a Unit) -> impl Iterator<Item = &'a Contact> {
        self.assigned(unit).filter_map(|id| self.known(unit.id).iter().find(|c| c.unit == id && !c.under))
    }

    /// Moves the index of the route on at points that count as reached. Returns the point to go to, or `None` behind the last one.
    pub(crate) fn next_point(&self, orders: &mut Orders, reached: impl Fn(DVec3) -> bool) -> Option<DVec3> {
        let route = self.progress.mission.routes.get(orders.given.route.as_ref()?)?;
        let place = |i: usize| {
            let (x, z) = route.points[i].xz();
            DVec3::new(x, 0.0, z)
        };
        if orders.next < route.points.len() && reached(place(orders.next)) {
            orders.next += 1;
        }
        if orders.next >= route.points.len() && route.repeat {
            orders.next = 0;
        }
        (orders.next < route.points.len()).then(|| place(orders.next))
    }

    /// Flies an aircraft for one moment.
    pub(crate) fn fly(&mut self, id: UnitId, threats: &[Threat]) {
        let decision = self.decide_flight(self.get(id).unwrap(), threats);
        let unit = self.get_mut(id).unwrap();
        let kind = unit.kind.clone();
        for (i, (state, e)) in unit.equipment.iter_mut().zip(&kind.equipment).enumerate() {
            // Without a threat a jammer returns to its state in the orders or in the definition. Those that the logic switches are left alone.
            if let Component::Jammer(j) = &e.spec
                && !kind.program.switches(i)
            {
                state.on = decision.jam || decision.orders.given.switches.get(&e.name).copied().unwrap_or(j.on);
            }
            if matches!(&e.spec, Component::Radar(r) if r.role == RadarRole::Search && r.quiet_beyond.is_none()) {
                // A switch that the orders name wins, and a radar with a rule of its own keeps to that.
                state.hushed = decision.silent && !decision.orders.given.switches.contains_key(&e.name);
            }
        }
        (unit.controls, unit.orders, unit.target) = (decision.controls, decision.orders, decision.target);
        for launcher in decision.launches {
            let released = self.launch(id, launcher).ok().and_then(|m| self.get(m)).is_some_and(|m| m.class() != Class::Decoy);
            if let Phase::Attack { launches, .. } = &mut self.get_mut(id).unwrap().orders.phase
                && released
            {
                *launches = launches.saturating_sub(1);
            }
        }
        if let Some((gun, target)) = decision.fire {
            self.open_fire(id, gun, Some(target));
        }
    }

    /// The greatest danger that a pilot notices, and the dispenser that releases a decoy against it now. A pilot who stands does not mind a mere fire radar.
    fn alarm(&self, unit: &Unit, threats: &[Threat], stands: bool, orders: &mut Orders) -> (Option<Danger>, Option<usize>) {
        let now = self.time();
        let danger = Danger::greatest(threats, &self.incoming(unit.id), unit.position, now).filter(|d| d.near || !stands);
        let dispenser = || launchers(unit).find(|(_, l)| !l.needs_target && self.kinds.get(&l.unit).is_ok_and(|k| k.def.class == Class::Decoy)).map(|(i, _)| i);
        let decoy = danger.as_ref().filter(|_| now >= orders.chaff).and_then(|danger| {
            let dispenser = dispenser()?;
            orders.chaff = now + if danger.near { CHAFF_INTERVAL } else { CHAFF_RESERVE };
            Some(dispenser)
        });
        (danger, decoy)
    }

    fn decide_flight(&self, unit: &Unit, threats: &[Threat]) -> Decision {
        let (state, craft) = (unit.flight().unwrap(), unit.kind.aircraft.as_ref().unwrap());
        let position = state.position;
        let mut d = Decision { controls: Controls { pitch: None, roll: None, yaw: 0.0, ..unit.controls.clone() }, orders: unit.orders.clone(), target: unit.target, launches: vec![], fire: None, jam: false, silent: false };
        let orders = &mut d.orders;

        // On a deck full power tells the crew to launch the aircraft, and to bring it to a start before.
        if let Some(tied) = &state.tied
            && unit.approach().is_none()
        {
            let stays = !orders.lead_away();
            orders.phase = Phase::Takeoff { heading: heading(state.forward()) };
            d.controls = Controls { aim: None, landing: None, lever: if stays { 0.0 } else { craft.full_power() }, flaps: !stays, gear: true, brake: tied.act == Act::Hold, ..d.controls };
            return d;
        }
        // From the approach on nothing else counts, not even a threat.
        if unit.approach().is_some_and(Approach::is_committed) {
            self.go_down(unit, craft, state, &mut d.controls);
            return d;
        }
        if state.on_wheels && !matches!(orders.phase, Phase::Takeoff { .. }) {
            if !orders.lead_away() || self.runway_is_taken(unit) {
                (d.controls.lever, d.controls.brake, d.controls.aim) = (0.0, true, None);
                return d;
            }
            let chosen = if let Phase::LineUp { heading } = orders.phase { Some(heading) } else { None };
            let (heading, next) = self.line_up(craft, state, chosen);
            if let Some(place) = next {
                orders.phase = Phase::LineUp { heading };
                taxi(craft, state, place, &mut d.controls);
                return d;
            }
            orders.phase = Phase::Takeoff { heading };
        }
        if let Phase::Takeoff { heading } = orders.phase {
            let height = position.y - self.terrain.surface(position.x, position.z);
            if state.on_wheels || height < TAKEOFF_HEIGHT {
                self.take_off(craft, state, heading, height, &mut d.controls);
                return d;
            }
            orders.phase = Phase::Follow;
        }

        // Whoever hides others by noise or attacks radars makes noise while any radar shines on it, and does not run from a mere radar.
        let covers = !is_armed(unit) && orders.given.escort.is_some() && unit.equipment.iter().zip(&unit.kind.equipment).any(|(state, e)| state.working && matches!(e.spec, Component::Jammer(_)));
        let stands = covers || (launchers(unit).any(|(_, l)| l.at_radars) && self.assigned(unit).next().is_some());
        let (danger, decoy) = self.alarm(unit, threats, stands, orders);
        d.launches.extend(decoy);
        let sound = air::at(position.y).sound;
        let homeward = self.turns_home(unit, orders);
        self.choose_phase(unit, state, orders, danger.as_ref());
        d.jam = danger.is_some() || (stands && !threats.is_empty()) || matches!(orders.phase, Phase::Evade { .. });

        if homeward && orders.phase == Phase::Follow {
            if d.controls.landing.is_none() {
                d.controls.landing = self.approach_to(unit, craft, state, orders.given.land.as_deref());
            }
            if d.controls.landing.is_some() {
                self.go_down(unit, craft, state, &mut d.controls);
                return d;
            }
        }
        d.controls.landing = None;
        let leg = match orders.phase.clone() {
            Phase::Evade { danger, .. } => evade(state, &danger, sound),
            Phase::Escape { from, .. } => escape(state, from, &mut orders.waiting, sound),
            Phase::Attack { target, .. } => {
                let contact = self.contact(unit, target).unwrap();
                d.target = Some(target);
                self.press_attack(unit, contact, sound, &mut d.launches)
            }
            Phase::Fight { target } => {
                let contact = self.contact(unit, target).unwrap();
                d.target = Some(target);
                match self.fight(unit, state, contact, &mut d) {
                    Way::Along(leg) => leg,
                    Way::After { aim, speed } => {
                        d.controls.aim = Some(self.chase(craft, state, aim));
                        pace(craft, state, speed, &mut d.controls);
                        rescue(craft, state, &self.terrain, &self.statics, &mut d.controls);
                        return d;
                    }
                }
            }
            Phase::Follow | Phase::LineUp { .. } | Phase::Takeoff { .. } => self.follow_orders(unit, state, orders),
        };
        navigate(craft, state, &self.terrain, &self.statics, &leg, &mut d.controls);
        if matches!(&d.orders.phase, Phase::Evade { danger, .. } if hides_heat(state, danger, &self.terrain)) {
            d.controls.lever = 0.0;
        }
        rescue(craft, state, &self.terrain, &self.statics, &mut d.controls);
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flight::State;
    use crate::kind::Kinds;
    use crate::{SideId, World};
    use kazakiri_data::Library;
    use std::path::Path;

    fn strike() -> (World, UnitId) {
        let library = Library::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        let world = World::new(&library, &Kinds::new(&library).unwrap(), &"std:strike".into(), 3).unwrap();
        let id = world.player();
        (world, id)
    }

    /// Puts the aircraft over the open sea with the nose to the north.
    fn cruise(world: &mut World, id: UnitId, altitude: f64) {
        let unit = world.get_mut(id).unwrap();
        let craft = unit.kind.aircraft.clone().unwrap();
        let mut state = State::airborne(&craft, DVec3::new(80_000.0, altitude, 0.0), DVec3::NEG_Z * 250.0);
        state.power = 0.8;
        (unit.position, unit.velocity, unit.attitude) = (state.position, state.velocity, state.attitude);
        unit.motion = MotionState::Aircraft(Box::new(state));
    }

    fn threat(role: RadarRole, direction: DVec3) -> Threat {
        Threat::unknown(direction, role, "X", 4.0)
    }

    /// Runs the pilot with warnings that only the test knows.
    fn run(world: &mut World, id: UnitId, seconds: f64, threats: &[Threat], mut each: impl FnMut(&World)) {
        for i in 0..(seconds / crate::STEP).round() as u64 {
            world.events.clear();
            if i.is_multiple_of(crate::world::STEPS_PER_TICK) {
                world.fly(id, threats);
            }
            world.move_aircraft();
            world.settle();
            world.steps += 1;
            each(world);
        }
    }

    #[test]
    fn missile_warning_starts_an_evasion() {
        let (mut world, id) = strike();
        cruise(&mut world, id, 1500.0);
        let dispenser = world.get(id).unwrap().kind.equipment.iter().position(|e| matches!(&e.spec, Component::Launcher(l) if !l.needs_target)).unwrap();
        let jammer = world.get(id).unwrap().kind.equipment.iter().position(|e| matches!(e.spec, Component::Jammer(_))).unwrap();
        let loaded = world.get(id).unwrap().equipment[dispenser].count;
        let north = threat(RadarRole::Seeker, DVec3::NEG_Z);
        let mut lowest = f64::MAX;
        run(&mut world, id, 30.0, std::slice::from_ref(&north), |w| lowest = lowest.min(w.get(id).unwrap().position.y));
        let unit = world.get(id).unwrap();
        let off = unit.velocity.with_y(0.0).angle_between(DVec3::NEG_Z).to_degrees();
        assert!((90.0..115.0).contains(&off), "flies {off:.0} degrees off the threat");
        assert!(unit.position.y < 80.0 && lowest > 15.0, "at {:.0} m, lowest {lowest:.0} m", unit.position.y);
        let used = loaded - unit.equipment[dispenser].count;
        assert!((18..=21).contains(&used), "released {used} bundles in 30 s");
        assert!(unit.equipment[jammer].on);
        // Without warnings the pilot calms down, keeps the chaff and returns to the route.
        run(&mut world, id, 40.0, &[], |_| {});
        let unit = world.get(id).unwrap();
        assert!(!unit.equipment[jammer].on && loaded - unit.equipment[dispenser].count == used);
        assert_eq!(unit.orders.phase, Phase::Follow);
        assert!(unit.position.y > 100.0, "still at {:.0} m", unit.position.y);
    }

    /// Whether the jammer is on without a threat, during one and after it.
    fn jammer_states(change: impl Fn(&mut kazakiri_data::Unit), orders: Option<bool>) -> [bool; 3] {
        let mut library = Library::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        let entry = library.units.get_mut(&"std:interceptor".into()).unwrap();
        let mut unit = (*entry.value).clone();
        change(&mut unit);
        entry.value = unit.into();
        let mut world = World::new(&library, &Kinds::new(&library).unwrap(), &"std:strike".into(), 3).unwrap();
        let id = world.player();
        cruise(&mut world, id, 1500.0);
        world.get_mut(id).unwrap().orders.given.switches.extend(orders.map(|on| ("jammer".to_string(), on)));
        let jammer = world.get(id).unwrap().kind.component("jammer").unwrap();
        let north = threat(RadarRole::Seeker, DVec3::NEG_Z);
        [(1.0, None), (1.0, Some(&north)), (10.0, None)].map(|(seconds, threat)| {
            run(&mut world, id, seconds, threat.map_or(&[], std::slice::from_ref), |_| {});
            world.get(id).unwrap().equipment[jammer].on
        })
    }

    #[test]
    fn jammers_return_to_their_state_after_a_threat() {
        let set = |on: bool| move |u: &mut kazakiri_data::Unit| if let Component::Jammer(j) = &mut u.components["jammer"] { j.on = on };
        assert_eq!(jammer_states(set(false), None), [false, true, false]);
        assert_eq!(jammer_states(set(true), None), [true, true, true]);
        assert_eq!(jammer_states(set(true), Some(false)), [false, true, false]);
        assert_eq!(jammer_states(set(false), Some(true)), [true, true, true]);
    }

    #[test]
    fn jammers_with_logic_are_left_to_it() {
        use kazakiri_data::unit::Block;
        let logic = |u: &mut kazakiri_data::Unit| _ = u.logic.insert("jammer.on".into(), Block::Present { input: "launch.track".into() });
        // Nothing but the logic switches this jammer, which does not run here and leaves it off.
        assert_eq!(jammer_states(logic, Some(true)), [false; 3]);
    }

    #[test]
    fn search_radars_do_not_disturb_the_pilot() {
        let (mut world, id) = strike();
        cruise(&mut world, id, 1500.0);
        run(&mut world, id, 5.0, &[threat(RadarRole::Search, DVec3::NEG_Z)], |_| {});
        assert_eq!(world.get(id).unwrap().orders.phase, Phase::Follow);
    }

    #[test]
    fn turning_low_over_the_sea_is_safe() {
        for direction in [DVec3::NEG_Z, DVec3::X, DVec3::Z, DVec3::NEG_X] {
            let (mut world, id) = strike();
            cruise(&mut world, id, LOW);
            let mut lowest = f64::MAX;
            run(&mut world, id, 40.0, &[threat(RadarRole::Seeker, direction)], |w| lowest = lowest.min(w.get(id).unwrap().position.y));
            assert!(lowest > 25.0, "threat {direction}: down to {lowest:.1} m");
        }
    }

    #[test]
    fn heavy_aircraft_end_their_descent_above_the_sea() {
        for kind in ["std:radar_plane", "std:red_radar_plane"] {
            let (mut world, _) = strike();
            let id = world.insert(&kind.into(), Some(SideId(0)), DVec3::new(80_000.0, 1000.0, 0.0), DVec3::NEG_Z * 140.0).unwrap();
            let mut lowest = f64::MAX;
            run(&mut world, id, 90.0, &[threat(RadarRole::Seeker, DVec3::new(0.6, 0.0, 0.8))], |w| lowest = lowest.min(w.get(id).unwrap().position.y));
            let height = world.get(id).unwrap().position.y;
            assert!(lowest > 25.0 && height < 120.0, "{kind}: at {height:.0} m, down to {lowest:.1} m");
        }
    }

    /// Lowest height above the ground while an aircraft only wants to go on along its first path, with the safeguard or without it, or `None` if it crashes.
    fn lowest(world: &mut World, kind: &str, (at, velocity): (DVec3, DVec3), guarded: bool) -> Option<f64> {
        let id = world.insert(&kind.into(), None, at, velocity).unwrap();
        let mut lowest = f64::MAX;
        for i in 0..(45.0 / crate::STEP) as u64 {
            if i.is_multiple_of(crate::world::STEPS_PER_TICK) {
                let unit = world.get(id).unwrap();
                let (craft, state) = (unit.kind.aircraft.clone().unwrap(), unit.flight().unwrap().clone());
                let mut controls = Controls { aim: Some(velocity.normalize()), lever: 0.8, gear: false, ..Controls::default() };
                if guarded {
                    rescue(&craft, &state, &world.terrain, &world.statics, &mut controls);
                }
                world.get_mut(id).unwrap().controls = controls;
            }
            world.move_aircraft();
            let p = world.get(id).unwrap().position;
            lowest = lowest.min(p.y - world.terrain.surface(p.x, p.z));
        }
        let crashed = world.get(id).unwrap().crash().is_some();
        world.units.retain(|u| u.id != id);
        (!crashed).then_some(lowest)
    }

    #[test]
    fn a_pilot_pulls_up_when_it_is_high_time() {
        let library = kazakiri_testing::library();
        let terrain = std::sync::Arc::new(kazakiri_terrain::Terrain::new(&library.maps[&"test:archipelago".into()], &library).unwrap());
        let places = (-70..=70).flat_map(|x| (-70..=70).map(move |z| (x as f64 * 500.0, z as f64 * 500.0)));
        let (x, z) = places.max_by(|a, b| terrain.surface(a.0, a.1).total_cmp(&terrain.surface(b.0, b.1))).unwrap();
        let (mut world, _) = strike();
        (world.terrain, world.statics) = (terrain.clone(), crate::Statics::new(terrain.clone(), &library));
        // One flies level toward the highest mountain, and one dives at the open sea.
        let before = DVec3::new(x, terrain.surface(x, z) - 150.0, z + 6000.0);
        let above = DVec3::new(200_000.0, 1000.0, 0.0);
        for (kind, speed) in [("std:interceptor", 250.0), ("std:red_fighter", 300.0), ("std:radar_plane", 150.0)] {
            for (at, direction) in [(above, DVec3::new(0.0, -0.5, -0.87)), (before, DVec3::NEG_Z)] {
                let [guarded, free] = [true, false].map(|guarded| lowest(&mut world, kind, (at, direction * speed), guarded));
                assert!(guarded.is_some_and(|height| height > 8.0) && free.is_none(), "{kind} from {at:.0}: {guarded:.0?} m above the ground, and {free:.0?} m without the safeguard");
            }
        }
    }

    #[test]
    fn an_engine_idles_only_far_above_the_ground() {
        let library = kazakiri_testing::library();
        let terrain = kazakiri_terrain::Terrain::new(&library.maps[&"test:archipelago".into()], &library).unwrap();
        let (world, id) = strike();
        let craft = world.get(id).unwrap().kind.aircraft.clone().unwrap();
        let danger = Danger { direction: DVec3::Z, near: true, silent: true };
        let idles = |at: DVec3| hides_heat(&State::airborne(&craft, at, DVec3::NEG_Z * 220.0), &danger, &terrain);
        // The highest place on a grid over the map is a mountain toward which the aircraft flies.
        let places = (-70..=70).flat_map(|x| (-70..=70).map(move |z| (x as f64 * 500.0, z as f64 * 500.0)));
        let (x, z) = places.max_by(|a, b| terrain.surface(a.0, a.1).total_cmp(&terrain.surface(b.0, b.1))).unwrap();
        let top = terrain.surface(x, z);
        assert!(!idles(DVec3::new(x, top + 200.0, z + 1300.0)) && idles(DVec3::new(x, top + 900.0, z + 1300.0)));
        assert!(idles(DVec3::new(200_000.0, 600.0, 0.0)), "over the open sea");
    }

    #[test]
    fn gentle_turn_stays_low_without_sinking() {
        let (mut world, id) = strike();
        cruise(&mut world, id, LOW);
        world.get_mut(id).unwrap().orders.phase = Phase::Escape { from: DVec3::new(80_000.0, 0.0, -30_000.0), until: 1000.0 };
        let (mut lowest, mut highest) = (f64::MAX, 0.0f64);
        run(&mut world, id, 60.0, &[], |w| {
            let y = w.get(id).unwrap().position.y;
            (lowest, highest) = (lowest.min(y), highest.max(y));
        });
        assert!(world.get(id).unwrap().velocity.normalize().z > 0.95, "has not turned away");
        assert!(lowest > 30.0 && highest < 120.0, "between {lowest:.0} and {highest:.0} m");
    }

    #[test]
    fn aircraft_without_weapons_takes_the_way_home() {
        let (mut world, id) = strike();
        cruise(&mut world, id, 300.0);
        let gannet = world.get(id).unwrap().kind.component("gannet").unwrap();
        let toward = |world: &World| {
            let u = world.get(id).unwrap();
            let route = &world.progress.mission.routes[u.orders.given.route.as_ref().unwrap()];
            let error = |p: &kazakiri_data::quantity::Point| (DVec3::new(p.xz().0, 0.0, p.xz().1) - u.position).with_y(0.0).angle_between(u.velocity.with_y(0.0)).to_degrees();
            (error(&route.points[0]), error(route.points.last().unwrap()))
        };
        run(&mut world, id, 40.0, &[], |_| {});
        assert!(toward(&world).0 < 3.0, "armed: {:?}", toward(&world));
        world.get_mut(id).unwrap().equipment[gannet].count = 0;
        run(&mut world, id, 40.0, &[], |_| {});
        assert!(toward(&world).1 < 3.0, "unarmed: {:?}", toward(&world));
    }

    #[test]
    fn fire_radar_does_not_stop_a_launch_within_reach() {
        let (mut world, id) = strike();
        cruise(&mut world, id, LOW);
        let ship = world.units().iter().find(|u| u.class() == Class::Ship).unwrap().id;
        let side = world.get(id).unwrap().side.unwrap();
        for (distance, launches) in [(25_000.0, true), (60_000.0, false)] {
            let place = world.get(id).unwrap().position + world.get(id).unwrap().velocity.normalize() * distance;
            let target = world.get_mut(ship).unwrap();
            target.position = place.with_y(target.position.y);
            world.observe(SideId(side.0), ship);
            world.get_mut(id).unwrap().orders.phase = Phase::Follow;
            world.fly(id, &[threat(RadarRole::Fire, DVec3::NEG_Z)]);
            assert_eq!(matches!(world.get(id).unwrap().orders.phase, Phase::Attack { .. }), launches, "at {distance} m");
        }
    }
}
