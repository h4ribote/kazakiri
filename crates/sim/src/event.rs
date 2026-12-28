//! What goes into the world and what comes out of it.

use crate::flight::Controls;
use crate::picture::ContactId;
use crate::unit::{SideId, UnitId};
use glam::{DVec2, DVec3};
use kazakiri_data::unit::component::Goods;
use kazakiri_data::{Color, Text};
use kazakiri_terrain::layout::ThingId;

/// Order of a human or a program to one unit.
#[derive(Clone, Debug)]
pub struct Command {
    pub unit: UnitId,
    pub order: Order,
}

#[derive(Clone, Debug)]
pub enum Order {
    /// Replaces the controls of an aircraft and takes it from its automatic pilot.
    Fly(Controls),
    /// Lets the automatic pilot land the aircraft of a human, on the nearest runway that is long enough or on that of an airfield. A helicopter goes down near the place where it is. `Fly` ends it.
    Land(Option<String>),
    /// Replaces the controls of a ship or a vehicle and takes it from its automatic pilot.
    Drive(Drive),
    /// Depth that a submarine goes to and keeps, in metres below that afloat. The boat keeps off the ground by itself, and at an infinite depth it follows the ground and rests on it when it stops. The automatic pilot leaves the depth as it is.
    Dive(f64),
    /// Sends a ping into the water with the first sonar that can do so.
    Ping,
    /// Hands the unit to its automatic pilot, which follows the orders of the mission.
    Release,
    /// Lets the player take over the unit, and hands the one before to its automatic pilot. Only units that `World::seats` lists can be taken.
    Board,
    /// Chooses the contact that weapons are launched at. It replaces a chosen place.
    Target(Option<ContactId>),
    /// Chooses a place on the ground, given by its way to the east and to the south in world axes, for weapons that release at places. It replaces a chosen contact.
    Spot(Option<DVec2>),
    /// Line of sight along which turrets are pointed while no target is chosen, as a direction in world axes; `None` brings them back to rest.
    Aim(Option<DVec3>),
    /// Releases one unit from a launcher, named by its component.
    Launch(String),
    /// Pulls or releases the trigger of a gun, named by its component.
    Fire(String, bool),
    /// Switches a component on or off.
    Switch(String, bool),
    /// Tells the automatic fire control of the unit what it may shoot at.
    Defend(Defence),
    /// Lets a vehicle halt and set up, or pack up. Until it is packed, it does not move.
    SetUp(bool),
    /// Takes another unit into a hold of this one. It stands near an exit, or is in a carrier beside this one.
    Load(UnitId),
    /// Sets a carried unit down, or the one that came in first.
    Unload(Option<UnitId>),
}

/// Controls of ships and vehicles.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drive {
    /// Wanted share of the highest speed, from -1 for full astern or reverse to 1.
    pub throttle: f64,
    /// Rudder, tracks or front wheels from -1 to 1, positive to the right.
    pub turn: f64,
    pub brake: bool,
}

/// What an automatic fire control may shoot at while a human commands the unit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Defence {
    /// Everything hostile that it is made for.
    #[default]
    Free,
    /// Only the chosen target.
    Target,
    Hold,
}

/// Something that happened during a step.
#[derive(Clone, Debug)]
pub enum Event {
    Appeared(UnitId),
    /// The player has taken over a unit.
    Boarded(UnitId),
    Launched { by: UnitId, component: usize, unit: UnitId },
    /// A unit is now inside of another one and no longer in the world, or came out of it.
    Loaded { unit: UnitId, by: UnitId },
    Unloaded { unit: UnitId, by: UnitId },
    /// A supplier or an airfield begins to give something to a unit, or has given it everything of this kind. What takes no longer than a second is not told.
    Served { unit: UnitId, goods: Goods, done: bool },
    /// A launch was ordered but is not possible, or loading and unloading, or the setup of the whole vehicle, which goes by the name "setup", or a ping, which goes by the name "ping".
    Refused { unit: UnitId, component: String, reason: Refusal },
    /// A round has left a barrel of a gun, whose muzzle and direction are given in world axes.
    Fired { by: UnitId, component: usize, from: DVec3, direction: DVec3 },
    /// The flight of a round has ended. The caliber is given in metres, and the color is that of the tracers of its gun.
    Struck { by: UnitId, at: DVec3, velocity: DVec3, caliber: f64, color: Color, what: Struck },
    Exploded { at: DVec3, radius: f64, on_water: bool },
    /// A shot is felt from a direction in world axes: against the way of what has hit, or toward the explosion beside the unit. Collisions have none.
    Damaged { unit: UnitId, by: Option<UnitId>, damage: f64, from: Option<DVec3> },
    ComponentLost { unit: UnitId, component: usize },
    Destroyed { unit: UnitId, by: Option<UnitId> },
    /// The unit no longer exists.
    Gone { unit: UnitId, at: DVec3 },
    /// A side sees something for the first time.
    Detected { side: SideId, contact: ContactId },
    /// A side hears something in the water of which it knew nothing. The number is that of a later contact.
    Heard { side: SideId, contact: ContactId },
    /// A unit has heard the ping of another one, after a while without a ping from there.
    PingHeard { unit: UnitId, contact: ContactId },
    Message { from: Option<Text>, text: Text },
    Objective { name: String, status: Status },
    /// The mission is decided. The world goes on.
    Ended { success: bool },
}

/// What a round has met.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Struck {
    /// A unit, whose armor has let a share of the damage through.
    Unit { unit: UnitId, share: f64 },
    /// A thing of the map, in the same way.
    Thing { thing: ThingId, share: f64 },
    Land,
    Water,
    /// Nothing until it destroyed itself.
    Air,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Unknown,
    Empty,
    NotReady,
    /// The weapon still comes out before it can work.
    Folded,
    Broken,
    NoTarget,
    TooClose,
    TooFar,
    /// The weapon or its target is under water.
    UnderWater,
    /// The submarine is deeper than its launcher works.
    TooDeep,
    /// No fire radar on a net of the unit measures the target.
    Unlit,
    /// Land or a building stands before the target of a missile that flies straight at it.
    Blocked,
    /// The missile homes on radars, and the unit hears none of the target.
    Silent,
    /// The ground slopes too much for setting up.
    Steep,
    /// The vehicle stands in water, where it cannot set up.
    Wet,
    /// The unit does not fit into a hold, or does not find room there.
    NoRoom,
    /// No place before an exit is free and firm enough for the unit.
    NoExit,
    /// Units only pass from one to the other while both stand still.
    Moving,
    /// The doors of a hold stay closed while the unit moves.
    UnderWay,
    /// Units only pass while a helicopter is close to the ground.
    TooHigh,
    /// No runway is long enough for the aircraft, or it has no wheels.
    NoRunway,
    /// No level and free ground is near enough for the helicopter.
    NoGround,
    /// The helicopter is not over water that is deep enough for its sonar, or an aircraft not over water for what belongs there.
    NoWater,
    /// The aircraft is higher or faster than its launcher or its sonar works.
    High,
    Fast,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Hidden,
    Open,
    Complete,
    Failed,
}
