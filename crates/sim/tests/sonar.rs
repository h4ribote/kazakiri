//! Sonars: how far noise is heard, what hinders it, how directions become places, pings, and what the units of a side tell each other.

mod support;

use kazakiri_data::Library;
use kazakiri_data::unit::Class;
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::sensors::Sound;
use kazakiri_sim::ship::Stage;
use kazakiri_sim::{Command, Contact, Drive, Event, Order, UnitId, World};
use support::*;

/// Ship of 100 m that makes the noise 4 at every speed.
const DRUM: &str = r#"
name = "Drum"
class = "ship"
signature = { front = "500m2", side = "3000m2", rear = "500m2" }
noise = { quiet = 4, full = 4 }
motion = { type = "ship", length = "100m", beam = "14m", draft = "5m", center = [0, 4, 50], max_speed = "30kt", response = "20s", turning_radius = "300m" }
"#;

/// The same without noise, with a sonar in the hull that pings.
const EAR: &str = r#"
[components.sonar]
type = "sonar"
range = "4km"
deaf_at = "10kt"
ping = "5km"
"#;

/// Sonar on a cable that hangs 80 m deep between 4 and 18 kt, a net, and a gun and a radar with their fire control.
const TAIL: &str = r#"
[components.tail]
type = "sonar"
range = "4km"
deaf_at = "100kt"
setup = "10s"
towed = { depth = "80m", speed = ["4kt", "18kt"] }
"#;

const NET: &str = "[components.link]\ntype = 'datalink'\nnet = 'sea'\nrange = '50km'\n";
const FAR_NET: &str = "[components.far_link]\ntype = 'datalink'\nnet = 'far'\nrange = '50km'\nrelays = true\n";

const GUN: &str = r#"
[components.gun]
type = "gun"
range = "9km"
rate = 5
rounds = 1000
speed = "900m/s"
lifetime = "15s"
damage = 5
spread = "0.2deg"
turret = { rate = "60deg/s" }
[components.control]
type = "fire_control"
weapons = ["gun"]
engages = ["ship"]
reaction = "1s"
"#;

/// Boat of 80 m that is as loud as the drum and has a sonar, but no masts.
const BOAT: &str = r#"
name = "Boat"
class = "submarine"
signature = { front = "100m2", side = "1000m2", rear = "100m2" }
noise = { quiet = 4, full = 4 }
[motion]
type = "ship"
length = "80m"
beam = "10m"
draft = "8m"
center = [0, -3, 40]
max_speed = "15kt"
response = "40s"
turning_radius = "300m"
dive = { periscope = "10m", limit = "300m", rate = "1.5m/s", max_speed = "30kt", top = "7m" }
[components.sonar]
type = "sonar"
range = "4km"
"#;

fn ships() -> Library {
    let mut library = library();
    let silent = DRUM.replace("noise = { quiet = 4, full = 4 }", "");
    add_unit(&mut library, "test:drum", DRUM);
    for (id, parts) in [("test:ear", vec![EAR]), ("test:tail", vec![TAIL]), ("test:partner", vec![EAR, NET]), ("test:stranger", vec![EAR, FAR_NET]), ("test:herald", vec![NET, FAR_NET]),("test:armed", vec![EAR, GUN])] {
        add_unit(&mut library, id, &(silent.clone() + &parts.concat()));
    }
    add_unit(&mut library, "test:boat", BOAT);
    library
}

fn unit(name: &str, kind: &str, side: &str, start: &str, orders: &str) -> String {
    format!("[units.{name}]\nunit = 'test:{kind}'\nside = '{side}'\nstart = {{ {start} }}\norders = {{ {orders} }}\n")
}

/// World on water that is 300 m deep everywhere, with a layer at a depth in metres unless that is 0.
fn sea(layer: f64, text: &str) -> World {
    let mut library = ships();
    add_map(&mut library, "test:map", "name = 'Sea'\nsize = '80km'\ndepth = '300m'");
    try_world(library, "test:map", &format!("{text}\n[environment]\nlayer = '{layer}m'\n"), 1).unwrap()
}

