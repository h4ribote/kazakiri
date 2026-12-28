//! Things of the map: what they stop, what they hide, and how they fall.

mod land;
mod support;

use kazakiri_data::{Library, Prop};
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::{Command, Drive, Event, Loss, Order, STEP, Struck, UnitId, World};
use kazakiri_testing::entry;
use land::*;
use std::fmt::Write;
use support::*;

const PLAIN: &str = "name = 'Site'\nsize = '20km'\nlayers.land = { type = 'plateau', at = [0, 0], radius = '4km', height = '50m', blend = '1km' }\n";
/// No plants grow above the tree line, which lies below the land.
const BARE: &str = "ground = { tree_line = '-1km' }\n";

const PROPS: &[(&str, &str)] = &[
    ("test:garden_wall", "name = 'Garden wall'\nmodel = 'std:bunker'\nhealth = 25\narmor = 10\nvehicles = 'falls'\njoint = '4m'\nsolids.wall = { size = ['0.4m', '2m', '4m'] }"),
    // Its ruin is a wall as well.
    ("test:old_wall", "name = 'Old wall'\nmodel = 'std:bunker'\nhealth = 25\narmor = 10\nvehicles = 'falls'\njoint = '4m'\nruin = 'test:garden_wall'\nsolids.wall = { size = ['0.4m', '2m', '4m'] }"),
    ("test:fence", "name = 'Fence'\nmodel = 'std:bunker'\nhealth = 3\nvehicles = 'falls'\nstops_shots = false\nblocks_sight = false\njoint = '4m'\nsolids.fence = { size = ['0.2m', '1.5m', '4m'] }"),
    ("test:net", "name = 'Net'\nmodel = 'std:bunker'\nhealth = 5\nvehicles = 'yields'\nstops_shots = false\nsolids.net = { size = ['12m', '4m', '12m'] }"),
    ("test:hut", "name = 'Hut'\nmodel = 'std:bunker'\nhealth = 150\narmor = 20\nruin = 'test:rubble'\nsolids.hut = { size = ['12m', '6m', '12m'] }"),
    ("test:rubble", "name = 'Rubble'\nmodel = 'std:bunker'\nhealth = 100\narmor = 20\nsolids.heap = { size = ['12m', '1.5m', '12m'] }"),
    ("test:stack", "name = 'Stack'\nmodel = 'std:bunker'\nhealth = 200\narmor = 40\nsolids.stack = { size = ['4m', '60m', '4m'] }"),
    ("test:mast", "name = 'Mast'\nmodel = 'std:bunker'\nhealth = 2\nvehicles = 'falls'\nstops_shots = false\nblocks_sight = false\nsolids.mast = { size = ['0.2m', '60m', '0.2m'] }"),
    ("test:mole", "name = 'Mole'\nmodel = 'std:bunker'\nhealth = 5000\narmor = 300\njoint = '10m'\nsolids.stones = { at = [0, -6, 0], size = ['10m', '9m', '10m'] }"),
    ("test:float", "name = 'Float'\nmodel = 'std:bunker'\nhealth = 20\nsolids.body = { at = [0, -1, 0], size = ['2m', '2m', '2m'] }"),
];

const SHOT: &str = r#"
name = "Shot"
class = "shell"
signature = { front = "0.001m2", side = "0.001m2", rear = "0.001m2" }
motion = { type = "missile", drag = 0.0, max_load = 0, lifetime = "12s" }
components.head = { type = "warhead", damage = 60, penetration = 100, radius = "3m", fuse = "0m", arming = "0s" }
"#;
/// Bomb that goes off after a tenth of a second.
const BOMB: &str = r#"
name = "Bomb"
class = "missile"
signature = { front = "0.001m2", side = "0.001m2", rear = "0.001m2" }
motion = { type = "missile", drag = 0.0, max_load = 0, lifetime = "0.1s" }
components.head = { type = "warhead", damage = 40, penetration = 1000, radius = "40m", fuse = "0m", arming = "0s" }
"#;

fn props() -> Library {
    let mut library = land_library();
    for (id, text) in PROPS {
        library.props.insert((*id).into(), entry::<Prop>(text));
    }
    add_unit(&mut library, "test:shot", SHOT);
    add_unit(&mut library, "test:bomb", BOMB);
    library
}

fn try_site(map: &str, units: &str) -> Result<World, String> {
    let mut library = props();
    add_map(&mut library, "test:site", map);
    try_world(library, "test:site", units, 1)
}

