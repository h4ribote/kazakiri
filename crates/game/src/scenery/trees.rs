//! Shapes of plants, computed from their definitions in four steps of detail, and tufts of grass.

use super::facets::{Facets, Rgb, linear, mix, normal, scaled};
use bevy::prelude::*;
use kazakiri_data::Plant;
use kazakiri_data::plant::Form;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_terrain::noise::Dice;
use kazakiri_terrain::{Fall, Terrain, Tree};
use std::f32::consts::TAU;

/// Depth of the roots below the ground, from which the height of a tree counts.
const ROOTS: f64 = 0.5;
/// Width of the crown relative to its height from which a tree with a round crown spreads several boughs instead of a single head.
const SPREADING: f32 = 0.9;
/// Brightness of the lower side of a crown, which also receives no light from the sun.
const BELOW: f32 = 0.82;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Detail {
    /// Crowns of several parts, with 15 to 40 triangles.
    Near,
    /// About 10 triangles with nearly the same outline.
    Middle,
    /// Up to 8 triangles, or 13 with a trunk below a crown that stands high above the ground.
    Far,
    /// Up to 6 triangles.
    Distant,
}

/// Coordinates of a plant in the mesh: across the trunk, along it to the top, and across both.
pub struct Pose {
    foot: Vec3,
    axes: Mat3,
}

impl Pose {
    pub fn standing(tree: &Tree, trunk: bool, corner: DVec2) -> Pose {
        // Plants without a trunk show their whole height above the ground, except for a small part that hides uneven ground.
        let depth = if trunk { ROOTS } else { tree.height * 0.06 };
        Pose { foot: local(tree.foot - DVec3::Y * depth, corner), axes: Mat3::from_rotation_y(-tree.heading as f32) }
    }

    /// Pose on the ground in the direction of the fall. The weight presses the branches flat.
    pub fn fallen(terrain: &Terrain, fall: &Fall, corner: DVec2) -> Pose {
        let (foot, along) = (fall.tree.foot, DVec3::new(fall.heading.sin(), 0.0, -fall.heading.cos()));
        let top = foot + along * fall.tree.height;
        let on_ground = |p: DVec3| p.with_y(terrain.ground(p.x, p.z) + 0.02 * fall.tree.height);
        let up = (on_ground(top) - on_ground(foot)).normalize().as_vec3();
        let side = up.cross(Vec3::Y).normalize();
        Pose { foot: local(on_ground(foot), corner), axes: Mat3::from_cols(side * 0.8, up, side.cross(up) * 0.45) }
    }

    fn at(&self, p: Vec3) -> Vec3 {
        self.foot + self.axes * p
    }
}

/// World position in the mesh of a square with the given corner.
pub fn local(p: DVec3, corner: DVec2) -> Vec3 {
    (p - DVec3::new(corner.x, 0.0, corner.y)).as_vec3()
}

/// Kind of plant with everything that decides how it looks.
pub struct Kind {
    form: Form,
    /// Half of the width of the crown as a share of the height.
    radius: f32,
    crown: f32,
    /// Radius of the trunk in metres, or 0 without one.
    trunk: f32,
    leaves: [Rgb; 2],
    bark: Rgb,
}

impl Kind {
    pub fn new(plant: &Plant) -> Kind {
        Kind { form: plant.form, radius: plant.width as f32 / 2.0, crown: plant.crown as f32, trunk: plant.trunk.map_or(0.0, |t| *t as f32 / 2.0), leaves: plant.leaves.map(linear), bark: linear(plant.bark) }
    }

    pub fn has_trunk(&self) -> bool {
        self.trunk > 0.0
    }

    /// Whether neighbours touch each other along a row, so that a single plant can only become longer.
    pub fn is_row(&self) -> bool {
        self.form == Form::Trellis
    }

