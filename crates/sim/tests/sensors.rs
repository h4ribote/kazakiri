//! What radars, jammers, warning receivers and datalinks tell the units.

mod range;

use kazakiri_data::map::Layer;
use kazakiri_data::quantity::{Duration, Length, Speed};
use kazakiri_data::unit::component::RadarRole;
use kazakiri_data::unit::{Class, Component, Motion};
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Contact, Event, Kinds, SideId, UnitId, World};
use range::*;

fn knows(w: &World, who: UnitId) -> bool {
    !w.known(who).is_empty()
}

/// Whether a station sees a hostile unit that flies toward it at a distance in km.
fn sees(station: &str, target: &str, distance: f64, height: f64) -> bool {
    let mut w = sea();
    let radar = add(&mut w, station, BLUE, at(0.0, 0.0, 25.0), DVec3::ZERO);
    add(&mut w, target, RED, at(0.0, distance, height), DVec3::Z * 250.0);
    run(&mut w, 0.2);
    knows(&w, radar)
}

/// Longest distance in km at which a station sees a unit that approaches at the same height.
fn level_reach(target: &str) -> f64 {
    reach(100.0, |d| {
        let mut w = sea();
        let radar = add(&mut w, "test:station", BLUE, at(0.0, 0.0, 3000.0), DVec3::ZERO);
        add(&mut w, target, RED, at(0.0, d, 3000.0), DVec3::Z * 250.0);
        run(&mut w, 0.2);
        knows(&w, radar)
    })
}

#[test]
fn one_square_metre_is_seen_at_the_stated_range() {
    let found = level_reach("test:echo");
    assert!((found - 40.0).abs() < 0.03, "{found:.2} km");
    // The range grows with the fourth root of the cross section, which is 4 m2 from the front.
    let found = level_reach("test:plane");
    assert!((found - 40.0 * 2f64.sqrt()).abs() < 0.03, "{found:.2} km");
}

#[test]
fn echo_depends_on_the_side_that_is_seen() {
    let reach_at = |angle: f64| {
        reach(120.0, |d| {
            let mut w = sea();
            let radar = add(&mut w, "test:station", BLUE, at(0.0, 0.0, 3000.0), DVec3::ZERO);
            let a = angle.to_radians();
            add(&mut w, "test:plane", RED, at(0.0, d, 3000.0), DVec3::new(a.sin(), 0.0, a.cos()) * 200.0);
            run(&mut w, 0.2);
            knows(&w, radar)
        })
    };
    for (angle, area) in [(0.0, 4f64), (90.0, 16.0), (180.0, 9.0), (45.0, 10.0), (135.0, 12.5)] {
        let (found, wanted) = (reach_at(angle), 40.0 * area.powf(0.25));
        assert!((found / wanted - 1.0).abs() < 0.002, "{angle} degrees: {found:.2} instead of {wanted:.2} km");
    }
}

#[test]
fn flying_low_hides_behind_the_horizon() {
    let high = reach(200.0, |d| sees("test:warship", "test:plane", d, 3000.0));
    let low = reach(200.0, |d| sees("test:warship", "test:plane", d, 50.0));
    let skimming = reach(200.0, |d| sees("test:warship", "test:plane", d, 5.0));
    println!("seen at {high:.1} km from 3000 m, {low:.1} km from 50 m, {skimming:.1} km from 5 m");
    // Antenna 45 m above the sea.
    let horizon = |h: f64| 4.12 * (45f64.sqrt() + h.sqrt());
    assert!((low - horizon(50.0)).abs() < 0.05 && (skimming - horizon(5.0)).abs() < 0.05);
    assert!(high > 1.4 * low && low > 1.5 * skimming);
}

