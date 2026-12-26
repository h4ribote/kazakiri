//! The world and the order of events within a step.

use crate::event::{Command, Defence, Drive, Event, Order, Refusal};
use crate::flight::{Controls, STEP, State};
use crate::kind::{Kind, Kinds};
use crate::logic::Signal;
use crate::missile::MissileState;
use crate::mission::{Progress, fights};
use crate::picture::{Contact, ContactId, Estimate, Measurement, Picture, merge};
use crate::pilot::Orders;
use crate::random::Random;
use crate::sensors::{Airwaves, Senses};
use crate::ship::ShipState;
use crate::unit::{EquipmentState, MotionState, SideId, Unit, UnitId};
use crate::vehicle::way::Ways;
use crate::vehicle::{VehicleState, standing};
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
    /// Sorted by id.
    pub(crate) units: Vec<Unit>,
    pub(crate) pictures: Vec<Picture>,
    pub(crate) airwaves: Airwaves,
    /// Distance at which haze hides everything.
    pub(crate) visibility: f64,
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
        let id = mission;
        let mission = library.missions.get(id).with_context(|| format!("mission \"{id}\" does not exist"))?.value.clone();
        let mistakes = library.check_mission(&mission);
        ensure!(mistakes.is_empty(), "mission \"{id}\": {}", mistakes.join("\n"));
        let map = library.maps.get(&mission.map).with_context(|| format!("map \"{}\" does not exist", mission.map))?;
        let terrain = Arc::new(Terrain::new(map).with_context(|| format!("map \"{}\"", mission.map))?);
        let mut world = World {
            kinds: kinds.clone(),
            terrain,
            units: vec![],
            pictures: mission.sides.iter().map(|_| Picture::default()).collect(),
            airwaves: Airwaves::default(),
            visibility: *map.value.environment.changed(&mission.environment).visibility,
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
            let kind = kinds.get(&object.unit).with_context(|| format!("map \"{}\": objects.{name}", mission.map))?.clone();
            let (place, heading) = match &object.airfield {
                Some(field) => {
                    let strip = world.terrain.strip(field).with_context(|| format!("map \"{}\": objects.{name}: airfield \"{field}\" does not exist", mission.map))?;
                    (strip.place(object.at.east, -object.at.north), strip.heading + *object.heading)
                }
                None => {
                    let (x, z) = object.at.xz();
                    (DVec3::new(x, world.terrain.surface(x, z), z), *object.heading)
                }
            };
            world.add(kind, "", None, place + DVec3::Y * *object.height, DVec3::ZERO, DQuat::from_rotation_y(-heading));
        }
        for (name, placement) in mission.units.iter().filter(|(_, p)| !p.waits) {
            world.place(name, placement).with_context(|| format!("mission \"{id}\": units.{name}"))?;
        }
        world.player = world.find(&mission.player).with_context(|| format!("mission \"{id}\": player: unit \"{}\" does not exist at the start", mission.player))?.id;
        let player = world.get_mut(world.player).unwrap();
        (player.manned, player.drive) = (true, player.helm());
        Ok(world)
    }

    /// Puts a unit of the mission into the world.
    pub(crate) fn place(&mut self, name: &str, p: &Placement) -> Result<UnitId> {
        let mission = self.progress.mission.clone();
        let kind = self.kinds.get(&p.unit)?.clone();
        let side = mission.sides.get_index_of(&p.side).with_context(|| format!("side \"{}\" does not exist", p.side))?;
        let (position, velocity, attitude) = match &p.start {
            Start::Runway(field) => {
                let strip = self.terrain.strip(field).with_context(|| format!("airfield \"{field}\" does not exist"))?;
                (strip.start() + DVec3::Y * kind.center.y, DVec3::ZERO, strip.attitude())
            }
            Start::At(s) => {
                let (x, z) = s.at.xz();
                // Ships float with their center at the height that it has in the model.
                let y = match kind.def.motion {
                    Motion::Ship(_) => kind.center.y,
                    Motion::Fixed(_) => self.terrain.surface(x, z),
                    _ => *s.altitude,
                };
                let (place, attitude) = standing(&self.terrain, &kind, x, z, *s.heading).unwrap_or((DVec3::new(x, y, z), DQuat::from_rotation_y(-*s.heading)));
                (place, attitude * DVec3::NEG_Z * *s.speed, attitude)
            }
        };
        let id = self.add(kind, name, Some(SideId(side)), position, velocity, attitude);
        let runway = matches!(p.start, Start::Runway(_));
        let unit = self.get_mut(id).unwrap();
        if let Some(label) = &p.name {
            unit.label = label.clone();
        }
        for (component, count) in &p.loads {
            let i = unit.kind.component(component).with_context(|| format!("loads: component \"{component}\" does not exist"))?;
            unit.equipment[i].count = *count;
        }
        if let MotionState::Aircraft(s) = &mut unit.motion {
            if runway {
                (s.gear, s.on_wheels) = (1.0, true);
                unit.controls.brake = true;
            } else {
                s.power = 0.8;
                (unit.controls.gear, unit.controls.lever) = (false, 0.8);
            }
        } else if runway {
            bail!("only aircraft can start on a runway");
        }
        self.progress.appeared.insert(name.to_string(), id);
        let orders = self.progress.orders.get(name).unwrap_or(&p.orders).clone();
        self.give(id, orders);
        Ok(id)
    }

    /// Replaces the orders of a unit and sets the switches named in them.
    pub(crate) fn give(&mut self, id: UnitId, orders: kazakiri_data::mission::Orders) {
        let Some(unit) = self.get_mut(id).filter(|u| u.alive()) else { return };
        for (component, on) in &orders.switches {
            if let Some(i) = unit.kind.component(component) {
                unit.equipment[i].on = *on;
            }
        }
        unit.orders = Orders::new(orders);
    }

    pub(crate) fn add(&mut self, kind: Arc<Kind>, name: &str, side: Option<SideId>, position: DVec3, velocity: DVec3, attitude: DQuat) -> UnitId {
        let id = UnitId(self.next);
        self.next += 1;
        if let Some(side) = side.filter(|_| fights(kind.def.class)) {
            self.progress.fielded.insert(side);
        }
        let motion = match &kind.def.motion {
            Motion::Aircraft(_) => MotionState::Aircraft(Box::new(State { attitude, ..State::airborne(kind.aircraft.as_ref().unwrap(), position, velocity) })),
            Motion::Ship(spec) => MotionState::Ship(ShipState::new(crate::ship::heading(attitude * DVec3::NEG_Z), velocity.length(), spec)),
            Motion::Vehicle(_) => MotionState::Vehicle(VehicleState::new(attitude, velocity.length())),
            Motion::Missile(_) => MotionState::Missile(MissileState::default()),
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
            launch: None,
            noticed: vec![],
            engagements: vec![],
            leaves: None,
            kind,
        });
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
            self.sense();
            self.think();
            self.steer();
            self.defend();
        }
        self.move_aircraft();
        self.move_ships();
        self.move_vehicles();
        self.move_missiles();
        self.settle();
        self.steps += 1;
        if self.steps.is_multiple_of(STEPS_PER_TICK) {
            self.progress();
        }
    }

    fn obey(&mut self, command: &Command) {
        let Some(unit) = self.get_mut(command.unit).filter(|u| u.alive()) else { return };
        match &command.order {
            Order::Fly(controls) => (unit.manned, unit.controls) = (true, controls.clone()),
            Order::Drive(drive) => (unit.manned, unit.drive) = (true, *drive),
            Order::Release => unit.leave(),
            Order::Board => self.board(command.unit),
            Order::Target(contact) => unit.target = *contact,
            Order::Aim(direction) => self.look_along(command.unit, *direction),
            Order::Fire(name, pulled) => {
                let result = match unit.kind.component(name) {
                    Some(i) => self.pull(command.unit, i, *pulled),
                    None => Err(Refusal::Unknown),
                };
                self.refuse(command.unit, name, result);
            }
            Order::Defend(defence) => unit.defence = *defence,
            Order::Switch(name, on) => {
                if let Some(i) = unit.kind.component(name) {
                    unit.equipment[i].on = *on;
                }
            }
            Order::Launch(name) => {
                let result = match unit.kind.component(name) {
                    Some(i) => {
                        self.claim(command.unit, i);
                        self.launch(command.unit, i).map(|_| ())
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
    fn board(&mut self, id: UnitId) {
        if id == self.player || !self.seats().contains(&id) {
            return;
        }
        if let Some(before) = self.get_mut(self.player) {
            before.leave();
        }
        self.player = id;
        let unit = self.get_mut(id).unwrap();
        unit.manned = true;
        unit.drive = unit.helm();
        self.events.push(Event::Boarded(id));
    }

    pub(crate) fn move_aircraft(&mut self) {
        self.drop_wrecks();
        for unit in self.units.iter_mut().filter(|u| u.alive()) {
            let MotionState::Aircraft(state) = &mut unit.motion else { continue };
            state.step(unit.kind.aircraft.as_ref().unwrap(), &self.terrain, &unit.controls);
            (unit.position, unit.velocity, unit.attitude) = (state.position, state.velocity, state.attitude);
        }
    }

    /// Seconds since the start of the mission.
    pub fn time(&self) -> f64 {
        self.steps as f64 * STEP
    }

    pub fn units(&self) -> &[Unit] {
        &self.units
    }

    pub fn get(&self, id: UnitId) -> Option<&Unit> {
        self.units.binary_search_by_key(&id, |u| u.id).ok().map(|i| &self.units[i])
    }

    /// Direct access for tests and tools that arrange a situation. Players and programs act through commands.
    pub fn get_mut(&mut self, id: UnitId) -> Option<&mut Unit> {
        self.units.binary_search_by_key(&id, |u| u.id).ok().map(|i| &mut self.units[i])
    }

    /// Tells all units of a side exactly where a unit is, like an observer that sees everything.
    pub fn observe(&mut self, side: SideId, unit: UnitId) -> Option<ContactId> {
        let now = self.time();
        let seen = self.get(unit)?;
        let (position, velocity, class, hostile) = (seen.position, seen.velocity, seen.class(), self.hostile(Some(side), seen.side));
        let (id, new) = self.pictures[side.0].number(unit);
        let sight = velocity.normalize_or(DVec3::NEG_Z);
        let estimate = Estimate::new(&Measurement { time: now, position, sight, receding: velocity.length(), error: 0.0 }, class);
        let contact = Contact { id, position, velocity, seen: now, error: 0.0, class, hostile, unit, estimate, fades: now + 6.0, watched: now + TICK };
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
