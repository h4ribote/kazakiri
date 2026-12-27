//! Checks everything about content packs that can be known without playing: files, references, units, maps and the start of every mission. The game starts with what this leaves over.
//!
//! Reading the definitions takes a moment, and trying out the maps takes longer the more there are. The game therefore opens its window in between.

pub mod chart;
mod font;

use anyhow::{Context, Result};
use kazakiri_data::problem::{Item, Step, guarded};
use kazakiri_data::{Id, Library, Mission, Problem, schema};
use kazakiri_sim::{Kinds, World, places, reach};
use kazakiri_terrain::{At, Missing, Terrain, in_parallel};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;

/// Name of the threads that try out definitions. A failure of the program there becomes a problem of the definition.
pub const THREAD: &str = "check";

/// Outcome for a directory with packs.
pub struct Report {
    pub problems: Vec<Problem>,
    /// Counts of what was found.
    pub summary: String,
}

/// The usable part of the packs in a directory with everything that is wrong in the rest.
pub struct Content {
    pub library: Arc<Library>,
    pub kinds: Kinds,
    /// Terrain of the maps that can be used.
    pub terrains: BTreeMap<Id, Arc<Terrain>>,
    /// Missions that can be started.
    pub playable: BTreeSet<Id>,
    pub problems: Vec<Problem>,
}

/// All definitions with what is known of them before their maps and missions are tried out.
pub struct Definitions {
    pub library: Arc<Library>,
    pub kinds: Kinds,
    pub problems: Vec<Problem>,
    /// Definitions with a problem, and entries of missions with one.
    known: BTreeSet<(&'static str, Id)>,
    entries: BTreeSet<(Id, String)>,
}

/// What has become of a map and the missions on it.
pub struct Trial {
    pub map: Id,
    /// Finished terrain of the map, if it can be used.
    pub terrain: Option<Arc<Terrain>>,
    /// Missions on the map that can be started.
    pub playable: Vec<Id>,
    pub problems: Vec<Problem>,
}

/// Starts a thread with the name of those that try out definitions.
fn aside<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> JoinHandle<T> {
    std::thread::Builder::new().name(THREAD.into()).spawn(work).expect("the system starts threads")
}

/// Reads all packs and finds everything that is wrong with them, except for what takes the terrain of a map.
pub fn read(packs: &Path) -> Definitions {
    let folder = packs.to_path_buf();
    aside(move || guarded(|| read_here(&folder))).join().expect("failures are caught").unwrap_or_else(|message| {
        let library = Library::default();
        Definitions { kinds: Kinds::prepare(&library).0, library: Arc::new(library), problems: vec![Problem::file(packs, message)], known: BTreeSet::new(), entries: BTreeSet::new() }
    })
}

fn read_here(packs: &Path) -> Definitions {
    let (library, mut problems) = Library::read(packs);
    problems.extend(library.check());
    let (kinds, failed) = Kinds::prepare(&library);
    for (id, mistakes) in failed {
        // The simulation stumbles over wrong references as well, which are reported already.
        problems.extend(mistakes.0.into_iter().filter(|(item, _)| !refers(item)).map(|(item, message)| library.problem("unit", &id, item, message)));
    }
    for kind in kinds.iter() {
        let mistakes = guarded(|| reach::check(&library, kind)).unwrap_or_else(|message| vec![(Item::default(), message)]);
        problems.extend(mistakes.into_iter().map(|(item, message)| library.problem("unit", &kind.id, item, message)));
    }
    Problem::tidy(&mut problems);
    let known = problems.iter().filter_map(|p| p.definition.clone()).collect();
    let entries = problems.iter().filter_map(|p| p.definition.clone().filter(|(kind, _)| *kind == "mission").map(|(_, id)| (id, p.item.to_string()))).collect();
    Definitions { library: Arc::new(library), kinds, problems, known, entries }
}

impl Definitions {
    fn is_known(&self, kind: &'static str, id: &Id) -> bool {
        self.known.contains(&(kind, id.clone()))
    }

