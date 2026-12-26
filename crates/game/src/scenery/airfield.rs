//! Runways with their markings and lights, taxiways and aprons.

use super::facets::{Facets, Rgb, linear, matte};
use crate::place::{Anchor, Screen};
use crate::session::Session;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use kazakiri_data::Color as Written;
use kazakiri_terrain::Strip;

/// Distance of the taxiway from the runway edge, its width, and the depth of the apron beside it.
const TAXIWAY: f32 = 51.0;
const TAXI_WIDTH: f32 = 30.0;
const APRON: f32 = 60.0;

const ASPHALT: Written = Written::hex(0x3a3c3e);
const CONCRETE: Written = Written::hex(0x686a68);
const WHITE: Written = Written::hex(0xd2d2c8);
const YELLOW: Written = Written::hex(0xc8a03c);
const LAMP: Written = Written::hex(0xebdc96);

/// Level rectangles on an airfield, with X to the right of the runway and Z against the takeoff direction.
#[derive(Default)]
struct Slabs(Facets);

impl Slabs {
    fn add(&mut self, x: [f32; 2], z: [f32; 2], height: f32, color: Rgb) {
        let corner = |i: usize, k: usize| Vec3::new(x[i], height, z[k]);
        self.0.quad([corner(0, 0), corner(0, 1), corner(1, 1), corner(1, 0)], color);
    }
}

pub fn spawn(mut commands: Commands, session: Res<Session>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    // The bias lets the thin layers win over the ground and over each other at any distance.
    let mut flat = |depth_bias: f32| materials.add(StandardMaterial { perceptual_roughness: 0.95, reflectance: 0.15, depth_bias, ..default() });
    let (paving, paint) = (flat(400.0), flat(800.0));
    let solid = matte(&mut materials);
    for strip in &session.world.terrain.strips {
        let turn = Transform::from_rotation(strip.attitude().as_quat());
        for (mesh, material) in [(pavement(strip), &paving), (markings(strip), &paint), (lights(strip), &solid)] {
            commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(material.clone()), Anchor(strip.center), NotShadowCaster, turn, DespawnOnExit(Screen::Mission)));
        }
    }
}

/// Middle and half length of the apron along the runway.
fn apron(length: f32) -> (f32, f32) {
    (length * 0.27, (length * 0.4).min(170.0))
}

fn pavement(strip: &Strip) -> Mesh {
    let (length, width) = (strip.half_length as f32, strip.half_width as f32);
    let (asphalt, concrete) = (linear(ASPHALT), linear(CONCRETE));
    let mut slabs = Slabs::default();
    slabs.add([-width, width], [-length, length], 0.02, asphalt);
    let (inner, outer) = (width + TAXIWAY, width + TAXIWAY + TAXI_WIDTH);
    slabs.add([inner, outer], [-length, length], 0.02, concrete);
    for z in connections(length) {
        slabs.add([width, inner], [z - TAXI_WIDTH / 2.0, z + TAXI_WIDTH / 2.0], 0.02, concrete);
    }
    let (middle, half) = apron(length);
    slabs.add([outer, outer + APRON], [middle - half, middle + half], 0.02, concrete);
    slabs.0.mesh()
}

/// Places along the runway where taxiways lead to it.
fn connections(length: f32) -> impl Iterator<Item = f32> {
    let count = (length / 500.0).ceil() as i32;
    let end = length - TAXI_WIDTH / 2.0;
    (0..=count).map(move |i| end * (2.0 * i as f32 / count as f32 - 1.0))
}

fn markings(strip: &Strip) -> Mesh {
    let (length, width) = (strip.half_length as f32, strip.half_width as f32);
    let (white, yellow) = (linear(WHITE), linear(YELLOW));
    let mut slabs = Slabs::default();
    // The broken center line fits between the threshold markings.
    let room = 2.0 * (length - 72.0);
    let count = (room / 57.0) as i32;
    let pitch = room / count as f32;
    for i in 0..count {
        let z = -length + 72.0 + (i as f32 + 0.5) * pitch;
        slabs.add([-0.45, 0.45], [z - 15.0, z + 15.0], 0.05, white);
    }
    for end in [-1.0, 1.0] {
        let mut across = |x: [f32; 2], from: f32, to: f32| {
            let z = [end * (length - from), end * (length - to)];
            slabs.add(x, [z[0].min(z[1]), z[0].max(z[1])], 0.05, white);
        };
        let aim = (length * 0.3).min(330.0);
        for side in [-1.0, 1.0] {
            let bar = |x: f32, half: f32| [side * x - half, side * x + half];
            for n in 0..((width - 4.5) / 3.2) as i32 {
                across(bar(3.0 + n as f32 * 3.2, 0.9), 12.0, 42.0);
            }
            across(bar(width * 0.4, width * 0.12), aim, aim + 50.0);
        }
    }
    for side in [-1.0, 1.0] {
        let x = side * (width - 1.5);
        slabs.add([x - 0.45, x + 0.45], [-length, length], 0.05, white);
    }
    let taxi = width + TAXIWAY + TAXI_WIDTH / 2.0;
    slabs.add([taxi - 0.2, taxi + 0.2], [-length + TAXI_WIDTH / 2.0, length - TAXI_WIDTH / 2.0], 0.05, yellow);
    for z in connections(length) {
        slabs.add([width, taxi], [z - 0.2, z + 0.2], 0.05, yellow);
    }
    slabs.0.mesh()
}

fn lights(strip: &Strip) -> Mesh {
    let (length, width) = (strip.half_length as f32, strip.half_width as f32);
    let mut lamps = Facets::default();
    let count = (length * 2.0 / 100.0).round() as i32;
    for i in 0..=count {
        let z = length * (2.0 * i as f32 / count as f32 - 1.0);
        for side in [-1.0, 1.0] {
            lamps.cuboid(Vec3::new(side * (width + 2.5), 0.3, z), Vec3::splat(0.3), linear(LAMP));
        }
    }
    lamps.mesh()
}
