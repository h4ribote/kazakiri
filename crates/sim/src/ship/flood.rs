//! Water in the hull: holes at and below the waterline, the compartments that fill through them, and what crew and pumps do about it.

use super::{Dive, ShipState};
use crate::flight::STEP;
use crate::unit::{MotionState, Unit, UnitId};
use crate::world::World;
use glam::DVec3;
use kazakiri_data::unit::Motion;
use kazakiri_data::unit::motion::{Flooding, Ship};

/// Compartments that are torn open by damage as large as the whole health, as a share of all.
const TORN: f64 = 0.9;
/// Height in metres above the water from which a hit no longer tears the side open down to the waves.
const SPLASH: f64 = 10.0;
/// Time in seconds in which a compartment fills at the highest speed through a hole over its whole length, and share of that flow at rest.
const FILLS: f64 = 120.0;
const SEEPS: f64 = 0.2;
/// Depth in metres at which twice as much water comes in as at the surface.
const PRESSED: f64 = 15.0;
/// Time in seconds in which the crew closes such a hole at rest. At the highest speed it cannot work there.
const CLOSING: f64 = 150.0;
/// Effects of so much water that the ship is about to sink: list and trim in radians, loss of speed, and additional draft as shares.
const LISTS: f64 = 0.2;
const TRIMS: f64 = 0.05;
const SLOWS: f64 = 0.45;
const SETTLES: f64 = 0.35;
/// Lowest speed of an automatic pilot who spares a leaking hull, as a share of the highest one.
const SPARING: f64 = 0.2;
/// Highest speed of a submarine that waits on the surface until its hull is tight, as a share of the highest one.
const MENDING: f64 = 0.4;
/// Water from which it decides in which direction a ship goes down.
const DECIDES: f64 = 0.3;

/// Part of the hull between two bulkheads.
#[derive(Clone, Copy, Debug, Default)]
pub struct Compartment {
    /// Share that is under water.
    pub water: f64,
    /// Length of the hole as a share of that of the compartment.
    pub leak: f64,
    /// Side of the hole, from -1 on the left to 1 on the right.
    side: f64,
}

/// Compartments of a ship from the bow to the stern.
#[derive(Clone, Debug)]
pub struct Flood {
    pub compartments: Vec<Compartment>,
    /// Who has torn the last hole.
    by: Option<UnitId>,
}

impl Flood {
    pub(super) fn new(spec: &Flooding) -> Flood {
        Flood { compartments: vec![Compartment::default(); spec.compartments as usize], by: None }
    }

    /// Water in all compartments together, in full ones.
    pub fn water(&self) -> f64 {
        self.compartments.iter().map(|c| c.water).sum()
    }

    /// Holes in all compartments together.
    pub fn leaks(&self) -> f64 {
        self.compartments.iter().map(|c| c.leak).sum()
    }

    /// Whether there is neither water nor a hole.
    pub fn is_dry(&self) -> bool {
        self.compartments.iter().all(|c| c.water == 0.0 && c.leak == 0.0)
    }

    /// Share of the water that sinks the ship.
    pub fn share(&self, spec: &Flooding) -> f64 {
        (self.water() / spec.sinks_with).min(1.0)
    }

    /// Water that comes through a hole over the whole length of a compartment per second, at a share of the highest speed and at a depth.
    fn pressure(pace: f64, depth: f64) -> f64 {
        (SEEPS + (1.0 - SEEPS) * pace * pace) * (1.0 + depth / PRESSED) / FILLS
    }

    /// Change of the water per second at a share of the highest speed and at a depth.
    pub fn change(&self, spec: &Flooding, pace: f64, depth: f64) -> f64 {
        let open: f64 = self.compartments.iter().filter(|c| c.water < 1.0).map(|c| c.leak).sum();
        let pumped = if self.water() > 0.0 { 1.0 / *spec.pumps } else { 0.0 };
        open * Flood::pressure(pace, depth) - pumped
    }

