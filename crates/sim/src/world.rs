//! The world and the order of events within a step.

use crate::cargo::{self, Cargo};
use crate::deck::{Deck, Floor};
use crate::event::{Command, Defence, Drive, Event, Order, Refusal};
use crate::flight::{Controls, STEP, State};
use crate::kind::{Kind, Kinds};
use crate::logic::Signal;
use crate::mines::Chart;
use crate::missile::MissileState;
use crate::mission::Progress;
use crate::picture::{Contact, ContactId, Estimate, Measurement, Picture, Times, memory, merge};
use crate::pilot::Orders;
use crate::places;
use crate::random::Random;
use crate::rotor;
use crate::rounds::Round;
use crate::sensors::sonar::PING;
use crate::sensors::{Airwaves, Senses};
use crate::setup::{SETUP, SetupState};
use crate::ship::ShipState;
use crate::statics::Statics;
use crate::supply::Service;
use crate::torpedo::TorpedoState;
use crate::unit::{EquipmentState, MotionState, SideId, Unit, UnitId};
use crate::vehicle::way::Ways;
use crate::vehicle::VehicleState;
use anyhow::{Context, Result, bail, ensure};
use glam::{DQuat, DVec3};
use kazakiri_data::mission::{Placement, Start};
use kazakiri_data::unit::Motion;
use kazakiri_data::{Id, Library, Text};
use kazakiri_terrain::{Felled, Terrain};
use std::sync::Arc;

/// Steps between two runs of sensors, logic and decisions, which need no finer resolution than that.
pub const STEPS_PER_TICK: u64 = 6;
/// Seconds between two runs of sensors, logic and decisions.
pub const TICK: f64 = STEP * STEPS_PER_TICK as f64;

pub struct World {
    pub kinds: Kinds,
    pub terrain: Arc<Terrain>,
    pub(crate) statics: Statics,
    /// Sorted by id.
    pub(crate) units: Vec<Unit>,
    pub(crate) rounds: Vec<Round>,
    pub(crate) pictures: Vec<Picture>,
    pub(crate) airwaves: Airwaves,
    /// Mines that each side knows without having found them.
    pub(crate) charts: Vec<Chart>,
    /// Distance at which haze hides everything.
    pub(crate) visibility: f64,
    /// Depth of the border between warm and cold water, if there is one.
    pub(crate) layer: Option<f64>,
    /// Ways over land that automatic drivers have looked for.
    pub(crate) ways: Ways,
    /// Trees that vehicles have run over.
    pub(crate) felled: Felled,
    pub(crate) progress: Progress,
    pub(crate) events: Vec<Event>,
    pub(crate) random: Random,
    pub(crate) steps: u64,
    next: u32,
    player: UnitId,
}

impl World {
    /// Sets up a mission. Equal seeds and commands lead to equal worlds.
    pub fn new(library: &Library, kinds: &Kinds, mission: &Id, seed: u64) -> Result<World> {
        let map = &library.missions.get(mission).with_context(|| format!("mission \"{mission}\" does not exist"))?.value.map;
        let entry = library.maps.get(map).with_context(|| format!("map \"{map}\" does not exist"))?;
        let terrain = Terrain::new(entry, library).with_context(|| format!("map \"{map}\""))?;
        World::on(Arc::new(terrain), library, kinds, mission, seed)
    }

