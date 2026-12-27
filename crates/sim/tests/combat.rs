//! Ships, launches, guns, fire control and damage, measured in numbers.

mod support;

use kazakiri_data::unit::{Class, Motion};
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::{DQuat, DVec3};
use kazakiri_sim::unit::MotionState;
use kazakiri_sim::{Command, Event, Order, UnitId, World};
use support::*;

const DESTROYER: &str = "[units.ship]\nunit = 'std:destroyer'\nside = 'red'\n";
/// The ship at rest without its own radars, so that it knows only what a test shows it.
const DARK: &str = "start = { at = [0, 0] }\norders = { switches = { air_radar = false, surface_radar = false, sea_radar = false, lookout = false } }\n";
const FIGHTER:&str = "[units.jet]\nunit = 'std:interceptor'\nside = 'blue'\n";

fn heading_of(world: &World, id: UnitId) -> f64 {
    let f = world.get(id).unwrap().forward();
    f.x.atan2(-f.z)
}

fn exploded(events: &[(f64, Event)]) -> Vec<(f64, DVec3, bool)> {
    events.iter().filter_map(|(t, e)| if let Event::Exploded { at, on_water, .. } = e { Some((*t, *at, *on_water)) } else { None }).collect()
}

fn launches(events: &[(f64, Event)], by: UnitId) -> Vec<(f64, UnitId)> {
    events.iter().filter_map(|(t, e)| if let Event::Launched { by: b, unit, .. } = e { (*b == by).then_some((*t, *unit)) } else { None }).collect()
}

#[test]
fn ship_reaches_its_speed_in_the_stated_time_and_turns_with_the_stated_radius() {
    let mut w = world(&format!("{DESTROYER}start = {{ at = [0, 0] }}\norders = {{ route = 'far' }}\n[routes.far]\npoints = [[0, 200000]]\nspeed = '31kt'"));
    let ship = id(&w, "ship");
    let Motion::Ship(spec) = w.get(ship).unwrap().kind.def.motion.clone() else { panic!() };
    // The ship notices its first order within a second.
    run(&mut w, *spec.response + 1.0, |_| {});
    let share = w.get(ship).unwrap().velocity.length() / *spec.max_speed;
    assert!((share - 0.9).abs() < 0.02, "{share:.3} of the speed after the response time");
    run(&mut w, 200.0, |_| {});
    assert!((w.get(ship).unwrap().velocity.length() / *spec.max_speed - 1.0).abs() < 0.01);

    let full_right = |w: &mut World| {
        let MotionState::Ship(s) = &mut w.get_mut(ship).unwrap().motion else { panic!() };
        s.course = s.heading + 2.0;
    };
    w.get_mut(ship).unwrap().orders = Default::default();
    run(&mut w, 60.0, full_right);
    let (a, h) = (w.get(ship).unwrap().position, heading_of(&w, ship));
    let mut leans = 0.0f64;
    let mut turned = 0.0;
    let mut last = h;
    while turned < std::f64::consts::PI {
        run(&mut w, 0.1, full_right);
        let now = heading_of(&w, ship);
        turned += (now - last).rem_euclid(std::f64::consts::TAU);
        last = now;
        leans = leans.max((w.get(ship).unwrap().attitude * DVec3::X).y.asin().to_degrees());
    }
    let radius = a.distance(w.get(ship).unwrap().position) / 2.0;
    assert!((radius / *spec.turning_radius - 1.0).abs() < 0.03, "turns with {radius:.0} m");
    assert!((1.0..10.0).contains(&leans), "leans {leans:.1} degrees out of the turn");
    let speed = w.get(ship).unwrap().velocity.length() / *spec.max_speed;
    assert!((0.7..0.8).contains(&speed), "keeps {speed:.2} of its speed in the turn");
}

/// Runs a ship and returns the shallowest water under it and its position at the end.
fn voyage(map: &str, text: &str, seconds: f64) -> (f64, World, UnitId) {
    let mut library = library();
    add_map(&mut library, "test:land", map);
    let mut w = try_world(library, "test:land", text, 1).unwrap();
    let ship = id(&w, "ship");
    let mut shallowest = f64::MAX;
    run(&mut w, seconds, |w| {
        let u = w.get(ship).unwrap();
        for end in [-70.0, 0.0, 70.0] {
            let p = u.place(DVec3::Z * end);
            shallowest = shallowest.min(-w.terrain.ground(p.x, p.z));
        }
    });
    (shallowest, w, ship)
}

#[test]
fn ship_goes_around_an_island() {
    let map = "name = 'Island'\nsize = '40km'\n[layers.rock]\ntype = 'island'\nat = [0, 8000]\nradius = '2.5km'\npeak = '200m'";
    let text = format!("{DESTROYER}start = {{ at = [0, 0], speed = '28kt' }}\norders = {{ route = 'past' }}\n[routes.past]\npoints = [[0, 16000]]\nspeed = '28kt'");
    let (shallowest, w, ship) = voyage(map, &text, 1700.0);
    assert!(w.terrain.ground(0.0, -8000.0) > 10.0, "the island lies on the direct way");
    assert!(shallowest > 8.0, "only {shallowest:.1} m of water");
    let end = w.get(ship).unwrap();
    assert!(end.position.distance(DVec3::new(0.0, 4.0, -16000.0)) < 1500.0, "ended at {:?}", end.position);
}

#[test]
fn ship_stops_in_front_of_land_without_a_way_out() {
    // A lagoon that is too narrow to turn in.
    let map = "name = 'Lagoon'\nsize = '40km'\n[layers.land]\ntype = 'plateau'\nat = [0, 0]\nradius = '15km'\nheight = '20m'\nblend = '500m'\n[layers.hole]\ntype = 'plateau'\nat = [0, 0]\nradius = '600m'\nheight = '-45m'\nblend = '100m'";
    let text = format!("{DESTROYER}start = {{ at = [0, 0], speed = '10kt' }}\norders = {{ route = 'out' }}\n[routes.out]\npoints = [[0, 16000]]\nspeed = '10kt'");
    // It goes back and forth until the bow gets no closer to the way out.
    let (shallowest, w, ship) = voyage(map, &text, 2100.0);
    let u = w.get(ship).unwrap();
    assert!(shallowest > 5.1, "only {shallowest:.1} m of water");
    assert!(u.alive() && u.velocity.length() < 0.3, "still moves at {:.2} m/s", u.velocity.length());
}

#[test]
fn destroyed_ship_sinks_and_disappears() {
    let mut w = world(&format!("{DESTROYER}start = {{ at = [0, 0], speed = '20kt' }}"));
    let ship = id(&w, "ship");
    let Motion::Ship(spec) = w.get(ship).unwrap().kind.def.motion.clone() else { panic!() };
    w.get_mut(ship).unwrap().health = 50.0;
    let mut bomb = None;
    let events = run(&mut w, 1.5, |w| bomb = bomb.or_else(|| Some(drop_bomb(w, "red", DVec3::new(0.0, 30.0, 0.0)))));
    let start = events.iter().find(|(_, e)| matches!(e, Event::Destroyed { unit, .. } if *unit == ship)).expect("the ship is destroyed").0;
    assert!(w.get(ship).unwrap().equipment.iter().all(|e| !e.active()), "a wreck uses no equipment");
    run(&mut w, *spec.sinks_in * 0.6, |_| {});
    let u = w.get(ship).unwrap();
    let list = (u.attitude * DVec3::Y).angle_between(DVec3::Y).to_degrees();
    assert!(list > 15.0 && u.position.y < 0.0, "lists {list:.0} degrees at {:.0} m", u.position.y);
    let mut highest = f64::MAX;
    let events = run(&mut w, *spec.sinks_in * 0.5, |w| {
        if let Some(u) = w.get(ship) {
            let h = &u.kind.hull;
            let corners = [h.low, h.high, DVec3::new(h.low.x, h.high.y, h.low.z), DVec3::new(h.high.x, h.high.y, h.low.z), DVec3::new(h.low.x, h.high.y, h.high.z)];
            highest = corners.iter().map(|c| u.place(*c).y).fold(f64::MIN, f64::max);
        }
    });
    let gone = events.iter().find(|(_, e)| matches!(e, Event::Gone { unit, .. } if *unit == ship)).expect("the wreck disappears").0;
    assert!((gone - start - *spec.sinks_in).abs() < 0.1, "gone after {:.1} s", gone - start);
    assert!(highest < 0.0, "the wreck still stood {highest:.0} m above the water");
    assert!(w.get(ship).is_none());
}