/// World on level land without plants and with the given things.
fn site(things: &str, units: &str) -> World {
    try_site(&format!("{PLAIN}{BARE}{things}"), units).unwrap_or_else(|e| panic!("{e}"))
}

fn unit(name: &str, kind: &str, side: &str, at: [f64; 2], heading: f64, orders: &str) -> String {
    format!("[units.{name}]\nunit = '{kind}'\nside = '{side}'\nstart = {{ at = [{}, {}], heading = '{heading}deg' }}\norders = {{ {orders} }}\n", at[0], at[1])
}

fn north(w: &World, unit: UnitId) -> f64 {
    -w.get(unit).unwrap().position.z
}

/// Lets a vehicle of a kind go straight to the north from the middle of the map for a time.
fn charge(kind: &str, things: &str, seconds: f64) -> (World, UnitId, f64) {
    let mut w = site(things, &unit("a", kind, "blue", [0.0, 0.0], 0.0, ""));
    let a = id(&w, "a");
    let mut slowest = f64::MAX;
    for i in 0..(seconds / STEP) as usize {
        w.step(&[Command { unit: a, order: Order::Drive(Drive { throttle: 1.0, turn: 0.0, brake: false }) }]);
        if i > 1200 {
            slowest = slowest.min(w.get(a).unwrap().velocity.length());
        }
    }
    (w, a, slowest)
}

fn across(prop: &str) -> String {
    format!("lines.a = {{ prop = '{prop}', points = [[-40, 120], [40, 120]] }}\n")
}

#[test]
fn a_wall_stops_a_car_and_falls_to_a_tank() {
    let (w, car, _) = charge("test:car", &across("test:garden_wall"), 25.0);
    assert!((110.0..120.0).contains(&north(&w, car)) && w.statics().losses().is_empty(), "the car is at {:.1} m", north(&w, car));
    let (free, tank, fast) = charge("test:tank", "", 25.0);
    let (w, _, slow) = charge("test:tank", &across("test:garden_wall"), 25.0);
    assert!(north(&w, tank) > 150.0 && north(&w, tank) < north(&free, tank) && slow < fast, "the tank is at {:.1} m", north(&w, tank));
    let losses = w.statics().losses();
    assert!((1..=2).contains(&losses.len()) && losses.iter().all(|l| l.ruin.is_none() && l.push.is_some_and(|p| p.abs() < 0.1)), "{losses:?}");
    assert!(losses.iter().all(|l| w.statics().prop(l.thing).is_none()));
}

#[test]
fn wheels_break_light_things_and_nobody_breaks_a_house() {
    let (w, car, _) = charge("test:car", &across("test:fence"), 25.0);
    assert!(north(&w, car) > 150.0 && !w.statics().losses().is_empty());
    let (w, car, _) = charge("test:car", "objects.a = { prop = 'test:net', at = [0, 120] }", 25.0);
    assert!(north(&w, car) > 150.0 && w.statics().losses().is_empty(), "a net lets everybody through");
    for kind in ["test:car", "test:tank"] {
        let (w, a, _) = charge(kind, "objects.a = { prop = 'test:hut', at = [0, 120] }", 25.0);
        assert!((105.0..114.0).contains(&north(&w, a)) && w.statics().losses().is_empty(), "{kind} is at {:.1} m", north(&w, a));
    }
}

#[test]
fn vehicles_get_away_from_a_wall_that_they_touch_or_stand_on() {
    // The front of a tank at rest and its corner in a turn on the spot push the wall over, and one below the vehicle has already given way.
    for (kind, prop, east, heading) in [("test:tank", "test:garden_wall", 0.0, 40.0), ("test:car", "test:garden_wall", 0.0, 40.0), ("test:car", "test:old_wall", 0.0, 40.0), ("test:tank", "test:garden_wall", 2.1, 0.0), ("test:tank", "test:garden_wall", 3.75, 270.0)] {
        let wall = &format!("lines.a = {{ prop = '{prop}', points = [[0, -30], [0, 30]] }}");
        let text = "[routes.away]\npoints = [[-300, 0]]\nspeed = '10m/s'\n".to_string() + &unit("a", kind, "blue", [east, 0.0], heading, "route = 'away'");
        let mut world = site(wall, &text);
        let a = id(&world, "a");
        run(&mut world, 90.0, |_| {});
        let at = world.get(a).unwrap().position;
        assert!(DVec2::new(at.x + 300.0, at.z).length() < 15.0, "{kind} from {east} is at {at:.0}");
        assert!(!world.statics().losses().is_empty());
    }
}