    /// Adds a plant. A crown that is `wide` times as wide stands for others that are left out.
    pub fn draw(&self, f: &mut Facets, pose: &Pose, tree: &Tree, wide: f32, detail: Detail) {
        let mut dice = Dice::at((tree.foot.x * 8.0) as i64, (tree.foot.z * 8.0) as i64, 7);
        let size = tree.height as f32;
        // The brightness follows the tone, and the hue changes a little on its own.
        let warm = dice.between(-0.09, 0.09);
        let leaves = mix(self.leaves[0], self.leaves[1], tree.tone);
        let leaves = [leaves[0] * (1.0 + warm), leaves[1], leaves[2] * (1.0 - warm)];
        let turn = dice.between(0.0, TAU);
        let mut p = Pen { f, pose, dice, turn, size, radius: size * self.radius * wide, soft: if detail >= Detail::Far { 0.55 } else { 0.0 } };
        match detail {
            Detail::Near => self.near(&mut p, leaves),
            Detail::Middle => self.middle(&mut p, leaves),
            // Crowns whose lower and inner sides are not drawn any more look as dark as with them.
            Detail::Far => self.far(&mut p, scaled(leaves, 0.86), false),
            Detail::Distant => self.far(&mut p, scaled(leaves, 0.74), true),
        }
    }