fn order(w: &mut World, unit: UnitId, orders: &[Order]) {
    w.step(&orders.iter().map(|o| Command { unit, order: o.clone() }).collect::<Vec<_>>());
}

fn steer(throttle: f64, turn: f64) -> Order {
    Order::Drive(Drive { throttle, turn, brake: false })
}

/// Whether a listener with orders hears a drum at a distance to the north after some seconds.
fn hears(layer: f64, listener: (&str, &str), source: (&str, &str), distance: f64) -> bool {
    let text = unit("ear", listener.0, "blue", &format!("at = [0, 0]{}", listener.1), "") + &unit("drum", source.0, "red", &format!("at = [0, {distance}]{}", source.1), "");
    let mut w = sea(layer, &text);
    run(&mut w, 20.0, |_| {});
    !w.sounds(id(&w, "ear")).is_empty()
}

/// Largest distance in steps of 100 m at which it does.
fn reach(layer: f64, listener: (&str, &str), source: (&str, &str)) -> f64 {
    let (mut near, mut far) = (100.0, 20_000.0);
    while far - near > 100.0 {
        let middle = (near + far) / 2.0;
        if hears(layer, listener, source, middle) { near = middle } else { far = middle }
    }
    near
}

fn sound<'a>(w: &'a World, name: &str) -> &'a Sound {
    &w.sounds(id(w, name))[0]
}

fn contact(w: &World, name: &str) -> Option<Contact> {
    w.known(id(w, name)).first().cloned()
}

fn flat(p: DVec3) -> DVec2 {
    DVec2::new(p.x, p.z)
}

/// Distance of a place in the plane from a unit.
fn miss(w: &World, name: &str, at: DVec2) -> f64 {
    flat(w.find(name).unwrap().position).distance(at)
}

#[test]
fn noise_is_heard_as_far_as_the_sonar_allows() {
    // Four times the noise 1 is heard twice as far as the range of 4 km.
    let (ear, drum) = (("ear", ""), ("drum", ""));
    let still = reach(0.0, ear, drum);
    assert!((7800.0..8100.0).contains(&still), "{still:.0} m at rest");
    // At 10 kt half of it is left.
    let fast = reach(0.0, ("ear", ", speed = '10kt'"), drum);
    assert!((3700.0..4200.0).contains(&fast), "{fast:.0} m under way");
    assert!(!hears(0.0, ear, ("ear", ""), 500.0), "a unit without noise is silent");
}

#[test]
fn the_layer_hides_what_lies_on_its_other_side() {
    let (above, below) = (("boat", ", depth = '20m'"), ("boat", ", depth = '120m'"));
    let [same, through] = [above, below].map(|source| reach(60.0, above, source));
    assert!((7700.0..8100.0).contains(&same) && (0.28..0.33).contains(&(through / same)), "{same:.0} m and {through:.0} m");
    assert!(reach(60.0, below, below) > 7700.0 && reach(0.0, above, below) > 7700.0);
}

#[test]
fn a_hull_sonar_is_deaf_astern_and_a_towed_one_is_not() {
    let behind = |kind: &str| hears(0.0, (kind, ", heading = '180deg', speed = '8kt'"), ("drum", ""), 1500.0);
    assert!(!behind("ear") && behind("tail"));
}

#[test]
fn a_towed_sonar_works_between_two_speeds_below_the_layer() {
    let hears = |speed: f64, depth: f64, distance: f64| hears(60.0, ("tail", &format!(", speed = '{speed}kt'")), ("boat", &format!(", depth = '{depth}m'")), distance);
    assert_eq!([2.0, 8.0, 16.0, 25.0].map(|speed| hears(speed, 120.0, 5000.0)), [false, true, true, false]);
    assert!(!hears(8.0, 20.0, 5000.0) && hears(8.0, 20.0, 2000.0), "above the layer it hears less");
}

