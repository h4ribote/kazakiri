//! Checks everything about content packs that can be known without playing: files, references, units, maps and the start of every mission.

use anyhow::{Context, Result};
use kazakiri_data::{Id, Library, Mission, Problem, schema};
use kazakiri_sim::{Kinds, World};
use kazakiri_terrain::Terrain;
use std::collections::BTreeSet;
use std::path::Path;

/// Outcome for a directory with packs.
pub struct Report {
    pub problems: Vec<Problem>,
    /// Counts of what was found.
    pub summary: String,
}

/// Loads all packs and tries out all of their definitions.
pub fn check(packs: &Path) -> Report {
    let (library, mut problems) = Library::read(packs);
    problems.extend(library.check());
    let known: BTreeSet<(&str, Id)> = problems.iter().filter_map(|p| p.definition.clone()).collect();
    // The simulation stumbles over wrong references as well, which are reported already.
    let mut add = |kind: &'static str, id: &Id, e: &anyhow::Error| {
        if !known.contains(&(kind, id.clone())) {
            problems.push(library.problem(kind, id, format!("{e:#}")));
        }
    };

    let (kinds, failed) = Kinds::prepare(&library);
    failed.iter().for_each(|(id, e)| add("unit", id, e));
    let mut maps = BTreeSet::new();
    for (id, map) in &library.maps {
        match Terrain::new(map) {
            Ok(_) => _ = maps.insert(id),
            Err(e) => add("map", id, &e),
        }
    }
    let mut untried = 0;
    for (id, entry) in &library.missions {
        if known.contains(&("mission", id.clone())) || !maps.contains(&entry.value.map) || !has_units(&library, &kinds, &entry.value) {
            untried += 1;
        } else if let Err(e) = World::new(&library, &kinds, id, 0) {
            add("mission", id, &e);
        }
    }

    Problem::tidy(&mut problems);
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
