//! Unit definitions prepared for the simulation. Preparing them finds the mistakes that only show in the combination of definitions.

use crate::aircraft::Aircraft;
use crate::flight::facing;
use crate::logic::Program;
use crate::rotor::Helicopter;
use crate::setup::{dives, has_doors};
use crate::vehicle::Drivetrain;
use anyhow::{Context, Result};
use glam::{DQuat, DVec2, DVec3};
use kazakiri_data::problem::{Item, Step, guarded, hint, list};
use kazakiri_data::unit::component::Turret;
use kazakiri_data::unit::motion::Ship;
use kazakiri_data::unit::{Class, Component, Motion};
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
    pub helicopter: Option<Helicopter>,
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
        let [low, high] = def.body();
        Hull { low, high }
    }

    /// Distance of a point from the box, which is zero inside.
    pub fn distance(&self, point: DVec3) -> f64 {
        point.distance(point.clamp(self.low, self.high))
    }

    /// Distance from the center to the farthest corner.
    pub fn reach(&self) -> f64 {
        self.low.abs().max(self.high.abs()).length()
    }

    /// Multiples of a way from a point at which its line enters and leaves the box, or `None` if it passes beside. They are negative behind the point.
    pub fn passage(&self, from: DVec3, way: DVec3) -> Option<[f64; 2]> {
        let (a, b) = ((self.low - from) / way, (self.high - from) / way);
        let (enters, leaves) = (a.min(b).max_element(), a.max(b).min_element());
        (enters <= leaves).then_some([enters, leaves])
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
    /// Places relative to the center, one for every mount. Without a mount it is the top of the hull for optics, a place above the center on units that stand on the ground, and else the center itself.
    pub mounts: Vec<Place>,
    /// How a launcher, a gun or a fire radar turns.
    pub turret: Option<Turret>,
    /// Point relative to the center about which the mounts turn.
    pub pivot: DVec3,
    /// Places and pivot while the vehicle is set up, if that moves them.
    pub raised: Option<(Vec<Place>, DVec3)>,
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
        let center = def.center();
        let aircraft = match &def.motion {
            Motion::Aircraft(m) => Aircraft::solve((**m).clone()).map_err(|e| mistakes.0.extend(e.0)).ok(),
            _ => None,
        };
        let helicopter = match &def.motion {
            Motion::Helicopter(m) => Helicopter::solve((**m).clone()).map_err(|e| mistakes.0.extend(e.0)).ok(),
            _ => None,
        };
        let drivetrain = match &def.motion {
            Motion::Vehicle(m) => Drivetrain::new(m).map_err(|(entry, message)| mistakes.add(&["motion", entry], message)).ok(),
            _ => None,
        };
        let hull = Hull::new(&def);
        let equipment = def
            .components
            .iter()
            .map(|(name, spec)| {
                let mut mounts = vec![];
                for mount in spec.mounts() {
                    match model.as_ref().and_then(|m| m.mounts.get(mount)) {
                        Some(m) => mounts.push(Place { at: m.at - center, direction: m.direction.normalize() }),
                        // The mounts of a missing model are unknown.
                        None if model.is_none() && def.model.is_some() => {}
                        None => {
                            let known = model.iter().flat_map(|m| m.mounts.keys()).map(String::as_str);
                            mistakes.add(&["components", name, spec.mounting()], format!("the model has no mount \"{mount}\"; {}", hint(mount, known)));
                        }
                    }
                }
                if mounts.is_empty() {
                    let height = match (&def.motion, spec) {
                        (_, Component::Optic(_)) => hull.high.y,
                        (Motion::Fixed(m), _) => *m.height,
                        _ => 0.0,
                    };
                    mounts.push(Place { at: DVec3::Y * height, direction: DVec3::NEG_Z });
                }
                if let Motion::Ship(Ship { dive: Some(dive), .. }) = &def.motion
                    && spec.setup().is_some()
                    && !dives(spec)
                    && !has_doors(spec)
                    && let Some(mast) = mounts.first().map(|m| m.at.y + center.y).filter(|height| *height <= *dive.periscope)
                {
                    mistakes.add(&["components", name, spec.mounting()], format!("the mount lies {mast:.1}m above the waterline and stays under water at the periscope depth of {:.1}m; a component with \"setup\" on a submarine needs a mount on a mast that is high enough", *dive.periscope));
                }
                let turret = turret_of(&def, name).cloned();
                let pivot = |mounts: &[Place]| turret.as_ref().and_then(|t| t.pivot).map_or(mounts.iter().map(|m| m.at).sum::<DVec3>() / mounts.len() as f64, |p| p - center);
                let base = turret.as_ref().and_then(|t| def.components.get_index_of(t.base.as_ref()?));
                let raised = raised(&def, name, model.as_deref()).map(|places| {
                    let pivot = pivot(&places);
                    (places, pivot)
                });
                Equipment { name: name.clone(), spec: spec.clone(), pivot: pivot(&mounts), mounts, turret, raised, base }
            })
            .collect::<Vec<_>>();
        for (name, spec) in &def.components {
            if let Component::Launcher(l) = spec
                && !library.units.contains_key(&l.unit)
            {
                mistakes.add(&["components", name, "unit"], format!("\"{}\" does not exist", l.unit));
            }
            check_component(name, spec, &def, &mut mistakes);
            if let Component::Deck(deck) = spec {
                for (entry, mount, at) in deck.places().filter_map(|(entry, m)| Some((entry, m, model.as_ref()?.mounts.get(m)?.at))) {
                    if !deck.covers(DVec2::new(at.x, at.z)) || (at.y - deck.profile(at.z).0).abs() > 0.5 {
                        mistakes.add(&["components", name, entry], format!("the mount \"{mount}\" at [{}, {}, {}] does not lie on the surface that \"outline\" and \"height\" describe", at.x, at.y, at.z));
                    }
                }
            }
        }
        let program = Program::compile(&def).unwrap_or_else(|e| {
            mistakes.0.extend(e.0);
            Program::default()
        });
        if !mistakes.0.is_empty() {
            return Err(mistakes);
        }
        Ok(Kind { id: id.clone(), hull, def, model, center, aircraft, helicopter, drivetrain, equipment, program })
    }

    pub fn component(&self, name: &str) -> Option<usize> {
        self.equipment.iter().position(|e| e.name == name)
    }
}

