//! Flights that check how the aircraft behaves in the hands of a pilot.

use kazakiri_data::unit::Motion;
use kazakiri_sim::flight::{Crash, facing};
use kazakiri_sim::glam::{DQuat, DVec3};
use kazakiri_sim::trial::{self, fly, fly_over};
use kazakiri_sim::{Aircraft, Controls, State};
use kazakiri_terrain::Terrain;
use kazakiri_testing::library;

fn craft() -> Aircraft {
    solved("std:interceptor")
}

fn solved(unit: &str) -> Aircraft {
    let Motion::Aircraft(spec) = &library().units[&unit.into()].value.motion else { panic!("not an aircraft") };
    Aircraft::solve((**spec).clone()).unwrap()
}

fn islands() -> Terrain {
    let library = library();
    Terrain::new(&library.maps[&"test:archipelago".into()], &library).unwrap()
}

fn cruising(craft: &Aircraft, altitude: f64, speed: f64) -> (State, Controls) {
    let mut s = State::airborne(craft, DVec3::Y * altitude, DVec3::NEG_Z * speed);
    s.power = 0.8;
    (s, Controls { lever: 0.8, gear: false, ..Default::default() })
}

fn off_course(s: &State, aim: DVec3) -> f64 {
    s.velocity.angle_between(aim).to_degrees()
}

#[test]
fn performance_goals_are_met() {
    for (unit, properties) in [("std:interceptor", 6), ("test:trainer", 4), ("test:freighter", 4), ("std:radar_plane", 4), ("std:red_radar_plane", 4), ("std:jammer", 4), ("std:red_jammer", 4)] {
        let results = trial::measure(&solved(unit));
        assert_eq!(results.len(), properties, "{unit}");
        for r in results {
            assert!(r.passed(), "{unit}, {}: goal {:.3}, measured {:.3} {}", r.name, r.goal, r.measured, r.unit);
        }
    }
}

#[test]
fn an_engine_without_reheat_ignores_the_end_of_the_lever() {
    let craft = solved("test:trainer");
    let flown = [1.0, 1.1].map(|lever| {
        let (mut s, _) = cruising(&craft, 3000.0, 150.0);
        fly(&craft, &mut s, &mut Controls { lever, gear: false, ..Default::default() }, 20.0, |s, _| assert_eq!(s.reheat, 0.0));
        (s.position, s.fuel)
    });
    assert_eq!(flown[0], flown[1]);
}

#[test]
fn the_drag_rises_steadily_toward_the_speed_of_sound() {
    for unit in ["std:interceptor", "test:trainer", "test:freighter"] {
        let craft = solved(unit);
        let drag = |percent: u32| craft.zero_lift_drag(percent as f64 / 100.0);
        assert!((1..=100).all(|m| drag(m) >= drag(m - 1)), "{unit}");
        assert!(drag(100) > 1.4 * drag(80), "{unit}");
    }
}

#[test]
fn approach_speed_follows_the_mass() {
    let craft = craft();
    let empty = *craft.spec.mass.empty;
    let stated = craft.approach_speed(empty + craft.spec.mass.fuel / 4.0);
    assert!((stated * 3600.0 / 1852.0 - 138.0).abs() < 1e-6);
    // Lift grows with the square of the speed.
    assert!((craft.approach_speed(empty * 2.0) / craft.approach_speed(empty) - 2f64.sqrt()).abs() < 1e-9);
}

#[test]
fn flying_speed_carries_the_aircraft() {
    for unit in ["std:interceptor", "test:trainer", "test:freighter"] {
        let craft = solved(unit);
        for altitude in [500.0, 6000.0] {
            let (mut s, mut c) = cruising(&craft, altitude, craft.flying_speed(altitude));
            (c.lever, c.aim) = (craft.full_power(), Some(DVec3::NEG_Z));
            fly(&craft, &mut s, &mut c, 30.0, |_, _| {});
            assert!(s.position.y > altitude - 60.0, "{unit} sinks from {altitude} m to {:.0} m", s.position.y);
        }
    }
}