#[test]
fn a_wreck_stops_at_the_ground() {
    let mut library = library();
    add_map(&mut library, "test:shore", "name = 'Shore'\nsize = '20km'\n[layers.land]\ntype = 'plateau'\nat = [0, 3000]\nradius = '1km'\nheight = '40m'\nblend = '300m'");
    let mut w = try_world(library, "test:shore", &format!("{DESTROYER}start = {{ at = [0, 1500], speed = '15m/s' }}"), 1).unwrap();
    let ship = id(&w, "ship");
    let Motion::Ship(spec) = w.get(ship).unwrap().kind.def.motion.clone() else { panic!() };
    w.get_mut(ship).unwrap().health = 1.0;
    let mut bomb = None;
    let (mut deepest, mut way) = (f64::MAX, 0.0f64);
    run(&mut w, *spec.sinks_in, |w| {
        bomb = bomb.or_else(|| Some(drop_bomb(w, "red", DVec3::new(0.0, 30.0, -1500.0))));
        let Some(u) = w.get(ship).filter(|u| !u.alive()) else { return };
        way = way.max(-u.position.z - 1500.0);
        // Middle of the keel, while the ends dip deeper because the wreck leans.
        let keel = u.position.y - u.kind.center.y - *spec.draft;
        deepest = deepest.min(keel - w.terrain.ground(u.position.x, u.position.z));
    });
    assert!(way > 100.0, "slid {way:.0} m");
    assert!(deepest > -0.5, "{deepest:.1} m under the ground after {way:.0} m");
}

/// Adds a resting explosive that belongs to a side and goes off after a second.
fn drop_bomb(w: &mut World, side_of_victims: &str, at: DVec3) -> UnitId {
    let side = w.side(if side_of_victims == "red" { "blue" } else { "red" });
    w.insert(&"test:bomb".into(), side, at, DVec3::ZERO).unwrap()
}

#[test]
fn missiles_leave_different_mounts_with_the_velocity_of_the_aircraft() {
    let mut w = world(&format!("{FIGHTER}start = {{ at = [0, 0], altitude = '1000m', speed = '240m/s' }}\n{DESTROYER}start = {{ at = [0, 30000] }}"));
    let (jet, ship) = (id(&w, "jet"), id(&w, "ship"));
    let blue = w.side("blue").unwrap();
    let contact = w.observe(blue, ship);
    let order = |order: Order| Command { unit: jet, order };
    w.step(&[order(Order::Fly(kazakiri_sim::Controls { aim: Some(DVec3::NEG_Z), lever: 0.8, gear: false, ..Default::default() })), order(Order::Target(contact)), order(Order::Launch("gannet".into()))]);
    let mut released = vec![];
    let mut collect = |w: &World| {
        for e in w.events() {
            if let Event::Launched { unit, .. } = e {
                let (m, j) = (w.get(*unit).unwrap(), w.get(jet).unwrap());
                released.push((j.local(m.position), m.velocity, j.velocity, m.launch.unwrap(), w.time()));
            }
        }
    };
    collect(&w);
    let mut refused = 0;
    for _ in 0..400 {
        w.observe(blue, ship);
        w.step(&[order(Order::Launch("gannet".into()))]);
        collect(&w);
        refused += w.events().iter().filter(|e| matches!(e, Event::Refused { reason: Refusal::NotReady, .. })).count();
    }
    assert_eq!(released.len(), 3, "one every 1.5 s");
    assert!(refused > 300);
    let kind = &w.get(jet).unwrap().kind;
    let mounts = &kind.equipment[kind.component("gannet").unwrap()].mounts;
    for (i, (place, velocity, carrier, launch, time)) in released.iter().enumerate() {
        assert!(place.distance(mounts[i].at) < 2.5, "missile {i} left at {place}, not at {}", mounts[i].at);
        assert!((velocity.length() - carrier.length() - 10.0).abs() < 0.5, "missile {i}: {velocity} from {carrier}");
        let goal = launch.target.unwrap();
        assert!(launch.by == jet && (launch.time - time).abs() < 0.02 && goal.contact == contact && goal.at.distance(DVec3::new(0.0, 4.0, -30000.0)) < 1.0);
    }
    assert!(released[0].0.x < 0.0 && released[1].0.x > 0.0);
    assert_eq!(w.get(jet).unwrap().equipment[part(&w, jet, "gannet")].count, 1);
}

#[test]
fn impossible_launches_name_their_reason() {
    let mut w = world(&format!("{FIGHTER}start = {{ at = [0, 0], altitude = '1000m', speed = '240m/s' }}\n{DESTROYER}start = {{ at = [0, 30000] }}"));
    let (jet, ship) = (id(&w, "jet"), id(&w, "ship"));
    let gannet = part(&w, jet, "gannet");
    assert_eq!(w.can_launch(jet, gannet), Err(Refusal::NoTarget));
    assert_eq!(w.can_launch(jet, part(&w, jet, "radar")), Err(Refusal::Unknown));
    assert_eq!(w.can_launch(jet, part(&w, jet, "chaff")), Ok(()));
    let blue = w.side("blue").unwrap();
    let mut at = |north: f64| {
        put(&mut w, ship, DVec3::new(0.0, 4.0, -north), DVec3::ZERO);
        let contact = w.observe(blue, ship);
        w.get_mut(jet).unwrap().target = contact;
        w.can_launch(jet, gannet)
    };
    assert_eq!((at(3000.0), at(30_000.0), at(50_000.0), at(20_000.0)), (Err(Refusal::TooClose), Ok(()), Err(Refusal::TooFar), Ok(())));
    w.get_mut(jet).unwrap().equipment[gannet].count = 0;
    assert_eq!(w.can_launch(jet, gannet), Err(Refusal::Empty));
    w.get_mut(jet).unwrap().equipment[gannet].working = false;
    assert_eq!(w.can_launch(jet, gannet), Err(Refusal::Broken));
    w.step(&[Command { unit: jet, order: Order::Launch("cannon".into()) }]);
    assert!(w.events().iter().any(|e| matches!(e, Event::Refused { reason: Refusal::Unknown, .. })));
}

const BATTERY: &str = "[units.battery]\nunit = 'test:battery'\nside = 'red'\nstart = { at = [0, 0] }\n";

fn drone(name: &str) -> String {
    format!("[units.{name}]\nunit = 'test:target'\nside = 'blue'\nstart = {{ at = [0, 90000] }}\n")
}

/// Battery and targets at the given places, which close in on it slowly.
fn battery(places: &[DVec3], orders: &str) -> (World, UnitId, Vec<UnitId>) {
    let names = ["a", "b", "c", "d"];
    let drones: String = names[..places.len()].iter().map(|n| drone(n)).collect();
    let mut w = world(&format!("{BATTERY}{orders}\n{drones}"));
    let ids: Vec<UnitId> = names[..places.len()].iter().map(|n| id(&w, n)).collect();
    for (unit, place) in ids.iter().zip(places) {
        put(&mut w, *unit, *place, -place.normalize() * 50.0);
    }
    let b = id(&w, "battery");
    put(&mut w, b, DVec3::Y * 5.0, DVec3::ZERO);
    (w, b, ids)
}

/// Keeps every missile of a unit on its way without letting it arrive.
fn hold_missiles(w: &mut World, by: UnitId) {
    hold_missiles_since(w, by, 0.0);
}