#[test]
fn surfaces_decide_about_the_speed() {
    let speed = |things: &str| {
        let (w, car, _) = charge("test:car", things, 60.0);
        w.get(car).unwrap().velocity.length()
    };
    let (road, open) = (speed("roads.a = { surface = 'std:main_road', through = [[0, -100], [0, 2000]] }"), speed(""));
    let mud = "areas.a = { cover = 'test:mud', outline = [[-100, -100], [-100, 2000], [100, 2000], [100, -100]] }";
    let mut library = props();
    library.surfaces.insert("test:mud".into(), entry("name = 'Mud'\ncolors = ['#504030']\nresistance = 3"));
    add_map(&mut library, "test:site", &format!("{PLAIN}{BARE}{mud}"));
    let mut w = try_world(library, "test:site", &unit("a", "test:car", "blue", [0.0, 0.0], 0.0, ""), 1).unwrap();
    let a = id(&w, "a");
    for _ in 0..(60.0 / STEP) as usize {
        w.step(&[Command { unit: a, order: Order::Drive(Drive { throttle: 1.0, turn: 0.0, brake: false }) }]);
    }
    let soft = w.get(a).unwrap().velocity.length();
    println!("{road:.1} m/s on a road, {open:.1} m/s on open land, {soft:.1} m/s in mud");
    assert!(road > 24.0 && open < road - 1.0 && soft < open - 2.0);
}

/// Fires a shell from the south at a place 2 m above the ground, and lets it arrive.
fn shoot(w: &mut World, by: UnitId, from: [f64; 2]) -> Vec<(f64, Event)> {
    let place = DVec3::new(from[0], w.terrain.surface(from[0], -from[1]) + 2.0, -from[1]);
    w.release(&"test:shot".into(), by, place, DVec3::NEG_Z * 1000.0, None).unwrap();
    run(w, 1.0, |_| {})
}

#[test]
fn a_house_stops_shells_and_falls_after_enough_of_them() {
    let units = unit("gun", "test:tank", "red", [300.0, 0.0], 0.0, "") + &unit("tank", "test:strong_tank", "blue", [0.0, 340.0], 0.0, "");
    let mut w = site("objects.a = { prop = 'test:hut', at = [0, 300] }", &units);
    let (gun, tank) = (id(&w, "gun"), id(&w, "tank"));
    let hit = |events: &[(f64, Event)]| events.iter().any(|(_, e)| matches!(e, Event::Damaged { unit, .. } if *unit == tank));
    let struck = |events: &[(f64, Event)]| events.iter().find_map(|(_, e)| if let Event::Exploded { at, .. } = e { Some(-at.z) } else { None }).unwrap();
    // 60 of 150 points of health go with every shell.
    for left in [2, 1, 0] {
        let events = shoot(&mut w, gun, [0.0, 0.0]);
        assert!(!hit(&events) && (struck(&events) - 294.0).abs() < 0.01, "at {:.2} m", struck(&events));
        assert_eq!(w.statics().losses().len(), usize::from(left == 0));
    }
    let loss = w.statics().losses()[0].clone();
    assert_eq!(loss, Loss { thing: loss.thing, ruin: Some("test:rubble".into()), push: None });
    assert_eq!(w.statics().prop(loss.thing).unwrap().name.get("en"), "Rubble");
    // The rubble is lower than the way of the shells.
    assert!(hit(&shoot(&mut w, gun, [0.0, 0.0])));
}

