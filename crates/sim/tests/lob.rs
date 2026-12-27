//! Fire in a high arc at places and contacts behind land.

mod land;
mod support;

use kazakiri_data::Library;
use kazakiri_data::unit::Component;
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::{Command, Drive, Event, Order, UnitId, World};
use land::land_library;
use support::*;

/// Wide land with a ridge 300 m high two kilometres north of the howitzer, a high plain far to the north and a low one in the east.
const LAND: &str = "name = 'Land'\nsize = '80km'\nground = { tree_line = '-1km' }
layers.land = { type = 'plateau', at = [0, 0], radius = '34km', height = '350m', blend = '2km' }
layers.low = { type = 'plateau', at = [15000, 0], radius = '7km', height = '50m', blend = '3km' }
layers.high = { type = 'plateau', at = [0, 22000], radius = '6km', height = '650m', blend = '3km' }
layers.bump = { type = 'plateau', at = [400, 0], radius = '40m', height = '430m', blend = '150m' }
layers.a = { type = 'plateau', at = [-900, 2000], radius = '150m', height = '650m', blend = '500m' }
layers.b = { type = 'plateau', at = [-300, 2000], radius = '150m', height = '650m', blend = '500m' }
layers.c = { type = 'plateau', at = [300, 2000], radius = '150m', height = '650m', blend = '500m' }
layers.d = { type = 'plateau', at = [900, 2000], radius = '150m', height = '650m', blend = '500m' }";

/// The standard pack with that land and a howitzer that fires without setting up, whose arc has the given scatter and error.
fn arsenal(scatter: f64, error: f64) -> Library {
    let mut library = land_library();
    add_map(&mut library, "test:wide", LAND);
    let mut entry = library.units[&"std:howitzer".into()].clone();
    let mut unit = (*entry.value).clone();
    unit.setup = None;
    let Component::Launcher(gun) = &mut unit.components["gun"] else { panic!("the gun is no launcher") };
    let lob = gun.lob.as_mut().unwrap();
    (lob.scatter, lob.error) = (scatter, error);
    gun.spread.0 = 0.0;
    entry.value = unit.into();
    library.units.insert("test:howitzer".into(), entry);
    library
}

fn field(scatter: f64, error: f64, others: &str, seed: u64) -> (World, UnitId) {
    let text = format!("[units.howitzer]\nunit = 'test:howitzer'\nside = 'blue'\nstart = {{ at = [0, 0] }}\n{others}");
    let w = try_world(arsenal(scatter, error), "test:wide", &text, seed).unwrap();
    let own = id(&w, "howitzer");
    (w, own)
}

fn unit(name: &str, unit: &str, side: &str, at: [f64; 2]) -> String {
    format!("[units.{name}]\nunit = '{unit}'\nside = '{side}'\nstart = {{ at = [{}, {}] }}\n", at[0], at[1])
}

fn order(w: &mut World, unit: UnitId, orders: &[Order]) -> Vec<Event> {
    let commands: Vec<Command> = orders.iter().map(|o| Command { unit, order: o.clone() }).collect();
    w.step(&commands);
    w.events().to_vec()
}

/// Lets a human take the howitzer, who fires as often as possible while time passes. Returns the places and times of the explosions.
fn fire(w: &mut World, own: UnitId, seconds: f64, shots: usize) -> Vec<(DVec3, f64)> {
    let gun = part(w, own, "gun");
    let (mut fired, mut found) = (0, vec![]);
    let end = w.time() + seconds;
    while w.time() < end {
        let ready = fired < shots && w.can_launch(own, gun).is_ok();
        fired += usize::from(ready);
        let orders: Vec<Order> = ready.then(|| Order::Launch("gun".into())).into_iter().collect();
        let events = order(w, own, &orders);
        found.extend(events.iter().filter_map(|e| if let Event::Exploded { at, .. } = e { Some((*at, w.time())) } else { None }));
    }
    found
}

fn spot(w: &World, east: f64, north: f64) -> (Order, DVec3) {
    (Order::Spot(Some(DVec2::new(east, -north))), DVec3::new(east, w.terrain.surface(east, -north), -north))
}

fn take(w: &mut World, own: UnitId) {
    order(w, own, &[Order::Drive(Drive { brake: true, ..Drive::default() })]);
}

fn flat(way: DVec3) -> f64 {
    way.with_y(0.0).length()
}