    fn near(&self, p: &mut Pen, leaves: Rgb) {
        let (crown, rest) = (self.crown, 1.0 - self.crown);
        // Height as a share of the crown.
        let up = |k: f32| crown + rest * k;
        let dark = scaled(leaves, BELOW);
        match self.form {
            Form::Cone => {
                for (base, top, radius, shade) in [(0.0, 0.52, 1.0, 0.92), (0.27, 0.78, 0.74, 1.0), (0.54, 1.0, 0.47, 1.1)] {
                    let rim: [Vec3; 5] = p.ring(radius, up(base), base * 3.0, 0.12, 0.03);
                    let tip = Vec3::Y * p.size * up(top);
                    p.cap(&rim, tip, scaled(leaves, shade));
                    p.floor(&rim, Vec3::Y * p.size * up(base + 0.1), dark);
                }
                self.stem(p, up(0.3), 1.0);
            }
            Form::Spindle => {
                let rings: [[Vec3; 5]; 3] = [(0.62, 0.13), (1.0, 0.36), (0.66, 0.7)].map(|(r, h)| p.ring(r, up(h), 0.0, 0.12, 0.02));
                p.floor(&rings[0], Vec3::Y * p.size * crown, dark);
                p.band(&rings[0], &rings[1], scaled(leaves, 0.88));
                p.band(&rings[1], &rings[2], leaves);
                p.cap(&rings[2], Vec3::Y * p.size, scaled(leaves, 1.1));
                self.stem(p, up(0.1), 1.0);
            }
            Form::Column => {
                let rings: [[Vec3; 5]; 3] = [(0.6, 0.06), (1.0, 0.3), (0.74, 0.8)].map(|(r, h)| p.ring(r, up(h), h * 0.9, 0.2, 0.05));
                let off = p.ring::<1>(0.28, 1.0, 0.0, 0.3, 0.0)[0];
                p.floor(&rings[0], Vec3::Y * p.size * crown, dark);
                p.band(&rings[0], &rings[1], scaled(leaves, 0.86));
                p.band(&rings[1], &rings[2], leaves);
                p.cap(&rings[2], off, scaled(leaves, 1.12));
                self.stem(p, up(0.12), 1.0);
            }
            Form::Umbrella => {
                let rim: [Vec3; 6] = p.ring(1.0, up(0.34), 0.0, 0.14, 0.03);
                let upper: [Vec3; 6] = p.ring(0.6, up(0.84), 0.4, 0.12, 0.03);
                p.floor(&rim, Vec3::Y * p.size * up(0.12), dark);
                p.band(&rim, &upper, leaves);
                p.cap(&upper, Vec3::Y * p.size, scaled(leaves, 1.12));
                self.stem(p, up(0.2), 0.9);
                // Branches spread below the crown.
                for angle in [0.6, 3.4] {
                    let foot: [Vec3; 3] = p.stem_ring(self.trunk * 0.5, self.crown * 0.72);
                    p.cap(&foot, p.point(angle, 0.55, up(0.28)), self.bark);
                }
            }
            Form::Ball if self.trunk == 0.0 => {
                let rings: [[Vec3; 5]; 3] = [(0.78, 0.0), (1.0, 0.42), (0.6, 0.82)].map(|(r, h)| p.ring(r, h, h, 0.16, 0.05));
                p.band(&rings[0], &rings[1], scaled(leaves, 0.85));
                p.band(&rings[1], &rings[2], leaves);
                p.cap(&rings[2], Vec3::Y * p.size, scaled(leaves, 1.12));
            }
            Form::Ball if self.radius * 2.0 > SPREADING => {
                // A broad round head and a lower bough on a short forked trunk.
                let (head, bough) = (p.point(0.0, 0.2, 0.0), p.point(TAU / 2.0, 0.5, 0.0));
                let rings: [[Vec3; 6]; 2] = [(0.8, 0.36), (0.52, 0.82)].map(|(r, h)| p.ring(r, up(h), h, 0.16, 0.05).map(|q| q + head));
                p.floor(&rings[0], head + Vec3::Y * p.size * up(0.06), dark);
                p.band(&rings[0], &rings[1], leaves);
                p.cap(&rings[1], head + Vec3::Y * p.size, scaled(leaves, 1.12));
                p.lump::<4>(bough, 0.5, [up(0.0), up(0.3), up(0.7)], scaled(leaves, 0.92));
                for (branch, height) in [(head * 1.6, 0.3), (bough, 0.25)] {
                    let foot: [Vec3; 3] = p.stem_ring(self.trunk * 0.85, 0.0);
                    p.cap(&foot, branch + Vec3::Y * p.size * up(height), self.bark);
                }
            }
            Form::Ball => {
                // A head with one bough at its side.
                let rings: [[Vec3; 5]; 2] = [(0.96, 0.32), (0.72, 0.76)].map(|(r, h)| p.ring(r, up(h), h, 0.14, 0.05));
                p.floor(&rings[0], Vec3::Y * p.size * up(0.0), dark);
                p.band(&rings[0], &rings[1], leaves);
                p.cap(&rings[1], Vec3::Y * p.size, scaled(leaves, 1.12));
                let center = p.point(2.0, 0.6, 0.0);
                p.lump::<4>(center, 0.5, [up(0.03), up(0.24), up(0.62)], scaled(leaves, 0.92));
                self.stem(p, up(0.2), 1.0);
            }
            Form::Loose => {
                self.stem(p, 0.93, 1.0);
                for (i, (low, belt, top, r, away)) in [(0.02, 0.14, 0.4, 0.62, 0.38), (0.3, 0.42, 0.72, 0.72, 0.3), (0.62, 0.74, 1.0, 0.5, 0.1)].into_iter().enumerate() {
                    let center = p.point(i as f32 * 2.7, away, 0.0);
                    let rim: [Vec3; 4] = p.ring(r, up(belt), i as f32, 0.2, 0.05).map(|q| q + center);
                    let shade = 0.88 + 0.1 * i as f32;
                    p.floor(&rim, center + Vec3::Y * p.size * up(low), scaled(leaves, shade * BELOW));
                    p.roof(&rim, center, up(top), scaled(leaves, shade));
                }
            }
            Form::Thicket => {
                // Light falls through the loose leaves of low shrubs, so that their sides differ less.
                p.soft = 0.4;
                for (i, (away, r, top)) in [(0.24, 0.62, 1.0), (0.5, 0.52, 0.8), (0.56, 0.46, 0.64)].into_iter().enumerate() {
                    let center = p.point(i as f32 * 2.2, away, 0.0);
                    let [foot, upper]: [[Vec3; 5]; 2] = [(1.0, 0.12), (0.74, 0.72)].map(|(k, h)| p.ring(r * k, top * h, i as f32 + h, 0.16, 0.08).map(|q| q + center));
                    let shade = [1.04, 0.92, 0.98][i];
                    p.band(&foot, &upper, scaled(leaves, shade * 0.9));
                    p.cap(&upper, center + Vec3::Y * p.size * top, scaled(leaves, shade * 1.08));
                }
            }
            Form::Blades => self.blades(p, leaves, 12),
            Form::Trellis => {
                for post in [-0.98, 0.98] {
                    let foot: [Vec3; 3] = p.stem_ring(0.045, 0.0).map(|q| q + Vec3::Z * p.radius * post);
                    p.cap(&foot, Vec3::new(0.0, p.size * 0.97, p.radius * post), self.bark);
                }
                self.hedge(p, leaves, 2);
            }
            Form::Palm => {
                let lean = p.point(0.0, 0.16, 0.0);
                let [foot, middle]: [[Vec3; 3]; 2] = [(1.0, 0.0), (0.7, 0.5)].map(|(k, h)| p.stem_ring(self.trunk * k, h));
                let middle = middle.map(|q| q + lean * 0.35);
                let head = lean + Vec3::Y * p.size * 0.9;
                p.band(&foot, &middle, self.bark);
                p.cap(&middle, head + Vec3::Y * p.size * 0.03, self.bark);
                for i in 0..7 {
                    let angle = i as f32 * TAU / 7.0;
                    let rise = p.dice.between(0.0, 0.1);
                    let (elbow, tip) = (lean + p.point(angle, 0.55, 0.9 + rise), lean + p.point(angle + 0.1, 1.0, 0.72 + rise));
                    let across = p.point(angle + TAU / 4.0, 0.14, 0.0);
                    p.both([head, elbow + across, elbow - across], scaled(leaves, 1.08));
                    p.both([elbow + across, tip, elbow - across], leaves);
                }
            }
        }
    }

