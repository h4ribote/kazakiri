//! Cannons, weapons in the hands of a human, the limits of the automatic defence, and armor.

mod support;

use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::{DQuat, DVec3};
use kazakiri_sim::{Command, Defence, Drive, Event, Order, UnitId, World};
use support::*;

/// Boat with a cannon and a gun that the text of the test may give to a fire control.
const BOAT: &str = r#"
name = "Boat"
class = "ship"
health = 300
signature = { front = "100m2", side = "100m2", rear = "100m2" }
motion = { type = "ship", length = "60m", beam = "10m", draft = "2m", center = [0, 3, 30], max_speed = "40kt", response = "40s", turning_radius = "200m" }
[components.cannon]
type = "launcher"
unit = "test:shell"
count = 1000
against = ["ship", "vehicle", "structure"]
interval = "2s"
range = ["100m", "12km"]
speed = "800m/s"
turret = { rate = "60deg/s", azimuth = ["-150deg", "150deg"], elevation = ["-10deg", "60deg"] }
[components.gun]
type = "gun"
range = "2km"
rate = 10
rounds = 1000
speed = "1000m/s"
tracer = 5
damage = 1
spread = "0.1deg"
turret = { rate = "90deg/s", elevation = ["-20deg", "80deg"] }
"#;
const CONTROL: &str = "[components.brain]\ntype = 'fire_control'\nweapons = ['cannon', 'gun']\nengages = ['ship', 'vehicle', 'aircraft', 'structure']\nreaction = '1s'\n";
const SHELL: &str = r#"
name = "Shell"
class = "shell"
signature = { front = "0.001m2", side = "0.001m2", rear = "0.001m2" }
motion = { type = "missile", drag = 0.00012, max_load = 0, lifetime = "90s" }
components.head = { type = "warhead", damage = 10, penetration = 100, radius = "3m", fuse = "0m", arming = "0s" }
"#;
/// Resting body as large as a tank.
const BOX: &str = "name = 'Box'\nclass = 'structure'\nhealth = 100000\nsize = '3m'\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'fixed' }\n";

fn arsenal(boat: &str) -> kazakiri_data::Library {
    let mut library = library();
    for (id, text) in [("test:shell", SHELL), ("test:boat", boat), ("test:box", BOX)] {
        add_unit(&mut library, id, text);
    }
    library
}

/// Boat of the red side at the origin and other units.
fn range(boat: &str, others: &str) -> (World, UnitId) {
    let text = format!("[units.boat]\nunit = 'test:boat'\nside = 'red'\nstart = {{ at = [0, 0] }}\n{others}");
    let w = try_world(arsenal(boat), "test:sea", &text, 1).unwrap();
    let boat = id(&w, "boat");
    (w, boat)
}

/// Unit of the blue side at a place, given as east and north in metres.
fn enemy(name: &str, unit: &str, at: &str) -> String {
    format!("[units.{name}]\nunit = '{unit}'\nside = 'blue'\nstart = {{ at = {at} }}\norders = {{ {} }}\n", if unit == "std:destroyer" { "switches = { air_radar = false, surface_radar = false }" } else { "" })
}

fn order(w: &mut World, unit: UnitId, orders: &[Order]) -> Vec<Event> {
    let commands: Vec<Command> = orders.iter().map(|o| Command { unit, order: o.clone() }).collect();
    w.step(&commands);
    w.events().to_vec()
}

/// Lets a human take the unit and keep it at rest.
fn board(w: &mut World, unit: UnitId) {
    order(w, unit, &[Order::Drive(Drive::default())]);
}

fn toward(w: &World, unit: UnitId, at: DVec3) -> DVec3 {
    let u = w.get(unit).unwrap();
    // The line of sight begins at the top of the body.
    at - u.place(DVec3::Y * u.kind.hull.high.y)
}

fn hits(events: &[(f64, Event)], unit: UnitId) -> usize {
    events.iter().filter(|(_, e)| matches!(e, Event::Damaged { unit: u, .. } if *u == unit)).count()
}

fn damage(events: &[(f64, Event)], id: UnitId) -> f64 {
    events.iter().filter_map(|(_, e)| if let Event::Damaged { unit, damage, .. } = e { (*unit == id).then_some(*damage) } else { None }).sum()
}

fn shots(events:&[(f64, Event)], by: UnitId) -> usize {
    events.iter().filter(|(_, e)| matches!(e, Event::Launched { by: b, .. } if *b == by)).count()
}

fn rounds(events: &[(f64, Event)], by: UnitId) -> usize {
    events.iter().filter(|(_, e)| matches!(e, Event::Fired { by: b, .. } if *b == by)).count()
}

/// Fires ten shells by hand at a known target and returns how many hit it.
fn salvo(w: &mut World, boat: UnitId, target: UnitId) -> usize {
    board(w, boat);
    let red = w.side("red").unwrap();
    let contact = w.observe(red, target);
    order(w, boat, &[Order::Target(contact)]);
    let mut events = vec![];
    while shots(&events, boat) < 10 {
        assert!(w.time() < 60.0, "{:?}", w.can_launch(boat, part(w, boat, "cannon")));
        w.observe(red, target);
        order(w, boat, &[Order::Launch("cannon".into())]);
        events.extend(w.events().iter().map(|e| (w.time(), e.clone())));
    }
    events.extend(run(w, 40.0, |_| {}));
    hits(&events, target)
}

#[test]
fn shells_hit_ships_at_rest_and_in_motion_and_small_targets() {
    let (mut w, boat) = range(BOAT, &enemy("ship", "std:destroyer", "[0, 10000]"));
    let ship = id(&w, "ship");
    assert_eq!(salvo(&mut w, boat, ship), 10, "at rest at 10 km");

    let (mut w, boat) = range(BOAT, &(enemy("ship", "std:destroyer", "[-300, 6000], heading = '90deg', speed = '25kt'") + "[routes.past]\npoints = [[60000, 6000]]\nspeed = '25kt'").replace("orders = {", "orders = { route = 'past',"));
    let ship = id(&w, "ship");
    assert_eq!(salvo(&mut w, boat, ship), 10, "crossing at 6 km");
    assert!(w.get(ship).unwrap().velocity.x > 12.0);

    let (mut w, boat) = range(BOAT, &enemy("tank", "test:box", "[1400, -1400]"));
    let tank = id(&w, "tank");
    assert_eq!(salvo(&mut w, boat, tank), 10, "a small target at 2 km");
}

