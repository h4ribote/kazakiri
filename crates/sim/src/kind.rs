//! Unit definitions prepared for the simulation. Preparing them finds the mistakes that only show in the combination of definitions.

use crate::aircraft::Aircraft;
use crate::flight::facing;
use crate::logic::Program;
use crate::vehicle::Drivetrain;
use anyhow::{Context, Result, bail, ensure};
use glam::{DQuat, DVec3};
use kazakiri_data::problem::{Item, Step};
use kazakiri_data::unit::component::Turret;
use kazakiri_data::unit::motion::Fixed;
use kazakiri_data::unit::{Component, Motion};
use kazakiri_data::{Id, Library, Model};
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

/// Mistakes in the definition of a unit with the entries that contain them.
#[derive(Debug, Default)]
pub struct Mistakes(pub Vec<(Item, String)>);

impl Mistakes {
    /// A mistake at an entry, given by the names on the way to it.
    pub fn one(path: &[&str], message: impl Into<String>) -> Mistakes {
        let mut mistakes = Mistakes::default();
        mistakes.add(path, message);
        mistakes
    }

    pub fn add(&mut self, path: &[&str], message: impl Into<String>) {
        self.0.push((path.iter().fold(Item::default(), |item, key| item.key(key)), message.into()));
    }
}

/// One line for every mistake.
impl fmt::Display for Mistakes {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (i, (item, message)) in self.0.iter().enumerate() {
            let keys = item.0.iter().map(|s| match s {
                Step::Key(key) => key.clone(),
                Step::Index(index) => index.to_string(),
            });
            write!(f, "{}{}: {message}", if i > 0 { "\n" } else { "" }, keys.collect::<Vec<_>>().join("."))?;
        }
        Ok(())
    }
}

impl std::error::Error for Mistakes {}

pub struct Kind {
    pub id: Id,
    pub def: Arc<kazakiri_data::Unit>,
    pub model: Option<Arc<Model>>,
    /// Point of the model that the position of the unit refers to.
    pub center: DVec3,
    pub hull: Hull,
    pub aircraft: Option<Aircraft>,
    pub drivetrain: Option<Drivetrain>,
    pub equipment: Vec<Equipment>,
    pub program: Program,
}

/// Box around the body, relative to the center in body axes.
#[derive(Clone, Copy, Debug)]
pub struct Hull {
    pub low: DVec3,
    pub high: DVec3,
}

impl Hull {
    fn new(def: &kazakiri_data::Unit) -> Hull {
        let cube = |size: f64| Hull { low: DVec3::splat(-size / 2.0), high: DVec3::splat(size / 2.0) };
        match &def.motion {
            Motion::Aircraft(m) => {
                let points = || m.hull.iter().map(|p| *p - m.center);
                Hull { low: points().fold(DVec3::ZERO, DVec3::min), high: points().fold(DVec3::ZERO, DVec3::max) }
            }
            // The superstructure of a ship is about as high as the ship is wide.
            Motion::Ship(m) => {
                let (side, end) = (m.beam / 2.0, m.length / 2.0);
                Hull { low: DVec3::new(-side, -*m.draft - m.center.y, -end), high: DVec3::new(side, m.beam - m.center.y, end) }
            }
            Motion::Vehicle(m) => {
                let (side, end) = (m.width / 2.0, m.length / 2.0);
                Hull { low: DVec3::new(-side, -m.center.y, -end), high: DVec3::new(side, m.height - m.center.y, end) }
            }
            Motion::Missile(_) => cube(def.size.map_or(0.5, |s| *s)),
            Motion::Cloud(_) => cube(def.size.map_or(1.0, |s| *s)),
            Motion::Fixed(Fixed { body: Some(body), .. }) => {
                let [side, height, end] = [*body[0] / 2.0, *body[1], *body[2] / 2.0];
                Hull { low: DVec3::new(-side, 0.0, -end), high: DVec3::new(side, height, end) }
            }
            Motion::Fixed(_) => cube(def.size.map_or(10.0, |s| *s)),
        }
    }

    /// Distance of a point from the box, which is zero inside.
    pub fn distance(&self, point: DVec3) -> f64 {
        point.distance(point.clamp(self.low, self.high))
    }

    /// Distance from the center to the farthest corner.
    pub fn reach(&self) -> f64 {
        self.low.abs().max(self.high.abs()).length()
    }

