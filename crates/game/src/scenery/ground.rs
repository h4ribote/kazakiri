//! Land: facets colored by height, slope and vegetation, trees, and the surf along the coast.

use super::Look;
use super::facets::{Facets, Rgb, linear, mix, normal, scaled};
use super::sheet::{Facet, Sheet, patch};
use super::tiles::{Builder, Square};
use super::trees::{Wood, tuft};
use bevy::prelude::*;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_terrain::noise::{Dice, layered, noise, smooth};
use kazakiri_terrain::{Felled, GROVE, Terrain, Tree};
use std::sync::Arc;

/// Tufts of grass per square kilometre near the camera.
const TUFTS: f64 = 45_000.0;
/// Height of the wet sand above the water.
const WET: f32 = 0.6;

/// Everything that decides how the land looks.
pub struct Land {
    terrain: Arc<Terrain>,
    beach: Rgb,
    low: Rgb,
    forest: Rgb,
    high: Rgb,
    cliff: Rgb,
    shallow: Rgb,
}

/// Corner of a polygon with its height above the upper end of the beach.
type Corner = (Vec3, f32);

/// Share of the trees that a level shows.
fn share(level: i32) -> f64 {
    match level {
        ..=1 => 1.0,
        2 => 0.4,
        3 => 0.12,
        _ => 0.0,
    }
}

/// Divides a convex polygon where the value of its corners passes through zero, into the part below and the part above.
fn cut(polygon: &[Corner], value: impl Fn(&Corner) -> f32) -> [Vec<Corner>; 2] {
    let mut parts = [vec![], vec![]];
    for (i, a) in polygon.iter().enumerate() {
        let b = &polygon[(i + 1) % polygon.len()];
        let (va, vb) = (value(a), value(b));
        parts[(va >= 0.0) as usize].push(*a);
        if (va >= 0.0) != (vb >= 0.0) {
            let k = va / (va - vb);
            let middle = (a.0.lerp(b.0, k), a.1 + (b.1 - a.1) * k);
            parts.iter_mut().for_each(|p| p.push(middle));
        }
    }
    parts
}

/// Steep strip that hangs from a border and is visible from the outside and from above. The square lies on the left of the border as seen from above.
fn skirt(a: Vec3, b: Vec3, step: f32) -> [[Vec3; 3]; 2] {
    let outward = (b - a).cross(Vec3::Y).normalize_or_zero();
    let down = (outward * 0.15 - Vec3::Y * 3.0) * step;
    [[a, b + down, b], [a, a + down, b + down]]
}

impl Land {
    pub fn new(terrain: Arc<Terrain>, look: &Look) -> Land {
        let g = &look.ground;
        Land { terrain, beach: linear(g.beach), low: linear(g.low), forest: linear(g.forest), high: linear(g.high), cliff: linear(g.cliff), shallow: linear(g.sea_shallow) }
    }

    /// Height of the upper end of the beach. Steep coasts have none.
    fn beach_top(&self, p: DVec2) -> f64 {
        (1.4 + 3.2 * noise(p / 170.0)) * smooth(1.6 - self.terrain.slope(p).length() / 0.25)
    }

    /// Color of dry land.
    fn soil(&self, p: DVec2, height: f64) -> Rgb {
        let (broad, fine) = (layered(p / 1500.0, 2) as f32, layered(p / 130.0, 2) as f32);
        let steep = self.terrain.slope(p).length() as f32;
        let meadow = mix(mix(self.low, self.beach, (0.45 - broad) * 1.1), self.forest, (broad - 0.5) * 0.9);
        let green = mix(meadow, self.forest, self.terrain.woods(p) as f32 * 0.85);
        let grown = mix(green, self.high, self.terrain.bareness(p, height) as f32);
        let rock = mix(self.cliff, self.high, (fine - 0.3) * 0.8);
        mix(grown, rock, (steep + (fine - 0.5) * 0.5 - 0.68) / 0.25)
    }