#[test]
fn a_gun_knows_the_lead_for_every_flight_within_its_reach() {
    let (mut w, boat) = range(BOAT, &enemy("jet", "std:interceptor", "[0, 1000], altitude = '500m', speed = '200m/s'"));
    let (red, jet, gun) = (w.side("red").unwrap(), id(&w, "jet"), part(&w, boat, "gun"));
    let from = w.lay(boat, gun).unwrap().from;
    let (mut count, mut without) = (0, vec![]);
    for (distance, speed) in [200.0, 300.0, 600.0, 1000.0].into_iter().flat_map(|d| [30.0, 150.0, 250.0, 400.0].map(|s| (d, s))) {
        for (bearing, height, heading) in (0..12).flat_map(|b| [0.1, 0.5, 1.0].into_iter().flat_map(move |h| (0..12).map(move |k| (b as f64 * 0.5, h, k as f64 * 0.5)))) {
            let at = from + DVec3::new(f64::sin(bearing) * f64::cos(height), f64::sin(height), -f64::cos(bearing) * f64::cos(height)) * distance;
            let velocity = DVec3::new(f64::sin(heading), 0.0, f64::cos(heading)) * speed;
            put(&mut w, jet, at, velocity);
            let contact = w.observe(red, jet).unwrap();
            let contact = w.known(boat).iter().find(|c| c.id == contact).unwrap().clone();
            count += 1;
            match w.lead(boat, gun, &contact) {
                Some(lead) => assert!((at + velocity * lead.time).distance(lead.at) < 0.01),
                None => without.push((at.round(), velocity.round())),
            }
        }
    }
    assert!(without.is_empty(), "{} of {count}: {:?}", without.len(), &without[..without.len().min(5)]);
}

/// Standard deviation of the points of impact across the line of fire, as a share of the distance.
fn scatter(spread: &str) -> f64 {
    let (mut w, boat) = range(&BOAT.replace("interval = \"2s\"", &format!("interval = \"0.1s\"\nspread = \"{spread}\"")), "");
    board(&mut w, boat);
    let at = DVec3::new(0.0, 0.0, -3000.0);
    let sight = toward(&w, boat, at);
    order(&mut w, boat, &[Order::Aim(Some(sight))]);
    let mut events = vec![];
    while shots(&events, boat) < 300 {
        order(&mut w, boat, &[Order::Launch("cannon".into())]);
        events.extend(w.events().iter().map(|e| (w.time(), e.clone())));
    }
    events.extend(run(&mut w, 20.0, |_| {}));
    let splashes: Vec<DVec3> = events.iter().filter_map(|(_, e)| if let Event::Exploded { at, on_water: true, .. } = e { Some(*at) } else { None }).collect();
    assert_eq!(splashes.len(), 300);
    (splashes.iter().map(|p| p.x * p.x).sum::<f64>() / 300.0).sqrt() / 3000.0
}

#[test]
fn spread_widens_the_pattern_in_proportion() {
    let exact = scatter("0deg");
    assert!(exact < 1e-6, "{exact}");
    for degrees in [0.05, 0.2] {
        let measured = scatter(&format!("{degrees}deg")).to_degrees();
        assert!((measured / degrees - 1.0).abs() < 0.15, "{measured:.3} instead of {degrees} degrees");
    }
}

#[test]
fn cannons_respect_their_range_and_the_limits_of_the_turret() {
    let (mut w, boat) = range(BOAT, &enemy("ship", "std:destroyer", "[0, 13000]"));
    let (ship, red, cannon) = (id(&w, "ship"), w.side("red").unwrap(), part(&w, boat, "cannon"));
    board(&mut w, boat);
    assert_eq!(w.can_launch(boat, cannon), Err(Refusal::NoTarget));
    let mut after = |place: DVec3, seconds: f64| {
        put(&mut w, ship, place, DVec3::ZERO);
        let contact = w.observe(red, ship);
        order(&mut w, boat, &[Order::Target(contact)]);
        run(&mut w, seconds, |w| _ = w.observe(red, ship));
        w.can_launch(boat, cannon)
    };
    assert_eq!(after(DVec3::new(0.0, 4.0, -13_000.0), 5.0), Err(Refusal::TooFar));
    assert_eq!(after(DVec3::new(0.0, 4.0, -90.0), 5.0), Err(Refusal::TooClose));
    assert_eq!(after(DVec3::new(0.0, 4.0, -8000.0), 5.0), Ok(()));
    assert_eq!(after(DVec3::new(8000.0, 4.0, 0.0), 0.5), Err(Refusal::NotReady), "it still turns");
    assert_eq!(after(DVec3::new(8000.0, 4.0, 0.0), 5.0), Ok(()));
    assert_eq!(after(DVec3::new(0.0, 4.0, 8000.0), 9.0), Err(Refusal::NotReady), "behind the stop of the turret");
    // A shell that is slow does not get as far as the range says.
    let slow = BOAT.replace("800m/s", "200m/s");
    let (mut w, boat) = range(&slow, &enemy("ship", "std:destroyer", "[0, 6000]"));
    let (ship, red) = (id(&w, "ship"), w.side("red").unwrap());
    let contact = w.observe(red, ship);
    order(&mut w, boat, &[Order::Drive(Drive::default()), Order::Target(contact)]);
    run(&mut w, 5.0, |w| _ = w.observe(red, ship));
    assert_eq!(w.can_launch(boat, cannon), Err(Refusal::TooFar));
}

#[test]
fn the_fire_control_and_orders_to_attack_use_cannons() {
    let far = enemy("ship", "std:destroyer", "[3000, 6000]");
    let sink = |boat: &str, orders: &str| {
        let (mut w, boat) = range(boat, &far);
        let ship = id(&w, "ship");
        w.get_mut(boat).unwrap().orders.given.attack.extend((!orders.is_empty()).then(|| orders.to_string()));
        let events = run(&mut w, 60.0, |w| show_all(w, "red"));
        (shots(&events, boat), hits(&events, ship))
    };
    let (fired, hit) = sink(&format!("{BOAT}{CONTROL}"), "");
    assert!(fired > 20 && hit >= fired - 8, "{hit} of {fired} shells of the fire control");
    let (fired, hit) = sink(BOAT, "ship");
    assert!(fired > 20 && hit >= fired - 8, "{hit} of {fired} shells by order");
    assert_eq!(sink(BOAT, "").0, 0, "nobody fires without an order or a fire control");
}

