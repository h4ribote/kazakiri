//! The running mission: loaded content, the simulated world, and its state between two steps for the display.

use crate::place::Screen;
use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;
use kazakiri_data::{Id, Library};
use kazakiri_sim::glam::{DQuat, DVec3};
use kazakiri_sim::{Command, Event, Kinds, Order, STEP, Unit, UnitId, World as Sim};
use std::path::PathBuf;
use std::sync::Arc;

/// Content of all packs.
#[derive(Resource, Clone)]
pub struct Content {
    pub library: Arc<Library>,
    pub kinds: Kinds,
    /// The folder with the packs, which is also the root of the asset server.
    pub packs: PathBuf,
}

/// Mission that starts when the screen changes to it.
#[derive(Resource, Clone)]
pub struct Chosen(pub Id);

/// Start of the random numbers of a mission. Without a value every start takes another one.
#[derive(Resource, Clone, Copy)]
pub struct Seed(pub Option<u64>);

impl Default for Seed {
    fn default() -> Self {
        Seed(Some(1))
    }
}

impl Seed {
    fn next(self) -> u64 {
        self.0.unwrap_or_else(|| std::time::UNIX_EPOCH.elapsed().map_or(1, |t| t.as_nanos() as u64))
    }
}

/// Why the last mission could not start, for the menu.
#[derive(Resource, Default)]
pub struct Notice(pub String);

/// Runs after every advance of the world. Systems in it react to `Session::events` and move on by `Session::elapsed`.
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Tick;

#[derive(Resource)]
pub struct Session {
    pub world: Sim,
    /// Orders for the next step.
    pub commands: Vec<Command>,
    /// Everything that happened during the last advance.
    pub events: Vec<Event>,
    /// Length of the last advance in seconds.
    pub elapsed: f64,
    /// Poses before the last step, sorted by id.
    before: Vec<(UnitId, DVec3, DQuat)>,
    /// Simulated time that the display is ahead of the world, below one step.
    rest: f64,
    /// The player changes to another unit with the next step. Up to it, no further orders are accepted.
    boarding: bool,
}

/// Present while a script controls the mission; keyboard and mouse are then ignored.
#[derive(Resource)]
pub struct Scripted;

pub struct SessionPlugin;

impl Plugin for SessionPlugin {
    fn build(&self, app: &mut App) {
        app.init_schedule(Tick).init_resource::<Notice>().init_resource::<Seed>();
        app.add_systems(OnEnter(Screen::Mission), begin).add_systems(OnExit(Screen::Mission), |mut commands: Commands| commands.remove_resource::<Session>());
    }
}

/// Starts the chosen mission. Other plugins that set up the scene run after it.
pub fn begin(mut commands: Commands, content: Res<Content>, chosen: Res<Chosen>, seed: Res<Seed>, mut notice: ResMut<Notice>, mut screen: ResMut<NextState<Screen>>) {
    match Sim::new(&content.library, &content.kinds, &chosen.0, seed.next()) {
        Ok(world) => {
            notice.0.clear();
            commands.insert_resource(Session::new(world));
        }
        Err(e) => {
            error!("{e:#}");
            notice.0 = format!("{e:#}");
            screen.set(Screen::Menu);
        }
    }
}

/// Advances the world and lets everything react that shows what happens.
pub fn tick(world: &mut World, seconds: f64) {
    world.resource_mut::<Session>().advance(seconds);
    world.run_schedule(Tick);
}

/// Whether the player has taken over a unit during the last advance.
pub fn boarded(session: Res<Session>) -> bool {
    session.events.iter().any(|e| matches!(e, Event::Boarded(_)))
}

/// Longest time that the world advances at once. After a long pause the simulation slows down instead of trying to catch up.
pub const LONGEST: f64 = 0.1;

impl Session {
    pub fn new(world: Sim) -> Session {
        Session { world, commands: vec![], events: vec![], elapsed: 0.0, before: vec![], rest: 0.0, boarding: false }
    }

    pub fn order(&mut self, unit: UnitId, order: Order) {
        if !self.boarding {
            self.commands.push(Command { unit, order });
        }
    }

    /// Lets the player take over another unit with the next step.
    pub fn board(&mut self, unit: UnitId) {
        self.order(unit, Order::Board);
        self.boarding = true;
    }

    pub fn player(&self) -> Option<&Unit> {
        self.world.get(self.world.player())
    }

    /// Unit that the player can take over, a number of places after the present one in the order of the mission.
    ///
    /// After the loss of the own unit the count begins at the first one that appeared later.
    pub fn seat(&self, steps: isize) -> Option<UnitId> {
        let (seats, own) = (self.world.seats(), self.world.player());
        let place = match seats.iter().position(|s| *s == own) {
            Some(i) => i as isize + steps,
            None => seats.iter().position(|s| *s > own).unwrap_or(0) as isize + steps - steps.signum().max(0),
        };
        let seat = *seats.get(place.rem_euclid(seats.len().max(1) as isize) as usize)?;
        (seat != own).then_some(seat)
    }

