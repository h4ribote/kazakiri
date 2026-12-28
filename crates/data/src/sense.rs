//! Missions that could be started but cannot work as they are written.

use crate::mission::{Action, Condition, Mission, Orders, Start};
use crate::problem::{Item, hint};
use crate::unit::component::Deck;
use crate::unit::{Class, Component, Motion, Unit};
use crate::{Id, IndexMap, Library, Map, Text, course};
use std::collections::BTreeSet;

/// Farthest start beyond the edge of the map in metres.
const OUTSKIRTS: f64 = 200_000.0;
/// Largest width of a swept way in metres.
const WIDEST: f64 = 10_000.0;

/// Whether a fire control of a unit has a launcher that releases at places.
fn bombards(unit: &Unit) -> bool {
    let at_places = |name: &String| matches!(unit.components.get(name), Some(Component::Launcher(l)) if l.releases_at_places());
    unit.components.values().any(|c| matches!(c, Component::FireControl(f) if f.weapons.iter().any(at_places)))
}

struct Senses<'a> {
    library: &'a Library,
    mission: &'a Mission,
    found: Vec<(Item, String)>,
}

/// Finds mistakes in a mission whose names all refer to something; entries with unknown names are passed over. Whatever depends on the terrain is not among them.
pub fn check(library: &Library, mission: &Mission) -> Vec<(Item, String)> {
    let top = Item::default();
    let mut senses = Senses { library, mission, found: vec![] };
    senses.seats();
    for (name, side) in &mission.sides {
        if let Some(i) = side.enemies.iter().position(|e| e == name) {
            senses.add(top.key("sides").key(name).key("enemies").index(i), format!("the side \"{name}\" cannot be its own enemy"));
        }
    }
    senses.starts(library.maps.get(&mission.map).map(|m| &*m.value));
    senses.cargo();
    senses.fields();
    for (name, unit) in &mission.units {
        senses.orders(&top.key("units").key(name).key("orders"), name, &unit.orders);
    }
    senses.triggers();
    senses.found.extend(course::check(mission));
    senses.found
}