#[test]
fn flat_shots_need_a_target_that_is_seen_now() {
    let slow = CONTROL.replace("reaction = '1s'", "reaction = '4s'");
    let (mut w, boat) = range(&format!("{BOAT}{slow}"), &(enemy("near", "test:box", "[0, 2000]") + &enemy("far", "test:box", "[0, 5000]")));
    let (red, near, far) = (w.side("red").unwrap(), id(&w, "near"), id(&w, "far"));
    let contact = w.observe(red, near);
    // Targets of the shots of a time, during which the far one is always seen and the near one only if it is said so.
    let mut fired_at = |seconds: f64, both: bool| {
        let begin = w.time();
        let events = run(&mut w, seconds, |w| {
            w.observe(red, far);
            if both {
                w.observe(red, near);
            }
        });
        let shots = events.iter().filter_map(|(t, e)| if let Event::Launched { by, .. } = e { (*by == boat).then_some(*t - begin) } else { None });
        let last = w.get(boat).unwrap().equipment[part(&w, boat, "cannon")].aim;
        (shots.collect::<Vec<f64>>(), last == contact)
    };
    let (shots, at_near) = fired_at(7.0, false);
    assert!(!shots.is_empty() && at_near, "the near one is the more dangerous");
    let (shots, at_near) = fired_at(9.0, false);
    assert!(!shots.is_empty() && !at_near, "it may be gone, although it is remembered");
    let (_, at_near) = fired_at(9.0, true);
    assert!(at_near);
    // Alone, a target that appears again surprises the crew again.
    let (mut w, boat) = range(&format!("{BOAT}{slow}"), &enemy("near", "test:box", "[0, 2000]"));
    let (red, near) = (w.side("red").unwrap(), id(&w, "near"));
    w.observe(red, near);
    run(&mut w, 30.0, |_| {});
    let first = |w: &mut World| run(w, 9.0, |w| _ = w.observe(red, near)).iter().find_map(|(t, e)| matches!(e, Event::Launched { .. }).then_some(*t)).unwrap();
    let begin = w.time();
    assert!((3.9..5.0).contains(&(first(&mut w) - begin)), "{boat:?}");
}

#[test]
fn land_shelters_from_guns_and_flat_shots() {
    // A ridge between the boat and its target, over which a shell flies only from far away.
    let fire = |north: f64, height: f64| {
        let mut library = arsenal(&format!("{BOAT}{CONTROL}"));
        add_map(&mut library, "test:ridge", &format!("name = 'Ridge'\nsize = '40km'\n[layers.ridge]\ntype = 'plateau'\nat = [0, {}]\nradius = '100m'\nheight = '{height}m'\nblend = '100m'", north / 2.0));
        let text = format!("[units.boat]\nunit = 'test:boat'\nside = 'red'\nstart = {{ at = [0, 0] }}\n{}", enemy("ship", "std:destroyer", &format!("[0, {north}]")));
        let mut w = try_world(library, "test:ridge", &text, 1).unwrap();
        let (boat, ship) = (id(&w, "boat"), id(&w, "ship"));
        w.get_mut(ship).unwrap().health = 1e6;
        let events = run(&mut w, 60.0, |w| show_all(w, "red"));
        (shots(&events, boat) + rounds(&events, boat), hits(&events, ship))
    };
    assert_eq!(fire(1800.0, 60.0).0, 0);
    let (fired, hit) = fire(1800.0, -10.0);
    assert!(fired > 100 && hit > 100, "{hit} of {fired}");
    let (fired, hit) = fire(10_000.0, 60.0);
    assert!(fired > 20 && hit > 10, "{hit} of {fired} over the ridge");
}

#[test]
fn the_line_of_sight_lays_the_weapons() {
    let (mut w, boat) = range(BOAT, &enemy("tank", "test:box", "[0, 1500]"));
    let (cannon, gun) = (part(&w, boat, "cannon"), part(&w, boat, "gun"));
    board(&mut w, boat);
    assert!(w.lay(boat, cannon).unwrap().at.is_none() && !w.lay(boat, cannon).unwrap().settled);

    // The sea, a hull and the sky.
    let sea = DVec3::new(900.0, 0.0, -900.0);
    let sight = toward(&w, boat, sea);
    order(&mut w, boat, &[Order::Aim(Some(sight * 0.01))]);
    let lay = w.lay(boat, cannon).unwrap();
    assert!(lay.at.unwrap().distance(sea) < 0.1 && lay.target.is_none() && lay.ready && !lay.settled);
    run(&mut w, 3.0, |_| {});
    for weapon in [cannon, gun] {
        let lay = w.lay(boat, weapon).unwrap();
        assert!(lay.settled && lay.impact.unwrap().distance(sea) < 10.0, "strikes at {}", lay.impact.unwrap());
        assert!(lay.direction.angle_between(sea - lay.from).to_degrees() < 1.0);
    }
    let tank = DVec3::new(0.5, 1.0, -1500.0);
    let sight = toward(&w, boat, tank);
    order(&mut w, boat, &[Order::Aim(Some(sight))]);
    assert!((w.lay(boat, cannon).unwrap().at.unwrap().z + 1498.5).abs() < 0.1, "the near face of the box");
    order(&mut w, boat, &[Order::Aim(Some(DVec3::new(1.0, 0.5, 0.0)))]);
    run(&mut w, 3.0, |_| {});
    assert!(w.get(boat).unwrap().equipment[gun].elevation.to_degrees() > 20.0);
    assert_eq!(w.can_launch(boat, cannon), Err(Refusal::TooFar), "nothing is there");
    order(&mut w, boat, &[Order::Aim(None)]);
    run(&mut w, 3.0, |_| {});
    assert!(w.get(boat).unwrap().equipment[gun].azimuth == 0.0 && w.lay(boat, gun).unwrap().at.is_none(), "back at rest");

    // A shell goes where the human looks, without a target.
    let sight = toward(&w, boat, tank);
    order(&mut w, boat, &[Order::Aim(Some(sight))]);
    run(&mut w, 3.0, |_| {});
    order(&mut w, boat, &[Order::Launch("cannon".into())]);
    let events = run(&mut w, 5.0, |_| {});
    assert_eq!(hits(&events, id(&w, "tank")), 1);

    // A chosen target takes over, with the lead that it needs.
    let red = w.side("red").unwrap();
    let target = id(&w, "tank");
    let contact = w.observe(red, target);
    order(&mut w, boat, &[Order::Target(contact)]);
    assert_eq!(w.lay(boat, cannon).unwrap().target, contact);
}

