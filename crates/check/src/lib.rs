//! Checks everything about content packs that can be known without playing: files, references, units, maps and the start of every mission. The game starts with what this leaves over.

use anyhow::{Context, Result};
use kazakiri_data::mission::{Start, StartPoint};
use kazakiri_data::problem::{Item, Step};
use kazakiri_data::unit::Motion;
use kazakiri_data::{Id, Library, Mission, Problem, schema};
use kazakiri_sim::{Kinds, World, ship, vehicle};
use kazakiri_terrain::Terrain;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Outcome for a directory with packs.
pub struct Report {
    pub problems: Vec<Problem>,
    /// Counts of what was found.
    pub summary: String,
}

/// The usable part of the packs in a directory with everything that is wrong in the rest.
pub struct Content {
    pub library: Library,
    pub kinds: Kinds,
    /// Missions that can be started.
    pub playable: BTreeSet<Id>,
    pub problems: Vec<Problem>,
    /// Number of missions that have not been tried out because of other problems.
    untried: usize,
}

/// Loads all packs and tries out all of their definitions.
pub fn load(packs: &Path) -> Content {
    let (library, mut problems) = Library::read(packs);
    problems.extend(library.check());
    let known: BTreeSet<(&str, Id)> = problems.iter().filter_map(|p| p.definition.clone()).collect();
    let is_known = |kind: &'static str, id: &Id| known.contains(&(kind, id.clone()));

    let (kinds, failed) = Kinds::prepare(&library);
    for (id, mistakes) in failed {
        // The simulation stumbles over wrong references as well, which are reported already.
        let is_new = |item: &Item| !refers(item) && (!is_known("unit", &id) || !starts_with(item, "components"));
        problems.extend(mistakes.0.into_iter().filter(|(item, _)| is_new(item)).map(|(item, message)| library.problem("unit", &id, item, message)));
    }
    let mut maps = BTreeMap::new();
    for (id, map) in &library.maps {
        match Terrain::new(map) {
            Ok(terrain) => _ = maps.insert(id, terrain),
            Err(e) if !is_known("map", id) => problems.push(library.problem("map", id, Item::default(), format!("{e:#}"))),
            Err(_) => {}
        }
    }
    let (mut untried, mut playable) = (0, BTreeSet::new());
    for (id, entry) in &library.missions {
        let terrain = maps.get(&entry.value.map);
        let places = terrain.map_or(vec![], |t| check_places(&library, &entry.value, t));
        let sound = places.is_empty() && !is_known("mission", id);
        problems.extend(places.into_iter().map(|(item, message)| library.problem("mission", id, item, message)));
        if !sound || terrain.is_none() || !has_units(&library, &kinds, &entry.value) {
            untried += 1;
            continue;
        }
        match World::new(&library, &kinds, id, 0) {
            Ok(_) => _ = playable.insert(id.clone()),
            Err(e) => problems.push(library.problem("mission", id, Item::default(), format!("{e:#}"))),
        }
    }
    Problem::tidy(&mut problems);
    Content { library, kinds, playable, problems, untried }
}

/// Describes all packs in a directory with their mistakes.
pub fn check(packs: &Path) -> Report {
    let Content { library, problems, untried, .. } = load(packs);
    let counts = [(library.packs.len(), "packs"), (library.units.len(), "units"), (library.models.len(), "models"), (library.maps.len(), "maps"), (library.missions.len(), "missions")];
    let mut summary = format!("{}: ", counts.map(|(n, what)| format!("{n} {}", plural(n, what))).join(", "));
    summary += &if problems.is_empty() { "no problems".into() } else { format!("{} {}", problems.len(), plural(problems.len(), "problems")) };
    if untried > 0 {
        summary += &format!("; {untried} {} not started because of them", plural(untried, "missions"));
    }
    Report { problems, summary }
}

fn plural(count: usize, what: &str) -> &str {
    if count == 1 { what.trim_end_matches('s') } else { what }
}

fn starts_with(item: &Item, key: &str) -> bool {
    matches!(item.0.first(), Some(Step::Key(first)) if first == key)
}

/// Whether an entry of a unit names another definition: the model, or the unit of a launcher.
fn refers(item: &Item) -> bool {
    starts_with(item, "model") || (starts_with(item, "components") && item.0.len() > 2)
}

/// Finds ships without enough water under them, vehicles and ground units in the sea, and vehicles on slopes that they cannot climb.
fn check_places(library: &Library, mission: &Mission, terrain: &Terrain) -> Vec<(Item, String)> {
    let mut found = vec![];
    for (name, placement) in &mission.units {
        let (Start::At(start), Some(unit)) = (&placement.start, library.units.get(&placement.unit)) else { continue };
        let mistake = match &unit.value.motion {
            Motion::Ship(spec) => {
                let (height, needed) = (highest_ground(terrain, start, *spec.length), ship::depth(spec));
                match height {
                    h if h >= 0.0 => Some(format!("the ship starts on land; it needs water with a depth of at least {needed:.0}m along its whole length")),
                    h if h > -needed => Some(format!("the ship starts in water that is only {:.0}m deep; it needs at least {needed:.0}m along its whole length", -h)),
                    _ => None,
                }
            }
            Motion::Fixed(_) => {
                let (x, z) = start.at.xz();
                let height = terrain.ground(x, z);
                (height < 0.0).then(|| format!("the unit stands on the ground, but starts in the sea, which is {:.0}m deep there", (-height).ceil()))
            }
            Motion::Vehicle(spec) => {
                let (x, z) = start.at.xz();
                let (depth, slope) = (-terrain.ground(x, z), vehicle::steepness(terrain, spec, x, z));
                if depth > *spec.ford {
                    Some(format!("the vehicle starts in water that is {:.1}m deep; it can only wade through {:.1}m", depth, *spec.ford))
                } else {
                    (slope > *spec.climb).then(|| format!("the vehicle starts on a slope of {:.0}deg; it can only climb {:.0}deg", slope.to_degrees().ceil(), spec.climb.to_degrees()))
                }
            }
            Motion::Aircraft(_) | Motion::Missile(_) | Motion::Cloud(_) => None,
        };
        found.extend(mistake.map(|message| (Item::default().key("units").key(name).key("start").key("at"), message)));
    }
    found
}

/// Highest ground under a ship at its start.
fn highest_ground(terrain: &Terrain, start: &StartPoint, length: f64) -> f64 {
    let (x, z) = start.at.xz();
    let along = ship::along(*start.heading) * length;
    [-0.5, 0.0, 0.5].map(|share| terrain.ground(x + along.x * share, z + along.z * share)).into_iter().fold(f64::NEG_INFINITY, f64::max)
}

/// Whether all units of a mission and its map can take part.
fn has_units(library: &Library, kinds: &Kinds, mission: &Mission) -> bool {
    let objects = library.maps[&mission.map].value.objects.values().map(|o| &o.unit);
    mission.units.values().map(|p| &p.unit).chain(objects).all(|unit| kinds.get(unit).is_ok())
}

/// Writes one JSON schema per kind of file.
pub fn write_schemas(folder: &Path) -> Result<()> {
    std::fs::create_dir_all(folder).with_context(|| folder.display().to_string())?;
    for (kind, schema) in schema::files() {
        let path = folder.join(format!("{kind}.json"));
        std::fs::write(&path, serde_json::to_string_pretty(&schema)? + "\n").with_context(|| path.display().to_string())?;
    }
    Ok(())
}