/// Places of the mounts of a component while the vehicle is set up, or `None` if they stay where they are. Unknown names belong to the checks of the definition and leave the mounts as they are.
fn raised(def: &kazakiri_data::Unit, name: &str, model: Option<&Model>) -> Option<Vec<Place>> {
    let (setup, model) = (def.setup.as_ref().filter(|s| s.needs.iter().any(|n| n == name))?, model?);
    let names = def.components[name].mounts();
    if !names.iter().any(|n| setup.mounts.contains_key(*n)) {
        return None;
    }
    let place = |name: &str| model.mounts.get(name).map(|m| Place { at: m.at - def.center(), direction: m.direction.normalize() });
    names.into_iter().map(|n| place(setup.mounts.get(n).map_or(n, String::as_str))).collect()
}

/// Turret of a launcher or a gun, or the one that the fire control gives to a radar.
fn turret_of<'a>(def: &'a kazakiri_data::Unit, name: &str) -> Option<&'a Turret> {
    match def.components.get(name)? {
        Component::Launcher(l) => l.turret.as_ref(),
        Component::Gun(g) => g.turret.as_ref(),
        Component::Radar(_) => def.components.values().find_map(|c| match c {
            Component::FireControl(f) if f.directors.iter().any(|d| d == name) => Some(&f.director_turret),
            _ => None,
        }),
        _ => None,
    }
}