#[test]
fn a_towed_sonar_comes_out_after_a_while() {
    let mut w = sea(0.0, &(unit("ear", "tail", "blue", "at = [0, 0], speed = '8kt'", "switches = { tail = false }") + &unit("drum", "drum", "red", "at = [0, 3000]", "")));
    let ear = id(&w, "ear");
    run(&mut w, 10.0, |_| {});
    assert!(w.sounds(ear).is_empty());
    order(&mut w, ear, &[Order::Switch("tail".into(), true)]);
    run(&mut w, 9.0, |_| {});
    assert!(w.sounds(ear).is_empty(), "the cable is still running out");
    run(&mut w, 3.0, |_| {});
    assert_eq!(w.sounds(ear).len(), 1);
}

#[test]
fn land_hides_sound() {
    let mut library = ships();
    let place = |name: &str, side: &str, east: f64, north: f64| unit(name, if name == "drum" { "drum" } else { "ear" }, side, &format!("at = [{east}, {north}]"), "");
    // The main island lies between the drum and the ship in the east, and nothing between it and the one in the south.
    let text = place("drum", "red", -5000.0, 0.0) + &place("near", "blue", -5000.0, -4000.0) + &place("hidden", "blue", 18_000.0, 0.0);
    add_unit(&mut library, "test:drum", &DRUM.replace("= 4", "= 900"));
    let mut w = try_world(library, "test:archipelago", &text, 1).unwrap();
    run(&mut w, 10.0, |_| {});
    assert_eq!(["near", "hidden"].map(|name| w.sounds(id(&w, name)).len()), [1, 0]);
}

#[test]
fn directions_become_a_place_after_a_turn() {
    let mut w = sea(0.0, &(unit("player", "ear", "blue", "at = [0, 0], heading = '60deg', speed = '6kt'", "") + &unit("drum", "drum", "red", "at = [0, 5000], heading = '120deg', speed = '8kt'", "route = 'way'") + "[routes.way]\npoints = [[20000, -6500]]\nspeed = '8kt'\n"));
    let own = id(&w, "player");
    let events = run(&mut w, 15.0, |_| {});
    order(&mut w, own, &[steer(0.2, 0.0)]);
    let heard: Vec<_> = events.iter().filter(|(_, e)| matches!(e, Event::Heard { .. })).collect();
    assert_eq!(heard.len(), 1, "a new sound is news once");
    let s = sound(&w, "player");
    assert!(s.class.is_none() && s.hostile.is_none(), "the crew does not know yet what it is");
    let true_way = flat(w.find("drum").unwrap().position - w.get(own).unwrap().position);
    assert!(flat(s.direction).angle_to(true_way).abs().to_degrees() < 3.0);
    let number = s.id;

    run(&mut w, 105.0, |w| assert!(w.known(own).is_empty(), "a straight course leaves the distance open"));
    let s = sound(&w, "player");
    assert!(s.class == Some(Class::Ship) && s.hostile == Some(true) && !s.is_fixed());
    // Then the ship turns to the other side and back.
    for turn in [-1.0, 1.0] {
        order(&mut w, own, &[steer(0.2, turn)]);
        run(&mut w, 100.0, |_| {});
        order(&mut w, own, &[steer(0.2, 0.0)]);
        run(&mut w, 150.0, |_| {});
    }
    let c = contact(&w, "player").expect("the place is known");
    let (off, far) = (miss(&w, "drum", flat(c.at(w.time()))), miss(&w, "drum", flat(w.get(own).unwrap().position)));
    assert!(c.id == number && c.is_heard() && c.class == Class::Ship && c.hostile && off < 0.25 * far, "{off:.0} m of {far:.0} m");
    let long = sound(&w, "player").plot(w.time()).ellipse().0[0];
    assert!(off < 3.0 * long, "the ellipse of {long:.0} m is honest");
}