    /// Adds a triangle of land, divided into wet sand, dry sand and soil.
    fn facet(&self, f: &mut Facets, t: [Corner; 3], corner: DVec2, shade: f32) {
        if t.iter().all(|c| c.0.y < 0.0) {
            return;
        }
        let normal = normal(t.map(|c| c.0));
        let mut fan = |polygon: &[Corner], color: Rgb| {
            for i in 2..polygon.len() {
                f.shaded([polygon[0].0, polygon[i - 1].0, polygon[i].0], normal, [scaled(color, shade); 3]);
            }
        };
        let [sand, soil] = cut(&t, |c| c.1);
        if soil.len() > 2 {
            let middle = (t[0].0 + t[1].0 + t[2].0) / 3.0;
            fan(&soil, self.soil(corner + DVec2::new(middle.x as f64, middle.z as f64), middle.y as f64));
        }
        if sand.len() > 2 {
            let [wet, dry] = cut(&sand, |c| c.0.y - WET);
            fan(&wet, scaled(self.beach, 0.62));
            fan(&dry, self.beach);
        }
    }

    /// Adds two lines of foam where a triangle passes through the surface of the sea.
    fn surf(&self, f: &mut Facets, t: [Corner; 3], corner: DVec2, step: f32) {
        const FOAM: Rgb = [0.78, 0.86, 0.88];
        let sides = [(t[0].0, t[1].0), (t[1].0, t[2].0), (t[2].0, t[0].0)];
        let coast: Vec<Vec3> = sides.iter().filter(|(a, b)| (a.y >= 0.0) != (b.y >= 0.0)).map(|(a, b)| a.lerp(*b, a.y / (a.y - b.y))).collect();
        let [a, b] = coast[..] else { return };
        // Distant foam is wider, so that it stays visible.
        let scale = (step / 16.0).max(1.0).sqrt();
        // Four distances from the coast bound the two lines.
        let across = |p: Vec3| -> [Vec3; 4] {
            let q = corner + DVec2::new(p.x as f64, p.z as f64);
            let sea = -self.terrain.slope(q).normalize_or_zero().as_vec2() * scale;
            let (wide, far) = (noise(q / 45.0) as f32, 10.0 + 14.0 * noise(q / 80.0 + 9.0) as f32);
            [-1.5, 1.5 + 4.5 * wide, far, far + 3.5 * wide].map(|d| Vec3::new(p.x + sea.x * d, 0.12, p.z + sea.y * d))
        };
        let (mut a, mut b) = (across(a), across(b));
        if (b[0] - a[0]).cross(a[1] - a[0]).y < 0.0 {
            std::mem::swap(&mut a, &mut b);
        }
        for (i, color) in [(0, FOAM), (2, mix(self.shallow, FOAM, 0.55))] {
            f.shaded([a[i], b[i], b[i + 1]], Vec3::Y, [color; 3]);
            f.shaded([a[i], b[i + 1], a[i + 1]], Vec3::Y, [color; 3]);
        }
    }

    /// Adds the trees whose foot lies in the square. A grove covers several of the finest squares.
    fn trees(&self, f: &mut Facets, square: Square, felled: &Felled) {
        let (corner, side) = (square.corner(), square.side());
        let wood = Wood { leaves: self.forest, bark: scaled(self.cliff, 0.5) };
        let (low, high) = ((corner / GROVE).floor().as_ivec2(), ((corner + side) / GROVE).ceil().as_ivec2());
        for grove in (low.x..high.x).flat_map(|x| (low.y..high.y).map(move |z| [x, z])) {
            for tree in self.terrain.grove(grove, share(square.level)) {
                if Square::at(square.level, DVec2::new(tree.foot.x, tree.foot.z)) == square {
                    wood.tree(f, &self.terrain, corner, &tree, felled.get(tree.id), square.level == Square::FINEST);
                }
            }
        }
    }

