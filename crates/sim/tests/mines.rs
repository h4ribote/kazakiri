//! Mines: what sets them off, fields with their swept ways, who knows them, how captains avoid them, and how they are laid and cleared.

mod support;

use kazakiri_data::Library;
use kazakiri_data::unit::Class;
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::{Command, Drive, Event, Order, Unit, UnitId, World};
use support::*;

fn deep_sea() -> Library {
    let mut library = library();
    add_map(&mut library, "test:map", "name = 'Sea'\nsize = '80km'\ndepth = '200m'");
    library
}

fn sea(text: &str) -> World {
    try_world(deep_sea(), "test:map", text, 1).unwrap()
}

fn unit(name: &str, kind: &str, side: &str, start: &str, more: &str) -> String {
    format!("[units.{name}]\nunit = '{kind}'\nside = '{side}'\nstart = {{ {start} }}\n{more}\n")
}

/// Player far away from everything.
fn watcher() -> String {
    unit("player", "std:patrol_boat", "blue", "at = [-30000, -30000]", "")
}

fn route(name: &str, from: [i32; 2], to: [i32; 2], knots: i32) -> String {
    format!("[routes.{name}]\npoints = [{from:?}, {to:?}]\nspeed = '{knots}kt'\n")
}

fn field(side: &str, at: [i32; 2], radius: i32, count: u32, more: &str) -> String {
    format!("[fields.strait]\nunit = 'std:mine'\nside = '{side}'\nat = {at:?}\nradius = '{radius}m'\ncount = {count}\n{more}\n")
}

fn order(w: &mut World, unit: UnitId, orders: &[Order]) {
    w.step(&orders.iter().map(|o| Command { unit, order: o.clone() }).collect::<Vec<_>>());
}

fn mines(w: &World) -> Vec<&Unit> {
    w.units().iter().filter(|u| u.alive() && u.class() == Class::Mine).collect()
}

/// Puts an armed mine of a side into the way of a unit, some metres before its bow and to its right.
fn put_before(w: &mut World, unit: UnitId, ahead: f64, right: f64, side: &str) -> UnitId {
    let u = w.get(unit).unwrap();
    let bow = u.forward().with_y(0.0).normalize();
    let at = u.position + bow * (ahead - u.kind.hull.low.z) + DVec3::new(-bow.z, 0.0, bow.x) * right;
    let mine = w.insert(&"std:mine".into(), w.side(side), at.with_y(-4.0), DVec3::ZERO).unwrap();
    w.get_mut(mine).unwrap().born = -100.0;
    mine
}

#[test]
fn every_ship_that_passes_close_sets_a_mine_off_but_no_hovercraft_and_no_deep_boat() {
    let goes_off = |kind: &str, start: &str, side: &str, right: f64| {
        let mut w = sea(&(watcher() + &unit("ship", kind, "red", &format!("at = [0, 0], {start}"), "")));
        let ship = id(&w, "ship");
        let mine = put_before(&mut w, ship, 60.0, right, side);
        let events = run(&mut w, 45.0, |_| {});
        let exploded = events.iter().any(|(_, e)| matches!(e, Event::Exploded { on_water: true, .. }));
        assert_eq!(exploded, w.get(mine).is_none());
        let hurt = w.get(ship).is_none_or(|u| u.health < 0.8 * u.kind.def.health);
        assert_eq!(hurt, exploded);
        exploded
    };
    assert!(goes_off("std:red_corvette", "speed = '15kt'", "blue", 0.0));
    assert!(goes_off("std:red_corvette", "speed = '15kt'", "red", 0.0), "a mine does not know its own side");
    assert!(goes_off("std:red_corvette", "speed = '15kt'", "blue", 9.0), "it needs no touch");
    assert!(!goes_off("std:red_corvette", "speed = '15kt'", "blue", 14.0));
    assert!(!goes_off("std:red_landing_craft", "speed = '30kt'", "blue", 0.0), "a hovercraft passes above it");
    assert!(!goes_off("std:red_submarine", "speed = '8kt', depth = '60m'", "blue", 0.0), "a deep boat passes below it");
    assert!(goes_off("std:red_submarine", "speed = '8kt', depth = '9.2m'", "blue", 0.0));
}