#[test]
fn what_lies_too_far_away_does_not_count_as_covered() {
    let (mut w, boat) = range(BOAT, &enemy("tank", "test:box", "[0, 5000]"));
    let (cannon, gun, tank) = (part(&w, boat, "cannon"), part(&w, boat, "gun"), id(&w, "tank"));
    board(&mut w, boat);
    let look = |w: &mut World, sight: DVec3| {
        order(w, boat, &[Order::Aim(Some(sight))]);
        run(w, 3.0, |_| {});
        [gun, cannon].map(|weapon| w.lay(boat, weapon).unwrap()).map(|l| (l.settled, l.beyond, l.blocked))
    };
    // The water at places within the reach of both, of the cannon alone and of none.
    let sea = |w: &World, way: f64| toward(w, boat, DVec3::new(0.0, 0.0, -way));
    let sights = [1500.0, 3000.0, 14_000.0].map(|way| sea(&w, way));
    let [near, far, farther] = sights.map(|sight| look(&mut w, sight));
    assert_eq!(near, [(true, false, false); 2]);
    assert_eq!((far[0], far[1]), ((true, true, false), (true, false, false)));
    assert_eq!((farther[0], farther[1].1, farther[1].2), ((true, true, false), true, false));
    // The sky is no place that could be too far away.
    assert_eq!(look(&mut w, DVec3::new(0.0, 0.2, -1.0))[0], (true, false, false));

    let red = w.side("red").unwrap();
    let contact = w.observe(red, tank);
    order(&mut w, boat, &[Order::Target(contact)]);
    run(&mut w, 3.0, |w| _ = w.observe(red, tank));
    let lay = w.lay(boat, gun).unwrap();
    assert!(lay.target == contact && lay.beyond && !lay.blocked);
}

#[test]
fn guided_missiles_still_need_a_target() {
    let boat = format!("{BOAT}[components.rail]\ntype = 'launcher'\nunit = 'test:dart'\ncount = 4\nturret = {{ rate = '60deg/s' }}\n");
    let (mut w, boat) = range(&boat, "");
    board(&mut w, boat);
    order(&mut w, boat, &[Order::Aim(Some(DVec3::new(0.0, -0.01, -1.0)))]);
    run(&mut w, 2.0, |_| {});
    let refused = |events: &[Event], why: Refusal| events.iter().any(|e| matches!(e, Event::Refused { reason, .. } if *reason == why));
    assert!(refused(&order(&mut w, boat, &[Order::Launch("rail".into())]), Refusal::NoTarget));
    assert!(!refused(&order(&mut w, boat, &[Order::Launch("cannon".into())]), Refusal::NoTarget));
}

#[test]
fn shells_are_no_missiles() {
    // Rounds of a gun at a shell that flies past, which everybody knows of.
    let wasted = |engages: &str| {
        let boat = format!("{BOAT}{CONTROL}").replace("['ship', 'vehicle', 'aircraft', 'structure']", engages);
        let (mut w, boat) = range(&boat, "");
        let blue = w.side("blue");
        let shell = w.insert(&"test:shell".into(), blue, DVec3::new(300.0, 300.0, -2000.0), DVec3::Z * 300.0).unwrap();
        let events = run(&mut w, 5.0, |w| if w.get(shell).is_some() { show_all(w, "red") });
        rounds(&events, boat)
    };
    assert_eq!(wasted("['missile', 'aircraft']"), 0);
    assert!(wasted("['shell']") > 0, "a fire control that names them defends against them");

    let shot = |class: &str| format!("[triggers.{class}]\nwhen = {{ launched = {{ by = 'boat', class = '{class}' }} }}\ndo = [{{ message = {{ text = '{class}' }} }}]\n");
    let (mut w, boat) = range(&format!("{BOAT}{CONTROL}"), &(enemy("ship", "std:destroyer", "[0, 6000]") + &shot("missile") + &shot("shell")));
    let events = run(&mut w, 10.0, |w| show_all(w, "red"));
    let said: Vec<&str> = events.iter().filter_map(|(_, e)| if let Event::Message { text, .. } = e { Some(text.get("en")) } else { None }).collect();
    assert!(shots(&events, boat) > 0 && said == ["shell"], "{said:?}");
}

#[test]
fn a_barrel_changes_to_a_far_more_dangerous_target() {
    // Both boxes stand still, so that the distance alone decides about the danger.
    let aim = |appears: f64| {
        let (mut w, boat) = range(&format!("{BOAT}{CONTROL}"), &(enemy("first", "test:box", "[0, 6000]") + &enemy("second", "test:box", "[90000, 0]")));
        let (cannon, second) = (part(&w, boat, "cannon"), id(&w, "second"));
        let events = run(&mut w, 10.0, |w| show_all(w, "red"));
        assert!(shots(&events, boat) > 2);
        put(&mut w, second, DVec3::new(appears, 1.5, 0.0), DVec3::ZERO);
        run(&mut w, 8.0, |w| show_all(w, "red"));
        w.get(boat).unwrap().equipment[cannon].azimuth.to_degrees().round()
    };
    assert_eq!((aim(5000.0), aim(2000.0)), (0.0, 90.0));
}