#[test]
fn shells_come_down_on_places_behind_a_ridge_uphill_and_downhill() {
    for (east, north, rise) in [(0.0, 5000.0, 0.0), (0.0, 10_000.0, 0.0), (0.0, 20_000.0, 300.0), (0.0, 24_000.0 - 50.0, 300.0), (15_000.0, 0.0, -300.0), (-1400.0, 0.0, 0.0)] {
        let (mut w, own) = field(0.0, 0.0, "", 1);
        let gun = part(&w, own, "gun");
        take(&mut w, own);
        let (choose, place) = spot(&w, east, north);
        assert!((place.y - 350.0 - rise).abs() < 5.0, "the land lies at {}", place.y);
        order(&mut w, own, &[choose]);
        run(&mut w, 14.0, |_| {});
        let lay = w.lay(own, gun).unwrap();
        let arc = lay.arc.expect("a high arc");
        assert!(lay.settled && !lay.blocked && arc.radius == 0.0);
        let before = w.time();
        let impacts = fire(&mut w, own, arc.time + 3.0, 1);
        assert_eq!(impacts.len(), 1, "one shell at [{east}, {north}]");
        let (at, time) = impacts[0];
        assert!(flat(at - place) < 8.0, "misses [{east}, {north}] by {:.1} m", flat(at - place));
        assert!((time - before - arc.time).abs() < 0.5, "it flies {:.1} s instead of {:.1} s", time - before, arc.time);
    }
}

#[test]
fn a_cannon_with_an_arc_fires_flat_at_what_is_near_and_refuses_what_is_too_far() {
    let (mut w, own) = field(0.0, 0.0, "", 1);
    let gun = part(&w, own, "gun");
    take(&mut w, own);
    assert_eq!(w.can_launch(own, gun), Err(Refusal::NoTarget));
    let (choose, place) = spot(&w, -600.0, 0.0);
    order(&mut w, own, &[choose]);
    run(&mut w, 14.0, |_| {});
    assert!(w.lay(own, gun).unwrap().arc.is_none());
    let (at, time) = fire(&mut w, own, 4.0, 1)[0];
    assert!(flat(at - place) < 30.0 && time < w.time() - 2.0, "{at} instead of {place}");
    run(&mut w, 12.0, |_| {});
    for (north, reason) in [(-24_500.0, Refusal::TooFar), (-100.0, Refusal::TooClose)] {
        let (choose, _) = spot(&w, 0.0, north);
        order(&mut w, own, &[choose]);
        assert_eq!(w.can_launch(own, gun), Err(reason));
    }
    order(&mut w, own, &[Order::Spot(None)]);
    assert_eq!(w.can_launch(own, gun), Err(Refusal::NoTarget));
}

/// Root of the mean square of the distances of shots from their common middle.
fn pattern(shots: &[DVec3]) -> f64 {
    let middle = shots.iter().sum::<DVec3>() / shots.len() as f64;
    (shots.iter().map(|s| flat(*s - middle).powi(2)).sum::<f64>() / shots.len() as f64).sqrt()
}

#[test]
fn scatter_grows_with_the_distance() {
    let spread = |north: f64| {
        let (mut w, own) = field(0.004, 0.0, "", 3);
        take(&mut w, own);
        let (choose, _) = spot(&w, 0.0, north);
        order(&mut w, own, &[choose]);
        let shots: Vec<DVec3> = fire(&mut w, own, 460.0, 30).iter().map(|(at, _)| *at).collect();
        assert_eq!(shots.len(), 30);
        pattern(&shots) / north
    };
    // Both directions together scatter more than one by the root of two.
    for share in [spread(6000.0), spread(12_000.0)] {
        assert!((share / (0.004 * 2.0f64.sqrt()) - 1.0).abs() < 0.3, "{share}");
    }
}

