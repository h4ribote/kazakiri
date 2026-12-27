//! Head-up display. Its symbols lie where the lines of sight pass through the glass, so that they cover what they stand for from every place of the eye.

use super::super::combat::{Hindrance, approach, paint, readiness};
use super::super::flight::{Danger, KNOTS, LOW};
use super::super::hits::Hit;
use super::super::sight::barrel;
use super::super::{AMBER, GREEN, RED};
use super::Cabin;
use crate::combat::{known, target};
use crate::ink::{Ink, Pen, Surface, width};
use crate::words::degrees;
use bevy::prelude::{Alpha, Color, Vec2, Vec3};
use kazakiri_data::unit::component::RadarRole;
use kazakiri_data::unit::Class;
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::DVec3;
use kazakiri_terrain::Strip;
use std::cell::RefCell;
use std::f32::consts::TAU;

/// Half of the glass whose symbols have the sizes below. On others they grow and shrink with it, but only down to a share that stays readable.
const NATURAL: Vec2 = Vec2::new(0.146, 0.159);
const READABLE: f32 = 0.9;
/// Widths of symbols and of letters in metres, and pixels of their dark rim.
const FINE: f32 = 0.0011;
const LETTER: f32 = 0.0016;
const RIM: f32 = 1.8;
/// The glass takes some light from what lies behind it, and more behind numbers.
const TINT: Color = Color::srgba(0.0, 0.07, 0.06, 0.24);
const BACKING: Color = Color::srgba(0.0, 0.05, 0.04, 0.6);
/// Heights of large and small letters, and distance between two lines of small ones.
const LARGE: f32 = 0.0145;
const SMALL: f32 = 0.0105;
const ROW: f32 = 0.0165;
/// Distance from the edge at which marks of things beyond it stop.
const MARGIN: f32 = 0.013;
/// Distance in metres at which marks beside the glass are drawn, behind everything of the own aircraft.
const FAR: f32 = 30.0;

/// Pens and sizes for a glass.
struct Glass<'a> {
    on: &'a Surface,
    eye: Vec3,
    /// Size of the symbols relative to the natural one.
    k: f32,
    fine: Pen,
    letter: Pen,
    /// Corners of the backgrounds behind numbers that have been drawn.
    taken: RefCell<Vec<[Vec2; 2]>>,
}