    /// Adds grass where plants grow, which lets a driver see the speed and the shape of the ground.
    fn grass(&self, f: &mut Facets, square: Square) {
        let (corner, side) = (square.corner(), square.side());
        let mut dice = Dice::at(square.x as i64, square.z as i64, 30);
        for _ in 0..(TUFTS * (side / 1000.0).powi(2)) as usize {
            let p = DVec2::new(dice.roll() as f64, dice.roll() as f64) * side;
            let (size, turn, luck) = (dice.between(0.15, 0.55), dice.between(0.0, 6.0), dice.roll() as f64);
            let q = corner + p;
            let height = self.terrain.ground(q.x, q.y);
            // Tufts stand together in patches.
            let dense = smooth((noise(q / 23.0) - 0.2) / 0.5) * (1.0 - self.terrain.bareness(q, height));
            if luck >= dense || height < self.beach_top(q) + 0.3 || self.terrain.strips.iter().any(|s| s.outside(q.x, q.y) == 0.0) {
                continue;
            }
            let slope = self.terrain.slope(q).as_vec2();
            if slope.length() < 0.6 {
                let ground = Vec3::new(-slope.x, 1.0, -slope.y).normalize();
                tuft(f, Vec3::new(p.x as f32, height as f32, p.y as f32), ground, size, turn, self.soil(q, height));
            }
        }
    }
}

impl Builder for Land {
    fn mesh(&self, square: Square, felled: &Felled) -> Mesh {
        let mut f = Facets::default();
        let sheet = Sheet::new(&self.terrain, square);
        if sheet.points.iter().all(|p| p.y < 0.0) {
            return f.mesh();
        }
        let corner = square.corner();
        let local = |p: &DVec3| (*p - DVec3::new(corner.x, 0.0, corner.y)).as_vec3();
        let dry = |p: &DVec3| if (-60.0..12.0).contains(&p.y) { p.y - self.beach_top(DVec2::new(p.x, p.z)) } else { p.y };
        let points: Vec<Corner> = sheet.points.iter().map(|p| (local(p), dry(p) as f32)).collect();
        let step = patch(square) as f32;
        // The parts of a divided triangle differ less from each other than whole triangles, so that squares of both kinds look alike from afar.
        let mut dice = Dice::at(square.x as i64, square.z as i64, 20);
        let vary = if square.level < 0 { 0.035 } else { 0.0 };
        for Facet { corners, shade } in &sheet.facets {
            let t = corners.map(|n| points[n as usize]);
            self.facet(&mut f, t, corner, shade * dice.between(1.0 - vary, 1.0 + vary));
            self.surf(&mut f, t, corner, step);
        }
        // Skirts reach below the neighbours and hide the gaps between squares of different detail. They look like the facet that they hang from.
        for ([a, b], Facet { corners, shade }) in sheet.border() {
            let ((a, _), (b, _)) = (points[a as usize], points[b as usize]);
            if a.y.max(b.y) > 0.0 {
                let color = scaled(self.soil(corner + DVec2::new(a.x as f64, a.z as f64), a.y as f64), shade);
                let normal = normal(corners.map(|n| points[n as usize].0));
                for t in skirt(a, b, step) {
                    f.shaded(t, normal, [color; 3]);
                }
            }
        }
        if share(square.level) > 0.0 {
            self.trees(&mut f, square, felled);
        }
        if square.level == Square::FINEST {
            self.grass(&mut f, square);
        }
        f.mesh()
    }

    fn shows(&self, level: i32, tree: &Tree) -> bool {
        tree.rank < share(level)
    }

