//! Targets, weapons and switches of the player's unit. What a key means follows from the types of the components.

use crate::models::{Posts, resting};
use crate::pilot::{Handling, Hands, PilotSet};
use crate::place::{Phase, Screen, Stage};
use crate::session::{Content, Scripted, Session, Tick, begin, boarded};
use crate::view::{Gaze, View};
use bevy::prelude::*;
use kazakiri_data::Id;
use kazakiri_data::unit::component::{Launcher, RadarRole};
use kazakiri_data::unit::{Class, Component, Motion};
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Contact, ContactId, Event, Kind, Kinds, Order, Unit};

/// Components of a unit by their use, as indices into its equipment.
#[derive(Default, PartialEq, Debug)]
pub struct Roles {
    /// Launchers of everything except decoys, with or without a target, and guns that the player aims. Those of aircraft are fixed, because nobody could aim a turret from the seat of the pilot.
    pub weapons: Vec<usize>,
    /// Launchers of decoys.
    pub countermeasures: Vec<usize>,
    pub jammer: Option<usize>,
    /// Radars that are switched together: the first one of an aircraft, and all others search radars, because a ship hides only when all of them are silent.
    pub radars: Vec<usize>,
}

impl Roles {
    pub fn of(kind: &Kind, kinds: &Kinds) -> Roles {
        Roles::sort(kind.equipment.iter().map(|e| &e.spec), Handling::of(kind) == Handling::Aircraft, |id| kinds.get(id).is_ok_and(|k| k.def.class == Class::Decoy))
    }

    /// Whether there is something for the keys of decoys, of the jammer and of the radar.
    pub fn keys(&self) -> [bool; 3] {
        [!self.countermeasures.is_empty(), self.jammer.is_some(), !self.radars.is_empty()]
    }

    fn sort<'a>(components: impl Iterator<Item = &'a Component>, flies: bool, is_decoy: impl Fn(&Id) -> bool) -> Roles {
        let mut roles = Roles::default();
        for (i, c) in components.enumerate() {
            match c {
                Component::Launcher(l) if is_decoy(&l.unit) => roles.countermeasures.push(i),
                Component::Launcher(_) => roles.weapons.push(i),
                Component::Gun(g) if !flies || g.turret.is_none() => roles.weapons.push(i),
                Component::Jammer(_) => _ = roles.jammer.get_or_insert(i),
                Component::Radar(r) if if flies { roles.radars.is_empty() } else { r.role == RadarRole::Search } => roles.radars.push(i),
                _ => {}
            }
        }
        roles
    }
}

/// Whether a launcher is a cannon, which fires shells without an engine from a turret.
pub fn is_cannon(launcher: &Launcher, kinds: &Kinds) -> bool {
    launcher.turret.is_some() && *launcher.speed > 0.0 && kinds.get(&launcher.unit).is_ok_and(|k| matches!(&k.def.motion, Motion::Missile(m) if m.stages.is_empty()))
}

/// Weapon that the launch key releases, as an index into `Roles::weapons`.
#[derive(Resource, Default)]
pub struct Selection {
    pub weapon: usize,
    /// The launch key has been held since it was pressed for this weapon.
    firing: bool,
    /// Target at which this fire began. It ends with the target.
    victim: Option<ContactId>,
    /// Gun whose trigger is pulled.
    pulled: Option<String>,
}

impl Selection {
    /// Component of the selected weapon.
    pub fn component(&self, roles: &Roles) -> Option<usize> {
        roles.weapons.get(self.weapon).copied()
    }
}

/// Contacts that can be chosen as targets. Missiles, shells and decoys come and go too quickly for that.
pub fn can_be_target(contact: &Contact) -> bool {
    contact.hostile && !matches!(contact.class, Class::Missile | Class::Shell | Class::Decoy)
}

/// Whether a weapon is meant for targets of a class. Guns and what needs no target suit all of them.
pub fn suits(weapon: &Component, class: Class) -> bool {
    match weapon {
        Component::Launcher(l) => !l.needs_target || l.against.is_empty() || l.against.contains(&class),
        Component::Gun(_) => true,
        _ => false,
    }
}

/// Keeps the contacts that a weapon is meant for, or all of them when there are none.
fn preferred<'a>(contacts: Vec<&'a Contact>, weapon: Option<&Component>) -> Vec<&'a Contact> {
    let fitting: Vec<&Contact> = contacts.iter().filter(|c| weapon.is_some_and(|w| suits(w, c.class))).copied().collect();
    if fitting.is_empty() { contacts } else { fitting }
}

/// The target after the current one in the order of detection, or the nearest one when there is none yet.
fn next_target(targets: &[(ContactId, DVec3)], current: Option<ContactId>, from: DVec3) -> Option<ContactId> {
    let first = || targets.iter().map(|t| t.0).min();
    match current.filter(|c| targets.iter().any(|t| t.0 == *c)) {
        Some(current) => targets.iter().map(|t| t.0).filter(|id| *id > current).min().or_else(first),
        None => targets.iter().min_by(|a, b| a.1.distance(from).total_cmp(&b.1.distance(from))).map(|t| t.0),
    }
}