    /// Whether the ship sinks if it goes on at its highest speed.
    pub fn endangers(&self, spec: &Flooding) -> bool {
        let foreseen: f64 = self.compartments.iter().map(|c| if c.leak > 0.0 { 1.0 } else { c.water }).sum();
        foreseen >= spec.sinks_with && self.change(spec, 1.0, 0.0) > 0.0
    }

    /// Share of the highest speed at which the pumps of a leaking ship win clearly.
    fn spares(&self, spec: &Flooding) -> f64 {
        if !self.endangers(spec) {
            return 1.0;
        }
        let bearable = FILLS / (2.0 * *spec.pumps * self.leaks());
        ((bearable - SEEPS) / (1.0 - SEEPS)).max(0.0).sqrt().clamp(SPARING, 1.0)
    }

    /// Tears a hole over a length in compartments around a place between the bow at 0 and the stern at 1.
    fn tear(&mut self, place: f64, side: f64, length: f64, by: Option<UnitId>) {
        let all = self.compartments.len() as f64;
        let length = length.min(all);
        let from = (place * all - length / 2.0).clamp(0.0, all - length);
        for (i, c) in self.compartments.iter_mut().enumerate() {
            let torn = ((from + length).min(i as f64 + 1.0) - from.max(i as f64)).max(0.0);
            if torn > 0.0 {
                c.side = (c.side * c.leak + side.clamp(-1.0, 1.0) * torn) / (c.leak + torn);
                c.leak = (c.leak + torn).min(1.0);
            }
        }
        self.by = by.or(self.by);
    }

    /// Lets the crew close the largest hole and the pumps empty the compartment with the smallest one, for a time and with a share of the crew.
    pub(crate) fn fight(&mut self, spec: &Flooding, seconds: f64, crew: f64) {
        if let Some(worst) = self.compartments.iter_mut().max_by(|a, b| a.leak.total_cmp(&b.leak)) {
            worst.leak = (worst.leak - crew * seconds / CLOSING).max(0.0);
        }
        if let Some(best) = self.compartments.iter_mut().filter(|c| c.water > 0.0).min_by(|a, b| a.leak.total_cmp(&b.leak)) {
            best.water = (best.water - seconds / *spec.pumps).max(0.0);
        }
    }

    /// Moves the water by one step at a share of the highest speed and at a depth. Returns true when the ship sinks.
    fn step(&mut self, spec: &Flooding, pace: f64, depth: f64) -> bool {
        if self.is_dry() {
            return false;
        }
        let pressure = Flood::pressure(pace, depth);
        for c in &mut self.compartments {
            c.water = (c.water + c.leak * pressure * STEP).min(1.0);
        }
        self.fight(spec, STEP, 1.0 - pace);
        self.water() >= spec.sinks_with
    }

    /// Lean to the left and rise of the bow, as shares of the largest ones.
    fn lean(&self, spec: &Flooding) -> [f64; 2] {
        let last = (self.compartments.len() - 1).max(1) as f64;
        let sum = |weight: &dyn Fn(usize, &Compartment) -> f64| self.compartments.iter().enumerate().map(|(i, c)| c.water * weight(i, c)).sum::<f64>();
        [-sum(&|_, c| c.side), sum(&|i, _| 2.0 * i as f64 / last - 1.0)].map(|v| (v / spec.sinks_with).clamp(-1.0, 1.0))
    }
}

/// What the water in a hull does to a ship in one step.
#[derive(Default)]
pub(super) struct Burden {
    /// Lean to the left, rise of the bow, and depth by which it settles.
    pub heel: f64,
    pub trim: f64,
    pub deeper: f64,
    /// The ship sinks.
    pub sinks: bool,
}

