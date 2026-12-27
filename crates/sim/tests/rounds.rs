//! The rounds of guns: when they leave, how they fly, what they hit, and when automatic fire spares others.

mod support;

use kazakiri_sim::glam::DVec3;
use kazakiri_sim::unit::MotionState;
use kazakiri_sim::{Command, Contact, Drive, Event, Order, STEP, Struck, UnitId, World};
use support::*;

/// Post with a gun on a turret, whose muzzle lies 2 m above the ground.
const POST: &str = r#"
name = "Post"
class = "structure"
health = 1000
signature = { front = "1m2", side = "1m2", rear = "1m2" }
motion = { type = "fixed" }
[components.gun]
type = "gun"
range = "2km"
rate = 50
rounds = 100000
caliber = "30mm"
speed = "1000m/s"
drag = 0.0004
lifetime = "8s"
damage = 1
spread = "0.001deg"
turret = { rate = "90deg/s" }
"#;
const CONTROL: &str = "[components.brain]\ntype = 'fire_control'\nweapons = ['gun']\nengages = ['aircraft', 'ship', 'vehicle', 'structure']\nreaction = '0s'\n";
/// Body that a test moves by hand, as large as a small aircraft.
const BOX: &str = "name = 'Box'\nclass = 'aircraft'\nhealth = 1000000\nsize = '6m'\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'fixed' }\n";

/// The post of the red side at the origin, with other units.
fn range(post: &str, others: &str, seed: u64) -> (World, UnitId) {
    let mut library = library();
    add_unit(&mut library, "test:post", post);
    add_unit(&mut library, "test:box", BOX);
    let w = try_world(library, "test:sea", &format!("[units.post]\nunit = 'test:post'\nside = 'red'\nstart = {{ at = [0, 0] }}\n{others}"), seed).unwrap();
    let post = id(&w, "post");
    (w, post)
}

fn place(name: &str, unit: &str, side: &str, at: &str) -> String {
    format!("[units.{name}]\nunit = '{unit}'\nside = '{side}'\nstart = {{ at = {at} }}\n")
}

fn order(w: &mut World, unit: UnitId, orders: &[Order]) {
    let commands: Vec<Command> = orders.iter().map(|o| Command { unit, order: o.clone() }).collect();
    w.step(&commands);
}

/// Lets a human look from a unit at a place.
fn look(w: &mut World, unit: UnitId, at: DVec3) {
    let u = w.get(unit).unwrap();
    let sight = at - u.place(DVec3::Y * u.kind.hull.high.y);
    order(w, unit, &[Order::Aim(Some(sight))]);
}

/// Times at which rounds have left a unit.
fn fired(events: &[(f64, Event)], unit: UnitId) -> Vec<f64> {
    events.iter().filter(|(_, e)| matches!(e, Event::Fired { by, .. } if *by == unit)).map(|(t, _)| *t).collect()
}

fn hits(events: &[(f64, Event)], target: UnitId) -> usize {
    events.iter().filter(|(_, e)| matches!(e, Event::Struck { what: Struck::Unit { unit, .. }, .. } if *unit == target)).count()
}

#[test]
fn rounds_follow_each_other_at_even_distances() {
    // Neither rate fits the length of a step, and the second one is higher than the number of steps.
    for rate in [70.0, 170.0] {
        let (mut w, post) = range(&POST.replace("rate = 50", &format!("rate = {rate}")).replace("drag = 0.0004", "drag = 0"), "", 1);
        order(&mut w, post, &[Order::Drive(Drive::default()), Order::Fire("gun".into(), false)]);
        look(&mut w, post, DVec3::new(0.0, 900.0, -9000.0));
        run(&mut w, 2.0, |_| {});
        order(&mut w, post, &[Order::Fire("gun".into(), true)]);
        run(&mut w, 3.0, |_| {});
        let muzzle = w.get(post).unwrap().muzzle(part(&w, post, "gun")).0;
        let mut ways: Vec<f64> = w.rounds().iter().map(|r| r.position.distance(muzzle)).collect();
        ways.sort_by(f64::total_cmp);
        assert!(ways.len() as f64 > 2.8 * rate);
        let gap = 1000.0 / rate;
        assert!(ways.windows(2).all(|w| (w[1] - w[0] - gap).abs() < 0.02 * gap), "gaps of {:?} instead of {gap:.1} m", ways.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>());
    }
}