    fn height(&self, x: f64, z: f64) -> f64 {
        self.terrain.surface(x, z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;
    use kazakiri_data::Library;
    use kazakiri_data::map::{Environment, Ground};
    use std::path::Path;

    #[test]
    fn fallen_trees_lie_in_the_direction_of_their_fall() {
        let library = Library::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        let terrain = Arc::new(Terrain::new(&library.maps[&"std:archipelago".into()]).unwrap());
        let land = Land::new(terrain.clone(), &Look { environment: Environment::default(), ground: Ground::default() });
        // Trees that stand alone, so that nothing else rises above the ground around them.
        let alone = |t: &Tree| terrain.trees_near(t.foot.x, t.foot.z, t.height * 2.5).count() == 1;
        let trees: Vec<Tree> = terrain.trees_near(3246.0, 5013.0, 400.0).filter(alone).take(6).collect();
        assert_eq!(trees.len(), 6);
        for (n, tree) in trees.iter().enumerate() {
            let heading = n as f64;
            let mut felled = Felled::default();
            felled.fell(*tree, heading);
            let top = tree.foot + DVec3::new(heading.sin(), 0.0, -heading.cos()) * tree.height;
            for level in Square::FINEST..=1 {
                let square = Square::at(level, DVec2::new(tree.foot.x, tree.foot.z));
                let corner = square.corner();
                // Places in the mesh with their height above the ground.
                let points = |felled: &Felled| -> Vec<DVec3> {
                    let mesh = land.mesh(square, felled);
                    let Some(VertexAttributeValues::Float32x3(all)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!("the mesh has no positions") };
                    let world = |p: &[f32; 3]| DVec3::new(corner.x + p[0] as f64, p[1] as f64, corner.y + p[2] as f64);
                    all.iter().map(world).map(|p| p.with_y(p.y - terrain.ground(p.x, p.z))).collect()
                };
                let distance = |p: &DVec3, to: DVec3| (p.x - to.x).hypot(p.z - to.z);
                let highest = |points: &[DVec3]| points.iter().filter(|p| distance(p, tree.foot) < tree.height * 1.2).map(|p| p.y).fold(0.0, f64::max);
                let lies = |points: &[DVec3]| points.iter().any(|p| distance(p, top) < 0.3 && (0.1..0.5).contains(&p.y));
                let (standing, fallen) = (points(&Felled::default()), points(&felled));
                assert!((highest(&standing) - tree.height + 0.5).abs() < 0.1 && !lies(&standing), "level {level}: {:.1} m", highest(&standing));
                assert!(highest(&fallen) < tree.height * 0.3 && lies(&fallen), "level {level}: {:.1} m", highest(&fallen));
            }
        }
    }

    #[test]
    fn skirts_face_outward_and_up() {
        // Borders run with the square on their left, seen from above.
        for (a, b, outward) in [(Vec3::X, Vec3::ZERO, Vec3::NEG_Z), (Vec3::ZERO, Vec3::Z, Vec3::NEG_X), (Vec3::ZERO, Vec3::X, Vec3::Z), (Vec3::Z, Vec3::ZERO, Vec3::X)] {
            for t in skirt(a * 16.0, b * 16.0, 16.0) {
                let normal = (t[1] - t[0]).cross(t[2] - t[0]).normalize();
                assert!(normal.dot(outward) > 0.9 && normal.y > 0.0, "{normal:?} instead of {outward:?}");
            }
        }
    }

    #[test]
    fn cutting_keeps_the_area_and_separates_the_heights() {
        let area = |p: &[Corner]| (2..p.len()).map(|i| (p[i - 1].0 - p[0].0).cross(p[i].0 - p[0].0).y / 2.0).sum::<f32>();
        let t = [(Vec3::new(0.0, -2.0, 0.0), 0.0), (Vec3::new(1.0, 3.0, 9.0), 0.0), (Vec3::new(8.0, 1.0, 2.0), 0.0)];
        let [low, high] = cut(&t, |c| c.0.y);
        assert!(low.iter().all(|c| c.0.y < 1e-5) && high.iter().all(|c| c.0.y > -1e-5));
        assert!(area(&low) > 0.0 && area(&high) > 0.0 && (area(&low) + area(&high) - area(&t)).abs() < 1e-4);
        let [none, all] = cut(&t, |_| 1.0);
        assert!(none.is_empty() && all.len() == 3);
    }
}