impl Senses<'_> {
    fn add(&mut self, item: Item, message: String) {
        self.found.push((item, message));
    }

    /// How a unit of the mission moves, if both the unit and its definition exist.
    fn motion(&self, unit: &str) -> Option<&Motion> {
        let placement = self.mission.units.get(unit)?;
        self.library.units.get(&placement.unit).map(|u| &u.value.motion)
    }

    /// Whether a definition is a mine, as far as it is known.
    fn is_mine(&self, unit: &Id) -> bool {
        self.library.units.get(unit).is_none_or(|u| u.value.is_mine())
    }

    /// Checks what lies in the fields of mines, and how wide their swept ways are.
    fn fields(&mut self) {
        for (name, field) in &self.mission.fields {
            let at = Item::default().key("fields").key(name);
            if !self.is_mine(&field.unit) {
                self.add(at.key("unit"), format!("\"{}\" is no mine; a field consists of units with the class \"mine\"", field.unit));
            }
            for (route, width) in field.swept.iter().filter(|(_, w)| !(***w > 0.0 && ***w <= WIDEST)) {
                self.add(at.key("swept").key(route), format!("a swept way is wider than 0m and at most {:.0}km wide, not {:.0}m", WIDEST / 1000.0, **width));
            }
        }
    }

    /// Whether a unit of the mission can set up, as far as its definition is known.
    fn sets_up(&self, unit: &str) -> bool {
        let definition = self.mission.units.get(unit).and_then(|p| self.library.units.get(&p.unit));
        definition.is_none_or(|u| u.value.setup.is_some())
    }

    fn definition(&self, unit: &str) -> Option<&Unit> {
        let placement = self.mission.units.get(unit)?;
        self.library.units.get(&placement.unit).map(|u| &*u.value)
    }

    /// Why a unit can never get into another one, if both and their definitions exist.
    fn misfit(&self, name: &str, carrier: &str) -> Option<String> {
        let (unit, other) = (self.definition(name)?, self.definition(carrier)?);
        let side = |name: &str| &self.mission.units[name].side;
        if name == carrier {
            Some("a unit cannot carry itself".into())
        } else if side(name) != side(carrier) {
            Some(format!("\"{carrier}\" belongs to the other side \"{}\"", side(carrier)))
        } else if other.holds().next().is_none() {
            Some(format!("\"{carrier}\" has no component of the type \"hold\", so that it carries nothing"))
        } else {
            let Some(parcel) = unit.parcel() else { return Some(format!("\"{}\" cannot be carried; only vehicles can, and units that stand on the ground with an entry \"carried\"", self.mission.units[name].unit)) };
            let [width, height, length] = parcel;
            (!other.holds().any(|(.., h)| h.takes([parcel]))).then(|| format!("the unit is {width:.1}m wide, {height:.1}m high and {length:.1}m long, which fits into no hold of \"{carrier}\""))
        }
    }

    /// Why a unit can never stand on the deck of another one, or land there, if both and their definitions exist.
    fn no_deck(&self, name: &str, ship: &str, lands: bool) -> Option<String> {
        let (unit, other) = (self.definition(name)?, self.definition(ship)?);
        let side = |name: &str| &self.mission.units[name].side;
        if !matches!(unit.motion, Motion::Aircraft(_) | Motion::Helicopter(_)) {
            return Some(format!("\"{name}\" is no aircraft, and only these use the decks of ships"));
        }
        if side(name) != side(ship) {
            return Some(format!("\"{ship}\" belongs to the other side \"{}\"", side(ship)));
        }
        let Some(deck) = other.deck() else { return Some(format!("\"{ship}\" has no component of the type \"deck\"")) };
        match &unit.motion {
            Motion::Aircraft(a) if a.legs.is_empty() => Some(format!("\"{name}\" has no \"legs\" on which it could stand")),
            Motion::Aircraft(a) if lands && a.hook.is_none() => Some(format!("\"{name}\" has no \"hook\", with which aircraft with wings stop on a deck")),
            Motion::Aircraft(_) if lands && deck.landing.is_none() => Some(format!("the deck of \"{ship}\" has no \"landing\" for aircraft with wings")),
            Motion::Aircraft(_) if !lands && deck.starts.is_empty() => Some(format!("the deck of \"{ship}\" has no \"starts\" for aircraft with wings")),
            _ => None,
        }
    }

    /// Places on a deck at which a unit may start.
    fn places<'b>(&self, name: &str, deck: &'b Deck) -> Vec<&'b str> {
        if matches!(self.motion(name), Some(Motion::Aircraft(_))) { deck.starts.keys().chain(&deck.parking).map(String::as_str).collect() } else { deck.mounts.iter().map(String::as_str).collect() }
    }

    /// Units that start inside of other ones.
    fn cargo(&mut self) {
        let mission = self.mission;
        let mut aboard: IndexMap<&str, Vec<&str>> = IndexMap::new();
        for (name, placement) in &mission.units {
            let Start::Aboard(carrier) = &placement.start else { continue };
            let Some(other) = mission.units.get(carrier) else { continue };
            let at = Item::default().key("units").key(name);
            let item = at.key("start").key("aboard");
            if let Some(mistake) = self.misfit(name, carrier) {
                self.add(item, mistake);
            } else if matches!(other.start, Start::Aboard(_)) {
                self.add(item, format!("\"{carrier}\" starts inside of another unit itself, and a unit that is carried cannot carry others"));
            } else if *name == mission.player {
                self.add(item, "the player needs a unit that is in the world from the start; let the player begin in the carrier".into());
            } else if other.waits && !placement.waits {
                self.add(item, format!("\"{carrier}\" waits to be spawned, so that nobody can be inside from the start; add \"waits = true\" and spawn both together"));
            } else if placement.set_up {
                self.add(at.key("set_up"), "a unit that is carried cannot stand set up".into());
            } else {
                aboard.entry(carrier).or_default().push(name);
            }
        }
        for (carrier, names) in aboard {
            // The same rule as in the simulation: every unit takes the first hold with room.
            let Some(other) = self.definition(carrier) else { continue };
            let holds: Vec<_> = other.holds().map(|(.., h)| h).collect();
            let mut stowed: Vec<Vec<[f64; 3]>> = vec![vec![]; holds.len()];
            let full = names.iter().find(|name| {
                let Some(parcel) = self.definition(name).and_then(Unit::parcel) else { return false };
                let place = holds.iter().zip(&mut stowed).find(|(hold, inside)| hold.takes(inside.iter().copied().chain([parcel])));
                place.map(|(_, inside)| inside.push(parcel)).is_none()
            });
            if let Some(name) = full {
                self.add(Item::default().key("units").key(name).key("start").key("aboard"), format!("\"{carrier}\" has no room for this unit beside the others that start inside of it"));
            }
        }
    }

    /// Units that the player controls or may take over.
    fn seats(&mut self) {
        let mission = self.mission;
        const SEATS: &str = "aircraft, ships, vehicles, and fixed units with an optic, a launcher or a gun";
        if self.definition(&mission.player).is_some_and(|u| !u.has_seat()) {
            self.add(Item::default().key("player"), format!("the player can only lead {SEATS}, but \"{}\" is none of them", mission.player));
        }
        let side = mission.units.get(&mission.player).map(|p| &p.side);
        for (name, placement) in mission.units.iter().filter(|(_, p)| p.playable) {
            let at = Item::default().key("units").key(name).key("playable");
            if self.definition(name).is_some_and(|u| !u.has_seat()) {
                self.add(at, format!("the player can only take over {SEATS}, but \"{name}\" is none of them"));
            } else if side.is_some_and(|s| *s != placement.side) {
                self.add(at, format!("the player can only take over units of the side \"{}\"", side.unwrap()));
            }
        }
    }

    fn starts(&mut self, map: Option<&Map>) {
        let mission = self.mission;
        let mut runways: IndexMap<&str, &str> = IndexMap::new();
        for (name, placement) in &mission.units {
            let what = match self.motion(name) {
                Some(Motion::Missile(_)) => Some("missile"),
                Some(Motion::Torpedo(_)) => Some("torpedo"),
                Some(Motion::Cloud(_)) => Some("decoy"),
                Some(Motion::Buoy(_)) if !self.is_mine(&placement.unit) => Some("buoy"),
                _ => None,
            };
            if self.definition(name).is_some_and(Unit::is_mine) {
                self.add(Item::default().key("units").key(name).key("unit"), format!("\"{}\" is a mine, which belongs into a table \"fields\" or into a launcher", placement.unit));
            }
            if let Some(what) = what {
                self.add(Item::default().key("units").key(name).key("unit"), format!("\"{}\" is a {what}, which exists only after a launcher has released it", placement.unit));
            }
            if placement.set_up && !self.sets_up(name) {
                self.add(Item::default().key("units").key(name).key("set_up"), format!("\"{}\" has no \"setup\", so that it cannot stand set up", placement.unit));
            }
            let at = Item::default().key("units").key(name).key("start");
            match &placement.start {
                // Units that wait take the runway later, when the author knows it to be free.
                Start::Runway(_) if placement.waits => {}
                Start::Runway(field) => {
                    if let Some(first) = runways.get(field.as_str()) {
                        self.add(at.key("runway"), format!("the unit \"{first}\" already starts on the runway of \"{field}\", where only one fits; start this one in the air or on another airfield"));
                    } else {
                        runways.insert(field, name);
                    }
                }
                Start::Aboard(_) => {}
                Start::Deck(berth) => {
                    let at = at.key("deck");
                    let taken = mission.units.iter().take_while(|(other, _)| *other != name).find(|(_, p)| matches!(&p.start, Start::Deck(b) if b == berth) && p.waits == placement.waits && !p.waits);
                    if let Some(mistake) = self.no_deck(name, &berth.ship, false) {
                        self.add(at.key("ship"), mistake);
                    } else if matches!(mission.units.get(&berth.ship).map(|p| &p.start), Some(Start::Aboard(_))) {
                        self.add(at.key("ship"), format!("\"{}\" starts inside of another unit itself", berth.ship));
                    } else if mission.units.get(&berth.ship).is_some_and(|p| p.waits && !placement.waits) {
                        self.add(at.key("ship"), format!("\"{}\" waits to be spawned, so that nobody can stand on it from the start; add \"waits = true\" and spawn both together", berth.ship));
                    } else if let Some(deck) = self.definition(&berth.ship).and_then(Unit::deck)
                        && !self.places(name, deck).contains(&berth.place.as_str())
                    {
                        let mistake = format!("the deck of \"{}\" has no place \"{}\" for this unit; {}", berth.ship, berth.place, hint(&berth.place, self.places(name, deck)));
                        self.add(at.key("place"), mistake);
                    } else if let Some((other, _)) = taken {
                        self.add(at.key("place"), format!("the unit \"{other}\" already starts there"));
                    }
                }
                Start::Approach(a) => {
                    let at = at.key("approach").key("to");
                    let mistake = match self.motion(name) {
                        Some(Motion::Aircraft(m)) if m.legs.is_empty() => Some(format!("\"{name}\" has no \"legs\" on which it could land")),
                        Some(Motion::Aircraft(_)) if mission.units.get(&a.to).is_some_and(|p| p.waits && !placement.waits) => Some(format!("\"{}\" waits to be spawned, so that nobody can approach it from the start", a.to)),
                        Some(Motion::Aircraft(_)) if mission.units.contains_key(&a.to) => self.no_deck(name, &a.to, true),
                        Some(Motion::Aircraft(_)) | None => None,
                        Some(_) => Some(format!("\"{name}\" is no aircraft with wings, and only these start on an approach")),
                    };
                    mistake.into_iter().for_each(|message| self.add(at.clone(), message));
                }
                Start::At(start) => {
                    let speed = *start.speed;
                    // Rounding between units is not a mistake.
                    let too_fast = |what: &str, highest: f64, unit: &str, factor: f64| (speed > highest * 1.001).then(|| format!("the {what} starts with {:.0}{unit}, faster than its highest speed of {:.0}{unit}", speed * factor, highest * factor));
                    let dive = if let Some(Motion::Ship(m)) = self.motion(name) { m.dive.clone() } else { None };
                    let too_deep = match &dive {
                        Some(d) if *start.depth > *d.limit => Some(format!("the submarine starts at a depth of {:.0}m, deeper than its limit of {:.0}m", *start.depth, *d.limit)),
                        None if *start.depth > 0.0 && self.motion(name).is_some() => Some(format!("only submarines start under water, and \"{}\" is none", placement.unit)),
                        _ => None,
                    };
                    too_deep.into_iter().for_each(|message| self.add(at.key("depth"), message));
                    let mistake = match self.motion(name) {
                        Some(Motion::Ship(m)) => too_fast("ship", dive.filter(|_| *start.depth > 0.0).map_or(*m.max_speed, |d| m.max_speed.max(*d.max_speed)), "kt", 3600.0 / 1852.0),
                        Some(Motion::Vehicle(_)) if placement.set_up && speed > 0.0 => Some("a vehicle that is set up stands still; remove the speed or \"set_up\"".into()),
                        Some(Motion::Vehicle(m)) => too_fast("vehicle", *m.max_speed, "km/h", 3.6),
                        Some(Motion::Helicopter(m)) => too_fast("helicopter", *m.max_speed, "km/h", 3.6),
                        _ => None,
                    };
                    mistake.into_iter().for_each(|message| self.add(at.key("speed"), message));
                    if let Some(map) = map
                        && start.at.east.abs().max(start.at.north.abs()) > *map.size / 2.0 + OUTSKIRTS
                    {
                        let edge = *map.size / 2000.0;
                        self.add(at.key("at"), format!("the start is too far away; it must lie within {}km of the edge of the map, which is {edge}km from its center", OUTSKIRTS / 1000.0));
                    }
                }
            }
        }
    }

    fn orders(&mut self, item: &Item, unit: &str, orders: &Orders) {
        let side = |name: &str| self.mission.units.get(name).map(|p| p.side.as_str());
        let Some(own) = side(unit) else { return };
        let friends: Vec<_> = orders.attack.iter().enumerate().filter(|(_, target)| side(target) == Some(own)).collect();
        for (i, target) in friends {
            self.add(item.key("attack").index(i), format!("the unit \"{target}\" is on the same side \"{own}\""));
        }
        if orders.bombard.as_ref().is_some_and(|zone| self.mission.zones.contains_key(zone))
            && let Some(kind) = self.mission.units.get(unit).and_then(|p| self.library.units.get(&p.unit))
            && !bombards(&kind.value)
        {
            self.add(item.key("bombard"), format!("\"{unit}\" has no fire control with a launcher that releases at places, which has \"lob\" or \"at_places = true\", so that the order has no effect"));
        }
        if orders.lay.is_some()
            && let Some(kind) = self.definition(unit)
            && !(matches!(kind.motion, Motion::Ship(_)) && kind.components.values().any(|c| matches!(c, Component::Launcher(l) if self.is_mine(&l.unit))))
        {
            self.add(item.key("lay"), format!("\"{unit}\" is no ship with a launcher for mines, so that the order has no effect"));
        }
        if orders.ping && self.definition(unit).is_some_and(|u| !u.components.values().any(|c| matches!(c, Component::Sonar(s) if s.ping.is_some()))) {
            self.add(item.key("ping"), format!("\"{unit}\" has no sonar with an entry \"ping\", so that the order has no effect"));
        }
        if let Some(mistake) = orders.board.as_ref().and_then(|carrier| self.misfit(unit, carrier)) {
            self.add(item.key("board"), mistake);
        }
        if orders.unload && self.definition(unit).is_some_and(|u| u.holds().next().is_none()) {
            self.add(item.key("unload"), format!("\"{unit}\" has no component of the type \"hold\", so that it has nothing to unload"));
        }
        if orders.beach.is_some() && self.motion(unit).is_some_and(|m| !matches!(m, Motion::Ship(s) if s.beaching.is_some() || s.cushion.is_some())) {
            self.add(item.key("beach"), format!("\"{unit}\" is no ship with a table \"beaching\" or \"cushion\" in its motion, and only these go onto a beach"));
        }
        if orders.orbit.is_some() {
            let endless = orders.route.as_ref().filter(|r| self.mission.routes.get(*r).is_some_and(|r| r.repeat));
            let mistake = match self.motion(unit) {
                Some(Motion::Aircraft(_)) => endless.map(|route| format!("the route \"{route}\" repeats, so that \"{unit}\" never comes to circle around the zone")),
                Some(_) => Some(format!("\"{unit}\" is no aircraft with wings, and only these circle around a zone")),
                None => None,
            };
            mistake.into_iter().for_each(|message| self.add(item.key("orbit"), message));
        }
        if let Some(goal) = &orders.land {
            let mistake = match self.motion(unit) {
                Some(Motion::Aircraft(_) | Motion::Helicopter(_)) if self.mission.units.contains_key(goal) => self.no_deck(unit, goal, true),
                Some(Motion::Aircraft(a)) if a.legs.is_empty() => Some(format!("\"{unit}\" has no \"legs\" on which it could land")),
                Some(Motion::Aircraft(_) | Motion::Helicopter(_)) | None => None,
                Some(_) => Some(format!("\"{unit}\" is no aircraft, so that the order has no effect")),
            };
            mistake.into_iter().for_each(|message| self.add(item.key("land"), message));
        }
        if !orders.positions.is_empty() && self.motion(unit).is_some_and(|m| !matches!(m, Motion::Vehicle(_))) {
            self.add(item.key("positions"), format!("\"{unit}\" is no vehicle, so that the order has no effect"));
        }
        if orders.hunt.is_some() && self.motion(unit).is_some_and(|m| !matches!(m, Motion::Aircraft(_) | Motion::Ship(_))) {
            self.add(item.key("hunt"), "only airplanes, ships and submarines carry out the order \"hunt\"".into());
        }
        if orders.escort.is_some() && self.motion(unit).is_some_and(|m| !matches!(m, Motion::Aircraft(_))) {
            self.add(item.key("escort"), "only airplanes carry out the order \"escort\"".into());
        }
        if let Some(ward) = &orders.escort {
            let mistake = match side(ward) {
                _ if ward == unit => Some("a unit cannot escort itself".to_string()),
                Some(other) if other != own => Some(format!("the unit \"{ward}\" is on the side \"{other}\", and \"{unit}\" on the side \"{own}\"")),
                _ => None,
            };
            mistake.into_iter().for_each(|message| self.add(item.key("escort"), message));
        }
    }

    fn triggers(&mut self) {
        let mission = self.mission;
        let (mut spawned, mut completed, mut succeeds) = (BTreeSet::new(), BTreeSet::new(), false);
        for (name, trigger) in &mission.triggers {
            let at = Item::default().key("triggers").key(name);
            self.condition(&at.key("when"), &trigger.when);
            for (i, action) in trigger.actions.iter().enumerate() {
                match action {
                    Action::Spawn(units) | Action::Restart(units) => spawned.extend(units),
                    Action::Complete(objective) => _ = completed.insert(objective),
                    Action::End { success } => succeeds |= success,
                    Action::Order { unit, orders } => self.orders(&at.key("do").index(i).key("order").key("orders"), unit, orders),
                    Action::Message { from, speaker, instead, .. } if speaker.is_empty() => self.sender(&at.key("do").index(i).key("message"), from.as_ref(), instead.is_some()),
                    Action::Message { .. } | Action::Reveal(_) | Action::Fail(_) => {}
                }
            }
        }
        // The missing start of the player has a message of its own.
        for (name, _) in mission.units.iter().filter(|(name, p)| p.waits && !spawned.contains(name) && **name != mission.player) {
            self.add(Item::default().key("units").key(name).key("waits"), format!("no trigger spawns this unit, so that it never appears; a trigger does it with {{ spawn = [\"{name}\"] }}"));
        }
        if succeeds {
            return;
        }
        for (name, _) in mission.objectives.iter().filter(|(name, o)| o.required && !completed.contains(name)) {
            let message = format!("no trigger completes this objective, so that the mission cannot succeed; a trigger does it with {{ complete = \"{name}\" }}, or \"required = false\" makes it optional");
            self.add(Item::default().key("objectives").key(name), message);
        }
    }

    /// Checks a message without a speaker, whose sender may be a unit that can be lost.
    fn sender(&mut self, item: &Item, from: Option<&Text>, instead: bool) {
        if instead {
            self.add(item.key("instead"), "somebody only speaks instead of units; name them in \"speaker\"".into());
        }
        let Some(from) = from else { return };
        let units: Vec<String> = self.mission.units.iter().filter(|(_, p)| p.name.as_ref().is_some_and(|name| from.names(name))).map(|(name, _)| format!("\"{name}\"")).collect();
        if !units.is_empty() {
            let units = units.join(", ");
            self.add(item.key("from"), format!("this is the name of {units}, who would go on talking after the loss; tell who speaks with speaker = [{units}]"));
        }
    }

    fn condition(&mut self, item: &Item, condition: &Condition) {
        let (item, unit) = match condition {
            Condition::All(all) => return all.iter().enumerate().for_each(|(i, c)| self.condition(&item.key("all").index(i), c)),
            Condition::Any(any) => return any.iter().enumerate().for_each(|(i, c)| self.condition(&item.key("any").index(i), c)),
            Condition::Not(not) => return self.condition(&item.key("not"), not),
            Condition::Airborne(unit) => (item.key("airborne"), unit),
            Condition::Landed { unit, .. } => (item.key("landed").key("unit"), unit),
            Condition::OnDeck { unit, ship } => {
                let mistake = self.no_deck(unit, ship, true);
                return mistake.into_iter().for_each(|message| self.add(item.key("on_deck"), message));
            }
            Condition::SetUp(unit) => {
                if !self.sets_up(unit) {
                    self.add(item.key("set_up"), format!("the unit \"{unit}\" has no \"setup\", so that this never becomes true"));
                }
                return;
            }
            Condition::Manned(unit) => {
                if *unit != self.mission.player && self.mission.units.get(unit).is_some_and(|p| !p.playable) {
                    self.add(item.key("manned"), format!("the player cannot take over \"{unit}\", so that this never becomes true; the unit needs \"playable = true\""));
                }
                return;
            }
            Condition::Launched { by, class } => {
                let released: Vec<&Id> = self.definition(by).into_iter().flat_map(|u| u.components.values()).filter_map(|c| if let Component::Launcher(l) = c { Some(&l.unit) } else { None }).collect();
                // What a launcher with an unknown unit releases is unknown as well.
                if self.definition(by).is_some() && !released.iter().any(|id| self.library.units.get(*id).is_none_or(|u| u.value.class == *class)) {
                    self.add(item.key("launched").key("class"), format!("no launcher of \"{by}\" releases something of the class \"{class}\", so that this never becomes true"));
                }
                return;
            }
            Condition::Heard { unit, by } => {
                let seeks = |listener: &Unit, class: Class| listener.components.values().any(|c| matches!(c, Component::Sonar(s) if s.seeks(class)));
                // The buoys and torpedoes that a unit has released hear for it.
                let hears = |listener: &Unit, class: Class| seeks(listener, class) || listener.components.values().any(|c| matches!(c, Component::Launcher(l) if self.library.units.get(&l.unit).is_none_or(|u| seeks(&u.value, class))));
                if let Some((class, listener)) = self.definition(unit).map(|u| u.class).zip(self.definition(by))
                    && !hears(listener, class)
                {
                    self.add(item.key("heard").key("by"), format!("neither \"{by}\" nor what it releases has a sonar that detects the class \"{class}\", so that this never becomes true"));
                }
                return;
            }
            Condition::Carried(unit) => {
                if self.definition(unit).is_some_and(|u| u.parcel().is_none()) {
                    self.add(item.key("carried"), format!("the unit \"{unit}\" cannot be carried, so that this never becomes true"));
                }
                return;
            }
            _ => return,
        };
        if self.motion(unit).is_some_and(|m| !matches!(m, Motion::Aircraft(_) | Motion::Helicopter(_))) {
            self.add(item, format!("the unit \"{unit}\" cannot fly, so that this never becomes true"));
        }
    }
}
