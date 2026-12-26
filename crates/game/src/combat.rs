//! Targets, weapons and switches of the player's unit. What a key means follows from the types of the components.

use crate::pilot::{Hands, capture_mouse};
use crate::place::{Screen, Stage};
use crate::session::{Content, Scripted, Session, begin};
use bevy::prelude::*;
use kazakiri_data::Id;
use kazakiri_data::unit::{Class, Component};
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Contact, ContactId, Kind, Kinds, Order, Unit};

/// Components of a unit by their use, as indices into its equipment.
#[derive(Default, PartialEq, Debug)]
pub struct Roles {
    /// Launchers of everything except decoys, with or without a target.
    pub weapons: Vec<usize>,
    /// Launchers of decoys.
    pub countermeasures: Vec<usize>,
    pub jammer: Option<usize>,
    pub radar: Option<usize>,
}

impl Roles {
    pub fn of(kind: &Kind, kinds: &Kinds) -> Roles {
        Roles::sort(kind.equipment.iter().map(|e| &e.spec), |id| kinds.get(id).is_ok_and(|k| k.def.class == Class::Decoy))
    }

    fn sort<'a>(components: impl Iterator<Item = &'a Component>, is_decoy: impl Fn(&Id) -> bool) -> Roles {
        let mut roles = Roles::default();
        for (i, c) in components.enumerate() {
            match c {
                Component::Launcher(l) if is_decoy(&l.unit) => roles.countermeasures.push(i),
                Component::Launcher(_) => roles.weapons.push(i),
                Component::Jammer(_) => _ = roles.jammer.get_or_insert(i),
                Component::Radar(_) => _ = roles.radar.get_or_insert(i),
                _ => {}
            }
        }
        roles
    }
}

/// Weapon that the launch key releases, as an index into `Roles::weapons`.
#[derive(Resource, Default)]
pub struct Selection {
    pub weapon: usize,
}

impl Selection {
    /// Component of the selected weapon.
    pub fn component(&self, roles: &Roles) -> Option<usize> {
        roles.weapons.get(self.weapon).copied()
    }
}

/// Contacts that can be chosen as targets. Missiles and decoys come and go too quickly for that.
pub fn can_be_target(contact: &Contact) -> bool {
    contact.hostile && !matches!(contact.class, Class::Missile | Class::Decoy)
}

/// Whether a launcher is meant for targets of a class. What needs no target suits all of them.
pub fn suits(launcher: &Component, class: Class) -> bool {
    match launcher {
        Component::Launcher(l) => !l.needs_target || l.against.is_empty() || l.against.contains(&class),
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

/// The target with the smallest angle to a direction.
fn target_along(targets: &[(ContactId, DVec3)], from: DVec3, along: DVec3) -> Option<ContactId> {
    let angle = |p: DVec3| (p - from).angle_between(along);
    targets.iter().min_by(|a, b| angle(a.1).total_cmp(&angle(b.1))).map(|t| t.0)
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
        app.init_resource::<Selection>()
            .add_systems(OnEnter(Screen::Mission), (|mut s: ResMut<Selection>| *s = Selection::default()).after(begin))
            .add_systems(Update, keys.after(capture_mouse).in_set(Stage::Input).run_if(not(resource_exists::<Scripted>)));
    }
}

const DIGITS: [KeyCode; 9] = [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4, KeyCode::Digit5, KeyCode::Digit6, KeyCode::Digit7, KeyCode::Digit8, KeyCode::Digit9];

fn keys(keys: Res<ButtonInput<KeyCode>>, buttons: Res<ButtonInput<MouseButton>>, content: Res<Content>, hands: Res<Hands>, mut selection: ResMut<Selection>, mut session: ResMut<Session>) {
    let Some(unit) = session.player().filter(|u| u.alive()) else { return };
    let (id, kind) = (unit.id, unit.kind.clone());
    let roles = Roles::of(&kind, &content.kinds);
    let mut orders = vec![];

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
    if (keys.just_pressed(KeyCode::KeyY) || buttons.just_pressed(MouseButton::Middle))
        && let Some(nearest) = target_along(&targets(), unit.position, unit.forward())
    {
        orders.push(Order::Target(Some(nearest)));
    }

    let name = |i: usize| kind.equipment[i].name.clone();
    if (keys.just_pressed(KeyCode::Space) || hands.fires)
        && let Some(weapon) = selection.component(&roles)
    {
        orders.push(Order::Launch(name(weapon)));
    }
    // An empty dispenser hands over to the next one.
    if keys.just_pressed(KeyCode::KeyC)
        && let Some(i) = roles.countermeasures.iter().find(|i| unit.equipment[**i].count > 0).or(roles.countermeasures.first())
    {
        orders.push(Order::Launch(name(*i)));
    }
    for (key, component) in [(KeyCode::KeyJ, roles.jammer), (KeyCode::KeyR, roles.radar)] {
        if keys.just_pressed(key)
            && let Some(i) = component
        {
            orders.push(Order::Switch(name(i), !unit.equipment[i].on));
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
        ];
        let roles = Roles::sort(all.iter(), |id| id.0 == "a:smoke");
        assert_eq!(roles, Roles { weapons: vec![2, 4, 6], countermeasures: vec![1], jammer: Some(0), radar: Some(3) }, "bombs need no target, but are no decoys");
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
        assert_eq!(target_along(&targets(), DVec3::ZERO, DVec3::new(0.2, 0.0, -1.0)), Some(ContactId(7)));
        assert_eq!(target_along(&targets(), DVec3::ZERO, DVec3::new(0.8, 0.1, 0.2)), Some(ContactId(3)));
    }
}