impl Glass<'_> {
    /// Place of a mark with a radius that stands at the edge for something beyond it. It moves toward the middle until it covers no numbers.
    fn beside(&self, mut p: Vec2, radius: f32) -> Vec2 {
        let room = radius + 0.002 * self.k;
        for [low, high] in self.taken.borrow().iter() {
            if p.cmpgt(*low - room).all() && p.cmplt(*high + room).all() {
                p.x = if low.x + high.x < 0.0 { high.x + room } else { low.x - room };
            }
        }
        p
    }

    /// Where a direction in body axes is seen, or the nearest place at the edge with `false`.
    fn place(&self, direction: Vec3) -> (Vec2, bool) {
        let margin = MARGIN * self.k;
        let seen = self.on.seen(self.eye, direction);
        if let Some(p) = seen.filter(|p| self.on.holds(*p, margin)) {
            return (p, true);
        }
        let toward = seen.unwrap_or(Vec2::new(direction.dot(self.on.right), direction.dot(self.on.up)) * 1e3);
        let shrink = ((self.on.half - margin) / toward.abs().max(Vec2::splat(1e-6))).min_element();
        (toward * shrink, false)
    }

    /// Dark background between two corners.
    fn block(&self, ink: &mut Ink, a: Vec2, b: Vec2) {
        let (a, b) = (a.min(b).max(-self.on.half), a.max(b).min(self.on.half));
        ink.area(self.on, &[a, Vec2::new(b.x, a.y), b, Vec2::new(a.x, b.y)], BACKING);
        self.taken.borrow_mut().push([a, b]);
    }

    /// Lines of small text at one side, on a common background, with the lower edge of the first line at a height.
    fn lines(&self, ink: &mut Ink, side: f32, top: f32, lines: &[String]) {
        if lines.is_empty() {
            return;
        }
        let (k, x) = (self.k, side * (self.on.half.x - 0.004 * self.k));
        let across = lines.iter().map(|l| width(l)).fold(0.0, f32::max) * SMALL * k;
        let low = top - (lines.len() - 1) as f32 * ROW * k;
        self.block(ink, Vec2::new(side * self.on.half.x, top + (SMALL + 0.003) * k), Vec2::new(x - side * (across + 0.004 * k), low - 0.003 * k));
        for (i, line) in lines.iter().enumerate() {
            ink.text(self.on, Vec2::new(x, top - i as f32 * ROW * k), side, SMALL * k, self.letter, line);
        }
    }

    /// Large number in a box at one side.
    fn number(&self, ink: &mut Ink, side: f32, y: f32, value: f64) {
        let (k, text) = (self.k, format!("{value:.0}"));
        let across = width(&text).max(width("000")) * LARGE * k + 0.008 * k;
        let outer = side * (self.on.half.x - 0.002 * k);
        let inner = outer - side * across;
        let (a, b) = (Vec2::new(outer, y - 0.004 * k), Vec2::new(inner, y + (LARGE + 0.004) * k));
        self.block(ink, a, b);
        ink.ring(self.on, &[a, Vec2::new(b.x, a.y), b, Vec2::new(a.x, b.y)], self.fine);
        ink.text(self.on, Vec2::new(outer.max(inner) - 0.004 * k, y), 1.0, LARGE * k, self.letter, &text);
    }

    /// Cross over a mark that stands at the edge for something beyond it.
    fn strike(&self, ink: &mut Ink, at: Vec2, radius: f32) {
        for arm in [Vec2::ONE, Vec2::new(1.0, -1.0)] {
            ink.line(self.on, at - arm * radius, at + arm * radius, self.fine);
        }
    }
}

fn square(at: Vec2, r: f32) -> [Vec2; 4] {
    [Vec2::new(-r, -r), Vec2::new(r, -r), Vec2::new(r, r), Vec2::new(-r, r)].map(|d| at + d)
}

fn diamond(at: Vec2, r: f32) -> [Vec2; 4] {
    [Vec2::NEG_Y, Vec2::X, Vec2::Y, Vec2::NEG_X].map(|d| at + d * r)
}

pub fn draw(ink: &mut Ink, on: &Surface, cabin: &Cabin) {
    let k = (on.half / NATURAL).min_element().max(READABLE);
    let new = |width: f32| Pen { rim: RIM, ..Pen::new(width * k, GREEN) };
    let glass = Glass { on, eye: cabin.eye, k, fine: new(FINE), letter: new(LETTER), taken: RefCell::default() };
    ink.area(on, &on.outline(), TINT);
    ladder(ink, &glass, cabin);
    if cabin.wings.is_some() && cabin.gear > 0.5 && !cabin.grounded {
        runway(ink, &glass, cabin);
    }
    flight(ink, &glass, cabin);
    strip(ink, &glass, cabin);
    let aimed = attack(ink, &glass, cabin);
    path(ink, &glass, cabin, aimed);
    alarm(ink, &glass, cabin);
}

/// Distance in metres up to which a runway is outlined.
const APPROACH: f64 = 12_000.0;

/// Outline of the nearest runway ahead, with a line across the end where the wheels should touch it. It is seen through the nose as well.
fn runway(ink: &mut Ink, glass: &Glass, cabin: &Cabin) {
    let (eye, ahead) = (cabin.frame.lens.eye, cabin.attitude * DVec3::NEG_Z);
    let far = |s: &&Strip| s.center.distance(eye);
    let near = cabin.frame.session.world.terrain.strips.iter().filter(|s| far(s) < APPROACH && (s.center - eye).dot(ahead) > 0.0).min_by(|a, b| far(a).total_cmp(&far(b)));
    let Some(strip) = near else { return };
    for [a, b] in edges(strip, eye) {
        // Behind the eye a line has no place on the glass, so that it is drawn in pieces.
        let seen: Vec<Option<Vec2>> = (0..=16).map(|i| glass.on.seen(glass.eye, cabin.body(a.lerp(b, i as f64 / 16.0) - eye))).collect();
        for pair in seen.windows(2) {
            if let [Some(a), Some(b)] = pair {
                ink.line(glass.on, *a, *b, glass.fine);
            }
        }
    }
}

