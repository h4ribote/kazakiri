//! Missions made from whatever the packs contain: a flight along a route with growing numbers of units, for the measurement of speed and the check for flashes.

use crate::session::{Chosen, Session};
use anyhow::{Context, Result};
use bevy::prelude::World;
use kazakiri_data::mission::{Mission, Orders, Placement, Route, Side, Start, StartPoint};
use kazakiri_data::pack::Entry;
use kazakiri_data::quantity::{Angle, Length, Point, Speed};
use kazakiri_data::unit::Class;
use kazakiri_data::{Color, Id, IndexMap, Library, Text};
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::{Controls, Kinds, Order};
use kazakiri_terrain::Terrain;
use std::path::PathBuf;
use std::sync::Arc;

/// Pack name of the built-in missions, which no folder can have.
const PACK: &str = "<built-in>";
/// Number of further units with whether they fight each other.
pub const CROWDS: [(usize, bool); 3] = [(0, false), (24, false), (72, true)];
const SPEED: f64 = 210.0;

pub fn id(crowd: usize) -> Id {
    Id(format!("{PACK}:{crowd}"))
}

pub fn is_built_in(id: &Id) -> bool {
    id.0.starts_with(PACK)
}

/// Adds one mission for every crowd, and returns the terrain of their map. The map and, if there is one, the aircraft are those of an existing mission.
pub fn add(library: &mut Library, kinds: &Kinds, model: &Id) -> Result<Terrain> {
    let base = library.missions.get(model).with_context(|| format!("mission \"{model}\" does not exist"))?.value.clone();
    let map = library.maps.get(&base.map).with_context(|| format!("map \"{}\" does not exist", base.map))?;
    let terrain = Terrain::new(map, library)?;
    for (i, (count, hostile)) in CROWDS.into_iter().enumerate() {
        let mission = build(library, kinds, &base, &terrain, count, hostile)?;
        library.missions.insert(id(i), Entry { value: Arc::new(mission), folder: PathBuf::new() });
    }
    Ok(terrain)
}

/// The mission of `add_town`.
pub fn town() -> Id {
    Id(format!("{PACK}:town"))
}

/// Adds a mission on the map with the largest town, and returns the crossing nearest to the middle of that town, or `None` if no map has a town with a crossing. The aircraft and the weather are those of an existing mission.
pub fn add_town(library: &mut Library, kinds: &Kinds, model: &Id) -> Result<Option<DVec3>> {
    let base = library.missions.get(model).with_context(|| format!("mission \"{model}\" does not exist"))?.value.clone();
    let mut towns: Vec<_> = library.maps.iter().flat_map(|(id, map)| map.value.towns.values().map(move |t| (t.houses, id.clone(), DVec2::new(t.at.east, -t.at.north)))).collect();
    towns.sort_by_key(|(houses, ..)| std::cmp::Reverse(*houses));
    for (_, map, middle) in towns {
        // Maps with mistakes are left out.
        let Ok(terrain) = Terrain::new(&library.maps[&map], library) else { continue };
        let away = |p: &DVec3| DVec2::new(p.x, p.z).distance(middle);
        let Some(crossing) = terrain.layout().crossings.iter().map(|c| c.at).min_by(|a, b| away(a).total_cmp(&away(b))) else { continue };
        let mission = build(library, kinds, &Mission { map, ..(*base).clone() }, &terrain, 0, false)?;
        library.missions.insert(town(), Entry { value: Arc::new(mission), folder: PathBuf::new() });
        return Ok(Some(crossing));
    }
    Ok(None)
}

/// Depths in metres between which light reaches the bottom of the sea and a camera has room above it.
const LIT: [f64; 2] = [25.0, 60.0];

/// Place on the bottom of the sea in shallow water, the nearest one to the middle of the map.
pub fn bottom(terrain: &Terrain) -> Option<DVec3> {
    let cells = (terrain.half_size / 500.0) as i32;
    let grid = (-cells..=cells).flat_map(|k| (-cells..=cells).map(move |i| DVec2::new(i as f64, k as f64) * 500.0));
    let deep = |p: DVec2| -terrain.ground(p.x, p.y);
    let around = [DVec2::X, DVec2::NEG_X, DVec2::Y, DVec2::NEG_Y];
    let suits = |p: &DVec2| (LIT[0]..LIT[1]).contains(&deep(*p)) && around.iter().all(|d| deep(*p + *d * 300.0) > LIT[0] / 2.0);
    grid.filter(suits).min_by(|a, b| a.length().total_cmp(&b.length())).map(|p| DVec3::new(p.x, -deep(p), p.y))
}