#[test]
fn an_observed_impact_halves_the_error() {
    let watcher = unit("scout", "std:tank", "blue", [-10_000.0, 1500.0]);
    let blind = unit("scout", "std:tank", "blue", [-10_000.0, 9000.0]);
    let place = |w: &World| spot(w, -10_000.0, 0.0);
    let error = |others: &str| {
        let (mut w, own) = field(0.0, 0.02, others, 5);
        let gun = part(&w, own, "gun");
        take(&mut w, own);
        let (choose, at) = place(&w);
        order(&mut w, own, &[choose]);
        // Each shot waits for the impact of the one before.
        let misses: Vec<DVec3> = (0..4)
            .map(|_| {
                run(&mut w, 14.0, |_| {});
                fire(&mut w, own, 60.0, 1)[0].0 - at
            })
            .collect();
        (misses, w.lay(own, gun).unwrap().arc.unwrap().radius)
    };
    let (misses, radius) = error(&watcher);
    assert!(flat(misses[0]) > 60.0, "the first shot misses by {:.0} m", flat(misses[0]));
    for pair in misses.windows(2) {
        assert!((flat(pair[1] - pair[0] / 2.0)) < 10.0, "{misses:?}");
    }
    assert!((radius - 0.02 * 10_000.0 / 16.0).abs() < 1.0, "{radius}");
    // A radar that traces shells hears where the own ones come down, although nobody sees the place.
    let (_, radius) = error(&unit("scout", "std:counter_radar", "blue", [300.0, 200.0]));
    assert!((radius - 0.02 * 10_000.0 / 16.0).abs() < 1.0, "{radius}");
    let (misses, radius) = error(&blind);
    assert!(misses.iter().all(|m| flat(*m - misses[0]) < 5.0) && (radius - 200.0).abs() < 1.0, "nobody sees where they fall: {misses:?}, {radius}");
    // Another place has an error of its own.
    let (mut w, own) = field(0.0, 0.02, &watcher, 5);
    let gun = part(&w, own, "gun");
    take(&mut w, own);
    let radius = |w: &mut World, west: f64| {
        let (choose, _) = spot(w, -west, 0.0);
        order(w, own, &[choose]);
        w.lay(own, gun).unwrap().arc.unwrap().radius / west
    };
    radius(&mut w, 10_000.0);
    fire(&mut w, own, 80.0, 1);
    let after = [10_000.0, 10_050.0, 10_500.0].map(|west| radius(&mut w, west));
    assert!((after[0] - 0.01).abs() < 1e-4 && (after[1] - 0.01).abs() < 1e-4 && (after[2] - 0.02).abs() < 1e-4, "{after:?}");
}

#[test]
fn a_contact_that_fades_leaves_its_place() {
    let (mut w, own) = field(0.0, 0.0, &unit("foe", "test:tank", "red", [0.0, 8000.0]), 1);
    let (blue, foe) = (w.side("blue").unwrap(), id(&w, "foe"));
    take(&mut w, own);
    let contact = w.observe(blue, foe);
    order(&mut w, own, &[Order::Target(contact)]);
    let place = w.get(foe).unwrap().position;
    run(&mut w, 55.0, |_| {});
    assert!(w.get(own).unwrap().target == contact && w.get(own).unwrap().spot.is_none(), "a vehicle is remembered");
    run(&mut w, 7.0, |_| {});
    let u = w.get(own).unwrap();
    assert!(w.known(own).is_empty() && u.target.is_none() && flat(u.spot.expect("a place") - place) < 1.0);
    let impacts = fire(&mut w, own, 60.0, 1);
    assert!(flat(impacts[0].0 - place) < 8.0 && !w.get(foe).is_some_and(|u| u.health == 100.0));
    // A new contact replaces the place, and the place a contact.
    let contact = w.observe(blue, foe);
    order(&mut w, own, &[Order::Target(contact)]);
    assert!(w.get(own).unwrap().spot.is_none());
    let (choose, _) = spot(&w, 0.0, 9000.0);
    order(&mut w, own, &[choose]);
    assert!(w.get(own).unwrap().target.is_none());
}

/// Shells that a howitzer without a human fires at a vehicle while others report it all the time.
fn automatic(foe: &str, friend: [f64; 2], act: impl Fn(&mut World)) -> usize {
    let others = format!("{foe}{}", unit("friend", "test:tank", "blue", friend));
    let (mut w, own) = field(0.0, 0.0, &others, 1);
    let events = run(&mut w, 40.0, |w| {
        act(w);
        show_all(w, "blue");
    });
    events.iter().filter(|(_, e)| matches!(e, Event::Launched { by, .. } if *by == own)).count()
}