/// Lines of a runway for someone who comes from a place: both sides, both ends, and the line behind the nearer end on which to land.
fn edges(strip: &Strip, from: DVec3) -> [[DVec3; 2]; 5] {
    let (right, ahead) = (strip.attitude() * DVec3::X * strip.half_width, strip.attitude() * DVec3::NEG_Z);
    // Someone who comes from the far side lands in the other direction.
    let ahead = if (strip.center - from).dot(ahead) < 0.0 { -ahead } else { ahead };
    let across = |way: f64| [-1.0, 1.0].map(|side| strip.center + ahead * way + right * side);
    let ([a, b], [c, d]) = (across(-strip.half_length), across(strip.half_length));
    [[a, b], [c, d], [a, c], [b, d], across((300.0 - strip.half_length).min(0.0))]
}

/// Horizon and pitch ladder around the heading, and the mark of the nose.
fn ladder(ink: &mut Ink, glass: &Glass, cabin: &Cabin) {
    let (on, k) = (glass.on, glass.k);
    let nose = cabin.attitude * DVec3::NEG_Z;
    let level = nose.with_y(0.0).normalize_or(DVec3::NEG_Z);
    let side = level.cross(DVec3::Y);
    let seen = |world: DVec3| on.seen(glass.eye, cabin.body(world));
    // The heading above and the data of weapon and target below keep their room.
    let rungs = (-on.half.y + 0.042 * k)..(on.half.y - 0.048 * k);
    for degrees in (-85i32..=85).step_by(5) {
        let angle = (degrees as f64).to_radians();
        let middle = level * angle.cos() + DVec3::Y * angle.sin();
        // Between the tens there are steps only near the horizon, where landings need them.
        if middle.angle_between(nose) > 0.3 || (degrees % 10 != 0 && degrees.abs() > 5) {
            continue;
        }
        let (near, far) = if degrees == 0 { (0.030, 0.108) } else { (0.042, 0.078) };
        for s in [-1.0, 1.0] {
            let at = |out: f64, down: f64| seen(middle + side * s * out - DVec3::Y * down * (degrees as f64).signum());
            let (Some(a), Some(b), Some(tick)) = (at(near, 0.0), at(far, 0.0), at(far, 0.010)) else { continue };
            if degrees == 0 {
                ink.line(on, a, b, glass.fine);
                continue;
            }
            if !rungs.contains(&a.y) || !rungs.contains(&b.y) {
                continue;
            }
            if degrees > 0 {
                ink.line(on, a, b, glass.fine);
            } else {
                let part = (b - a) / 5.0;
                [0.0, 2.0, 4.0].iter().for_each(|n| ink.line(on, a + part * *n, a + part * (*n + 1.0), glass.fine));
            }
            ink.line(on, b, tick, glass.fine);
            // One number is enough, and the altitude on the other side is wider than the speed.
            if s < 0.0
                && degrees % 10 == 0
                && let Some(p) = at(far + 0.014, 0.005)
            {
                ink.text(on, p, 0.0, 0.0085 * k, glass.letter, &degrees.abs().to_string());
            }
        }
    }

    // The cross of a gun takes the place of the mark of the nose.
    if let Some(p) = seen(nose).filter(|_| cabin.wings.is_none() || barrel(cabin.frame).is_none()) {
        let points = [(-0.011, 0.0), (-0.004, 0.0), (0.0, -0.005), (0.004, 0.0), (0.011, 0.0)].map(|d| p + Vec2::from(d) * k);
        ink.path(on, &points, glass.fine);
    }
}