#[test]
fn land_hides() {
    let visible = |height: f64| {
        let mut w = world("test:island", 1);
        let radar = add(&mut w, "test:station", BLUE, at(0.0, -8.0, 25.0), DVec3::ZERO);
        add(&mut w, "test:plane", RED, at(0.0, 8.0, height), DVec3::Z * 250.0);
        run(&mut w, 0.2);
        knows(&w, radar)
    };
    // The far edge of the hill of 600 m lies 6 km away, so that the line of sight clears it above 750 m or more.
    assert!(!visible(300.0) && !visible(700.0) && visible(1600.0));
    let mut beside = world("test:island", 1);
    let radar = add(&mut beside, "test:station", BLUE, at(6.0, -8.0, 25.0), DVec3::ZERO);
    add(&mut beside, "test:plane", RED, at(6.0, 8.0, 300.0), DVec3::Z * 250.0);
    run(&mut beside, 0.2);
    assert!(knows(&beside, radar));
}

#[test]
fn jamming_shortens_the_range_until_burn_through() {
    // The echo equals the noise of receiver and jammer: (40 / d)^4 * 4 = 1 + (400 / d)^2.
    let (mut near, mut far) = (0.1f64, 60.0f64);
    while far - near > 1e-6 {
        let d = (near + far) / 2.0;
        if (40.0 / d).powi(4) * 4.0 > 1.0 + (400.0 / d).powi(2) { near = d } else { far = d }
    }
    let (jamming, clean) = (level_reach("test:jamming"), level_reach("test:plane"));
    println!("clean {clean:.1} km, jamming {jamming:.2} km, calculated {near:.2} km");
    assert!((jamming - near).abs() < 0.03 && clean > 6.0 * jamming);
}

#[test]
fn a_jammer_covers_others_only_near_its_direction() {
    let escorted = |angle: f64| {
        reach(60.0, |d| {
            let mut w = sea();
            let radar = add(&mut w, "test:station", BLUE, at(0.0, 0.0, 1000.0), DVec3::ZERO);
            let a = angle.to_radians();
            add(&mut w, "test:jamming", RED, at(50.0 * a.sin(), 50.0 * a.cos(), 1000.0), DVec3::Z * 250.0);
            add(&mut w, "test:echo", RED, at(0.0, d, 1000.0), DVec3::Z * 250.0);
            run(&mut w, 0.2);
            w.known(radar).iter().any(|c| c.at(w.time()).x.abs() < 1000.0)
        })
    };
    let (behind, beside) = (escorted(0.0), escorted(20.0));
    // The noise from 50 km is 64 times that of the receiver within the beam, and a thousandth of it outside.
    assert!((behind - 40.0 / 65f64.powf(0.25)).abs() < 0.1, "{behind:.1} km");
    assert!((beside - 40.0 / 1.064f64.powf(0.25)).abs() < 0.1, "{beside:.1} km");
}

#[test]
fn slow_echoes_are_suppressed() {
    let seen = |station: &str, velocity: DVec3| {
        let mut w = sea();
        let radar = add(&mut w, station, BLUE, at(0.0, 0.0, 1000.0), DVec3::ZERO);
        add(&mut w, "test:echo", RED, at(0.0, 25.0, 1000.0), velocity);
        run(&mut w, 0.2);
        knows(&w, radar)
    };
    assert!(seen("test:station", DVec3::X * 250.0) && seen("test:strict_station", DVec3::Z * 250.0));
    assert!(!seen("test:strict_station", DVec3::X * 250.0) && !seen("test:strict_station", DVec3::ZERO));
}

#[test]
fn a_minimum_speed_of_zero_suppresses_nothing() {
    let contacts = |limit: Option<f64>| {
        let mut library = range().library.clone();
        let mut entry = library.units[&"test:station".into()].clone();
        let mut unit = (*entry.value).clone();
        let Component::Radar(radar) = &mut unit.components["radar"] else { panic!("not a radar") };
        radar.minimum_speed = limit.map(Speed);
        entry.value = unit.into();
        library.units.insert("test:limited".into(), entry);
        let mut w = World::new(&library, &Kinds::new(&library).unwrap(), &"test:sea".into(), 1).unwrap();
        let radar = add(&mut w, "test:limited", BLUE, at(0.0, 0.0, 1000.0), DVec3::ZERO);
        add(&mut w, "test:echo", RED, at(0.0, 25.0, 1000.0), DVec3::ZERO);
        run(&mut w, 0.2);
        w.known(radar).len()
    };
    assert_eq!((contacts(None), contacts(Some(0.0)), contacts(Some(50.0))), (1, 1, 0));
}