fn point(p: DVec2) -> Point {
    Point { east: p.x, north: p.y }
}

/// Mission on the finished terrain of the map of an existing one.
fn build(library: &Library, kinds: &Kinds, base: &Mission, terrain: &Terrain, count: usize, hostile: bool) -> Result<Mission> {
    // The route leads northward past the first airfield.
    let home = terrain.strips.first().map_or(DVec2::ZERO, |s| DVec2::new(s.center.x, -s.center.z));
    let start = home + DVec2::new(-1900.0, -7500.0);
    let highest = (0..=60).map(|i| start + DVec2::Y * i as f64 * 250.0).map(|p| terrain.surface(p.x, -p.y)).fold(0.0, f64::max);
    let altitude = highest + 330.0;

    let of_class = |class: Class| -> Vec<&Id> { kinds.iter().filter(|k| k.def.class == class && k.model.is_some()).map(|k| &k.id).collect() };
    let (aircraft, ships) = (of_class(Class::Aircraft), of_class(Class::Ship));
    let sea = moorings(terrain, start);
    let place = |unit: &Id, side: &str, at: DVec2, altitude: f64, speed: f64, route: Option<String>| Placement {
        unit: unit.clone(),
        side: side.into(),
        name: None,
        start: Start::At(StartPoint { at: point(at), heading: Angle(0.0), altitude: Length(altitude), depth: Length(0.0), speed: Speed(speed) }),
        orders: Orders { route, hold_fire: !hostile, ..Default::default() },
        loads: IndexMap::new(),
        set_up: false,
        waits: false,
        playable: false,
    };

    // The flight needs an aircraft, even if the player of the mission has none: another one that may be taken over, or any.
    let flies = |id: &Id| kinds.get(id).is_ok_and(|k| k.aircraft.is_some());
    let seats = base.units.iter().filter(|(name, p)| p.playable || **name == base.player).map(|(_, p)| &p.unit);
    let leader = base.units.get(&base.player).map(|p| &p.unit).into_iter().chain(seats).chain(aircraft.iter().copied()).find(|id| flies(id)).context("no pack contains an aircraft")?;
    let mut units = IndexMap::from([("leader".to_string(), place(leader, "blue", start, altitude, SPEED, None))]);
    let mut routes = IndexMap::new();
    for i in 0..count {
        let side = if i % 2 == 0 { "blue" } else { "red" };
        // Every sixth unit is a ship, as far as there are ships and open water.
        let ship = (i % 6 == 5).then(|| Some((*ships.get(i / 6 % ships.len().max(1))?, *sea.get(i / 6)?))).flatten();
        let (unit, at, height, speed) = match ship {
            Some((unit, at)) => (unit, at, 0.0, 8.0),
            None => {
                let Some(unit) = aircraft.get(i % aircraft.len().max(1)) else { continue };
                let offset = DVec2::new(((i % 8) as f64 - 3.5) * 24.0, 40.0 + (i / 8) as f64 * 30.0);
                (*unit, start + offset, altitude + ((i / 8) % 3) as f64 * 9.0 - 6.0, SPEED)
            }
        };
        let name = format!("unit{i}");
        routes.insert(name.clone(), Route { points: vec![point(at + DVec2::Y * speed * 600.0)], repeat: false, speed: Speed(speed), altitude: Some(Length(height)) });
        units.insert(name.clone(), place(unit, side, at, height, speed, Some(name)));
    }
    if hostile {
        let ships: Vec<String> = units.iter().filter(|(_, p)| library.units[&p.unit].value.class == Class::Ship).map(|(name, _)| name.clone()).collect();
        units.values_mut().filter(|p| p.side == "blue").for_each(|p| p.orders.attack = ships.clone());
    }
    let side = |name: &str, color: u32, enemy: &str| Side { name: Text::Plain(name.into()), color: Color::hex(color), enemies: if hostile { vec![enemy.into()] } else { vec![] }, airfields: vec![] };
    Ok(Mission {
        name: Text::Plain(format!("Flight with {count} others")),
        briefing: Text::default(),
        order: 0,
        map: base.map.clone(),
        environment: base.environment.clone(),
        player: "leader".into(),
        player_must_survive: false,
        sides: IndexMap::from([("blue".to_string(), side("Blue", 0x4f9dff, "red")), ("red".to_string(), side("Red", 0xff5040, "blue"))]),
        units,
        routes,
        zones: IndexMap::new(),
        fields: IndexMap::new(),
        objectives: IndexMap::new(),
        triggers: IndexMap::new(),
    })
}