#[test]
fn a_held_trigger_fires_until_it_is_released() {
    let friend = "[units.friend]\nunit = 'test:box'\nside = 'red'\nstart = { at = [0, 600] }\n";
    let (mut w, boat) = range(BOAT, &(enemy("near", "test:box", "[0, 900]") + friend + &enemy("beside", "test:box", "[200, 900]") + &enemy("far", "test:box", "[0, 2500]")));
    let gun = part(&w, boat, "gun");
    board(&mut w, boat);
    let pulled = order(&mut w, boat, &[Order::Fire("gun".into(), true)]);
    assert!(pulled.iter().any(|e| matches!(e, Event::Refused { reason: Refusal::NoTarget, .. })), "there is nothing to shoot at");
    order(&mut w, boat, &[Order::Fire("gun".into(), false)]);
    let sight = toward(&w, boat, DVec3::new(0.0, 1.0, -900.0));
    order(&mut w, boat, &[Order::Aim(Some(sight))]);
    let quiet = run(&mut w, 3.0, |_| {});
    assert_eq!(rounds(&quiet, boat), 0);
    order(&mut w, boat, &[Order::Fire("gun".into(), true)]);
    let events = run(&mut w, 10.0, |_| {});
    let times: Vec<f64> = events.iter().filter(|(_, e)| matches!(e, Event::Fired { .. })).map(|(t, _)| *t).collect();
    assert!((99..=101).contains(&times.len()) && times.windows(2).all(|t| (t[1] - t[0] - 0.1).abs() < 0.01), "ten rounds per second without a pause: {times:.2?}");
    let [near, friend, beside, far] = ["near", "friend", "beside", "far"].map(|n| hits(&events, id(&w, n)));
    assert!(friend > 5 && near > 5, "the rounds hit the friend in the line {friend} times and what is behind {near} times");
    assert_eq!((beside, far), (0, 0), "beside the line and far behind it");
    order(&mut w, boat, &[Order::Fire("gun".into(), false)]);
    assert_eq!(rounds(&run(&mut w, 5.0, |_| {}), boat), 0);

    // The trigger does not stay pulled when the human leaves, and an empty gun says so.
    order(&mut w, boat, &[Order::Fire("gun".into(), true)]);
    order(&mut w, boat, &[Order::Release]);
    assert_eq!(rounds(&run(&mut w, 5.0, |_| {}), boat), 0);
    w.get_mut(boat).unwrap().equipment[gun].count = 0;
    board(&mut w, boat);
    order(&mut w, boat, &[Order::Aim(Some(sight))]);
    assert!(order(&mut w, boat, &[Order::Fire("gun".into(), true)]).iter().any(|e| matches!(e, Event::Refused { reason: Refusal::Empty, .. })));
}

#[test]
fn rounds_meet_a_long_hull_from_end_to_end() {
    // The freighter shows its long side. Aims are given along the hull from its middle, and up from the water.
    let dealt = |along: f64, height: f64| {
        let (mut w, boat) = range(BOAT, "[units.hulk]\nunit = 'std:freighter'\nside = 'blue'\nstart = { at = [0, 700], heading = '90deg' }\n");
        let hulk = id(&w, "hulk");
        let hull = w.get(hulk).unwrap().kind.hull;
        assert!(hull.high.z > 50.0 && hull.high.y < 16.0);
        board(&mut w, boat);
        let sight = toward(&w, boat, DVec3::new(along, height, -700.0));
        order(&mut w, boat, &[Order::Aim(Some(sight))]);
        run(&mut w, 3.0, |_| {});
        order(&mut w, boat, &[Order::Fire("gun".into(), true)]);
        let mut events = run(&mut w, 5.0, |_| {});
        order(&mut w, boat, &[Order::Fire("gun".into(), false)]);
        events.extend(run(&mut w, 6.0, |_| {}));
        assert!(w.rounds().is_empty(), "every round ends");
        damage(&events, hulk)
    };
    let middle = dealt(0.0, 4.0);
    assert!(middle > 45.0, "{middle} of 50 rounds");
    for along in [-50.0, 45.0] {
        let end = dealt(along, 4.0);
        assert!(end > 0.9 * middle, "{end} at {along} m from the middle, and {middle} there");
    }
    assert_eq!([dealt(75.0, 4.0), dealt(0.0, 35.0)], [0.0; 2], "beside and above the hull");
}

#[test]
fn a_human_limits_the_automatic_defence() {
    let others = enemy("a", "test:box", "[0, 1000]") + &enemy("b", "test:box", "[1000, 0]");
    let engaged = |defence: Option<Defence>, chosen: Option<&str>| {
        let (mut w, boat) = range(&format!("{BOAT}{CONTROL}"), &others);
        let red = w.side("red").unwrap();
        let targets = ["a", "b"].map(|n| id(&w, n));
        show_all(&mut w, "red");
        if let Some(defence) = defence {
            let target = chosen.and_then(|n| w.observe(red, id(&w, n)));
            order(&mut w, boat, &[Order::Drive(Drive::default()), Order::Defend(defence), Order::Target(target)]);
        }
        // The nearest target is destroyed halfway, so that every weapon could turn to the other one.
        let mut events = run(&mut w, 20.0, |w| show_all(w, "red"));
        w.get_mut(targets[0]).unwrap().position.x += 90_000.0;
        events.extend(run(&mut w, 20.0, |w| show_all(w, "red")));
        targets.map(|t| hits(&events, t) > 0)
    };
    assert_eq!(engaged(None, None), [true, true]);
    assert_eq!(engaged(Some(Defence::Free), Some("b")), [true, true]);
    assert_eq!(engaged(Some(Defence::Target), Some("b")), [false, true]);
    assert_eq!(engaged(Some(Defence::Target), None), [false, false]);
    assert_eq!(engaged(Some(Defence::Hold), Some("a")), [false, false]);
}

#[test]
fn the_defence_leaves_a_weapon_to_the_human_who_uses_it() {
    let (mut w, boat) = range(&format!("{BOAT}{CONTROL}"), &enemy("a", "test:box", "[0, 1000]"));
    let (cannon, a) = (part(&w, boat, "cannon"), id(&w, "a"));
    let azimuth = |w: &World| w.get(boat).unwrap().equipment[cannon].azimuth.to_degrees();
    board(&mut w, boat);
    run(&mut w, 5.0, |w| show_all(w, "red"));
    assert!(azimuth(&w).abs() < 1.0 && w.lay(boat, cannon).unwrap().target.is_some(), "the fire control has it");
    let aside = toward(&w, boat, DVec3::new(2000.0, 0.0, 0.0));
    order(&mut w, boat, &[Order::Aim(Some(aside))]);
    run(&mut w, 3.0, |w| show_all(w, "red"));
    assert!(azimuth(&w).abs() < 1.0, "looking around alone takes no weapon away");
    order(&mut w, boat, &[Order::Launch("cannon".into())]);
    let events = run(&mut w, 4.0, |w| show_all(w, "red"));
    assert!((azimuth(&w) - 90.0).abs() < 1.0 && rounds(&events, boat) > 0, "the human has the cannon, and the gun goes on by itself");
    // It stays there as long as the human keeps aiming.
    for _ in 0..20 {
        order(&mut w, boat, &[Order::Aim(Some(aside))]);
        run(&mut w, 1.0, |w| show_all(w, "red"));
    }
    assert!((azimuth(&w) - 90.0).abs() < 1.0);
    let events = run(&mut w, 12.0, |w| show_all(w, "red"));
    assert!(azimuth(&w).abs() < 1.0 && shots(&events, boat) > 0 && hits(&events, a) > 0, "it returns to its task");
}

