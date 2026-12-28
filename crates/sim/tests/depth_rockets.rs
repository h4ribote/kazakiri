//! Depth rockets and depth charges: how they fall into the sea and sink, what they reach there, and who fires them.

mod support;

use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Command, Drive, Event, Order, Unit, UnitId, World};
use support::*;

const KNOT: f64 = 1852.0 / 3600.0;

/// Ship of the player at rest that points north, and a red boat that goes east at a distance, a speed in knots and a depth.
fn hunt(ship: &str, distance: f64, speed: f64, depth: f64, seed: u64) -> World {
    let mut library = library();
    add_map(&mut library, "test:map", "name = 'Sea'\nsize = '80km'\ndepth = '300m'");
    let text = format!("[units.player]\nunit = '{ship}'\nside = 'blue'\nstart = {{ at = [0, 0] }}\n[units.boat]\nunit = 'std:red_submarine'\nside = 'red'\nstart = {{ at = [0, {distance}], heading = '90deg', speed = '{speed}kt', depth = '{depth}m' }}\n");
    let mut w = try_world(library, "test:map", &text, seed).unwrap();
    // A human in the boat goes straight on.
    let boat = id(&w, "boat");
    let highest = 30.0;
    order(&mut w, boat, &[Order::Drive(Drive { throttle: speed / highest, turn: 0.0, brake: false })]);
    w
}

fn order(w: &mut World, unit: UnitId, orders: &[Order]) {
    w.step(&orders.iter().map(|o| Command { unit, order: o.clone() }).collect::<Vec<_>>());
}

fn shells(w: &World) -> Vec<&Unit> {
    w.units().iter().filter(|u| u.alive() && u.kind.id.0.starts_with("std:depth_")).collect()
}

/// Shows the boat to the player and makes it the target.
fn show(w: &mut World) {
    let (own, boat) = (id(w, "player"), id(w, "boat"));
    let contact = w.observe(w.get(own).unwrap().side.unwrap(), boat).unwrap();
    order(w, own, &[Order::Target(Some(contact))]);
}

/// Fires a number of rockets at the boat, whose place is measured every second, and gives the share of its health that is left.
fn fire(w: &mut World, component: &str, rockets: u32) -> f64 {
    let (own, boat) = (id(w, "player"), id(w, "boat"));
    let launcher = part(w, own, component);
    let full = w.get(own).unwrap().equipment[launcher].count;
    let start = w.time();
    while full - w.get(own).unwrap().equipment[launcher].count < rockets && w.time() - start < 60.0 && w.get(boat).is_some_and(|b| b.alive()) {
        show(w);
        for _ in 0..10 {
            if w.can_launch(own, launcher).is_ok() && full - w.get(own).unwrap().equipment[launcher].count < rockets {
                order(w, own, &[Order::Launch(component.into())]);
            }
            run(w, 0.1, |_| {});
        }
    }
    run(w, 60.0, |_| {});
    w.get(boat).map_or(0.0, |b| (b.health / b.kind.def.health).max(0.0))
}

#[test]
fn patterns_sink_slow_and_shallow_boats_and_seldom_fast_and_deep_ones() {
    // Both boats turn as sharply as they can.
    let left = |speed: f64, depth: f64| {
        let after = |seed: u64| {
            let mut w = hunt("std:corvette", 2000.0, speed, depth, seed);
            let boat = id(&w, "boat");
            order(&mut w, boat, &[Order::Drive(Drive { throttle: speed / 30.0, turn: 1.0, brake: false })]);
            fire(&mut w, "rocket", 24)
        };
        (1..=8).map(after).collect::<Vec<f64>>()
    };
    let (slow, fast) = (left(4.0, 30.0), left(20.0, 150.0));
    let sunk = |all: &[f64]| all.iter().filter(|h| **h <= 0.0).count();
    assert!(sunk(&slow) >= 6 && sunk(&fast) <= 1, "left of slow boats: {slow:.2?}, of fast ones: {fast:.2?}");
}

#[test]
fn a_rocket_enters_the_water_above_the_target_and_sinks_straight_down() {
    let mut w = hunt("std:red_corvette", 3000.0, 6.0, 120.0, 1);
    let (own, boat) = (id(&w, "player"), id(&w, "boat"));
    w.get_mut(own).unwrap().equipment.iter_mut().for_each(|e| e.elevation = 0.0);
    show(&mut w);
    let launcher = part(&w, own, "rocket_l");
    while w.can_launch(own, launcher).is_err() {
        assert_eq!(w.can_launch(own, launcher), Err(Refusal::NotReady));
        run(&mut w, 0.2, |_| {});
        assert!(w.time() < 20.0);
    }
    order(&mut w, own, &[Order::Launch("rocket_l".into())]);
    let rocket = shells(&w)[0].id;
    while w.get(rocket).unwrap().position.y >= 0.0 {
        run(&mut w, 0.05, |_| {});
    }
    let entry = w.get(rocket).unwrap().position;
    run(&mut w, 5.0, |_| {});
    let below = w.get(rocket).unwrap();
    assert!((entry.y - below.position.y - 55.0).abs() < 1.0 && below.forward().y < -0.99, "{entry:.1} to {:.1}", below.position);
    assert!((below.position - entry).with_y(0.0).length() < 1.0);
    // Without the time of sinking it would trail by 34 m.
    let until = (w.get(boat).unwrap().position.y - below.position.y).abs() / 11.0;
    let place = w.get(boat).unwrap().position + w.get(boat).unwrap().velocity * until;
    let line = place - w.get(own).unwrap().position;
    assert!((below.position - place).dot(line.with_y(0.0).normalize().cross(DVec3::Y)).abs() < 25.0, "{:.1} beside {place:.1}", below.position);
}

