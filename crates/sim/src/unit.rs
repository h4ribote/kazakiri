//! State of one unit.

use crate::cargo::{Cargo, Transfer};
use crate::deck::{Lashing, StartState};
use crate::event::{Defence, Drive};
use crate::flight::{Controls, Crash, State};
use crate::kind::{Kind, Place};
use crate::lob::Correction;
use crate::logic::Signal;
use crate::missile::MissileState;
use crate::picture::ContactId;
use crate::pilot::Orders;
use crate::rotor;
use crate::rounds::Fire;
use crate::sensors::Senses;
use crate::setup::{SetupState, settled};
use crate::ship::ShipState;
use crate::supply::Service;
use crate::torpedo::TorpedoState;
use crate::vehicle::VehicleState;
use crate::vehicle::driver::Driver;
use crate::weapons::Noticed;
use glam::{DQuat, DVec3};
use kazakiri_data::Text;
use kazakiri_data::model::{SETUP_INPUT, numbered};
use kazakiri_data::unit::component::{Gun, Launcher};
use kazakiri_data::unit::{Class, Component, Motion};
use std::sync::Arc;

/// Never reused within a world, and rising in the order of appearance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UnitId(pub u32);

impl UnitId {
    /// Share of a period, evenly spread over the units, by which regular work of a unit is shifted.
    pub(crate) fn phase(self) -> f64 {
        (self.0 as f64 * 0.618_033_988_749_895).fract()
    }
}

/// Index into the sides of the mission.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SideId(pub usize);

pub struct Unit {
    pub id: UnitId,
    /// Name in the mission; empty for launched units and objects of the map.
    pub name: String,
    pub label: Text,
    pub kind: Arc<Kind>,
    pub side: Option<SideId>,
    /// World position of the center of the kind.
    pub position: DVec3,
    pub velocity: DVec3,
    pub attitude: DQuat,
    pub motion: MotionState,
    pub health: f64,
    /// Time of the destruction. Wrecks fall or sink until they are gone.
    pub destroyed: Option<f64>,
    /// Time of the appearance.
    pub born: f64,
    /// State of every component, in the order of the kind.
    pub equipment: Vec<EquipmentState>,
    /// Progress of the setup of a vehicle that has one.
    pub setup: Option<SetupState>,
    /// Values of the signals of the program.
    pub signals: Vec<Signal>,
    /// State of the blocks of the program.
    pub memory: Vec<Signal>,
    pub senses: Senses,
    /// Controls of aircraft.
    pub controls: Controls,
    /// Controls of ships and vehicles.
    pub drive: Drive,
    /// Direction in which a human looks for a target.
    pub sight: Option<DVec3>,
    /// Place that the line of sight meets, or one far away on it.
    pub(crate) focus: Option<DVec3>,
    pub defence: Defence,
    /// A human controls the unit.
    pub manned: bool,
    pub orders: Orders,
    /// Contact that weapons are launched at.
    pub target: Option<ContactId>,
    /// Place on the ground at which weapons that release at places are fired without a contact.
    pub spot: Option<DVec3>,
    /// The unit behind the chosen contact and its last known place.
    pub(crate) aimed: Option<(UnitId, DVec3)>,
    /// Time at which a warhead of another side last went off around a vehicle.
    pub(crate) shelled: f64,
    pub launch: Option<Launch>,
    /// Hostile and ordered contacts that the fire control has noticed, sorted by contact.
    pub(crate) noticed: Vec<Noticed>,
    pub(crate) engagements: Vec<Engagement>,
    /// Time at which a wreck disappears.
    pub(crate) leaves: Option<f64>,
    /// Units inside of this one, in the order in which they came in.
    pub cargo: Vec<Cargo>,
    /// Loading or unloading that is under way.
    pub transfer: Option<Transfer>,
    /// Time up to which an automatic driver stands still, because units pass.
    pub(crate) halts: f64,
    /// What suppliers give the unit now.
    pub(crate) service: Service,
}

/// Target that a fire control attacks with launchers.
#[derive(Clone, Debug)]
pub struct Engagement {
    /// Index of the fire control among the components.
    pub control: usize,
    pub contact: ContactId,
    /// Index of the radar that lights up the target.
    pub director: Option<usize>,
    /// Launches of the current salvo.
    pub shots: u32,
    /// Time from which the next salvo may start.
    pub next: f64,
}

