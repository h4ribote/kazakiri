//! State of a ship: speed and heading, engines and rudder with their orders, the automatic defence, the depth of a submarine, and warnings about mines and shallow water.

use super::flight::KNOTS;
use super::warnings::{Urgency, Warning};
use super::{AMBER, BLUE, DENSE, DIM, Frame, GRAY, GREEN, RED, condition, right_column, shore, sight, speed, status_corner};
use crate::canvas::{Align, Canvas};
use crate::combat::known;
use crate::hands::{TELEGRAPH, notch};
use crate::session::Session;
use crate::words::distance;
use bevy::prelude::{Alpha, Resource, Vec2};
use kazakiri_data::unit::{Class, Component, Motion};
use kazakiri_sim::ship::Stage;
use kazakiri_sim::unit::MotionState;
use kazakiri_sim::{Contact, Defence, Unit};
use std::f64::consts::{PI, TAU};

/// Width of the scales of engines and rudder.
const SCALE: f32 = 176.0;

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let unit = frame.unit;
    let (MotionState::Ship(state), Motion::Ship(spec)) = (&unit.motion, &unit.kind.def.motion) else { return };
    if !frame.show.large_map {
        sight::draw(canvas, frame);
    }
    speed(canvas, frame, format!("{:.0} kt", state.speed * KNOTS));

    let words = frame.words;
    let corner = status_corner(canvas);
    canvas.plate(corner - Vec2::Y * 4.0, corner + Vec2::new(SCALE, 98.0), DENSE);
    canvas.text(corner, Align::Left, 14.0, DIM, words.engine);
    canvas.text(corner + Vec2::new(SCALE, -2.0), Align::Right, 16.0, GREEN, words.telegraph(unit.drive.throttle));
    let place = |throttle: f64| corner + Vec2::new((throttle as f32 + 1.0) / 2.0 * SCALE, 24.0);
    let ordered = notch(unit.drive.throttle);
    canvas.line(place(-1.0), place(1.0), 1.2, DIM);
    for (i, t) in TELEGRAPH.iter().enumerate() {
        canvas.line(place(*t) - Vec2::Y * 4.0, place(*t) + Vec2::Y * 4.0, if i == ordered { 4.0 } else { 1.2 }, if i == ordered { GREEN } else { DIM });
    }
    pointer(canvas, place(share(state.speed, state.fastest(spec))));

    let rudder = |helm: f64| corner + Vec2::new(78.0 + (helm as f32 + 1.0) / 2.0 * (SCALE - 78.0), 46.0);
    canvas.text(corner + Vec2::Y * 37.0, Align::Left, 14.0, DIM, words.rudder);
    canvas.line(rudder(-1.0), rudder(1.0), 1.2, DIM);
    for helm in [-1.0, 0.0, 1.0] {
        canvas.line(rudder(helm) - Vec2::Y * 4.0, rudder(helm) + Vec2::Y * 4.0, 1.2, DIM);
    }
    pointer(canvas, rudder(state.helm.clamp(-1.0, 1.0)));

    // Without a fire control there is nothing that defends the ship.
    if unit.kind.equipment.iter().any(|e| matches!(e.spec, Component::FireControl(_))) {
        let color = match unit.defence {
            Defence::Free => GREEN,
            Defence::Target => AMBER,
            Defence::Hold => RED,
        };
        canvas.text(corner + Vec2::Y * 58.0, Align::Left, 14.0, DIM, words.defence);
        canvas.text(corner + Vec2::new(SCALE, 56.0), Align::Right, 16.0, color, words.defends(unit.defence));
    }
    condition(canvas, frame, corner + Vec2::Y * 79.0);
    if !frame.show.large_map {
        depth(canvas, frame);
    }
    shore::draw(canvas, frame);
}