#[test]
fn a_decoy_looks_like_the_unit_that_released_it() {
    let mut library = range().library.clone();
    let mut entry = library.units[&"test:station".into()].clone();
    let mut unit = (*entry.value).clone();
    let Component::Radar(radar) = &mut unit.components["radar"] else { panic!("not a radar") };
    radar.detects = vec![Class::Missile, Class::Aircraft];
    entry.value = unit.into();
    library.units.insert("test:air_station".into(), entry);
    let kinds = Kinds::new(&library).unwrap();
    let classes = |station: &str, carrier: Option<&str>| {
        let mut w = World::new(&library, &kinds, &"test:sea".into(), 1).unwrap();
        let radar = add(&mut w, station, BLUE, at(0.0, 0.0, 100.0), DVec3::NEG_Z * 100.0);
        let (place, velocity) = (at(0.0, 7.0, 300.0), DVec3::Z * 200.0);
        match carrier {
            Some(kind) => {
                // Far beyond the horizon.
                let by = add(&mut w, kind, RED, at(0.0, 400.0, 4.0), DVec3::Z);
                w.release(&"std:chaff".into(), by, place, velocity, None).unwrap();
            }
            None => _ = add(&mut w, "std:chaff", RED, place, velocity),
        }
        // Longer than one turn of the slowest antenna.
        run(&mut w, 3.5);
        w.known(radar).iter().map(|c| c.class).collect::<Vec<Class>>()
    };
    for station in ["test:station", "std:interceptor"] {
        assert_eq!([classes(station, Some("test:plane")), classes(station, Some("test:ferry"))], [[Class::Aircraft], [Class::Ship]], "{station}");
    }
    // A radar against ships leaves out aircraft, and with them what they release, while one against flying targets always sees something in the air.
    assert_eq!([classes("std:freighter", Some("test:plane")), classes("std:freighter", Some("test:ferry"))], [vec![], vec![Class::Ship]]);
    assert_eq!([classes("test:air_station", Some("test:plane")), classes("test:air_station", Some("test:ferry"))], [[Class::Aircraft], [Class::Missile]]);
    assert_eq!([classes("test:station", None), classes("std:interceptor", None)], [[Class::Aircraft], [Class::Ship]], "without a carrier it looks like what the radar searches first");
}

#[test]
fn mountains_of_any_height_hide() {
    for (peak, height) in [(2400.0, 1500.0), (4000.0, 1500.0), (4000.0, 3000.0), (4000.0, 4500.0)] {
        let mut library = range().library.clone();
        let mut map = library.maps[&"test:island".into()].clone();
        let mut value = (*map.value).clone();
        let Layer::Plateau { height: top, .. } = &mut value.layers["hill"] else { panic!("not a plateau") };
        *top = Length(peak);
        map.value = value.into();
        library.maps.insert("test:island".into(), map);
        let mut w = World::new(&library, &Kinds::new(&library).unwrap(), &"test:island".into(), 1).unwrap();
        let radar = add(&mut w, "test:station", BLUE, at(0.0, -8.0, height), DVec3::ZERO);
        add(&mut w, "test:plane", RED, at(0.0, 8.0, height), DVec3::Z * 250.0);
        run(&mut w, 0.2);
        assert_eq!(knows(&w, radar), height > peak, "a mountain of {peak} m between two units at {height} m");
    }
}