#[test]
fn a_mine_tears_a_ship_open_and_dies_of_explosions_in_the_water() {
    let mut w = sea(&(watcher() + &unit("ship", "std:destroyer", "red", "at = [0, 0], speed = '15kt'", "")));
    let ship = id(&w, "ship");
    put_before(&mut w, ship, 40.0, 0.0, "blue");
    run(&mut w, 20.0, |_| {});
    let u = w.get(ship).unwrap();
    assert!(u.health < 0.7 * u.kind.def.health && u.flooding().is_some_and(|(f, _)| f.leaks() > 0.0));
    // A bomb goes off at the surface, which leaves the mine alone, and a depth rocket beside it.
    let mut w = sea(&watcher());
    let at = DVec3::new(5000.0, -4.0, 0.0);
    w.insert(&"std:mine".into(), w.side("red"), at, DVec3::ZERO).unwrap();
    for (kind, left) in [("test:bomb", 1), ("std:depth_rocket", 0)] {
        let falls = w.insert(&kind.into(), w.side("blue"), at.with_y(3.0) + DVec3::X * 4.0, DVec3::ZERO).unwrap();
        w.get_mut(falls).unwrap().born -= 0.8;
        let events = run(&mut w, 4.0, |_| {});
        assert!(events.iter().any(|(_, e)| matches!(e, Event::Exploded { .. })));
        assert_eq!(mines(&w).len(), left, "after {kind}");
    }
}

#[test]
fn fields_keep_their_mines_apart_and_their_swept_ways_free() {
    let text = watcher() + &route("channel", [0, -3000], [0, 3000], 10) + &field("red", [0, 0], 900, 40, "swept = { channel = '300m' }\nknown = ['blue']");
    let places = |seed: u64| {
        let w = try_world(deep_sea(), "test:map", &text, seed).unwrap();
        mines(&w).iter().map(|m| m.position).collect::<Vec<_>>()
    };
    let all = places(1);
    assert_eq!((all.len(), &all), (40, &places(2)), "a field is the same every time");
    for (i, a) in all.iter().enumerate() {
        assert!(a.with_y(0.0).length() <= 900.0 && a.x.abs() >= 150.0 && a.y == -4.0, "{a}");
        assert!(all[i + 1..].iter().all(|b| a.distance(*b) >= 60.0));
    }
    assert!(all.iter().any(|a| a.x < 0.0) && all.iter().any(|a| a.x > 0.0));
    let w = sea(&text);
    let own = id(&w, "player");
    assert_eq!((w.charted(own).count(), w.known_fields(own).count()), (40, 1));
    assert!(w.charted(own).all(|m| !m.own));
    let hidden = sea(&text.replace("known = ['blue']", ""));
    assert_eq!((hidden.charted(own).count(), hidden.known_fields(own).count()), (0, 0), "nobody told the other side");
}

/// Runs an automatic ship along a route through a field, and gives its remaining health as a share, the farthest it went aside and whether it arrived.
fn cross(kind: &str, side: &str, count: u32, more: &str) -> (f64, f64, bool) {
    let text = watcher() + &unit("ship", kind, side, "at = [0, -4000], speed = '12kt'", "orders = { route = 'through' }") + &route("through", [0, -3500], [0, 5000], 14) + &route("channel", [0, -2000], [0, 2000], 10) + &field("red", [0, 0], 700, count, more);
    let mut w = sea(&text);
    let ship = id(&w, "ship");
    let (mut aside, mut arrived) = (0.0f64, false);
    for _ in 0..2400 {
        run(&mut w, 1.0, |_| {});
        let Some(u) = w.get(ship).filter(|u| u.alive()) else { return (0.0, aside, false) };
        aside = aside.max(u.position.x.abs());
        arrived |= u.position.z < -4000.0;
        if arrived {
            break;
        }
    }
    let u = w.get(ship).unwrap();
    (u.health / u.kind.def.health, aside, arrived)
}