    fn middle(&self, p: &mut Pen, leaves: Rgb) {
        let (crown, rest) = (self.crown, 1.0 - self.crown);
        let up = |k: f32| crown + rest * k;
        let top = Vec3::Y * p.size;
        match self.form {
            Form::Cone => {
                for (base, tip, radius, shade) in [(0.0, 0.66, 0.96, 0.92), (0.36, 1.0, 0.64, 1.06)] {
                    let rim: [Vec3; 4] = p.ring(radius, up(base), base * 2.0, 0.1, 0.02);
                    p.cap(&rim, top * up(tip), scaled(leaves, shade));
                }
                self.stem(p, up(0.2), 1.0);
            }
            Form::Column => {
                let rings: [[Vec3; 4]; 2] = [(0.95, 0.12), (0.8, 0.78)].map(|(r, h)| p.ring(r, up(h), 0.0, 0.12, 0.04));
                p.band(&rings[0], &rings[1], scaled(leaves, 0.92));
                p.cap(&rings[1], top, scaled(leaves, 1.1));
            }
            Form::Loose => {
                self.stem(p, 0.8, 1.0);
                for (i, (low, belt, tip, r)) in [(0.0, 0.24, 0.62, 0.85), (0.46, 0.66, 1.0, 0.62)].into_iter().enumerate() {
                    let center = p.point(i as f32 * 2.5, 0.2, 0.0);
                    p.lump::<3>(center, r, [up(low), up(belt), up(tip)], scaled(leaves, 0.94 + 0.1 * i as f32));
                }
            }
            Form::Thicket => {
                for (i, (away, r, tip)) in [(0.25, 0.75, 1.0), (0.5, 0.55, 0.72)].into_iter().enumerate() {
                    let center = p.point(i as f32 * 2.2, away, 0.0);
                    let foot: [Vec3; 5] = p.ring(r, 0.1, 0.0, 0.15, 0.1).map(|q| q + center);
                    p.cap(&foot, center + top * tip, scaled(leaves, [1.0, 0.9][i]));
                }
            }
            Form::Blades => self.blades(p, leaves, 6),
            Form::Trellis => self.hedge(p, leaves, 1),
            Form::Palm | Form::Umbrella => {
                self.stem(p, up(0.2), 1.0);
                self.disc(p, leaves);
            }
            Form::Ball if self.trunk == 0.0 => {
                let rings: [[Vec3; 4]; 2] = [(0.92, 0.0), (0.82, 0.6)].map(|(r, h)| p.ring(r, h, h, 0.14, 0.05));
                p.band(&rings[0], &rings[1], scaled(leaves, 0.85));
                p.cap(&rings[1], top, scaled(leaves, 1.1));
            }
            Form::Ball => {
                let rim: [Vec3; 4] = p.ring(1.0, up(0.34), 0.0, 0.14, 0.05);
                p.floor(&rim, Vec3::Y * p.size * crown, scaled(leaves, BELOW));
                p.roof(&rim, Vec3::ZERO, 1.0, leaves);
                self.stem(p, up(0.15), 1.0);
            }
            Form::Spindle => {
                p.lump::<4>(Vec3::ZERO, 1.0, [up(0.0), up(0.32), 1.0], leaves);
                self.stem(p, up(0.15), 1.0);
            }
        }
    }