#[test]
fn a_sector_limits_the_view() {
    let seen = |east: f64, north: f64, height: f64| {
        let mut w = sea();
        let radar = add(&mut w, "test:narrow_station", BLUE, at(0.0, 0.0, 100.0), DVec3::ZERO);
        add(&mut w, "test:echo", RED, at(east, north, height), DVec3::Z * 250.0);
        run(&mut w, 0.2);
        knows(&w, radar)
    };
    // Unturned stations look north.
    assert!(seen(0.0, 20.0, 1000.0) && seen(9.0, 17.0, 1000.0) && seen(-9.0, 17.0, 1000.0));
    assert!(!seen(12.0, 17.0, 1000.0) && !seen(-12.0, 17.0, 1000.0) && !seen(0.0, -20.0, 1000.0));
    assert!(!seen(0.0, 20.0, 50.0) && !seen(0.0, 20.0, 9000.0));
}

#[test]
fn a_radar_is_heard_before_it_sees() {
    let mut w = sea();
    add(&mut w, "test:station", RED, at(0.0, 0.0, 25.0), DVec3::ZERO);
    let plane = add(&mut w, "test:plane", BLUE, at(0.0, 130.0, 6000.0), DVec3::Z * 500.0);
    let (mut heard, mut seen) = (None, None);
    while seen.is_none() {
        run_turning(&mut w, plane, 0.0, 0.25);
        let distance = w.get(plane).unwrap().position.length() / 1000.0;
        if let Some(t) = w.threats(plane).first() {
            heard.get_or_insert(distance);
            assert!(t.direction.dot(DVec3::Z) > 0.99 && t.role == RadarRole::Search && t.band == "X");
        }
        if !w.picture(SideId(1)).contacts.is_empty() {
            seen = Some(distance);
        }
    }
    let (heard, seen) = (heard.unwrap(), seen.unwrap());
    println!("heard at {heard:.1} km, seen at {seen:.1} km");
    // Three times the range of 40 km, against the range for 4 m2.
    assert!((heard - 120.0).abs() < 1.0 && (seen - 56.6).abs() < 1.0);
}

#[test]
fn warnings_need_a_radar_of_the_enemy_that_is_on_and_above_the_horizon() {
    let heard = |side, height: f64, switch: bool| {
        let mut w = sea();
        let station = add(&mut w, "test:station", side, at(0.0, 0.0, 25.0), DVec3::ZERO);
        let plane = add(&mut w, "test:plane", BLUE, at(0.0, 60.0, height), DVec3::X * 250.0);
        let order = kazakiri_sim::Order::Switch("radar".into(), switch);
        w.step(&[kazakiri_sim::Command { unit: station, order }]);
        run(&mut w, 0.5);
        !w.threats(plane).is_empty()
    };
    assert!(heard(RED, 5000.0, true));
    assert!(!heard(RED, 50.0, true) && !heard(RED, 5000.0, false) && !heard(BLUE, 5000.0, true) && !heard(None, 5000.0, true));
}

fn only(w: &World, who: UnitId) -> Contact {
    let known = w.known(who);
    assert_eq!(known.len(), 1);
    known[0].clone()
}

#[test]
fn contacts_follow_a_turning_target_and_fade() {
    let mut w = sea();
    let radar = add(&mut w, "test:station", BLUE, at(0.0, 0.0, 25.0), DVec3::ZERO);
    let plane = add(&mut w, "test:plane", RED, at(0.0, 20.0, 3000.0), DVec3::X * 250.0);
    let check = |w: &World, most: f64| {
        let (c, u) = (only(w, radar), w.get(plane).unwrap());
        let (miss, slip) = (c.at(w.time()).distance(u.position), c.velocity.distance(u.velocity));
        assert!(miss < most && slip < most, "{miss:.0} m and {slip:.0} m/s off");
        c.id
    };
    run_turning(&mut w, plane, 0.0, 8.0);
    let id = check(&w, 60.0);
    for _ in 0..30 {
        run_turning(&mut w, plane, 40.0, 1.0);
        assert_eq!(check(&w, 150.0), id);
    }
    run_turning(&mut w, plane, 0.0, 8.0);
    assert_eq!(check(&w, 60.0), id);

    // Out of sight the contact stays for a while and moves on, then disappears, and a later detection gets a new number.
    let velocity = w.get(plane).unwrap().velocity;
    w.put(plane, at(0.0, 200.0, 10.0), velocity);
    run_turning(&mut w, plane, 0.0, 4.0);
    assert_eq!(only(&w, radar).id, id);
    run_turning(&mut w, plane, 0.0, 4.0);
    assert!(w.known(radar).is_empty() && w.picture(SideId(0)).contacts.is_empty());
    w.put(plane, at(0.0, 20.0, 3000.0), velocity);
    run_turning(&mut w, plane, 0.0, 1.0);
    assert_ne!(only(&w, radar).id, id);
}

