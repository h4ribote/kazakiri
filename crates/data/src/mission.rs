//! Missions: units with orders on a map, objectives, and triggers that react to what happens.

use crate::map::EnvironmentChange;
use crate::place::Place;
use crate::quantity::{Angle, Duration, Length, Point, Speed};
use crate::unit::Class;
use crate::{Color, Id, IndexMap, Text};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Mission {
    pub name: Text,
    #[serde(default)]
    pub briefing: Text,
    /// Position in the mission list; equal numbers are sorted by name.
    #[serde(default)]
    pub order: i32,
    pub map: Id,
    /// Values that replace those of `environment` in the map.
    #[serde(default)]
    pub environment: EnvironmentChange,
    /// Name of the unit that the player controls at first: an aircraft, a ship or a vehicle.
    pub player: String,
    /// The mission fails when the unit of the player and all `playable` ones that have appeared are destroyed.
    #[serde(default = "yes")]
    pub player_must_survive: bool,
    pub sides: IndexMap<String, Side>,
    #[schemars(extend("maxProperties" = 500))]
    pub units: IndexMap<String, Placement>,
    #[serde(default)]
    pub routes: IndexMap<String, Route>,
    #[serde(default)]
    pub zones: IndexMap<String, Zone>,
    #[serde(default)]
    pub fields: IndexMap<String, Minefield>,
    #[serde(default)]
    pub objectives: IndexMap<String, Objective>,
    #[serde(default)]
    pub triggers: IndexMap<String, Trigger>,
}

impl Mission {
    /// Chosen units in the order in which they appear: as in the mission, but each after the one that it starts in, on or before.
    pub fn appearing(&self, chosen: impl Fn(&str, &Placement) -> bool) -> Vec<(&str, &Placement)> {
        let mut units: Vec<(&str, &Placement)> = self.units.iter().map(|(name, p)| (name.as_str(), p)).filter(|(name, p)| chosen(name, p)).collect();
        let bases = |p| std::iter::successors(Some(p), |p: &&Placement| self.units.get(p.start.base()?)).take(self.units.len()).count();
        units.sort_by_key(|(_, p)| bases(p));
        units
    }
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Side {
    pub name: Text,
    pub color: Color,
    /// Names of hostile sides. Hostility is mutual.
    #[serde(default)]
    pub enemies: Vec<String>,
    /// Names of airfields on which aircraft and helicopters of the side get ammunition, fuel and repair.
    #[serde(default)]
    pub airfields: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    pub unit: Id,
    pub side: String,
    /// Name shown to the player instead of that of the unit.
    #[serde(default)]
    pub name: Option<Text>,
    pub start: Start,
    #[serde(default)]
    pub orders: Orders,
    /// Number of loaded units per launcher, where it is lower than in the definition.
    #[serde(default)]
    pub loads: IndexMap<String, u32>,
    /// A vehicle with a `setup` stands unfolded and ready at the start.
    #[serde(default)]
    pub set_up: bool,
    /// The unit appears only when a trigger spawns it.
    #[serde(default)]
    pub waits: bool,
    /// The player may take over the unit, which must be on the side of the unit named by `player`.
    #[serde(default)]
    pub playable: bool,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Start {
    /// Standing on the runway of an airfield, ready for takeoff.
    Runway(String),
    /// In a hold of another unit, given by its name. The unit appears in the world when it is unloaded.
    Aboard(String),
    /// On the deck of a ship, at one of its places.
    Deck(Berth),
    /// In the air on the last part of a landing, ready to touch down.
    Approach(Glidepath),
    #[serde(untagged)]
    At(StartPoint),
}

impl Start {
    /// Unit in or on which this one starts.
    pub fn carrier(&self) -> Option<&str> {
        match self {
            Start::Aboard(name) => Some(name),
            Start::Deck(berth) => Some(&berth.ship),
            Start::Runway(_) | Start::Approach(_) | Start::At(_) => None,
        }
    }

    /// Name of what the place of the start depends on: a unit, or an airfield.
    fn base(&self) -> Option<&str> {
        if let Start::Approach(a) = self { Some(&a.to) } else { self.carrier() }
    }
}

/// Start before a landing with wings: on the middle line and the slope, with gear, flaps and hook down, the right speed and little fuel.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Glidepath {
    /// Name of an airfield, or of a ship whose deck has a landing area.
    pub to: String,
    /// Way to the place at which the wheels touch.
    #[schemars(extend("least" = "500m", "most" = "20km"))]
    pub distance: Length,
}

/// Place on the deck of a ship.
#[derive(Clone, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Berth {
    /// Name of the ship in the mission.
    pub ship: String,
    /// Mount that its deck lists.
    pub place: String,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartPoint {
    #[schemars(with = "Place")]
    pub at: Point,
    /// Clockwise from north.
    #[serde(default)]
    pub heading: Angle,
    /// Height above the sea of aircraft.
    #[serde(default)]
    #[schemars(extend("least" = "0m", "most" = "50km"))]
    pub altitude: Length,
    /// How much deeper than afloat a submarine lies.
    #[serde(default)]
    #[schemars(extend("least" = "0m", "most" = "2km"))]
    pub depth: Length,
    #[serde(default)]
    #[schemars(extend("most" = "3000m/s"))]
    pub speed: Speed,
}

/// What a unit does without a human. Everything may be changed later by triggers.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Orders {
    /// Name of a route to follow.
    pub route: Option<String>,
    /// Names of units to attack with every suitable weapon once they are detected.
    pub attack: Vec<String>,
    /// Kinds of hostile units that an airplane, a ship or a submarine looks for and attacks inside of a zone.
    pub hunt: Option<Hunt>,
    /// Name of a unit of the own side that an aircraft flies beside and protects from hostile aircraft.
    pub escort: Option<String>,
    /// Weapons stay silent except in orders to attack.
    pub hold_fire: bool,
    /// Name of a zone at which weapons that release at places fire without a contact, as long as they have no other target.
    pub bombard: Option<String>,
    /// Name of a zone in which a ship lays its mines, one after the other, while it follows its route.
    pub lay: Option<String>,
    /// Name of a unit with a hold that this one goes to and gets into. A vehicle that carries waits for all that have this order.
    pub board: Option<String>,
    /// Unloads everything at the end of the route, or at once without one. The units then follow their own orders.
    pub unload: bool,
    /// Beach onto which a landing ship or a hovercraft runs, to unload everything there before it follows its route.
    pub beach: Option<Beach>,
    /// Name of a zone along whose edge an aircraft circles as soon as it has no route or has reached the end of it.
    pub orbit: Option<String>,
    /// Name of an airfield, or of a ship with a deck that suits the aircraft, on which an aircraft lands when its route is over, its weapons are used up or its fuel only lasts for the way.
    pub land: Option<String>,
    /// Names of zones in which a vehicle takes a firing position, one after the other. It then neither follows its route nor closes in on what it shall attack.
    pub positions: Vec<String>,
    /// Pings as often as a sonar of the unit allows.
    pub ping: bool,
    /// Components that are switched on or off, by name.
    pub switches: IndexMap<String, bool>,
}