/// Mark of the flight path. At the edge the mark of the target, whose place is given, needs the same room more.
fn path(ink: &mut Ink, glass: &Glass, cabin: &Cabin, aimed: Option<Vec2>) {
    if cabin.velocity.length() <= 15.0 {
        return;
    }
    let (k, (p, inside)) = (glass.k, glass.place(cabin.body(cabin.velocity)));
    let r = 0.006 * k;
    let p = if inside { p } else { glass.beside(p, r * 2.1) };
    if !inside && aimed.is_some_and(|t| t.distance(p) < 0.024 * k) {
        return;
    }
    ink.arc(glass.on, p, r, 0.0, TAU, glass.fine);
    [Vec2::X, Vec2::NEG_X, Vec2::Y].iter().for_each(|d| ink.line(glass.on, p + *d * r, p + *d * r * 2.1, glass.fine));
    if !inside {
        glass.strike(ink, p, r);
    }
}

/// Speed and altitude, and what else matters at the moment.
fn flight(ink: &mut Ink, glass: &Glass, cabin: &Cabin) {
    let k = glass.k;
    glass.number(ink, -1.0, 0.030 * k, cabin.indicated * KNOTS);
    glass.number(ink, 1.0, 0.030 * k, cabin.altitude);
    let mut left = vec![format!("G {:.1}", cabin.load)];
    let mut right = vec![];
    if let Some(wings) = &cabin.wings {
        left.insert(0, format!("M {:.2}", wings.mach));
        if wings.steep {
            left.push(format!("A {:.0}", wings.alpha.to_degrees()));
        }
    } else {
        left.insert(0, format!("P {:.0}", cabin.power * 100.0));
    }
    if cabin.height < LOW {
        right.push(format!("R {:.0}", cabin.height));
    }
    right.push(format!("{:+}", cabin.velocity.y.round() as i32));
    glass.lines(ink, -1.0, 0.008 * k, &left);
    glass.lines(ink, 1.0, 0.008 * k, &right);
    if cabin.wings.is_none() {
        drift(ink, glass, cabin);
    }
}

/// Speed in m/s that belongs to the end of the line of the drift.
const DRIFT: f32 = 12.0;

/// Drift of a slow helicopter over the ground, as a line from the middle of a small ring: up is ahead.
fn drift(ink: &mut Ink, glass: &Glass, cabin: &Cabin) {
    let ahead = (cabin.attitude * DVec3::NEG_Z).with_y(0.0).normalize_or(DVec3::NEG_Z);
    let v = Vec2::new(cabin.velocity.dot(ahead.cross(DVec3::Y)) as f32, cabin.velocity.dot(ahead) as f32);
    if cabin.grounded || v.length() > 15.0 {
        return;
    }
    // The aim of the gun usually lies near the middle of the glass.
    let (k, middle) = (glass.k, Vec2::NEG_Y * 0.045 * glass.k);
    let way = (v / DRIFT).clamp_length_max(1.0) * 0.028 * k;
    ink.arc(glass.on, middle, 0.0025 * k, 0.0, TAU, glass.fine);
    if way.length() > 0.0035 * k {
        ink.line(glass.on, middle + way.normalize() * 0.0025 * k, middle + way, glass.letter);
    }
}

/// Angle to the right of the heading in degrees, from -180 to 180.
fn aside(bearing: f64, heading: f64) -> f32 {
    ((bearing - heading + 540.0).rem_euclid(360.0) - 180.0) as f32
}