#[test]
fn slow_targets_are_remembered_for_longer() {
    for (kind, seconds) in [("test:plane", 6.0), ("test:ferry", 30.0), ("std:truck", 60.0), ("test:listener", 600.0)] {
        let mut w = sea();
        let radar = add(&mut w, "test:station", BLUE, at(0.0, 0.0, 25.0), DVec3::ZERO);
        let target = add(&mut w, kind, RED, at(0.0, 5.0, 10.0), DVec3::ZERO);
        let id = {
            run(&mut w, 2.0);
            only(&w, radar).id
        };
        w.put(target, at(0.0, 200.0, 5.0), DVec3::ZERO);
        run(&mut w, seconds - 1.0);
        assert_eq!(only(&w, radar).id, id, "{kind}");
        run(&mut w, 2.0);
        assert!(w.known(radar).is_empty() && w.picture(SideId(0)).contacts.is_empty(), "{kind}");
    }
}

#[test]
fn contacts_on_the_surface_come_to_rest_when_nobody_measures_them() {
    // Way of a contact and its speed in every half second after the last measurement.
    let after_the_last = |kind: &str, height: f64, speed: f64| {
        let mut w = sea();
        let radar = add(&mut w, "test:station", BLUE, at(0.0, 0.0, 25.0), DVec3::ZERO);
        let target = add(&mut w, kind, RED, at(0.0, 9.0, height), DVec3::NEG_Z * speed);
        run_turning(&mut w, target, 0.0, 8.0);
        let velocity = w.get(target).unwrap().velocity;
        w.put(target, at(0.0, 200.0, 5.0), velocity);
        let mut before = only(&w, radar).at(w.time());
        let mut half_second = |_| {
            run_turning(&mut w, target, 0.0, 0.5);
            let c = only(&w, radar);
            let now = c.at(w.time());
            (std::mem::replace(&mut before, now).distance(now) / 0.5, c.velocity_at(w.time()).length())
        };
        (0..10).map(&mut half_second).collect::<Vec<(f64, f64)>>()
    };
    let ways = after_the_last("test:ferry", 5.0, 25.0);
    assert!((ways[0].0 - 25.0).abs() < 4.0 && (ways[0].1 - 25.0).abs() < 4.0, "{ways:?}");
    assert!(ways[9].0 < 6.0 && ways[9].1 < 4.0, "{ways:?}");
    // The place moves with the stated speed, which never rises.
    assert!(ways.windows(2).all(|w| w[1].0 >= w[1].1 - 1e-6 && w[1].0 <= w[0].1 + 1e-6), "{ways:?}");
    let ways = after_the_last("test:plane", 3000.0, 250.0);
    assert!(ways.iter().all(|w| (w.0 - 250.0).abs() < 20.0 && (w.1 - 250.0).abs() < 20.0), "nothing stops in the air: {ways:?}");
}