#[test]
fn drag_stops_a_round_and_never_turns_it_back() {
    // The loader refuses such a gun, whose rounds lose more than their speed within a step.
    let post = POST.replace("1000m/s", "500000m/s").replace("0.0004", "0.05");
    let (mut w, post) = range(&post, "", 1);
    order(&mut w, post, &[Order::Drive(Drive::default()), Order::Fire("gun".into(), false)]);
    look(&mut w, post, DVec3::new(0.0, 900.0, -9000.0));
    run(&mut w, 1.0, |_| {});
    order(&mut w, post, &[Order::Fire("gun".into(), true)]);
    let muzzle = w.get(post).unwrap().muzzle(part(&w, post, "gun")).0;
    for _ in 0..240 {
        w.step(&[]);
        assert!(w.rounds().iter().all(|r| r.position.distance(muzzle) < 9000.0 && r.velocity.length() < 5001.0), "a round has left the world");
    }
    assert!(!w.rounds().is_empty());
}

#[test]
fn rounds_strike_where_the_display_says() {
    let (mut w, post) = range(POST, "", 1);
    order(&mut w, post, &[Order::Drive(Drive::default())]);
    look(&mut w, post, DVec3::new(300.0, 0.0, -1200.0));
    run(&mut w, 2.0, |_| {});
    let expected = w.lay(post, part(&w, post, "gun")).unwrap().impact.unwrap();
    order(&mut w, post, &[Order::Fire("gun".into(), true)]);
    let events = run(&mut w, 4.0, |_| {});
    let struck: Vec<(DVec3, DVec3, f64)> = events.iter().filter_map(|(_, e)| if let Event::Struck { at, velocity, caliber, what: Struck::Water, .. } = e { Some((*at, *velocity, *caliber)) } else { None }).collect();
    assert!(struck.len() > 100 && struck.iter().all(|(at, ..)| at.distance(expected) < 15.0 && at.y.abs() < 0.5), "{:?} instead of {expected}", struck[0].0);
    // The air has slowed them, and they fall.
    assert!(struck.iter().all(|(_, v, caliber)| (500.0..800.0).contains(&v.length()) && v.y < -5.0 && (caliber - 0.03).abs() < 1e-9));
}

#[test]
fn rounds_destroy_themselves() {
    let (mut w, post) = range(&POST.replace("8s", "2s"), "", 1);
    order(&mut w, post, &[Order::Drive(Drive::default())]);
    look(&mut w, post, DVec3::new(0.0, 5000.0, -5000.0));
    run(&mut w, 2.0, |_| {});
    order(&mut w, post, &[Order::Fire("gun".into(), true)]);
    let events = run(&mut w, 1.0, |_| {});
    order(&mut w, post, &[Order::Fire("gun".into(), false)]);
    let later = run(&mut w, 2.1, |_| {});
    let ends: Vec<f64> = later.iter().filter(|(_, e)| matches!(e, Event::Struck { what: Struck::Air, .. })).map(|(t, _)| *t).collect();
    let starts = fired(&events, post);
    assert!(ends.len() >= starts.len() && w.rounds().is_empty());
    assert!(starts.iter().zip(&ends).all(|(start, end)| (end - start - 2.0).abs() < 3.0 * STEP), "{starts:?} {ends:?}");
}