/// Like `hold_missiles` for those released after a time.
fn hold_missiles_since(w: &mut World, by: UnitId, time: f64) {
    let from = w.get(by).unwrap().position;
    let flying: Vec<(UnitId, DVec3)> = w.units().iter().filter(|u| u.launch.is_some_and(|l| l.by == by && l.time >= time)).filter_map(|u| Some((u.id, u.launch?.target?.at))).collect();
    for (missile, target) in flying {
        put(w, missile, from.lerp(target, 0.5) + DVec3::Y * 50.0, (target - from).normalize() * 100.0);
    }
}

#[test]
fn launcher_turns_at_its_rate_and_fires_only_when_aligned() {
    // 90 degrees to the right at 30 degrees per second take three seconds.
    let (mut w, b, _) = battery(&[DVec3::new(8000.0, 4000.0, 0.0)], "");
    let rail = part(&w, b, "rail");
    let mut angles = vec![];
    let events = run(&mut w, 6.0, |w| {
        show_all(w, "red");
        hold_missiles(w, b);
        angles.push(w.get(b).unwrap().equipment[rail].azimuth.to_degrees());
    });
    assert!((angles[120] - 30.0).abs() < 2.0 && (angles[240] - 60.0).abs() < 2.0, "{:.1} and {:.1} degrees", angles[120], angles[240]);
    let first = launches(&events, b)[0];
    assert!((first.0 - 4.0).abs() < 0.1, "the reaction time of 4 s is longer than the turn: {:.2} s", first.0);

    // The limit of 120 degrees keeps a target at 143 degrees out of reach.
    let (mut w, b, _) = battery(&[DVec3::new(6000.0, 5000.0, 8000.0)], "");
    let events = run(&mut w, 10.0, |w| show_all(w, "red"));
    assert_eq!(launches(&events, b).len(), 0);
}

#[test]
fn missile_leaves_a_turned_launcher_toward_the_target() {
    let place = DVec3::new(-6000.0, 5000.0, -6000.0);
    let (mut w, b, _) = battery(&[place], "");
    for _ in 0..1200 {
        show_all(&mut w, "red");
        w.step(&[]);
        if let Some(Event::Launched { unit, .. }) = w.events().iter().find(|e| matches!(e, Event::Launched { .. })) {
            let m = w.get(*unit).unwrap();
            assert!((m.velocity.length() - 40.0).abs() < 1.0);
            assert!(m.velocity.angle_between(place).to_degrees() < 4.0 && m.forward().angle_between(place).to_degrees() < 4.0, "leaves along {}", m.velocity);
            assert_eq!(m.launch.unwrap().by, b);
            return;
        }
    }
    panic!("no launch");
}

#[test]
fn fire_control_waits_for_its_reaction_and_respects_the_salvo() {
    let (mut w, b, targets) = battery(&[DVec3::new(0.0, 3000.0, -9000.0)], "");
    run(&mut w, 2.0, |_| {});
    let seen = w.time();
    let events = run(&mut w, 20.0, |w| {
        show_all(w, "red");
        hold_missiles(w, b);
    });
    let shots = launches(&events, b);
    assert_eq!(shots.len(), 2, "one salvo while the result is open");
    assert!((shots[0].0 - seen - 4.0).abs() < 0.1, "first shot {:.2} s after the detection", shots[0].0 - seen);
    assert!((shots[1].0 - shots[0].0 - 1.0).abs() < 0.1, "second shot after {:.2} s", shots[1].0 - shots[0].0);

    // Both missiles miss: they fall into the sea, and the next salvo follows after a look at the result.
    for (_, missile) in &shots {
        put(&mut w, *missile, DVec3::new(500.0, -1.0, 500.0), DVec3::NEG_Y);
    }
    let missed = w.time();
    let events = run(&mut w, 10.0, |w| {
        show_all(w, "red");
        hold_missiles_since(w, b, missed);
    });
    let again = launches(&events, b);
    assert_eq!(again.len(), 2);
    assert!((1.0..3.0).contains(&(again[0].0 - missed)), "next salvo after {:.1} s", again[0].0 - missed);

    // Nobody shoots at a wreck.
    w.get_mut(targets[0]).unwrap().health = 1.0;
    let hit = w.time();
    put(&mut w, again[0].1, DVec3::new(0.0, 3000.0, -9000.0), DVec3::NEG_Z);
    let events = run(&mut w, 15.0, |w| show_all(w, "red"));
    assert!(w.get(targets[0]).is_none_or(|u| !u.alive()));
    assert_eq!(launches(&events, b).len(), 0, "shots after the kill at {hit:.0} s");
}

/// Targets of the launches of a battery, in order and without repetitions.
fn targets_of(w: &World, by: UnitId) -> Vec<DVec3> {
    let mut all: Vec<DVec3> = vec![];
    for u in w.units().iter().filter(|u| u.launch.is_some_and(|l| l.by == by)) {
        let at = u.launch.unwrap().target.unwrap().at;
        if !all.iter().any(|p| p.distance(at) < 2000.0) {
            all.push(at);
        }
    }
    all
}

#[test]
fn channels_take_the_most_dangerous_targets_and_keep_them() {
    let places = [DVec3::new(0.0, 3000.0, -16000.0), DVec3::new(3000.0, 2000.0, -7000.0), DVec3::new(-3000.0, 2000.0, -9000.0)];
    let (mut w, b, _) = battery(&places, "");
    run(&mut w, 20.0, |w| {
        show_all(w, "red");
        hold_missiles(w, b);
    });
    let engaged = targets_of(&w, b);
    assert_eq!(engaged.len(), 2, "two channels");
    assert!(engaged[0].distance(places[1]) < 1500.0 && engaged[1].distance(places[2]) < 1500.0, "{engaged:?}");
    // The far target gets its turn when a channel becomes free.
    let near = id(&w, "b");
    w.get_mut(near).unwrap().health = 0.5;
    let missile = w.units().iter().find(|u| u.launch.is_some_and(|l| l.target.unwrap().at.distance(places[1]) < 1500.0)).unwrap().id;
    put(&mut w, missile, places[1], DVec3::NEG_Z);
    w.step(&[]);
    let events = run(&mut w, 8.0, |w| {
        show_all(w, "red");
        hold_missiles(w, b);
    });
    assert!(w.get(near).is_none());
    let shots = launches(&events, b);
    assert_eq!(shots.len(), 2);
    assert!(w.get(shots[0].1).unwrap().launch.unwrap().target.unwrap().at.distance(places[0]) < 2500.0);
}

#[test]
fn missiles_come_before_aircraft() {
    let (mut w, b, ids) = battery(&[DVec3::new(0.0, 3000.0, -9000.0), DVec3::new(2000.0, 3000.0, -9000.0)], "");
    let blue = w.get(ids[0]).unwrap().side;
    let place = DVec3::new(-2000.0, 3000.0, -9000.0);
    let dart = w.insert(&"test:dart".into(), blue, place, DVec3::new(0.0, 0.0, 50.0)).unwrap();
    let events = run(&mut w, 4.3, |w| {
        put(w, dart, place, -place.normalize() * 50.0);
        show_all(w, "red");
        hold_missiles(w, b);
    });
    let first = launches(&events, b)[0].1;
    assert!(w.get(first).unwrap().launch.unwrap().target.unwrap().at.distance(place) < 100.0);
}

#[test]
fn hold_fire_silences_everything_but_ordered_attacks() {
    let places = [DVec3::new(0.0, 3000.0, -9000.0), DVec3::new(2000.0, 3000.0, -7000.0)];
    let (mut w, b, _) = battery(&places, "orders = { hold_fire = true }");
    let events = run(&mut w, 10.0, |w| show_all(w, "red"));
    assert_eq!(launches(&events, b).len(), 0);
    let (mut w, b, _) = battery(&places, "orders = { hold_fire = true, attack = ['a'] }");
    run(&mut w, 15.0, |w| {
        show_all(w, "red");
        hold_missiles(w, b);
    });
    let engaged = targets_of(&w, b);
    assert!(engaged.len() == 1 && engaged[0].distance(places[0]) < 1500.0, "{engaged:?}");
}

