//! Runways with their markings and lights, taxiways and aprons.

use super::facets::{Facets, Rgb, linear, matte, scaled};
use super::paint::{Tile, widened};
use crate::place::{Anchor, Screen};
use crate::session::Session;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use kazakiri_data::Color as Written;
use kazakiri_sim::glam::DVec2;
use kazakiri_terrain::Strip;

/// Distance of the taxiway from the runway edge, its width, and the depth of the apron beside it.
const TAXIWAY: f64 = 51.0;
const TAXI_WIDTH: f64 = 30.0;
const APRON: f64 = 60.0;

const ASPHALT: Written = Written::hex(0x3a3c3e);
const CONCRETE: Written = Written::hex(0x686a68);
const WHITE: Written = Written::hex(0xd2d2c8);
const YELLOW: Written = Written::hex(0xc8a03c);
const LAMP: Written = Written::hex(0xebdc96);

/// Rectangles on an airfield, with X to the right of the runway and Z against the takeoff direction.
struct Slabs<'a> {
    strip: &'a Strip,
    tiles: Vec<Tile>,
}

impl Slabs<'_> {
    fn add(&mut self, x: [f64; 2], z: [f64; 2], color: Rgb, strength: f32) {
        let corner = |(right, back): (f64, f64)| {
            let p = self.strip.place(right, back);
            DVec2::new(p.x, p.z)
        };
        self.tiles.push(Tile::closed([(x[0], z[0]), (x[1], z[0]), (x[1], z[1]), (x[0], z[1])].map(corner).to_vec(), color, strength));
    }
}

pub fn spawn(mut commands: Commands, session: Res<Session>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let solid = matte(&mut materials);
    for strip in &session.world.terrain.strips {
        let turn = Transform::from_rotation(strip.attitude().as_quat());
        commands.spawn((Mesh3d(meshes.add(lights(strip))), MeshMaterial3d(solid.clone()), Anchor(strip.center), NotShadowCaster, turn, DespawnOnExit(Screen::Mission)));
    }
}

/// What is paved and painted, from the lowest to the topmost, where a pixel has the given size.
pub fn tiles(strip: &Strip, pixel: f64) -> Vec<Tile> {
    let mut slabs = Slabs { strip, tiles: vec![] };
    pavement(&mut slabs);
    markings(&mut slabs, pixel);
    slabs.tiles
}

/// Middle and half length of the apron along the runway.
fn apron(length: f64) -> (f64, f64) {
    (length * 0.27, (length * 0.4).min(170.0))
}

fn pavement(slabs: &mut Slabs) {
    let (length, width) = (slabs.strip.half_length, slabs.strip.half_width);
    let (asphalt, concrete) = (linear(ASPHALT), linear(CONCRETE));
    slabs.add([-width, width], [-length, length], asphalt, 1.0);
    let (inner, outer) = (width + TAXIWAY, width + TAXIWAY + TAXI_WIDTH);
    slabs.add([inner, outer], [-length, length], concrete, 1.0);
    for z in connections(length) {
        slabs.add([width, inner], [z - TAXI_WIDTH / 2.0, z + TAXI_WIDTH / 2.0], concrete, 1.0);
    }
    let (middle, half) = apron(length);
    slabs.add([outer, outer + APRON], [middle - half, middle + half], concrete, 1.0);
}

/// Whether a place lies on the runway, a taxiway or the apron.
pub fn is_paved(strip: &Strip, x: f64, z: f64) -> bool {
    let p = strip.local(x, z);
    let (length, inner) = (strip.half_length, strip.half_width + TAXIWAY);
    let outer = inner + TAXI_WIDTH;
    let (middle, half) = apron(length);
    let on_apron = (outer..outer + APRON).contains(&p.x) && (p.y - middle).abs() < half;
    let on_connection = (0.0..inner).contains(&p.x) && connections(length).any(|z| (p.y - z).abs() < TAXI_WIDTH / 2.0);
    p.y.abs() < length && (p.x.abs() < strip.half_width || (inner..outer).contains(&p.x) || on_apron || on_connection)
}