    /// Sets up a mission on the finished terrain of its map, which many worlds can share.
    pub fn on(terrain: Arc<Terrain>, library: &Library, kinds: &Kinds, mission: &Id, seed: u64) -> Result<World> {
        let id = mission;
        let mission = library.missions.get(id).with_context(|| format!("mission \"{id}\" does not exist"))?.value.clone();
        let mistakes = library.check_mission(&mission);
        ensure!(mistakes.is_empty(), "mission \"{id}\": {}", mistakes.join("\n"));
        let map = library.maps.get(&mission.map).with_context(|| format!("map \"{}\" does not exist", mission.map))?;
        let environment = map.value.environment.changed(&mission.environment);
        let mut world = World {
            kinds: kinds.clone(),
            statics: Statics::new(terrain.clone(), library),
            terrain,
            units: vec![],
            rounds: vec![],
            pictures: mission.sides.iter().map(|_| Picture::default()).collect(),
            airwaves: Airwaves::default(),
            charts: vec![Chart::default(); mission.sides.len()],
            visibility: *environment.visibility,
            layer: Some(*environment.layer).filter(|depth| *depth > 0.0),
            ways: Ways::default(),
            felled: Felled::default(),
            progress: Progress::new(mission.clone()),
            events: vec![],
            random: Random::new(seed),
            steps: 0,
            next: 0,
            player: UnitId(0),
        };
        for (name, object) in &map.value.objects {
            let Some(unit) = &object.unit else { continue };
            let context = || format!("map \"{}\": objects.{name}", mission.map);
            let kind = kinds.get(unit).with_context(context)?.clone();
            let (position, heading) = places::object(&world.terrain, &map.value, object).with_context(context)?;
            world.add(kind, "", None, position, DVec3::ZERO, DQuat::from_rotation_y(-heading));
        }
        for (name, placement) in mission.appearing(|_, p| !p.waits) {
            world.place(name, placement).with_context(|| format!("mission \"{id}\": units.{name}"))?;
        }
        world.sow();
        world.player = world.find(&mission.player).with_context(|| format!("mission \"{id}\": player: unit \"{}\" does not exist at the start", mission.player))?.id;
        let player = world.get_mut(world.player).unwrap();
        (player.manned, player.drive) = (true, player.helm());
        Ok(world)
    }

    /// Puts a unit of the mission into the world, or into its carrier.
    pub(crate) fn place(&mut self, name: &str, p: &Placement) -> Result<UnitId> {
        let mission = self.progress.mission.clone();
        let kind = self.kinds.get(&p.unit)?.clone();
        let side = mission.sides.get_index_of(&p.side).with_context(|| format!("side \"{}\" does not exist", p.side))?;
        let carrier = match &p.start {
            Start::Aboard(name) => {
                let carrier = self.find(name).with_context(|| format!("start: the carrier \"{name}\" is not in the world"))?;
                let hold = carrier.kind.def.holds().next().with_context(|| format!("start: \"{name}\" has no hold"))?.0;
                Some((carrier.id, hold, carrier.position, carrier.attitude))
            }
            _ => None,
        };
        let on_deck = if let Start::Deck(b) = &p.start { Some(self.start_on_deck(&kind, b).context("start")?) } else { None };
        let on_deck = on_deck.and_then(|l| Some((l, self.get(l.ship).and_then(Deck::of)?.pose(&l))));
        let lands = if let Start::Approach(a) = &p.start { Some(self.before_landing(&kind, a).context("start")?) } else { None };
        let (position, attitude) = match (&carrier, &on_deck, &lands) {
            (Some((.., position, attitude)), ..) => (*position, *attitude),
            (_, Some((_, (position, attitude, _))), _) => (*position, *attitude),
            (.., Some((state, _))) => (state.position, state.attitude),
            _ => places::start(&self.terrain, &kind, &p.start)?,
        };
        let speed = if let Start::At(s) = &p.start { *s.speed } else { 0.0 };
        let id = self.add(kind, name, Some(SideId(side)), position, attitude * DVec3::NEG_Z * speed, attitude);
        let (runway, terrain) = (matches!(p.start, Start::Runway(_)), self.terrain.clone());
        let unit = self.get_mut(id).unwrap();
        if let Some(label) = &p.name {
            unit.label = label.clone();
        }
        for (component, count) in &p.loads {
            let i = unit.kind.component(component).with_context(|| format!("loads: component \"{component}\" does not exist"))?;
            unit.equipment[i].count = *count;
        }
        if let Some((_, (.., velocity))) = on_deck {
            unit.velocity = velocity;
        }
        match &mut unit.motion {
            MotionState::Aircraft(s) if let Some((state, controls)) = lands => {
                unit.velocity = state.velocity;
                (**s, unit.controls) = (state, controls);
            }
            MotionState::Aircraft(s) if let Some((lash, pose)) = on_deck => {
                **s = State::on_deck(unit.kind.aircraft.as_ref().unwrap(), lash, pose);
                unit.controls.brake = true;
            }
            MotionState::Aircraft(s) if runway => {
                (s.gear, s.on_wheels) = (1.0, true);
                unit.controls.brake = true;
            }
            MotionState::Aircraft(s) => {
                s.power = 0.8;
                (unit.controls.gear, unit.controls.lever) = (false, 0.8);
            }
            MotionState::Helicopter(s) => {
                let craft = unit.kind.helicopter.as_ref().unwrap();
                let height = position.y - craft.spec.center.y - terrain.surface(position.x, position.z);
                if let Some((lash, pose)) = on_deck {
                    **s = rotor::State::on_deck(craft, lash, pose);
                } else if runway || height < places::STANDING {
                    **s = rotor::State::landed(craft, &terrain, position.x, position.z, attitude);
                    (unit.position, unit.attitude) = (s.position, s.attitude);
                } else {
                    unit.controls.wish.gear = false;
                }
            }
            _ if runway => bail!("only aircraft can start on a runway"),
            _ => {}
        }
        self.progress.appeared.insert(name.to_string(), id);
        let orders = self.progress.orders.get(name).unwrap_or(&p.orders).clone();
        self.give(id, orders);
        let unit = self.get_mut(id).unwrap();
        unit.settle_components();
        if p.set_up {
            unit.stand_ready();
        }
        if let Some((carrier, first, ..)) = carrier {
            let hold = self.stowage(self.get(carrier).unwrap(), self.get(id).unwrap()).unwrap_or(first);
            self.stow(carrier, hold, id);
        }
        Ok(id)
    }

