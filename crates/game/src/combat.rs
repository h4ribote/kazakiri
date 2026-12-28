//! Targets, weapons and switches of the player's unit. What a key means follows from the types of the components.

use crate::hands::{Handling, Hands, HandsSet};
use crate::hud::{Radio, Show};
use crate::models::Posts;
use crate::place::{Phase, Screen, Stage};
use crate::session::{Content, Scripted, Session, Tick, begin, boarded};
use crate::view::{Gaze, View};
use crate::words::{SPECIAL_KEYS, Words};
use bevy::prelude::*;
use kazakiri_data::Id;
use kazakiri_data::unit::component::{Launcher, RadarRole};
use kazakiri_data::unit::{Class, Component, Motion};
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::picture::Threat;
use kazakiri_sim::sensors::Sound;
use kazakiri_sim::{Contact, ContactId, Kind, Kinds, Order, Unit};

/// Components of a unit by their use, as indices into its equipment.
#[derive(Default, PartialEq, Debug)]
pub struct Roles {
    /// Launchers of everything except decoys, with or without a target, and guns that the player aims. Those of aircraft are fixed, because nobody could aim a turret from the seat of the pilot.
    pub weapons: Vec<usize>,
    /// Launchers of decoys.
    pub countermeasures: Vec<usize>,
    /// Jammers, which are switched together.
    pub jammers: Vec<usize>,
    /// Radars that are switched together: the first one of an aircraft, and all of other units except those that a fire control points, because a ship hides only when all of them are silent.
    pub radars: Vec<usize>,
    /// Masts of a submarine except those of its radars, which are raised and lowered together.
    pub masts: Vec<usize>,
    /// Sonars on cables, which run out and come in together.
    pub tails: Vec<usize>,
    /// The unit has a sonar that pings.
    pub pings: bool,
    /// Holds of a ship with a ramp or doors, which open and close together.
    pub ramps: Vec<usize>,
    /// The unit is a vehicle that sets up.
    pub sets_up: bool,
    /// The unit has a hold for others.
    pub carries: bool,
}

impl Roles {
    pub fn of(kind: &Kind, kinds: &Kinds) -> Roles {
        let directors: Vec<&String> = kind.equipment.iter().filter_map(|e| if let Component::FireControl(f) = &e.spec { Some(&f.directors) } else { None }).flatten().collect();
        let mut roles = Roles::sort(kind.equipment.iter().map(|e| (directors.contains(&&e.name), &e.spec)), Handling::of(kind) == Handling::Aircraft, |id| kinds.get(id).is_ok_and(|k| k.def.class == Class::Decoy));
        if matches!(&kind.def.motion, Motion::Ship(s) if s.dive.is_some()) {
            roles.masts = (0..kind.equipment.len()).filter(|i| kind.equipment[*i].spec.setup().is_some() && !roles.radars.contains(i) && !roles.tails.contains(i)).collect();
        }
        if matches!(kind.def.motion, Motion::Ship(_)) {
            roles.ramps = kind.def.holds().filter(|(.., hold)| hold.setup.is_some()).map(|(i, ..)| i).collect();
        }
        Roles { sets_up: kind.def.setup.is_some(), carries: kind.def.holds().next().is_some(), ..roles }
    }

    /// Whether there is something for each of the keys that only some units need, in the order of the help.
    pub fn keys(&self) -> [bool; SPECIAL_KEYS] {
        [self.carries, self.sets_up, !self.countermeasures.is_empty(), !self.jammers.is_empty(), !self.radars.is_empty(), !self.masts.is_empty(), !self.tails.is_empty(), self.pings, !self.ramps.is_empty()]
    }

    /// Sorts components, each given with whether a fire control points it as a director.
    fn sort<'a>(components: impl Iterator<Item = (bool, &'a Component)>, flies: bool, is_decoy: impl Fn(&Id) -> bool) -> Roles {
        let mut roles = Roles::default();
        for (i, (directs, c)) in components.enumerate() {
            match c {
                Component::Launcher(l) if is_decoy(&l.unit) => roles.countermeasures.push(i),
                Component::Launcher(_) => roles.weapons.push(i),
                Component::Gun(g) if !flies || g.turret.is_none() => roles.weapons.push(i),
                Component::Jammer(_) => roles.jammers.push(i),
                Component::Sonar(s) => {
                    roles.tails.extend(s.towed.map(|_| i));
                    roles.pings |= s.ping.is_some();
                }
                Component::Radar(_) if if flies { roles.radars.is_empty() } else { !directs } => roles.radars.push(i),
                _ => {}
            }
        }
        roles
    }
}

