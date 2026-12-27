//! Airfields and the ground that they shape.

use crate::noise::smooth;
use glam::{DQuat, DVec2, DVec3};
use kazakiri_data::map::Airfield;

/// Distance over which an airfield blends into the natural ground.
pub(crate) const BLEND: f64 = 700.0;
/// Level ground beside the runway edges, which holds the taxiway, the apron and the buildings.
pub(crate) const SIDE: f64 = 216.0;
/// Level ground beyond the runway ends.
pub(crate) const OVERRUN: f64 = 200.0;

/// Runway with its level surroundings.
#[derive(Clone, Debug)]
pub struct Strip {
    /// Name in the map.
    pub name: String,
    pub center: DVec3,
    /// Clockwise from north.
    pub heading: f64,
    pub half_length: f64,
    pub half_width: f64,
    /// Horizontal direction to the right of the runway.
    right: DVec2,
}

impl Strip {
    pub(crate) fn new(name: &str, a: &Airfield) -> Strip {
        let (x, z) = a.at.xz();
        let heading = *a.heading;
        Strip { name: name.into(), center: DVec3::new(x, *a.elevation, z), heading, half_length: *a.length / 2.0, half_width: *a.width / 2.0, right: DVec2::new(heading.cos(), heading.sin()) }
    }

    /// Turns the northward direction into that of the runway.
    pub fn attitude(&self) -> DQuat {
        DQuat::from_rotation_y(-self.heading)
    }

    /// Position on the airfield: X to the right of the runway and Z against the takeoff direction.
    pub fn local(&self, x: f64, z: f64) -> DVec2 {
        let p = DVec2::new(x - self.center.x, z - self.center.z);
        DVec2::new(p.dot(self.right), self.right.perp_dot(p))
    }

    /// World position of a point that is given like the result of `local`, on the ground.
    pub fn place(&self, right: f64, back: f64) -> DVec3 {
        let p = self.right * right + self.right.perp() * back;
        self.center + DVec3::new(p.x, 0.0, p.y)
    }

    /// Where aircraft start.
    pub fn start(&self) -> DVec3 {
        self.place(0.0, self.half_length - 60.0)
    }

    pub fn on_runway(&self, x: f64, z: f64) -> bool {
        let p = self.local(x, z).abs();
        p.x < self.half_width && p.y < self.half_length
    }

    /// Half sizes of the level area.
    pub fn level(&self) -> DVec2 {
        DVec2::new(self.half_width + SIDE, self.half_length + OVERRUN)
    }

    /// Distance from the level area, which is zero on it.
    pub fn outside(&self, x: f64, z: f64) -> f64 {
        (self.local(x, z).abs() - self.level()).max(DVec2::ZERO).length()
    }

    /// Height that the ground around the airfield stays below, so that its approaches are clear.
    pub(crate) fn ceiling(&self, x: f64, z: f64) -> f64 {
        let away = (self.local(x, z).abs() - DVec2::new(self.half_width + 396.0, self.half_length + OVERRUN)).max(DVec2::ZERO);
        self.center.y + away.y * 0.02 + away.x * 0.16
    }

    /// Lets the height of the surroundings pass into the level of the airfield.
    pub(crate) fn flatten(&self, x: f64, z: f64, height: f64) -> f64 {
        self.center.y + (height - self.center.y) * smooth(self.outside(x, z) / BLEND)
    }
}