#[test]
fn a_crew_tells_a_carrier_from_a_corvette_by_its_noise() {
    // The boat listens through the layer, which makes both fainter.
    let loud = |ship: &str| {
        let text = unit("player", "submarine", "blue", "at = [0, 0], heading = '60deg', speed = '5kt', depth = '85m'", "") + &unit("ship", ship, "red", "at = [-2000, 4000], heading = '100deg', speed = '12kt'", "");
        let mut w = sea(60.0, &text.replace("test:", "std:"));
        let own = id(&w, "player");
        order(&mut w, own, &[steer(0.17, 0.0)]);
        run(&mut w, 60.0, |_| {});
        assert!(w.sounds(own).len() == 1 && w.loudness(sound(&w, "player")).is_none(), "without a place nobody knows how loud a ship is");
        let mut turn = -1.0;
        while w.loudness(sound(&w, "player")).is_none() {
            assert!(w.time() < 900.0, "the place of the {ship} stays unknown");
            order(&mut w, own, &[steer(0.17, turn)]);
            run(&mut w, 100.0, |_| {});
            order(&mut w, own, &[steer(0.17, 0.0)]);
            run(&mut w, 100.0, |_| {});
            turn = -turn;
        }
        let (heard, noise) = (w.loudness(sound(&w, "player")).unwrap(), w.find("ship").unwrap().noise());
        assert!((0.3..1.5).contains(&(heard / noise)), "{ship}: {heard:.0} instead of {noise:.0}");
        heard
    };
    let [corvette, carrier] = ["red_corvette", "red_carrier"].map(loud);
    assert!(carrier > 2.0 * corvette, "{carrier:.0} and {corvette:.0}");
}

#[test]
fn a_ping_finds_a_silent_unit_at_once_and_betrays_the_own() {
    let text = unit("player", "ear", "blue", "at = [0, 0]", "") + &unit("mute", "ear", "red", "at = [500, 3000], heading = '270deg'", "") + &unit("far", "ear", "red", "at = [-9000, 9000], heading = '135deg'", "") + &unit("deaf", "ear", "red", "at = [2000, 20000]", "");
    let mut w = sea(0.0, &text);
    let own = id(&w, "player");
    run(&mut w, 5.0, |_| {});
    assert!(w.sounds(own).is_empty());
    let ping = |w: &mut World| -> Option<(String, Refusal)> {
        w.step(&[Command { unit: own, order: Order::Ping }]);
        w.events().iter().find_map(|e| if let Event::Refused { component, reason, .. } = e { Some((component.clone(), *reason)) } else { None })
    };
    assert_eq!(ping(&mut w), None);
    run(&mut w, 0.5, |_| {});
    let c = contact(&w, "player").expect("the echo tells the place");
    assert!(miss(&w, "mute", flat(c.at(w.time()))) < 250.0 && w.known(own).len() == 1);
    let s = sound(&w, "player");
    assert!(s.class == Some(Class::Ship) && s.depth.is_some_and(|d| (0.0..6.0).contains(&d)));
    // Two others hear the ping, of which one is too far away for an echo, and nobody else.
    for (name, hears) in [("mute", true), ("far", true), ("deaf", false)] {
        let sounds = w.sounds(id(&w, name));
        assert_eq!(sounds.iter().any(|s| s.pinged.is_some() && s.class == Some(Class::Ship) && !s.is_fixed()), hears, "{name}");
    }
    let place = |name: &str| flat(w.find(name).unwrap().position);
    let s = sound(&w, "far");
    assert!(flat(s.direction).angle_to(place("player") - place("far")).abs().to_degrees() < 3.0);

    // The next one needs some time.
    assert_eq!(ping(&mut w), Some(("ping".into(), Refusal::NotReady)));
    run(&mut w, 8.0, |_| {});
    assert_eq!(ping(&mut w), None);
}

#[test]
fn pings_reach_as_far_as_the_size_of_a_target_allows() {
    let finds = |heading: f64, distance: f64| {
        let mut w = sea(0.0, &(unit("player", "ear", "blue", "at = [0, 0]", "") + &unit("mute", "ear", "red", &format!("at = [0, {distance}], heading = '{heading}deg'"), "")));
        let own = id(&w, "player");
        order(&mut w, own, &[Order::Ping]);
        run(&mut w, 0.2, |_| {});
        !w.known(own).is_empty()
    };
    // The broad side of the ship has about 1900 m2, and its bow 270 m2.
    assert!(finds(90.0, 6500.0) && !finds(90.0, 7500.0));
    assert!(finds(0.0, 4000.0) && !finds(0.0, 5000.0));
}