    /// Replaces the orders of a unit and sets the switches named in them. A human keeps the switches as they are, and those of the orders count after the human has left. An order to board the carrier in which the unit is already is fulfilled.
    pub(crate) fn give(&mut self, id: UnitId, mut orders: kazakiri_data::mission::Orders) {
        orders.board = orders.board.filter(|name| self.carrier_of(id).is_none_or(|c| c.name != *name));
        let Some(unit) = self.anywhere(id).filter(|u| u.alive()) else { return };
        for (component, on) in orders.switches.iter().filter(|_| !unit.manned) {
            if let Some(i) = unit.kind.component(component) {
                unit.equipment[i].on = *on;
            }
        }
        unit.orders = Orders::new(orders);
        if !unit.manned {
            unit.controls.landing = None;
        }
    }

    pub(crate) fn add(&mut self, kind: Arc<Kind>, name: &str, side: Option<SideId>, position: DVec3, velocity: DVec3, attitude: DQuat) -> UnitId {
        let id = UnitId(self.next);
        self.next += 1;
        if let Some(side) = side.filter(|_| kind.def.fights()) {
            self.progress.fielded.insert(side);
        }
        let motion = match &kind.def.motion {
            Motion::Aircraft(_) => MotionState::Aircraft(Box::new(State { attitude, ..State::airborne(kind.aircraft.as_ref().unwrap(), position, velocity) })),
            Motion::Helicopter(_) => MotionState::Helicopter(Box::new(rotor::State::airborne(kind.helicopter.as_ref().unwrap(), position, velocity, attitude))),
            Motion::Ship(spec) => MotionState::Ship(ShipState::new(crate::ship::heading(attitude * DVec3::NEG_Z), velocity.length(), (kind.center.y - position.y).max(0.0), self.layer, spec)),
            Motion::Vehicle(_) => MotionState::Vehicle(VehicleState::new(attitude, velocity.length())),
            Motion::Missile(_) => MotionState::Missile(MissileState::default()),
            Motion::Torpedo(_) => MotionState::Torpedo(TorpedoState::new(position.y < 0.0)),
            Motion::Buoy(_) => MotionState::Buoy,
            Motion::Cloud(_) => MotionState::Cloud,
            Motion::Fixed(_) => MotionState::Fixed,
        };
        self.units.push(Unit {
            id,
            name: name.to_string(),
            label: kind.def.name.clone(),
            side,
            position,
            velocity,
            attitude,
            motion,
            health: kind.def.health,
            destroyed: None,
            born: self.time(),
            equipment: kind.equipment.iter().map(|e| EquipmentState::new(&e.spec)).collect(),
            setup: kind.def.setup.as_ref().map(|_| SetupState::default()),
            signals: vec![Signal::Empty; kind.program.slots],
            memory: vec![Signal::Empty; kind.program.memory],
            senses: Senses::default(),
            controls: Controls::default(),
            drive: Drive::default(),
            sight: None,
            focus: None,
            defence: Defence::default(),
            manned: false,
            orders: Orders::default(),
            target: None,
            spot: None,
            shelled: f64::NEG_INFINITY,
            aimed: None,
            launch: None,
            noticed: vec![],
            engagements: vec![],
            leaves: None,
            cargo: vec![],
            transfer: None,
            halts: 0.0,
            service: Service::default(),
            kind,
        });
        self.units.last_mut().unwrap().settle_components();
        self.events.push(Event::Appeared(id));
        id
    }