    /// Missions without a known mistake, whose maps have to show whether they can be started.
    pub fn open_missions(&self) -> BTreeSet<Id> {
        self.library.missions.iter().filter(|(id, m)| self.library.maps.contains_key(&m.value.map) && !self.is_known("mission", id)).map(|(id, _)| id.clone()).collect()
    }

    /// Tries out maps with the missions on them, several at a time, on threads of their own. The first maps come first, and every result arrives as soon as it is there.
    pub fn try_out(self: &Arc<Self>, maps: Vec<Id>) -> Receiver<Trial> {
        let (sender, receiver) = channel();
        let definitions = self.clone();
        // Without a receiver, nobody waits for the rest any more.
        aside(move || in_parallel(&maps, |map| _ = sender.send(definitions.try_map(map))));
        receiver
    }

    fn try_map(&self, id: &Id) -> Trial {
        let library = &*self.library;
        let mut problems = vec![];
        let terrain = match guarded(|| Terrain::new(&library.maps[id], library)) {
            Ok(Ok(terrain)) => {
                problems.extend(terrain.layout().remarks.iter().map(|r| library.problem("map", id, r.item.clone(), r.message.clone())));
                Some(Arc::new(terrain))
            }
            Ok(Err(e)) => {
                // Whatever is missing has been reported where it is named or defined.
                if !self.is_known("map", id) && e.downcast_ref::<Missing>().is_none() {
                    let (item, message) = located(&e);
                    problems.push(library.problem("map", id, item, message));
                }
                None
            }
            Err(message) => {
                problems.push(library.problem("map", id, Item::default(), message));
                None
            }
        };
        let Some(terrain) = terrain else { return Trial { map: id.clone(), terrain: None, playable: vec![], problems } };
        let missions: Vec<(&Id, &Mission)> = library.missions.iter().filter(|(_, m)| m.value.map == *id).map(|(id, m)| (id, &*m.value)).collect();
        let tried = in_parallel(&missions, |(id, mission)| guarded(|| self.try_mission(id, mission, &terrain)).unwrap_or_else(|message| (false, vec![(Item::default(), message)])));
        let mut playable = vec![];
        for ((id, _), (starts, mistakes)) in missions.into_iter().zip(tried) {
            playable.extend(starts.then(|| id.clone()));
            problems.extend(mistakes.into_iter().map(|(item, message)| library.problem("mission", id, item, message)));
        }
        Trial { map: id.clone(), terrain: Some(terrain), playable, problems }
    }