/// Looks for hostile units without knowing their names.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Hunt {
    #[schemars(length(min = 1))]
    pub classes: Vec<Class>,
    /// Name of the zone in which they are, or will be within a minute on their present course.
    pub zone: String,
}

/// Place on a shore and the way to it.
#[derive(Clone, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Beach {
    /// Point on the way onto the beach. A landing ship stops where it touches the ground, and a hovercraft with its middle at this place.
    #[schemars(with = "Place")]
    pub at: Point,
    /// Direction in which the ship runs onto the beach, clockwise from north.
    pub heading: Angle,
    /// The ship remains on the beach with its ramp down.
    #[serde(default)]
    pub stays: bool,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Route {
    #[schemars(with = "Vec<Place>")]
    pub points: Vec<Point>,
    /// Starts again at the first point after the last one.
    #[serde(default)]
    pub repeat: bool,
    #[schemars(extend("above" = "0m/s", "most" = "3000m/s"))]
    pub speed: Speed,
    /// Height above the sea for aircraft.
    #[serde(default)]
    #[schemars(extend("above" = "0m", "most" = "50km"))]
    pub altitude: Option<Length>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Zone {
    #[schemars(with = "Place")]
    pub at: Point,
    #[schemars(extend("above" = "0m"))]
    pub radius: Length,
    /// Lowest and highest altitude above the sea.
    #[serde(default)]
    #[schemars(extend("rising" = "strictly"))]
    pub altitude: Option<[Length; 2]>,
}

/// Mines that lie in the water from the start. Their places follow from the name of the field, so that they are the same every time.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Minefield {
    /// Unit with the motion "buoy".
    pub unit: Id,
    pub side: String,
    #[schemars(with = "Place")]
    pub at: Point,
    #[schemars(extend("above" = "0m", "most" = "50km"))]
    pub radius: Length,
    #[schemars(range(min = 1, max = 300))]
    pub count: u32,
    /// Names of routes along which nothing lies, each with the width of that way.
    #[serde(default)]
    pub swept: IndexMap<String, Length>,
    /// Names of other sides that know every mine and the swept ways, as the own side always does.
    #[serde(default)]
    pub known: Vec<String>,
}