/// Headings that slide past a fixed mark at the upper edge, with a mark for the objective.
fn strip(ink: &mut Ink, glass: &Glass, cabin: &Cabin) {
    let (on, k) = (glass.on, glass.k);
    let (y, degree, end) = (on.half.y - 0.026 * k, 0.0042 * k, 16.0);
    for mark in (0..360).step_by(5) {
        let off = aside(mark as f64, cabin.heading);
        if off.abs() > end {
            continue;
        }
        let at = Vec2::new(off * degree, y);
        ink.line(on, at, at - Vec2::Y * if mark % 10 == 0 { 0.006 } else { 0.0035 } * k, glass.fine);
        if mark % 10 == 0 {
            ink.text(on, at + Vec2::Y * 0.004 * k, 0.0, SMALL * k, glass.letter, &format!("{:02}", mark / 10));
        }
    }
    let tip = Vec2::new(0.0, y - 0.008 * k);
    ink.path(on, &[tip + Vec2::new(-0.004, -0.006) * k, tip, tip + Vec2::new(0.004, -0.006) * k], glass.fine);
    if let Some(goal) = &cabin.frame.goal {
        let off = aside(degrees(goal.at - cabin.frame.position), cabin.heading).clamp(-end, end);
        ink.ring(on, &diamond(Vec2::new(off * degree, y - 0.011 * k), 0.0035 * k), glass.fine);
    }
}

/// What stands in the way of a weapon, in a few letters.
fn hindrance(hindrance: Hindrance) -> &'static str {
    match hindrance {
        Hindrance::Unsuitable => "WRONG TGT",
        Hindrance::Blocked => "BLOCKED",
        Hindrance::Loading => "LOADING",
        Hindrance::Outside => "NO ARC",
        Hindrance::Turning => "TURNING",
        Hindrance::NoPlace => "NO PLACE",
        Hindrance::Packed => "SETUP",
        Hindrance::Refused(reason) => match reason {
            Refusal::Unknown | Refusal::NoRunway | Refusal::NoGround => "---",
            Refusal::Empty => "EMPTY",
            Refusal::NotReady => "WAIT",
            Refusal::Folded | Refusal::Steep | Refusal::Wet => "SETUP",
            Refusal::Broken => "BROKEN",
            Refusal::NoTarget => "NO TGT",
            Refusal::TooClose => "TOO NEAR",
            Refusal::TooFar => "TOO FAR",
            Refusal::UnderWater => "SUBMERGED",
            Refusal::Unlit => "NO LOCK",
            Refusal::NoRoom | Refusal::NoExit | Refusal::Moving | Refusal::TooHigh => "HOLD",
        },
    }
}

/// The chosen weapon with its state, and the target or else the objective. Gives the place of the mark of the target.
fn attack(ink: &mut Ink, glass: &Glass, cabin: &Cabin) -> Option<Vec2> {
    let (frame, k) = (cabin.frame, glass.k);
    let low = -glass.on.half.y + 0.024 * k;
    if let Some(weapon) = cabin.weapon() {
        let state = &frame.unit.equipment[weapon];
        let ready = readiness(frame, weapon).map_or_else(hindrance, |_| "READY");
        glass.lines(ink, -1.0, low, &[format!("{} {}", cabin.weapons[frame.selection.weapon], state.count), ready.into()]);
    }
    // A gun in a turret has the reticle that follows the eyes of the pilot.
    if let Some((direction, needed)) = barrel(frame).filter(|_| cabin.wings.is_some()) {
        // The barrel is fixed to the aircraft of the last tick, and not to the one that is shown between two ticks.
        let cross = (frame.unit.attitude.inverse() * direction).as_vec3();
        let lead = needed.map(|(contact, needed)| [cabin.body(contact.at(frame.session.time()) - frame.lens.eye), cabin.body(needed)]);
        gun(ink, glass, cross, lead, frame.hits.shown(frame.session.time()).map(|h| h.0));
    }
    let Some(contact) = target(frame.session, frame.unit) else {
        if let Some(goal) = &frame.goal {
            glass.lines(ink, 1.0, low - ROW * k, &[format!("WP {:.1} KM", goal.at.distance(frame.position) / 1000.0)]);
        }
        return None;
    };
    let (metres, closing) = approach(frame, contact);
    glass.lines(ink, 1.0, low, &[format!("{:.1} KM", metres / 1000.0), format!("{:+}", closing.round() as i32)]);
    let (p, inside) = glass.place(cabin.body(contact.at(frame.session.time()) - frame.lens.eye));
    let r = 0.0095 * k;
    let p = if inside { p } else { glass.beside(p, r) };
    ink.ring(glass.on, &square(p, r), glass.fine);
    if !inside {
        glass.strike(ink, p, r);
    }
    Some(p)
}