    /// Whether a mission can be started, and what is wrong with it. One with mistakes is not tried.
    fn try_mission(&self, id: &Id, mission: &Mission, terrain: &Arc<Terrain>) -> (bool, Vec<(Item, String)>) {
        let (library, kinds) = (&*self.library, &self.kinds);
        let has_mistake = |item: &Item| self.entries.contains(&(id.clone(), item.to_string()));
        let places = places::check(library, kinds, mission, terrain, &has_mistake);
        if !places.is_empty() || self.is_known("mission", id) || !has_units(library, kinds, mission) {
            return (false, places);
        }
        match World::on(terrain.clone(), library, kinds, id, 0) {
            Ok(_) => (true, vec![]),
            Err(e) => (false, vec![(Item::default(), format!("{e:#}"))]),
        }
    }
}

/// Entry of a map that an error in its terrain concerns, and the message.
fn located(e: &anyhow::Error) -> (Item, String) {
    match e.downcast_ref::<At>() {
        Some(At(table, name)) => (Item::default().key(table).key(name), e.chain().skip(1).map(|cause| cause.to_string()).collect::<Vec<_>>().join(": ")),
        None => (Item::default(), format!("{e:#}")),
    }
}

/// Loads all packs and tries out all of their definitions.
pub fn load(packs: &Path) -> Content {
    let definitions = Arc::new(read(packs));
    let mut problems = definitions.problems.clone();
    let (mut terrains, mut playable) = (BTreeMap::new(), BTreeSet::new());
    let mut trials: Vec<Trial> = definitions.try_out(definitions.library.maps.keys().cloned().collect()).iter().collect();
    trials.sort_by(|a, b| a.map.cmp(&b.map));
    for trial in trials {
        terrains.extend(trial.terrain.map(|terrain| (trial.map, terrain)));
        playable.extend(trial.playable);
        problems.extend(trial.problems);
    }
    Problem::tidy(&mut problems);
    Content { library: definitions.library.clone(), kinds: definitions.kinds.clone(), terrains, playable, problems }
}

/// Describes all packs in a directory with their mistakes.
pub fn check(packs: &Path) -> Report {
    let Content { library, problems, playable, .. } = load(packs);
    let counts = [
        (library.packs.len(), "packs"),
        (library.units.len(), "units"),
        (library.models.len(), "models"),
        (library.props.len(), "props"),
        (library.plants.len(), "plants"),
        (library.surfaces.len(), "surfaces"),
        (library.styles.len(), "styles"),
        (library.compositions.len(), "compositions"),
        (library.maps.len(), "maps"),
        (library.missions.len(), "missions"),
    ];
    // Packs without a landscape of their own do not mention its parts.
    let landscape = ["props", "plants", "surfaces", "styles", "compositions"];
    let counts: Vec<String> = counts.into_iter().filter(|(n, what)| *n > 0 || !landscape.contains(what)).map(|(n, what)| format!("{n} {}", plural(n, what))).collect();
    let mut summary = format!("{}: ", counts.join(", "));
    summary += &if problems.is_empty() { "no problems".into() } else { format!("{} {}", problems.len(), plural(problems.len(), "problems")) };
    let left = library.missions.len() - playable.len();
    if left > 0 {
        summary += &format!("; {left} {} not started because of them", plural(left, "missions"));
    }
    Report { problems, summary }
}

fn plural(count: usize, what: &str) -> &str {
    if count == 1 { what.trim_end_matches('s') } else { what }
}

/// Whether an entry of a unit names something else: the model, or the unit, the mounts and the other components that a component uses.
fn refers(item: &Item) -> bool {
    let keys: Vec<&str> = item.0.iter().filter_map(|s| if let Step::Key(key) = s { Some(key.as_str()) } else { None }).collect();
    matches!(keys.as_slice(), ["model"] | ["components", _, "unit" | "mount" | "mounts" | "weapons" | "directors"])
}

/// Whether all units of a mission and its map can take part.
fn has_units(library: &Library, kinds: &Kinds, mission: &Mission) -> bool {
    let objects = library.maps[&mission.map].value.objects.values().filter_map(|o| o.unit.as_ref());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_of_the_program_costs_only_the_map_that_causes_it() {
        let packs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs");
        let mut definitions = read(&packs);
        assert!(definitions.problems.is_empty() && definitions.library.maps.len() > 1);
        // The loader refuses a line with a single point, for which the terrain is not prepared.
        let strait = Id::from("example:strait");
        let library = Arc::get_mut(&mut definitions.library).unwrap();
        library.maps.retain(|id, _| *id == strait);
        let mut broken = library.maps[&strait].clone();
        let map = Arc::make_mut(&mut broken.value);
        let line = "prop = 'std:house_1'\nspacing = '9m'\npoints = [[0, 0]]";
        map.lines.insert("short".into(), toml::from_str(line).unwrap());
        library.maps.insert("std:broken".into(), broken);
        let mut mission = library.missions[&strait].clone();
        Arc::make_mut(&mut mission.value).map = "std:broken".into();
        library.missions.insert("std:lost".into(), mission);

        let trials: Vec<Trial> = Arc::new(definitions).try_out(vec![strait.clone(), "std:broken".into()]).iter().collect();
        let of = |map: &str| trials.iter().find(|t| t.map.0 == map).unwrap();
        assert_eq!((of("example:strait").playable.as_slice(), of("example:strait").problems.len()), ([strait].as_slice(), 0));
        let broken = of("std:broken");
        assert!(broken.playable.is_empty() && broken.terrain.is_none() && broken.problems.len() == 1);
        let problem = &broken.problems[0];
        assert!(problem.message.contains("the program fails at this definition") && problem.definition.as_ref().unwrap().1.0 == "std:broken", "{problem}");
    }
}