#[test]
fn rounds_wear_a_wall_down_and_then_go_through() {
    // The gun of the vehicle does 5 points of damage per round, and its rounds go through the armor of the wall with ease.
    let fire = |things: &str, penetration: f64| {
        let mut library = props();
        let mut entry = library.units[&"std:ifv".into()].clone();
        let mut ifv = (*entry.value).clone();
        let kazakiri_data::unit::Component::Gun(gun) = &mut ifv.components["gun"] else { panic!() };
        (gun.damage, gun.penetration, gun.spread) = (5.0, penetration, kazakiri_data::quantity::Angle(1e-6));
        entry.value = ifv.into();
        library.units.insert("test:ifv".into(), entry);
        add_map(&mut library, "test:site", &format!("{PLAIN}{BARE}{things}"));
        let units = unit("player", "test:ifv", "blue", [0.0, 0.0], 0.0, "") + &unit("truck", "test:car", "red", [0.0, 150.0], 90.0, "");
        let mut w = try_world(library, "test:site", &units, 1).unwrap();
        let (me, truck) = (id(&w, "player"), id(&w, "truck"));
        w.get_mut(truck).unwrap().health = 1e6;
        let look = (w.get(truck).unwrap().position - w.get(me).unwrap().position + DVec3::NEG_Y * 0.8).normalize();
        w.step(&[Command { unit: me, order: Order::Drive(Drive::default()) }, Command { unit: me, order: Order::Aim(Some(look)) }]);
        run(&mut w, 1.0, |_| {});
        w.step(&[Command { unit: me, order: Order::Fire("gun".into(), true) }]);
        let events = run(&mut w, 3.0, |_| {});
        // What the rounds have met in their order, and where.
        let struck = events.iter().filter_map(|(_, e)| if let Event::Struck { at, what, .. } = e { Some((-at.z, *what)) } else { None });
        (struck.collect::<Vec<_>>(), w.statics().losses().len())
    };
    let wall = |prop: &str| format!("objects.a = {{ prop = '{prop}', at = [0, 100], heading = '90deg' }}");
    let (struck, losses) = fire(&wall("test:garden_wall"), 75.0);
    assert!(struck.len() > 12 && losses == 1, "{struck:?}");
    assert!(struck[..5].iter().all(|(north, what)| (north - 99.8).abs() < 0.01 && matches!(what, Struck::Thing { share, .. } if *share == 1.0)), "{struck:?}");
    assert!(struck[5..].iter().all(|(_, what)| matches!(what, Struck::Unit { .. })), "{struck:?}");
    // The armor of the wall holds weak rounds, and a fence holds none.
    let (struck, losses) = fire(&wall("test:garden_wall"), 3.0);
    assert!(losses == 0 && struck.len() > 12 && struck.iter().all(|(_, what)| matches!(what, Struck::Thing { share, .. } if *share < 0.05)), "{struck:?}");
    let (struck, losses) = fire(&wall("test:fence"), 75.0);
    assert!(losses == 0 && struck.iter().all(|(_, what)| matches!(what, Struck::Unit { .. })), "{struck:?}");
}

#[test]
fn a_wall_shelters_from_a_blast() {
    let harm = |things: &str| {
        let mut w = site(things, &unit("tank", "test:tank", "blue", [0.0, 0.0], 90.0, ""));
        let (tank, y) = (id(&w, "tank"), w.terrain.surface(0.0, 0.0));
        w.insert(&"test:bomb".into(), w.side("red"), DVec3::new(0.0, y + 1.0, 15.0), DVec3::ZERO).unwrap();
        run(&mut w, 0.5, |_| {});
        (100.0 - w.get(tank).unwrap().health, w.statics().losses().len())
    };
    let (open, _) = harm("");
    let (behind, losses) = harm("lines.a = { prop = 'test:garden_wall', points = [[-20, -8], [20, -8]] }");
    assert!(open > 15.0 && (behind - open / 4.0).abs() < 0.01, "{behind:.1} behind a wall and {open:.1} without one");
    assert!(losses > 0 && losses < 10, "{losses} pieces of the wall fall");
    // One on the other side does not help.
    assert_eq!(harm("lines.a = { prop = 'test:garden_wall', points = [[-20, 8], [20, 8]] }").0, open);
}

fn knows(w: &World, who: UnitId) -> bool {
    w.known(who).iter().any(|c| w.time() - c.seen < 1.5)
}