    /// Area of the shadow that the box throws along a direction of unit length.
    pub fn shadow(&self, direction: DVec3) -> f64 {
        let size = self.high - self.low;
        direction.abs().dot(DVec3::new(size.y * size.z, size.x * size.z, size.x * size.y))
    }
}

/// A component with its place on the unit.
pub struct Equipment {
    pub name: String,
    pub spec: Component,
    /// Places relative to the center, one for every mount. Without a mount it is the center itself, a place above it on units that stand on the ground, or the top of the hull for optics.
    pub mounts: Vec<Place>,
    /// How a launcher, a gun or a fire radar turns.
    pub turret: Option<Turret>,
    /// Point relative to the center about which the mounts turn.
    pub pivot: DVec3,
    /// Component whose turret carries this one.
    pub base: Option<usize>,
}

#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub at: DVec3,
    pub direction: DVec3,
}

impl Place {
    /// Attitude relative to the unit of something on the mount that is turned by the angles, positive to the right and up.
    pub fn turned(&self, azimuth: f64, elevation: f64) -> DQuat {
        facing(self.direction) * DQuat::from_rotation_y(-azimuth) * DQuat::from_rotation_x(elevation)
    }

    /// Azimuth and elevation toward a point relative to the center of the unit.
    pub fn angles(&self, point: DVec3) -> (f64, f64) {
        let d = facing(self.direction).inverse() * (point - self.at);
        (d.x.atan2(-d.z), d.y.atan2(d.x.hypot(d.z)))
    }
}

impl Equipment {
    /// Mount that releases the next of `count` remaining units, or `None` for an empty launcher. The mounts before it are empty as long as every mount carries one unit.
    pub fn next_mount(&self, count: u32) -> Option<usize> {
        let Component::Launcher(l) = &self.spec else { return None };
        (count > 0).then(|| l.count.saturating_sub(count) as usize % self.mounts.len())
    }
}

impl Kind {
    fn new(id: &Id, library: &Library) -> Result<Kind, Mistakes> {
        let def = library.units[id].value.clone();
        let mut mistakes = Mistakes::default();
        let model = def.model.as_ref().and_then(|name| library.models.get(name)).map(|m| m.value.clone());
        if let (Some(name), None) = (&def.model, &model) {
            mistakes.add(&["model"], format!("\"{name}\" does not exist"));
        }
        let center = match &def.motion {
            Motion::Aircraft(m) => m.center,
            Motion::Ship(m) => m.center,
            Motion::Vehicle(m) => m.center,
            Motion::Missile(m) => m.center,
            Motion::Cloud(_) | Motion::Fixed(_) => DVec3::ZERO,
        };
        let aircraft = match &def.motion {
            Motion::Aircraft(m) => Aircraft::solve((**m).clone()).map_err(|e| mistakes.0.extend(e.0)).ok(),
            _ => None,
        };
        let drivetrain = match &def.motion {
            Motion::Vehicle(m) => Drivetrain::new(m).map_err(|(entry, message)| mistakes.add(&["motion", entry], message)).ok(),
            _ => None,
        };
        let hull = Hull::new(&def);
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
                let mut mounts = names.iter().map(|m| place(m)).collect::<Result<Vec<_>>>().unwrap_or_else(|e| {
                    // The mounts of a missing model are unknown.
                    if model.is_some() || def.model.is_none() {
                        mistakes.add(&["components", name], e.to_string());
                    }
                    vec![]
                });
                if mounts.is_empty() {
                    let height = match (&def.motion, spec) {
                        (Motion::Fixed(m), _) => *m.height,
                        (_, Component::Optic(_)) => hull.high.y,
                        _ => 0.0,
                    };
                    mounts.push(Place { at: DVec3::Y * height, direction: DVec3::NEG_Z });
                }
                let turret = turret_of(&def, name).cloned();
                let middle = mounts.iter().map(|m| m.at).sum::<DVec3>() / mounts.len() as f64;
                let pivot = turret.as_ref().and_then(|t| t.pivot).map_or(middle, |p| p - center);
                let base = turret.as_ref().and_then(|t| def.components.get_index_of(t.base.as_ref()?));
                Equipment { name: name.clone(), spec: spec.clone(), mounts, turret, pivot, base }
            })
            .collect::<Vec<_>>();
        for (name, spec) in &def.components {
            if let Component::Launcher(l) = spec
                && !library.units.contains_key(&l.unit)
            {
                mistakes.add(&["components", name, "unit"], format!("\"{}\" does not exist", l.unit));
            }
            if let Err(e) = check_component(spec, &def) {
                mistakes.add(&["components", name], e.to_string());
            }
        }
        let program = Program::compile(&def).unwrap_or_else(|e| {
            mistakes.0.extend(e.0);
            Program::default()
        });
        if !mistakes.0.is_empty() {
            return Err(mistakes);
        }
        Ok(Kind { id: id.clone(), hull, def, model, center, aircraft, drivetrain, equipment, program })
    }

    pub fn component(&self, name: &str) -> Option<usize> {
        self.equipment.iter().position(|e| e.name == name)
    }
}