#[test]
fn automatic_fire_in_an_arc_waits_for_targets_at_rest_away_from_friends() {
    let foe = unit("foe", "test:strong_tank", "red", [0.0, 9000.0]);
    assert!(automatic(&foe, [500.0, 9000.0], |_| {}) >= 2);
    assert_eq!(automatic(&foe, [150.0, 9000.0], |_| {}), 0, "a friend is too near");
    let drives = |w: &mut World| {
        let foe = id(w, "foe");
        put(w, foe, w.get(foe).unwrap().position, DVec3::X * 8.0);
    };
    assert_eq!(automatic(&foe, [500.0, 9000.0], drives), 0, "it would be gone when the shell arrives");
}

/// The standard rocket launcher with a scatter, taken by a human.
fn rockets(scatter: f64, others: &str, seed: u64) -> (World, UnitId) {
    let mut library = arsenal(0.0, 0.0);
    let mut entry = library.units[&"std:rocket_launcher".into()].clone();
    let mut unit = (*entry.value).clone();
    let Component::Launcher(launcher) = &mut unit.components["launcher"] else { panic!("no launcher") };
    launcher.lob.as_mut().unwrap().scatter = scatter;
    entry.value = unit.into();
    library.units.insert("test:rockets".into(), entry);
    let w = try_world(library, "test:wide", &format!("[units.rockets]\nunit = 'test:rockets'\nside = 'blue'\nstart = {{ at = [0, 0] }}\n{others}"), seed).unwrap();
    let own = id(&w, "rockets");
    (w, own)
}

/// Fires a number of rockets as quickly as possible. Returns their impacts and the time between the first and the last launch.
fn volley(w: &mut World, own: UnitId, count: usize) -> (Vec<DVec3>, f64) {
    let launcher = part(w, own, "launcher");
    let (mut impacts, mut launches, end) = (vec![], vec![], w.time() + 150.0);
    while w.time() < end && impacts.len() < count {
        let ready = launches.len() < count && w.can_launch(own, launcher).is_ok();
        let orders: Vec<Order> = ready.then(|| Order::Launch("launcher".into())).into_iter().collect();
        for e in order(w, own, &orders) {
            match e {
                Event::Exploded { at, .. } => impacts.push(at),
                Event::Launched { .. } => launches.push(w.time()),
                _ => {}
            }
        }
    }
    (impacts, launches.last().unwrap() - launches[0])
}

#[test]
fn rockets_come_down_on_places_and_need_their_distance() {
    for (east, north) in [(0.0, 6000.0), (0.0, 20_000.0), (15_000.0, 0.0), (0.0, 25_900.0)] {
        let (mut w, own) = rockets(0.0, "", 1);
        let launcher = part(&w, own, "launcher");
        take(&mut w, own);
        let (choose, place) = spot(&w, east, north);
        order(&mut w, own, &[choose]);
        run(&mut w, 25.0, |_| {});
        let arc = w.lay(own, launcher).unwrap().arc.expect("a high arc");
        let before = w.time();
        let (impacts, _) = volley(&mut w, own, 1);
        assert!(flat(impacts[0] - place) < 25.0, "misses [{east}, {north}] by {:.1} m", flat(impacts[0] - place));
        assert!((w.time() - before - arc.time).abs() < 1.0, "{} instead of {}", w.time() - before, arc.time);
    }
    let (mut w, own) = rockets(0.0, "", 1);
    let launcher = part(&w, own, "launcher");
    take(&mut w, own);
    for (north, reason) in [(4500.0, Refusal::TooClose), (26_100.0, Refusal::TooFar)] {
        let (choose, _) = spot(&w, 0.0, north);
        order(&mut w, own, &[choose]);
        assert_eq!(w.can_launch(own, launcher), Err(reason));
    }
}

#[test]
fn a_volley_of_rockets_covers_an_area_within_seconds() {
    let (mut w, own) = rockets(0.01, "", 2);
    take(&mut w, own);
    let (choose, place) = spot(&w, 0.0, 12_000.0);
    order(&mut w, own, &[choose]);
    run(&mut w, 25.0, |_| {});
    let (impacts, time) = volley(&mut w, own, 32);
    assert!(impacts.len() == 32 && time < 21.0, "{} rockets in {time:.0} s", impacts.len());
    let share = pattern(&impacts) / 12_000.0 / 2.0f64.sqrt();
    assert!((0.007..0.013).contains(&share), "{share}");
    let middle = impacts.iter().sum::<DVec3>() / 32.0;
    assert!(flat(middle - place) < 70.0);
}