#[test]
fn a_fire_control_may_rest_while_a_human_commands() {
    let boat = format!("{BOAT}{CONTROL}rests_when_manned = true\n");
    let (mut w, boat) = range(&boat, &enemy("a", "test:box", "[0, 1000]"));
    let (cannon, a) = (part(&w, boat, "cannon"), id(&w, "a"));
    board(&mut w, boat);
    order(&mut w, boat, &[Order::Defend(Defence::Free)]);
    let aside = toward(&w, boat, DVec3::new(2000.0, 0.0, 0.0));
    order(&mut w, boat, &[Order::Aim(Some(aside))]);
    let events = run(&mut w, 10.0, |w| show_all(w, "red"));
    assert_eq!(shots(&events, boat) + rounds(&events, boat), 0);
    assert!((w.get(boat).unwrap().equipment[cannon].azimuth.to_degrees() - 90.0).abs() < 1.0, "the weapons follow the line of sight at once");
    let red = w.side("red").unwrap();
    let contact = w.observe(red, a);
    order(&mut w, boat, &[Order::Target(contact)]);
    let events = run(&mut w, 5.0, |w| show_all(w, "red"));
    assert!(shots(&events, boat) == 0 && w.lay(boat, cannon).unwrap().settled, "they follow the chosen target, but wait for the human");
    order(&mut w, boat, &[Order::Release]);
    let events = run(&mut w, 10.0, |w| show_all(w, "red"));
    assert!(shots(&events, boat) > 0 && hits(&events, a) > 0, "the automatic captain uses it again");
}

#[test]
fn the_order_of_the_components_does_not_matter_to_automatic_captains() {
    let fight = |reversed: bool| {
        let rail = "[components.rail]\ntype = 'launcher'\nunit = 'test:dart'\ncount = 6\nagainst = ['ship']\nrange = ['1km', '20km']\ninterval = '4s'\nspeed = '40m/s'\nturret = { rate = '60deg/s' }\n[components.small]\ntype = 'launcher'\nunit = 'test:shell'\ncount = 100\nagainst = ['ship']\nrange = ['100m', '9km']\ninterval = '3s'\nspeed = '700m/s'\nturret = { rate = '30deg/s' }\n";
        let mut library = arsenal(&format!("{BOAT}{rail}{CONTROL}"));
        let entry = library.units.get_mut(&"test:boat".into()).unwrap();
        let mut unit = (*entry.value).clone();
        if reversed {
            unit.components.reverse();
        }
        entry.value = unit.into();
        let text = format!("[units.boat]\nunit = 'test:boat'\nside = 'red'\nstart = {{ at = [0, 0], speed = '20kt' }}\norders = {{ attack = ['ship'] }}\n{}", enemy("ship", "std:destroyer", "[3000, 7000]"));
        let mut w = try_world(library, "test:sea", &text, 1).unwrap();
        let (boat, ship) = (id(&w, "boat"), id(&w, "ship"));
        w.get_mut(ship).unwrap().health = 1e6;
        let events = run(&mut w, 60.0, |w| show_all(w, "red"));
        let name = |i: usize| w.get(boat).unwrap().kind.equipment[i].name.clone();
        let mut list: Vec<(u64, String)> = events.iter().filter_map(|(t, e)| if let Event::Launched { by, component, .. } = e { (*by == boat).then(|| ((t * 120.0).round() as u64, name(*component))) } else { None }).collect();
        list.sort();
        (list, w.get(boat).unwrap().position)
    };
    let (straight, reversed) = (fight(false), fight(true));
    let count = |fight: &[(u64, String)], name: &str| fight.iter().filter(|(_, n)| n == name).count();
    for weapon in ["cannon", "rail", "small"] {
        assert!(count(&straight.0, weapon) > 1 && count(&straight.0, weapon) == count(&reversed.0, weapon), "{weapon}: {} and {}", count(&straight.0, weapon), count(&reversed.0, weapon));
    }
    assert!(straight.1.distance(reversed.1) < 1.0);
    // Two launchers that are ready at the same moment fire one after the other within a few ticks.
    assert!(straight.0.iter().zip(&reversed.0).all(|(a, b)| a.0.abs_diff(b.0) < 30), "{:?}\n{:?}", straight.0, reversed.0);
}

/// Damage of one shell or burst that comes from a direction, relative to a box with armor.
fn pierce(penetration: f64, from: DVec3) -> f64 {
    let mut library = arsenal(BOAT);
    add_unit(&mut library, "test:shell", &SHELL.replace("penetration = 100", &format!("penetration = {penetration}")));
    add_unit(&mut library, "test:box", &BOX.replace("[1m2", "").replace("motion =", "armor = { front = 400, side = 100, rear = 50, top = 40 }\nmotion ="));
    let mut w = try_world(library, "test:sea", &enemy("tank", "test:box", "[0, 0]"), 1).unwrap();
    let tank = id(&w, "tank");
    w.get_mut(tank).unwrap().position.y = 100.0;
    let shell = w.insert(&"test:shell".into(), w.side("red"), DVec3::Y * 100.0 + from * 50.0, -from.normalize() * 700.0).unwrap();
    let events = run(&mut w, 1.0, |_| {});
    assert!(w.get(shell).is_none() && hits(&events, tank) == 1);
    damage(&events, tank)
}

#[test]
fn armor_resists_where_it_is_thick() {
    let (front, side, rear, top) = (DVec3::NEG_Z, DVec3::X, DVec3::Z, DVec3::Y);
    let near = |a: f64, b: f64| (a - b).abs() < 1e-3;
    assert!(near(pierce(200.0, front), 0.3) && near(pierce(450.0, front), 10.0));
    for from in [side, rear, top] {
        assert!(near(pierce(200.0, from), 10.0), "from {from}");
    }
    // Below the thickness the damage falls steeply, but something always gets through.
    let (nearly, half, none) = (pierce(90.0, side), pierce(50.0, side), pierce(0.0, side));
    assert!((4.0..7.0).contains(&nearly) && half < 0.5 && near(none, 0.3), "{nearly:.2}, {half:.2}, {none:.2}");
    // A slanting hit meets more steel.
    let slanting = pierce(105.0, DVec3::new(1.0, 0.0, -0.9));
    assert!(slanting < 0.6 * pierce(105.0, side), "{slanting:.2}");
}