pub enum MotionState {
    Aircraft(Box<State>),
    Helicopter(Box<rotor::State>),
    Ship(ShipState),
    Vehicle(VehicleState),
    Missile(MissileState),
    Torpedo(TorpedoState),
    Buoy,
    Cloud,
    Fixed,
}

/// What something is released at.
#[derive(Clone, Copy, Debug)]
pub struct Goal {
    /// The contact there, or `None` for a mere place.
    pub contact: Option<ContactId>,
    pub at: DVec3,
    pub velocity: DVec3,
}

/// High arc of a shell or rocket.
#[derive(Clone, Copy, Debug)]
pub struct Lobbed {
    /// Share of the full charge, which for a rocket is that of the time for which its engine burns.
    pub(crate) charge: f64,
    /// Index of the cannon among the components of the unit that has fired it.
    pub component: usize,
    /// Time at which it is expected to come down.
    pub lands: f64,
}

/// How a unit left its launcher.
#[derive(Clone, Copy, Debug)]
pub struct Launch {
    pub by: UnitId,
    /// Class of that unit, which may be gone.
    pub(crate) carrier: Class,
    /// Where that unit was then.
    pub(crate) from: DVec3,
    pub time: f64,
    /// The assigned target as known at the launch.
    pub target: Option<Goal>,
    /// Flight in a high arc.
    pub lobbed: Option<Lobbed>,
    /// It is a shell or a rocket that left a cannon. Nobody waits for its result, and it hits everything in its way that does not belong to the own side.
    pub shell: bool,
    /// The unit behind that contact, which only seekers and fuses use.
    pub(crate) prey: Option<UnitId>,
}

#[derive(Clone, Debug)]
pub struct EquipmentState {
    pub working: bool,
    pub on: bool,
    /// How far the component has come out, from 0 while it is stowed to 1 when it is ready. Without a `setup` it is always 1.
    pub out: f64,
    /// The crew keeps the component silent for now, whatever its switch says.
    pub hushed: bool,
    /// Units left in a launcher or rounds left in a gun.
    pub count: u32,
    /// Share of the next unit or round that a supplier has handed over already.
    pub(crate) filled: f64,
    /// Time up to which a supplier fills the weapon, whose automatic fire waits for it.
    pub(crate) filling: f64,
    /// Full loads that a supply component with a `stock` has left.
    pub stock: f64,
    /// Time from which the component can act again.
    pub ready: f64,
    /// Direction relative to the rest position in radians, positive to the right and up.
    pub azimuth: f64,
    pub elevation: f64,
    /// Turns of a rotating antenna.
    pub scan: f64,
    /// Contact that a launcher, gun or fire radar turns toward.
    pub aim: Option<ContactId>,
    /// A human holds the trigger of the gun.
    pub trigger: bool,
    /// Time up to which the component belongs to a human who has used it, or to an automatic pilot who keeps it back, so that the fire control leaves it alone.
    pub(crate) claimed: f64,
    /// For every barrel of a gun or launcher, how far it has not yet come back from the last shot: 1 at the shot and 0 at rest.
    pub recoil: Vec<f64>,
    /// Moving parts of the starts of a deck, in their order.
    pub(crate) starts: Vec<StartState>,
    /// Rounds that revolving barrels have moved on by.
    pub spin: f64,
    /// The present fire of a gun.
    pub(crate) fire: Fire,
    /// What a cannon with a high arc has learned about the place that it fires at.
    pub(crate) correction: Correction,
    /// Time up to which the doors before the launcher stay open.
    pub(crate) opened: f64,
    /// Time up to which a release that a human has asked for waits for the doors.
    pub(crate) pending: f64,
    /// Moment at which the next bomb of a human leaves its place, once it is near.
    pub(crate) due: Option<f64>,
}