/// Places along the runway where taxiways lead to it.
fn connections(length: f64) -> impl Iterator<Item = f64> {
    let count = (length / 500.0).ceil() as i32;
    let end = length - TAXI_WIDTH / 2.0;
    (0..=count).map(move |i| end * (2.0 * i as f64 / count as f64 - 1.0))
}

fn markings(slabs: &mut Slabs, pixel: f64) {
    /// Width of the bars of a threshold and the distance between them.
    const BARS: [f64; 2] = [1.8, 3.2];
    let (length, width) = (slabs.strip.half_length, slabs.strip.half_width);
    let (white, yellow, rubber) = (linear(WHITE), linear(YELLOW), scaled(linear(ASPHALT), 0.5));
    let aim = (length * 0.3).min(330.0);
    let along = |end: f64, from: f64, to: f64| {
        let z = [end * (length - from), end * (length - to)];
        [z[0].min(z[1]), z[0].max(z[1])]
    };
    // Tires leave rubber where aircraft touch down.
    for (end, side) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
        for (reach, strength) in [([aim - 170.0, aim + 330.0], 0.35), ([aim - 60.0, aim + 190.0], 0.4)] {
            slabs.add([side * 2.2 - 1.6, side * 2.2 + 1.6], along(end, reach[0].max(60.0), reach[1].min(length)), rubber, strength);
        }
    }
    if let Some((line, strength)) = widened(0.9, pixel) {
        // The broken center line fits between the threshold markings.
        let room = 2.0 * (length - 72.0);
        let count = (room / 57.0) as i32;
        let pitch = room / count as f64;
        for i in 0..count {
            let z = -length + 72.0 + (i as f64 + 0.5) * pitch;
            slabs.add([-line / 2.0, line / 2.0], [z - 15.0, z + 15.0], white, strength);
        }
        for side in [-1.0, 1.0] {
            let x = side * (width - 1.05 - line / 2.0);
            slabs.add([x - line / 2.0, x + line / 2.0], [-length, length], white, strength);
        }
    }
    for (end, side) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
        let bars = ((width - 4.5) / BARS[1]) as i32;
        let place = |n: i32| 3.0 + n as f64 * BARS[1];
        let across = |from: f64, to: f64| if side < 0.0 { [-to, -from] } else { [from, to] };
        if BARS[0] > pixel {
            for n in 0..bars {
                slabs.add(across(place(n) - BARS[0] / 2.0, place(n) + BARS[0] / 2.0), along(end, 12.0, 42.0), white, 1.0);
            }
        } else if bars > 0 {
            // Bars that nobody can tell apart merge into a pale block.
            slabs.add(across(place(0) - BARS[1] / 2.0, place(bars - 1) + BARS[1] / 2.0), along(end, 12.0, 42.0), white, (BARS[0] / BARS[1]) as f32);
        }
        slabs.add(across(width * 0.28, width * 0.52), along(end, aim, aim + 50.0), white, 1.0);
    }
    if let Some((line, strength)) = widened(0.4, pixel) {
        let taxi = width + TAXIWAY + TAXI_WIDTH / 2.0;
        slabs.add([taxi - line / 2.0, taxi + line / 2.0], [-length + TAXI_WIDTH / 2.0, length - TAXI_WIDTH / 2.0], yellow, strength);
        for z in connections(length) {
            slabs.add([width, taxi], [z - line / 2.0, z + line / 2.0], yellow, strength);
        }
    }
}

/// Places of the lamps along both edges of a runway, to the right of its middle and against the takeoff direction.
pub fn lamps(strip: &Strip) -> impl Iterator<Item = [f64; 2]> {
    let (length, width) = (strip.half_length, strip.half_width);
    let count = (length * 2.0 / 100.0).round() as i32;
    (0..=count).map(move |i| length * (2.0 * i as f64 / count as f64 - 1.0)).flat_map(move |z| [-1.0, 1.0].map(|side| [side * (width + 2.5), z]))
}

fn lights(strip: &Strip) -> Mesh {
    let mut mesh = Facets::default();
    for [x, z] in lamps(strip) {
        mesh.cuboid(Vec3::new(x as f32, 0.3, z as f32), Vec3::splat(0.3), linear(LAMP));
    }
    mesh.mesh()
}