#[test]
fn an_automatic_volley_goes_on_when_the_scout_looks_away() {
    let foe = unit("foe", "test:strong_tank", "red", [0.0, 9000.0]);
    let (mut w, own) = rockets(0.01, &foe, 1);
    let (blue, foe) = (w.side("blue").unwrap(), id(&w, "foe"));
    w.observe(blue, foe);
    run(&mut w, 55.0, |_| {});
    assert_eq!(w.get(own).unwrap().equipment[part(&w, own, "launcher")].count, 0);
}

#[test]
fn an_order_to_bombard_covers_a_zone_until_a_target_appears() {
    let zone = "[zones.woods]\nat = [0, 9000]\nradius = '600m'\n";
    let foe = unit("foe", "test:strong_tank", "red", [5000.0, 9000.0]);
    let with = |friend: [f64; 2], shown: bool| {
        let (mut w, own) = field(0.0, 0.0, &format!("{zone}{foe}{}[units.howitzer.orders]\nbombard = 'woods'\n", unit("friend", "test:tank", "blue", friend)), 2);
        let events = run(&mut w, 260.0, |w| {
            if shown {
                show_all(w, "blue");
            }
        });
        let impacts: Vec<DVec3> = events.iter().filter_map(|(_, e)| if let Event::Exploded { at, .. } = e { Some(*at) } else { None }).collect();
        (impacts, w.get(own).unwrap().equipment[part(&w, own, "gun")].count)
    };
    let middle = DVec3::new(0.0, 0.0, -9000.0);
    let (impacts, left) = with([3000.0, 9000.0], false);
    assert!(impacts.len() >= 12 && left <= 20, "{} impacts", impacts.len());
    assert!(impacts.iter().all(|at| flat(*at - middle) < 420.0) && pattern(&impacts) > 150.0, "{impacts:?}");
    let (impacts, _) = with([5500.0, 9000.0], true);
    // The first shot leaves before the reaction time is over, and the last ones after the end of the target.
    assert!(impacts[1..6].iter().all(|at| at.x > 4500.0) && impacts.last().unwrap().x < 600.0, "contacts come first: {impacts:?}");
    let (impacts, _) = with([0.0, 9000.0], false);
    assert!(!impacts.is_empty() && impacts.iter().all(|at| flat(*at - middle) > 190.0), "the friend in the middle is spared");
}

#[test]
fn an_order_to_bombard_leaves_out_places_behind_land() {
    // Both zones are so near that the cannon fires flat, and a bump lies before the one in the east.
    let left = |east: f64| {
        let (mut w, own) = field(0.0, 0.0, &format!("[zones.near]\nat = [{east}, 0]\nradius = '200m'\n[units.howitzer.orders]\nbombard = 'near'\n"), 1);
        run(&mut w, 40.0, |_| {});
        w.get(own).unwrap().equipment[part(&w, own, "gun")].count
    };
    assert_eq!(left(800.0), 36);
    assert!(left(-800.0) < 35);
}

#[test]
fn launchers_release_missiles_at_places_only_if_they_say_so() {
    for at_places in [false, true] {
        let mut library = arsenal(0.0, 0.0);
        add_unit(&mut library, "test:rails", &text_of("test:battery").replace("speed = \"40m/s\"", &format!("speed = \"40m/s\"\nat_places = {at_places}")).replace("weapons = [\"rail\"]", "weapons = []"));
        let mut w = try_world(library, "test:wide", &unit("rails", "test:rails", "blue", [0.0, 0.0]), 1).unwrap();
        let rails = id(&w, "rails");
        let (choose, place) = spot(&w, 3000.0, 3000.0);
        order(&mut w, rails, &[choose]);
        run(&mut w, 8.0, |_| {});
        assert_eq!(w.can_launch(rails, part(&w, rails, "rail")), if at_places { Ok(()) } else { Err(Refusal::NoTarget) });
        let events = order(&mut w, rails, &[Order::Launch("rail".into())]);
        let missile = events.iter().find_map(|e| if let Event::Launched { unit, .. } = e { Some(*unit) } else { None });
        let goal = missile.and_then(|m| w.get(m).unwrap().launch.unwrap().target);
        assert_eq!(goal.map(|g| (g.at, g.contact)), at_places.then_some((place, None)));
    }
}