/// Whether a launcher is a cannon, which fires shells or rockets from a turret.
pub fn is_cannon(launcher: &Launcher, kinds: &Kinds) -> bool {
    kinds.get(&launcher.unit).is_ok_and(|k| launcher.fires(&k.def).is_some())
}

/// Whether a launcher drops bombs or fires rockets that nothing steers, for which the player holds the key.
pub fn is_dropper(launcher: &Launcher, kinds: &Kinds) -> bool {
    kinds.get(&launcher.unit).is_ok_and(|k| launcher.drops(&k.def).is_some())
}

/// Whether a weapon can be fired at a place without a contact, which the player chooses on the large map.
pub fn at_places(weapon: &Component) -> bool {
    matches!(weapon, Component::Launcher(l) if l.releases_at_places())
}

/// Whether a weapon needs a target that a fire radar measures.
fn is_guided(weapon: &Component) -> bool {
    matches!(weapon, Component::Launcher(l) if l.guided)
}

/// Whether a weapon needs a target whose radar the unit hears.
fn is_at_radars(weapon: &Component) -> bool {
    matches!(weapon, Component::Launcher(l) if l.at_radars)
}

/// Whether a weapon that is fired at places has neither a target nor a place while the large map is open, on which the line of sight of the player does not count. Bombs need none.
pub fn lacks_place(session: &Session, unit: &Unit, weapon: usize, show: &Show) -> bool {
    let spec = &unit.kind.equipment[weapon].spec;
    let free = matches!(spec, Component::Launcher(l) if is_dropper(l, &session.world.kinds));
    show.large_map && at_places(spec) && !free && unit.spot.is_none() && target(session, unit).is_none() && target_sound(session, unit).is_none()
}

/// Launcher of decoys for the key: one that makes noise in the water while a torpedo comes near or the unit is under water, and else one for the air, as far as either has any left.
fn decoy(session: &Session, unit: &Unit, roles: &Roles, kinds: &Kinds) -> Option<usize> {
    let in_water = unit.submerged() || !session.world.torpedoes_near(unit.id).is_empty();
    let noisy = |i: usize| matches!(&unit.kind.equipment[i].spec, Component::Launcher(l) if kinds.get(&l.unit).is_ok_and(|k| k.def.noise.is_some()));
    let rank = |i: &usize| (unit.equipment[*i].count == 0, noisy(*i) != in_water);
    roles.countermeasures.iter().copied().min_by_key(rank)
}

/// Weapon that the launch key releases, as an index into `Roles::weapons`.
#[derive(Resource, Default)]
pub struct Selection {
    pub weapon: usize,
    /// The launch key has been held since it was pressed for this weapon.
    firing: bool,
    /// Target at which this fire began. It ends with the target.
    victim: Option<ContactId>,
    /// Gun, or launcher of bombs or rockets, whose trigger is pulled.
    pulled: Option<String>,
    round: Round,
}

impl Selection {
    /// Component of the selected weapon.
    pub fn component(&self, roles: &Roles) -> Option<usize> {
        roles.weapons.get(self.weapon).copied()
    }
}

/// Contacts that can be chosen as targets. Missiles, torpedoes, shells and decoys come and go too quickly for that.
pub fn can_be_target(contact: &Contact) -> bool {
    contact.hostile && !contact.class.is_shot() && contact.class != Class::Decoy
}

/// Whether a weapon is meant for targets of a class. Guns and what needs no target suit all of them.
pub fn suits(weapon: &Component, class: Class) -> bool {
    match weapon {
        Component::Launcher(l) => !l.needs_target || class.attacked(&l.against),
        Component::Gun(_) => true,
        _ => false,
    }
}

