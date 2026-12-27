//! Compares where the parts of models point with where the simulation aims the components that move them.

use kazakiri_data::glb::{self, Outline, Part};
use kazakiri_data::model::Animation;
use kazakiri_data::problem::Item;
use kazakiri_data::unit::Component;
use kazakiri_data::{Library, Model, Problem, Vec3};
use kazakiri_sim::Kind;
use kazakiri_sim::kind::{Equipment, Place};

/// Largest angle in radians by which a turret is turned for the comparison, and the smallest one that tells anything.
const TURNED: f64 = 0.5;
const LEAST: f64 = 0.02;
/// Share of this angle by which a part may point beside the barrel of the simulation.
const BESIDE: f64 = 0.25;

/// Finds parts in the model of a unit that a component with a turret turns another way than it aims. Parts that do not move at all are left as they are.
pub fn check(library: &Library, kind: &Kind) -> Vec<Problem> {
    let Some((id, entry)) = kind.def.model.as_ref().and_then(|id| library.models.get_key_value(id)) else { return vec![] };
    if kind.equipment.iter().all(|e| e.turret.is_none()) {
        return vec![];
    }
    // A file that cannot be read is a mistake of the model.
    let Ok(outline) = glb::outline(&entry.folder.join(&entry.value.file)) else { return vec![] };
    let aims = Aims { kind, model: &entry.value, outline: &outline };
    kind.equipment.iter().flat_map(|e| aims.check(e)).map(|(item, message)| library.problem("model", id, item, message)).collect()
}

struct Aims<'a> {
    kind: &'a Kind,
    model: &'a Model,
    outline: &'a Outline,
}

/// The two ways in which a turret turns.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Azimuth,
    Elevation,
}

/// Angles to the right and up at which something points, in words.
fn words(place: &Place, direction: Vec3) -> String {
    let (azimuth, elevation) = place.angles(place.at + direction);
    let name = |angle: f64, [less, more]: [&str; 2]| {
        let degrees = angle.to_degrees().round();
        (degrees != 0.0).then(|| format!("{:.0}deg {}", degrees.abs(), if degrees < 0.0 { less } else { more }))
    };
    let parts: Vec<String> = [name(azimuth, ["to the left", "to the right"]), name(elevation, ["down", "up"])].into_iter().flatten().collect();
    if parts.is_empty() { "straight ahead".into() } else { parts.join(" and ") }
}

impl<'a> Aims<'a> {
    fn animations(&self, input: &str) -> impl Iterator<Item = (&'a String, &'a Animation)> {
        self.model.animations.iter().filter(move |(_, a)| a.input == input)
    }

    /// Direction of something that a part carries after the azimuth or elevation of components has turned the parts by an angle, given its direction at rest.
    fn turned(&self, part: usize, inputs: &[&str], angle: f64, direction: Vec3) -> Vec3 {
        let angle = |p: &Part| {
            let own = inputs.iter().flat_map(|input| self.animations(input)).filter(|(_, a)| a.parts.contains(&p.name));
            own.map(|(_, a)| *a.to[0] + (*a.to[1] - *a.to[0]) * (angle - a.from[0]) / (a.from[1] - a.from[0])).sum()
        };
        let rest = self.outline.place(part, |_| 0.0);
        (self.outline.place(part, angle) * rest.inverse()).transform_vector3(direction).normalize_or(direction)
    }