#[test]
fn a_captain_goes_around_the_mines_that_the_side_knows_and_runs_into_others() {
    for kind in ["std:red_corvette", "std:red_frigate"] {
        let (health, aside, arrived) = cross(kind, "red", 60, "");
        assert!(health == 1.0 && arrived && aside > 60.0, "{kind}: {health:.2} after {aside:.0} m to the side, {arrived}");
    }
    let (health, _, _) = cross("std:red_frigate", "blue", 60, "");
    assert!(health < 0.9, "nobody warns the other side: {health:.2}");
}

#[test]
fn a_captain_follows_a_swept_way() {
    let (health, aside, arrived) = cross("std:red_corvette", "red", 60, "swept = { channel = '260m' }");
    assert!(health == 1.0 && arrived && aside < 80.0, "{health:.2} after {aside:.0} m to the side, {arrived}");
}

#[test]
fn a_ping_finds_mines_and_warns_of_those_ahead() {
    let mut w = sea(&(unit("player", "std:corvette", "blue", "at = [0, 0], speed = '8kt'", "") + &unit("other", "std:patrol_boat", "red", "at = [30000, 30000]", "")));
    let own = id(&w, "player");
    order(&mut w, own, &[Order::Drive(Drive { throttle: 0.3, turn: 0.0, brake: false })]);
    let mine = put_before(&mut w, own, 500.0, 5.0, "red");
    assert_eq!(w.mine_ahead(own), None, "nobody knows of it");
    order(&mut w, own, &[Order::Ping]);
    run(&mut w, 1.0, |_| {});
    let found: Vec<_> = w.known(own).iter().filter(|c| c.class == Class::Mine).cloned().collect();
    assert_eq!(found.len(), 1);
    let place = w.get(mine).unwrap().position;
    assert!(found[0].hostile && found[0].under && found[0].position.distance(place) < 60.0);
    // It lies still, so that nobody forgets it.
    order(&mut w, own, &[Order::Drive(Drive { throttle: 0.0, turn: 0.0, brake: false })]);
    run(&mut w, 200.0, |_| {});
    assert!(w.known(own).iter().any(|c| c.class == Class::Mine));
    // A mine beside the way is no danger, and one far ahead not yet.
    let mut w = sea(&unit("player", "std:corvette", "blue", "at = [0, 0]", ""));
    let own = id(&w, "player");
    for (ahead, right, warns) in [(200.0, 0.0, true), (200.0, 70.0, false), (900.0, 0.0, false), (-300.0, 0.0, false)] {
        let mine = put_before(&mut w, own, ahead, right, "red");
        w.observe(w.side("blue").unwrap(), mine);
        assert_eq!(w.mine_ahead(own).is_some(), warns, "{ahead} m ahead and {right} m beside");
        w.get_mut(mine).unwrap().position.x += 9000.0;
        w.observe(w.side("blue").unwrap(), mine);
    }
}