/// How well the selected weapon serves against a contact, the best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Use {
    /// The weapon is meant for its class, which lies within its range and in the open.
    Now,
    /// It is meant for its class, but does not get there from here.
    Later,
    Other,
}

/// Contact that can be chosen, with its place now.
#[derive(Clone, Copy, Debug)]
struct Choice {
    id: ContactId,
    at: DVec3,
    worth: Use,
}

/// Age of a measurement in seconds from which a contact is only remembered.
const REMEMBERED: f64 = 8.0;

/// Whether a weapon is made for a class, even if it can be fired without a target.
fn is_made_for(weapon: &Component, class: Class) -> bool {
    if let Component::Launcher(l) = weapon { class.attacked(&l.against) } else { suits(weapon, class) }
}

/// Contacts among which the player of a unit chooses with a weapon.
fn choices(session: &Session, unit: &Unit, weapon: Option<usize>) -> Vec<Choice> {
    let now = session.world.time();
    let worth = |c: &Contact| match weapon.filter(|w| is_made_for(&unit.kind.equipment[*w].spec, c.class)) {
        Some(w) if is_at_radars(&unit.kind.equipment[w].spec) && !session.world.transmits(unit, c) => Use::Later,
        // Only what is fired at places also serves against a target that is no longer seen, and a guided launcher needs one that a fire radar measures.
        Some(w) if session.world.within_reach(unit.id, w, c) && (now - c.seen < REMEMBERED || at_places(&unit.kind.equipment[w].spec)) && (c.is_lit(now) || !is_guided(&unit.kind.equipment[w].spec)) => Use::Now,
        Some(_) => Use::Later,
        None => Use::Other,
    };
    let contacts = known(session, unit).filter(|c| can_be_target(c)).map(|c| Choice { id: c.id, at: c.at(now), worth: worth(c) });
    let sounds = target_sounds(session, unit, weapon).map(|s| {
        let at = expected(s, now);
        let range = weapon.and_then(|w| if let Component::Launcher(l) = &unit.kind.equipment[w].spec { Some(*l.range[0]..=*l.range[1]) } else { None });
        Choice { id: s.id, at, worth: if range.is_some_and(|r| r.contains(&at.distance(unit.position))) { Use::Now } else { Use::Later } }
    });
    contacts.chain(sounds).collect()
}

/// Place from which a sound seems to come.
pub fn expected(sound: &Sound, now: f64) -> DVec3 {
    let at = sound.plot(now).at;
    DVec3::new(at.x, 0.0, at.y)
}

/// Sounds whose place is not known, at which weapons that get under water can be released if one is chosen. Those that the crew does not recognize yet are among them.
pub fn target_sounds<'a>(session: &'a Session, unit: &'a Unit, weapon: Option<usize>) -> impl Iterator<Item = &'a Sound> {
    let dives = weapon.is_some_and(|w| session.world.gets_below(&unit.kind.equipment[w].spec));
    let fits = |s: &&Sound| s.hostile != Some(false) && matches!(s.class, None | Some(Class::Ship | Class::Submarine));
    session.world.sounds(unit.id).iter().filter(move |_| dives).filter(fits).filter(|s| !known(session, unit).any(|c| c.id == s.id))
}

/// Time in seconds after which another press of the key for the next target begins a new round.
const PAUSE: f64 = 4.0;

/// Targets through which quick presses of the same key have led.
#[derive(Default)]
struct Round {
    seen: Vec<ContactId>,
    weapon: usize,
    until: f64,
}

impl Round {
    /// The best target for the weapon that this round has not led to yet, and the nearest of equally good ones. After the last one the round begins anew.
    fn next(&mut self, choices: &[Choice], current: Option<ContactId>, weapon: usize, from: DVec3, now: f64) -> Option<ContactId> {
        if now > self.until || weapon != self.weapon || current != self.seen.last().copied() {
            self.seen = current.into_iter().collect();
        }
        let best = |seen: &[ContactId]| choices.iter().filter(|c| !seen.contains(&c.id)).min_by(|a, b| a.worth.cmp(&b.worth).then(a.at.distance(from).total_cmp(&b.at.distance(from)))).map(|c| c.id);
        let next = best(&self.seen).or_else(|| {
            self.seen = current.into_iter().collect();
            best(&self.seen).or(best(&[]))
        })?;
        self.seen.retain(|c| *c != next);
        self.seen.push(next);
        (self.weapon, self.until) = (weapon, now + PAUSE);
        Some(next)
    }
}