impl EquipmentState {
    pub fn new(spec: &Component) -> EquipmentState {
        let barrels = match spec {
            Component::Launcher(Launcher { mounts, .. }) | Component::Gun(Gun { mounts, .. }) => mounts.len().max(1),
            _ => 0,
        };
        let on = spec.starts_on();
        EquipmentState {
            working: true,
            on,
            out: settled(spec, on),
            hushed: false,
            count: spec.capacity(),
            filled: 0.0,
            filling: 0.0,
            stock: if let Component::Supply(s) = spec { s.stock.unwrap_or(0) as f64 } else { 0.0 },
            ready: 0.0,
            azimuth: 0.0,
            elevation: 0.0,
            scan: 0.0,
            aim: None,
            trigger: false,
            claimed: 0.0,
            recoil: vec![0.0; barrels],
            starts: if let Component::Deck(d) = spec { vec![StartState::default(); d.starts.len()] } else { vec![] },
            spin: 0.0,
            fire: Fire::default(),
            correction: Correction::default(),
            opened: 0.0,
            pending: 0.0,
            due: None,
        }
    }

    /// Whether the component is intact and switched on. It may still be on its way out.
    pub fn active(&self) -> bool {
        self.working && self.on
    }

    /// Whether the component does its work now.
    pub fn works(&self) -> bool {
        self.active() && self.out >= 1.0 && !self.hushed
    }
}

impl Unit {
    pub fn alive(&self) -> bool {
        self.destroyed.is_none()
    }

    pub fn class(&self) -> Class {
        self.kind.def.class
    }

    pub fn forward(&self) -> DVec3 {
        self.attitude * DVec3::NEG_Z
    }

    /// World position of a point relative to the center.
    pub fn place(&self, at: DVec3) -> DVec3 {
        self.position + self.attitude * at
    }

    /// Position relative to the center in body axes of a point in the world.
    pub fn local(&self, point: DVec3) -> DVec3 {
        self.attitude.inverse() * (point - self.position)
    }

    /// Distance of a point in the world from the hull.
    pub fn distance(&self, point: DVec3) -> f64 {
        self.kind.hull.distance(self.local(point))
    }

    /// Unit that this one was launched at. It is attacked whoever it belongs to.
    pub(crate) fn prey(&self) -> Option<UnitId> {
        self.launch.and_then(|l| l.prey)
    }

    /// Contact that a missile or a torpedo on its way was launched at.
    pub(crate) fn quarry(&self) -> Option<ContactId> {
        self.launch.filter(|_| matches!(self.motion, MotionState::Missile(_) | MotionState::Torpedo(_))).and_then(|l| l.target?.contact)
    }

    pub fn flight(&self) -> Option<&State> {
        match &self.motion {
            MotionState::Aircraft(s) => Some(s),
            _ => None,
        }
    }

    pub fn hover(&self) -> Option<&rotor::State> {
        match &self.motion {
            MotionState::Helicopter(s) => Some(s),
            _ => None,
        }
    }

    /// Whether an aircraft or a helicopter stands or rolls on the ground.
    pub fn grounded(&self) -> bool {
        self.flight().is_some_and(|s| s.on_wheels) || self.hover().is_some_and(|s| s.on_ground)
    }

    /// How an aircraft is tied to the deck of a ship, if it stands still on one.
    pub fn lashed(&self) -> Option<Lashing> {
        self.flight().and_then(|s| s.tied).map(|t| t.lash).or_else(|| self.hover()?.lashed)
    }

    /// Whether the unit is steady enough for the crew to fire in a high arc, for which vehicles stop.
    pub(crate) fn is_steady(&self) -> bool {
        !matches!(&self.motion, MotionState::Vehicle(s) if s.speed.abs() > 0.5)
    }

    /// Whether an aircraft or a helicopter is in the air.
    pub fn flies(&self) -> bool {
        self.flight().is_some_and(|s| !s.on_wheels) || self.hover().is_some_and(|s| !s.on_ground)
    }

    /// How an aircraft or a helicopter has met the ground.
    pub fn crash(&self) -> Option<Crash> {
        self.flight().and_then(|s| s.crash).or_else(|| self.hover()?.crash)
    }

    /// Place of a mount of a component on the unit before its turret turns it. The setup of a vehicle may raise it.
    pub fn mount(&self, component: usize, mount: usize) -> &Place {
        let e = &self.kind.equipment[component];
        let raised = e.raised.as_ref().filter(|_| self.is_raised());
        &raised.map_or(&e.mounts, |(mounts, _)| mounts)[mount]
    }