/// Box that crosses at a distance. Returns the hits when a human looks at the box, and when the human looks at the lead mark.
fn crossing(distance: f64, speed: f64) -> [usize; 2] {
    [false, true].map(|ahead| {
        let (mut w, post) = range(POST, &place("box", "test:box", "blue", "[90000, 0]"), 1);
        let (target, gun, red) = (id(&w, "box"), part(&w, post, "gun"), w.side("red").unwrap());
        order(&mut w, post, &[Order::Drive(Drive::default())]);
        let start = w.time() + 3.0;
        let mut events = vec![];
        for i in 0..(6.0 / STEP) as usize {
            let at = DVec3::new((w.time() - start) * speed, 200.0, -distance);
            put(&mut w, target, at, DVec3::X * speed);
            let contact = w.observe(red, target).unwrap();
            let contact: Contact = w.known(post).iter().find(|c| c.id == contact).unwrap().clone();
            let lead = w.lead(post, gun, &contact).unwrap();
            assert!(lead.at.x > at.x && lead.time > distance / 1000.0);
            // Nothing measures the distance on a line of sight into the sky, for which the mark makes up.
            look(&mut w, post, if ahead { lead.look } else { at });
            if i == 200 {
                order(&mut w, post, &[Order::Fire("gun".into(), true)]);
            }
            events.extend(w.events().iter().map(|e| (w.time(), e.clone())));
        }
        hits(&events, target)
    })
}

#[test]
fn crossing_targets_are_hit_only_with_the_lead_of_the_mark() {
    let [straight, ahead] = crossing(800.0, 60.0);
    assert!(straight == 0 && ahead > 50, "{straight} hits without lead, and {ahead} with it");
}

#[test]
fn automatic_fire_leads_its_targets() {
    let (mut w, post) = range(&format!("{POST}{CONTROL}"), &place("box", "test:box", "blue", "[90000, 0]"), 1);
    let target = id(&w, "box");
    let start = w.time() + 4.0;
    let events = run(&mut w, 8.0, |w| {
        let at = DVec3::new((w.time() - start) * 120.0, 300.0, -900.0);
        put(w, target, at, DVec3::X * 120.0);
        show_all(w, "red");
    });
    let (rounds, hits) = (fired(&events, post).len(), hits(&events, target));
    assert!(rounds > 250 && hits as f64 > 0.7 * rounds as f64, "{hits} of {rounds}");
}

#[test]
fn automatic_fire_comes_in_bursts_when_the_gun_pauses() {
    let rhythm = "burst = '0.6s'\npause = '0.4s'\nturret";
    let (mut w, post) = range(&format!("{}{CONTROL}", POST.replace("turret", rhythm)), &place("box", "test:box", "blue", "[0, 1000]"), 1);
    let events = run(&mut w, 12.0, |w| show_all(w, "red"));
    let times = fired(&events, post);
    let gaps: Vec<usize> = (1..times.len()).filter(|i| times[*i] - times[*i - 1] > 0.1).collect();
    assert!(gaps.len() >= 9, "{gaps:?}");
    assert!(gaps.windows(2).all(|g| (29..=31).contains(&(g[1] - g[0]))), "0.6 s with 50 rounds per second: {gaps:?}");
    assert!(gaps.iter().all(|i| (0.38..0.5).contains(&(times[*i] - times[*i - 1]))), "pauses of 0.4 s");

    // A human who holds the trigger gets no pause.
    let (mut w, post) = range(&POST.replace("turret", rhythm), "", 1);
    order(&mut w, post, &[Order::Drive(Drive::default())]);
    look(&mut w, post, DVec3::new(0.0, 0.0, -1000.0));
    run(&mut w, 2.0, |_| {});
    order(&mut w, post, &[Order::Fire("gun".into(), true)]);
    let times = fired(&run(&mut w, 5.0, |_| {}), post);
    assert!((248..=251).contains(&times.len()), "{} rounds in 5 s", times.len());
}

