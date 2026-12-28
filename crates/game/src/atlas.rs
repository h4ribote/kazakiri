//! Part of the land that the large map shows, and its cursor, with which the player chooses targets and places by the mouse or by keys.

use crate::combat::{Roles, Selection, at_places, can_be_target, expected, known, target, target_sounds};
use crate::hands::{Handling, Hands, HandsSet, wheel};
use crate::hud::{Radio, Show, reach};
use crate::place::Stage;
use crate::session::{Content, Scripted, Session};
use crate::settings::Settings;
use crate::words::Words;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;
use kazakiri_data::unit::Component;
use kazakiri_data::unit::component::UNLIMITED;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::sensors::Sound;
use kazakiri_sim::{Contact, ContactId, Order, Unit, UnitId};

/// Distance from the middle of the map to its edge in metres at the strongest magnification, and factor of the size of the land, of the distance of the farthest enemy or of the sight of a radar plane at the weakest one.
const NEAREST: f64 = 300.0;
const BEYOND: f64 = 1.05;
/// Factor of the distance that the map shows for each step of the wheel, and the steps in a second while a key is held.
const STEP: f64 = 0.8;
const PACE: f64 = 7.0;
/// Way of the cursor in a second while a key is held, in shares of the distance from the middle to the edge.
const SPEED: f64 = 0.9;
/// Distance in units of the canvas from the cursor to a contact that it chooses.
const REACH: f64 = 14.0;
/// Room that the map leaves above it and to the right, on the left on small windows, and beside the nose of an aircraft.
const MARGIN: f32 = 12.0;
const LEFT: f32 = 438.0;
const NOSE: f32 = 40.0;
/// Share of the height of the picture that the map takes.
const HEIGHT: f32 = 0.84;

/// Area of the large map on the canvas, a square at the upper right. Whoever flies keeps the view ahead beside it.
pub fn area(size: Vec2, handling: Handling) -> Rect {
    let widest = if handling.is_in_the_air() { size.x / 2.0 - NOSE } else { size.x - LEFT - MARGIN };
    let side = (size.y * HEIGHT).min(widest);
    Rect::new(size.x - MARGIN - side, MARGIN, size.x - MARGIN, MARGIN + side)
}

fn flat(p: DVec3) -> DVec2 {
    DVec2::new(p.x, p.z)
}

/// Places count to the east and to the south in metres, as the first and the third world axis do.
#[derive(Resource, Clone, Debug, Default)]
pub struct Atlas {
    /// Place in the middle.
    middle: DVec2,
    /// Distance from the middle to the edges.
    pub half: f64,
    /// Place of the cursor relative to the middle, in shares of that distance.
    cursor: DVec2,
    /// Unit for which the map was opened, and whether it is open.
    seat: Option<UnitId>,
    open: bool,
}

impl Atlas {
    /// Map around a place with the cursor on it.
    pub fn around(middle: DVec2, half: f64) -> Atlas {
        Atlas { middle, half, ..default() }
    }

    /// Place under the cursor.
    pub fn point(&self) -> DVec2 {
        self.middle + self.cursor * self.half
    }

    /// The same as a place in the world at the height of the sea.
    pub fn place(&self) -> DVec3 {
        let p = self.point();
        DVec3::new(p.x, 0.0, p.y)
    }

    /// Where a place lies on the map, from -1 at the left and upper edges to 1 at the right and lower ones.
    pub fn plot(&self, place: DVec2) -> Vec2 {
        ((place - self.middle) / self.half).as_vec2()
    }

    /// Lowest and highest place that the map shows.
    pub fn bounds(&self) -> [DVec2; 2] {
        [self.middle - self.half, self.middle + self.half]
    }

    /// Moves the middle with the cursor by a way, and magnifies the map.
    pub fn look(&mut self, way: DVec2, magnification: f64) {
        (self.middle, self.half) = (self.middle + way, self.half / magnification);
    }

    /// Moves the cursor by shares of the distance to the edge. Beyond an edge it takes the map along, up to the end of the land.
    fn shift(&mut self, by: DVec2, land: f64) {
        let wanted = self.cursor + by;
        self.cursor = wanted.clamp(DVec2::NEG_ONE, DVec2::ONE);
        self.middle = (self.middle + (wanted - self.cursor) * self.half).clamp(DVec2::splat(-land), DVec2::splat(land));
    }

    /// Changes the magnification by steps, inward if they are positive, up to a widest distance to the edge. The place under the cursor stays there.
    fn zoom(&mut self, steps: f64, widest: f64, land: f64) {
        let place = self.point();
        self.half = (self.half * STEP.powf(steps)).clamp(NEAREST, widest);
        self.middle = (place - self.cursor * self.half).clamp(DVec2::splat(-land), DVec2::splat(land));
    }
}