#[test]
fn boats_on_the_ground_are_silent() {
    let text = |depth: f64| unit("player", "ear", "blue", "at = [0, 0]", "") + &unit("boat", "boat", "red", &format!("at = [0, 3000], heading = '90deg', depth = '{depth}m'"), "");
    let mut w = sea(0.0, &text(280.0));
    let (own, boat) = (id(&w, "player"), id(&w, "boat"));
    run(&mut w, 3.0, |_| {});
    assert_eq!(w.sounds(own).len(), 1);
    order(&mut w, boat, &[steer(0.0, 0.0), Order::Dive(f64::INFINITY)]);
    run(&mut w, 60.0, |_| {});
    assert_eq!(w.get(boat).unwrap().noise(), 0.0, "it lies on the ground");
    run(&mut w, 65.0, |_| {});
    assert!(w.sounds(own).is_empty(), "what is silent is given up");
    // A ping still finds it.
    order(&mut w, own, &[Order::Ping]);
    run(&mut w, 0.2, |_| {});
    assert!(contact(&w, "player").is_some_and(|c| c.class == Class::Submarine && c.under && c.position.y < -250.0));
    // Breaking free is loud.
    order(&mut w, boat, &[steer(0.4, 0.0)]);
    run(&mut w, 5.0, |_| {});
    assert!(w.get(boat).unwrap().noise() > 100.0);
}

#[test]
fn two_ships_of_a_net_find_the_place_together() {
    let text = |second: &str, third: &str| unit("player", "partner", "blue", "at = [0, 0]", "") + &unit("other", second, "blue", "at = [5000, 0], heading = '330deg'", "") + &unit("third", third, "blue", "at = [2000, -9000]", "") + &unit("drum", "drum", "red", "at = [1000, 5000], heading = '90deg'", "");
    let known = |second: &str, third: &str| {
        let mut w = sea(0.0, &text(second, third));
        run(&mut w, 60.0, |_| {});
        contact(&w, "player").map(|c| miss(&w, "drum", flat(c.at(w.time()))))
    };
    for (second, third) in [("partner", "ear"), ("stranger", "herald")] {
        let off = known(second, third).expect("two bearings cross");
        assert!(off < 400.0, "{off:.0} m with {second} and {third}");
    }
    assert_eq!(known("ear", "herald"), None, "a partner without a net does not help");
    assert_eq!(known("stranger", "ear"), None, "a partner on another net needs a relay");
}

#[test]
fn places_that_are_only_heard_draw_no_automatic_fire() {
    let mut w = sea(0.0, &(unit("armed", "armed", "blue", "at = [0, 0]", "ping = true") + &unit("mute", "ear", "red", "at = [0, 4000], heading = '90deg'", "")));
    let (own, mute) = (id(&w, "armed"), id(&w, "mute"));
    let events = run(&mut w, 40.0, |_| {});
    assert!(contact(&w, "armed").is_some_and(|c| c.is_heard()), "the crew pings on its own");
    assert!(!events.iter().any(|(_, e)| matches!(e, Event::Fired { .. })));
    // A look at the target counts more than the next pings.
    w.observe(w.get(own).unwrap().side.unwrap(), mute);
    let events = run(&mut w, 7.0, |_| {});
    assert!(contact(&w, "armed").is_some_and(|c| !c.is_heard()) && events.iter().any(|(_, e)| matches!(e, Event::Fired { .. })));
}

#[test]
fn guns_do_not_fire_at_what_is_under_water() {
    for (kind, extra, expected) in [("boat", ", depth = '100m'", Err(Refusal::UnderWater)), ("ear", "", Ok(()))] {
        let mut w = sea(0.0, &(unit("player", "armed", "blue", "at = [0, 0]", "") + &unit("other", kind, "red", &format!("at = [0, 3000], heading = '90deg'{extra}"), "")));
        let own = id(&w, "player");
        order(&mut w, own, &[Order::Ping]);
        run(&mut w, 0.2, |_| {});
        let found = contact(&w, "player").expect("the echo tells the place").id;
        order(&mut w, own, &[Order::Target(Some(found))]);
        run(&mut w, 5.0, |_| {});
        assert_eq!(w.can_launch(own, w.get(own).unwrap().kind.component("gun").unwrap()), expected, "{kind}");
    }
}