/// Symbols of a gun: a cross where the barrel points, and a ring where it would have to point to hit a contact, with a line from the contact. All are directions in body axes. Strokes around the cross tell the effect of the own rounds.
fn gun(ink: &mut Ink, glass: &Glass, cross: Vec3, lead: Option<[Vec3; 2]>, hit: Option<Hit>) {
    let (on, k) = (glass.on, glass.k);
    if let Some(p) = on.seen(glass.eye, cross) {
        for d in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
            ink.line(on, p + d * 0.003 * k, p + d * 0.010 * k, glass.fine);
        }
        if let Some(hit) = hit {
            let (length, name) = match hit {
                Hit::Little => (0.003, "WEAK"),
                Hit::Full => (0.006, "HIT"),
                Hit::Kill => (0.010, "KILL"),
            };
            for d in [Vec2::ONE, Vec2::NEG_ONE, Vec2::new(1.0, -1.0), Vec2::new(-1.0, 1.0)].map(|d| d.normalize()) {
                ink.line(on, p + d * 0.010 * k, p + d * (0.010 + length) * k, glass.letter);
            }
            ink.text(on, p + Vec2::Y * 0.020 * k, 0.0, SMALL * k, glass.letter, name);
        }
    }
    if let Some([contact, needed]) = lead {
        let ((from, _), (p, inside)) = (glass.place(contact), glass.place(needed));
        let r = 0.0065 * k;
        let p = if inside { p } else { glass.beside(p, r) };
        ink.arc(on, p, r, 0.0, TAU, glass.fine);
        if p.distance(from) > r {
            ink.line(on, from, p - (p - from).normalize() * r, glass.fine);
        }
        if !inside {
            glass.strike(ink, p, r);
        }
    }
}

/// The most urgent danger, or else that the automatic pilot flies. Arrowheads show on which side a missile comes from, and two of them that it comes from behind.
fn alarm(ink: &mut Ink, glass: &Glass, cabin: &Cabin) {
    let k = glass.k;
    let missile = cabin.threats.iter().find(|t| t.role == RadarRole::Seeker).map(|t| {
        let off = aside(degrees(t.direction), cabin.heading);
        let arrows = if off.abs() < 20.0 { 0 } else { 1 + (off.abs() > 100.0) as usize };
        if off < 0.0 { format!("{}MISSILE", "<".repeat(arrows) + if arrows > 0 { " " } else { "" }) } else { format!("MISSILE{}{}", if arrows > 0 { " " } else { "" }, ">".repeat(arrows)) }
    });
    let danger = cabin.dangers.first().map(|d| {
        match d {
            Danger::PullUp => "PULL UP",
            Danger::Stall => "STALL",
            Danger::NoFuel => "NO FUEL",
            Danger::GearUp => "GEAR",
            Danger::Engine => "ENGINE",
            Danger::Steep => "STEEP",
        }
        .to_string()
    });
    let (y, height) = (glass.on.half.y - 0.072 * k, 0.017 * k);
    // The ground is nearer than any missile.
    let first = if cabin.dangers.first() == Some(&Danger::PullUp) { danger.or(missile) } else { missile.or(danger) };
    if let Some(text) = first {
        let half = width(&text) * height / 2.0;
        glass.block(ink, Vec2::new(-half - 0.006 * k, y - 0.006 * k), Vec2::new(half + 0.006 * k, y + height + 0.006 * k));
        let pen = Pen { width: 0.0024 * k, color: cabin.frame.beat(GREEN), rim: RIM };
        ink.text(glass.on, Vec2::new(0.0, y), 0.0, height, pen, &text);
    } else if cabin.flies_itself() {
        ink.text(glass.on, Vec2::new(0.0, y), 0.0, SMALL * k, glass.letter, "AUTO");
    }
}