/// Warnings of mines and of shallow water, what holds the ship, and the turn that brings its launchers to bear on a missile.
pub fn warnings(frame: &Frame) -> Vec<Warning> {
    let (unit, world, words) = (frame.unit, &frame.session.world, frame.words);
    let (MotionState::Ship(state), Motion::Ship(spec)) = (&unit.motion, &unit.kind.def.motion) else { return vec![] };
    let mine = world.mine_ahead(unit.id).filter(|_| !state.aground).map(|way| Warning::new(Urgency::Crash, 32.0, frame.beat(RED), format!("{} {}", words.mine_ahead, distance(way))));
    let turn = frame.advice.turn.map(|turn| {
        let text = if turn > 0.0 { words.turn_right } else { words.turn_left };
        Warning::new(Urgency::Evasion, 24.0, RED, text.replace("{angle}", &format!("{:.0}", turn.abs().to_degrees().ceil())))
    });
    let way = if let Some(left) = unit.dive().and_then(|(dive, _)| dive.breaking_free()) {
        Some(Warning::new(Urgency::Danger, 24.0, AMBER, words.breaking_free.replace("{time}", &format!("{:.0}", left.ceil()))))
    } else if state.aground {
        Some(Warning::new(Urgency::Danger, 32.0, RED, if spec.cushion.is_some() { words.stopped } else { words.aground }))
    } else {
        world.shoal(unit.id).filter(|_| !shore::tells(frame)).map(|way| Warning::new(Urgency::Danger, 28.0, AMBER, format!("{} {}", words.shoal, distance(way))))
    };
    [mine, turn, way].into_iter().flatten().collect()
}

/// Height of the depth scale, and least distance between two names on it.
const WATER: f32 = 86.0;
const NAMES: f32 = 15.0;

/// Place on the depth scale as a share of its height. Small depths have more room, because the stages near the surface lie close together.
fn plumb(depth: f64, deepest: f64) -> f32 {
    (depth / deepest.max(1.0)).clamp(0.0, 1.0).powf(0.6) as f32
}

/// Moves rising places apart to a least distance without passing the last possible one.
fn apart(mut places: Vec<f32>, gap: f32, last: f32) -> Vec<f32> {
    for i in 1..places.len() {
        places[i] = places[i].max(places[i - 1] + gap);
    }
    let mut limit = last;
    for place in places.iter_mut().rev() {
        *place = place.min(limit);
        limit = *place - gap;
    }
    places
}

/// Scale of the depth of a submarine below the data of the target: the stages, of which the ordered one is thick, the layer, the ground, and the present depth.
fn depth(canvas: &mut Canvas, frame: &Frame) {
    let Some((dive, spec)) = frame.unit.dive() else { return };
    let words = frame.words;
    let corner = right_column(canvas, frame.handling, frame.show) + Vec2::Y * 88.0;
    canvas.plate(corner, corner + Vec2::new(142.0, WATER + 36.0), DENSE);
    canvas.text(corner, Align::Left, 14.0, DIM, words.depth);
    canvas.text(corner + Vec2::new(142.0, -4.0), Align::Right, 20.0, GREEN, format!("{:.0} m", dive.sunk));

    let ordered = dive.stage(spec);
    let stages = dive.stages(spec);
    let grounded = stages.last().is_some_and(|(s, _)| *s == Stage::Bottom);
    let deepest = dive.ground().min(*spec.limit);
    let top = corner + Vec2::new(16.0, 27.0);
    let at = |depth: f64| top + Vec2::Y * WATER * plumb(depth, deepest);
    canvas.line(top, top + Vec2::Y * WATER, 1.2, DIM);
    if grounded {
        let ground = top + Vec2::Y * WATER;
        canvas.line(ground - Vec2::X * 8.0, ground + Vec2::X * 8.0, 3.0, GRAY);
    }
    if let Some(layer) = dive.layer.filter(|depth| *depth < deepest) {
        canvas.line(at(layer) - Vec2::X * 12.0, at(layer) + Vec2::X * 126.0, 1.2, BLUE.with_alpha(0.8));
    }
    let names = apart(stages.iter().map(|(_, depth)| at(*depth).y).collect(), NAMES, top.y + WATER);
    for ((stage, depth), name) in stages.into_iter().zip(names) {
        let mark = at(depth);
        let color = if stage == ordered { GREEN } else { DIM };
        canvas.line(mark - Vec2::X * 5.0, mark + Vec2::X * 5.0, if stage == ordered { 4.0 } else { 1.2 }, color);
        canvas.text(Vec2::new(mark.x + 16.0, name - 9.0), Align::Left, 14.0, color, words.stage(stage));
    }
    let present = at(dive.sunk);
    canvas.fill(&[present, present + Vec2::new(-11.0, -6.0), present + Vec2::new(-11.0, 6.0)], AMBER);
}