    /// Point about which the mounts of a component turn.
    pub(crate) fn pivot(&self, component: usize) -> DVec3 {
        let e = &self.kind.equipment[component];
        e.raised.as_ref().filter(|_| self.is_raised()).map_or(e.pivot, |(_, pivot)| *pivot)
    }

    /// Place relative to the center at which the line of sight of a human begins: the mount "sight_up" of a vehicle that is set up, else "sight", else "eye", else the top of the body.
    pub fn lookout(&self) -> DVec3 {
        let mount = |name: &str| self.kind.model.as_ref()?.mounts.get(name).map(|m| m.at - self.kind.center);
        let raised = if self.is_set_up() { mount("sight_up") } else { None };
        raised.or_else(|| mount("sight")).or_else(|| mount("eye")).unwrap_or(DVec3::Y * self.kind.hull.high.y)
    }

    /// Controls that keep a ship or a vehicle on its present course and speed.
    pub(crate) fn helm(&self) -> Drive {
        let throttle = match (&self.motion, &self.kind.def.motion) {
            (MotionState::Ship(s), Motion::Ship(spec)) => s.lever(spec),
            (MotionState::Vehicle(s), Motion::Vehicle(spec)) => s.speed / if s.speed < 0.0 { *spec.reverse_speed } else { *spec.max_speed },
            _ => 0.0,
        };
        Drive { throttle, ..Drive::default() }
    }

    /// Hands the unit from a human to its automatic pilot, which finds everything at rest that only a human uses, and the components switched as its orders or its definition say.
    pub(crate) fn leave(&mut self) {
        if self.manned {
            let kind = self.kind.clone();
            for (i, (state, e)) in self.equipment.iter_mut().zip(&kind.equipment).enumerate().filter(|(i, _)| !kind.program.switches(*i)) {
                state.on = self.orders.given.switches.get(&kind.equipment[i].name).copied().unwrap_or(EquipmentState::new(&e.spec).on);
            }
        }
        (self.manned, self.sight, self.focus, self.spot, self.defence) = (false, None, None, None, Defence::Free);
        (self.controls.course, self.controls.landing) = (None, None);
        self.equipment.iter_mut().for_each(|e| (e.trigger, e.claimed, e.pending, e.due) = (false, 0.0, 0.0, None));
        self.orders.driver = Driver::anew(self.setup.is_some_and(|s| s.wanted));
        if let MotionState::Ship(s) = &mut self.motion {
            s.keep_course();
        }
    }