#[test]
fn explosions_beside_armor_do_little() {
    let blast = |armor: &str| {
        let mut library = arsenal(BOAT);
        add_unit(&mut library, "test:box", &BOX.replace("motion =", &format!("{armor}\nmotion =")));
        add_unit(&mut library, "test:shell", &SHELL.replace("radius = \"3m\"", "radius = \"20m\"").replace("fuse = \"0m\"", "fuse = \"8m\""));
        let mut w = try_world(library, "test:sea", &enemy("tank", "test:box", "[0, 0]"), 1).unwrap();
        let tank = id(&w, "tank");
        w.get_mut(tank).unwrap().position.y = 100.0;
        w.insert(&"test:shell".into(), w.side("red"), DVec3::new(6.0, 100.0, -100.0), DVec3::Z * 700.0).unwrap();
        damage(&run(&mut w, 1.0, |_| {}), tank)
    };
    // The explosion of a warhead that pierces 100 mm counts as 10 mm against the side that it passes.
    let bare = blast("");
    assert!(bare > 5.0);
    assert_eq!(blast("armor = { front = 500, side = 10, rear = 500, top = 500 }"), bare);
    assert!((blast("armor = { side = 100 }") / bare - 0.03).abs() < 1e-9);
}

#[test]
fn rounds_meet_armor_like_shells() {
    let suffers = |heading: f64, penetration: f64| {
        let mut library = arsenal(&BOAT.replace("damage = 1\n", &format!("damage = 1\npenetration = {penetration}\n")));
        add_unit(&mut library, "test:box", &BOX.replace("motion =", "armor = { front = 60, side = 20, rear = 20, top = 20 }\nmotion ="));
        let text = format!("[units.boat]\nunit = 'test:boat'\nside = 'red'\nstart = {{ at = [0, 0] }}\n{}", enemy("tank", "test:box", "[0, 500]"));
        let mut w = try_world(library, "test:sea", &text, 1).unwrap();
        let (boat, tank) = (id(&w, "boat"), id(&w, "tank"));
        w.get_mut(tank).unwrap().attitude = DQuat::from_rotation_y(-heading);
        board(&mut w, boat);
        let contact = w.observe(w.side("red").unwrap(), tank);
        order(&mut w, boat, &[Order::Target(contact), Order::Fire("gun".into(), true)]);
        damage(&run(&mut w, 20.0, |w| show_all(w, "red")), tank)
    };
    let (side, front) = (suffers(std::f64::consts::FRAC_PI_2, 30.0), suffers(std::f64::consts::PI, 30.0));
    assert!(side > 50.0 && front < 0.05 * side, "{side:.1} from the side, {front:.1} from the front");
    assert!(suffers(std::f64::consts::PI, 70.0) > 50.0);
}

/// Turret whose gun reaches far in front of its axis and that carries a missile and a tracking dish. The gun serves against structures and the missile against aircraft.
const TOWER: &str = r#"
name = "Tower"
class = "structure"
model = "test:tower"
health = 1000
signature = { front = "1m2", side = "1m2", rear = "1m2" }
motion = { type = "fixed" }
[components.gun]
type = "launcher"
unit = "test:shell"
count = 500
mounts = ["gun"]
against = ["structure"]
interval = "2s"
range = ["100m", "12km"]
speed = "800m/s"
turret = { rate = "30deg/s", elevation = ["-10deg", "60deg"], pivot = [0, 1.8, 3.5] }
[components.lance]
type = "launcher"
unit = "test:dart"
count = 100
mounts = ["lance"]
against = ["aircraft"]
interval = "1s"
range = ["100m", "20km"]
speed = "40m/s"
turret = { rate = "60deg/s", azimuth = ["0deg", "0deg"], elevation = ["-5deg", "40deg"], base = "gun" }
[components.dish]
type = "radar"
mount = "dish"
band = "X"
range = "20km"
role = "fire"
azimuth = "4deg"
elevation = ["-4deg", "4deg"]
on = false
[components.gunnery]
type = "fire_control"
weapons = ["gun"]
engages = ["structure"]
reaction = "0s"
[components.missiles]
type = "fire_control"
weapons = ["lance"]
engages = ["aircraft"]
reaction = "0s"
directors = ["dish"]
director_turret = { rate = "60deg/s", azimuth = ["-75deg", "75deg"], elevation = ["-10deg", "80deg"], base = "gun" }
"#;

const TOWER_MODEL: &str = "file = 'none.glb'\n[mounts]\ngun = { at = [0, 1.8, -2] }\nlance = { at = [1, 2.5, 3] }\ndish = { at = [0, 3, 5] }";

/// Tower at the origin with a target for its gun and one for its missile, each in a direction to the right of north.
fn tower(text: &str, house: Option<f64>, drone: Option<f64>) -> (World, UnitId, [usize; 3]) {
    let mut library = arsenal(BOAT);
    add_model(&mut library, "test:tower", TOWER_MODEL);
    add_unit(&mut library, "test:tower", text);
    let at = |degrees: f64| DVec3::new(degrees.to_radians().sin(), 0.0, -degrees.to_radians().cos()) * 3000.0;
    let place = |name: &str, unit: &str| enemy(name, unit, "[90000, 90000]");
    let text = format!("[units.tower]\nunit = 'test:tower'\nside = 'red'\nstart = {{ at = [0, 0] }}\n{}{}", place("house", "test:box"), place("drone", "test:target"));
    let mut w = try_world(library, "test:sea", &text, 1).unwrap();
    for (name, degrees, height) in [("house", house, 1.0), ("drone", drone, 300.0)] {
        if let Some(degrees) = degrees {
            let unit = id(&w, name);
            put(&mut w, unit, at(degrees).with_y(height), DVec3::ZERO);
        }
    }
    let tower = id(&w, "tower");
    let parts = ["gun", "lance", "dish"].map(|n| part(&w, tower, n));
    (w, tower, parts)
}