/// Longest distance from the middle of the map to its edge: beyond the land and every enemy that the unit knows of, and for whoever commands a radar plane as far as it sees.
fn widest(session: &Session, unit: &Unit, land: f64) -> f64 {
    let seen = if Handling::of(&unit.kind) == Handling::Crew { reach(&unit.kind) } else { 0.0 };
    let now = session.world.time();
    let enemies = known(session, unit).filter(|c| c.hostile).map(|c| flat(c.at(now) - unit.position).length()).fold(0.0, f64::max);
    (land.max(seen).max(enemies) * BEYOND).max(NEAREST)
}

/// Distance that the map shows at first: up to the target, the chosen place and the range of a weapon that fires at places, as far as anything lies there, and a usual one for the kind of unit.
fn first_look(session: &Session, unit: &Unit, weapon: Option<usize>) -> f64 {
    let usual: f64 = match Handling::of(&unit.kind) {
        Handling::Aircraft => 40_000.0,
        Handling::Crew => 60_000.0,
        Handling::Drone | Handling::Helicopter | Handling::Post => 10_000.0,
        Handling::Ship => 20_000.0,
        Handling::Vehicle => 5_000.0,
    };
    let far = |p: DVec3| flat(p - unit.position).length() * 1.2;
    let aimed = target(session, unit).map(|c| c.at(session.world.time())).or(unit.spot).map_or(0.0, far);
    let range = weapon.and_then(|w| if let Component::Launcher(l) = &unit.kind.equipment[w].spec { Some(l) } else { None });
    let range = range.filter(|l| l.releases_at_places() && *l.range[1] < UNLIMITED).map_or(0.0, |l| *l.range[1] * 1.1);
    let names = session.world.terrain.layout().names.iter().map(|n| n.at.distance(flat(unit.position)) * 1.2);
    let farthest = names.chain(known(session, unit).map(|c| far(c.at(session.world.time())))).fold(0.0, f64::max);
    usual.max(aimed).max(range.min(farthest))
}

/// Contact that lies under the cursor.
pub fn pointed<'a>(session: &'a Session, unit: &Unit, atlas: &Atlas, side: f32) -> Option<&'a Contact> {
    let now = session.world.time();
    let away = |c: &Contact| flat(c.at(now)).distance(atlas.point()) / atlas.half * side as f64 / 2.0;
    known(session, unit).filter(|c| can_be_target(c) && away(c) < REACH).min_by(|a, b| away(a).total_cmp(&away(b)))
}

/// Sound for the chosen weapon whose likely place lies under the cursor.
fn pointed_sound(session: &Session, unit: &Unit, weapon: Option<usize>, atlas: &Atlas, side: f32) -> Option<ContactId> {
    let now = session.world.time();
    let away = |s: &Sound| flat(expected(s, now)).distance(atlas.point()) / atlas.half * side as f64 / 2.0;
    target_sounds(session, unit, weapon).filter(|s| away(s) < REACH).min_by(|a, b| away(a).total_cmp(&away(b))).map(|s| s.id)
}

pub struct AtlasPlugin;

impl Plugin for AtlasPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Atlas>().add_systems(Update, (unfold, steer.run_if(not(resource_exists::<Scripted>))).chain().after(HandsSet).in_set(Stage::Input).run_if(resource_exists::<Session>));
    }
}

/// Opens the map on the unit of the player. It shows the same part of the land as the last time if the unit is still there.
pub fn unfold(session: Res<Session>, show: Res<Show>, content: Res<Content>, selection: Res<Selection>, mut atlas: ResMut<Atlas>) {
    let Some(unit) = session.player().filter(|_| show.large_map) else {
        atlas.open = false;
        return;
    };
    let seated = atlas.seat == Some(unit.id);
    if atlas.open && seated {
        return;
    }
    let land = session.world.terrain.half_size;
    if !seated || atlas.plot(flat(unit.position)).abs().max_element() > 1.0 {
        let half = first_look(&session, unit, selection.component(&Roles::of(&unit.kind, &content.kinds)));
        *atlas = Atlas { half: half.clamp(NEAREST, widest(&session, unit, land)), ..Atlas::around(flat(unit.position), 0.0) };
    }
    (atlas.seat, atlas.open) = (Some(unit.id), true);
}

