//! The running mission: loaded content, the simulated world, and its state between two steps for the display.

use crate::place::{Screen, Stage};
use bevy::prelude::*;
use kazakiri_data::{Id, Library};
use kazakiri_sim::glam::{DQuat, DVec3};
use kazakiri_sim::{Command, Event, Kinds, Order, STEP, Unit, UnitId, World as Sim};
use std::sync::Arc;

/// Content of all packs.
#[derive(Resource, Clone)]
pub struct Content {
    pub library: Arc<Library>,
    pub kinds: Kinds,
}

/// Mission that starts when the screen changes to it.
#[derive(Resource, Clone)]
pub struct Chosen(pub Id);

#[derive(Resource)]
pub struct Session {
    pub world: Sim,
    /// Orders for the next step.
    pub commands: Vec<Command>,
    /// Everything that happened since the last frame.
    pub events: Vec<Event>,
    /// Poses before the last step, sorted by id.
    before: Vec<(UnitId, DVec3, DQuat)>,
    /// Simulated time that the display is ahead of the world, below one step.
    rest: f64,
}

/// Present while a script controls the player's unit; keyboard and mouse are then ignored.
#[derive(Resource)]
pub struct Scripted;

pub struct SessionPlugin;

impl Plugin for SessionPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Screen::Mission), begin).add_systems(OnExit(Screen::Mission), |mut commands: Commands| commands.remove_resource::<Session>());
        app.add_systems(Update, simulate.in_set(Stage::Simulate).run_if(not(resource_exists::<Scripted>)));
    }
}

/// Starts the chosen mission. Other plugins that set up the scene run after it.
pub fn begin(mut commands: Commands, content: Res<Content>, chosen: Res<Chosen>, mut screen: ResMut<NextState<Screen>>) {
    match Sim::new(&content.library, &content.kinds, &chosen.0, 1) {
        Ok(world) => commands.insert_resource(Session::new(world)),
        Err(e) => {
            error!("{e:#}");
            screen.set(Screen::Menu);
        }
    }
}

impl Session {
    pub fn new(world: Sim) -> Session {
        Session { world, commands: vec![], events: vec![], before: vec![], rest: 0.0 }
    }

    pub fn order(&mut self, unit: UnitId, order: Order) {
        self.commands.push(Command { unit, order });
    }

    pub fn player(&self) -> Option<&Unit> {
        self.world.get(self.world.player())
    }

    pub fn advance(&mut self, seconds: f64) {
        self.events.clear();
        // After a long pause the simulation slows down instead of trying to catch up.
        self.rest += seconds.min(0.1);
        while self.rest >= STEP {
            self.rest -= STEP;
            self.before.clear();
            self.before.extend(self.world.units().iter().map(|u| (u.id, u.position, u.attitude)));
            self.world.step(&std::mem::take(&mut self.commands));
            self.events.extend_from_slice(self.world.events());
        }
    }

    /// Position and attitude of a unit between the last two steps.
    pub fn shown(&self, unit: &Unit) -> (DVec3, DQuat) {
        let k = self.rest / STEP;
        match self.before.binary_search_by_key(&unit.id, |b| b.0) {
            Ok(i) => (self.before[i].1.lerp(unit.position, k), self.before[i].2.slerp(unit.attitude, k)),
            Err(_) => (unit.position, unit.attitude),
        }
    }
}

fn simulate(time: Res<Time>, mut session: ResMut<Session>) {
    session.advance(time.delta_secs_f64());
}