/// Thin marks of the target and of attacking missiles where the glass does not show them. They lie so far away that the cockpit covers them.
pub fn beyond(ink: &mut Ink, pane: Option<&Surface>, cabin: &Cabin) {
    let frame = cabin.frame;
    let chosen = target(frame.session, frame.unit).map(|c| c.id);
    for contact in known(frame.session, frame.unit) {
        let attacks = contact.hostile && contact.class == Class::Missile;
        if chosen != Some(contact.id) && !attacks {
            continue;
        }
        let direction = cabin.body(contact.at(frame.session.time()) - frame.lens.eye).normalize_or(Vec3::NEG_Z);
        let on_glass = pane.is_some_and(|on| on.seen(cabin.eye, direction).is_some_and(|p| on.holds(p, 0.0)));
        if on_glass {
            continue;
        }
        let right = direction.cross(Vec3::Y).normalize_or(Vec3::X);
        let on = Surface { at: cabin.eye + direction * FAR, right, up: right.cross(direction), half: Vec2::splat(1.0), round: false };
        let pen = Pen { width: 0.0013 * FAR, color: if attacks { RED } else { paint(contact, frame.session.time()) }, rim: 1.0 };
        ink.ring(&on, &if attacks { diamond(Vec2::ZERO, 0.010 * FAR) } else { square(Vec2::ZERO, 0.012 * FAR) }, pen);
    }
    // The nearest objective has a small mark as well.
    if let Some(goal) = frame.goal.as_ref().filter(|_| chosen.is_none()) {
        let direction = cabin.body(goal.at - frame.lens.eye).normalize_or(Vec3::NEG_Z);
        let right = direction.cross(Vec3::Y).normalize_or(Vec3::X);
        let on = Surface { at: cabin.eye + direction * FAR, right, up: right.cross(direction), half: Vec2::splat(1.0), round: false };
        ink.ring(&on, &diamond(Vec2::ZERO, 0.006 * FAR), Pen { width: 0.0013 * FAR, color: AMBER.with_alpha(0.8), rim: 1.0 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ink::tests::surface;

    fn glass(on: &Surface, eye: Vec3) -> Glass<'_> {
        Glass { on, eye, k: 1.0, fine: Pen::new(FINE, GREEN), letter: Pen::new(LETTER, GREEN), taken: RefCell::default() }
    }

    #[test]
    fn marks_at_the_edge_leave_the_numbers_free() {
        let on = surface(false);
        let glass = glass(&on, Vec3::ZERO);
        let mut ink = Ink::default();
        glass.number(&mut ink, -1.0, 0.02, 520.0);
        glass.number(&mut ink, 1.0, 0.02, 12_496.0);
        let numbers = glass.taken.borrow().clone();
        for (side, numbers) in [(-1.0, numbers[0]), (1.0, numbers[1])] {
            for y in [0.012, 0.025, 0.04] {
                let edge = Vec2::new(side * (0.1 - MARGIN), y);
                let (p, r) = (glass.beside(edge, 0.0095), 0.0095);
                assert!(p.y == y && on.holds(p, MARGIN), "it keeps its height at the edge");
                assert!(!(p.cmpgt(numbers[0] - r).all() && p.cmplt(numbers[1] + r).all()), "{p} covers the number between {} and {}", numbers[0], numbers[1]);
            }
            let free = Vec2::new(side * (0.1 - MARGIN), -0.05);
            assert_eq!(glass.beside(free, 0.0095), free);
        }
    }

    #[test]
    fn runways_are_outlined_from_where_the_aircraft_comes() {
        let session = crate::session::tests::flight();
        let strip = &session.world.terrain.strips[0];
        let ahead = strip.attitude() * DVec3::NEG_Z;
        for side in [-1.0, 1.0] {
            let from = strip.center + ahead * side * 5000.0 + DVec3::Y * 200.0;
            let [near, far, .., touch] = edges(strip, from);
            let way = |line: [DVec3; 2]| line[0].midpoint(line[1]).distance(from);
            assert!(way(near) < way(touch) && way(touch) < way(far));
            assert!((way(far) - way(near) - 2.0 * strip.half_length).abs() < 5.0 && (near[0].distance(near[1]) - 2.0 * strip.half_width).abs() < 1e-6);
        }
    }

    #[test]
    fn marks_stop_at_the_edge_toward_what_they_stand_for() {
        let on = surface(false);
        let glass = glass(&on, Vec3::ZERO);
        let (p, inside) = glass.place(Vec3::new(0.05, 0.02, -1.0));
        assert!(inside && p.distance(Vec2::new(0.04, 0.016)) < 1e-5, "{p}");
        for (direction, side) in [(Vec3::new(1.0, 0.0, -1.0), Vec2::X), (Vec3::new(-0.3, 0.0, 1.0), Vec2::NEG_X), (Vec3::new(0.0, 1.0, -0.01), Vec2::Y), (Vec3::new(0.01, -1.0, 0.5), Vec2::NEG_Y)] {
            let (p, inside) = glass.place(direction);
            assert!(!inside && on.holds(p, MARGIN - 1e-5) && p.normalize().dot(side) > 0.99, "{p} for {direction}");
        }
    }

    #[test]
    fn marks_stay_on_their_target_when_the_head_moves() {
        let on = surface(false);
        let target = Vec3::new(20.0, 10.0, -900.0);
        for eye in [Vec3::ZERO, Vec3::new(0.05, 0.0, 0.0), Vec3::new(-0.04, 0.03, 0.1)] {
            let (p, inside) = glass(&on, eye).place(target - eye);
            let there = on.at + on.right * p.x + on.up * p.y;
            assert!(inside && (there - eye).angle_between(target - eye) < 2e-4, "{eye}");
        }
    }

    #[test]
    fn guns_show_what_is_known() {
        let on = surface(false);
        let glass = glass(&on, Vec3::ZERO);
        let drawn = |cross: Vec3, lead: Option<[Vec3; 2]>, hit| {
            let mut ink = Ink::default();
            gun(&mut ink, &glass, cross, lead, hit);
            let places = ink.places(&on);
            assert!(places.iter().all(|p| on.holds(*p, 0.0)));
            (places, ink.texts.first().map(|t| t.0.clone()))
        };
        let near = |places: &[Vec2], at: Vec2| places.iter().any(|p| p.distance(at) < 0.007);
        let (places, name) = drawn(Vec3::new(0.05, 0.0, -1.0), None, None);
        let middle = places.iter().sum::<Vec2>() / places.len() as f32;
        assert!(middle.distance(Vec2::new(0.04, 0.0)) < 1e-4 && name.is_none(), "the cross lies where the barrel points: {middle}");
        // The barrel looks away from the glass, so that only the marks of the contact remain.
        let (contact, needed) = (Vec3::new(-0.05, -0.05, -1.0), Vec3::new(0.05, 0.05, -1.0));
        let (places, _) = drawn(Vec3::Z, Some([contact, needed]), None);
        assert!(near(&places, Vec2::new(0.04, 0.04)) && near(&places, Vec2::new(-0.04, -0.04)));
        assert!(places.iter().all(|p| (p.x - p.y).abs() < 0.014), "the ring and the line from the contact to it");
        assert_eq!([Hit::Little, Hit::Kill].map(|h| drawn(Vec3::NEG_Z, None, Some(h)).1.unwrap()), ["WEAK", "KILL"]);
    }

    #[test]
    fn headings_are_compared_across_north() {
        assert_eq!([aside(10.0, 350.0), aside(350.0, 10.0), aside(90.0, 80.0)], [20.0, -20.0, 10.0]);
    }
}