    /// Advances by `STEP`. Afterwards `events` tells what happened.
    pub fn step(&mut self, commands: &[Command]) {
        self.events.clear();
        for c in commands {
            self.obey(c);
        }
        if self.steps.is_multiple_of(STEPS_PER_TICK) {
            self.set_up();
            self.move_cargo();
            self.sense();
            self.guide_by_wire();
            self.think();
            self.steer();
            self.serve_decks();
            self.defend();
            self.prepare_drops();
        }
        self.release_drops();
        self.fire_rounds();
        self.move_aircraft();
        self.move_ships();
        self.move_vehicles();
        self.move_missiles();
        self.move_rounds();
        self.settle();
        self.steps += 1;
        if self.steps.is_multiple_of(STEPS_PER_TICK) {
            self.supply();
            self.progress();
        }
    }

    fn obey(&mut self, command: &Command) {
        let Some(unit) = self.get_mut(command.unit).filter(|u| u.alive()) else { return };
        match &command.order {
            // The automatic pilot goes on with its own controls while the course changes.
            Order::Fly(Controls { course: Some(course), .. }) => (unit.manned, unit.controls.course, unit.controls.landing) = (true, Some(*course), None),
            Order::Fly(controls) => (unit.manned, unit.controls) = (true, controls.clone()),
            Order::Land(airfield) => {
                let result = self.begin_landing(command.unit, airfield.as_deref());
                self.refuse(command.unit, "", result);
            }
            Order::Drive(drive) => (unit.manned, unit.drive) = (true, *drive),
            Order::Dive(depth) => {
                if let MotionState::Ship(ShipState { dive: Some(dive), .. }) = &mut unit.motion {
                    dive.order(*depth);
                }
            }
            Order::Ping => {
                let result = self.ping(command.unit);
                self.refuse(command.unit, PING, result);
            }
            Order::Release => unit.leave(),
            Order::Board => self.board(command.unit),
            Order::Target(contact) => {
                unit.target = *contact;
                unit.spot = unit.spot.filter(|_| contact.is_none());
            }
            Order::Spot(place) => {
                let spot = place.map(|p| DVec3::new(p.x, self.terrain.surface(p.x, p.y), p.y));
                let unit = self.get_mut(command.unit).unwrap();
                unit.spot = spot;
                unit.target = unit.target.filter(|_| spot.is_none());
            }
            Order::Aim(direction) => self.look_along(command.unit, *direction),
            Order::Fire(name, pulled) => {
                let result = match unit.kind.component(name) {
                    Some(i) => self.pull(command.unit, i, *pulled),
                    None => Err(Refusal::Unknown),
                };
                self.refuse(command.unit, name, result);
            }
            Order::Defend(defence) => unit.defence = *defence,
            Order::SetUp(wanted) => match &mut unit.setup {
                Some(state) => state.wanted = *wanted,
                None => self.refuse(command.unit, SETUP, Err(Refusal::Unknown)),
            },
            Order::Load(_) | Order::Unload(_) => {
                let hold = unit.kind.def.holds().next().map_or(String::new(), |(_, name, _)| name.to_string());
                let result = match &command.order {
                    Order::Load(passenger) => self.load(command.unit, *passenger),
                    Order::Unload(passenger) => self.unload(command.unit, *passenger),
                    _ => Ok(()),
                };
                self.refuse(command.unit, &hold, result);
            }
            Order::Switch(name, on) => {
                if let Some(i) = unit.kind.component(name) {
                    let rolls = *on && cargo::is_shut_by_way(unit, i);
                    unit.equipment[i].on = *on && !rolls;
                    self.refuse(command.unit, name, if rolls { Err(Refusal::UnderWay) } else { Ok(()) });
                }
            }
            Order::Launch(name) => {
                let result = match unit.kind.component(name) {
                    Some(i) => {
                        self.claim(command.unit, i);
                        self.release_by_order(command.unit, i)
                    }
                    None => Err(Refusal::Unknown),
                };
                self.refuse(command.unit, name, result);
            }
        }
    }