#[test]
fn sight_ends_at_a_house_until_it_falls() {
    let units = unit("eyes", "test:hunter", "blue", [0.0, 0.0], 0.0, "hold_fire = true") + &unit("tank", "test:tank", "red", [0.0, 500.0], 0.0, "");
    let seen = |things: &str| {
        let mut w = site(things, &units);
        run(&mut w, 2.0, |_| {});
        knows(&w, id(&w, "eyes"))
    };
    assert!(seen("") && !seen("objects.a = { prop = 'test:hut', at = [0, 300] }") && seen("objects.a = { prop = 'test:hut', at = [20, 300] }"));
    assert!(seen("lines.a = { prop = 'test:fence', points = [[-20, 300], [20, 300]] }"), "a fence hides nothing");
    // Who stands below a net looks out of it, but is not seen.
    assert!(seen("objects.a = { prop = 'test:net', at = [0, 0] }") && !seen("objects.a = { prop = 'test:net', at = [0, 500] }"));

    let mut w = site("objects.a = { prop = 'test:hut', at = [0, 300] }", &units);
    let (eyes, tank) = (id(&w, "eyes"), id(&w, "tank"));
    run(&mut w, 2.0, |_| {});
    for _ in 0..3 {
        assert!(!knows(&w, eyes));
        shoot(&mut w, tank, [0.0, 200.0]);
    }
    run(&mut w, 1.0, |_| {});
    assert!(w.statics().losses().len() == 1 && knows(&w, eyes), "nobody has moved, but the rubble hides less");
}

#[test]
fn woods_swallow_the_sight() {
    let wood = "areas.wood = { cover = 'std:conifer_wood', outline = [[-1500, 700], [1500, 700], [1500, 2500], [-1500, 2500]] }";
    // Largest distance to a tank in a depth of the wood from which it is recognized from the open land in front of it.
    let reach = |depth: f64, map: &str| {
        let sees = |distance: f64| {
            let units = unit("eyes", "test:hunter", "blue", [0.0, 700.0 + depth - distance], 0.0, "hold_fire = true") + &unit("tank", "test:tank", "red", [0.0, 700.0 + depth], 90.0, "");
            let mut w = try_site(map, &units).unwrap();
            run(&mut w, 2.0, |_| {});
            knows(&w, id(&w, "eyes"))
        };
        let (mut near, mut far) = (0.0, 2800.0);
        while far - near > 50.0 {
            let middle = (near + far) / 2.0;
            if sees(middle) { near = middle } else { far = middle }
        }
        near
    };
    let map = format!("{PLAIN}{wood}");
    // The wood becomes dense over its first 60 m.
    let (open, edge, inside) = (reach(90.0, &format!("{PLAIN}{BARE}")), reach(90.0, &map), reach(200.0, &map));
    println!("{open:.0} m on open land, {edge:.0} m at the edge, {inside:.0} m inside");
    assert!(open > 2600.0 && edge > 300.0 && edge < 0.5 * open && inside < 200.0);
}

#[test]
fn weapons_wait_behind_a_house_and_fire_through_a_fence() {
    let shots = |things: &str| {
        let units = unit("gun", "test:hunter", "red", [0.0, 0.0], 0.0, "") + &unit("tank", "test:strong_tank", "blue", [0.0, 600.0], 90.0, "");
        let mut w = site(things, &units);
        let gun = id(&w, "gun");
        let events = run(&mut w, 8.0, |w| show_all(w, "red"));
        events.iter().filter(|(_, e)| matches!(e, Event::Fired { by, .. } if *by == gun)).count()
    };
    assert_eq!(shots("objects.a = { prop = 'test:hut', at = [0, 300] }"), 0);
    assert!(shots("") > 3 && shots("lines.a = { prop = 'test:fence', points = [[-20, 300], [20, 300]] }") > 3);
}

#[test]
fn a_human_looks_at_the_wall_and_not_through_it() {
    let mut w = site("objects.a = { prop = 'test:hut', at = [0, 300] }", &unit("player", "test:hunter", "blue", [0.0, 0.0], 0.0, ""));
    let me = id(&w, "player");
    w.step(&[Command { unit: me, order: Order::Drive(Drive::default()) }, Command { unit: me, order: Order::Aim(Some(DVec3::NEG_Z)) }]);
    run(&mut w, 0.2, |_| {});
    let at = w.lay(me, part(&w, me, "gun")).unwrap().at.unwrap();
    assert!((at.z + 294.0).abs() < 0.1, "looks at {at}");
}