#[test]
fn detections_are_shared_only_within_the_net() {
    let mut w = sea();
    let radar = add(&mut w, "test:station", BLUE, at(0.0, 0.0, 100.0), DVec3::ZERO);
    let member = add(&mut w, "test:listener", BLUE, at(30.0, 0.0, 100.0), DVec3::ZERO);
    let distant = add(&mut w, "test:listener", BLUE, at(-60.0, 0.0, 2000.0), DVec3::ZERO);
    let hidden = add(&mut w, "test:listener", BLUE, at(0.0, -45.0, 0.5), DVec3::ZERO);
    let stranger = add(&mut w, "test:stranger", BLUE, at(1.0, 0.0, 100.0), DVec3::ZERO);
    let enemy = add(&mut w, "test:listener", RED, at(2.0, 0.0, 100.0), DVec3::ZERO);
    let plane = add(&mut w, "test:plane", RED, at(0.0, 30.0, 3000.0), DVec3::Z * 250.0);
    run(&mut w, 1.0);
    let seen = |who: UnitId| w.known(who).iter().any(|c| c.class == Class::Aircraft);
    assert!(seen(radar) && seen(member));
    assert!(!seen(distant), "beyond the range of the link");
    assert!(!seen(hidden), "behind the horizon");
    assert!(!seen(stranger) && !seen(enemy) && !seen(plane));
    let of = |who: UnitId| w.known(who).iter().find(|c| c.class == Class::Aircraft).unwrap().id;
    assert_eq!(of(radar), of(member));
    assert!(w.picture(SideId(0)).get(of(radar)).is_some() && w.picture(SideId(1)).contacts.is_empty());
}

#[test]
fn reports_arrive_after_the_delay() {
    let mut w = sea();
    let radar = add(&mut w, "test:slow_station", BLUE, at(0.0, 0.0, 100.0), DVec3::ZERO);
    let member = add(&mut w, "test:listener", BLUE, at(10.0, 0.0, 100.0), DVec3::ZERO);
    let plane = add(&mut w, "test:plane", RED, at(0.0, 30.0, 3000.0), DVec3::X * 250.0);
    run_turning(&mut w, plane, 0.0, 1.8);
    assert!(knows(&w, radar) && !knows(&w, member));
    run_turning(&mut w, plane, 0.0, 6.0);
    let (own, told) = (only(&w, radar), only(&w, member));
    assert!((own.seen - told.seen - 2.0).abs() < 0.6, "{} and {}", own.seen, told.seen);
    assert!(told.at(w.time()).distance(w.get(plane).unwrap().position) < 200.0);
}

#[test]
fn late_reports_stay_useful() {
    let mut library = range().library.clone();
    let mut entry = library.units[&"test:slow_station".into()].clone();
    let mut unit = (*entry.value).clone();
    let Component::Datalink(link) = &mut unit.components["link"] else { panic!("not a datalink") };
    link.delay = Duration(8.0);
    entry.value = unit.into();
    library.units.insert("test:late_station".into(), entry);
    let mut w = World::new(&library, &Kinds::new(&library).unwrap(), &"test:sea".into(), 1).unwrap();
    add(&mut w, "test:late_station", BLUE, at(0.0, 0.0, 100.0), DVec3::ZERO);
    let member = add(&mut w, "test:listener", BLUE, at(10.0, 0.0, 100.0), DVec3::ZERO);
    add(&mut w, "test:plane", RED, at(0.0, 30.0, 3000.0), DVec3::ZERO);
    run(&mut w, 7.8);
    assert!(!knows(&w, member));
    run(&mut w, 0.4);
    let missing = (0..100).filter(|_| {
        run(&mut w, 0.1);
        !knows(&w, member)
    });
    assert_eq!(missing.count(), 0, "tenths of a second without the contact");
}

#[test]
fn ground_units_without_mounts_hear_each_other_over_gentle_land() {
    let mut library = range().library.clone();
    let hill = library.maps[&"test:hill".into()].clone();
    library.maps.insert("test:island".into(), hill);
    for (name, height) in [("test:tall", 5.0), ("test:flat", 0.0)] {
        for kind in ["station", "listener"] {
            let mut entry = library.units[&format!("test:{kind}").as_str().into()].clone();
            let mut unit = (*entry.value).clone();
            let Motion::Fixed(motion) = &mut unit.motion else { panic!("moves") };
            motion.height = Length(height);
            entry.value = unit.into();
            library.units.insert(format!("{name}_{kind}").as_str().into(), entry);
        }
    }
    let hears = |name: &str| {
        let mut w = World::new(&library, &Kinds::new(&library).unwrap(), &"test:island".into(), 1).unwrap();
        // On both sides of the rounded edge of a hill.
        let ground = |east: f64| at(east, 0.0, w.terrain.surface(east * 1000.0, 0.0));
        let (a, b) = (ground(0.8), ground(1.2));
        add(&mut w, &format!("{name}_station"), BLUE, a, DVec3::ZERO);
        let member = add(&mut w, &format!("{name}_listener"), BLUE, b, DVec3::ZERO);
        add(&mut w, "test:plane", RED, at(0.0, 9.0, 3000.0), DVec3::Z * 100.0);
        run(&mut w, 1.0);
        knows(&w, member)
    };
    assert_eq!((hears("test:tall"), hears("test:flat")), (true, false));
    let default: Motion = toml::from_str("type = 'fixed'").unwrap();
    assert!(matches!(default, Motion::Fixed(f) if *f.height == 5.0));
}

