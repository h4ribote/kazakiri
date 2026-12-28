//! The course of time: every frame lets the world advance, up to several times faster than real time while nothing happens.

use crate::combat::is_attacked;
use crate::place::{Screen, Stage};
use crate::session::{LONGEST, Scripted, Session, Tick, tick};
use bevy::prelude::*;
use kazakiri_data::unit::Class;
use kazakiri_sim::Event;
use std::time::Instant;

/// Highest acceleration. All others are half, a quarter and so on.
const FASTEST: u32 = 8;
/// Time in seconds over which the work of the computer is averaged.
const SETTLING: f64 = 0.5;

#[derive(Resource)]
pub struct Pace {
    /// Simulated seconds per second.
    pub rate: u32,
    /// Average share of the time that the simulation takes.
    load: f64,
    /// Highest share that it may take before the acceleration drops.
    pub budget: f64,
    /// A missile or a torpedo comes near the player's unit.
    alarmed: bool,
    /// Shallow water or a known mine lies ahead of the player's ship.
    shallow: bool,
}

impl Default for Pace {
    fn default() -> Self {
        Pace { rate: 1, load: 0.0, budget: 0.6, alarmed: false, shallow: false }
    }
}

impl Pace {
    /// Takes note of the work for a frame and slows down when the computer cannot keep up.
    fn weigh(&mut self, spent: f64, seconds: f64) {
        self.load += (spent / seconds.max(1e-6) - self.load) * (1.0 - (-seconds / SETTLING).exp());
        if self.load > self.budget && self.rate > 1 {
            self.rate /= 2;
            self.load /= 2.0;
        }
    }
}

pub struct PacePlugin;

impl Plugin for PacePlugin {
    fn build(&self, app: &mut App) {
        let human = not(resource_exists::<Scripted>);
        app.init_resource::<Pace>()
            .add_systems(OnEnter(Screen::Mission), |mut pace: ResMut<Pace>| *pace = Pace { budget: pace.budget, ..default() })
            .add_systems(Update, (keys.in_set(Stage::Input), simulate.in_set(Stage::Simulate)).run_if(human))
            .add_systems(Tick, attend);
    }
}

fn keys(keys: Res<ButtonInput<KeyCode>>, mut pace: ResMut<Pace>) {
    if keys.just_pressed(KeyCode::Period) {
        pace.rate = (pace.rate * 2).min(FASTEST);
    }
    if keys.just_pressed(KeyCode::Comma) {
        pace.rate = (pace.rate / 2).max(1);
    }
}

/// Advances the world by the time of a frame in parts, so that everything sees all of it. The rest of the frame is given up when something ends the acceleration.
fn simulate(world: &mut World) {
    let seconds = world.resource::<Time>().delta_secs_f64();
    let rate = world.resource::<Pace>().rate;
    let started = Instant::now();
    let mut rest = seconds.min(LONGEST) * rate as f64;
    loop {
        let part = rest.min(LONGEST);
        tick(world, part);
        rest -= part;
        if rest < 1e-9 || world.resource::<Pace>().rate < rate {
            break;
        }
    }
    world.resource_mut::<Pace>().weigh(started.elapsed().as_secs_f64(), seconds);
}

/// Whether the player should see an event in real time.
fn matters(session: &Session, event: &Event) -> bool {
    let own = session.world.player();
    match event {
        Event::Damaged { unit, .. } | Event::ComponentLost { unit, .. } => *unit == own,
        Event::Destroyed { unit, .. } => *unit == own || session.comrade(*unit).is_some(),
        Event::Detected { side, contact } => session.player().is_some_and(|u| u.side == Some(*side)) && session.world.picture(*side).get(*contact).is_some_and(|c| c.hostile && !matches!(c.class, Class::Shell | Class::Decoy)),
        Event::Heard { contact, .. } => session.world.sounds(own).iter().any(|s| s.id == *contact),
        Event::PingHeard { unit, .. } => *unit == own,
        Event::Boarded(_) | Event::Message { .. } | Event::Ended { .. } => true,
        _ => false,
    }
}

/// Returns to real time when something demands the attention of the player.
fn attend(session: Res<Session>, mut pace: ResMut<Pace>) {
    let own = session.world.player();
    let alarmed = session.player().is_some_and(|u| is_attacked(&session, u)) || !session.world.torpedoes_near(own).is_empty();
    let shallow = session.world.shoal(own).is_some() || session.world.mine_ahead(own).is_some();
    if (alarmed && !pace.alarmed) || (shallow && !pace.shallow) || session.events.iter().any(|e| matters(&session, e)) {
        pace.rate = 1;
    }
    (pace.alarmed, pace.shallow) = (alarmed, shallow);
}

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_data::Text;

    #[test]
    fn events_around_the_player_demand_attention() {
        let mut session = crate::session::tests::afloat();
        let (own, other) = (session.world.player(), session.seat(1).unwrap());
        let side = session.player().unwrap().side.unwrap();
        let friend = session.world.observe(side, other).unwrap();
        // The other side is hostile and sees the ship of the player.
        let red = session.world.side("red").unwrap();
        let hostile = session.world.observe(red, own).unwrap();
        let hit = |unit| Event::Damaged { unit, by: None, damage: 3.0, from: None };
        for (event, wanted) in [
            (hit(own), true),
            (hit(other), false),
            (Event::Destroyed { unit: own, by: None }, true),
            (Event::Destroyed { unit: other, by: None }, true),
            (Event::Destroyed { unit: kazakiri_sim::UnitId(9999), by: None }, false),
            (Event::Message { from: None, text: Text::default() }, true),
            (Event::Detected { side, contact: friend }, false),
            (Event::Detected { side: red, contact: hostile }, false),
            (Event::Ended { success: true }, true),
        ] {
            assert_eq!(matters(&session, &event), wanted, "{event:?}");
        }
        session.world.get_mut(own).unwrap().side = Some(red);
        assert!(matters(&session, &Event::Detected { side: red, contact: hostile }), "a hostile contact of the own side");
    }

    #[test]
    fn acceleration_drops_only_when_the_computer_cannot_keep_up() {
        let after = |share: f64, seconds: f64| {
            let mut pace = Pace { rate: 8, ..default() };
            for _ in 0..(seconds * 60.0) as usize {
                // The work is in proportion to the simulated time.
                let spent = share * pace.rate as f64 / 60.0;
                pace.weigh(spent, 1.0 / 60.0);
            }
            pace.rate
        };
        assert_eq!([after(0.01, 10.0), after(0.1, 0.05)], [8, 8], "a moment of work does not count");
        assert_eq!([after(0.1, 10.0), after(0.2, 10.0), after(3.0, 10.0)], [4, 2, 1]);
    }
}