#[test]
fn an_ordered_attack_counts_whoever_the_target_belongs_to() {
    for (orders, shot) in [("", false), ("orders = { attack = ['ferry'] }", true)] {
        // The seeker of the missile and its fuse have to accept the target as well.
        let mut library = library();
        let homing = "name = 'Homing'\nclass = 'missile'\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'missile', stages = [{ acceleration = '15g', time = '30s', speed = '600m/s' }], drag = 0.0001, max_load = 30, lifetime = '60s' }\n[components.eye]\ntype = 'radar'\nrole = 'seeker'\nband = 'X'\nrange = '20km'\nperiod = '0.1s'\n[components.head]\ntype = 'warhead'\ndamage = 100\nradius = '50m'\nfuse = '10m'\n[logic]\nsteer = { block = 'guide', input = 'eye.track', law = { pro_nav = 4 } }";
        add_unit(&mut library, "test:dart", homing);
        let mission = format!("[sides.green]\nname = 'Green'\ncolor = '#00ff00'\n{BATTERY}{orders}\n[units.ferry]\nunit = 'test:target'\nside = 'green'\nstart = {{ at = [0, 90000] }}\n");
        let mut w = try_world(library, "test:sea", &mission, 1).unwrap();
        let (battery, ferry, red) = (id(&w, "battery"), id(&w, "ferry"), w.side("red").unwrap());
        put(&mut w, battery, DVec3::Y * 5.0, DVec3::ZERO);
        put(&mut w, ferry, DVec3::new(0.0, 3000.0, -9000.0), DVec3::X * 60.0);
        let events = run(&mut w, 25.0, |w| {
            let p = w.get(ferry).unwrap().position;
            put(w, ferry, p + DVec3::X * 60.0 * kazakiri_sim::STEP, DVec3::X * 60.0);
            w.observe(red, ferry);
        });
        assert_eq!(!launches(&events, battery).is_empty(), shot, "with {orders:?}");
        let hits = events.iter().filter(|(_, e)| matches!(e, Event::Damaged { unit, .. } if *unit == ferry)).count();
        assert_eq!(hits > 0, shot, "with {orders:?}");
    }
}

#[test]
fn far_more_dangerous_targets_replace_engaged_ones() {
    // Two distant targets hold both channels until others arrive that are close and fast.
    let engaged_after = |place: DVec3, speed: f64| {
        let places = [DVec3::new(0.0, 3000.0, -17000.0), DVec3::new(3000.0, 3000.0, -17000.0), DVec3::new(0.0, 90_000.0, 0.0)];
        let (mut w, b, ids) = battery(&places, "");
        run(&mut w, 8.0, |w| {
            show_all(w, "red");
            hold_missiles(w, b);
        });
        assert_eq!(targets_of(&w, b).len(), 2);
        let late = w.time();
        run(&mut w, 8.0, |w| {
            put(w, ids[2], place, -place.normalize() * speed);
            show_all(w, "red");
            hold_missiles(w, b);
        });
        let shots = w.units().iter().filter(|u| u.launch.is_some_and(|l| l.by == b && l.time > late && l.target.unwrap().at.distance(place) < 100.0)).count();
        shots > 0
    };
    assert!(engaged_after(DVec3::new(-2000.0, 1500.0, -5000.0), 300.0), "the near target is left alone");
    assert!(!engaged_after(DVec3::new(-3000.0, 3000.0, -14000.0), 50.0), "a target that is hardly more dangerous takes a channel");
}

#[test]
fn a_loss_is_known_only_to_those_who_see_it() {
    let link = |net: &str| format!("[components.link]\ntype = 'datalink'\nnet = '{net}'\nrange = '99km'\n");
    let radar = "[components.eye]\ntype = 'radar'\nband = 'X'\nrange = '40km'\n";
    // Launches of a battery at a target that is destroyed out of its sight, or in sight of a radar on its net.
    let shots = |own: &str, dies: bool| {
        let mut library = library();
        add_unit(&mut library, "test:battery", &format!("{}\n{own}", text_of("test:battery")));
        add_unit(&mut library, "test:post", &format!("name = 'Post'\nclass = 'structure'\nsignature = {{ front = '1m2', side = '1m2', rear = '1m2' }}\nmotion = {{ type = 'fixed' }}\n{radar}{}", link("one")));
        let mut w = try_world(library, "test:sea", &format!("{BATTERY}[units.post]\nunit = 'test:post'\nside = 'red'\nstart = {{ at = [900, 0] }}\n{}", drone("a")), 1).unwrap();
        let (b, a, red) = (id(&w, "battery"), id(&w, "a"), w.side("red").unwrap());
        put(&mut w, a, DVec3::new(0.0, 3000.0, -9000.0), DVec3::ZERO);
        w.observe(red, a);
        run(&mut w, 3.8, |_| {});
        if dies {
            w.get_mut(a).unwrap().health = 1.0;
            let dart = w.insert(&"test:dart".into(), Some(red), DVec3::new(0.0, 3000.0, -9000.0), DVec3::ZERO).unwrap();
            // Its fuse is armed at once.
            w.get_mut(dart).unwrap().born -= 2.0;
        }
        let events = run(&mut w, 5.0, |_| {});
        assert_eq!(w.get(a).is_none(), dies);
        launches(&events, b).len()
    };
    let linked = link("one");
    assert!(shots("", false) > 0 && shots("", true) == shots("", false), "nobody tells the battery");
    assert!(shots(&linked, false) > 0 && shots(&linked, true) == 0, "the post reports the loss");
    assert!(shots(radar, false) > 0 && shots(radar, true) == 0, "the battery sees the loss itself");
}

/// A watcher of the red side with the given components, a hostile unit of a class 6 km away or at another distance, and its end after some seconds by a dart that a red unit has launched. Returns whether the watcher and the side still have the contact right after the end and two seconds later.
fn contact_after_the_end(components: &str, class: &str, distance: f64, own: bool) -> [[bool; 2]; 2] {
    let mut library = library();
    let post = |name: &str, class: &str, more: &str| format!("name = '{name}'\nclass = '{class}'\nhealth = 10\nsignature = {{ front = '900m2', side = '900m2', rear = '900m2' }}\nmotion = {{ type = 'fixed', body = ['9m', '9m', '9m'] }}\n{more}");
    add_unit(&mut library, "test:watcher", &post("Watcher", "ship", components));
    add_unit(&mut library, "test:prey", &post("Prey", class, ""));
    let units = "[units.watcher]\nunit = 'test:watcher'\nside = 'red'\nstart = { at = [0, 0] }\n[units.archer]\nunit = 'test:target'\nside = 'red'\nstart = { at = [90000, 0] }\n[units.prey]\nunit = 'test:prey'\nside = 'blue'\nstart = { at = [0, 200000] }\n";
    let mut w = try_world(library, "test:sea", units, 1).unwrap();
    let [watcher, archer, prey] = ["watcher", "archer", "prey"].map(|n| id(&w, n));
    let place = DVec3::new(0.0, 5.0, -distance);
    put(&mut w, prey, place, DVec3::ZERO);
    run(&mut w, 3.0, |_| {});
    assert_eq!(w.known(watcher).len(), 1, "{components} sees the {class}");
    let dart = w.release(&"test:dart".into(), if own { watcher } else { archer }, place, DVec3::ZERO, None).unwrap();
    w.get_mut(dart).unwrap().born -= 2.0;
    w.step(&[]);
    assert!(w.get(prey).is_none_or(|u| !u.alive()));
    let red = w.side("red").unwrap();
    let has = |w: &World| [!w.known(watcher).is_empty(), w.picture(red).contacts.iter().any(|c| c.hostile)];
    let first = has(&w);
    run(&mut w, 2.0, |_| {});
    let second = has(&w);
    run(&mut w, 30.0, |_| {});
    assert_eq!(has(&w), [false; 2], "every contact fades at last");
    [first, second]
}