#[test]
fn rockets_clear_mines_and_the_mission_counts_the_rest() {
    let trigger = "[triggers.first]\nwhen = { cleared = { field = 'strait', left = 2 } }\ndo = [{ message = { text = 'two' } }]\n[triggers.all]\nwhen = { cleared = { field = 'strait' } }\ndo = [{ message = { text = 'none' } }]\n";
    let mut w = sea(&(unit("player", "std:corvette", "blue", "at = [0, 0]", "") + &unit("other", "std:patrol_boat", "red", "at = [30000, 30000]", "") + &field("red", [0, 700], 150, 3, "") + trigger));
    let own = id(&w, "player");
    let rocket = part(&w, own, "rocket");
    let mut said = vec![];
    for _ in 0..12 {
        order(&mut w, own, &[Order::Ping]);
        said.extend(run(&mut w, 1.0, |_| {}));
        let Some(contact) = w.known(own).iter().find(|c| c.class == Class::Mine).map(|c| c.id) else { break };
        order(&mut w, own, &[Order::Target(Some(contact))]);
        assert_eq!(w.can_launch(own, part(&w, own, "gun")), Err(Refusal::UnderWater));
        run(&mut w, 5.0, |_| {});
        for _ in 0..3 {
            order(&mut w, own, &[Order::Launch("rocket".into())]);
            said.extend(run(&mut w, 0.8, |_| {}));
        }
        said.extend(run(&mut w, 12.0, |_| {}));
        order(&mut w, own, &[Order::Target(None)]);
        w.get_mut(own).unwrap().equipment[rocket].count = 36;
    }
    let texts: Vec<_> = said.iter().filter_map(|(_, e)| if let Event::Message { text, .. } = e { Some(text.get("en").to_string()) } else { None }).collect();
    assert_eq!((mines(&w).len(), texts), (0, vec!["two".to_string(), "none".to_string()]));
    assert!(!w.known(own).iter().any(|c| c.class == Class::Mine), "the crew sees the columns of water");
}

#[test]
fn an_automatic_ship_lays_a_row_of_mines_on_its_way_and_does_not_meet_them() {
    let text = watcher() + &unit("layer", "std:red_corvette", "red", "at = [0, -3000], speed = '10kt'", "orders = { route = 'row', lay = 'strait' }") + &route("row", [0, -2000], [0, 4000], 12) + "[zones.strait]\nat = [0, 0]\nradius = '500m'\n";
    let mut w = sea(&text);
    let layer = id(&w, "layer");
    run(&mut w, 700.0, |_| {});
    let all: Vec<DVec3> = mines(&w).iter().map(|m| m.position).collect();
    assert!((9..=11).contains(&all.len()), "{} mines", all.len());
    for m in &all {
        assert!(m.x.abs() < 40.0 && m.z.abs() < 640.0 && (m.y + 4.0).abs() < 0.1, "{m}");
        assert!(all.iter().all(|o| o == m || o.distance(*m) > 80.0));
    }
    assert_eq!(w.charted(layer).filter(|m| m.own).count(), all.len(), "its side knows them");
    let u = w.get(layer).unwrap();
    assert!(u.health == u.kind.def.health && w.charted(id(&w, "player")).count() == 0);
    // The chart follows where they have gone down.
    assert!(w.charted(layer).all(|c| all.iter().any(|m| m.distance(c.at) < 15.0)));
}

#[test]
fn a_boat_lays_mines_from_its_tubes_and_they_rise_to_their_depth() {
    let mut w = sea(&unit("player", "std:submarine", "blue", "at = [0, 0], speed = '6kt', depth = '60m'", ""));
    let own = id(&w, "player");
    order(&mut w, own, &[Order::Launch("mine".into())]);
    let mine = mines(&w)[0].id;
    assert!(w.get(mine).unwrap().position.y < -50.0);
    run(&mut w, 40.0, |_| {});
    let place = w.get(mine).unwrap().position;
    assert!((place.y + 4.0).abs() < 0.1, "at {place:.1}");
    run(&mut w, 60.0, |_| {});
    assert!(w.get(mine).unwrap().position.distance(place) < 0.1, "it stays on its anchor");
}

#[test]
fn mines_break_on_land() {
    let mut library = library();
    let text = on_the_archipelago(&mut library);
    let mut w = World::new(&library, &kazakiri_sim::Kinds::new(&library).unwrap(), &text, 1).unwrap();
    let high = (0..4000).map(|i| DVec2::from_angle(i as f64) * i as f64 * 5.0).find(|p| w.terrain.ground(p.x, p.y) > 20.0).expect("there is land");
    let mine = w.insert(&"std:mine".into(), None, DVec3::new(high.x, w.terrain.ground(high.x, high.y) + 10.0, high.y), DVec3::ZERO).unwrap();
    let events = run(&mut w, 5.0, |_| {});
    assert!(w.get(mine).is_none() && !events.iter().any(|(_, e)| matches!(e, Event::Exploded { .. })));
}