/// Village on a road with bends: houses and garden walls along both sides, and gardens behind them.
fn village() -> String {
    let mut text = String::from("roads.main = { surface = 'std:main_road', through = [[0, -900], [40, -500], [-60, -200], [60, 100], [0, 400], [150, 700], [150, 1000]] }\n");
    // The bends lie within 60 m of the middle.
    let middle = |north: f64| [(-500.0, 40.0), (-200.0, -60.0), (100.0, 60.0), (400.0, 0.0)].windows(2).find(|w| north <= w[1].0).map_or(0.0, |w| w[0].1 + (w[1].1 - w[0].1) * (north - w[0].0) / (w[1].0 - w[0].0));
    for (i, north) in (-490..400).step_by(22).enumerate() {
        for side in [-1.0, 1.0] {
            let (east, n) = (middle(north as f64), format!("{i}{}", if side > 0.0 { "r" } else { "l" }));
            writeln!(text, "objects.h{n} = {{ prop = 'std:house_3', at = [{}, {north}], heading = '90deg' }}", east + side * 26.0).unwrap();
            writeln!(text, "objects.g{n} = {{ prop = 'std:house_1', at = [{}, {north}] }}", east + side * 60.0).unwrap();
            writeln!(text, "lines.w{n} = {{ prop = 'test:garden_wall', points = [[{}, {north}], [{}, {north}]] }}", east + side * 32.0, east + side * 52.0).unwrap();
        }
    }
    text
}

#[test]
fn a_convoy_stays_on_its_road_through_a_village() {
    let kinds = ["test:tank", "test:car", "test:car", "test:tank"];
    let mut units = String::from("[routes.trip]\npoints = [[0, 400], [150, 1000]]\nspeed = '12m/s'\n");
    for (i, kind) in kinds.iter().enumerate() {
        units += &unit(&format!("v{i}"), kind, "blue", [2.0 + i as f64 * -2.0, -780.0 - 25.0 * i as f64], 3.0, "route = 'trip'");
    }
    let mut w = site(&village(), &units);
    let ids: Vec<UnitId> = (0..kinds.len()).map(|i| id(&w, &format!("v{i}"))).collect();
    let flat = |p: DVec3| DVec2::new(p.x, p.z);
    let (mut strayed, mut left, mut counted) = (0.0f64, 0, 0);
    let end = DVec2::new(150.0, -1000.0);
    while !ids.iter().all(|i| flat(w.get(*i).unwrap().position).distance(end) < 110.0 && w.get(*i).unwrap().velocity.length() < 0.05) {
        assert!(w.time() < 260.0, "{:?}", ids.iter().map(|i| w.get(*i).unwrap().position).collect::<Vec<_>>());
        w.step(&[]);
        // The road ends at the last point, a little before the place where the first vehicle stops.
        for u in ids.iter().map(|i| w.get(*i).unwrap()).filter(|u| w.time() > 15.0 && flat(u.position).distance(end) > 15.0) {
            let place = flat(u.position);
            let on = w.terrain.layout().road_at(place, 20.0).unwrap_or_else(|| panic!("{place} is far from the road"));
            strayed = strayed.max(on.offset.abs());
            // The road leads to the north, so that its right side is that of the vehicles.
            left += usize::from(on.offset < 0.0);
            counted += 1;
        }
    }
    println!("arrived after {:.0} s, at most {strayed:.1} m from the middle, {left} of {counted} steps on the left side", w.time());
    assert!(strayed < 4.0 && left * 20 < counted && w.statics().losses().is_empty());
}

#[test]
fn equal_battles_in_a_village_stay_equal() {
    let trace = |seed: u64| {
        let mut library = props();
        // Two tanks go through a long fence beside the village.
        add_map(&mut library, "test:site", &format!("{PLAIN}{BARE}{}lines.long = {{ prop = 'test:fence', points = [[200, -400], [900, -400]] }}\n", village()));
        let mut units = String::from("[routes.there]\npoints = [[60, 900]]\nspeed = '14m/s'\n[routes.back]\npoints = [[0, -900]]\nspeed = '14m/s'\n[routes.aside]\npoints = [[560, 0]]\nspeed = '14m/s'\n");
        units += &(unit("x", "test:tank", "blue", [540.0, -700.0], 0.0, "route = 'aside'") + &unit("y", "test:tank", "blue", [570.0, -700.0], 0.0, "route = 'aside'"));
        for i in 0..4 {
            units += &unit(&format!("blue_{i}"), "test:hunter", "blue", [40.0 * i as f64 - 60.0, -800.0], 0.0, "route = 'there', attack = ['red_0', 'red_1']");
            units += &unit(&format!("red_{i}"), "test:hunter", "red", [40.0 * i as f64 - 60.0, 800.0], 180.0, "route = 'back'");
        }
        let mut w = try_world(library, "test:site", &units, seed).unwrap();
        let mut all = vec![];
        for _ in 0..10 {
            run(&mut w, 12.0, |_| {});
            all.extend(w.units().iter().flat_map(|u| [u.position.x, u.position.y, u.position.z, u.velocity.x, u.health]).map(f64::to_bits));
        }
        (all, w.statics().losses().to_vec())
    };
    let first = trace(1);
    assert!(!first.1.is_empty(), "nothing falls in the battle");
    assert!(first == trace(1) && first.0 != trace(2).0);
}