#[test]
fn a_wreck_is_no_contact_for_those_who_see_it() {
    let optic = "[components.eye]\ntype = 'optic'\nrange = '9km'\n";
    let radar = "[components.eye]\ntype = 'radar'\nband = 'X'\nrange = '20km'\n";
    let gone = [[false; 2]; 2];
    assert_eq!(contact_after_the_end(optic, "ship", 6000.0, false), gone, "an optic sees the fire");
    assert_eq!(contact_after_the_end(radar, "ship", 6000.0, false), [[true; 2]; 2], "a radar only loses the echo of a ship");
    assert_eq!(contact_after_the_end(radar, "aircraft", 6000.0, false), gone, "but sees that an aircraft falls");
    assert_eq!(contact_after_the_end(radar, "ship", 6000.0, true), gone, "the own hit is reported");
    assert_eq!(contact_after_the_end(radar, "ship", 2000.0, false), gone, "the crew sees the smoke");
}

#[test]
fn a_lost_contact_does_not_come_back_with_late_reports() {
    // The post tells of the target with a delay, while the gunner knows already that it is dead.
    let mut library = library();
    let post = "name = 'Post'\nclass = 'structure'\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'fixed' }\n[components.eye]\ntype = 'radar'\nband = 'X'\nrange = '40km'\n";
    let link = |delay: &str| format!("[components.link]\ntype = 'datalink'\nnet = 'one'\nrange = '99km'\ndelay = '{delay}'\n");
    add_unit(&mut library, "test:post", &format!("{post}{}", link("3s")));
    add_unit(&mut library, "test:gunner", &format!("{}{}", post.split("[components.eye]").next().unwrap(), link("0.1s")));
    let mut w = try_world(library, "test:sea", &format!("[units.post]\nunit = 'test:post'\nside = 'red'\nstart = {{ at = [900, 0] }}\n[units.gunner]\nunit = 'test:gunner'\nside = 'red'\nstart = {{ at = [0, 0] }}\n{}", drone("a")), 1).unwrap();
    let (gunner, a) = (id(&w, "gunner"), id(&w, "a"));
    let place = DVec3::new(0.0, 3000.0, -9000.0);
    let hold = |w: &mut World| {
        if w.get(a).is_some() {
            put(w, a, place, DVec3::X * 0.2);
        }
    };
    run(&mut w, 6.0, hold);
    assert_eq!(w.known(gunner).len(), 1);
    w.get_mut(a).unwrap().health = 1.0;
    let dart = w.release(&"test:dart".into(), gunner, place, DVec3::ZERO, None).unwrap();
    w.get_mut(dart).unwrap().born -= 2.0;
    let mut seen = 0;
    run(&mut w, 0.05, hold);
    run(&mut w, 6.0, |w| seen += w.known(gunner).len());
    assert_eq!(seen, 0);
}

#[test]
fn hits_are_felt_from_the_side_of_the_shot() {
    // A target that looks to the north is hit by a dart from the east, and by a bomb that goes off to its south.
    let felt = |kind: &str, at: DVec3, velocity: DVec3| {
        let mut w = world(&drone("a"));
        let (a, red) = (id(&w, "a"), w.side("red"));
        put(&mut w, a, DVec3::Y * 2000.0, DVec3::ZERO);
        let shot = w.insert(&kind.into(), red, at + DVec3::Y * 2000.0, velocity).unwrap();
        w.get_mut(shot).unwrap().born -= 2.0;
        let events = run(&mut w, 1.0, |_| {});
        let from = events.iter().find_map(|(_, e)| if let Event::Damaged { unit, from, .. } = e { (*unit == a).then_some(*from) } else { None });
        from.expect("it is hit").expect("the hit has a direction")
    };
    let (dart, bomb) = (felt("test:dart", DVec3::X * 60.0, DVec3::NEG_X * 600.0), felt("test:bomb", DVec3::Z * 9.0, DVec3::ZERO));
    assert!(dart.dot(DVec3::X) > 0.99 && bomb.dot(DVec3::Z) > 0.95, "{dart} and {bomb}");
}

#[test]
fn guns_leave_unreachable_targets_for_those_in_range() {
    let mut library = library();
    let guard = "name = 'Guard'\nclass = 'structure'\nhealth = 1000\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'fixed' }\n[components.gun]\ntype = 'gun'\nrange = '2km'\nrate = 50\nrounds = 5000\nspeed = '1000m/s'\ndamage = 1\nspread = '0.5deg'\nturret = {}\n[components.brain]\ntype = 'fire_control'\nweapons = ['gun']\nengages = ['aircraft']\nreaction = '0s'";
    add_unit(&mut library, "test:guard", guard);
    let mut w = try_world(library, "test:sea", &format!("[units.guard]\nunit = 'test:guard'\nside = 'red'\nstart = {{ at = [0, 0] }}\n{}{}", drone("far"), drone("near")), 1).unwrap();
    let (guard, far, near) = (id(&w, "guard"), id(&w, "far"), id(&w, "near"));
    let out = DVec3::new(0.0, 500.0, -2400.0);
    let hold = |w: &mut World, place: DVec3| {
        put(w, far, out, DVec3::ZERO);
        put(w, near, place, DVec3::ZERO);
        show_all(w, "red");
    };
    // Angles between the rounds and the line to a place.
    let fired = |events: &[(f64, Event)], place: DVec3| events.iter().filter_map(|(_, e)| if let Event::Fired { from, direction, .. } = e { Some(direction.angle_between(place - *from).to_degrees()) } else { None }).collect::<Vec<_>>();
    let events = run(&mut w, 3.0, |w| hold(w, DVec3::Z * 90_000.0));
    let azimuth = w.get(guard).unwrap().equipment[0].azimuth;
    assert!(fired(&events, out).is_empty() && azimuth.abs() < 0.05 && w.get(guard).unwrap().equipment[0].elevation > 0.1, "the gun follows a target that is about to come into range");
    let place = DVec3::new(0.0, 100.0, 1000.0);
    let shots = fired(&run(&mut w, 6.0, |w| hold(w, place)), place);
    assert!(shots.len() > 50 && shots.iter().all(|angle| *angle < 3.0), "{shots:.1?}");
}

#[test]
fn two_batteries_share_the_targets() {
    let second = "[units.other]\nunit = 'test:battery'\nside = 'red'\nstart = { at = [500, 0] }\n";
    let places = [DVec3::new(0.0, 3000.0, -9000.0)];
    let (mut w, b, _) = battery(&places, &format!("\n{second}"));
    let other = id(&w, "other");
    let events = run(&mut w, 15.0, |w| {
        show_all(w, "red");
        hold_missiles(w, b);
        hold_missiles(w, other);
    });
    assert_eq!((launches(&events, b).len(), launches(&events, other).len()), (2, 0));
}

#[test]
fn out_of_range_targets_are_left_alone() {
    let (mut w, b, _) = battery(&[DVec3::new(0.0, 3000.0, -21000.0), DVec3::new(0.0, 500.0, -600.0)], "");
    let events = run(&mut w, 10.0, |w| show_all(w, "red"));
    assert_eq!(launches(&events, b).len(), 0);
}

#[test]
fn directors_light_up_only_engaged_targets() {
    let mut w = world(&format!("{DESTROYER}{DARK}{}", drone("a")));
    let (ship, a) = (id(&w, "ship"), id(&w, "a"));
    let (fore, aft) = (part(&w, ship, "director_fore"), part(&w, ship, "director_aft"));
    let place = DVec3::new(9000.0, 3000.0, -9000.0);
    put(&mut w, a, place, -place.normalize() * 50.0);
    run(&mut w, 2.0, |_| {});
    let on = |w: &World| [fore, aft].map(|d| w.get(ship).unwrap().equipment[d].on);
    assert_eq!(on(&w), [false, false]);
    let events = run(&mut w, 12.0, |w| {
        show_all(w, "red");
        hold_missiles(w, ship);
    });
    assert_eq!(on(&w), [true, false]);
    assert!((w.get(ship).unwrap().equipment[fore].azimuth.to_degrees() - 45.0).abs() < 1.0);
    assert_eq!(launches(&events, ship).len(), 1);
    // Without a working fire radar the launcher stays silent.
    for d in [fore, aft] {
        w.get_mut(ship).unwrap().equipment[d].working = false;
    }
    let sent = launches(&events, ship)[0].1;
    put(&mut w, sent, DVec3::new(9000.0, -1.0, 0.0), DVec3::NEG_Y);
    let events = run(&mut w, 15.0, |w| show_all(w, "red"));
    assert_eq!(launches(&events, ship).len(), 0);
}