#[test]
fn only_hostile_units_are_announced_as_such() {
    let mut w = sea();
    let radar = add(&mut w, "test:station", BLUE, at(0.0, 0.0, 100.0), DVec3::ZERO);
    add(&mut w, "test:plane", BLUE, at(3.0, 20.0, 3000.0), DVec3::Z * 250.0);
    add(&mut w, "test:ferry", None, at(5.0, 10.0, 5.0), DVec3::Z * 8.0);
    add(&mut w, "test:plane", Some(SideId(2)), at(-5.0, 20.0, 3000.0), DVec3::Z * 250.0);
    add(&mut w, "test:plane", RED, at(0.0, 20.0, 3000.0), DVec3::Z * 250.0);
    let events = run(&mut w, 2.0);
    let hostile: Vec<bool> = w.known(radar).iter().map(|c| c.hostile).collect();
    assert_eq!(hostile, [false, false, true], "the friendly plane must not appear");
    let detected: Vec<_> = events.iter().filter_map(|e| if let Event::Detected { side, contact } = e { Some((*side, *contact)) } else { None }).collect();
    assert_eq!(detected, [(SideId(0), w.known(radar)[2].id)]);
}

#[test]
fn antennas_rotate_and_point() {
    let mut w = sea();
    let ship = add(&mut w, "test:director", BLUE, at(0.0, 0.0, 3.0), DVec3::ZERO);
    let plane = add(&mut w, "test:plane", RED, at(20.0, 0.0, 2000.0), DVec3::NEG_X * 200.0);
    let dish = |w: &World| (w.get(ship).unwrap().input("dish.azimuth").unwrap().to_degrees(), w.get(ship).unwrap().input("dish.elevation").unwrap().to_degrees());
    run(&mut w, 1.5);
    let (azimuth, _) = dish(&w);
    assert!((azimuth - 45.0).abs() < 2.5, "turned by {azimuth:.1} degrees at 30 degrees per second");
    assert!(w.threats(plane).iter().all(|t| t.role != RadarRole::Fire), "the beam points elsewhere");
    run(&mut w, 3.0);
    let (azimuth, elevation) = dish(&w);
    assert!((azimuth - 90.0).abs() < 1.0 && (elevation - 5.7).abs() < 0.5, "{azimuth:.1} {elevation:.1}");
    let scan = w.get(ship).unwrap().input("search.scan").unwrap();
    assert!((scan - 4.5 / 2.0).abs() < 0.05, "{scan:.2} turns with one every two seconds");
}

#[test]
fn equal_seeds_give_equal_worlds() {
    let trace = |seed: u64| {
        let mut w = world("test:sea", seed);
        let radar = add(&mut w, "test:station", BLUE, at(0.0, 0.0, 25.0), DVec3::ZERO);
        let plane = add(&mut w, "test:jamming", RED, at(0.0, 7.0, 3000.0), DVec3::X * 250.0);
        let mut all = vec![];
        for _ in 0..20 {
            run_turning(&mut w, plane, 30.0, 0.5);
            all.extend(w.known(radar).iter().flat_map(|c| [c.position, c.velocity]).flat_map(|v| v.to_array()).map(f64::to_bits));
        }
        all
    };
    assert!(!trace(3).is_empty() && trace(3) == trace(3) && trace(3) != trace(4));
}