/// The target with the smallest angle to a direction, within a limit.
fn target_along(targets: &[(ContactId, DVec3)], from: DVec3, along: DVec3, limit: f64) -> Option<ContactId> {
    let angle = |p: DVec3| (p - from).angle_between(along);
    targets.iter().filter(|t| angle(t.1) <= limit).min_by(|a, b| angle(a.1).total_cmp(&angle(b.1))).map(|t| t.0)
}

/// Contacts that a unit may use.
pub fn known<'a>(session: &'a Session, unit: &Unit) -> impl Iterator<Item = &'a Contact> {
    session.world.known(unit.id).iter()
}

/// Contact at which the unit aims, as far as it still knows it.
pub fn target<'a>(session: &'a Session, unit: &Unit) -> Option<&'a Contact> {
    known(session, unit).find(|c| Some(c.id) == unit.target)
}

pub struct CombatPlugin;

impl Plugin for CombatPlugin {
    fn build(&self, app: &mut App) {
        let fresh = |mut s: ResMut<Selection>| *s = Selection::default();
        app.init_resource::<Selection>()
            .add_systems(OnEnter(Screen::Mission), fresh.after(begin))
            .add_systems(Tick, (fresh.run_if(boarded), spare_wrecks))
            .add_systems(OnExit(Phase::Running), cease_fire.run_if(resource_exists::<Session>))
            .add_systems(Update, (aim, keys).chain().after(PilotSet).in_set(Stage::Input).run_if(not(resource_exists::<Scripted>)));
    }
}

/// Place at which the line of sight of a unit begins, which the simulation measures from: the sight, else the seat, else the top of the body, all at rest.
fn lookout(unit: &Unit) -> DVec3 {
    let [eye, sight] = resting(&unit.kind);
    unit.place(sight.or(eye).unwrap_or(DVec3::Y * unit.kind.hull.high.y))
}