/// What the display knows ahead of time: the turn that it advises while a missile comes out of the sector that no launcher against missiles reaches, and the shore.
#[derive(Resource, Default)]
pub struct Advice {
    /// Angle in radians, positive to the right.
    turn: Option<f64>,
    /// Side of the last advice, 1 for the right and -1 for the left, and the time up to which it stays the same.
    side: Option<(f64, f64)>,
    /// Shore ahead of a ship that can land.
    pub(super) shore: shore::Survey,
}

/// Time in seconds for which the sector has to stay clear before the advice chooses its side again.
const CLEAR: f64 = 5.0;
/// Rudder from which a ship counts as turning, and the longest way in radians for which the advice follows the turn instead of the shorter way.
const TURNING: f64 = 0.1;
const LONGEST: f64 = PI / 2.0;

impl Advice {
    /// Looks at the missiles that the unit of the player knows.
    pub fn watch(&mut self, session: &Session) {
        let ship = session.player().filter(|u| u.alive());
        let blind = ship.and_then(|u| if let MotionState::Ship(s) = &u.motion { Some((blind_side(u, known(session, u), session.time())?, s.helm)) } else { None });
        self.turn = blind.map(|(turns, helm)| self.choose(turns, helm, session.time()));
        self.shore.watch(session);
    }

    /// Turn to one of both sides, given to the left and to the right. The side stays until the sector is clear, and at first it is the one to which the ship turns already.
    fn choose(&mut self, [left, right]: [f64; 2], helm: f64, now: f64) -> f64 {
        let along = if helm > 0.0 { right } else { left };
        let side = match self.side.filter(|(_, until)| now < *until) {
            Some((side, _)) => side,
            None if helm.abs() > TURNING && along < LONGEST => helm.signum(),
            None if right < left => 1.0,
            None => -1.0,
        };
        self.side = Some((side, now + CLEAR));
        if side > 0.0 { right } else { -left }
    }
}

/// Highest speed astern as a share of that ahead.
const ASTERN: f64 = 1.0 / 3.0;

/// Place of a speed on the scale of the engine telegraph, whose ends stand for the highest speeds ahead and astern.
fn share(speed: f64, fastest: f64) -> f64 {
    (speed / if speed < 0.0 { fastest * ASTERN } else { fastest }).clamp(-1.0, 1.0)
}

/// Angles in radians by which a hull has to turn to the left and to the right until a turret with limits on both sides covers a direction relative to it, or `None` when it already does.
fn turns_for(bearing: f64, [left, right]: [f64; 2]) -> Option<[f64; 2]> {
    let (off, half) = ((bearing - (left + right) / 2.0).rem_euclid(TAU), (right - left) / 2.0);
    // A hull that turns to the right moves everything around it to the left.
    (off > half && off < TAU - half).then_some([TAU - half - off, off - half])
}

/// Largest angle between the course of a missile and the way to the ship at which it counts as approaching, and its longest time to arrival in seconds.
const HEADS: f64 = 0.35;
const SOON: f64 = 90.0;

