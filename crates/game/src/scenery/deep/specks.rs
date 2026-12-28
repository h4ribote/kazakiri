//! Specks that float in the water. They hardly move, so that they show how fast the viewer does.

use super::Deep;
use crate::place::{Anchor, Screen, Viewpoint};
use crate::session::Session;
use bevy::asset::RenderAssetUsages;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;
use kazakiri_sim::glam::DVec3;
use kazakiri_terrain::noise::Dice;

/// Side in metres of a cube of water that repeats in every direction, and the specks in it.
const SIDE: f64 = 36.0;
const COUNT: usize = 800;
/// Smallest and largest radius of a speck in metres.
const SIZES: [f32; 2] = [0.015, 0.05];
/// Slow movement of the water with everything in it, in metres per second.
const DRIFT: DVec3 = DVec3::new(0.12, -0.05, 0.07);

/// Cube with specks, given by its place among the eight around the viewer.
#[derive(Component)]
pub struct Specks(DVec3);

/// Corner of a cube, so that the viewer stays at least half a side away from where the cubes end.
fn corner(which: DVec3, view: DVec3, time: f64) -> DVec3 {
    let drift = DRIFT * time;
    (((view - drift) / SIDE - 1.0).round() + which) * SIDE + drift
}

/// Shows the specks around a viewer under water, and takes them away above.
pub fn float(mut commands: Commands, view: Res<Viewpoint>, session: Res<Session>, deep: Res<Deep>, mut meshes: ResMut<Assets<Mesh>>, mut shown: Query<(Entity, &Specks, &mut Anchor)>) {
    if view.0.y >= 0.0 {
        shown.iter().for_each(|(specks, ..)| commands.entity(specks).despawn());
        return;
    }
    let time = session.time();
    if shown.is_empty() {
        let mesh = meshes.add(mesh());
        for n in 0..8 {
            let which = DVec3::new((n & 1) as f64, (n >> 1 & 1) as f64, (n >> 2) as f64);
            commands.spawn((Specks(which), Mesh3d(mesh.clone()), MeshMaterial3d(deep.specks.clone()), Anchor(corner(which, view.0, time)), Transform::default(), NotShadowCaster, NotShadowReceiver, DespawnOnExit(Screen::Mission)));
        }
    }
    shown.iter_mut().for_each(|(_, specks, mut anchor)| anchor.0 = corner(specks.0, view.0, time));
}

/// Small triangles at random places in a cube, turned in every direction.
fn mesh() -> Mesh {
    let mut dice = Dice::new(23);
    let mut points: Vec<[f32; 3]> = vec![];
    for _ in 0..COUNT {
        let mut within = |low: f32, high: f32| Vec3::new(dice.between(low, high), dice.between(low, high), dice.between(low, high));
        let (middle, a, b) = (within(0.0, SIDE as f32), within(-1.0, 1.0).normalize_or(Vec3::X), within(-1.0, 1.0).normalize_or(Vec3::Y));
        // Most specks are small.
        let size = SIZES[0] + (SIZES[1] - SIZES[0]) * dice.roll().powi(3);
        points.extend([middle + a * size, middle + b * size, middle - (a + b) * size].map(|p| p.to_array()));
    }
    let normals = vec![[0.0, 1.0, 0.0]; points.len()];
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD).with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, points).with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specks_surround_the_viewer_and_stay_in_place() {
        for (view, time) in [(DVec3::new(-31_234.5, -17.0, 812.25), 0.0), (DVec3::new(17.9, -203.0, -18.1), 5000.0)] {
            let corners = (0..8).map(|n| corner(DVec3::new((n & 1) as f64, (n >> 1 & 1) as f64, (n >> 2) as f64), view, time)).collect::<Vec<_>>();
            let low = corners.iter().copied().reduce(DVec3::min).unwrap();
            let high = corners.iter().copied().reduce(DVec3::max).unwrap() + SIDE;
            assert!((view - low).min_element() >= SIDE / 2.0 - 1e-6 && (high - view).min_element() >= SIDE / 2.0 - 1e-6, "{low} to {high} around {view}");
            // The next cube continues the pattern, so that a jump by a whole side cannot be seen.
            let moved = corner(DVec3::ZERO, view + DVec3::X * 7.0 * SIDE, time) - corner(DVec3::ZERO, view, time);
            assert!(moved.distance(DVec3::X * 7.0 * SIDE) < 1e-6);
        }
    }
}
