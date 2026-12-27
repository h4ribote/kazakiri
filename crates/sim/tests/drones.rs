//! Aircraft that humans guide from afar by a course, and those that circle around a zone.

mod support;

use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::{Command, Controls, Course, Order, UnitId, Way, World};
use support::*;

/// A level field with a runway and a high hill in the north.
const FIELD: &str = "name = 'Field'\nsize = '40km'\nlayers.field = { type = 'plateau', at = [0, 0], radius = '15km', height = '20m', blend = '500m' }\nlayers.hill = { type = 'plateau', at = [0, 9000], radius = '300m', height = '600m', blend = '2500m' }\nairfields.home = { name = 'Home', at = [0, 0], heading = '90deg', length = '2400m', elevation = '20m' }";

fn field(unit: &str, start: &str, more: &str) -> (World, UnitId) {
    let mut library = library();
    add_map(&mut library, "test:drones", FIELD);
    let text = format!("[units.bird]\nunit = '{unit}'\nside = 'blue'\nstart = {start}\n{more}\n");
    let w = try_world(library, "test:drones", &text, 1).unwrap();
    let bird = id(&w, "bird");
    (w, bird)
}

fn guide(w: &mut World, id: UnitId, course: Course) {
    w.step(&[Command { unit: id, order: Order::Fly(Controls { course: Some(course), ..Controls::default() }) }]);
}

/// Clockwise angle in degrees from north of the flight path.
fn track(w: &World, id: UnitId) -> f64 {
    let v = w.get(id).unwrap().velocity;
    v.x.atan2(-v.z).to_degrees().rem_euclid(360.0)
}

#[test]
fn a_guided_drone_reaches_and_keeps_its_course() {
    for (unit, speed, faster) in [("std:drone", 42.0, 55.0), ("std:red_drone", 180.0, 220.0)] {
        let (mut w, bird) = field(unit, &format!("{{ at = [0, -3000], altitude = '500m', speed = '{speed}m/s' }}"), "");
        guide(&mut w, bird, Course { way: Way::Heading(90f64.to_radians()), altitude: 700.0, speed: faster });
        run(&mut w, 90.0, |_| {});
        let u = w.get(bird).unwrap();
        assert!((track(&w, bird) - 90.0).abs() < 2.0 && (u.position.y - 700.0).abs() < 15.0 && (u.velocity.length() - faster).abs() < 3.0, "{unit}: {:.0} deg at {:.0} m with {:.0} m/s", track(&w, bird), u.position.y, u.velocity.length());
    }
}

#[test]
fn weak_climbers_fly_around_a_steep_hill_and_strong_ones_over_it() {
    for (unit, speed, around) in [("std:drone", 42.0, true), ("std:interceptor", 180.0, false)] {
        for east in [-200, 0, 300] {
            let (mut w, bird) = field(unit, &format!("{{ at = [{east}, 2000], altitude = '200m', speed = '{speed}m/s' }}"), "");
            guide(&mut w, bird, Course { way: Way::Heading(0.0), altitude: 200.0, speed });
            let (mut lowest, mut highest) = (f64::MAX, 0.0f64);
            let mut passed = false;
            for _ in 0..500 {
                run(&mut w, 1.0, |w| {
                    if let Some(u) = w.get(bird) {
                        lowest = lowest.min(u.position.y - w.terrain.surface(u.position.x, u.position.z));
                        highest = highest.max(u.position.y);
                    }
                });
                passed = w.get(bird).is_some_and(|u| u.alive() && u.position.z < -13_000.0);
                if passed {
                    break;
                }
            }
            assert!(passed && lowest > 30.0, "{unit} from {east}: {lowest:.0} m above the ground, at {:?}", w.get(bird).map(|u| u.position));
            assert_eq!(highest < 600.0, around, "{unit} from {east}: up to {highest:.0} m");
        }
    }
}

#[test]
fn drones_circle_around_places_and_zones() {
    let near = |w: &mut World, bird: UnitId, center: DVec3, radius: f64| {
        let (mut least, mut most, mut turned, mut last) = (f64::MAX, 0.0f64, 0.0, track(w, bird));
        run(w, 180.0, |w| {
            let u = w.get(bird).unwrap();
            let off = (u.position - center).with_y(0.0).length();
            (least, most) = (least.min(off), most.max(off));
            let now = track(w, bird);
            turned += (now - last + 180.0).rem_euclid(360.0) - 180.0;
            last = now;
        });
        assert!(least > 0.8 * radius && most < 1.2 * radius && turned > 180.0, "between {least:.0} and {most:.0} m, turned by {turned:.0} deg");
    };
    // The human gives a place in the east.
    let (mut w, bird) = field("std:drone", "{ at = [0, -3000], altitude = '500m', speed = '42m/s' }", "");
    guide(&mut w, bird, Course { way: Way::Around { center: DVec2::new(2000.0, 3000.0), radius: 900.0 }, altitude: 500.0, speed: 45.0 });
    run(&mut w, 120.0, |_| {});
    near(&mut w, bird, DVec3::new(2000.0, 0.0, 3000.0), 900.0);
    // The mission gives a zone behind the end of a route.
    let orders = "orders = { route = 'way', orbit = 'town' }\n[routes.way]\npoints = [[1500, -3000]]\nspeed = '45m/s'\naltitude = '400m'\n[zones.town]\nat = [3000, -5000]\nradius = '1200m'";
    let (mut w, bird) = field("std:drone", "{ at = [0, -3000], altitude = '500m', speed = '42m/s' }", orders);
    run(&mut w, 180.0, |_| {});
    near(&mut w, bird, DVec3::new(3000.0, 0.0, 5000.0), 1200.0);
}

#[test]
fn a_drone_on_the_runway_waits_for_a_higher_altitude() {
    let (mut w, bird) = field("std:drone", "{ runway = 'home' }", "");
    let still = Course { way: Way::Heading(0.0), altitude: 21.0, speed: 45.0 };
    guide(&mut w, bird, still);
    run(&mut w, 10.0, |_| {});
    assert!(w.get(bird).unwrap().grounded() && w.get(bird).unwrap().velocity.length() < 0.5);
    guide(&mut w, bird, Course { altitude: 300.0, ..still });
    run(&mut w, 120.0, |_| {});
    let u = w.get(bird).unwrap();
    assert!(u.alive() && u.position.y > 250.0 && !(10.0..350.0).contains(&track(&w, bird)), "at {} toward {:.0} deg", u.position, track(&w, bird));
}

#[test]
fn a_camera_turns_with_the_line_of_sight_like_a_gun_turret() {
    let (mut w, bird) = field("std:helicopter", "{ at = [0, -3000], altitude = '120m', heading = '30deg' }", "");
    let ahead = w.get(bird).unwrap().forward();
    assert_eq!(w.get(bird).unwrap().input("sight.azimuth").map(|a| a.abs() < 1e-9), Some(true));
    let look = kazakiri_sim::glam::DQuat::from_rotation_y(-0.6) * ahead - DVec3::Y * 0.15;
    for _ in 0..240 {
        w.step(&[Command { unit: bird, order: Order::Fly(Controls::default()) }, Command { unit: bird, order: Order::Aim(Some(look.normalize())) }]);
    }
    let u = w.get(bird).unwrap();
    for part in ["azimuth", "elevation"] {
        let [camera, gun] = ["sight", "gun"].map(|c| u.input(&format!("{c}.{part}")).unwrap());
        assert!(camera.abs() > 0.1 && (camera - gun).abs() < 0.05, "{part}: camera {camera:.2}, gun {gun:.2}");
    }
}