    pub fn advance(&mut self, seconds: f64) {
        self.events.clear();
        self.elapsed = seconds.min(LONGEST);
        self.rest += self.elapsed;
        while self.rest >= STEP {
            self.rest -= STEP;
            self.before.clear();
            self.before.extend(self.world.units().iter().map(|u| (u.id, u.position, u.attitude)));
            self.world.step(&std::mem::take(&mut self.commands));
            self.boarding = false;
            self.events.extend_from_slice(self.world.events());
        }
    }

    /// Simulated time that is shown.
    pub fn time(&self) -> f64 {
        self.world.time() + self.rest
    }

    /// Position and attitude of a unit between the last two steps.
    pub fn shown(&self, unit: &Unit) -> (DVec3, DQuat) {
        let k = self.rest / STEP;
        match self.before.binary_search_by_key(&unit.id, |b| b.0) {
            Ok(i) => (self.before[i].1.lerp(unit.position, k), self.before[i].2.slerp(unit.attitude, k)),
            // A unit that appeared in the last step is moved back along its course, so that it keeps its distance to the others.
            Err(_) => (unit.position - unit.velocity * (STEP - self.rest), unit.attitude),
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::script::scenario;

    /// The built-in flight with the player's unit alone in the air.
    pub fn flight() -> Session {
        let mut library = Library::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        let kinds = Kinds::new(&library).unwrap();
        scenario::add(&mut library, &kinds, &"std:training".into()).unwrap();
        Session::new(Sim::new(&library, &kinds, &scenario::id(0), 1).unwrap())
    }

    /// A mission of the pack for the tests.
    fn trial(mission: &str) -> Session {
        let content = kazakiri_check::load(crate::tests::trial_packs().path());
        assert!(content.problems.is_empty(), "{:?}", content.problems.iter().map(|p| p.to_string()).collect::<Vec<_>>());
        Session::new(Sim::new(&content.library, &content.kinds, &mission.into(), 1).unwrap())
    }

    /// A ship at sea under the command of the player, with a tank and an aircraft to change to.
    pub fn afloat() -> Session {
        trial("extra:convoy")
    }

    /// The same with the player in the tank.
    pub fn ashore() -> Session {
        trial("extra:patrol")
    }

    #[test]
    fn seats_follow_each_other_in_both_directions() {
        let mut session = afloat();
        let name = |s: &Session, steps| s.seat(steps).map(|u| s.world.get(u).unwrap().name.clone()).unwrap_or_default();
        assert_eq!([1, 2, -1].map(|steps| name(&session, steps)), ["tank", "wing", "wing"]);
        let tank = session.seat(1).unwrap();
        session.board(tank);
        session.advance(0.1);
        assert_eq!([1, 2, -1].map(|steps| name(&session, steps)), ["wing", "ship", "ship"]);
        // A lost unit leaves its place in the order.
        let own = session.world.get_mut(tank).unwrap();
        (own.health, own.destroyed) = (0.0, Some(0.0));
        assert_eq!([1, -1].map(|steps| name(&session, steps)), ["wing", "ship"]);
    }

    #[test]
    fn no_order_reaches_a_unit_that_has_been_left() {
        let mut session = afloat();
        let (ship, tank) = (session.world.player(), session.seat(1).unwrap());
        session.board(tank);
        // Two short frames pass before the next step.
        session.order(ship, Order::Drive(kazakiri_sim::Drive { throttle: 1.0, ..Default::default() }));
        session.advance(0.001);
        assert_eq!(session.world.player(), ship);
        session.order(ship, Order::Fire("gun_l".into(), true));
        session.advance(0.02);
        assert_eq!(session.world.player(), tank);
        let left = session.world.get(ship).unwrap();
        assert!(!left.manned && !left.equipment.iter().any(|e| e.trigger));
        session.order(tank, Order::Drive(kazakiri_sim::Drive { throttle: 1.0, ..Default::default() }));
        session.advance(0.02);
        assert_eq!(session.player().unwrap().drive.throttle, 1.0);
    }

    #[test]
    fn display_moves_evenly_between_the_steps() {
        let mut session = flight();
        let place = |s: &Session| s.shown(s.player().unwrap()).0;
        let mut last = place(&session);
        for i in 0..200 {
            let dt = [0.0167, 0.004, 0.021][i % 3];
            session.advance(dt);
            let now = place(&session);
            let speed = session.player().unwrap().velocity.length();
            // The display starts one step behind the simulation.
            assert!(i < 2 || (now.distance(last) / dt / speed - 1.0).abs() < 0.05, "uneven motion in frame {i}: {} m/s instead of {speed}", now.distance(last) / dt);
            last = now;
        }
    }
}
