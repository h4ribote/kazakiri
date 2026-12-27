use crate::quantity::*;
use glam::{DVec2, DVec3};
use schemars::JsonSchema;
use serde::Deserialize;

/// Level surface on which helicopters land and stand while the ship is under way.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Deck {
    /// Places in the model on which helicopters stand, with the nose along the direction of the mount. The first free ones are used first.
    pub mounts: Vec<String>,
    /// Height of the surface in the model.
    #[schemars(extend("above" = "0m", "most" = "100m"))]
    pub height: Length,
    /// Corners of the surface as the way to the right and to the stern in the model, in order around it.
    #[schemars(length(min = 3, max = 64))]
    pub outline: Vec<[f64; 2]>,
    /// Structures on the surface.
    #[serde(default)]
    pub obstacles: Vec<DeckObstacle>,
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
    /// Whether a place in the model lies on the surface as seen from above.
    pub fn covers(&self, p: DVec2) -> bool {
        let corners = self.outline.iter().map(|c| DVec2::from(*c));
        let next = self.outline.iter().cycle().skip(1).map(|c| DVec2::from(*c));
        // A line from the place to the right crosses the edge of a surface around it an odd number of times.
        corners.zip(next).filter(|(a, b)| (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x)).count() % 2 == 1
    }

    /// Whether a circle in the model lies on the surface and clear of its structures.
    pub fn has_room(&self, at: DVec3, radius: f64) -> bool {
        let p = DVec2::new(at.x, at.z);
        let rim = (0..12).map(|i| p + DVec2::from_angle(i as f64 / 12.0 * std::f64::consts::TAU) * radius);
        rim.chain([p]).all(|p| self.covers(p)) && !self.obstacles.iter().any(|o| o.covers(p, radius))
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
        assert!(deck.has_room(DVec3::new(7.0, 9.0, 10.0), 5.0) && !deck.has_room(DVec3::new(4.0, 9.0, 10.0), 5.0), "the second one reaches over the edge");
        assert!(!deck.has_room(DVec3::new(12.0, 9.0, 8.0), 4.0), "a structure is in the way");
    }
}
