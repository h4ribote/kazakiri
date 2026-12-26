//! Heights of a map. Rendering, ground contact and radar horizons read the same function; the sea surface is at zero.
//!
//! World axes: +X east, +Y up, -Z north. `x` and `z` below are world coordinates.

pub mod noise;

use anyhow::{Result, bail};
use glam::{DQuat, DVec2, DVec3};
use kazakiri_data::map::{Airfield, Layer, Map};
use kazakiri_data::pack::Entry;
use noise::{layered, smooth};

/// Distance over which an airfield blends into the natural ground.
const AIRFIELD_BLEND: f64 = 700.0;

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
}

impl Strip {
    fn new(name: &str, a: &Airfield) -> Strip {
        let (x, z) = a.at.xz();
        Strip { name: name.into(), center: DVec3::new(x, *a.elevation, z), heading: *a.heading, half_length: *a.length / 2.0, half_width: *a.width / 2.0 }
    }

    /// Turns the northward direction into that of the runway.
    pub fn attitude(&self) -> DQuat {
        DQuat::from_rotation_y(-self.heading)
    }

    /// Position on the airfield: X to the right of the runway and Z against the takeoff direction.
    pub fn local(&self, x: f64, z: f64) -> DVec2 {
        let p = self.attitude().inverse() * (DVec3::new(x, 0.0, z) - self.center.with_y(0.0));
        DVec2::new(p.x, p.z)
    }

    /// World position of a point that is given like the result of `local`, on the ground.
    pub fn place(&self, right: f64, back: f64) -> DVec3 {
        self.center + self.attitude() * DVec3::new(right, 0.0, back)
    }

    /// Where aircraft start.
    pub fn start(&self) -> DVec3 {
        self.place(0.0, self.half_length - 60.0)
    }

    pub fn on_runway(&self, x: f64, z: f64) -> bool {
        let p = self.local(x, z).abs();
        p.x < self.half_width && p.y < self.half_length
    }
}

enum Shape {
    Island { center: DVec2, radius: f64, peak: f64, shift: f64, roughness: f64 },
    Plateau { center: DVec2, radius: f64, height: f64, blend: f64 },
}

pub struct Terrain {
    depth: f64,
    shapes: Vec<Shape>,
    pub strips: Vec<Strip>,
    /// Half of the side of the square that contains all land.
    pub half_size: f64,
}

impl Terrain {
    pub fn new(map: &Entry<Map>) -> Result<Terrain> {
        let mut shapes = vec![];
        for (name, layer) in &map.value.layers {
            let flat = |p: kazakiri_data::quantity::Point| DVec2::from(p.xz());
            shapes.push(match layer {
                Layer::Island { at, radius, peak, seed, roughness } => Shape::Island { center: flat(*at), radius: **radius, peak: **peak, shift: *seed as f64 * 57.31, roughness: *roughness },
                Layer::Plateau { at, radius, height, blend } => Shape::Plateau { center: flat(*at), radius: **radius, height: **height, blend: **blend },
                Layer::Heightmap { .. } => bail!("layer \"{name}\": height maps are not supported yet"),
            });
        }
        let strips = map.value.airfields.iter().map(|(name, a)| Strip::new(name, a)).collect();
        Ok(Terrain { depth: *map.value.depth, shapes, strips, half_size: *map.value.size / 2.0 })
    }

    /// Open sea without any land.
    pub fn sea() -> Terrain {
        Terrain { depth: 45.0, shapes: vec![], strips: vec![], half_size: 0.0 }
    }

    pub fn strip(&self, name: &str) -> Option<&Strip> {
        self.strips.iter().find(|s| s.name == name)
    }

    /// Ground height, which is negative on the sea bed.
    pub fn ground(&self, x: f64, z: f64) -> f64 {
        let p = DVec2::new(x, z);
        let bed = -self.depth;
        let mut height = bed;
        for shape in &self.shapes {
            match *shape {
                Shape::Island { center, radius, peak, shift, roughness } => {
                    let distance = p.distance(center) / radius;
                    if distance > 1.7 {
                        continue;
                    }
                    let q = p + shift * 1000.0;
                    let coast = distance + (layered(q / 2600.0, 4) - 0.5) * roughness;
                    let land = smooth((1.12 - coast) / 0.30);
                    let ridge = 1.0 - (layered(q / 2100.0 + 40.0, 6) * 2.0 - 1.0).abs();
                    let inland = smooth((0.95 - coast) / 0.85);
                    let hills = 26.0 + 38.0 * layered(q / 700.0, 4) + peak * ridge.powi(3) * inland;
                    height = height.max(bed + (hills - bed) * land);
                }
                Shape::Plateau { center, radius, height: level, blend } => {
                    let k = smooth(1.0 - (p.distance(center) - radius) / blend.max(1.0));
                    height += (level - height) * k;
                }
            }
        }
        for strip in &self.strips {
            let q = strip.local(x, z).abs();
            // Hills stay below a surface that rises away from the runway and its approaches.
            let level = DVec2::new(170.0, strip.half_length + 200.0);
            let away = (q - DVec2::new(420.0, level.y)).max(DVec2::ZERO);
            height = height.min(strip.center.y + away.y * 0.02 + away.x * 0.16);
            let outside = (q - level).max(DVec2::ZERO).length();
            height = strip.center.y + (height - strip.center.y) * smooth(outside / AIRFIELD_BLEND);
        }
        height
    }

    /// Height of the solid or water surface.
    pub fn surface(&self, x: f64, z: f64) -> f64 {
        self.ground(x, z).max(0.0)
    }

    pub fn normal(&self, x: f64, z: f64) -> DVec3 {
        const STEP: f64 = 1.5;
        let dx = self.surface(x + STEP, z) - self.surface(x - STEP, z);
        let dz = self.surface(x, z + STEP) - self.surface(x, z - STEP);
        DVec3::new(-dx, 2.0 * STEP, -dz).normalize()
    }

    /// Whether land blocks the straight line between two points.
    pub fn blocks(&self, a: DVec3, b: DVec3) -> bool {
        let steps = (a.distance(b) / 250.0).ceil().clamp(1.0, 400.0) as usize;
        (1..steps).any(|i| {
            let p = a.lerp(b, i as f64 / steps as f64);
            p.y < 2500.0 && self.ground(p.x, p.z) > p.y
        })
    }
}