#[test]
fn a_barrel_turns_about_its_pivot() {
    let (mut w, tower, [gun, ..]) = tower(TOWER, Some(90.0), None);
    assert!(w.get(tower).unwrap().muzzle(gun).0.distance(DVec3::new(0.0, 1.8, -2.0)) < 1e-9);
    let mut left = None;
    run(&mut w, 6.0, |w| {
        show_all(w, "red");
        let shell = w.events().iter().find_map(|e| if let Event::Launched { unit, .. } = e { Some(*unit) } else { None });
        left = left.or(shell.and_then(|s| w.get(s)).map(|s| (s.position, s.velocity)));
    });
    // The muzzle is 5.5 m in front of the axis, which is 3.5 m behind the origin.
    let side = DVec3::new(5.5, 1.8, 3.5);
    let (at, direction) = w.get(tower).unwrap().muzzle(gun);
    assert!(at.distance(side) < 0.2 && direction.angle_between(DVec3::X) < 0.04, "muzzle at {at} along {direction}");
    let (from, velocity) = left.expect("a shot");
    // The shell has flown for one step when the test sees it.
    assert!((from - velocity / 120.0).distance(side) < 0.3 && velocity.normalize().dot(DVec3::X) > 0.99, "left at {from} with {velocity}");
    assert!((w.lay(tower, gun).unwrap().from - at).length() < 1e-9);
}

#[test]
fn a_carried_launcher_turns_with_its_base() {
    let (mut w, unit, [gun, lance, dish]) = tower(TOWER, None, Some(90.0));
    let angle = |w: &World, i: usize| w.get(unit).unwrap().equipment[i].azimuth.to_degrees();
    let mut events = vec![];
    for _ in 0..70 {
        events.extend(run(&mut w, 0.1, |w| show_all(w, "red")));
        assert!((angle(&w, gun) - angle(&w, lance)).abs() < 1e-6, "it cannot turn by itself");
        assert!((angle(&w, gun) - angle(&w, dish)).abs() < 75.1);
    }
    // The gun has nothing to shoot at and turns for the missile.
    assert!((angle(&w, gun) - 90.0).abs() < 0.5 && (angle(&w, dish) - 90.0).abs() < 0.5);
    assert!(shots(&events, unit) > 0);
    let (at, direction) = w.get(unit).unwrap().muzzle(lance);
    assert!(at.distance(DVec3::new(0.5, 2.5, 4.5)) < 0.05 && direction.x > 0.98, "the launcher at {at} points along {direction}");

    // With a target of its own the gun decides, and the missile waits until it is over.
    let (mut w, ..) = tower(TOWER, Some(0.0), Some(120.0));
    let events = run(&mut w, 8.0, |w| show_all(w, "red"));
    let by = |events: &[(f64, Event)], i: usize| events.iter().filter(|(_, e)| matches!(e, Event::Launched { component, .. } if *component == i)).count();
    assert!(angle(&w, gun).abs() < 1.0 && angle(&w, lance).abs() < 1.0 && by(&events, gun) > 0 && by(&events, lance) == 0);
    assert!((angle(&w, dish) - 75.0).abs() < 1.0, "the dish turns as far as it can: {:.1}", angle(&w, dish));
    let house = id(&w, "house");
    put(&mut w, house, DVec3::splat(90_000.0), DVec3::ZERO);
    let events = run(&mut w, 8.0, |w| show_all(w, "red"));
    assert!((angle(&w, lance) - 120.0).abs() < 1.0 && by(&events, lance) > 0);

    // A human who uses the missile comes before the target of the gun.
    let (mut w, unit, _) = tower(TOWER, Some(0.0), Some(120.0));
    let (red, drone) = (w.side("red").unwrap(), id(&w, "drone"));
    let contact = w.observe(red, drone);
    order(&mut w, unit, &[Order::Drive(Drive::default()), Order::Target(contact), Order::Launch("lance".into())]);
    run(&mut w, 4.9, |w| show_all(w, "red"));
    assert!((angle(&w, lance) - 120.0).abs() < 1.0);
}

#[test]
fn a_base_must_have_a_turret_of_its_own() {
    // A name that does not exist, the dish itself, and a launcher that is carried as well.
    for (base, reason) in [("mast", "the unit has no component \"mast\""), ("dish", "is carried by"), ("lance", "the component \"lance\" is carried by \"gun\"")] {
        let mut library = arsenal(BOAT);
        add_model(&mut library, "test:tower", TOWER_MODEL);
        add_unit(&mut library, "test:tower", &TOWER.replace("\"80deg\"], base = \"gun\"", &format!("\"80deg\"], base = \"{base}\"")));
        let error = format!("{:#}", kazakiri_sim::Kinds::new(&library).err().expect("an error"));
        assert!(error.contains("components.missiles.director_turret.base: ") && error.contains(reason) && error.contains("possible are gun"), "{error}");
    }
}

#[test]
fn equal_seeds_and_commands_give_equal_worlds() {
    let go = |seed: u64| {
        let library = arsenal(&format!("{}{CONTROL}", BOAT.replace("interval = \"2s\"", "interval = \"2s\"\nspread = \"0.2deg\"")));
        let boats: String = (0..4).map(|i| format!("[units.r{i}]\nunit = 'test:boat'\nside = 'red'\nstart = {{ at = [{}, 0], speed = '20kt' }}\norders = {{ attack = ['b{i}'] }}\n[units.b{i}]\nunit = 'test:boat'\nside = 'blue'\nstart = {{ at = [{}, 9000], heading = '180deg' }}\norders = {{ attack = ['r{i}'] }}\n", i * 300, i * 200)).collect();
        let mut w = try_world(library, "test:sea", &boats, seed).unwrap();
        let boat = id(&w, "r0");
        let mut prints = vec![];
        for i in 0..24_000 {
            if i % 6 == 0 {
                show_all(&mut w, "red");
                show_all(&mut w, "blue");
            }
            let commands = match i {
                1200 => vec![Order::Drive(Drive { throttle: 0.6, turn: 0.3, brake: false }), Order::Aim(Some(DVec3::new(0.2, -0.002, -1.0)))],
                6000 => vec![Order::Fire("gun".into(), true), Order::Defend(Defence::Hold)],
                _ if i > 6000 && i % 240 == 0 => vec![Order::Launch("cannon".into())],
                _ => vec![],
            };
            order(&mut w, boat, &commands);
            if i % 600 == 0 {
                prints.extend(w.units().iter().map(|u| (u.id, u.position.x.to_bits(), u.position.z.to_bits(), u.health.to_bits(), u.equipment.iter().map(|e| e.count).collect::<Vec<_>>())));
            }
        }
        prints
    };
    let first = go(3);
    assert!(first == go(3) && first != go(4));
}
