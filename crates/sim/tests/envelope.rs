//! Distances from which missiles are expected to reach their target, compared with their real flights.

mod range;

use kazakiri_data::unit::Component;
use kazakiri_sim::damage::closest_approach;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Envelope, Kinds, STEP, UnitId, World};
use range::{BLUE, RED, add, range};
use std::sync::OnceLock;

/// An aircraft that carries the missile of the given name, and flies on without a pilot.
fn worlds() -> &'static (kazakiri_data::Library, Kinds) {
    static WORLDS: OnceLock<(kazakiri_data::Library, Kinds)> = OnceLock::new();
    WORLDS.get_or_init(|| {
        let mut library = range().library.clone();
        for (missile, limits) in [("falcon", "['1500m', '60km']"), ("kite", "['400m', '20km']")] {
            let mut entry = library.units[&"test:plane".into()].clone();
            let mut unit = (*entry.value).clone();
            let launcher: Component = toml::from_str(&format!("type = 'launcher'\nunit = 'std:{missile}'\ncount = 4\nrange = {limits}")).unwrap();
            unit.components.insert("rail".into(), launcher);
            entry.value = unit.into();
            library.units.insert(format!("test:{missile}_carrier").as_str().into(), entry);
        }
        let kinds = Kinds::new(&library).unwrap();
        (library, kinds)
    })
}

/// Both aircraft at a height, with the target to the north and its speed along that direction.
fn meet(missile: &str, height: f64, distance: f64, receding: f64) -> (World, UnitId, UnitId) {
    let (library, kinds) = worlds();
    let mut w = World::new(library, kinds, &"test:sea".into(), 1).unwrap();
    let hunter = add(&mut w, &format!("test:{missile}_carrier"), BLUE, DVec3::Y * height, DVec3::NEG_Z * 270.0);
    let target = add(&mut w, "test:plane", RED, DVec3::new(0.0, height, -distance), DVec3::NEG_Z * receding);
    w.observe(BLUE.unwrap(), target).unwrap();
    (w, hunter, target)
}

fn envelope(missile: &str, height: f64, distance: f64, receding: f64) -> Envelope {
    let (w, hunter, _) = meet(missile, height, distance, receding);
    let rail = w.get(hunter).unwrap().kind.component("rail").unwrap();
    w.envelope(hunter, rail, &w.known(hunter)[0]).unwrap()
}

/// Closest approach of a missile to a target that changes its velocity at the launch, and flies straight then.
fn flight(missile: &str, height: f64, distance: f64, receding: f64, after: f64) -> f64 {
    let (mut w, hunter, target) = meet(missile, height, distance, receding);
    let contact = w.known(hunter)[0].id;
    let shot = w.release(&format!("std:{missile}").as_str().into(), hunter, DVec3::Y * height, DVec3::NEG_Z * 270.0, Some(contact)).unwrap();
    let going = DVec3::NEG_Z * after;
    let (mut closest, mut steps) = (f64::MAX, 0u32);
    while let Some(m) = w.get(shot) {
        let Some(t) = w.get(target).filter(|t| t.alive()) else { break };
        closest = closest.min(closest_approach(t, m.position, (m.velocity - going) * STEP).0);
        let place = t.position + going * STEP;
        w.put(target, place, going);
        if steps.is_multiple_of(24) {
            w.observe(BLUE.unwrap(), target);
        }
        steps += 1;
        w.step(&[]);
    }
    closest
}

const HEIGHTS: [f64; 3] = [300.0, 4000.0, 9000.0];

#[test]
fn a_target_inside_of_the_sure_distance_cannot_run_away() {
    for missile in ["falcon", "kite"] {
        for height in HEIGHTS {
            let sure = envelope(missile, height, 8000.0, -250.0).sure;
            let near = flight(missile, height, 0.97 * sure, -250.0, 250.0);
            println!("{missile} at {height} m: sure up to {sure:.0} m, {near:.1} m past a target that runs away");
            assert!(near < 8.0, "{missile} at {height} m misses by {near:.0} m");
            assert!(flight(missile, height, 1.3 * sure, -250.0, 250.0) > 100.0, "{missile} at {height} m: it is not much longer in truth");
        }
    }
}

#[test]
fn a_target_that_keeps_its_course_is_reached_up_to_the_farthest_distance() {
    for missile in ["falcon", "kite"] {
        for (height, receding) in HEIGHTS.into_iter().flat_map(|h| [(h, -250.0), (h, 220.0)]) {
            let farthest = envelope(missile, height, 8000.0, receding).farthest;
            let near = flight(missile, height, 0.97 * farthest, receding, receding);
            println!("{missile} at {height} m, {receding} m/s: up to {farthest:.0} m, {near:.1} m past the target");
            assert!(near < 8.0, "{missile} at {height} m misses by {near:.0} m");
            assert!(flight(missile, height, 1.3 * farthest, receding, receding) > 100.0, "{missile} at {height} m: it is not much longer in truth");
        }
    }
}

#[test]
fn distances_follow_from_height_and_course() {
    let near = envelope("falcon", 300.0, 20_000.0, -250.0);
    let high = envelope("falcon", 9000.0, 20_000.0, -250.0);
    let behind = envelope("falcon", 9000.0, 20_000.0, 250.0);
    // Against a target that comes closer, its own speed gives a large part of the distance.
    assert!(high.farthest > 1.2 * near.farthest && high.sure > 1.5 * near.sure, "thin air: {near:?} and {high:?}");
    assert!(behind.farthest < 0.6 * high.farthest && (behind.sure / high.sure - 1.0).abs() < 0.02, "from behind {behind:?}");
    for e in [near, high, behind] {
        assert!(1500.0 <= e.nearest && e.nearest < e.sure && e.sure <= e.farthest && e.farthest <= 60_000.0, "{e:?}");
    }
}