/// Shortest turns to the left and to the right that bring the nearest approaching missile before a launcher against missiles, while no such launcher reaches it.
fn blind_side<'a>(ship: &Unit, contacts: impl Iterator<Item = &'a Contact>, now: f64) -> Option<[f64; 2]> {
    let launchers: Vec<[f64; 2]> = ship
        .kind
        .equipment
        .iter()
        .zip(&ship.equipment)
        .filter(|(_, state)| state.active() && state.count > 0)
        .filter_map(|(e, _)| match &e.spec {
            Component::Launcher(l) if l.against.contains(&Class::Missile) => {
                let ahead = e.mounts.first()?.direction;
                let limits = l.turret.as_ref()?.azimuth;
                Some(limits.map(|a| *a + ahead.x.atan2(-ahead.z)))
            }
            _ => None,
        })
        .collect();
    if launchers.is_empty() {
        return None;
    }
    let approaching = contacts.filter(|c| c.hostile && c.class == Class::Missile).filter_map(|c| {
        let way = c.at(now) - ship.position;
        let time = way.length() / c.velocity.length().max(1.0);
        (c.velocity.angle_between(-way) < HEADS && time < SOON).then_some((time, way))
    });
    let (_, way) = approaching.min_by(|a, b| a.0.total_cmp(&b.0))?;
    let bow = ship.forward();
    let bearing = way.x.atan2(-way.z) - bow.x.atan2(-bow.z);
    // One launcher that reaches the missile is enough.
    let turns: Vec<[f64; 2]> = launchers.into_iter().map(|limits| turns_for(bearing, limits)).collect::<Option<_>>()?;
    turns.into_iter().reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1])])
}