impl ShipState {
    /// Water in the hull with its data, if the ship can flood.
    pub fn flooding<'a>(&'a self, spec: &'a Ship) -> Option<(&'a Flood, &'a Flooding)> {
        self.flood.as_ref().zip(spec.flooding.as_ref())
    }

    /// Share of the water that sinks the ship.
    pub(super) fn burden(&self, spec: &Ship) -> f64 {
        self.flooding(spec).map_or(0.0, |(flood, f)| flood.share(f))
    }

    /// Share of the highest speed that the water in the hull leaves.
    pub(super) fn dragged(&self, spec: &Ship) -> f64 {
        1.0 - SLOWS * self.burden(spec)
    }

    /// Present speed as a share of the highest one of a dry hull.
    pub fn pace(&self, spec: &Ship) -> f64 {
        (self.speed.abs() / self.fastest(spec)).min(1.0)
    }

    /// Speed that an automatic pilot does not exceed, so that the pumps win against the holes. A submarine that has come up lets its crew work on them until it can dive again.
    pub(super) fn sparing(&self, spec: &Ship) -> f64 {
        let bearable = self.flooding(spec).map_or(1.0, |(flood, f)| flood.spares(f));
        let share = if self.dive.as_ref().is_some_and(|d| d.surfaces) { bearable.min(MENDING) } else { bearable };
        if share < 1.0 { share * self.fastest(spec) } else { f64::INFINITY }
    }

    /// Lets the automatic crew of a submarine come up when its holes endanger it, and stay there until the hull is tight and dry.
    pub(super) fn save(&mut self, spec: &Ship) {
        let Some((flood, f)) = self.flooding(spec) else { return };
        let (endangers, dry) = (flood.endangers(f), flood.is_dry());
        if let Some(dive) = &mut self.dive {
            dive.surfaces = endangers || dive.surfaces && !dry;
        }
    }

    /// Hands a submarine that has come up because of its holes to a human, who decides alone when it dives again.
    pub(super) fn hand_over(&mut self) {
        if let Some(Dive { ordered, surfaces, .. }) = &mut self.dive
            && std::mem::take(surfaces)
        {
            *ordered = 0.0;
        }
    }

    /// Lets water in and out for one step, and tells what it does to the ship. Nobody fights the water in a wreck, which keeps what it has.
    pub(super) fn leak(&mut self, spec: &Ship, wreck: bool) -> Burden {
        let (pace, depth) = (self.pace(spec), self.sunk());
        let (Some(flood), Some(f)) = (&mut self.flood, &spec.flooding) else { return Burden::default() };
        let sinks = !wreck && flood.step(f, pace, depth);
        let [heel, trim] = flood.lean(f);
        Burden { heel: heel * LISTS, trim: trim * TRIMS, deeper: SETTLES * *spec.draft * flood.share(f), sinks }
    }

    /// Lets a wreck go down to the side and over the end where the water is.
    pub(crate) fn go_down(&mut self, spec: &Ship) {
        let Some((flood, f)) = self.flooding(spec).filter(|(flood, _)| flood.water() > DECIDES) else { return };
        let toward = flood.lean(f);
        for (list, lean) in self.list.iter_mut().zip(toward) {
            if lean.abs() > 0.02 {
                *list = list.abs() * lean.signum();
            }
        }
    }
}

impl Unit {
    /// Water in the hull with its data, if the unit is a ship that can flood.
    pub fn flooding(&self) -> Option<(&Flood, &Flooding)> {
        match (&self.motion, &self.kind.def.motion) {
            (MotionState::Ship(state), Motion::Ship(spec)) => state.flooding(spec),
            _ => None,
        }
    }

    /// Whether there is a hole or water in the hull.
    pub(crate) fn takes_water(&self) -> bool {
        self.flooding().is_some_and(|(flood, _)| !flood.is_dry())
    }

    /// Lets others close holes and pump for as long as the own crew would need for the same.
    pub(crate) fn help_pump(&mut self, seconds: f64) {
        if let (MotionState::Ship(ShipState { flood: Some(flood), .. }), Motion::Ship(Ship { flooding: Some(spec), .. })) = (&mut self.motion, &self.kind.def.motion) {
            flood.fight(spec, seconds, 1.0);
        }
    }
}