#[test]
fn aircraft_crash_into_chimneys_and_break_masts() {
    // Flies to the north over the middle of the map, some way above the ground.
    let fly = |things: &str, height: f64| {
        let mut w = site(things, "");
        let y = w.terrain.surface(0.0, 0.0);
        let jet = w.insert(&"std:interceptor".into(), w.side("blue"), DVec3::new(0.0, y + height, 600.0), DVec3::NEG_Z * 200.0).unwrap();
        let events = run(&mut w, 2.0, |_| {});
        let alive = w.get(jet).is_some_and(|u| u.alive());
        assert_eq!(events.iter().any(|(_, e)| matches!(e, Event::Destroyed { unit, .. } if *unit == jet)), !alive, "only a crash ends the flight");
        (alive, w.statics().losses().len())
    };
    let row = |prop: &str| format!("objects.a = {{ prop = '{prop}', at = [0, -400] }}");
    assert_eq!(fly(&row("test:stack"), 45.0), (false, 0));
    assert_eq!(fly(&row("test:stack"), 90.0), (true, 0), "it passes above");
    assert_eq!(fly(&row("test:mast"), 45.0), (true, 1));
    // The wing hits what the middle of the aircraft passes.
    assert!(!fly("objects.a = { prop = 'test:stack', at = [5, -400] }", 45.0).0);
    assert!(fly("objects.a = { prop = 'test:stack', at = [25, -400] }", 45.0).0);
}

#[test]
fn automatic_pilots_fly_over_chimneys() {
    let stacks: String = (0..12).map(|i| format!("objects.s{i} = {{ prop = 'test:stack', at = [0, {}], scale = 1.4 }}\n", -2500 + 450 * i)).collect();
    let route = "[routes.low]\npoints = [[0, 9000]]\nspeed = '240m/s'\naltitude = '100m'\n[units.jet]\nunit = 'std:interceptor'\nside = 'blue'\nstart = { at = [0, -9000], altitude = '110m', speed = '240m/s' }\norders = { route = 'low' }\n";
    let mut w = site(&stacks, route);
    let jet = id(&w, "jet");
    let mut lowest = f64::MAX;
    run(&mut w, 55.0, |w| {
        let u = w.get(jet).filter(|u| u.alive()).expect("the aircraft is lost");
        if u.position.z.abs() < 2500.0 {
            lowest = lowest.min(u.position.y - 50.0);
        }
    });
    assert!(lowest > 84.0 && north(&w, jet) > 2500.0, "down to {lowest:.0} m over land with chimneys of 84 m");
}

#[test]
fn ships_stop_at_a_mole_and_run_over_a_buoy() {
    let sail = |things: &str, orders: &str, manned: bool, seconds: f64| {
        let mut library = props();
        add_map(&mut library, "test:site", &format!("name = 'Sea'\nsize = '20km'\n{things}"));
        let units = format!("[routes.north]\npoints = [[0, 5000]]\nspeed = '20kt'\n[units.ship]\nunit = 'std:missile_boat'\nside = 'blue'\nstart = {{ at = [0, 0], speed = '20kt' }}\norders = {{ {orders} }}\n");
        let mut w = try_world(library, "test:site", &units, 1).unwrap();
        let ship = id(&w, "ship");
        let whole = w.get(ship).unwrap().health;
        let ahead = [Command { unit: ship, order: Order::Drive(Drive { throttle: 0.6, turn: 0.0, brake: false }) }];
        for _ in 0..(seconds / STEP) as usize {
            w.step(if manned { &ahead } else { &[] });
        }
        let u = w.get(ship).unwrap();
        (north(&w, ship), u.health / whole, w.statics().losses().len())
    };
    let mole = "lines.a = { prop = 'test:mole', points = [[-300, 600], [300, 600]] }";
    let (north, health, losses) = sail(mole, "", true, 90.0);
    assert!((550.0..595.0).contains(&north) && health < 1.0 && losses == 0, "stops at {north:.0} m with {health:.2} of its health");
    let (north, health, losses) = sail("objects.a = { prop = 'test:float', at = [0, 600] }", "", true, 90.0);
    assert!(north > 700.0 && health == 1.0 && losses == 1, "{north:.0} m, {health:.2}, {losses} losses");
    // The automatic captain goes around the mole.
    let (north, health, _) = sail(mole, "route = 'north'", false, 200.0);
    assert!(north > 900.0 && health == 1.0, "at {north:.0} m with {health:.2} of its health");
}

