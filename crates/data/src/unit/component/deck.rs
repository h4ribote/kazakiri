use crate::IndexMap;
use crate::quantity::*;
use glam::{DVec2, DVec3};
use schemars::JsonSchema;
use serde::Deserialize;

/// Surface on which helicopters and aircraft with a hook land, stand and start while the ship is under way.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Deck {
    /// Places in the model on which helicopters stand, with the nose along the direction of the mount. The first free ones are used first.
    pub mounts: Vec<String>,
    /// The same for aircraft with wings, whose nose stands at the mount.
    #[serde(default)]
    pub parking: Vec<String>,
    /// Places at which aircraft with wings start, by the mount at which the front wheel stands. The first free ones are used first.
    #[serde(default)]
    pub starts: IndexMap<String, DeckStart>,
    #[serde(default)]
    pub landing: Option<DeckLanding>,
    /// Height of the surface in the model.
    #[schemars(extend("above" = "0m", "most" = "100m"))]
    pub height: Length,
    /// Part at the bow that rises like a ski jump.
    #[serde(default)]
    pub rise: Option<DeckRise>,
    /// Corners of the surface as the way to the right and to the stern in the model, in order around it.
    #[schemars(length(min = 3, max = 64))]
    pub outline: Vec<[f64; 2]>,
    /// Structures on the surface.
    #[serde(default)]
    pub obstacles: Vec<DeckObstacle>,
}

/// Start with a catapult, or a free run without the entries.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct DeckStart {
    /// Mount at the end of a catapult.
    pub to: Option<String>,
    /// Speed relative to the ship that the catapult gives.
    #[schemars(extend("above" = "0m/s", "most" = "200m/s"))]
    pub speed: Option<Speed>,
}

/// Area in which aircraft with a hook touch down, and the wires that stop them.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeckLanding {
    /// Mount at the stern on the middle line, along whose direction aircraft land.
    pub from: String,
    #[schemars(extend("above" = "0m", "most" = "500m"))]
    pub length: Length,
    #[schemars(extend("above" = "0m", "most" = "100m"))]
    pub width: Length,
    /// Way from the mount to the place at which the wheels touch.
    #[schemars(extend("least" = "0m", "most" = "500m"))]
    pub aim: Length,
    /// Slope of the approach.
    #[serde(default = "steep")]
    #[schemars(extend("least" = "1deg", "most" = "10deg"))]
    pub slope: Angle,
    /// Mounts at the middles of the wires, from the stern on.
    pub wires: Vec<String>,
    #[schemars(extend("above" = "0m", "most" = "100m"))]
    pub wire_length: Length,
}

fn steep() -> Angle {
    Angle(3.5f64.to_radians())
}

/// Curve of a ski jump.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeckRise {
    /// Way to the stern in the model at which it begins.
    pub from: f64,
    #[schemars(extend("least" = "50m", "most" = "10km"))]
    pub radius: Length,
}

/// Structure on a deck, as a box between two opposite corners.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeckObstacle {
    pub from: [f64; 2],
    pub to: [f64; 2],
    /// Height of its top in the model.
    #[schemars(extend("above" = "0m", "most" = "200m"))]
    pub top: Length,
}

impl DeckObstacle {
    /// Whether a place in the model lies in the box from above, or within a distance of it.
    pub fn covers(&self, p: DVec2, room: f64) -> bool {
        let (a, b) = (DVec2::from(self.from), DVec2::from(self.to));
        let (low, high) = (a.min(b) - room, a.max(b) + room);
        p.cmpge(low).all() && p.cmple(high).all()
    }
}

impl Deck {
    /// Mounts on the surface, each with the entry that names it.
    pub fn places(&self) -> impl Iterator<Item = (&'static str, &str)> {
        let landing = self.landing.iter().flat_map(|l| l.wires.iter().map(|w| ("landing", w.as_str())).chain([("landing", l.from.as_str())]));
        let starts = self.starts.iter().flat_map(|(from, s)| [Some(from.as_str()), s.to.as_deref()].into_iter().flatten().map(|m| ("starts", m)));
        self.mounts.iter().map(|m| ("mounts", m.as_str())).chain(self.parking.iter().map(|m| ("parking", m.as_str()))).chain(starts).chain(landing)
    }