    /// Reports why a weapon does not follow an order.
    fn refuse(&mut self, unit: UnitId, component: &str, result: Result<(), Refusal>) {
        if let Err(reason) = result {
            self.events.push(Event::Refused { unit, component: component.to_string(), reason });
        }
    }

    /// Gives the player another unit of the own side. The controls of that unit stay as they are until the first order.
    pub(crate) fn board(&mut self, id: UnitId) {
        if id == self.player || !self.seats().contains(&id) {
            return;
        }
        if let Some(before) = self.get_mut(self.player) {
            before.leave();
        }
        self.sit(id);
    }

    fn sit(&mut self, id: UnitId) {
        self.player = id;
        let unit = self.get_mut(id).unwrap();
        unit.manned = true;
        unit.drive = unit.helm();
        // Only automatic pilots keep a radar silent that is switched on.
        unit.equipment.iter_mut().for_each(|e| e.hushed = false);
        self.events.push(Event::Boarded(id));
    }

    /// Whether the unit in, on or before which another one starts is still there, or among those that come back.
    pub(crate) fn has_start(&self, start: &Start, back: &[(&str, &Placement)]) -> bool {
        let is_there = |other: &str| back.iter().any(|(name, _)| *name == other) || self.find(other).is_some_and(|u| u.alive());
        match start {
            Start::Approach(a) => self.terrain.strip(&a.to).is_some() || is_there(&a.to),
            start => start.carrier().is_none_or(is_there),
        }
    }

    /// Replaces units of the mission, in the world or inside of others, by new ones at their starts. A unit stays as it is if the one in, on or before which it starts is gone and does not come back with it.
    ///
    /// Whatever else is inside of a carrier or stands on the deck of a ship goes back with it. The player who had one of the old units, or has lost it, gets the new one, or its carrier if it starts inside.
    pub(crate) fn restart(&mut self, names: &[String]) {
        let mission = self.progress.mission.clone();
        let mut back: Vec<(&str, &Placement)> = vec![];
        for (name, placement) in mission.appearing(|name, _| names.iter().any(|n| n == name)) {
            if self.has_start(&placement.start, &back) {
                back.push((name, placement));
            }
        }
        let is_old = |unit: &Unit| back.iter().any(|(name, _)| *name == unit.name);
        let mut inside: Vec<(String, Vec<Cargo>)> = vec![];
        for mut unit in std::mem::take(&mut self.units) {
            let (old, others) = std::mem::take(&mut unit.cargo).into_iter().partition::<Vec<Cargo>, _>(|c| is_old(&c.unit));
            self.events.extend(old.iter().map(|c| Event::Gone { unit: c.unit.id, at: unit.position }));
            if is_old(&unit) {
                self.events.push(Event::Gone { unit: unit.id, at: unit.position });
                inside.push((unit.name, others));
            } else {
                unit.cargo = others;
                self.units.push(unit);
            }
        }
        let mut seat = None;
        for (name, placement) in back {
            let before = self.progress.appeared.get(name).copied();
            let id = self.place(name, placement).expect("placements are checked when the mission is loaded");
            seat = seat.or((before == Some(self.player)).then_some(id));
            // What stays on the deck has its place before others appear there.
            before.into_iter().for_each(|before| self.tie_over(before, id));
        }
        for (carrier, others) in inside {
            // A carrier that starts inside of another one hands over what it has to that one.
            let id = self.progress.appeared[&carrier];
            let by = self.carrier_of(id).map_or(id, |c| c.id);
            for Cargo { unit, .. } in others {
                let carrier = self.get(by).unwrap();
                let hold = self.stowage(carrier, &unit).or(carrier.kind.def.holds().next().map(|h| h.0)).expect("a carrier has a hold");
                self.get_mut(by).unwrap().cargo.push(Cargo { hold, unit });
            }
        }
        match seat.map(|id| (id, self.carrier_of(id).map(|c| c.id))) {
            Some((_, Some(carrier))) => self.board(carrier),
            Some((id, None)) => self.sit(id),
            None => {}
        }
    }