#[test]
fn things_far_beyond_the_map_leave_the_others_as_they_are() {
    // A tank behind a house, first alone and then with two buoys at the ends of the world.
    let house = "objects.a = { prop = 'test:hut', at = [0, 100] }\n";
    let far = "objects.b = { prop = 'std:buoy', at = [4e14, -3e11] }\nobjects.c = { prop = 'std:buoy', at = [-900000, 0] }\n";
    let units = unit("a", "test:tank", "blue", [0.0, 0.0], 0.0, "") + &unit("b", "test:tank", "red", [0.0, 200.0], 0.0, "");
    let states = [house.to_string(), format!("{house}{far}")].map(|things| {
        let mut w = site(&things, &units);
        run(&mut w, 20.0, |_| {});
        let units = ["a", "b"].map(|name| w.get(id(&w, name)).map(|u| (u.position, u.health)));
        (units, w.statics().losses().len())
    });
    assert_eq!(states[0], states[1]);
}

#[test]
fn starts_and_routes_inside_of_things_are_mistakes() {
    let things = "objects.a = { prop = 'test:hut', at = [100, 200] }\nobjects.b = { prop = 'test:net', at = [300, 200] }\nlines.a = { prop = 'test:garden_wall', points = [[-20, 500], [20, 500]] }\nroads.r = { surface = 'std:main_road', through = [[0, 800], [400, 800]] }\nairfields.strip = { name = 'S', at = [-900, -900], heading = '0deg', elevation = '10m', length = '400m' }\n";
    let mistakes = |units: &str| {
        let mut library = props();
        add_map(&mut library, "test:site", &format!("{PLAIN}{BARE}{things}"));
        let name = mission(&mut library, "test:site", units);
        let kinds = kazakiri_sim::Kinds::new(&library).unwrap();
        let terrain = kazakiri_terrain::Terrain::new(&library.maps[&"test:site".into()], &library).unwrap();
        let found = kazakiri_sim::places::check(&library, &kinds, &library.missions[&name].value, &terrain, &|_| false);
        // The lonely post of the player far away is not part of the test.
        found.into_iter().map(|(item, message)| format!("{item:?} {message}")).filter(|m| !m.contains("player")).collect::<Vec<_>>()
    };
    let start = |at: [f64; 2]| mistakes(&unit("a", "test:tank", "blue", at, 0.0, ""));
    let found = start([103.0, 200.0]);
    assert!(found.len() == 1 && ["start", "inside of a \"test:hut\" of the map, which stands at [100, 200]", "move it by at least 5m toward 90deg"].iter().all(|p| found[0].contains(p)), "{found:?}");
    assert!(start([0.0, 500.0]).len() == 1 && start([300.0, 200.0]).is_empty() && start([120.0, 200.0]).is_empty());

    // Buildings may touch things of the map, but neither roads nor runways.
    let bunker = |at: [f64; 2]| mistakes(&unit("b", "std:bunker", "blue", at, 0.0, ""));
    assert!(bunker([103.0, 200.0]).is_empty() && bunker([0.0, 830.0]).is_empty());
    let found = [bunker([200.0, 800.0]), bunker([-900.0, -900.0])].concat();
    assert!(found.len() == 2 && found[0].contains("the building stands on a road at") && found[1].contains("the building stands on the runway of the airfield \"strip\" at"), "{found:?}");

    let route = |at: [f64; 2]| mistakes(&(format!("[routes.r]\npoints = [[0, 100], {at:?}]\nspeed = '9m/s'\n") + &unit("a", "test:tank", "blue", [0.0, 0.0], 0.0, "route = 'r'")));
    let found = route([107.0, 200.0]);
    assert!(found.len() == 1 && ["points", "Index(1)", "the vehicle \"a\" cannot reach this point inside of a \"test:hut\""].iter().all(|p| found[0].contains(p)), "{found:?}");
    assert!(route([110.0, 200.0]).is_empty() && route([0.0, 500.0]).is_empty(), "tanks reach a point in a garden wall");
}
