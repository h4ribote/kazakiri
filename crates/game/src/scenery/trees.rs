//! Trees, standing or fallen, and tufts of grass.

use super::facets::{Facets, Rgb, scaled};
use bevy::prelude::*;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_terrain::noise::Dice;
use kazakiri_terrain::{Fall, Terrain, Tree};
use std::f32::consts::{FRAC_PI_2, TAU};

/// Depth of the roots below the ground, from which the height of a tree counts.
const ROOTS: f64 = 0.5;

/// Coordinates of a tree in the mesh: across the trunk, along it to the top, and across both.
struct Pose {
    foot: Vec3,
    axes: Mat3,
}

impl Pose {
    fn standing(foot: Vec3) -> Pose {
        Pose { foot, axes: Mat3::IDENTITY }
    }

    /// Pose on the ground in the direction of the fall. The weight presses the branches flat.
    fn fallen(terrain: &Terrain, fall: &Fall, corner: DVec2) -> Pose {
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

fn local(p: DVec3, corner: DVec2) -> Vec3 {
    (p - DVec3::new(corner.x, 0.0, corner.y)).as_vec3()
}

/// Colors of a wood.
pub struct Wood {
    pub leaves: Rgb,
    pub bark: Rgb,
}

impl Wood {
    /// Adds a tree: a single cone in the distance, and near the camera a trunk with two layers of branches of nearly the same outline.
    pub fn tree(&self, f: &mut Facets, terrain: &Terrain, corner: DVec2, tree: &Tree, fall: Option<&Fall>, near: bool) {
        let pose = fall.map_or_else(|| Pose::standing(local(tree.foot - DVec3::Y * ROOTS, corner)), |fall| Pose::fallen(terrain, fall, corner));
        let size = tree.height as f32;
        let leaves = scaled(self.leaves, 0.6 + 0.8 * tree.tone);
        let turn = tree.tone * 1.5;
        if !near {
            let corners: [Vec3; 4] = std::array::from_fn(|i| ring(turn + i as f32 * FRAC_PI_2, size * 0.36, size * 0.12));
            return cone(f, &pose, Vec3::Y * size, &corners, leaves);
        }
        let mut dice = Dice::at(tree.foot.x as i64, tree.foot.z as i64, 7);
        for (base, top, radius, shade) in [(0.17, 0.74, 0.37, 0.94), (0.44, 1.0, 0.27, 1.06)] {
            let turn = turn + base * 3.0;
            let corners: [Vec3; 6] = std::array::from_fn(|i| ring(turn + i as f32 * TAU / 6.0, size * radius * dice.between(0.85, 1.1), size * (base + dice.between(-0.03, 0.03))));
            cone(f, &pose, Vec3::Y * size * top, &corners, scaled(leaves, shade));
            for i in 1..corners.len() - 1 {
                f.tri([corners[0], corners[i], corners[i + 1]].map(|c| pose.at(c)), scaled(leaves, 0.7));
            }
        }
        let trunk: [Vec3; 4] = std::array::from_fn(|i| ring(turn + i as f32 * FRAC_PI_2, size * 0.028, 0.0));
        cone(f, &pose, Vec3::Y * size * 0.7, &trunk, self.bark);
        f.quad([0, 1, 2, 3].map(|i| pose.at(trunk[i])), self.bark);
    }
}

/// Adds a tuft of three blades, which lean on each other and end at different heights. The light falls on them as on the ground, whose normal is given, so that they do not flicker in the distance.
pub fn tuft(f: &mut Facets, foot: Vec3, ground: Vec3, size: f32, turn: f32, color: Rgb) {
    let around = |i: usize| turn + i as f32 * TAU / 3.0;
    for (i, height) in [1.0, 0.8, 0.6].into_iter().enumerate() {
        let tip = foot + ring(around(i) + TAU / 6.0, size * 0.18, size * height);
        let [left, right] = [i + 1, i].map(|i| foot + ring(around(i), size * 0.4, -0.05));
        f.shaded([tip, left, right], ground, [scaled(color, 1.1), scaled(color, 0.68), scaled(color, 0.68)]);
    }
}

/// Point beside the trunk.
fn ring(angle: f32, radius: f32, height: f32) -> Vec3 {
    Vec3::new(angle.cos() * radius, height, angle.sin() * radius)
}

fn cone(f: &mut Facets, pose: &Pose, top: Vec3, corners: &[Vec3], color: Rgb) {
    for i in 0..corners.len() {
        f.tri([top, corners[(i + 1) % corners.len()], corners[i]].map(|p| pose.at(p)), color);
    }
}