    /// Value that animations and instruments of the model follow, by the name used in model definitions.
    pub fn input(&self, name: &str) -> Option<f64> {
        if let Some(stage) = name.strip_prefix(SETUP_INPUT) {
            return self.kind.def.setup.as_ref()?.stage(stage, self.setup?.done);
        }
        if let Some((component, part)) = name.split_once('.') {
            let i = self.kind.component(component)?;
            let e = &self.equipment[i];
            // A camera has no turret of its own and looks where the human looks.
            if matches!(self.kind.equipment[i].spec, Component::Optic(_)) && matches!(part, "azimuth" | "elevation") {
                let look = self.attitude.inverse() * self.sight.filter(|_| e.works()).unwrap_or(self.forward());
                return Some(if part == "azimuth" { look.x.atan2(-look.z) } else { look.y.clamp(-1.0, 1.0).asin() });
            }
            return match part {
                "azimuth" => Some(e.azimuth),
                "elevation" => Some(e.elevation),
                "scan" => Some(e.scan),
                "count" => Some(e.count as f64),
                "recoil" => Some(e.recoil.iter().copied().fold(0.0, f64::max)),
                "spin" => Some(e.spin),
                "out" => Some(e.out),
                part => match numbered(part)? {
                    ("shuttle", i) => e.starts.get(i).map(|s| s.shuttle),
                    ("shield", i) => e.starts.get(i).map(|s| s.shield),
                    (_, i) => e.recoil.get(i).copied(),
                },
            };
        }
        let (ahead, right) = (self.forward(), self.attitude * DVec3::X);
        match name {
            "altitude" => return Some(self.position.y),
            "climb" => return Some(self.velocity.y),
            // Clockwise from north.
            "heading" => return Some(ahead.x.atan2(-ahead.z).rem_euclid(std::f64::consts::TAU)),
            "pitch" => return Some(ahead.y.clamp(-1.0, 1.0).asin()),
            // Positive with the right side down, up to half a turn in both directions.
            "bank" => return Some((-right.y).atan2((self.attitude * DVec3::Y).y)),
            "health" => return Some((self.health / self.kind.def.health).clamp(0.0, 1.0)),
            _ => {}
        }
        match (&self.motion, name) {
            (MotionState::Aircraft(s), "airspeed") => Some(s.indicated_speed()),
            (MotionState::Aircraft(s), "mach") => Some(s.flow().mach),
            (MotionState::Aircraft(s), "load") => Some(s.load.y),
            (MotionState::Aircraft(s), "alpha") => Some(s.flow().alpha),
            (MotionState::Aircraft(s), "fuel") => Some(s.fuel),
            // While the autopilot holds an axis, the stick moves with the surface.
            (MotionState::Aircraft(s), "stick_x") => Some(self.controls.roll.unwrap_or(s.aileron)),
            (MotionState::Aircraft(s), "stick_y") => Some(self.controls.pitch.unwrap_or(s.elevator)),
            (MotionState::Aircraft(_), "throttle") => Some(self.controls.lever),
            (MotionState::Aircraft(s), "elevator") => Some(s.elevator),
            (MotionState::Aircraft(s), "aileron") => Some(s.aileron),
            (MotionState::Aircraft(s), "rudder") => Some(s.rudder),
            (MotionState::Aircraft(s), "flaps") => Some(s.flaps),
            (MotionState::Aircraft(s), "gear") => Some(s.gear),
            (MotionState::Aircraft(s), "airbrake") => Some(s.airbrake),
            (MotionState::Aircraft(s), "hook") => Some(s.hook),
            (MotionState::Aircraft(s), "power") => Some(s.power),
            (MotionState::Aircraft(s), "reheat") => Some(s.reheat),
            (MotionState::Helicopter(s), "airspeed") => Some(s.indicated_speed()),
            (MotionState::Helicopter(s), "load") => Some(s.load),
            (MotionState::Helicopter(s), "fuel") => Some(s.fuel),
            (MotionState::Helicopter(s), "gear") => Some(s.gear),
            (MotionState::Helicopter(s), "power") => Some(s.effort * s.power),
            (MotionState::Helicopter(s), "rotor") => Some(s.angle / std::f64::consts::TAU),
            (MotionState::Helicopter(s), "rotor_speed") => Some(s.rotor),
            (MotionState::Helicopter(s), "throttle") => Some(s.effort),
            // The stick shows the tilt that the pilot or the assistance holds.
            (MotionState::Helicopter(s), "stick_x") => Some(s.stick()[0]),
            (MotionState::Helicopter(s), "stick_y") => Some(s.stick()[1]),
            (MotionState::Helicopter(_), "rudder") => Some(self.controls.wish.turn),
            (MotionState::Ship(s), "speed") => Some(s.throttle),
            (MotionState::Ship(s), "helm") => Some(s.helm),
            (MotionState::Ship(s), "depth") => s.dive.as_ref().map(|d| d.sunk),
            (MotionState::Ship(s), "planes") => s.dive.as_ref().map(|d| d.planes),
            (MotionState::Ship(_), "lift") => self.cushion().map(|(lift, _)| lift),
            (MotionState::Ship(_), "screw") => self.cushion().map(|(_, screw)| screw),
            (MotionState::Vehicle(s), "steer") => Some(s.steer),
            (MotionState::Vehicle(s), "travel_l") => Some(s.travel[0]),
            (MotionState::Vehicle(s), "travel_r") => Some(s.travel[1]),
            (MotionState::Vehicle(s), "swim") => Some(s.swim),
            (MotionState::Vehicle(s), "screw") => Some(s.screw),
            (MotionState::Missile(s), "power") => Some(s.burning as u8 as f64),
            (MotionState::Missile(s), "deployed") => Some(s.deployed),
            (MotionState::Torpedo(s), "power") => Some(s.wet as u8 as f64),
            (MotionState::Buoy, "power") => Some((self.position.y <= 0.0) as u8 as f64),
            (MotionState::Torpedo(_) | MotionState::Buoy, "deployed") => Some(self.is_under_parachute() as u8 as f64),
            _ => None,
        }
    }
}