/// Lets missiles fly at the ship again and again from all sides, and returns the share that the guns shoot down before they arrive.
fn gun_defence(error: f64) -> f64 {
    let mut w = world(&format!("{DESTROYER}{DARK}"));
    let ship = id(&w, "ship");
    let (blue, red) = (w.side("blue"), w.side("red").unwrap());
    let shrike = part(&w, ship, "shrike");
    w.get_mut(ship).unwrap().equipment[shrike].count = 0;
    let mut killed = 0;
    let runs = 72;
    let berth = w.get(ship).unwrap().position;
    for run in 0..runs {
        for gun in ["gun_l", "gun_r", "gun_aft"] {
            let i = part(&w, ship, gun);
            w.get_mut(ship).unwrap().equipment[i].count = 1500;
        }
        let start = w.time();
        let side = DQuat::from_rotation_y((run * 35) as f64 * std::f64::consts::PI / 180.0) * DVec3::X;
        let from = side * 6000.0 + DVec3::Y * 10.0;
        let velocity = side * -290.0;
        let missile = w.insert(&"std:gannet".into(), blue, from, velocity).unwrap();
        while w.get(missile).is_some() {
            // The ship does not evade.
            let own = w.get_mut(ship).unwrap();
            (own.position, own.velocity, own.attitude) = (berth, DVec3::ZERO, DQuat::IDENTITY);
            let place = from + velocity * (w.time() - start);
            // The ship is 150 m long.
            if place.dot(side) < 120.0 {
                put(&mut w, missile, DVec3::new(9000.0, -5.0, 9000.0), DVec3::ZERO);
                w.step(&[]);
                break;
            }
            // The side sees the missile beside its true place.
            put(&mut w, missile, place + DVec3::Y * error, velocity);
            w.observe(red, missile);
            put(&mut w, missile, place, velocity);
            w.step(&[]);
            killed += w.events().iter().filter(|e| matches!(e, Event::Destroyed { unit, .. } if *unit == missile)).count();
        }
    }
    assert!(w.get(ship).unwrap().alive());
    killed as f64 / runs as f64
}

#[test]
fn guns_stop_some_missiles_but_not_all() {
    let share = gun_defence(0.0);
    assert!((0.3..0.95).contains(&share), "{share:.2} shot down");
    let blind = gun_defence(60.0);
    assert!(blind < 0.1, "{blind:.2} shot down with a wrong picture");
}

#[test]
fn rounds_hit_as_often_as_spread_and_size_predict() {
    let mut library = library();
    let guard = "name = 'Guard'\nclass = 'structure'\nhealth = 1000\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'fixed' }\n[components.gun]\ntype = 'gun'\nrange = '2km'\nrate = 100\nrounds = 100000\nspeed = '1000m/s'\ndamage = 1\nspread = '0.5deg'\nturret = {}\n[components.brain]\ntype = 'fire_control'\nweapons = ['gun']\nengages = ['aircraft']\nreaction = '0s'";
    add_unit(&mut library, "test:guard", guard);
    let mut w = try_world(library, "test:sea", &format!("[units.guard]\nunit = 'test:guard'\nside = 'red'\nstart = {{ at = [0, 0] }}\n{}", drone("a")), 1).unwrap();
    let (guard, a) = (id(&w, "guard"), id(&w, "a"));
    w.get_mut(a).unwrap().health = 1e9;
    let place = DVec3::new(600.0, 100.0, 0.0);
    put(&mut w, a, place, DVec3::ZERO);
    let events = run(&mut w, 150.0, |w| show_all(w, "red"));
    let count = |wanted: fn(&Event) -> bool| events.iter().filter(|(_, e)| wanted(e)).count();
    let (rounds, hits) = (count(|e| matches!(e, Event::Fired { .. })), count(|e| matches!(e, Event::Damaged { .. })));
    assert!(rounds > 14_000 && w.get(guard).unwrap().equipment[0].count as usize + rounds == 100_000);
    let spread = 0.5f64.to_radians() * place.length();
    let expected = 1.0 - (-w.get(a).unwrap().kind.hull.shadow(place.normalize()) / (std::f64::consts::TAU * spread * spread)).exp();
    let measured = hits as f64 / rounds as f64;
    assert!((measured / expected - 1.0).abs() < 0.2, "{measured:.4} instead of {expected:.4} hits per round");
}

#[test]
fn damage_fades_in_proportion_to_the_distance() {
    let damage_at = |distance: f64| -> f64 {
        let mut w = world(&drone("a"));
        let a = id(&w, "a");
        put(&mut w, a, DVec3::new(0.0, 1000.0, 0.0), DVec3::ZERO);
        let at = DVec3::new(distance + 1.0, 1000.0, 0.0);
        let bomb = drop_bomb(&mut w, "blue", at);
        run(&mut w, 1.5, |w| {
            if w.get(bomb).is_some() {
                put(w, bomb, at, DVec3::ZERO);
            }
        });
        1000.0 - w.get(a).unwrap().health
    };
    for (distance, damage) in [(5.0, 90.0), (25.0, 50.0), (40.0, 20.0), (55.0, 0.0)] {
        let measured = damage_at(distance);
        assert!((measured - damage).abs() < 0.5, "{measured:.1} at {distance} m from the hull");
    }
}

#[test]
fn components_break_in_proportion_to_the_damage_at_their_place() {
    // The damage of the bomb is 100 at the explosion and 0 at 50 m.
    let share = |distance: f64| {
        let mut library = library();
        let post = "name = 'Post'\nclass = 'structure'\nmodel = 'std:destroyer'\nhealth = 100000\nsize = '60m'\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'fixed' }\n[components.eye]\ntype = 'radar'\nmount = 'director_fore'\nband = 'X'\nrange = '1m'";
        add_unit(&mut library, "test:post", post);
        let mut w = try_world(library, "test:sea", "", 1).unwrap();
        let (blue, red) = (w.side("blue"), w.side("red"));
        for i in 0..400 {
            let post = w.insert(&"test:post".into(), blue, DVec3::new(i as f64 * 500.0, 1000.0, 0.0), DVec3::ZERO).unwrap();
            let u = w.get(post).unwrap();
            let at = u.place(u.kind.equipment[0].mounts[0].at) + DVec3::X * distance;
            let bomb = w.insert(&"test:bomb".into(), red, at, DVec3::ZERO).unwrap();
            w.get_mut(bomb).unwrap().born -= 2.0;
        }
        w.step(&[]);
        let lost = w.events().iter().filter(|e| matches!(e, Event::ComponentLost { .. })).count();
        lost as f64 / 400.0
    };
    // Damage of 60 and more is enough for certain, and half of it breaks every second one.
    let (near, middle, far) = (share(18.0), share(35.0), share(45.0));
    assert!(near == 1.0 && (middle - 0.5).abs() < 0.08 && (far - 1.0 / 6.0).abs() < 0.06, "{near:.2}, {middle:.2} and {far:.2} are lost");
}

#[test]
fn explosion_destroys_the_radar_next_to_it_only() {
    let mut w = world(&format!("{DESTROYER}start = {{ at = [0, 0] }}"));
    let ship = id(&w, "ship");
    let (near, far) = (part(&w, ship, "surface_radar"), part(&w, ship, "gun_aft"));
    let mount = |w: &World, i: usize| w.get(ship).unwrap().place(w.get(ship).unwrap().kind.equipment[i].mounts[0].at);
    let at = mount(&w, near) + DVec3::X * 2.0;
    assert!(at.distance(mount(&w, far)) > 50.0);
    drop_bomb(&mut w, "red", at);
    let events = run(&mut w, 1.5, |_| {});
    let lost: Vec<usize> = events.iter().filter_map(|(_, e)| if let Event::ComponentLost { component, .. } = e { Some(*component) } else { None }).collect();
    assert!(lost.contains(&near) && !lost.contains(&far), "{lost:?}");
    let u = w.get(ship).unwrap();
    assert!(u.alive() && !u.equipment[near].active() && u.equipment[far].active());
}