/// Angles by which targets count as farther aside that the weapon is meant for but does not reach, and that it is not meant for: around the middle of a free view, and around the nose of an aircraft.
const ASIDE: [f64; 2] = [0.1, 0.2];
const ASTRAY: [f64; 2] = [0.1, 10.0];

/// The target with the smallest angle to a direction, within a limit.
fn target_along(choices: &[Choice], from: DVec3, along: DVec3, limit: f64, aside: [f64; 2]) -> Option<ContactId> {
    let angle = |c: &Choice| (c.at - from).angle_between(along);
    let counted = |c: &Choice| {
        angle(c)
            + match c.worth {
                Use::Now => 0.0,
                Use::Later => aside[0],
                Use::Other => aside[1],
            }
    };
    choices.iter().filter(|c| angle(c) <= limit).min_by(|a, b| counted(a).total_cmp(&counted(b))).map(|c| c.id)
}

/// Contacts that a unit may use.
pub fn known<'a>(session: &'a Session, unit: &Unit) -> impl Iterator<Item = &'a Contact> {
    session.world.known(unit.id).iter()
}

/// Angle in radians within which a missile that is seen and a radar that is heard count as the same one.
const SAME: f64 = 0.35;

/// Radars that a unit hears, and missiles that it sees coming. Those without a radar of their own count like those that are heard.
pub fn warnings(session: &Session, unit: &Unit) -> Vec<Threat> {
    let mut all = session.world.threats(unit.id);
    for missile in session.world.incoming(unit.id) {
        let direction = (missile.at(session.world.time()) - unit.position).normalize_or(DVec3::Y);
        if !all.iter().any(|t| t.role == RadarRole::Seeker && t.direction.angle_between(direction) < SAME) {
            all.push(Threat::unknown(direction, RadarRole::Seeker, "", 1.0));
        }
    }
    all
}

/// Whether a missile comes near.
pub fn is_attacked(session: &Session, unit: &Unit) -> bool {
    warnings(session, unit).iter().any(|t| t.role == RadarRole::Seeker)
}

/// Contact at which the unit aims, as far as it still knows it.
pub fn target<'a>(session: &'a Session, unit: &Unit) -> Option<&'a Contact> {
    known(session, unit).find(|c| Some(c.id) == unit.target)
}

/// Sound at which the unit aims, while its place is not known.
pub fn target_sound<'a>(session: &'a Session, unit: &Unit) -> Option<&'a Sound> {
    let id = unit.target.filter(|_| target(session, unit).is_none())?;
    session.world.sounds(unit.id).iter().find(|s| s.id == id)
}

pub struct CombatPlugin;

impl Plugin for CombatPlugin {
    fn build(&self, app: &mut App) {
        let fresh = |mut s: ResMut<Selection>| *s = Selection::default();
        app.init_resource::<Selection>()
            .add_systems(OnEnter(Screen::Mission), fresh.after(begin))
            .add_systems(Tick, fresh.run_if(boarded))
            .add_systems(OnExit(Phase::Running), cease_fire.run_if(resource_exists::<Session>))
            .add_systems(Update, (aim, keys).chain().after(HandsSet).in_set(Stage::Input).run_if(not(resource_exists::<Scripted>)));
    }
}

/// Points the turrets of ships, vehicles and helicopters at the place at which the player aims, which lies in the middle of the picture outside of a cockpit. Its distance is that of the last picture. While the large map is open, the line of sight stays as it is.
pub fn aim(view: Res<View>, posts: Res<Posts>, gaze: Res<Gaze>, show: Res<Show>, mut session: ResMut<Session>) {
    let Some(unit) = session.player().filter(|u| u.alive() && view.free) else { return };
    let id = unit.id;
    if let Some(before) = unit.sight.filter(|_| show.large_map) {
        return session.order(id, Order::Aim(Some(before)));
    }
    let pose = view.pose(&session, &posts);
    let place = pose.eye + pose.aim() * gaze.0.distance(pose.eye);
    let direction = (place - unit.place(unit.lookout())).normalize_or(unit.forward());
    session.order(id, Order::Aim(Some(direction)));
}