/// Turret of a launcher or a gun, or the one that the fire control gives to a radar.
fn turret_of<'a>(def: &'a kazakiri_data::Unit, name: &str) -> Option<&'a Turret> {
    match def.components.get(name)? {
        Component::Launcher(l) => l.turret.as_ref(),
        Component::Gun(g) => Some(&g.turret),
        Component::Radar(_) => def.components.values().find_map(|c| match c {
            Component::FireControl(f) if f.directors.iter().any(|d| d == name) => Some(&f.director_turret),
            _ => None,
        }),
        _ => None,
    }
}

/// Checks which other components a component refers to, and its limits.
fn check_component(spec: &Component, def: &kazakiri_data::Unit) -> Result<()> {
    let named = |list: &str, name: &String, fits: fn(&Component) -> bool| {
        if def.components.get(name).is_some_and(fits) {
            return Ok(());
        }
        let known: Vec<&str> = def.components.iter().filter(|(_, c)| fits(c)).map(|(n, _)| n.as_str()).collect();
        bail!("{list}: \"{name}\" is not suitable or does not exist; possible are {}", known.join(", "))
    };
    let turns = |t: &Turret| {
        ensure!(*t.rate > 0.0, "turret: the rate must be above zero");
        ensure!(*t.azimuth[0] <= 0.0 && *t.azimuth[1] >= 0.0 && t.elevation[0] <= t.elevation[1], "turret: the limits must rise from left to right and from low to high, with the direction of the mount between them");
        let Some(base) = &t.base else { return Ok(()) };
        let carries = |name: &str| turret_of(def, name).is_some_and(|b| b.base.is_none());
        let known: Vec<&str> = def.components.keys().map(|n| n.as_str()).filter(|n| carries(n)).collect();
        ensure!(carries(base), "turret: base: \"{base}\" does not exist, has no turret or is carried by another one itself; possible are {}", known.join(", "));
        Ok(())
    };
    match spec {
        Component::Launcher(l) => {
            ensure!(l.range[0] <= l.range[1], "range: the shortest distance is above the longest");
            l.turret.iter().try_for_each(turns)
        }
        Component::Gun(g) => {
            ensure!(g.rate > 0.0 && *g.spread > 0.0 && *g.burst > 0.0, "rate, spread and burst must be above zero");
            turns(&g.turret)
        }
        Component::FireControl(f) => {
            f.weapons.iter().try_for_each(|w| named("weapons", w, |c| matches!(c, Component::Launcher(_) | Component::Gun(_))))?;
            f.directors.iter().try_for_each(|d| named("directors", d, |c| matches!(c, Component::Radar(_))))?;
            turns(&f.director_turret)
        }
        Component::Warhead(w) => {
            ensure!(*w.radius > 0.0, "radius: must be above zero");
            Ok(())
        }
        _ => Ok(()),
    }
}

/// All unit definitions of a library.
#[derive(Clone)]
pub struct Kinds(BTreeMap<Id, Arc<Kind>>);

impl Kinds {
    /// Prepares all units, or fails with the mistakes of all that cannot be prepared.
    pub fn new(library: &Library) -> Result<Kinds> {
        let (kinds, failed) = Kinds::prepare(library);
        let mistakes: Vec<String> = failed.iter().map(|(id, e)| format!("unit \"{id}\": {e}")).collect();
        anyhow::ensure!(mistakes.is_empty(), mistakes.join("\n"));
        Ok(kinds)
    }

    /// Prepares every unit that can be prepared, and tells why the others cannot.
    pub fn prepare(library: &Library) -> (Kinds, Vec<(Id, Mistakes)>) {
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
