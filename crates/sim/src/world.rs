//! The world and the order of events within a step.

use crate::event::{Command, Event, Order};
use crate::flight::{Controls, STEP, State, facing};
use crate::kind::{Kind, Kinds};
use crate::logic::Signal;
use crate::missile::MissileState;
use crate::mission::{self, Progress};
use crate::picture::Picture;
use crate::pilot::Orders;
use crate::random::Random;
use crate::sensors::{Airwaves, Senses};
use crate::ship::ShipState;
use crate::unit::{EquipmentState, MotionState, SideId, Unit, UnitId};
use anyhow::{Context, Result, bail};
use glam::{DQuat, DVec3};
use kazakiri_data::mission::{Placement, Start};
use kazakiri_data::unit::Motion;
use kazakiri_data::{Id, Library, Text};
use kazakiri_terrain::Terrain;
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
        mission::check(&mission, library).with_context(|| format!("mission \"{id}\""))?;
        let map = library.maps.get(&mission.map).with_context(|| format!("map \"{}\" does not exist", mission.map))?;
        let terrain = Arc::new(Terrain::new(map).with_context(|| format!("map \"{}\"", mission.map))?);
        let mut world = World {
            kinds: kinds.clone(),
            terrain,
            units: vec![],
            pictures: mission.sides.iter().map(|_| Picture::default()).collect(),
            airwaves: Airwaves::default(),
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
            world.add(kind, "", None, place, DVec3::ZERO, DQuat::from_rotation_y(-heading));
        }
        for (name, placement) in mission.units.iter().filter(|(_, p)| !p.waits) {
            world.place(name, placement).with_context(|| format!("mission \"{id}\": units.{name}"))?;
        }
        world.player = world.find(&mission.player).with_context(|| format!("mission \"{id}\": player: unit \"{}\" does not exist at the start", mission.player))?.id;
        world.get_mut(world.player).unwrap().manned = true;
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
                let attitude = DQuat::from_rotation_y(-*s.heading);
                // Ships float with their center at the height that it has in the model.
                let y = match kind.def.motion {
                    Motion::Ship(_) => kind.center.y,
                    Motion::Fixed(_) => self.terrain.surface(x, z),
                    _ => *s.altitude,
                };
                (DVec3::new(x, y, z), attitude * DVec3::NEG_Z * *s.speed, attitude)
            }
        };
        let id = self.add(kind, name, Some(SideId(side)), position, velocity, attitude);
        let runway = matches!(p.start, Start::Runway(_));
        let unit = self.get_mut(id).unwrap();
        if let Some(label) = &p.name {
            unit.label = label.clone();
        }
        unit.orders = Orders { given: p.orders.clone(), next: 0 };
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
        Ok(id)
    }

    pub(crate) fn add(&mut self, kind: Arc<Kind>, name: &str, side: Option<SideId>, position: DVec3, velocity: DVec3, attitude: DQuat) -> UnitId {
        let id = UnitId(self.next);
        self.next += 1;
        let motion = match &kind.def.motion {
            Motion::Aircraft(_) => MotionState::Aircraft(Box::new(State { attitude, ..State::airborne(kind.aircraft.as_ref().unwrap(), position, velocity) })),
            Motion::Ship(_) => MotionState::Ship(ShipState::default()),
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
            manned: false,
            orders: Orders::default(),
            target: None,
            launch: None,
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
            Order::Fly(controls) => unit.controls = controls.clone(),
            Order::Target(contact) => unit.target = *contact,
            Order::Switch(name, on) => {
                if let Some(i) = unit.kind.component(name) {
                    unit.equipment[i].on = *on;
                }
            }
            Order::Launch(name) => {
                let result = match unit.kind.component(name) {
                    Some(i) => self.launch(command.unit, i).map(|_| ()),
                    None => Err(crate::event::Refusal::Unknown),
                };
                if let Err(reason) = result {
                    self.events.push(Event::Refused { unit: command.unit, component: name.clone(), reason });
                }
            }
        }
    }

    fn move_aircraft(&mut self) {
        for unit in &mut self.units {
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

    pub(crate) fn get_mut(&mut self, id: UnitId) -> Option<&mut Unit> {
        self.units.binary_search_by_key(&id, |u| u.id).ok().map(|i| &mut self.units[i])
    }

    /// Unit by its name in the mission.
    pub fn find(&self, name: &str) -> Option<&Unit> {
        self.units.iter().find(|u| u.name == name && !name.is_empty())
    }

    /// Id of the unit that the human controls. It stays the same after its destruction.
    pub fn player(&self) -> UnitId {
        self.player
    }

    pub fn picture(&self, side: SideId) -> &Picture {
        &self.pictures[side.0]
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

    /// Attitude with the nose along a direction and level wings.
    pub fn facing(direction: DVec3) -> DQuat {
        facing(direction)
    }
}