/// Points the turrets of ships and vehicles at the place in the middle of the picture. Its distance is that of the last picture.
pub fn aim(view: Res<View>, posts: Res<Posts>, gaze: Res<Gaze>, mut session: ResMut<Session>) {
    let Some(unit) = session.player().filter(|u| u.alive() && view.free) else { return };
    let id = unit.id;
    let pose = view.pose(&session, &posts);
    let place = pose.eye + pose.forward() * gaze.0.distance(pose.eye);
    let direction = (place - lookout(unit)).normalize_or(unit.forward());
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

/// Distance in metres from a chosen contact within which a wreck counts as that target.
const WRECK: f64 = 60.0;

/// Ends the fire at a target that the player has seen perish by the own shot, although its contact is still known for a while.
fn spare_wrecks(mut selection: ResMut<Selection>, session: Res<Session>) {
    let own = session.world.player();
    let Some(aimed) = session.player().and_then(|u| target(&session, u)).filter(|c| Some(c.id) == selection.victim) else { return };
    let kills = session.events.iter().filter_map(|e| if let Event::Destroyed { unit, by } = e { session.world.get(*unit).filter(|_| *by == Some(own)) } else { None });
    if kills.into_iter().any(|u| u.position.distance(aimed.at(session.time())) < WRECK) {
        selection.firing = false;
    }
}

/// Keys that choose the weapons.
pub const DIGITS: [KeyCode; 9] = [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4, KeyCode::Digit5, KeyCode::Digit6, KeyCode::Digit7, KeyCode::Digit8, KeyCode::Digit9];

/// Largest angle to the middle of the picture at which a target of a ship or a vehicle is picked, without magnification.
const PICKED: f64 = 0.35;

fn keys(keys: Res<ButtonInput<KeyCode>>, buttons: Res<ButtonInput<MouseButton>>, content: Res<Content>, hands: Res<Hands>, view: Res<View>, posts: Res<Posts>, mut selection: ResMut<Selection>, mut session: ResMut<Session>) {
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

    let now = session.world.time();
    let weapon = selection.component(&roles).map(|i| &kind.equipment[i].spec);
    let targets = || -> Vec<(ContactId, DVec3)> { preferred(known(&session, unit).filter(|c| can_be_target(c)).collect(), weapon).into_iter().map(|c| (c.id, c.at(now))).collect() };
    if keys.just_pressed(KeyCode::KeyT)
        && let Some(next) = next_target(&targets(), unit.target, unit.position)
    {
        orders.push(Order::Target(Some(next)));
    }
    if keys.just_pressed(KeyCode::KeyY) || buttons.just_pressed(MouseButton::Middle) {
        if view.free {
            // Guns follow a target by themselves, so the same key gives them back to the hand.
            let pose = view.pose(&session, &posts);
            let limit = PICKED / if view.magnified { view.power as f64 } else { 1.0 };
            orders.push(Order::Target(target_along(&targets(), pose.eye, pose.forward(), limit).filter(|t| Some(*t) != unit.target)));
        } else if let Some(nearest) = target_along(&targets(), unit.position, unit.forward(), f64::INFINITY) {
            orders.push(Order::Target(Some(nearest)));
        }
    }

    let name = |i: usize| kind.equipment[i].name.clone();
    let pressed = keys.just_pressed(KeyCode::Space) || hands.fires;
    // A target that was chosen since the last step counts already.
    let waiting = session.commands.iter().filter(|c| c.unit == id).map(|c| &c.order);
    let chosen = waiting.chain(&orders).rev().find_map(|o| if let Order::Target(t) = o { Some(*t) } else { None }).unwrap_or(unit.target);
    let victim = chosen.filter(|t| known(&session, unit).any(|c| c.id == *t));
    if pressed {
        selection.victim = victim;
    }
    let goes_on = selection.weapon == before && (keys.pressed(KeyCode::Space) || hands.holds) && (selection.victim.is_none() || selection.victim == victim);
    selection.firing = pressed || (selection.firing && goes_on);
    let mut pulled = None;
    if let Some(weapon) = selection.component(&roles).filter(|_| selection.firing) {
        match &kind.equipment[weapon].spec {
            Component::Gun(_) => pulled = Some(name(weapon)),
            Component::Launcher(l) if pressed || (is_cannon(l, &content.kinds) && session.world.can_launch(id, weapon).is_ok()) => orders.push(Order::Launch(name(weapon))),
            _ => {}
        }
    }
    if pulled != selection.pulled {
        orders.extend(selection.pulled.take().map(|gun| Order::Fire(gun, false)));
        orders.extend(pulled.clone().map(|gun| Order::Fire(gun, true)));
        selection.pulled = pulled;
    }
    // An empty dispenser hands over to the next one.
    if keys.just_pressed(KeyCode::KeyC)
        && let Some(i) = roles.countermeasures.iter().find(|i| unit.equipment[**i].count > 0).or(roles.countermeasures.first())
    {
        orders.push(Order::Launch(name(*i)));
    }
    for (key, components) in [(KeyCode::KeyJ, roles.jammer.as_slice()), (KeyCode::KeyR, &roles.radars)] {
        if keys.just_pressed(key) {
            let on = components.iter().any(|i| unit.equipment[*i].on);
            orders.extend(components.iter().map(|i| Order::Switch(name(*i), !on)));
        }
    }
    orders.into_iter().for_each(|order| session.order(id, order));
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let roles = |flies| Roles::sort(all.iter(), flies, |id| id.0 == "a:smoke");
        assert_eq!(roles(true), Roles { weapons: vec![2, 4, 6, 9], countermeasures: vec![1], jammer: Some(0), radars: vec![3] }, "bombs need no target, but are no decoys, and pilots only aim guns that are fixed");
        assert_eq!((roles(false).weapons, roles(false).radars), (vec![2, 4, 6, 7, 9], vec![3, 5]), "ships aim their guns and silence every search radar");
        assert_eq!(Roles::sort([&all[8]].into_iter(), true, |_| false).radars, [0], "the radar of an aircraft may guide weapons");
    }

    #[test]
    fn weapons_suit_the_classes_that_they_are_meant_for() {
        let weapon = component("type = 'launcher'\nunit = 'a:arrow'\ncount = 2\nagainst = ['ship']");
        assert!(suits(&weapon, Class::Ship) && !suits(&weapon, Class::Aircraft));
        assert!(suits(&component("type = 'launcher'\nunit = 'a:arrow'\ncount = 2"), Class::Aircraft));
        assert!(suits(&component("type = 'launcher'\nunit = 'a:bomb'\ncount = 2\nagainst = ['ship']\nneeds_target = false"), Class::Aircraft));
    }

    fn targets() -> Vec<(ContactId, DVec3)> {
        vec![(ContactId(7), DVec3::new(0.0, 0.0, -9000.0)), (ContactId(3), DVec3::new(4000.0, 0.0, 0.0)), (ContactId(5), DVec3::new(0.0, 0.0, 6000.0))]
    }

    #[test]
    fn targets_are_visited_in_turn() {
        let next = |current| next_target(&targets(), current, DVec3::ZERO);
        assert_eq!(next(None), Some(ContactId(3)), "starts with the nearest");
        assert_eq!((next(Some(ContactId(3))), next(Some(ContactId(5))), next(Some(ContactId(7)))), (Some(ContactId(5)), Some(ContactId(7)), Some(ContactId(3))));
        assert_eq!(next(Some(ContactId(4))), Some(ContactId(3)), "a lost target counts as none");
        assert_eq!(next_target(&[], Some(ContactId(4)), DVec3::ZERO), None);
    }

    #[test]
    fn nose_picks_the_target_ahead() {
        let along = |x, y, z, limit| target_along(&targets(), DVec3::ZERO, DVec3::new(x, y, z), limit);
        assert_eq!(along(0.2, 0.0, -1.0, f64::INFINITY), Some(ContactId(7)));
        assert_eq!(along(0.8, 0.1, 0.2, f64::INFINITY), Some(ContactId(3)));
        assert_eq!((along(0.2, 0.0, -1.0, 0.3), along(0.2, 0.0, -1.0, 0.1)), (Some(ContactId(7)), None), "a view picks only what it shows");
    }
}