    fn far(&self, p: &mut Pen, leaves: Rgb, distant: bool) {
        let up = |k: f32| self.crown + (1.0 - self.crown) * k;
        let top = Vec3::Y * p.size;
        match self.form {
            Form::Umbrella | Form::Palm if !distant => {
                self.stem(p, up(0.2), 1.2);
                self.disc(p, leaves);
            }
            Form::Ball | Form::Thicket | Form::Loose | Form::Column if !distant => {
                let rim: [Vec3; 4] = p.ring(0.96, self.crown * 0.45, 0.0, 0.12, 0.0);
                p.roof(&rim, Vec3::ZERO, 1.0, leaves);
            }
            Form::Spindle if !distant => p.lump::<4>(Vec3::ZERO, 1.0, [self.crown * 0.8, up(0.32), 1.0], leaves),
            Form::Blades => self.blades(p, leaves, 3),
            Form::Trellis => {
                let half = Vec3::new(p.size * 0.24, 0.0, p.radius);
                let corner = |x: f32, z: f32| half * Vec3::new(x, 0.0, z);
                p.fan(&[corner(1.0, 1.0), corner(1.0, -1.0), top - Vec3::Z * p.radius, top + Vec3::Z * p.radius], leaves);
                p.fan(&[corner(-1.0, -1.0), corner(-1.0, 1.0), top + Vec3::Z * p.radius, top - Vec3::Z * p.radius], leaves);
            }
            _ => {
                let low = if self.form == Form::Cone { self.crown * 0.5 } else { up(0.12) };
                let rim: [Vec3; 4] = p.ring(0.95, low, 0.0, 0.1, 0.0);
                p.cap(&rim, top, leaves);
            }
        }
    }

    /// Trunk that tapers toward a height.
    fn stem(&self, p: &mut Pen, height: f32, thick: f32) {
        if self.trunk > 0.0 {
            // Broad trunks show that a tree is old, and thin ones do not vanish.
            let foot: [Vec3; 3] = p.stem_ring((self.trunk * thick).max(p.size * 0.012), 0.0);
            p.cap(&foot, Vec3::Y * p.size * (height.max(0.1) * 1.25).min(0.94), self.bark);
        }
    }

    /// Flat crown high above the ground.
    fn disc(&self, p: &mut Pen, leaves: Rgb) {
        let height = |k: f32| self.crown + (1.0 - self.crown) * k;
        let rim: [Vec3; 4] = p.ring(1.0, height(0.36), 0.0, 0.12, 0.02);
        p.floor(&rim, Vec3::Y * p.size * height(0.1), scaled(leaves, BELOW));
        p.roof(&rim, Vec3::ZERO, 1.0, leaves);
    }

    fn blades(&self, p: &mut Pen, leaves: Rgb, count: usize) {
        for i in 0..count {
            let angle = i as f32 * 2.4;
            let away = ((i as f32 + 0.5) / count as f32).sqrt();
            let foot = p.point(angle, away * 0.65, 0.0);
            let height = if i == 0 { 1.0 } else { p.dice.between(0.68, 0.97) };
            let tip = p.point(angle, away, height);
            let thick = p.radius * 0.95 / (count as f32).sqrt();
            let across = Vec3::new(-(angle * 1.7).sin(), 0.0, (angle * 1.7).cos()) * thick;
            let color = scaled(leaves, p.dice.between(0.8, 1.15));
            // The light falls on blades from above, so that they do not flicker as they face the sun or not.
            for t in [[tip, foot + across, foot - across], [tip, foot - across, foot + across]] {
                p.f.shaded(t.map(|q| p.pose.at(q)), Vec3::Y, [scaled(color, 1.12), scaled(color, 0.62), scaled(color, 0.62)]);
            }
        }
    }