#[test]
fn a_layer_adds_two_stages_of_depth() {
    let stages = |layer: f64| {
        let w = {
            let mut w = sea(layer, &unit("boat", "boat", "red", "at = [0, 0]", ""));
            run(&mut w, 0.1, |_| {});
            w
        };
        let (dive, spec) = w.find("boat").unwrap().dive().unwrap();
        dive.stages(spec)
    };
    let deep = 300.0 - 8.0 - 15.0;
    use Stage::*;
    assert_eq!(stages(60.0), [(Surface, 0.0), (Periscope, 10.0), (AboveLayer, 40.0), (BelowLayer, 85.0), (Deep, deep), (Bottom, f64::INFINITY)]);
    assert_eq!(stages(30.0), [(Surface, 0.0), (Periscope, 10.0), (BelowLayer, 55.0), (Deep, deep), (Bottom, f64::INFINITY)], "too little room above");
    assert_eq!(stages(280.0), [(Surface, 0.0), (Periscope, 10.0), (AboveLayer, 260.0), (Deep, deep), (Bottom, f64::INFINITY)], "too little room below");
    let mut w = sea(60.0, &unit("boat", "boat", "red", "at = [0, 0]", ""));
    let boat = id(&w, "boat");
    for (depth, stage) in [(40.0, AboveLayer), (85.0, BelowLayer), (deep, Deep), (10.0, Periscope)] {
        order(&mut w, boat, &[Order::Dive(depth)]);
        let (dive, spec) = w.get(boat).unwrap().dive().unwrap();
        assert_eq!(dive.stage(spec), stage);
    }
}

#[test]
fn contradictions_in_sonars_and_noise_are_mistakes() {
    let mistakes = |text: &str, orders: &str| {
        let mut library = ships();
        add_unit(&mut library, "test:odd", text);
        add_map(&mut library, "test:map", "name = 'Sea'\nsize = '80km'\ndepth = '300m'");
        mission(&mut library, "test:map", &unit("player", "odd", "blue", "at = [0, 0]", orders));
        library.check().into_iter().map(|p| p.to_string()).filter(|p| p.contains("test:odd") || p.contains("ping")).collect::<Vec<_>>().join("\n")
    };
    let ship = DRUM.to_string() + EAR;
    assert_eq!(mistakes(&ship, "ping = true"), "");
    let found = mistakes(&ship.replace("full = 4", "full = 3"), "");
    assert!(found.contains("the noise of 3 at the highest speed is below that of 4 at rest"), "{found}");
    let found = mistakes(&ship.replace("ping = \"5km\"", "ping = \"3km\""), "");
    assert!(found.contains("the ping reaches 3000m, less than the 4000m at which the noise 1 is heard"), "{found}");
    let ashore = "name = 'Hut'\nclass = 'structure'\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nnoise = { quiet = 1, full = 2 }\nmotion = { type = 'fixed' }\n";
    let found = mistakes(&(ashore.to_string() + EAR), "");
    assert!(found.contains("only units with the motion \"ship\", \"torpedo\" or \"cloud\" make noise") && found.contains("only units with the motion \"ship\", \"torpedo\", \"buoy\" or \"helicopter\" can carry a sonar"), "{found}");
    let found = mistakes(DRUM, "ping = true");
    assert!(found.contains("\"player\" has no sonar with an entry \"ping\""), "{found}");
}

#[test]
fn missions_ask_who_has_heard_whom() {
    let triggers = "[objectives.listen]\ntext = 'Listen'\n[triggers.heard]\nwhen = { heard = { unit = 'drum', by = 'player' } }\ndo = [{ complete = 'listen' }]\n";
    for (kind, ends) in [("drum", true), ("tail", false)] {
        let mut w = sea(0.0, &(unit("player", "ear", "blue", "at = [0, 0]", "") + &unit("drum", kind, "red", "at = [0, 4000]", "") + triggers));
        let events = run(&mut w, 5.0, |_| {});
        assert_eq!(events.iter().any(|(_, e)| matches!(e, Event::Ended { success: true })), ends);
    }
}