/// Checks which other components a component refers to, and its limits.
fn check_component(name: &str, spec: &Component, def: &kazakiri_data::Unit, mistakes: &mut Mistakes) {
    let mut fail = |path: &[&str], message: String| mistakes.add(&[&["components", name], path].concat(), message);
    let known = |fits: &dyn Fn(&str, &Component) -> bool| {
        let names: Vec<&str> = def.components.iter().filter(|(n, c)| fits(n, c)).map(|(n, _)| n.as_str()).collect();
        list(&names)
    };
    let missing = |names: &[String], fits: fn(&Component) -> bool| {
        let wrong = names.iter().find(|n| !def.components.get(*n).is_some_and(fits));
        wrong.map(|n| format!("\"{n}\" is not suitable or does not exist; {}", known(&|_, c| fits(c))))
    };
    let (entry, turret) = match spec {
        Component::Launcher(l) => ("turret", l.turret.as_ref()),
        Component::Gun(g) => ("turret", g.turret.as_ref()),
        Component::FireControl(f) => ("director_turret", Some(&f.director_turret)),
        _ => ("", None),
    };
    if let Some(t) = turret {
        if *t.rate <= 0.0 {
            fail(&[entry, "rate"], "must be above 0deg/s".into());
        }
        if *t.azimuth[0] > 0.0 || *t.azimuth[1] < 0.0 {
            fail(&[entry, "azimuth"], format!("azimuth must include 0deg, the direction of the {}", if t.base.is_some() { "base" } else { "mount" }));
        }
        if t.elevation[0] > t.elevation[1] {
            fail(&[entry, "elevation"], "the first limit is above the second".into());
        }
        if let Some(base) = &t.base {
            let carrier = turret_of(def, base);
            let mistake = match carrier.map(|c| &c.base) {
                _ if base == name => Some("a component cannot carry itself".to_string()),
                _ if !def.components.contains_key(base) => Some(format!("the unit has no component \"{base}\"")),
                None => Some(format!("the component \"{base}\" has no turret")),
                Some(Some(other)) => Some(format!("the component \"{base}\" is carried by \"{other}\" and cannot carry another one")),
                Some(None) => None,
            };
            if let Some(mistake) = mistake {
                let carries = |n: &str, _: &Component| n != name && turret_of(def, n).is_some_and(|b| b.base.is_none());
                fail(&[entry, "base"], format!("{mistake}; {}", known(&carries).replacen("known:", "possible are", 1)));
            }
        }
    }
    match spec {
        Component::Launcher(l) if l.range[0] > l.range[1] => fail(&["range"], "the shortest distance is above the longest".into()),
        Component::Gun(g) => {
            for (entry, value) in [("rate", g.rate), ("speed", *g.speed), ("lifetime", *g.lifetime), ("spread", *g.spread), ("burst", *g.burst)] {
                if value <= 0.0 {
                    fail(&[entry], "must be above 0".into());
                }
            }
        }
        Component::FireControl(f) => {
            missing(&f.weapons, |c| matches!(c, Component::Launcher(_) | Component::Gun(_))).into_iter().for_each(|m| fail(&["weapons"], m));
            missing(&f.directors, |c| matches!(c, Component::Radar(_))).into_iter().for_each(|m| fail(&["directors"], m));
        }
        Component::Warhead(w) if *w.radius <= 0.0 => fail(&["radius"], "must be above 0m".into()),
        _ => {}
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
            match guarded(|| Kind::new(id, library)).unwrap_or_else(|message| Err(Mistakes::one(&[], message))) {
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

    /// Longest time in seconds for which the cloud of a decoy lasts that an aircraft of any side releases.
    pub(crate) fn clouds_last(&self) -> f64 {
        let launchers = self.iter().filter(|k| k.def.class == Class::Aircraft).flat_map(|k| &k.equipment);
        let released = launchers.filter_map(|e| if let Component::Launcher(l) = &e.spec { self.0.get(&l.unit) } else { None });
        released.filter_map(|k| if let Motion::Cloud(c) = &k.def.motion { Some(*c.lifetime) } else { None }).fold(0.0, f64::max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ways_pass_through_boxes_between_their_faces() {
        let hull = Hull { low: DVec3::new(-1.0, 0.0, -5.0), high: DVec3::new(1.0, 2.0, 5.0) };
        assert_eq!(hull.passage(DVec3::new(9.0, 1.0, 0.0), DVec3::X * -20.0), Some([0.4, 0.5]));
        assert_eq!(hull.passage(DVec3::new(-3.0, 1.0, 0.0), DVec3::NEG_X), Some([-4.0, -2.0]), "behind the beginning");
        assert_eq!(hull.passage(DVec3::new(9.0, 3.0, 0.0), DVec3::X * -20.0), None);
    }
}
