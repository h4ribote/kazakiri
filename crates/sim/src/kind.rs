//! Unit definitions prepared for the simulation. Preparing them finds the mistakes that only show in the combination of definitions.

use crate::aircraft::Aircraft;
use crate::logic::Program;
use anyhow::{Context, Result};
use glam::DVec3;
use kazakiri_data::unit::{Component, Motion};
use kazakiri_data::{Id, Library, Model};
use std::collections::BTreeMap;
use std::sync::Arc;

pub struct Kind {
    pub id: Id,
    pub def: Arc<kazakiri_data::Unit>,
    pub model: Option<Arc<Model>>,
    /// Point of the model that the position of the unit refers to.
    pub center: DVec3,
    pub aircraft: Option<Aircraft>,
    pub equipment: Vec<Equipment>,
    pub program: Program,
}

/// A component with its place on the unit.
pub struct Equipment {
    pub name: String,
    pub spec: Component,
    /// Places relative to the center, one for every mount, or the center itself.
    pub mounts: Vec<Place>,
}

#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub at: DVec3,
    pub direction: DVec3,
}

impl Kind {
    fn new(id: &Id, library: &Library) -> Result<Kind> {
        let def = library.units[id].value.clone();
        let model = match &def.model {
            Some(name) => Some(library.models.get(name).with_context(|| format!("model: \"{name}\" does not exist"))?.value.clone()),
            None => None,
        };
        let center = match &def.motion {
            Motion::Aircraft(m) => m.center,
            Motion::Ship(m) => m.center,
            Motion::Missile(m) => m.center,
            Motion::Cloud(_) | Motion::Fixed(_) => DVec3::ZERO,
        };
        let aircraft = match &def.motion {
            Motion::Aircraft(m) => Some(Aircraft::solve((**m).clone()).context("motion")?),
            _ => None,
        };
        let place = |mount: &str| -> Result<Place> {
            let m = model.as_ref().and_then(|m| m.mounts.get(mount)).with_context(|| {
                let known: Vec<&str> = model.iter().flat_map(|m| m.mounts.keys()).map(|k| k.as_str()).collect();
                format!("the model has no mount \"{mount}\"; it has {}", known.join(", "))
            })?;
            Ok(Place { at: m.at - center, direction: m.direction.normalize() })
        };
        let equipment = def
            .components
            .iter()
            .map(|(name, spec)| {
                let names: Vec<&str> = match spec {
                    Component::Launcher(l) => l.mounts.iter().map(|m| m.as_str()).collect(),
                    other => other.mount().into_iter().collect(),
                };
                let mut mounts = names.iter().map(|m| place(m)).collect::<Result<Vec<_>>>().with_context(|| format!("components.{name}"))?;
                if mounts.is_empty() {
                    mounts.push(Place { at: DVec3::ZERO, direction: DVec3::NEG_Z });
                }
                Ok(Equipment { name: name.clone(), spec: spec.clone(), mounts })
            })
            .collect::<Result<Vec<_>>>()?;
        let program = Program::compile(&def).context("logic")?;
        Ok(Kind { id: id.clone(), def, model, center, aircraft, equipment, program })
    }

    pub fn component(&self, name: &str) -> Option<usize> {
        self.equipment.iter().position(|e| e.name == name)
    }
}

/// All unit definitions of a library.
#[derive(Clone)]
pub struct Kinds(BTreeMap<Id, Arc<Kind>>);

impl Kinds {
    /// Prepares all units, or fails with the mistakes of all that cannot be prepared.
    pub fn new(library: &Library) -> Result<Kinds> {
        let (kinds, failed) = Kinds::prepare(library);
        let mistakes: Vec<String> = failed.iter().map(|(id, e)| format!("unit \"{id}\": {e:#}")).collect();
        anyhow::ensure!(mistakes.is_empty(), mistakes.join("\n"));
        Ok(kinds)
    }

    /// Prepares every unit that can be prepared, and tells why the others cannot.
    pub fn prepare(library: &Library) -> (Kinds, Vec<(Id, anyhow::Error)>) {
        let (mut kinds, mut failed) = (BTreeMap::new(), vec![]);
        for id in library.units.keys() {
            match Kind::new(id, library) {
                Ok(kind) => _ = kinds.insert(id.clone(), Arc::new(kind)),
                Err(e) => failed.push((id.clone(), e)),
            }
        }
        (Kinds(kinds), failed)
    }

    pub fn get(&self, id: &Id) -> Result<&Arc<Kind>> {
        self.0.get(id).with_context(|| format!("unit \"{id}\" does not exist"))
    }

    pub fn iter(&self) -> impl Iterator<Item = &Arc<Kind>> {
        self.0.values()
    }
}