#[test]
fn a_long_tail_never_strikes_the_runway() {
    let (craft, land) = (solved("test:freighter"), islands());
    let mut s = State::parked(&craft, &land.strips[0]);
    // The pilot pulls with all his strength from the beginning, so that the aircraft leaves the ground at the lowest speed.
    let mut c = Controls { lever: 1.0, flaps: true, pitch: Some(1.0), roll: Some(0.0), ..Default::default() };
    let mut lowest = f64::MAX;
    fly_over(&land, &craft, &mut s, &mut c, 60.0, |s, _| {
        lowest = craft.spec.hull.iter().map(|p| s.place(&craft, *p)).map(|p| p.y - land.surface(p.x, p.z)).fold(lowest, f64::min);
    });
    assert!(s.crash.is_none() && !s.on_wheels, "{:?} with {:.0} m/s", s.crash, s.velocity.length());
    assert!(lowest > 0.0, "the hull came down to {lowest:.2} m");
}

#[test]
fn autopilot_reaches_every_direction() {
    let craft = craft();
    for i in 0..48 {
        let heading = (i * 47 % 360) as f64;
        let climb = (i * 31 % 100) as f64 - 50.0;
        let aim = facing_vector(heading, climb);
        // Dives need room, and climbs need the thrust of the lower air.
        let (mut s, mut c) = cruising(&craft, if climb < 0.0 { 9000.0 } else { 3000.0 }, 260.0);
        c.lever = if climb < 0.0 { 0.5 } else { 1.1 };
        c.aim = Some(aim);
        fly(&craft, &mut s, &mut c, 28.0, |_, _| {});
        let (mut worst, mut wobble) = (0.0f64, 0.0f64);
        fly(&craft, &mut s, &mut c, 4.0, |s, _| {
            worst = worst.max(off_course(s, aim));
            wobble = wobble.max(s.spin.z.abs().to_degrees());
        });
        assert!(s.crash.is_none() && worst < 1.0, "heading {heading} climb {climb}: {worst:.2} degrees off");
        assert!(wobble < 3.0, "heading {heading} climb {climb}: rolls at {wobble:.1} degrees per second after arriving");
        assert!((s.attitude * DVec3::X).y.abs() < 0.05 || climb.abs() > 45.0, "heading {heading} climb {climb}: wings are not level");
    }
}

fn facing_vector(heading: f64, climb: f64) -> DVec3 {
    let (h, c) = (heading.to_radians(), climb.to_radians());
    DVec3::new(h.sin() * c.cos(), c.sin(), -h.cos() * c.cos())
}

#[test]
fn small_corrections_do_not_overshoot() {
    let craft = craft();
    for (heading, climb) in [(3.0, 0.0), (0.0, 3.0), (0.0, -4.0), (-6.0, 2.0), (12.0, -6.0)] {
        let aim = facing_vector(heading, climb);
        let (mut s, mut c) = cruising(&craft, 3000.0, 230.0);
        c.aim = Some(aim);
        let start = off_course(&s, aim);
        let mut closest = start;
        let mut rebound = 0.0f64;
        fly(&craft, &mut s, &mut c, 10.0, |s, _| {
            closest = closest.min(off_course(s, aim));
            rebound = rebound.max(off_course(s, aim) - closest);
        });
        assert!(off_course(&s, aim) < 0.4, "{heading} {climb}: {:.2} degrees off", off_course(&s, aim));
        assert!(rebound < 0.15 * start + 0.2, "{heading} {climb}: swings back by {rebound:.2} degrees");
    }
}