fn steer(
    (keys, buttons, motion, scroll): (Res<ButtonInput<KeyCode>>, Res<ButtonInput<MouseButton>>, Res<AccumulatedMouseMotion>, Res<AccumulatedMouseScroll>), (time, scale, windows): (Res<Time>, Res<UiScale>, Query<&Window>), (hands, settings, show, content, words): (Res<Hands>, Res<Settings>, Res<Show>, Res<Content>, Res<Words>),
    (mut atlas, mut selection, mut radio, mut session): (ResMut<Atlas>, ResMut<Selection>, ResMut<Radio>, ResMut<Session>),
) {
    let Some(unit) = session.player().filter(|u| u.alive() && show.large_map) else { return };
    let size = windows.iter().next().map_or(Vec2::new(1600.0, 900.0), |w| w.size()) / scale.0;
    let side = area(size, hands.handling).width();
    let land = session.world.terrain.half_size;

    // Where the mouse is the stick, the right button lends it to the cursor.
    let (right, has_stick) = (buttons.pressed(MouseButton::Right), hands.handling.has_stick(settings.helicopter));
    if hands.captured && (right || !has_stick) {
        atlas.shift((motion.delta / scale.0 / (side / 2.0)).as_dvec2(), land);
    }
    let held = |plus: KeyCode, minus: KeyCode| keys.pressed(plus) as u8 as f64 - keys.pressed(minus) as u8 as f64;
    let way = DVec2::new(held(KeyCode::ArrowRight, KeyCode::ArrowLeft), held(KeyCode::ArrowDown, KeyCode::ArrowUp));
    atlas.shift(way * SPEED * time.delta_secs_f64(), land);
    let steps = wheel(&scroll) as f64 + held(KeyCode::PageUp, KeyCode::PageDown) * PACE * time.delta_secs_f64();
    if steps != 0.0 {
        atlas.zoom(steps, widest(&session, unit, land), land);
    }
    if keys.just_pressed(KeyCode::Home) {
        *atlas = Atlas { middle: flat(unit.position), cursor: DVec2::ZERO, ..atlas.clone() };
    }

    let mut orders = vec![];
    if hands.points || keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]) {
        let roles = Roles::of(&unit.kind, &content.kinds);
        let sound = || pointed_sound(&session, unit, selection.component(&roles), &atlas, side);
        if let Some(contact) = pointed(&session, unit, &atlas, side).map(|c| c.id).or_else(sound) {
            orders.push(Order::Target(Some(contact)));
        } else {
            let fits = |i: &usize| at_places(&unit.kind.equipment[*i].spec);
            match roles.weapons.iter().position(fits) {
                Some(first) => {
                    if !selection.component(&roles).is_some_and(|w| fits(&w)) {
                        selection.weapon = first;
                    }
                    orders.push(Order::Spot(Some(atlas.point())));
                }
                None if hands.handling == Handling::Crew => {}
                None => radio.note(words.no_place_weapon, session.time()),
            }
        }
    }
    if keys.just_pressed(KeyCode::Backspace) || (!has_stick && hands.captured && buttons.just_pressed(MouseButton::Right)) {
        orders.extend([Order::Target(None), Order::Spot(None)]);
    }
    let id = unit.id;
    orders.into_iter().for_each(|order| session.order(id, order));
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAND: f64 = 20_000.0;

    #[test]
    fn the_place_under_the_cursor_stays_there_while_the_map_grows() {
        let mut atlas = Atlas::around(DVec2::new(1000.0, -2000.0), 8000.0);
        atlas.shift(DVec2::new(0.5, -0.25), LAND);
        let place = atlas.point();
        assert_eq!(place, DVec2::new(5000.0, -4000.0));
        for steps in [3.0, 2.0, -4.0] {
            atlas.zoom(steps, LAND * BEYOND, LAND);
            assert!(atlas.point().distance(place) < 1e-6);
        }
        assert!((atlas.half - 6400.0).abs() < 1e-6 && atlas.plot(place).distance(Vec2::new(0.5, -0.25)) < 1e-6);
        atlas.zoom(99.0, LAND * BEYOND, LAND);
        assert_eq!(atlas.half, NEAREST);
        atlas.zoom(-99.0, LAND * BEYOND, LAND);
        assert_eq!(atlas.half, LAND * BEYOND);
    }

    #[test]
    fn the_cursor_takes_the_map_along_up_to_the_end_of_the_land() {
        let mut atlas = Atlas::around(DVec2::ZERO, 2000.0);
        atlas.shift(DVec2::new(1.5, 0.0), LAND);
        assert_eq!((atlas.cursor, atlas.middle), (DVec2::X, DVec2::X * 1000.0));
        atlas.shift(DVec2::new(-0.5, 0.0), LAND);
        assert_eq!((atlas.cursor, atlas.middle), (DVec2::X * 0.5, DVec2::X * 1000.0));
        (0..99).for_each(|_| atlas.shift(DVec2::ONE, LAND));
        assert_eq!(atlas.middle, DVec2::splat(LAND));
    }

    #[test]
    fn the_map_leaves_room_on_every_window() {
        for size in [Vec2::new(1130.0, 850.0), Vec2::new(1511.0, 850.0), Vec2::new(1984.0, 850.0)] {
            for handling in [Handling::Aircraft, Handling::Crew, Handling::Helicopter, Handling::Ship, Handling::Vehicle] {
                let area = area(size, handling);
                assert!((area.width() - area.height()).abs() < 0.01 && area.width() > 500.0, "{area:?}");
                // The state of the unit stays free at the lower left.
                assert!(area.max.y <= size.y - 118.0 && area.min.x >= 438.0, "{area:?} at {size}");
                assert!(handling != Handling::Aircraft || area.min.x > size.x / 2.0 + 20.0);
            }
        }
    }
}