    /// Wall of leaves along the row, whose upper edge is uneven.
    fn hedge(&self, p: &mut Pen, leaves: Rgb, parts: usize) {
        let (thick, low, half) = (p.size * 0.2, p.size * self.crown, p.radius);
        let along = |i: usize| half * (i as f32 / parts as f32 * 2.0 - 1.0);
        let tops: Vec<f32> = (0..=parts).map(|i| if i == parts / 2 { p.size } else { p.size * p.dice.between(0.84, 0.98) }).collect();
        for i in 0..parts {
            let (a, b) = (along(i), along(i + 1));
            let (high, higher) = (tops[i], tops[i + 1]);
            let q = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
            p.fan(&[q(thick, low, b), q(thick, low, a), q(thick * 0.6, high, a), q(thick * 0.6, higher, b)], leaves);
            p.fan(&[q(-thick, low, a), q(-thick, low, b), q(-thick * 0.6, higher, b), q(-thick * 0.6, high, a)], scaled(leaves, 0.94));
            p.fan(&[q(thick * 0.6, higher, b), q(thick * 0.6, high, a), q(-thick * 0.6, high, a), q(-thick * 0.6, higher, b)], scaled(leaves, 1.14));
        }
        for (z, side, top) in [(-half, 1.0, tops[0]), (half, -1.0, tops[parts])] {
            p.fan(&[Vec3::new(thick * side, low, z), Vec3::new(-thick * side, low, z), Vec3::new(-thick * 0.6 * side, top, z), Vec3::new(thick * 0.6 * side, top, z)], scaled(leaves, 0.8));
        }
    }
}

/// Draws the parts of one plant in its own coordinates.
struct Pen<'a> {
    f: &'a mut Facets,
    pose: &'a Pose,
    dice: Dice,
    turn: f32,
    /// Height, and half of the width of the crown.
    size: f32,
    radius: f32,
    /// How much the light falls from above on every face instead of by its direction, from 0 to 1.
    soft: f32,
}