#[test]
fn assistance_respects_the_limits() {
    let craft = craft();
    let (stall, highest) = (*craft.spec.wing.stall, craft.spec.performance.max_load);
    for speed in [70.0, 110.0, 160.0, 230.0, 330.0] {
        for roll in [0.0, 1.0] {
            let (mut s, mut c) = cruising(&craft, 3000.0, speed);
            c.pitch = Some(1.0);
            c.roll = Some(roll);
            fly(&craft, &mut s, &mut c, 6.0, |s, _| {
                assert!(s.flow().alpha < stall * 1.02, "at {speed} m/s: {:.1} degrees", s.flow().alpha.to_degrees());
                assert!(s.load.y < highest * 1.07, "at {speed} m/s: {:.2} g", s.load.y);
            });
        }
    }
}

#[test]
fn hard_turns_cost_energy() {
    let craft = craft();
    let (mut s, mut c) = cruising(&craft, 3000.0, 260.0);
    (c.pitch, c.roll) = (Some(0.0), Some(1.0));
    fly(&craft, &mut s, &mut c, 0.45, |_, _| {});
    (c.pitch, c.roll) = (Some(1.0), Some(0.0));
    let before = s.energy_height();
    fly(&craft, &mut s, &mut c, 8.0, |_, _| {});
    assert!(s.energy_height() < before - 800.0, "from {before:.0} m to {:.0} m", s.energy_height());
}

#[test]
fn gliding_never_gains_energy() {
    let craft = craft();
    let (mut s, mut c) = cruising(&craft, 6000.0, 220.0);
    (s.power, c.lever) = (0.0, 0.0);
    let mut last = s.energy_height();
    let mut t = 0.0;
    fly(&craft, &mut s, &mut c, 40.0, |s, c| {
        t += kazakiri_sim::STEP;
        (c.pitch, c.roll) = (Some((t * 1.3f64).sin() * 0.7), Some((t * 0.9f64).cos()));
        assert!(s.energy_height() <= last + 1e-3);
        last = s.energy_height();
    });
}

#[test]
fn aircraft_recovers_from_a_stall() {
    let craft = craft();
    for (pitch, roll, speed) in [(70.0, 0.0, 45.0), (-80.0, 40.0, 50.0), (100.0, 150.0, 60.0), (45.0, -90.0, 25.0)] {
        let (mut s, mut c) = cruising(&craft, 5000.0, speed);
        s.attitude = DQuat::from_rotation_z(f64::to_radians(roll)) * DQuat::from_rotation_x(f64::to_radians(pitch));
        c.lever = 1.0;
        c.aim = Some(DVec3::new(0.0, 0.0, -1.0));
        fly(&craft, &mut s, &mut c, 45.0, |_, _| {});
        let flow = s.flow();
        assert!(s.crash.is_none() && s.position.y > 800.0, "from pitch {pitch}: altitude {:.0} {:?}", s.position.y, s.crash);
        assert!(flow.speed > 90.0 && flow.alpha.abs() < *craft.spec.wing.stall && off_course(&s, DVec3::NEG_Z) < 3.0, "from pitch {pitch}: {flow:?}");
    }
}

#[test]
fn aircraft_rests_on_its_wheels() {
    let (craft, land) = (craft(), islands());
    let mut s = State::parked(&craft, &land.strips[0]);
    let start = s.position;
    let mut c = Controls { brake: true, ..Default::default() };
    fly_over(&land, &craft, &mut s, &mut c, 10.0, |_, _| {});
    assert!(s.crash.is_none() && s.on_wheels);
    assert!(s.position.distance(start) < 0.05, "moved by {:?}", s.position - start);
    assert!((s.attitude * DVec3::Y).angle_between(DVec3::Y).to_degrees() < 0.5);
}

#[test]
fn autopilot_steers_on_the_ground() {
    let (craft, land) = (craft(), islands());
    let mut s = State::parked(&craft, &land.strips[0]);
    let mut c = Controls { lever: 0.25, aim: Some(facing_vector(40.0, 0.0)), ..Default::default() };
    fly_over(&land, &craft,&mut s, &mut c, 14.0, |_, _| {});
    assert!(s.on_wheels && s.forward().with_y(0.0).angle_between(facing_vector(40.0, 0.0)).to_degrees() < 4.0, "{:?} {:?}", s.forward(), s.crash);
}