    pub(crate) fn move_aircraft(&mut self) {
        self.drop_wrecks();
        let decks = self.decks();
        let mut moved = vec![];
        for unit in self.units.iter().filter(|u| u.alive()) {
            let MotionState::Aircraft(state) = &unit.motion else { continue };
            let craft = unit.kind.aircraft.as_ref().unwrap();
            let mut state = (**state).clone();
            let floor = Floor::below(&self.terrain, &decks, state.position - DVec3::Y * craft.spec.center.y, state.tied.map(|t| t.lash.ship));
            state.step(craft, floor, &unit.controls);
            moved.push((unit.id, state));
        }
        for (id, moved) in moved {
            let unit = self.get_mut(id).unwrap();
            (unit.position, unit.velocity, unit.attitude) = (moved.position, moved.velocity, moved.attitude);
            if let MotionState::Aircraft(state) = &mut unit.motion {
                **state = moved;
            }
        }
        self.work_starts();
        self.move_helicopters();
        self.fly_into_things();
    }

    /// Seconds since the start of the mission.
    pub fn time(&self) -> f64 {
        self.steps as f64 * STEP
    }

    pub fn units(&self) -> &[Unit] {
        &self.units
    }

    /// Rounds of guns in flight, in no particular order.
    pub fn rounds(&self) -> &[Round] {
        &self.rounds
    }

    pub fn get(&self, id: UnitId) -> Option<&Unit> {
        self.units.binary_search_by_key(&id, |u| u.id).ok().map(|i| &self.units[i])
    }

    /// Direct access for tests and tools that arrange a situation. Players and programs act through commands.
    pub fn get_mut(&mut self, id: UnitId) -> Option<&mut Unit> {
        self.units.binary_search_by_key(&id, |u| u.id).ok().map(|i| &mut self.units[i])
    }

    /// Tells all units of a side exactly where a living unit is, like an observer that sees everything.
    pub fn observe(&mut self, side: SideId, unit: UnitId) -> Option<ContactId> {
        let now = self.time();
        let seen = self.get(unit).filter(|u| u.alive())?;
        let (position, velocity, class, hostile, under) = (seen.position, seen.velocity, seen.class(), self.hostile(Some(side), seen.side), seen.submerged());
        let (id, new) = self.pictures[side.0].number(unit);
        let sight = velocity.normalize_or(DVec3::NEG_Z);
        let estimate = Estimate::new(&Measurement { time: now, position, sight, receding: velocity.length(), error: 0.0 }, class);
        let times = Times { steady: now + 6.0, fades: now + memory(class), watched: now + TICK, viewed: now + TICK, lit: f64::NEG_INFINITY };
        let contact = Contact { id, position, velocity, seen: now, error: 0.0, class, hostile, under, unit, estimate, times, first: now };
        merge(&mut self.pictures[side.0].contacts, &contact, now);
        for member in self.units.iter_mut().filter(|u| u.side == Some(side)) {
            merge(&mut member.senses.known, &contact, now);
        }
        if new {
            self.events.push(Event::Detected { side, contact: id });
        }
        Some(id)
    }

    /// Index of a side by its name in the mission.
    pub fn side(&self, name: &str) -> Option<SideId> {
        self.progress.mission.sides.get_index_of(name).map(SideId)
    }

    /// Unit by its name in the mission.
    pub fn find(&self, name: &str) -> Option<&Unit> {
        self.units.iter().find(|u| u.name == name && !name.is_empty())
    }

    /// Id of the unit that the human controls. It stays the same after its destruction, until the player takes over another one.
    pub fn player(&self) -> UnitId {
        self.player
    }

    pub fn picture(&self, side: SideId) -> &Picture {
        &self.pictures[side.0]
    }

    /// Trees that vehicles have run over, in the order in which they fell.
    pub fn felled(&self) -> &Felled {
        &self.felled
    }

    pub fn side_name(&self, side: SideId) -> &Text {
        &self.progress.mission.sides[side.0].name
    }

    pub fn hostile(&self, a: Option<SideId>, b: Option<SideId>) -> bool {
        let sides = &self.progress.mission.sides;
        let (Some(a), Some(b)) = (a, b) else { return false };
        let against = |a: SideId, b: SideId| sides[a.0].enemies.iter().any(|e| sides.get_index_of(e) == Some(b.0));
        against(a, b) || against(b, a)
    }

    /// Objectives and outcome of the mission.
    pub fn mission(&self) -> &Progress {
        &self.progress
    }

    /// What happened during the last step.
    pub fn events(&self) -> &[Event] {
        &self.events
    }
}