/// Places on open water ahead of the start, at a distance from each other.
fn moorings(terrain: &Terrain, start: DVec2) -> Vec<DVec2> {
    let rows = (0..12).flat_map(|k| (-6..=6).map(move |i| DVec2::new(i as f64 * 900.0, 9000.0 + k as f64 * 1200.0)));
    let deep = |p: DVec2| [DVec2::ZERO, DVec2::X, DVec2::NEG_X, DVec2::Y, DVec2::NEG_Y].iter().all(|d| terrain.ground(p.x + d.x * 400.0, -p.y - d.y * 400.0) < -10.0);
    rows.map(|offset| start + offset).filter(|p| deep(*p)).collect()
}

/// Flies the player's unit of a built-in mission along gentle turns to the north.
pub fn steer(world: &mut World) {
    if !is_built_in(&world.resource::<Chosen>().0) {
        return;
    }
    let mut session = world.resource_mut::<Session>();
    let turn = 0.22 * (session.time() / 4.0).sin();
    let player = session.world.player();
    session.order(player, Order::Fly(Controls { lever: 0.8, gear: false, aim: Some(DVec3::new(turn.sin(), 0.01, -turn.cos())), ..Default::default() }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::ready;
    use kazakiri_sim::World;

    #[test]
    fn missions_of_ships_and_vehicles_lend_an_aircraft() {
        let kazakiri_check::Content { mut library, kinds, .. } = ready::content(crate::tests::trial_packs().path());
        for mission in ["extra:convoy", "extra:patrol"] {
            add(Arc::make_mut(&mut library), &kinds, &mission.into()).unwrap();
            let terrain = ready::terrain(&library, &library.missions[&id(0)].value.map.0);
            let world = World::on(terrain, &library, &kinds, &id(0), 1).unwrap();
            assert!(world.get(world.player()).unwrap().flight().is_some(), "{mission}");
        }
    }

    #[test]
    fn the_bottom_lies_in_shallow_water() {
        let terrain = ready::terrain(&kazakiri_testing::library(), "test:archipelago");
        let place = bottom(&terrain).expect("the map has a sea");
        assert!((terrain.ground(place.x, place.z) - place.y).abs() < 1e-9 && (LIT[0]..LIT[1]).contains(&-place.y), "{place:?}");
    }

    #[test]
    fn the_town_is_the_largest_of_all_maps() {
        let kazakiri_check::Content { mut library, kinds, .. } = ready::content(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs"));
        let library = Arc::make_mut(&mut library);
        let crossing = add_town(library, &kinds, &"std:training".into()).unwrap().unwrap();
        let most = library.maps.values().flat_map(|m| m.value.towns.values()).map(|t| t.houses).max().unwrap();
        let map = &library.maps[&library.missions[&town()].value.map];
        let place = DVec2::new(crossing.x, -crossing.z);
        assert!(map.value.towns.values().any(|t| t.houses == most && DVec2::new(t.at.east, t.at.north).distance(place) < *t.radius), "{crossing} lies outside of the town");
        for map in library.maps.values_mut() {
            Arc::make_mut(&mut map.value).towns.clear();
        }
        assert_eq!(add_town(library, &kinds, &"std:training".into()).unwrap(), None);
    }

    #[test]
    fn built_in_missions_can_be_flown() {
        let mut library = Library::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        let kinds = Kinds::new(&library).unwrap();
        add(&mut library, &kinds, &"std:training".into()).unwrap();
        let terrain = ready::terrain(&library, &library.missions[&id(0)].value.map.0);
        for (i, (count, _)) in CROWDS.into_iter().enumerate() {
            let world = World::on(terrain.clone(), &library, &kinds, &id(i), 1).unwrap();
            let own = world.units().iter().filter(|u| !u.name.is_empty());
            assert_eq!(own.clone().count(), count + 1);
            for unit in own {
                let ground = world.terrain.ground(unit.position.x, unit.position.z);
                let clear = if unit.class() == Class::Ship { ground < -10.0 } else { unit.position.y - ground > 200.0 };
                assert!(clear, "{} at {:?} above {ground:.0}", unit.name, unit.position);
            }
        }
    }
}