#[test]
fn takeoff_and_landing() {
    let (craft, land) = (craft(), islands());
    let strip = &land.strips[0];
    let elevation = strip.center.y;
    let mut s = State::parked(&craft, strip);
    let start = s.position.z;
    let mut c = Controls { lever: 1.1, flaps: true, aim: Some(facing_vector(0.0, 0.0)), ..Default::default() };
    let mut roll = None;
    fly_over(&land, &craft, &mut s, &mut c, 40.0, |s, c| {
        if s.velocity.length() > 72.0 {
            c.aim = Some(facing_vector(0.0, 9.0));
        }
        if !s.on_wheels && s.position.y > elevation + 12.0 {
            roll.get_or_insert(start - s.position.z);
            c.gear = false;
            c.flaps = false;
        }
    });
    assert!(s.crash.is_none(), "{:?} at {:?}", s.crash, s.position);
    let roll = roll.expect("never left the ground");
    assert!((250.0..1300.0).contains(&roll), "airborne after {roll:.0} m");
    assert!(s.gear == 0.0 && s.position.y > 600.0, "climbed to {:.0} m", s.position.y);

    // Final approach from 5 km out along a three degree glide path.
    let threshold = strip.half_length - 200.0;
    let speed = 75.0;
    let slope = 3f64.to_radians();
    let place = DVec3::new(40.0, elevation + 5000.0 * slope.tan(), threshold + 5000.0);
    let mut s = State::airborne(&craft, place, facing_vector(0.0, -3.0) * speed);
    s.fuel = craft.spec.mass.fuel / 4.0;
    (s.gear, s.flaps, s.power) = (1.0, 1.0, 0.4);
    let mut c = Controls { flaps: true, lever: 0.4, ..Default::default() };
    let mut touchdown = None;
    fly_over(&land, &craft, &mut s, &mut c, 120.0, |s, c| {
        let height = s.position.y - elevation - craft.spec.center.y;
        let before = s.position.z - threshold;
        if s.on_wheels || touchdown.is_some() {
            touchdown.get_or_insert((s.velocity.y, s.position));
            (c.lever, c.brake) = (0.0, true);
            c.aim = Some(facing_vector(0.0, 0.0));
        } else if height < 9.0 {
            c.lever = 0.15;
            c.aim = Some(facing_vector(0.0, -1.2));
        } else {
            c.lever = (0.35 + (speed - s.velocity.length()) * 0.08).clamp(0.05, 1.0);
            let wanted = before * slope.tan();
            c.aim = Some(DVec3::new((-s.position.x / 900.0).clamp(-0.2, 0.2), (-slope.tan() + (wanted - height) / 600.0).clamp(-0.15, 0.05), -1.0));
        }
    });
    let (sink, place) = touchdown.unwrap_or_else(|| panic!("never touched down: at {:?} with {:.0} m/s, {:?}", s.position, s.velocity.length(), s.crash));
    assert!(s.crash.is_none(), "{:?} after touching down with {sink:.1} m/s", s.crash);
    assert!(sink > -4.0 && strip.on_runway(place.x, place.z), "touched down with {sink:.1} m/s at {place:?}");
    assert!(s.velocity.length() < 0.5 && strip.on_runway(s.position.x, s.position.z), "ended at {:?} with {:.1} m/s", s.position, s.velocity.length());
}

#[test]
fn turning_around_stays_level() {
    let craft = craft();
    for heading in [100.0, 157.0, 179.0, -140.0] {
        let (mut s, mut c) = cruising(&craft, 4000.0, 240.0);
        (c.lever, c.aim) = (1.1, Some(facing_vector(heading, 0.0)));
        let (mut lowest, mut highest) = (s.position.y, s.position.y);
        fly(&craft, &mut s, &mut c, 25.0, |s, _| (lowest, highest) = (lowest.min(s.position.y), highest.max(s.position.y)));
        assert!(lowest > 3800.0 && highest < 4200.0, "heading {heading}: between {lowest:.0} and {highest:.0} m");
        assert!(off_course(&s, facing_vector(heading, 0.0)) < 1.0);
    }
}