#[test]
fn what_does_not_meet_a_boat_goes_off_on_the_ground() {
    let mut w = hunt("std:corvette", 20_000.0, 0.0, 50.0, 1);
    let own = id(&w, "player");
    order(&mut w, own, &[Order::Spot(Some(kazakiri_sim::glam::DVec2::new(0.0, -1500.0)))]);
    run(&mut w, 5.0, |_| {});
    order(&mut w, own, &[Order::Launch("rocket".into())]);
    assert_eq!(shells(&w).len(), 1, "{:?}", w.events());
    let events = run(&mut w, 60.0, |_| {});
    let places: Vec<DVec3> = events.iter().filter_map(|(_, e)| if let Event::Exploded { at, on_water: true, .. } = e { Some(*at) } else { None }).collect();
    let [at] = places[..] else { panic!("one explosion, not {places:?}") };
    assert!((at.y + 300.0).abs() < 1.0 && (at.z + 1500.0).abs() < 150.0, "at {at:.0}");
}

#[test]
fn only_what_sinks_can_be_fired_at_a_boat_under_water() {
    let mut w = hunt("std:corvette", 2000.0, 4.0, 40.0, 1);
    let own = id(&w, "player");
    show(&mut w);
    run(&mut w, 8.0, |_| {});
    let launch = |name: &str| w.can_launch(own, part(&w, own, name));
    assert_eq!((launch("gun"), launch("rocket")), (Err(Refusal::UnderWater), Ok(())));
}

#[test]
fn a_crew_fires_rockets_and_no_shells_at_a_boat_that_shows_its_mast() {
    let fired = |depth: f64| {
        let mut library = library();
        add_map(&mut library, "test:map", "name = 'Sea'\nsize = '80km'\ndepth = '300m'");
        let text = format!("[units.player]\nunit = 'std:truck'\nside = 'blue'\nstart = {{ at = [0, -30000] }}\n[units.hunter]\nunit = 'std:corvette'\nside = 'blue'\nstart = {{ at = [0, 0], speed = '5kt' }}\n[units.boat]\nunit = 'std:red_submarine'\nside = 'red'\nstart = {{ at = [0, 1500], heading = '90deg', speed = '4kt', depth = '{depth}m' }}\n");
        let mut w = try_world(library, "test:map", &text, 1).unwrap();
        let (hunter, boat) = (id(&w, "hunter"), id(&w, "boat"));
        order(&mut w, boat, &[Order::Drive(Drive { throttle: 0.15, turn: 0.0, brake: false })]);
        run(&mut w, 40.0, |_| {});
        let count = |name: &str| w.kinds.get(&"std:corvette".into()).unwrap().equipment[part(&w, hunter, name)].spec.clone();
        let full = |name: &str| if let kazakiri_data::unit::Component::Launcher(l) = count(name) { l.count } else { 0 };
        ["gun", "rocket"].map(|name| full(name) - w.get(hunter).unwrap().equipment[part(&w, hunter, name)].count)
    };
    let [shells, rockets] = fired(9.2);
    assert!(shells == 0 && rockets > 3, "{shells} shells and {rockets} rockets at a mast");
    assert_eq!(fired(80.0), [0, 0], "nothing is seen of a boat that goes deep");
}

#[test]
fn depth_charges_roll_over_the_stern_and_sink_behind_the_ship() {
    let mut w = hunt("std:red_corvette", 260.0, 0.0, 40.0, 1);
    let (own, boat) = (id(&w, "player"), id(&w, "boat"));
    let drive = Order::Drive(Drive { throttle: 0.6, turn: 0.0, brake: false });
    order(&mut w, own, &[drive]);
    // The ship drops them while it passes above the boat.
    while w.get(own).unwrap().position.z > -330.0 && w.time() < 200.0 {
        if (-330.0..-190.0).contains(&w.get(own).unwrap().position.z) && w.can_launch(own, part(&w, own, "depth_charge")).is_ok() {
            order(&mut w, own, &[Order::Launch("depth_charge".into())]);
        }
        run(&mut w, 0.1, |_| {});
    }
    assert!(!shells(&w).is_empty());
    run(&mut w, 60.0, |_| {});
    let (ship, boat) = (w.get(own).unwrap(), w.get(boat));
    assert!(ship.health == ship.kind.def.health, "the ship itself gets away at {:.0} kt", ship.velocity.length() / KNOT);
    assert!(boat.is_none_or(|b| b.health < 0.7 * b.kind.def.health), "the boat lies below them");
}