impl World {
    /// Tears a hole into the hull of a ship at a place relative to it, for damage given as a share of the health. Far above the water nothing comes in.
    pub(crate) fn breach(&mut self, id: UnitId, at: DVec3, share: f64, by: Option<UnitId>) {
        let Some(unit) = self.get_mut(id).filter(|u| u.alive()) else { return };
        let hull = unit.kind.hull;
        let at = at.clamp(hull.low, hull.high);
        let height = unit.place(at).y;
        let (MotionState::Ship(state), Motion::Ship(_)) = (&mut unit.motion, &unit.kind.def.motion) else { return };
        let Some(flood) = &mut state.flood else { return };
        let wet = (1.0 - height / SPLASH).clamp(0.0, 1.0);
        let length = share * TORN * wet * flood.compartments.len() as f64;
        if length > 0.0 {
            flood.tear((at.z - hull.low.z) / (hull.high.z - hull.low.z), 2.0 * at.x / (hull.high.x - hull.low.x), length, by);
        }
    }

    /// Who has torn the last hole into the hull of a ship.
    pub(super) fn holed(&self, id: UnitId) -> Option<UnitId> {
        match &self.get(id)?.motion {
            MotionState::Ship(state) => state.flood.as_ref()?.by,
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kind::Kinds;
    use crate::{Command, Drive, Event, Order};
    use kazakiri_data::Mission;
    use kazakiri_data::quantity::Duration;
    use kazakiri_data::unit::Component;
    use kazakiri_data::unit::component::Warhead;

    fn spec() -> Flooding {
        Flooding { compartments: 8, sinks_with: 3.0, pumps: Duration(90.0) }
    }

    /// Time until a ship with a hole sinks or is dry again, at a share of its highest speed.
    fn fate(length: f64, pace: f64, depth: f64) -> (bool, f64) {
        let mut flood = Flood::new(&spec());
        flood.tear(0.5, 1.0, length, None);
        for n in 0.. {
            if flood.step(&spec(), pace, depth) {
                return (true, n as f64 * STEP);
            }
            if flood.is_dry() || n as f64 * STEP > 7200.0 {
                return (false, n as f64 * STEP);
            }
        }
        unreachable!()
    }

    #[test]
    fn holes_meet_the_compartments_around_a_place() {
        let torn = |place: f64, length: f64| {
            let mut flood = Flood::new(&spec());
            flood.tear(place, -1.0, length, None);
            flood.compartments.iter().map(|c| (c.leak * 100.0).round() as i32).collect::<Vec<_>>()
        };
        assert_eq!(torn(0.5, 1.0), [0, 0, 0, 50, 50, 0, 0, 0]);
        assert_eq!(torn(0.0, 1.5), [100, 50, 0, 0, 0, 0, 0, 0]);
        assert_eq!(torn(1.0, 0.25), [0, 0, 0, 0, 0, 0, 0, 25]);
        assert_eq!(torn(0.3, 20.0), [100; 8]);
    }

    #[test]
    fn a_large_hole_sinks_a_fast_ship_and_a_slow_one_survives_it() {
        let (sinks, time) = fate(4.0, 1.0, 0.0);
        assert!(sinks && (30.0..180.0).contains(&time), "after {time:.0} s");
        let (sinks, time) = fate(4.0, 0.0, 0.0);
        assert!(!sinks && (200.0..1500.0).contains(&time), "dry after {time:.0} s");
        assert!(fate(4.0, 0.0, 250.0).0, "deep down the water comes in faster");
        assert!(!fate(1.0, 1.0, 0.0).0, "a small hole fills only its compartments");
    }

    #[test]
    fn a_careful_speed_lets_the_pumps_win() {
        let mut flood = Flood::new(&spec());
        assert_eq!(flood.spares(&spec()), 1.0);
        flood.tear(0.5, 1.0, 1.0, None);
        assert_eq!(flood.spares(&spec()), 1.0, "two compartments do not sink the ship");
        flood.tear(0.9, 1.0, 1.5, None);
        let share = flood.spares(&spec());
        flood.compartments[7].water = 0.1;
        assert!((SPARING..0.9).contains(&share) && flood.change(&spec(), 1.0, 0.0) > 0.0);
        assert!(flood.change(&spec(), share, 0.0) < 0.0 || share == SPARING, "at {share}");
    }

    /// Units on deep water under way to the north, of which the first one is the player's.
    fn sea(units: &[(&str, &str)]) -> World {
        let mut library = kazakiri_testing::library();
        library.maps.insert("test:sea".into(), kazakiri_testing::entry("name = 'Sea'\nsize = '200km'\ndepth = '250m'"));
        let mut text = format!("name = 'Test'\nmap = 'test:sea'\nplayer = '{}'\n[sides.blue]\nname = 'Blue'\ncolor = '#0000ff'\n[routes.way]\npoints = [[0, 90000]]\nspeed = '60kt'\n", units[0].0);
        for (i, (name, start)) in units.iter().enumerate() {
            text += &format!("[units.{name}]\nunit = 'std:{}'\nside = 'blue'\nstart = {{ at = [{}, 0], {start} }}\norders = {{ route = 'way' }}\n", name.trim_end_matches('_'), i * 3000);
        }
        library.missions.insert("test:sea".into(), kazakiri_testing::entry::<Mission>(&text));
        World::new(&library, &Kinds::new(&library).unwrap(), &"test:sea".into(), 1).unwrap()
    }

    /// Lets time pass while the player holds the engines and gives an order for the depth, up to a moment that a condition finds. Returns the time that has passed.
    fn sail(w: &mut World, throttle: f64, depth: Option<f64>, seconds: f64, until: impl Fn(&World) -> bool) -> f64 {
        let unit = w.player();
        let begin = w.time();
        while w.time() - begin < seconds && !until(w) {
            let orders = [Some(Order::Drive(Drive { throttle, ..Drive::default() })), depth.map(Order::Dive)];
            w.step(&orders.into_iter().flatten().map(|order| Command { unit, order }).collect::<Vec<_>>());
        }
        w.time() - begin
    }

    /// Place on the hull at the waterline or below it, between the bow at 0 and the stern at 1.
    fn below(w: &World, id: UnitId, place: f64, side: f64) -> DVec3 {
        let hull = w.get(id).unwrap().kind.hull;
        DVec3::new(side * hull.high.x, hull.low.y, hull.low.z + place * (hull.high.z - hull.low.z))
    }

    fn state(w: &World, id: UnitId) -> &ShipState {
        let MotionState::Ship(state) = &w.get(id).unwrap().motion else { panic!("it is a ship") };
        state
    }

    /// Rise of the right side, as the sine of its angle.
    fn right(unit: &Unit) -> f64 {
        (unit.attitude * DVec3::X).y
    }

    fn water(w: &World, id: UnitId) -> f64 {
        w.get(id).unwrap().flooding().unwrap().0.water()
    }

    #[test]
    fn a_human_decides_by_the_speed_whether_a_ship_survives() {
        for (throttle, survives) in [(1.0, false), (0.0, true)] {
            let mut w = sea(&[("destroyer", "speed = '30kt'"), ("freighter", "speed = '16kt'")]);
            let (own, other) = (w.player(), w.find("freighter").unwrap().id);
            w.breach(own, below(&w, own, 0.25, 1.0), 0.6, Some(other));
            let gone = |w: &World| !w.get(own).unwrap().alive();
            sail(&mut w, throttle, None, 40.0, gone);
            let u = w.get(own).unwrap();
            assert!(right(u) < -0.02 && u.forward().y < -0.002, "it leans to the right and dips the bow");
            let time = 40.0 + sail(&mut w, throttle, None, 2400.0, |w| gone(w) || w.get(own).unwrap().flooding().unwrap().0.is_dry());
            assert_eq!(w.get(own).unwrap().alive(), survives, "after {time:.0} s at {throttle}");
            if survives {
                assert!((120.0..1500.0).contains(&time) && right(w.get(own).unwrap()).abs() < 0.01,"upright after {time:.0} s");
            } else {
                assert!((50.0..300.0).contains(&time) && w.events().iter().any(|e| matches!(e, Event::Destroyed { unit, by } if *unit == own && *by == Some(other))), "after {time:.0} s");
                assert!(state(&w, own).list[0] < 0.0 && state(&w, own).list[1] < 0.0, "it goes down over the hole");
            }
        }
    }

    #[test]
    fn water_slows_a_ship_down() {
        let mut w = sea(&[("carrier", "speed = '30kt'")]);
        let own = w.player();
        w.breach(own, below(&w, own, 0.1, 0.0), 0.15, None);
        sail(&mut w, 1.0, None, 600.0, |_| false);
        let (flood, spec) = w.get(own).unwrap().flooding().unwrap();
        let (share, u) = (flood.share(spec), w.get(own).unwrap());
        assert!((0.2..0.9).contains(&share) && u.alive());
        let Motion::Ship(ship) = &u.kind.def.motion else { panic!() };
        assert!((state(&w, own).speed / *ship.max_speed - (1.0 - SLOWS * share)).abs() < 0.03);
        assert!(u.position.y < u.kind.center.y - 0.5, "it settles");
    }

    #[test]
    fn explosions_tear_holes_only_near_the_water() {
        let warhead: Warhead = toml_warhead();
        let leaks = |height: f64| {
            let mut w = sea(&[("carrier", "speed = '10kt'")]);
            let own = w.player();
            let u = w.get(own).unwrap();
            let at = DVec3::new(u.position.x + u.kind.hull.high.x, height, u.position.z);
            w.explode(&warhead, at, None, false, None);
            let u = w.get(own).unwrap();
            assert!(u.health < u.kind.def.health);
            u.flooding().unwrap().0.leaks()
        };
        let [below, low, high] = [-3.0, 2.5, 12.0].map(leaks);
        assert!(below > low && low > 0.0 && high == 0.0, "{below} below the water, {low} above it and {high} high above it");
    }

    #[test]
    fn an_automatic_crew_slows_down_until_the_holes_are_closed() {
        let mut w = sea(&[("destroyer", "speed = '10kt'"), ("freighter", "speed = '16kt'")]);
        let ship = w.find("freighter").unwrap().id;
        sail(&mut w, 0.0, None, 60.0, |_| false);
        let before = state(&w, ship).speed;
        w.breach(ship, below(&w, ship, 0.5, -1.0), 0.45, None);
        sail(&mut w, 0.0, None, 200.0, |_| false);
        let after = state(&w, ship).speed;
        assert!(after < 0.4 * before, "from {before:.1} to {after:.1} m/s");
        sail(&mut w, 0.0, None, 1500.0, |_| false);
        assert!(w.get(ship).unwrap().alive() && water(&w, ship) == 0.0 && state(&w, ship).speed > 0.95 * before);
        // A single hole does not stop it.
        w.breach(ship, below(&w, ship, 0.25, -1.0), 0.1, None);
        sail(&mut w, 0.0, None, 100.0, |_| false);
        assert!(state(&w, ship).speed > 0.8 * before);
    }

    #[test]
    fn a_flooded_submarine_sinks_unless_it_keeps_way_on() {
        let boat = || {
            let mut w = sea(&[("submarine", "speed = '6kt', depth = '60m'")]);
            let own = w.player();
            w.breach(own, below(&w, own, 0.5, 0.0), 0.5, None);
            (w, own)
        };
        let depth = |w: &World, id: UnitId| state(w, id).dive.as_ref().unwrap().sunk;
        let (mut w, own) = boat();
        sail(&mut w, 0.0, Some(60.0), 300.0, |w| depth(w, own) > 72.0);
        assert!(depth(&w, own) > 72.0, "without way it goes down, but lies at {:.0} m", depth(&w, own));
        let (mut w, own) = boat();
        sail(&mut w, 0.3, Some(0.0), 300.0, |w| depth(w, own) < 0.5);
        assert!(w.get(own).unwrap().alive() && depth(&w, own) < 0.5, "it comes up from {:.0} m", depth(&w, own));
    }

    #[test]
    fn an_automatic_submarine_dives_again_when_it_is_dry_and_a_human_decides_alone() {
        let depth = |w: &World, id: UnitId| state(w, id).dive.as_ref().unwrap().sunk;
        let mut w = sea(&[("destroyer", "speed = '10kt'"), ("submarine", "speed = '8kt', depth = '60m'")]);
        let boat = w.find("submarine").unwrap().id;
        w.breach(boat, below(&w, boat, 0.5, 0.0), 0.5, None);
        let up = sail(&mut w, 0.0, None, 300.0, |w| depth(w, boat) < 0.5);
        assert!(up < 299.0, "it comes up from {:.0} m", depth(&w, boat));
        sail(&mut w, 0.0, None, 2400.0, |w| depth(w, boat) > 1.0);
        assert!(w.get(boat).unwrap().alive() && !w.get(boat).unwrap().takes_water() && depth(&w, boat) > 1.0, "it stays up until it is dry: {:.1} of water, {:.1} m deep after {:.0} s", water(&w, boat), depth(&w, boat), w.time());
        sail(&mut w, 0.0, None, 300.0, |_| false);
        assert!((depth(&w, boat) - 60.0).abs() < 2.0, "it goes back to its depth, but lies at {:.0} m", depth(&w, boat));

        // Whoever takes over a boat on the surface finds it there until he orders something else.
        let mut w = sea(&[("submarine", "speed = '8kt', depth = '60m'")]);
        let own = w.player();
        w.breach(own, below(&w, own, 0.5, 0.0), 0.5, None);
        w.step(&[Command { unit: own, order: Order::Release }]);
        assert!((0..(300.0 / STEP) as usize).any(|_| {
            w.step(&[]);
            depth(&w, own) < 0.5
        }));
        sail(&mut w, 0.2, None, 120.0, |_| false);
        assert!(depth(&w, own) < 0.5, "it dives by itself to {:.0} m", depth(&w, own));
        sail(&mut w, 0.3, Some(30.0), 120.0, |_| false);
        assert!(depth(&w, own) > 20.0, "it lies at {:.0} m against the order", depth(&w, own));
    }

    #[test]
    fn helpers_pump_faster() {
        let time = |help: bool| {
            let mut w = sea(&[("ferry", "speed = '0kt'")]);
            let own = w.player();
            w.breach(own, below(&w, own, 0.5, 0.0), 0.25, None);
            (1..).find(|_| {
                sail(&mut w, 0.0, None, 1.0, |_| false);
                if help {
                    w.get_mut(own).unwrap().help_pump(3.0);
                }
                !w.get(own).unwrap().takes_water()
            })
        };
        assert!(time(true).unwrap() * 3 < time(false).unwrap());
    }

    #[test]
    fn a_ship_cannot_sink_with_more_compartments_than_it_has() {
        let mut library = kazakiri_testing::library();
        let freighter = library.units.get_mut(&"std:freighter".into()).unwrap();
        let Motion::Ship(ship) = &mut std::sync::Arc::make_mut(&mut freighter.value).motion else { panic!("it is a ship") };
        ship.flooding.as_mut().unwrap().sinks_with = 7.0;
        let found: Vec<String> = library.check().into_iter().map(|p| p.to_string()).collect();
        assert!(found.iter().any(|p| p.contains("cannot sink with 7 full compartments, because it has only 6")), "{found:?}");
    }

    fn toml_warhead() -> Warhead {
        let library = kazakiri_testing::library();
        let unit = &library.units[&"std:gannet_ship".into()].value;
        unit.components.values().find_map(|c| if let Component::Warhead(w) = c { Some(w.clone()) } else { None }).unwrap()
    }

    #[test]
    fn a_ship_leans_to_the_hole_and_dips_the_end_with_the_water() {
        let mut flood = Flood::new(&spec());
        flood.tear(0.0, 1.0, 2.0, None);
        flood.compartments.iter_mut().for_each(|c| c.water = c.leak);
        let [heel, trim] = flood.lean(&spec());
        assert!(heel < -0.5 && trim < -0.5, "it leans to the right and dips the bow: {heel} and {trim}");
    }
}