    fn check(&self, e: &Equipment) -> Vec<(Item, String)> {
        let Some(turret) = &e.turret else { return vec![] };
        let names: Vec<&str> = match &e.spec {
            Component::Launcher(l) => l.mounts.iter().map(String::as_str).collect(),
            Component::Gun(g) => g.mounts.iter().map(String::as_str).collect(),
            other => other.mount().into_iter().collect(),
        };
        let mut found = vec![];
        for way in [Way::Azimuth, Way::Elevation] {
            let (part, limits) = if way == Way::Azimuth { ("azimuth", turret.azimuth) } else { ("elevation", turret.elevation) };
            let [low, high] = limits.map(|a| *a);
            let angle = if high >= -low { high.min(TURNED) } else { low.max(-TURNED) };
            if angle.abs() < LEAST {
                continue;
            }
            let input = format!("{}.{part}", e.name);
            let index = |name: &String| self.outline.parts.iter().position(|p| p.name == *name);
            let mounted: Vec<(usize, &Place)> = names.iter().zip(&e.mounts).filter_map(|(name, place)| Some((index(self.model.mounts.get(*name)?.part.as_ref()?)?, place))).collect();
            // A part beside those that carry the mounts, like the ram that raises them, turns by an angle of its own.
            let carries = |part: &usize| mounted.is_empty() || mounted.iter().any(|(m, _)| self.outline.chain(*m).any(|p| p == *part));
            let animated = self.animations(&input).flat_map(|(_, a)| &a.parts).filter_map(index).filter(carries).map(|part| (part, &e.mounts[0]));
            for (part, place) in mounted.iter().copied().chain(animated) {
                let aimed = |angle: f64| {
                    let (azimuth, elevation) = if way == Way::Azimuth { (angle, 0.0) } else { (0.0, angle) };
                    place.turned(azimuth, elevation) * Vec3::NEG_Z
                };
                let shown = self.turned(part, &[&input], angle, place.direction);
                let beside = |other: Vec3| shown.angle_between(other) > BESIDE * angle.abs();
                if !beside(place.direction) || !beside(aimed(angle)) {
                    continue;
                }
                let Some((name, _)) = self.animations(&input).find(|(_, a)| self.outline.chain(part).any(|p| a.parts.contains(&self.outline.parts[p].name))) else { continue };
                let (sideways, up) = place.angles(place.at + shown);
                let across = if way == Way::Azimuth { up } else { sideways };
                let advice = if !beside(aimed(-angle)) {
                    "change the signs of both angles in \"to\"".to_string()
                } else if across.abs() > BESIDE * angle.abs() {
                    format!("the extras of its node in the GLB file need a \"hinge_axis\" that is {}", if way == Way::Azimuth { "upright" } else { "level and square to the barrel" })
                } else {
                    "the angles in \"to\" have to change as much as the radians in \"from\"".into()
                };
                let item = Item::default().key("animations").key(name).key("to");
                found.push((item, format!("when \"{}\" aims {}, the part \"{}\" points {}; {advice}", e.name, words(place, aimed(angle)), self.outline.parts[part].name, words(place, shown))));
                break;
            }
        }
        if found.is_empty() {
            found.extend(self.check_carried(e));
        }
        found
    }

    /// Finds a part of a component on the turret of another one that turns twice with this turret: once as a part that the turret carries, and once more because the azimuth of the component contains that of the turret.
    fn check_carried(&self, e: &Equipment) -> Option<(Item, String)> {
        let base = &self.kind.equipment[e.base?];
        let (input, below) = (format!("{}.azimuth", e.name), format!("{}.azimuth", base.name));
        let (name, animation) = self.animations(&input).next()?;
        let mover = animation.parts.first()?;
        let part = self.outline.parts.iter().position(|p| p.name == *mover)?;
        let limits = base.turret.as_ref()?.azimuth.map(|a| *a);
        let angle = if limits[1] >= -limits[0] { limits[1].min(TURNED) } else { limits[0].max(-TURNED) };
        let place = &e.mounts[0];
        let (shown, aimed) = (self.turned(part, &[&input, &below], angle, place.direction), place.turned(angle, 0.0) * Vec3::NEG_Z);
        (angle.abs() > LEAST && shown.angle_between(aimed) > BESIDE * angle.abs()).then(|| {
            let message = format!("when \"{}\" turns with its base \"{}\" {}, the part \"{mover}\" points {}, because the turret carries the part and the azimuth contains that of the base; add an animation of the part with input = \"{below}\" that turns it back", e.name, base.name, words(place, aimed), words(place, shown));
            (Item::default().key("animations").key(name), message)
        })
    }
}