/// Mark below a scale that shows the present value.
fn pointer(canvas: &mut Canvas, at: Vec2) {
    canvas.fill(&[at + Vec2::Y * 2.0, at + Vec2::new(5.0, 10.0), at + Vec2::new(-5.0, 10.0)], AMBER);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::{afloat, convoy};
    use kazakiri_sim::glam::DQuat;
    use kazakiri_sim::{Drive, Order};

    #[test]
    fn both_ends_of_the_telegraph_are_reached() {
        let mut session = afloat();
        let own = session.world.player();
        let mut settled = |throttle: f64| {
            for _ in 0..3000 {
                session.order(own, Order::Drive(Drive { throttle, ..Default::default() }));
                session.advance(0.1);
            }
            let unit = session.player().unwrap();
            let (MotionState::Ship(state), Motion::Ship(spec)) = (&unit.motion, &unit.kind.def.motion) else { panic!() };
            assert!(!state.aground);
            share(state.speed, *spec.max_speed)
        };
        for throttle in [-1.0, -0.5, 0.4] {
            let shown = settled(throttle);
            assert!((shown - throttle).abs() < 0.05, "{shown} at an order of {throttle}");
        }
    }

    #[test]
    fn names_of_the_stages_never_cover_each_other() {
        for places in [vec![0.0, 16.0, 84.0, 86.0], vec![0.0, 3.0, 4.0, 5.0], vec![0.0, 40.0, 60.0, 86.0], vec![0.0]] {
            let moved = apart(places.clone(), NAMES, WATER);
            assert!(moved.windows(2).all(|w| w[1] - w[0] >= NAMES - 1e-3) && moved[0] >= 0.0 && *moved.last().unwrap() <= WATER, "{places:?} became {moved:?}");
        }
        assert_eq!(apart(vec![0.0, 40.0, 60.0, 86.0], NAMES, WATER), [0.0, 40.0, 60.0, 86.0]);
        // Small depths have more room on the scale than their share.
        assert!(plumb(10.0, 200.0) > 0.15 && plumb(200.0, 200.0) == 1.0 && plumb(0.0, 200.0) == 0.0);
    }

    #[test]
    fn hulls_can_turn_to_both_sides() {
        let limits = [-170f64, 170.0].map(f64::to_radians);
        let turns = |bearing: f64, limits| turns_for(bearing.to_radians(), limits).map(|t| t.map(|a| a.to_degrees().round()));
        assert_eq!([0.0, 169.0, 175.0, -175.0, 185.0, 539.0].map(|b| turns(b, limits)), [None, None, Some([15.0, 5.0]), Some([5.0, 15.0]), Some([5.0, 15.0]), Some([11.0, 9.0])]);
        // A launcher that stands across the ship and covers only its right side.
        let right = [0f64, 180.0].map(f64::to_radians);
        assert_eq!([90.0, -10.0, -170.0].map(|b| turns(b, right)), [None, Some([10.0, 170.0]), Some([170.0, 10.0])]);
        assert_eq!(turns(180.0, [-PI, PI]), None);
    }

    #[test]
    fn the_advice_keeps_its_side_until_the_sector_is_clear() {
        let mut advice = Advice::default();
        // The missile swings from one side of the stern to the other, while the rudder lies in the middle.
        let turns: Vec<f64> = (0..60).map(|i| advice.choose([10.0 + (i as f64 * 0.7).sin(), 10.0 - (i as f64 * 0.7).sin()], 0.0, i as f64 * 0.5)).collect();
        assert!(turns.iter().all(|t| t.signum() == turns[0].signum()), "{turns:?}");
        // The rudder does not change it either, but after a while without a missile it decides.
        assert!(advice.choose([10.0, 9.0], -turns[0].signum(), 30.0).signum() == turns[0].signum());
        let to = |helm: f64, turns: [f64; 2]| Advice::default().choose(turns.map(f64::to_radians), helm, 0.0).to_degrees().round();
        assert_eq!([to(-0.5, [15.0, 5.0]), to(0.5, [5.0, 15.0]), to(0.0, [15.0, 5.0]), to(0.0, [5.0, 15.0])], [-15.0, 15.0, 5.0, -5.0]);
        assert_eq!(to(-1.0, [170.0, 10.0]), 10.0, "half a turn is too much");
        let before = advice.choose([0.1, 0.2], 0.0, 100.0);
        assert_eq!(advice.choose([0.1, 0.2], -before.signum(), 200.0).signum(), -before.signum(), "a new missile much later");
    }

    #[test]
    fn missiles_from_the_blind_sector_demand_a_turn() {
        let mut session = convoy();
        let (blue, raider) = (session.player().unwrap().side.unwrap(), session.world.find("raider_1").unwrap().id);
        let id = session.world.observe(blue, raider).unwrap();
        let ship = session.player().unwrap();
        let contact = session.world.picture(blue).get(id).unwrap().clone();
        // A missile at an angle to the right of the bow, whose course points past the ship by another angle.
        let seen = |angle: f64, past: f64, class: Class, hostile: bool| {
            let way = DQuat::from_rotation_y(-angle.to_radians()) * ship.forward().with_y(0.0).normalize() * 9000.0;
            let velocity = DQuat::from_rotation_y(past.to_radians()) * -way.normalize() * 280.0;
            let mut missile = contact.clone();
            (missile.position, missile.velocity, missile.class, missile.hostile) = (ship.position + way, velocity, class, hostile);
            blind_side(ship, [missile].iter(), contact.seen).map(|turns| turns.map(|a| a.to_degrees().round()))
        };
        let missile = |angle, past| seen(angle, past, Class::Missile, true);
        assert_eq!([missile(178.0, 0.0), missile(-176.0, 5.0), missile(90.0, 0.0)], [Some([12.0, 8.0]), Some([6.0, 14.0]), None]);
        assert_eq!(missile(178.0, 40.0), None, "it goes for another ship");
        assert_eq!([seen(178.0, 0.0, Class::Aircraft, true), seen(178.0, 0.0, Class::Missile, false)], [None; 2]);
        assert_eq!(blind_side(ship, std::iter::empty(), 0.0), None);
    }
}