    /// Height of the surface in the model, and its slope toward the bow, at a way to the stern.
    pub fn profile(&self, z: f64) -> (f64, f64) {
        let Some(rise) = &self.rise else { return (*self.height, 0.0) };
        let way = (rise.from - z).max(0.0);
        (*self.height + way * way / (2.0 * *rise.radius), way / *rise.radius)
    }

    /// Whether a place in the model lies on the surface as seen from above.
    pub fn covers(&self, p: DVec2) -> bool {
        let corners = self.outline.iter().map(|c| DVec2::from(*c));
        let next = self.outline.iter().cycle().skip(1).map(|c| DVec2::from(*c));
        // A line from the place to the right crosses the edge of a surface around it an odd number of times.
        corners.zip(next).filter(|(a, b)| (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x)).count() % 2 == 1
    }

    /// Distance of a place in the model from the surface as seen from above, which is 0 on it.
    pub fn aside(&self, p: DVec2) -> f64 {
        if self.covers(p) {
            return 0.0;
        }
        let corners = self.outline.iter().map(|c| DVec2::from(*c));
        let next = self.outline.iter().cycle().skip(1).map(|c| DVec2::from(*c));
        let edges = corners.zip(next).map(|(a, b)| {
            let way = b - a;
            (a + way * ((p - a).dot(way) / way.length_squared().max(1e-9)).clamp(0.0, 1.0)).distance(p)
        });
        edges.fold(f64::INFINITY, f64::min)
    }

    /// Whether a helicopter has room at a place in the model: its wheels stand on the surface, and its rotor turns clear of the structures. The rotor may reach over the edge.
    pub fn has_room(&self, rotor: DVec3, radius: f64, mut wheels: impl Iterator<Item = DVec3>) -> bool {
        let flat = |p: DVec3| DVec2::new(p.x, p.z);
        wheels.all(|w| self.covers(flat(w))) && !self.obstacles.iter().any(|o| o.covers(flat(rotor), radius))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_surface_has_corners_that_point_inward_and_structures() {
        let deck: Deck = toml::from_str("mounts = []\nheight = '9m'\noutline = [[0, 0], [20, 0], [20, 40], [10, 20], [0, 40]]\nobstacles = [{ from = [20, 0], to = [15, 6], top = '20m' }]").unwrap();
        for (x, z, on) in [(10.0, 10.0, true), (2.0, 30.0, true), (10.0, 30.0, false), (21.0, 5.0, false), (10.0, -1.0, false)] {
            assert_eq!(deck.covers(DVec2::new(x, z)), on, "{x}, {z}");
        }
        // The last place lies in the notch between two arms of the surface.
        for (x, z, aside) in [(10.0, 10.0, 0.0), (24.0, 10.0, 4.0), (-3.0, -4.0, 5.0), (10.0, 25.0, 5.0 / 5f64.sqrt())] {
            assert!((deck.aside(DVec2::new(x, z)) - aside).abs() < 1e-9, "{x}, {z}");
        }
        let stands = |x: f64, z: f64, radius: f64| deck.has_room(DVec3::new(x, 9.0, z), radius, [-2.0, 2.0].into_iter().map(|aside| DVec3::new(x + aside, 9.0, z)));
        assert!(stands(4.0, 10.0, 5.0) && !stands(1.0, 10.0, 5.0), "the rotor reaches over the edge at the first place, and a wheel stands beside the deck at the second one");
        assert!(!stands(12.0, 8.0, 4.0), "a structure is in the way");
        assert_eq!(deck.profile(-5.0), (9.0, 0.0));
    }

    #[test]
    fn a_ski_jump_rises_toward_the_bow() {
        let deck: Deck = toml::from_str("mounts = []\nheight = '16m'\noutline = [[0, 0], [20, 0], [20, 90]]\nrise = { from = 62, radius = '273m' }").unwrap();
        assert_eq!(deck.profile(70.0), (16.0, 0.0));
        let (height, slope) = deck.profile(2.0);
        assert!((height - 22.6).abs() < 0.05 && (slope.atan().to_degrees() - 12.4).abs() < 0.1, "{height} m, slope {slope}");
    }
}