impl Minefield {
    /// Whether a side knows the field from the start.
    pub fn is_known_to(&self, side: &str) -> bool {
        self.side == side || self.known.iter().any(|k| k == side)
    }
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Objective {
    pub text: Text,
    /// The mission succeeds when every required objective is complete, and fails when one of them fails.
    #[serde(default = "yes")]
    pub required: bool,
    /// The objective stays hidden until a trigger reveals or decides it.
    #[serde(default)]
    pub hidden: bool,
    /// Place that is marked for the player.
    #[serde(default)]
    pub mark: Option<Mark>,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Zone(String),
    At(#[schemars(with = "Place")] Point),
}

/// Runs its actions once when the condition becomes true.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Trigger {
    pub when: Condition,
    #[serde(default)]
    pub delay: Duration,
    /// Runs again each time the condition becomes true after having been false.
    #[serde(default)]
    pub repeat: bool,
    #[serde(rename = "do")]
    pub actions: Vec<Action>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Condition {
    /// Always true, which runs the trigger at the start.
    Start,
    All(Vec<Condition>),
    Any(Vec<Condition>),
    Not(Box<Condition>),
    /// Time since the start of the mission.
    Time(Duration),
    /// Every named unit is destroyed.
    Destroyed(Vec<String>),
    /// A unit has lost a part of its health, or is destroyed.
    Damaged(String),
    /// Every unit of the side that has appeared so far is destroyed; missiles, shells and decoys do not count.
    SideDestroyed(String),
    /// A unit is inside a zone.
    Inside { unit: String, zone: String },
    /// At least one unit of the class "vehicle" of the side is inside a zone, and none of its enemies. Carried units do not count.
    Held { zone: String, side: String },
    /// At most a number of the mines of a field are left.
    Cleared {
        field: String,
        #[serde(default)]
        left: u32,
    },
    /// A side has detected a unit at any time so far.
    Detected { unit: String, by: String },
    /// A unit has heard another one with its sonar at any time so far, whether or not it knows its place.
    Heard { unit: String, by: String },
    /// A unit has released something of the class.
    Launched { by: String, class: Class },
    /// A launcher of a unit is empty, and nothing that it released is in the world any more.
    Spent { unit: String, launcher: String },
    /// An aircraft flies, after having stood on the ground.
    Airborne(String),
    /// An aircraft stands still on a runway, after having flown. Without an airfield, any ground counts, but no deck.
    Landed {
        unit: String,
        #[serde(default)]
        airfield: Option<String>,
    },
    /// An aircraft that has flown stands on the deck of a ship.
    OnDeck { unit: String, ship: String },
    /// A vehicle with a `setup` is unfolded, and all of its components can work.
    SetUp(String),
    /// The player sits in the unit.
    Manned(String),
    /// The unit is in the hold of another one.
    Carried(String),
    /// Another trigger has run.
    Done(String),
    /// An objective is complete.
    Complete(String),
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    /// Radio message to the player.
    Message {
        text: Text,
        #[serde(default)]
        from: Option<Text>,
        /// Units that say it. As soon as all of them are lost, nobody does.
        #[serde(default)]
        speaker: Vec<String>,
        /// Name of somebody else who says it after their loss.
        #[serde(default)]
        instead: Option<Text>,
    },
    /// Makes waiting units appear.
    Spawn(Vec<String>),
    /// Puts units back to their start as new, wherever they are and also after their loss. The player keeps the seat.
    Restart(Vec<String>),
    Reveal(String),
    Complete(String),
    Fail(String),
    /// Replaces the orders of a unit. One that still waits receives them when it appears.
    Order { unit: String, orders: Box<Orders> },
    /// Ends the mission with success or failure regardless of the objectives.
    End { success: bool },
}