impl Pen<'_> {
    fn point(&self, angle: f32, radius: f32, height: f32) -> Vec3 {
        let angle = angle + self.turn;
        Vec3::new(angle.cos() * self.radius * radius, height * self.size, angle.sin() * self.radius * radius)
    }

    /// Corners around the middle, moved outward and upward by chance by up to the given shares.
    fn ring<const N: usize>(&mut self, radius: f32, height: f32, twist: f32, uneven: f32, steps: f32) -> [Vec3; N] {
        std::array::from_fn(|i| {
            let (out, up) = (self.dice.between(1.0 - uneven, 1.0 + uneven * 0.5), self.dice.between(-steps, steps));
            self.point(twist + i as f32 * TAU / N as f32, radius * out, (height + up).max(0.0))
        })
    }

    /// Corners around the trunk with a radius in metres.
    fn stem_ring(&self, radius: f32, height: f32) -> [Vec3; 3] {
        std::array::from_fn(|i| {
            let angle = self.turn + i as f32 * TAU / 3.0;
            Vec3::new(angle.cos() * radius, height * self.size, angle.sin() * radius)
        })
    }

    fn face(&mut self, corners: [Vec3; 3], color: Rgb) {
        let t = corners.map(|p| self.pose.at(p));
        let shade = self.dice.between(0.94, 1.06);
        let normal = normal(t).lerp(Vec3::Y, self.soft).normalize_or(Vec3::Y);
        self.f.shaded(t, normal, [scaled(color, shade); 3]);
    }

    /// Triangle that is visible from both sides.
    fn both(&mut self, [a, b, c]: [Vec3; 3], color: Rgb) {
        self.face([a, b, c], color);
        self.face([a, c, b], scaled(color, 0.8));
    }

    /// Convex polygon with its corners counterclockwise.
    fn fan(&mut self, corners: &[Vec3], color: Rgb) {
        for i in 2..corners.len() {
            self.face([corners[0], corners[i - 1], corners[i]], color);
        }
    }

    fn cap(&mut self, ring: &[Vec3], top: Vec3, color: Rgb) {
        for i in 0..ring.len() {
            self.face([top, ring[(i + 1) % ring.len()], ring[i]], color);
        }
    }

    /// Blunt top above four corners around a center, which ends in a short edge instead of a point.
    fn roof(&mut self, ring: &[Vec3; 4], center: Vec3, height: f32, color: Rgb) {
        let [a, b] = [0, 2].map(|i| center.lerp((ring[i] + ring[i + 1]) / 2.0, 0.48).with_y(self.size * height));
        for t in [[a, ring[1], ring[0]], [b, ring[3], ring[2]]] {
            self.face(t, color);
        }
        for t in [[a, ring[2], ring[1]], [a, b, ring[2]], [b, ring[0], ring[3]], [b, a, ring[0]]] {
            self.face(t, scaled(color, 1.08));
        }
    }

    fn floor(&mut self, ring: &[Vec3], bottom: Vec3, color: Rgb) {
        for i in 0..ring.len() {
            self.face([bottom, ring[i], ring[(i + 1) % ring.len()]], color);
        }
    }

    fn band(&mut self, lower: &[Vec3], upper: &[Vec3], color: Rgb) {
        for i in 0..lower.len() {
            let k = (i + 1) % lower.len();
            self.face([upper[i], lower[k], lower[i]], color);
            self.face([upper[i], upper[k], lower[k]], color);
        }
    }

    /// Part of a crown with `N` sides, from its lowest point over its widest ring to its top.
    fn lump<const N: usize>(&mut self, center: Vec3, radius: f32, [low, belt, top]: [f32; 3], color: Rgb) {
        let ring: [Vec3; N] = self.ring(radius, belt, belt * 5.0, 0.12, 0.03).map(|q| q + center);
        self.floor(&ring, center + Vec3::Y * self.size * low, scaled(color, BELOW));
        self.cap(&ring, center + Vec3::Y * self.size * top, scaled(color, 1.06));
    }
}

/// Adds a low plant with five leaves that open upward around its middle. The light falls on them as on the ground.
pub fn fern(f: &mut Facets, foot: Vec3, ground: Vec3, size: f32, turn: f32, color: Rgb) {
    let point = |angle: f32, radius: f32, height: f32| foot + Vec3::new(angle.cos() * radius, height, angle.sin() * radius) * size;
    let middle = point(0.0, 0.0, 0.12);
    for i in 0..5 {
        let angle = turn + i as f32 * TAU / 5.0;
        let long = if i % 2 == 0 { 1.0 } else { 0.8 };
        let (side, tip) = (point(angle + 0.55, 0.55 * long, 0.42), point(angle, long, 0.5 * long));
        f.shaded([middle, side, tip], ground, [scaled(color, 0.6), scaled(color, 0.95), scaled(color, 1.15)]);
    }
}

/// Adds a tuft of three blades, which lean on each other and end at different heights. The light falls on them as on the ground, whose normal is given, so that they do not flicker in the distance.
pub fn tuft(f: &mut Facets, foot: Vec3, ground: Vec3, size: f32, turn: f32, color: Rgb) {
    let around = |i: usize| turn + i as f32 * TAU / 3.0;
    let ring = |angle: f32, radius: f32, height: f32| Vec3::new(angle.cos() * radius, height, angle.sin() * radius);
    for (i, height) in [1.0, 0.8, 0.6].into_iter().enumerate() {
        let tip = foot + ring(around(i) + TAU / 6.0, size * 0.18, size * height);
        let [left, right] = [i + 1, i].map(|i| foot + ring(around(i), size * 0.4, -0.05));
        f.shaded([tip, left, right], ground, [scaled(color, 1.1), scaled(color, 0.68), scaled(color, 0.68)]);
    }
}