#[test]
fn a_gun_that_begins_to_fire_at_a_target_misses_more_than_later() {
    let error = "error = '1deg'\nturret";
    let (mut early, mut late) = (0.0, 0.0);
    for seed in 1..=12 {
        let (mut w, post) = range(&format!("{}{CONTROL}", POST.replace("turret", error)), &place("box", "test:box", "blue", "[0, 1500]"), seed);
        let target = w.get(id(&w, "box")).unwrap().position;
        let events = run(&mut w, 8.0, |w| show_all(w, "red"));
        let shots: Vec<(f64, f64)> = events.iter().filter_map(|(t, e)| if let Event::Fired { by, from, direction, .. } = e { (*by == post).then(|| (*t, direction.with_y(0.0).angle_between((target - *from).with_y(0.0)).powi(2))) } else { None }).collect();
        let mean = |from: f64, to: f64| {
            let part: Vec<f64> = shots.iter().filter(|(t, _)| (from..to).contains(&(t - shots[0].0))).map(|(_, a)| *a).collect();
            part.iter().sum::<f64>() / part.len() as f64
        };
        early += mean(0.0, 0.3);
        late += mean(4.0, 7.0);
    }
    let [early, late] = [early, late].map(|s| (s / 12.0).sqrt().to_degrees());
    assert!((0.5..1.6).contains(&early) && (0.1..0.45).contains(&late), "{early:.2} and later {late:.2} degrees");
}

#[test]
fn automatic_fire_spares_those_beside_and_behind_the_target() {
    // The friend stands on the line from the gun to the target at 1000 m, or beside it.
    let shots = |way: f64, beside: f64| {
        let (mut w, post) = range(&format!("{POST}{CONTROL}"), &(place("box", "test:box", "blue", "[90000, 0]") + &place("friend", "std:truck", "red", "[90000, 90]")), 1);
        let (target, friend) = (id(&w, "box"), id(&w, "friend"));
        let (muzzle, goal) = (w.get(post).unwrap().muzzle(part(&w, post, "gun")).0, DVec3::new(0.0, 100.0, -1000.0));
        let events = run(&mut w, 5.0, |w| {
            put(w, target, goal, DVec3::ZERO);
            put(w, friend, muzzle.lerp(goal, way / 1000.0) + DVec3::X * beside, DVec3::ZERO);
            show_all(w, "red");
        });
        assert_eq!(hits(&events, friend), 0);
        fired(&events, post).len()
    };
    assert_eq!((shots(500.0, 0.0), shots(1100.0, 0.0)), (0, 0), "before the target and close behind it");
    assert!(shots(1900.0, 0.0) > 100 && shots(500.0, 40.0) > 100, "far behind the target and beside the line");
}

#[test]
fn barrels_recoil_in_turn_and_revolve() {
    let two = POST.replace("[components.gun]", "[components.gun]\nmounts = ['left', 'right']").replace("rate = 50", "rate = 4").replace("name = \"Post\"", "name = \"Post\"\nmodel = \"test:post\"").replace("rate = \"90deg/s\"", "rate = \"90deg/s\", pivot = [0, 2, 0]");
    let mut library = library();
    add_model(&mut library, "test:post", "file = 'none.glb'\n[mounts]\nleft = { at = [-1, 2, -3] }\nright = { at = [1, 2, -3] }");
    add_unit(&mut library, "test:post", &two);
    let mut w = try_world(library, "test:sea", "[units.post]\nunit = 'test:post'\nside = 'red'\nstart = { at = [0, 0] }", 1).unwrap();
    let post = id(&w, "post");
    let gun = part(&w, post, "gun");
    assert!(w.get(post).unwrap().muzzle(gun).0.distance(DVec3::new(0.0, 2.0, -3.0)) < 1e-9, "the middle of both barrels aims");
    order(&mut w, post, &[Order::Drive(Drive::default())]);
    look(&mut w, post, DVec3::new(0.0, 1.0, -1000.0));
    run(&mut w, 2.0, |_| {});
    let input = |w: &World, name: &str| w.get(post).unwrap().input(name).unwrap();
    assert_eq!((input(&w, "gun.recoil"), input(&w, "gun.spin")), (0.0, 0.0));
    order(&mut w, post, &[Order::Fire("gun".into(), true)]);
    let mut from = vec![];
    let mut states = vec![];
    for _ in 0..(2.0 / STEP) as usize {
        from.extend(w.events().iter().filter_map(|e| if let Event::Fired { from, .. } = e { Some(from.x.round()) } else { None }));
        states.push([input(&w, "gun.recoil_1"), input(&w, "gun.recoil_2")]);
        assert_eq!(input(&w, "gun.recoil"), input(&w, "gun.recoil_1").max(input(&w, "gun.recoil_2")));
        w.step(&[]);
    }
    assert_eq!(from[..6], [-1.0, 1.0, -1.0, 1.0, -1.0, 1.0]);
    // Every barrel jumps back and returns to its place before its next shot.
    for barrel in [0, 1] {
        assert!(states.iter().any(|s| s[barrel] == 1.0) && states.iter().any(|s| s[barrel] == 0.0) && states.iter().any(|s| (0.3..0.7).contains(&s[barrel])));
    }
    assert!(w.get(post).unwrap().input("gun.recoil_3").is_none());
    // The barrels move on by one place for every round, and come to rest after the fire.
    let turned = input(&w, "gun.spin");
    assert!((6.5..8.5).contains(&turned), "{turned}");
    order(&mut w, post, &[Order::Fire("gun".into(), false)]);
    run(&mut w, 1.5, |_| {});
    let rest = input(&w, "gun.spin");
    run(&mut w, 1.0, |_| {});
    assert!(rest > turned && input(&w, "gun.spin") == rest);
}

