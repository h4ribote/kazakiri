//! Test range: a world without scenery in which units are placed by hand.

#![allow(dead_code)]

use kazakiri_data::Library;
use kazakiri_sim::event::Event;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Kinds, STEP, SideId, UnitId, World};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const BLUE: Option<SideId> = Some(SideId(0));
pub const RED: Option<SideId> = Some(SideId(1));

const PACK: &[(&str, &str)] = &[
    ("pack.toml", r#"name = "Test range"
version = "1""#),
    ("maps/sea.toml", r#"name = "Open sea"
size = "10km""#),
    ("maps/island.toml", r#"name = "Island"
size = "40km"
[layers.hill]
type = "plateau"
at = [0, 0]
radius = "2km"
height = "600m"
blend = "500m""#),
    ("maps/hill.toml", r#"name = "Gentle hill"
size = "40km"
[layers.hill]
type = "plateau"
at = [0, 0]
radius = "1km"
height = "200m"
blend = "2km""#),
    ("missions/hill.toml", MISSION_HILL),
    ("missions/sea.toml", MISSION_SEA),
    ("missions/island.toml", MISSION_ISLAND),
    ("models/turret/model.toml", r#"file = "none.glb"
[mounts.dish]
at = [0.0, 20.0, 0.0]
part = "dish""#),
    ("units/marker.toml", r#"name = "Marker"
class = "structure"
signature = { front = "0m2", side = "0m2", rear = "0m2" }
motion = { type = "fixed" }"#),
    // Echo of one square metre from every side.
    ("units/echo.toml", r#"name = "Echo"
class = "aircraft"
signature = { front = "1m2", side = "1m2", rear = "1m2" }
motion = { type = "fixed" }"#),
    ("units/plane.toml", r#"name = "Plane"
class = "aircraft"
health = 1000
size = "0.1m"
signature = { front = "4m2", side = "16m2", rear = "9m2" }
motion = { type = "fixed", height = "0m" }
[components.warning]
type = "warning"
bands = ["X"]
reach = 3.0"#),
    ("units/jamming.toml", r#"extends = "test:plane"
[components.jammer]
type = "jammer"
band = "X"
range = "400km"
on = true"#),
    ("units/jamming_set.toml", r#"extends = "test:plane"
[components.jammer_x]
type = "jammer"
band = "X"
range = "500km"
on = true
[components.jammer_s]
type = "jammer"
band = "S"
range = "500km"
on = true"#),
    ("units/ferry.toml",r#"name = "Ferry"
class = "ship"
signature = { front = "3000m2", side = "3000m2", rear = "3000m2" }
motion = { type = "fixed" }"#),
    ("units/station.toml", r#"name = "Radar station"
class = "structure"
signature = { front = "10m2", side = "10m2", rear = "10m2" }
motion = { type = "fixed", height = "0m" }
[components.radar]
type = "radar"
band = "X"
range = "40km"
period = "0.5s"
[components.link]
type = "datalink"
net = "alpha"
range = "50km""#),
    ("units/slow_station.toml", r#"extends = "test:station"
components.link.delay = "2s""#),
    ("units/strict_station.toml", r#"extends = "test:station"
components.radar.minimum_speed = "50m/s""#),
    ("units/narrow_station.toml", r#"extends = "test:station"
components.radar.azimuth = "30deg"
components.radar.elevation = ["0deg", "20deg"]"#),
    ("units/listener.toml", r#"name = "Command post"
class = "structure"
signature = { front = "10m2", side = "10m2", rear = "10m2" }
motion = { type = "fixed", height = "0m" }
[components.link]
type = "datalink"
net = "alpha"
range = "50km""#),
    ("units/stranger.toml", r#"extends = "test:listener"
components.link.net = "beta""#),
    ("units/director.toml", r#"name = "Director"
class = "ship"
model = "test:turret"
signature = { front = "3000m2", side = "3000m2", rear = "3000m2" }
motion = { type = "fixed" }
[components.search]
type = "radar"
band = "S"
range = "40km"
period = "2s"
[components.dish]
type = "radar"
mount = "dish"
role = "fire"
band = "X"
range = "40km"
azimuth = "2deg"
elevation = ["-2deg", "2deg"]
turn_rate = "30deg/s"
period = "0.1s""#),
    // Launches missiles that get no reports after the launch.
    ("units/silent_bomber.toml", r#"name = "Bomber"
class = "aircraft"
signature = { front = "10m2", side = "10m2", rear = "10m2" }
motion = { type = "fixed" }
[components.radar]
type = "radar"
band = "X"
range = "30km"
beam = "2deg"
azimuth = "60deg""#),
    ("units/bomb.toml", r#"name = "Bomb"
class = "missile"
signature = { front = "0.1m2", side = "0.1m2", rear = "0.1m2" }
motion = { type = "missile", drag = 0.0, max_load = 0.0, lifetime = "60s" }"#),
    // Ship with the sensors that missiles need, whose motion the test sets.
    ("units/warship.toml", r#"name = "Warship"
class = "ship"
model = "test:turret"
health = 300
size = "0.1m"
signature = { front = "1500m2", side = "5000m2", rear = "1500m2" }
motion = { type = "fixed" }
[components.search]
type = "radar"
mount = "dish"
band = "S"
range = "60km"
beam = "2deg"
period = "1s"
minimum_speed = "30m/s"
[components.director]
type = "radar"
mount = "dish"
role = "fire"
band = "X"
range = "45km"
azimuth = "2deg"
elevation = ["-3deg", "3deg"]
beam = "1.5deg"
turn_rate = "60deg/s"
period = "0.1s"
minimum_speed = "30m/s"
[components.link]
type = "datalink"
net = "tactical"
range = "60km""#),
];

const MISSION_SEA: &str = r##"name = "Range"
map = "test:sea"
player = "marker"
sides = { blue = { name = "Blue", color = "#0000ff", enemies = ["red"] }, red = { name = "Red", color = "#ff0000" }, green = { name = "Green", color = "#00ff00" } }
units.marker = { unit = "test:marker", side = "blue", start = { at = ["300km", "300km"] } }"##;

const MISSION_ISLAND: &str = r##"name = "Range"
map = "test:island"
player = "marker"
sides = { blue = { name = "Blue", color = "#0000ff", enemies = ["red"] }, red = { name = "Red", color = "#ff0000" } }
units.marker = { unit = "test:marker", side = "blue", start = { at = ["300km", "300km"] } }"##;

const MISSION_HILL: &str = r##"name = "Range"
map = "test:hill"
player = "marker"
sides = { blue = { name = "Blue", color = "#0000ff" } }
units.marker = { unit = "test:marker", side = "blue", start = { at = ["300km", "300km"] } }"##;

pub struct Range {
    pub library: Library,
    pub kinds: Kinds,
}

pub fn write(folder: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = folder.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

/// The standard pack together with the units of the test range.
pub fn range() -> &'static Range {
    static RANGE: OnceLock<Range> = OnceLock::new();
    RANGE.get_or_init(|| {
        let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(env!("CARGO_CRATE_NAME"));
        let _ = std::fs::remove_dir_all(&folder);
        write(&folder.join("test"), PACK);
        let mut library = Library::load(&folder).unwrap();
        let standard = Library::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        library.units.extend(standard.units);
        library.models.extend(standard.models);
        library.maps.extend(standard.maps);
        // The interceptor with the equipment that a test needs.
        for (name, equipment) in [("test:fighter", "test:plane"), ("test:jamming_fighter", "test:jamming_set")] {
            let mut entry = library.units[&"std:interceptor".into()].clone();
            let mut unit = (*entry.value).clone();
            unit.components = library.units[&equipment.into()].value.components.clone();
            unit.logic.clear();
            entry.value = unit.into();
            library.units.insert(name.into(), entry);
        }
        let kinds = Kinds::new(&library).unwrap();
        Range { library, kinds }
    })
}

pub fn world(mission: &str, seed: u64) -> World {
    let r = range();
    World::new(&r.library, &r.kinds, &mission.into(), seed).unwrap()
}

pub fn sea() -> World {
    world("test:sea", 1)
}

/// Position from kilometres to the east and north and the height in metres.
pub fn at(east: f64, north: f64, height: f64) -> DVec3 {
    DVec3::new(east * 1000.0, height, -north * 1000.0)
}

pub fn add(w: &mut World, kind: &str, side: Option<SideId>, position: DVec3, velocity: DVec3) -> UnitId {
    w.insert(&kind.into(), side, position, velocity).unwrap()
}

/// Lets time pass and returns the events of all steps.
pub fn run(w: &mut World, seconds: f64) -> Vec<Event> {
    let mut events = vec![];
    for _ in 0..(seconds / STEP).round() as usize {
        w.step(&[]);
        events.extend(w.events().iter().cloned());
    }
    events
}

/// Lets time pass while a unit flies with a constant sideways acceleration to its right.
pub fn run_turning(w: &mut World, unit: UnitId, acceleration: f64, seconds: f64) {
    for _ in 0..(seconds / STEP).round() as usize {
        let u = w.get(unit).unwrap();
        let (position, velocity) = (u.position, u.velocity);
        let right = velocity.cross(DVec3::Y).normalize();
        let turned = (velocity + right * acceleration * STEP).normalize() * velocity.length();
        w.put(unit, position + turned * STEP, turned);
        w.step(&[]);
    }
}

/// Largest distance up to a limit in km at which something holds, found by halving the interval.
pub fn reach(limit: f64, holds: impl Fn(f64) -> bool) -> f64 {
    let (mut near, mut far) = (0.0, limit);
    while far - near > 0.01 {
        let middle = (near + far) / 2.0;
        if holds(middle) { near = middle } else { far = middle }
    }
    near
}