/// Releases the trigger before the mission stands still.
fn cease_fire(mut selection: ResMut<Selection>, mut session: ResMut<Session>) {
    selection.firing = false;
    if let Some(gun) = selection.pulled.take() {
        let player = session.world.player();
        session.order(player, Order::Fire(gun, false));
    }
}

/// Keys that choose the weapons.
pub const DIGITS: [KeyCode; 9] = [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4, KeyCode::Digit5, KeyCode::Digit6, KeyCode::Digit7, KeyCode::Digit8, KeyCode::Digit9];

/// Largest angle to the middle of the picture at which a target of a ship or a vehicle is picked, without magnification.
const PICKED: f64 = 0.35;

fn keys(keys: Res<ButtonInput<KeyCode>>, buttons: Res<ButtonInput<MouseButton>>, (content, words): (Res<Content>, Res<Words>), hands: Res<Hands>, view: Res<View>, posts: Res<Posts>, show: Res<Show>, mut radio: ResMut<Radio>, mut selection: ResMut<Selection>, mut session: ResMut<Session>) {
    let Some(unit) = session.player().filter(|u| u.alive()) else { return };
    let (id, kind) = (unit.id, unit.kind.clone());
    let roles = Roles::of(&kind, &content.kinds);
    let mut orders = vec![];
    let before = selection.weapon;

    if let Some(i) = DIGITS.iter().position(|k| keys.just_pressed(*k)).filter(|i| *i < roles.weapons.len()) {
        selection.weapon = i;
    }
    if keys.just_pressed(KeyCode::KeyX) && !roles.weapons.is_empty() {
        selection.weapon = (selection.weapon + 1) % roles.weapons.len();
    }

    let weapon = selection.component(&roles);
    // A target that was chosen since the last step counts already.
    let waiting: Vec<&Order> = session.commands.iter().filter(|c| c.unit == id).map(|c| &c.order).collect();
    let current = |later: &[Order]| later.iter().rev().chain(waiting.iter().rev().copied()).find_map(|o| if let Order::Target(t) = o { Some(*t) } else { None }).unwrap_or(unit.target);
    if keys.just_pressed(KeyCode::KeyT) {
        let number = selection.weapon;
        let next = selection.round.next(&choices(&session, unit, weapon), current(&[]), number, unit.position, session.world.time());
        match next {
            Some(t) => orders.push(Order::Target(Some(t))),
            None => radio.note(words.no_target, session.time()),
        }
    }
    if keys.just_pressed(KeyCode::KeyY) || buttons.just_pressed(MouseButton::Middle) {
        let choices = choices(&session, unit, weapon);
        let picked = if view.free {
            let pose = view.pose(&session, &posts);
            let power = if view.magnified { view.power as f64 } else { 1.0 };
            target_along(&choices, pose.eye, pose.aim(), PICKED / power, ASIDE.map(|a| a / power))
        } else {
            target_along(&choices, unit.position, unit.forward(), f64::INFINITY, ASTRAY)
        };
        match (picked, current(&[])) {
            (None, None) => radio.note(if choices.is_empty() { words.no_target } else { words.none_ahead }, session.time()),
            // Guns follow a target by themselves, so the same key gives them back to the hand.
            (_, chosen) if view.free => orders.push(Order::Target(picked.filter(|t| Some(*t) != chosen))),
            (Some(nearest), _) => orders.push(Order::Target(Some(nearest))),
            (None, Some(_)) => {}
        }
    }

    let name = |i: usize| kind.equipment[i].name.clone();
    let pressed = keys.just_pressed(KeyCode::Space) || hands.fires;
    let victim = current(&orders).filter(|t| known(&session, unit).any(|c| c.id == *t));
    if pressed {
        selection.victim = victim;
    }
    // A target that is only out of sight leaves its place, at which the fire goes on.
    let remains = unit.spot.is_some() && weapon.is_some_and(|w| at_places(&kind.equipment[w].spec));
    let goes_on = selection.weapon == before && (keys.pressed(KeyCode::Space) || hands.holds) && (selection.victim.is_none() || selection.victim == victim || remains);
    selection.firing = pressed || (selection.firing && goes_on);
    let mut pulled = None;
    if let Some(weapon) = selection.component(&roles).filter(|w| selection.firing && !lacks_place(&session, unit, *w, &show)) {
        match &kind.equipment[weapon].spec {
            Component::Gun(_) => pulled = Some(name(weapon)),
            Component::Launcher(l) if is_dropper(l, &content.kinds) => pulled = Some(name(weapon)),
            Component::Launcher(l) if pressed || (is_cannon(l, &content.kinds) && session.world.can_launch(id, weapon).is_ok()) => orders.push(Order::Launch(name(weapon))),
            _ => {}
        }
    }
    if pulled != selection.pulled {
        orders.extend(selection.pulled.take().map(|gun| Order::Fire(gun, false)));
        orders.extend(pulled.clone().map(|gun| Order::Fire(gun, true)));
        selection.pulled = pulled;
    }
    if keys.just_pressed(KeyCode::KeyC)
        && let Some(i) = decoy(&session, unit, &roles, &content.kinds)
    {
        orders.push(Order::Launch(name(i)));
    }
    for (key, components) in [(KeyCode::KeyJ, &roles.jammers), (KeyCode::KeyR, &roles.radars), (KeyCode::KeyZ, &roles.masts), (KeyCode::KeyG, &roles.tails), (KeyCode::KeyG, &roles.ramps)] {
        if keys.just_pressed(key) {
            let on = components.iter().any(|i| unit.equipment[*i].on);
            orders.extend(components.iter().map(|i| Order::Switch(name(*i), !on)));
        }
    }
    if roles.pings && keys.just_pressed(KeyCode::KeyP) {
        orders.push(Order::Ping);
    }
    orders.into_iter().for_each(|order| session.order(id, order));
}

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_sim::UnitId;
    use kazakiri_sim::glam::DQuat;

    fn component(text: &str) -> Component {
        toml::from_str(text).unwrap()
    }

    #[test]
    fn roles_follow_from_the_types_of_components() {
        let all = [
            component("type = 'jammer'\nband = 'x'\nrange = '1km'"),
            component("type = 'launcher'\nunit = 'a:smoke'\ncount = 8\nneeds_target = false"),
            component("type = 'launcher'\nunit = 'a:arrow'\ncount = 2"),
            component("type = 'radar'\nband = 'x'\nrange = '40km'"),
            component("type = 'launcher'\nunit = 'a:lance'\ncount = 1"),
            component("type = 'radar'\nband = 'l'\nrange = '90km'"),
            component("type = 'launcher'\nunit = 'a:bomb'\ncount = 6\nneeds_target = false"),
            component("type = 'gun'\nrange = '1km'\nrate = 9\nrounds = 90\nspeed = '900m/s'\ndamage = 1\nspread = '1deg'\nturret = {}"),
            component("type = 'radar'\nband = 'x'\nrange = '30km'\nrole = 'fire'"),
            component("type = 'gun'\nrange = '1km'\nrate = 9\nrounds = 90\nspeed = '900m/s'\ndamage = 1\nspread = '1deg'"),
        ];
        let roles = |flies| Roles::sort(all.iter().enumerate().map(|(i, c)| (i == 8, c)), flies, |id| id.0 == "a:smoke");
        assert_eq!(roles(true), Roles { weapons: vec![2, 4, 6, 9], countermeasures: vec![1], jammers: vec![0], radars: vec![3], ..Roles::default() }, "bombs need no target, but are no decoys, and pilots only aim guns that are fixed");
        assert_eq!((roles(false).weapons, roles(false).radars), (vec![2, 4, 6, 7, 9], vec![3, 5]), "ships aim their guns and silence every radar that no fire control points");
        assert_eq!([true, false].map(|flies| Roles::sort([(false, &all[8])].into_iter(), flies, |_| false).radars), [[0], [0]], "the radar of an aircraft and of a battery may guide weapons");
    }

    #[test]
    fn weapons_suit_the_classes_that_they_are_meant_for() {
        let weapon = component("type = 'launcher'\nunit = 'a:arrow'\ncount = 2\nagainst = ['ship']");
        assert!(suits(&weapon, Class::Ship) && !suits(&weapon, Class::Aircraft));
        assert!(suits(&component("type = 'launcher'\nunit = 'a:arrow'\ncount = 2"), Class::Aircraft));
        assert!(suits(&component("type = 'launcher'\nunit = 'a:bomb'\ncount = 2\nagainst = ['ship']\nneeds_target = false"), Class::Aircraft));
    }

    fn choice(id: u32, x: f64, z: f64, worth: Use) -> Choice {
        Choice { id: ContactId(id), at: DVec3::new(x, 0.0, z), worth }
    }

    #[test]
    fn a_round_leads_to_every_target_once_and_the_useful_ones_first() {
        let mut all = vec![choice(1, 0.0, -600.0, Use::Later), choice(2, 0.0, -4600.0, Use::Later), choice(3, 900.0, 0.0, Use::Now), choice(4, 0.0, 700.0, Use::Now), choice(5, 0.0, 300.0, Use::Other)];
        let mut round = Round::default();
        let mut current = None;
        let mut press = |all: &[Choice], weapon: usize, now: f64| {
            current = round.next(all, current, weapon, DVec3::ZERO, now);
            current.map(|c| c.0).unwrap_or_default()
        };
        assert_eq!([0, 1, 2, 3, 4, 5, 6].map(|i| press(&all, 0, i as f64)), [4, 3, 1, 2, 5, 4, 3], "and then from the beginning");
        // The order stays the same while the nearest one comes and goes.
        all[2].at = DVec3::X * 500.0;
        assert_eq!([press(&all, 0, 7.0), press(&all, 0, 8.0)], [1, 2]);
        // After a pause the best one comes again, and another weapon also begins anew.
        assert_eq!([press(&all, 0, 20.0), press(&all, 0, 21.0)], [3, 4]);
        assert_eq!(press(&all, 1, 22.0), 3);
        all.retain(|c| c.id.0 == 3);
        assert_eq!(press(&all, 1, 23.0), 3, "the only one stays chosen");
        assert_eq!(press(&[], 1, 24.0), 0);
    }

    #[test]
    fn a_target_chosen_otherwise_begins_a_new_round() {
        let all = [choice(1, 0.0, -600.0, Use::Now), choice(2, 0.0, -700.0, Use::Now), choice(3, 0.0, -800.0, Use::Now)];
        let mut round = Round::default();
        assert_eq!(round.next(&all, None, 0, DVec3::ZERO, 0.0), Some(ContactId(1)));
        assert_eq!(round.next(&all, Some(ContactId(3)), 0, DVec3::ZERO, 1.0), Some(ContactId(1)));
        assert_eq!(round.next(&all, Some(ContactId(9)), 0, DVec3::ZERO, 2.0), Some(ContactId(1)), "a lost target counts as none");
    }

    #[test]
    fn nose_picks_the_target_ahead() {
        let targets = [choice(7, 0.0, -9000.0, Use::Now), choice(3, 4000.0, 0.0, Use::Now), choice(5, 0.0, 6000.0, Use::Now)];
        let along = |x, y, z, limit| target_along(&targets, DVec3::ZERO, DVec3::new(x, y, z), limit, ASTRAY);
        assert_eq!(along(0.2, 0.0, -1.0, f64::INFINITY), Some(ContactId(7)));
        assert_eq!(along(0.8, 0.1, 0.2, f64::INFINITY), Some(ContactId(3)));
        assert_eq!((along(0.2, 0.0, -1.0, 0.3), along(0.2, 0.0, -1.0, 0.1)), (Some(ContactId(7)), None), "a view picks only what it shows");
    }

    #[test]
    fn a_view_picks_useful_targets_unless_it_points_at_another_one() {
        // A ship out of range lies between a vehicle in range and the middle of the view.
        let targets = |ship: Use| [choice(1, 0.0, -4600.0, ship), choice(2, 150.0, -1000.0, Use::Now)];
        let picked = |ship: Use, degrees: f64, aside| target_along(&targets(ship), DVec3::ZERO, DQuat::from_rotation_y(-degrees.to_radians()) * DVec3::NEG_Z, PICKED, aside).unwrap().0;
        assert_eq!([picked(Use::Later, 3.0, ASIDE), picked(Use::Now, 3.0, ASIDE)], [2, 1]);
        assert_eq!(picked(Use::Later, 0.0, ASIDE), 1, "the player looks straight at the ship");
        assert_eq!([picked(Use::Other, 0.0, ASTRAY), picked(Use::Other, 0.0, ASIDE)], [2, 2]);
    }

    #[test]
    fn a_missile_without_a_radar_is_an_alarm_as_soon_as_it_is_seen() {
        let mut session = crate::session::tests::afloat();
        let (own, red) = (session.world.find("wing").unwrap().id, session.world.side("red"));
        let side = session.player().unwrap().side.unwrap();
        let (place, ahead) = (DVec3::new(30_000.0, 3000.0, 0.0), DVec3::NEG_Z);
        session.world.put(own, place, ahead * 230.0);
        let attacked = |session: &Session| is_attacked(session, session.world.get(own).unwrap());
        assert!(!attacked(&session));
        let missile = session.world.insert(&"std:kite".into(), red, place - ahead * 2000.0, ahead * 600.0).unwrap();
        session.world.observe(side, missile).unwrap();
        let all = warnings(&session, session.world.get(own).unwrap());
        assert!(all.len() == 1 && all[0].role == RadarRole::Seeker && all[0].direction.dot(-ahead) > 0.99, "{all:?}");
        session.world.put(missile, place + DVec3::X * 9000.0, ahead * 600.0);
        session.world.observe(side, missile).unwrap();
        assert!(!attacked(&session), "it flies past");
    }

    #[test]
    fn a_cannon_serves_against_vehicles_in_range_and_in_the_open() {
        let mut session = crate::session::tests::range();
        let (own, blue, red) = (session.world.player(), session.world.side("blue").unwrap(), session.world.side("red"));
        let ground = session.world.terrain.ground(-6300.0, 3800.0);
        session.world.get_mut(own).unwrap().position = DVec3::new(-6300.0, ground + 1.5, 3800.0);
        let target = session.world.find("target_1").unwrap();
        let (tank, line) = (target.id, target.position - session.player().unwrap().position);
        let frigate = session.world.insert(&"std:red_frigate".into(), red, session.player().unwrap().position + line.normalize() * 4600.0, DVec3::ZERO).unwrap();
        let jet = session.world.insert(&"std:interceptor".into(), red, session.player().unwrap().position + DVec3::Y * 500.0, DVec3::X * 200.0).unwrap();
        let worth = |session: &mut Session, unit: UnitId| {
            let contact = session.world.observe(blue, unit).unwrap();
            session.advance(0.05);
            let player = session.player().unwrap();
            choices(session, player, player.kind.component("gun")).into_iter().find(|c| c.id == contact).unwrap().worth
        };
        let all = [tank, frigate, jet];
        // The first looks along the line of fire need a moment.
        (0..20).for_each(|_| all.iter().for_each(|u| _ = worth(&mut session, *u)));
        assert_eq!(all.map(|u| worth(&mut session, u)), [Use::Now, Use::Later, Use::Other]);
        // Under the ground nobody sees the tank, whose last place stays known.
        let place = session.world.get(tank).unwrap().position;
        let contact = session.world.observe(blue, tank).unwrap();
        let mut unseen = |seconds: f64| {
            for _ in 0..(seconds / 0.05) as usize {
                session.world.get_mut(tank).unwrap().position = place - DVec3::Y * 300.0;
                session.advance(0.05);
            }
            let player = session.player().unwrap();
            choices(&session, player, player.kind.component("gun")).into_iter().find(|c| c.id == contact).unwrap().worth
        };
        assert_eq!([unseen(6.0), unseen(4.0)], [Use::Now, Use::Later], "a cannon does not serve against what is only remembered");
        session.world.get_mut(tank).unwrap().position = place;
        let home = session.world.get(own).unwrap().position - line.normalize() * 3500.0;
        session.world.get_mut(own).unwrap().position = home;
        assert_eq!(worth(&mut session, tank), Use::Later, "too far away");
    }
}