/// Lets a dart pass a target at 1000 m/s with the given distance, and returns the explosions.
fn pass(offset: f64, age: f64) -> (Vec<(f64, DVec3, bool)>, World) {
    let mut w = world(&drone("a"));
    let a = id(&w, "a");
    put(&mut w, a, DVec3::new(0.0, 2000.0, 0.0), DVec3::ZERO);
    run(&mut w, 2.0, |_| {});
    let red = w.side("red");
    let velocity = DVec3::new(0.0, 0.0, -1000.0);
    let start = w.time();
    let from = DVec3::new(offset + 1.0, 2000.0, 1000.0 * age + 3.0);
    let dart = w.insert(&"test:dart".into(), red, from, velocity).unwrap();
    let events = run(&mut w, age + 0.5, |w| {
        let place = from + velocity * (w.time() - start);
        if w.get(dart).is_some() {
            put(w, dart, place, velocity);
        }
    });
    (exploded(&events), w)
}

#[test]
fn proximity_fuse_goes_off_at_the_closest_point() {
    let (at, w) = pass(6.0, 2.0);
    assert_eq!(at.len(), 1);
    // The hull is a cube of 2 m, so that every point beside it is equally close.
    assert!(at[0].1.z.abs() < 2.0 && (at[0].1.x - 7.0).abs() < 0.01, "at {}", at[0].1);
    let damage = 1000.0 - w.get(id(&w, "a")).unwrap().health;
    assert!((damage - 88.0).abs() < 1.5, "{damage:.1}");
    assert_eq!(pass(14.0, 2.0).0.len(), 0, "passes outside of the fuse distance");
    assert_eq!(pass(6.0, 0.7).0.len(), 0, "is not armed yet");
    let hit = pass(-1.0, 2.0);
    assert!((hit.0[0].1.z - 1.0).abs() < 0.1, "a direct hit goes off at the hull: {}", hit.0[0].1);
}

#[test]
fn fuse_ignores_classes_that_it_is_not_made_for() {
    let mut library = library();
    let picky = "name = 'Picky'\nclass = 'missile'\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'missile', stages = [], drag = 0.0, max_load = 30, lifetime = '60s' }\ncomponents.head = { type = 'warhead', damage = 100, radius = '50m', fuse = '10m', arming = '1s', against = ['ship'] }";
    add_unit(&mut library, "test:picky", picky);
    let mut w = try_world(library, "test:sea", &drone("a"), 1).unwrap();
    let a = id(&w, "a");
    put(&mut w, a, DVec3::new(0.0, 2000.0, 0.0), DVec3::ZERO);
    for (offset, explosions) in [(6.0, 0), (0.0, 1)] {
        let (from, velocity, start) = (DVec3::new(offset, 2000.0, 600.0), DVec3::NEG_Z * 300.0, w.time());
        let side = w.side("red");
        let missile = w.insert(&"test:picky".into(), side, from, velocity).unwrap();
        let events = run(&mut w, 3.0, |w| {
            if w.get(missile).is_some() {
                put(w, missile, from + velocity * (w.time() - start), velocity);
            }
        });
        assert_eq!(exploded(&events).len(), explosions, "passes {offset} m beside an aircraft");
    }
}

#[test]
fn warheads_go_off_at_the_surface() {
    let mut library = library();
    add_map(&mut library, "test:land", "name = 'Land'\nsize = '40km'\n[layers.land]\ntype = 'plateau'\nat = [0, 0]\nradius = '5km'\nheight = '100m'\nblend = '1km'");
    let mut w = try_world(library, "test:land", "", 1).unwrap();
    for (x, height, water) in [(0.0, 100.0, false), (12_000.0, 0.0, true)] {
        let red = w.side("red");
        let velocity = DVec3::new(0.0, -300.0, 0.0);
        let from = DVec3::new(x, height + 600.5, 0.0);
        let start = w.time();
        let dart = w.insert(&"test:dart".into(), red, from, velocity).unwrap();
        let events = run(&mut w, 3.0, |w| {
            let place = from + velocity * (w.time() - start);
            if w.get(dart).is_some() {
                put(w, dart, place, velocity);
            }
        });
        let at = exploded(&events);
        assert!(at.len() == 1 && (at[0].1.y - height).abs() < 0.1 && at[0].2 == water, "{at:?}");
        assert!(events.iter().any(|(_, e)| matches!(e, Event::Gone { unit, .. } if *unit == dart)));
    }
}

#[test]
fn a_warhead_that_is_switched_off_does_not_go_off() {
    // One dart falls into the sea, and the other one hits a target.
    let run_with = |on: bool| {
        let dart = |name: &str, at: &str| format!("[units.{name}]\nunit = 'test:dart'\nside = 'red'\nstart = {{ at = {at}, altitude = '400m' }}\norders = {{ switches = {{ head = {on} }} }}\n");
        let mut w = world(&format!("{}{}{}", drone("a"), dart("wet", "[5000, 0]"), dart("hit", "[0, 0]")));
        let (a, darts) = (id(&w, "a"), [id(&w, "wet"), id(&w, "hit")]);
        put(&mut w, a, DVec3::Y * 100.0, DVec3::ZERO);
        let events = run(&mut w, 12.0, |_| {});
        assert!(darts.iter().all(|d| w.get(*d).is_none()), "they break when they hit something");
        (exploded(&events).len(), events.iter().filter(|(_, e)| matches!(e, Event::Damaged { .. })).count())
    };
    assert_eq!((run_with(true), run_with(false)), ((2, 1), (0, 0)));
}

#[test]
fn logic_can_set_off_a_warhead() {
    let mut library = library();
    let text = "name = 'Timed'\nclass = 'missile'\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'missile', drag = 0.0, max_load = 30, lifetime = '60s' }\ncomponents.head = { type = 'warhead', damage = 100, radius = '50m', fuse = '10m' }\n[logic.'head.detonate']\nblock = 'compare'\ninput = 'self.time'\nabove = '2s'";
    add_unit(&mut library, "test:timed", text);
    let mut w = try_world(library, "test:sea", "", 1).unwrap();
    let red = w.side("red");
    w.insert(&"test:timed".into(), red, DVec3::Y * 3000.0, DVec3::ZERO).unwrap();
    let events = run(&mut w, 3.0, |_| {});
    let at = exploded(&events);
    assert!(at.len() == 1 && (at[0].0 - 2.0).abs() < 0.1, "{at:?}");
}

#[test]
fn chaff_fades_after_its_lifetime() {
    let mut w = world("");
    let red = w.side("red");
    let puff = w.insert(&"test:puff".into(), red, DVec3::Y * 3000.0, DVec3::ZERO).unwrap();
    let events = run(&mut w, 6.0, |_| {});
    let gone = events.iter().find(|(_, e)| matches!(e, Event::Gone { unit, .. } if *unit == puff)).unwrap().0;
    assert!((gone - 5.0).abs() < 0.05);
    assert!(!events.iter().any(|(_, e)| matches!(e, Event::Destroyed { .. })));
}

#[test]
fn the_destroyer_spends_no_missiles_on_drifting_clouds() {
    let mut w = world(&format!("{DESTROYER}start = {{ at = [0, 0] }}"));
    let (ship, blue) = (id(&w, "ship"), w.side("blue"));
    let mut events = vec![];
    for i in 0..30 {
        let place = DVec3::new(i as f64 * 200.0 - 3000.0, 1500.0, -9000.0);
        w.insert(&"std:chaff".into(), blue, place, DVec3::new(240.0, 0.0, 60.0)).unwrap();
        events.extend(run(&mut w, 1.5, |_| {}));
    }
    assert!(events.iter().any(|(_, e)| matches!(e, Event::Detected { .. })), "the ship sees the clouds while they still move");
    assert_eq!(launches(&events, ship).len(), 0);
}