#[test]
fn autopilot_rolls_upright_instead_of_pushing() {
    let craft = craft();
    for (bank, climb) in [(180.0, 0.0), (180.0, 8.0), (180.0, -8.0), (150.0, 3.0), (-120.0, 0.0), (100.0, -3.0), (-170.0, -15.0)] {
        let (mut s, mut c) = cruising(&craft, 3000.0, 260.0);
        s.attitude = DQuat::from_rotation_z(f64::to_radians(bank));
        let aim = facing_vector(2.0, climb);
        c.aim = Some(aim);
        // The load of the wing at the start is not the choice of the autopilot.
        fly(&craft, &mut s, &mut c, 0.5, |_, _| {});
        let mut lowest = f64::MAX;
        fly(&craft, &mut s, &mut c, 9.5, |s, _| {
            if (s.attitude * DVec3::Y).y < 0.0 {
                lowest = lowest.min(s.load.y);
            }
        });
        assert!(lowest > -0.3, "bank {bank} climb {climb}: {lowest:.1} g upside down");
        assert!((s.attitude * DVec3::Y).y > 0.9 && off_course(&s, aim) < 0.5, "bank {bank} climb {climb}: {:.1} degrees off", off_course(&s, aim));
    }
    // Upright aircraft still push into a gentle descent.
    let (mut s, mut c) = cruising(&craft, 3000.0, 260.0);
    c.aim = Some(facing_vector(0.0, -12.0));
    fly(&craft, &mut s, &mut c, 6.0, |s, _| assert!((s.attitude * DVec3::Y).y > 0.9));
    assert!(off_course(&s, facing_vector(0.0, -12.0)) < 0.5);
}

#[test]
fn belly_landing_is_survivable() {
    let (craft, land) = (craft(), islands());
    let place = land.strips[0].place(0.0, 900.0) + DVec3::Y * (craft.spec.center.y + 6.0);
    let mut s = State::airborne(&craft, place, facing_vector(0.0, -0.5) * 78.0);
    s.flaps = 1.0;
    let mut c = Controls { gear: false, flaps: true, aim: Some(facing_vector(0.0, -1.0)), ..Default::default() };
    fly_over(&land, &craft, &mut s, &mut c, 40.0, |_, _| {});
    assert!(s.crash.is_none() && s.velocity.length() < 1.0, "{:?} with {:.1} m/s", s.crash, s.velocity.length());
}

#[test]
fn crashes_are_recognized() {
    let (craft, islands) = (craft(), islands());
    let mut sea = State::airborne(&craft, DVec3::Y * 100.0, DVec3::new(0.0, -60.0, -150.0));
    fly(&craft, &mut sea, &mut Controls { pitch: Some(-0.3), ..Default::default() }, 5.0, |_, _| {});
    assert_eq!(sea.crash, Some(Crash::Water));
    let mut land = State::airborne(&craft, DVec3::new(0.0, 120.0, 0.0), DVec3::new(0.0, -60.0, -150.0));
    fly_over(&islands, &craft, &mut land,&mut Controls { pitch: Some(-0.3), gear: false, ..Default::default() }, 5.0, |_, _| {});
    assert_eq!(land.crash, Some(Crash::Ground));
}

#[test]
fn facing_points_the_nose() {
    for (heading, climb) in [(0.0, 0.0), (90.0, 20.0), (200.0, -45.0)] {
        let d = facing_vector(heading, climb);
        let q = facing(d);
        assert!((q * DVec3::NEG_Z).distance(d) < 1e-9 && (q * DVec3::X).y.abs() < 1e-9);
    }
}