#[test]
fn a_fixed_gun_fires_along_the_nose_and_adds_the_speed_of_the_aircraft() {
    let jet = "[units.jet]\nunit = 'std:interceptor'\nside = 'red'\nstart = { at = [0, 0], altitude = '1000m', speed = '230m/s' }\n";
    let mut w = world(jet);
    let jet = id(&w, "jet");
    let gun = part(&w, jet, "cannon");
    order(&mut w, jet, &[Order::Fire("cannon".into(), true)]);
    let lay = w.lay(jet, gun).unwrap();
    assert!(lay.settled && lay.at.is_none());
    let mut events = run(&mut w, 0.1, |_| {});
    assert!(fired(&events, jet).is_empty(), "no human sits in the aircraft");
    let level = kazakiri_sim::Controls { lever: 0.9, gear: false, aim: Some(DVec3::NEG_Z), ..Default::default() };
    order(&mut w, jet, &[Order::Fly(level), Order::Fire("cannon".into(), true)]);
    events = run(&mut w, 0.5, |_| {});
    assert!((45..=52).contains(&fired(&events, jet).len()));
    let (own, barrel) = (w.get(jet).unwrap(), w.lay(jet, gun).unwrap().direction);
    let round = w.rounds().iter().max_by(|a, b| a.born.total_cmp(&b.born)).unwrap();
    assert!(barrel.angle_between(own.forward()).to_degrees() < 2.0 && round.velocity.length() > 1200.0);
    assert!((round.velocity - own.velocity).angle_between(barrel).to_degrees() < 1.0, "seen from the aircraft, it flies along the barrel");
    assert!((round.position - own.position).dot(own.forward()) > 0.0 && round.position.distance(own.position) < 40.0);
    assert!(matches!(own.motion, MotionState::Aircraft(_)) && hits(&events, jet) == 0);
}

#[test]
fn equal_seeds_give_equal_rounds() {
    let go = |seed: u64| {
        let text = format!("{}{CONTROL}", POST.replace("0.001deg", "0.3deg").replace("turret", "error = '1deg'\nburst = '0.7s'\npause = '0.2s'\nturret"));
        let (mut w, _) = range(&text, &(place("box", "test:box", "blue", "[0, 1000]") + &place("other", "test:box", "blue", "[700, 900]")), seed);
        let mut prints = vec![];
        run(&mut w, 6.0, |w| {
            show_all(w, "red");
            prints.extend(w.rounds().iter().map(|r| (r.position.x.to_bits(), r.velocity.y.to_bits(), r.born.to_bits(), r.tracer)));
        });
        prints
    };
    let first = go(5);
    assert!(first.len() > 1000 && first == go(5) && first != go(6));
}