#[test]
fn shot_down_aircraft_falls_into_the_sea() {
    let mut w = world(&format!("{FIGHTER}start = {{ at = [0, 0], altitude = '1000m', speed = '240m/s' }}"));
    let jet = id(&w, "jet");
    run(&mut w, 0.5, |_| {});
    w.get_mut(jet).unwrap().health = 1.0;
    let at = w.get(jet).unwrap().position + DVec3::Z * 25.0;
    let side = w.side("red");
    let bomb = w.insert(&"test:bomb".into(), side, at, DVec3::ZERO).unwrap();
    let mut fallen = vec![];
    let events = run(&mut w, 60.0, |w| {
        let place = w.get(jet).map(|u| u.position);
        if let Some(p) = place {
            if w.get(bomb).is_some() {
                put(w, bomb, p + DVec3::Z * 25.0, DVec3::ZERO);
            }
            fallen.push(p);
        }
    });
    let time = |f: &dyn Fn(&Event) -> bool| events.iter().find(|(_, e)| f(e)).map(|e| e.0);
    let shot = time(&|e| matches!(e, Event::Destroyed { unit, .. } if *unit == jet)).expect("destroyed");
    let gone = time(&|e| matches!(e, Event::Gone { unit, .. } if *unit == jet)).expect("gone");
    // A free fall from 1000 m takes 14 s, and drag makes it a little longer.
    assert!((13.0..22.0).contains(&(gone - shot)), "fell for {:.1} s", gone - shot);
    assert!(fallen.windows(2).all(|p| p[0].distance(p[1]) < 3.0), "the wreck moves without jumps");
    assert!(fallen.last().unwrap().z < fallen[0].z - 1000.0, "the wreck keeps flying forward");
    assert!(exploded(&events).last().unwrap().2, "splashes into the water");
}

#[test]
fn crash_destroys_the_player_and_the_world_goes_on() {
    let mut w = world("[units.player]\nunit = 'std:interceptor'\nside = 'blue'\nstart = { at = [0, 0], altitude = '300m', speed = '200m/s' }\n[units.ship]\nunit = 'std:destroyer'\nside = 'red'\nstart = { at = [20000, 0], speed = '10kt' }");
    let player = w.player();
    w.step(&[Command { unit: player, order: Order::Fly(kazakiri_sim::Controls { aim: Some(DVec3::new(0.0, -1.0, -1.0)), lever: 0.5, gear: false, ..Default::default() }) }]);
    let events = run(&mut w, 10.0, |_| {});
    assert!(events.iter().any(|(_, e)| matches!(e, Event::Destroyed { unit, by: None } if *unit == player)));
    assert!(events.iter().any(|(_, e)| matches!(e, Event::Ended { success: false })));
    assert!(w.get(player).is_none() && w.player() == player);
    let ship = id(&w, "ship");
    let before = w.get(ship).unwrap().position;
    let events = run(&mut w, 10.0, |w| {
        w.step(&[Command { unit: player, order: Order::Launch("chaff".into()) }]);
    });
    assert!(w.get(ship).unwrap().position.distance(before) > 50.0);
    assert!(!events.iter().any(|(_, e)| matches!(e, Event::Launched { .. } | Event::Ended { .. })));
}

#[test]
fn units_without_motion_are_set_down_on_the_ground() {
    let mut library = library();
    add_map(&mut library, "test:land", "name = 'Land'\nsize = '40km'\n[layers.land]\ntype = 'plateau'\nat = [0, 0]\nradius = '5km'\nheight = '100m'\nblend = '1km'");
    let jet = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/std/units/interceptor.toml")).unwrap();
    add_unit(&mut library, "test:jet", &format!("{jet}\n[components.box]\ntype = 'launcher'\nunit = 'test:target'\ncount = 1\nneeds_target = false"));
    let mut w = try_world(library, "test:land", "[units.player]\nunit = 'test:jet'\nside = 'blue'\nstart = { at = [0, 0], altitude = '1000m', speed = '240m/s', heading = '90deg' }", 1).unwrap();
    let player = w.player();
    w.step(&[Command { unit: player, order: Order::Launch("box".into()) }]);
    let set_down = w.events().iter().find_map(|e| if let Event::Launched { unit, .. } = e { Some(*unit) } else { None }).unwrap();
    run(&mut w, 5.0, |_| {});
    let u = w.get(set_down).unwrap();
    assert!((u.position.y - 100.0).abs() < 1e-6 && u.position.with_y(0.0).length() < 30.0, "at {}", u.position);
    assert!(u.velocity == DVec3::ZERO && u.forward().distance(DVec3::X) < 0.01, "{} along {}", u.velocity, u.forward());
}

#[test]
fn ship_attacks_the_target_within_reach_whatever_the_order() {
    let mut library = library();
    let mut text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/std/units/destroyer.toml")).unwrap();
    // The first launcher suits the target but cannot reach it, and the second one has to turn.
    text.push_str("\n[components.mortar]\ntype = 'launcher'\nunit = 'std:gannet'\ncount = 8\nagainst = ['ship']\nrange = ['0km', '4km']\n[components.canisters]\ntype = 'launcher'\nunit = 'std:gannet'\ncount = 8\nagainst = ['ship']\nrange = ['4km', '40km']\ninterval = '2s'\nturret = { rate = '30deg/s' }\n");
    add_unit(&mut library, "test:raider", &text);
    let dark = "switches = { air_radar = false, surface_radar = false, sea_radar = false, lookout = false }";
    for attack in ["['near', 'far']", "['far', 'near']"] {
        let text = format!("[units.raider]\nunit = 'test:raider'\nside = 'blue'\nstart = {{ at = [0, 0] }}\norders = {{ attack = {attack}, {dark} }}\n[units.far]\nunit = 'std:destroyer'\nside = 'red'\nstart = {{ at = [0, 90000] }}\norders = {{ {dark} }}\n[units.near]\nunit = 'std:destroyer'\nside = 'red'\nstart = {{ at = [20000, 0] }}\norders = {{ {dark} }}");
        let mut w = try_world(library.clone(), "test:sea", &text, 1).unwrap();
        let raider = id(&w, "raider");
        let events = run(&mut w, 10.0, |w| {
            show_all(w, "blue");
            hold_missiles(w, raider);
        });
        let sent = launches(&events, raider);
        assert_eq!(sent.len(), 2, "attack = {attack}");
        assert!(sent.iter().all(|(_, m)| w.get(*m).unwrap().launch.unwrap().target.unwrap().at.distance(DVec3::new(20_000.0, 4.0, 0.0)) < 100.0));
    }
}

#[test]
fn ship_attacks_with_its_own_launchers() {
    let mut library = library();
    let mut text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/std/units/destroyer.toml")).unwrap();
    text.push_str("\n[components.canisters]\ntype = 'launcher'\nunit = 'std:gannet'\ncount = 8\nagainst = ['ship']\nrange = ['4km', '40km']\ninterval = '2s'\n");
    add_unit(&mut library, "test:raider", &text);
    let text = format!("{DESTROYER}start = {{ at = [0, 0] }}\n[units.raider]\nunit = 'test:raider'\nside = 'blue'\nstart = {{ at = [0, 30000] }}\norders = {{ attack = ['ship'], switches = {{ air_radar = false, surface_radar = false, sea_radar = false, lookout = false }} }}");
    let mut w = try_world(library, "test:sea", &text, 1).unwrap();
    let raider = id(&w, "raider");
    assert_eq!(launches(&run(&mut w, 5.0, |_| {}), raider).len(), 0, "nothing is known yet");
    let events = run(&mut w, 20.0, |w| {
        show_all(w, "blue");
        hold_missiles(w, raider);
    });
    let sent = launches(&events, raider);
    assert_eq!(sent.len(), 2, "two missiles until the result is known");
    assert!(sent.iter().all(|(_, m)| w.get(*m).unwrap().class() == Class::Missile));
}
