//! Small worlds for tests, made of the standard pack and definitions written in the tests.
#![allow(dead_code)]

use kazakiri_data::pack::Entry;
use kazakiri_data::{Id, Library, Map, Mission, Model, Unit};
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Event, Kinds, STEP, UnitId, World};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Units that behave simply and have round numbers.
const UNITS: &[(&str, &str)] = &[
    (
        "test:dart",
        r#"
        name = "Dart"
        class = "missile"
        signature = { front = "1m2", side = "1m2", rear = "1m2" }
        # An engine without thrust makes it a missile, so that the turret of the battery points straight at the target.
        motion = { type = "missile", stages = [{ acceleration = "0g", time = "1s" }], drag = 0.0, max_load = 30, lifetime = "60s" }
        components.head = { type = "warhead", damage = 100, radius = "50m", fuse = "10m", arming = "1s" }
        "#,
    ),
    (
        "test:bomb",
        r#"
        name = "Bomb"
        class = "missile"
        signature = { front = "1m2", side = "1m2", rear = "1m2" }
        motion = { type = "missile", stages = [], drag = 0.0, max_load = 30, lifetime = "1s" }
        components.head = { type = "warhead", damage = 100, radius = "50m", fuse = "0m", arming = "0.5s" }
        "#,
    ),
    (
        "test:puff",
        r#"
        name = "Puff"
        class = "decoy"
        signature = { front = "1m2", side = "1m2", rear = "1m2" }
        motion = { type = "cloud", sink = "1m/s", bloom = "1s", lifetime = "5s" }
        "#,
    ),
    (
        "test:target",
        r#"
        name = "Target"
        class = "aircraft"
        health = 1000
        size = "2m"
        signature = { front = "1m2", side = "1m2", rear = "1m2" }
        motion = { type = "fixed" }
        "#,
    ),
    (
        "test:battery",
        r#"
        name = "Battery"
        class = "structure"
        health = 1000
        size = "2m"
        signature = { front = "1m2", side = "1m2", rear = "1m2" }
        motion = { type = "fixed" }
        [components.rail]
        type = "launcher"
        unit = "test:dart"
        count = 20
        interval = "1s"
        range = ["1km", "20km"]
        speed = "40m/s"
        turret = { rate = "30deg/s", azimuth = ["-120deg", "120deg"], elevation = ["10deg", "80deg"] }
        [components.brain]
        type = "fire_control"
        weapons = ["rail"]
        engages = ["missile", "aircraft"]
        reaction = "4s"
        salvo = 2
        channels = 2
        "#,
    ),
];

/// Definition of one of the simple units, for variants of it.
pub fn text_of(unit: &str) -> &'static str {
    UNITS.iter().find(|(id, _)| *id == unit).unwrap().1
}

pub fn library() -> Library {
    let mut library = Library::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
    for (id, text) in UNITS {
        add_unit(&mut library, id, text);
    }
    add_map(&mut library, "test:sea", "name = 'Sea'\nsize = '1km'");
    library
}

fn entry<T: serde::de::DeserializeOwned>(text: &str) -> Entry<T> {
    Entry { value: Arc::new(toml::from_str(text).unwrap_or_else(|e| panic!("{e}\n{text}"))), folder: PathBuf::new() }
}

pub fn add_unit(library: &mut Library, id: &str, text: &str) {
    library.units.insert(id.into(), entry::<Unit>(text));
}

pub fn add_model(library: &mut Library, id: &str, text: &str) {
    library.models.insert(id.into(), entry::<Model>(text));
}

pub fn add_map(library: &mut Library, id: &str, text: &str) {
    library.maps.insert(id.into(), entry::<Map>(text));
}

/// Head of a mission with two hostile sides. The player is a lonely post far away unless the text defines another one.
pub fn mission_text(map: &str, text: &str) -> String {
    let player = if text.contains("[units.player]") { "" } else { "[units.player]\nunit = 'test:target'\nside = 'blue'\nstart = { at = [-300000, -300000] }" };
    format!(
        "name = 'Test'\nmap = '{map}'\nplayer = 'player'\n[sides.blue]\nname = 'Blue'\ncolor = '#0000ff'\nenemies = ['red']\n[sides.red]\nname = 'Red'\ncolor = '#ff0000'\n{player}\n{text}"
    )
}

pub fn mission(library: &mut Library, map: &str, text: &str) -> Id {
    let id = Id::from("test:mission");
    library.missions.insert(id.clone(), entry::<Mission>(&mission_text(map, text)));
    id
}

pub fn try_world(mut library: Library, map: &str, text: &str, seed: u64) -> Result<World, String> {
    let id = mission(&mut library, map, text);
    let kinds = Kinds::new(&library).map_err(|e| format!("{e:#}"))?;
    World::new(&library, &kinds, &id, seed).map_err(|e| format!("{e:#}"))
}

/// World on the open sea.
pub fn world(text: &str) -> World {
    try_world(library(), "test:sea", text, 1).unwrap()
}

pub fn id(world: &World, name: &str) -> UnitId {
    world.find(name).unwrap_or_else(|| panic!("there is no unit {name}")).id
}

/// Index of a component of a unit.
pub fn part(world: &World, unit: UnitId, name: &str) -> usize {
    world.get(unit).unwrap().kind.component(name).unwrap()
}

/// Puts a unit somewhere, for units without flight dynamics.
pub fn put(world: &mut World, unit: UnitId, position: DVec3, velocity: DVec3) {
    let unit = world.get_mut(unit).unwrap();
    (unit.position, unit.velocity) = (position, velocity);
}

/// Runs for a time. The callback acts before every step, and all events are collected with their time.
pub fn run(world: &mut World, seconds: f64, mut before: impl FnMut(&mut World)) -> Vec<(f64, Event)> {
    let mut all = vec![];
    for _ in 0..(seconds / STEP).round() as u64 {
        before(world);
        world.step(&[]);
        let now = world.time();
        all.extend(world.events().iter().map(|e| (now, e.clone())));
    }
    all
}

/// Shows every unit of the other side to a side without error.
pub fn show_all(world: &mut World, side: &str) {
    let side = world.side(side).unwrap();
    let hostile: Vec<UnitId> = world.units().iter().filter(|u| u.alive() && world.hostile(Some(side), u.side)).map(|u| u.id).collect();
    for unit in hostile {
        world.observe(side, unit);
    }
}