/// Mission on a map with land.
fn on_the_archipelago(library: &mut Library) -> kazakiri_data::Id {
    kazakiri_testing::furnish(library);
    kazakiri_testing::on_archipelago(library, "std:training")
}

#[test]
fn mistakes_in_fields_and_mines_are_reported() {
    let mistakes = |text: &str| {
        let mut library = deep_sea();
        let id = mission(&mut library, "test:map", &(watcher() + text));
        library.check().into_iter().map(|p| p.to_string()).filter(|p| p.contains(&id.0)).collect::<Vec<_>>().join("\n")
    };
    assert_eq!(mistakes(&field("red", [0, 0], 700, 20, "")), "");
    let expect = |text: &str, message: &str| {
        let found = mistakes(text);
        assert!(found.contains(message), "{found}");
    };
    expect(&field("green", [0, 0], 700, 20, ""), "side \"green\"");
    expect(&field("red", [0, 0], 700, 20, "swept = { nowhere = '100m' }"), "route \"nowhere\"");
    expect(&(route("channel", [0, 0], [0, 100], 5) + &field("red", [0, 0], 700, 20, "swept = { channel = '0m' }")), "a swept way is wider than 0m");
    expect(&field("red", [0, 0], 700, 20, "").replace("std:mine", "std:torpedo"), "is no mine");
    expect("[triggers.t]\nwhen = { cleared = { field = 'x' } }\ndo = []\n", "field \"x\"");
    expect(&unit("m", "std:mine", "red", "at = [0, 0]", ""), "is a mine, which belongs into a table \"fields\"");
    expect(&(unit("d", "std:destroyer", "red", "at = [0, 0]", "orders = { lay = 'z' }") + "[zones.z]\nat = [0, 0]\nradius = '1km'\n"), "is no ship with a launcher for mines");
    // What depends on the map is found by the check of the places.
    let placed = |text: &str| {
        let mut library = deep_sea();
        let id = mission(&mut library, "test:map", &(watcher() + text));
        let kinds = kazakiri_sim::Kinds::new(&library).unwrap();
        let terrain = kazakiri_terrain::Terrain::new(&library.maps[&"test:map".into()], &library).unwrap();
        kazakiri_sim::places::check(&library, &kinds, &library.missions[&id].value, &terrain, &|_| false).into_iter().map(|(item, message)| format!("{item}: {message}")).collect::<Vec<_>>().join("\n")
    };
    assert_eq!(placed(&field("red", [0, 0], 700, 20, "")), "");
    assert!(placed(&field("red", [0, 0], 100, 50, "")).contains("of the 50 mines have room"));
    assert!(placed(&(field("red", [0, 0], 300, 30, "") + &unit("s", "std:destroyer", "red", "at = [0, 0]", ""))).contains("starts beside a mine of the field \"strait\""));
    let mut library = library();
    let text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/std/units/mine.toml")).unwrap();
    add_unit(&mut library, "test:odd", &text.replace("class = \"mine\"", "class = \"ship\""));
    add_unit(&mut library, "test:dud", &text.replace("type = \"warhead\"\ndamage = 260\npenetration = 450\nradius = \"16m\"\nfuse = \"5m\"\nagainst = [\"ship\", \"submarine\"]\narming = \"45s\"", "type = \"warning\"\nbands = []"));
    let found = library.check().into_iter().map(|p| p.to_string()).collect::<Vec<_>>().join("\n");
    assert!(found.contains("contradicts the motion \"buoy\"") && found.contains("a mine without a warhead does no harm"), "{found}");
}
