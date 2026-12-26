//! Terrain, sea, sky, clouds and airfields of the map.

use crate::place::{Anchor, Origin, Screen, Stage, Viewpoint, place_anchors};
use crate::session::{Session, begin};
use bevy::asset::RenderAssetUsages;
use bevy::light::{CascadeShadowConfigBuilder, DirectionalLightShadowMap, NotShadowCaster, NotShadowReceiver};
use bevy::mesh::PrimitiveTopology;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};
use kazakiri_sim::glam::{DVec2, DVec3 as SimVec};
use kazakiri_terrain::Terrain;
use kazakiri_terrain::noise::noise;
use std::sync::Arc;

pub const HORIZON: Color = Color::srgb(0.70, 0.79, 0.87);
/// Distance at which haze hides everything.
const VISIBILITY: f32 = 42_000.0;
const CHUNK: f64 = 2048.0;
/// Cell counts per chunk side with the distance up to which each is used.
const DETAIL: [(usize, f64); 4] = [(64, 3200.0), (32, 8500.0), (16, 19_000.0), (8, f64::MAX)];
/// Radius of the detailed sea in chunks.
const SEA_REACH: i32 = 5;

/// Follows the camera horizontally.
#[derive(Component)]
struct FollowsViewer;

#[derive(Component)]
struct SeaTile(i32, i32);

#[derive(Resource)]
struct Ground {
    terrain: Arc<Terrain>,
    material: Handle<StandardMaterial>,
    chunks: HashMap<(i32, i32), Chunk>,
}

struct Chunk {
    detail: Option<usize>,
    entity: Option<Entity>,
    /// Previous mesh, which stays for one more frame so that the ground never has a gap.
    leaving: Option<Entity>,
    task: Option<(usize, Task<Mesh>)>,
}

/// Number of terrain chunks that are still being generated.
#[derive(Resource, Default)]
pub struct Pending(pub usize);

/// Number of terrain chunks that have replaced another one so far.
#[derive(Resource, Default)]
pub struct Swaps(pub usize);

pub struct SceneryPlugin;

impl Plugin for SceneryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Pending>()
            .init_resource::<Swaps>()
            .insert_resource(ClearColor(HORIZON))
            .insert_resource(DirectionalLightShadowMap { size: 2048 })
            .insert_resource(GlobalAmbientLight { color: Color::srgb(0.78, 0.87, 1.0), brightness: 680.0, ..default() })
            .add_systems(OnEnter(Screen::Mission), (light, sky, sea, ground, airfield, clouds).after(begin).run_if(resource_exists::<Session>))
            .add_systems(OnExit(Screen::Mission), |mut commands: Commands| commands.remove_resource::<Ground>())
            .add_systems(Update, ((stream_ground, move_sea).before(place_anchors), follow_viewer).in_set(Stage::Place));
    }
}

pub fn haze() -> DistanceFog {
    DistanceFog { color: HORIZON, falloff: FogFalloff::from_visibility_squared(VISIBILITY), ..default() }
}

/// Triangle soup with flat normals and a color per triangle.
#[derive(Default)]
struct Facets {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
}

impl Facets {
    fn tri(&mut self, p: [Vec3; 3], color: [f32; 3]) {
        let normal = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or(Vec3::Y);
        self.shaded(p, normal, color);
    }

    fn shaded(&mut self, p: [Vec3; 3], normal: Vec3, color: [f32; 3]) {
        self.positions.extend(p.map(|v| v.to_array()));
        self.normals.extend([normal.to_array(); 3]);
        self.colors.extend([[color[0], color[1], color[2], 1.0]; 3]);
    }

    fn quad(&mut self, p: [Vec3; 4], color: [f32; 3]) {
        self.tri([p[0], p[1], p[2]], color);
        self.tri([p[0], p[2], p[3]], color);
    }

    fn cuboid(&mut self, center: Vec3, half: Vec3, color: [f32; 3]) {
        let c = |x: f32, y: f32, z: f32| center + half * Vec3::new(x, y, z);
        for (a, b) in [(Vec3::X, Vec3::Y), (Vec3::Y, Vec3::Z), (Vec3::Z, Vec3::X)] {
            for side in [-1.0, 1.0] {
                let n = a.cross(b) * side;
                let p = [-a * side - b, a * side - b, a * side + b, -a * side + b].map(|v| v + n);
                self.quad(p.map(|v| c(v.x, v.y, v.z)), color);
            }
        }
    }

    fn mesh(self) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
    }
}

fn rgb(r: u8, g: u8, b: u8) -> [f32; 3] {
    let c = Color::srgb_u8(r, g, b).to_linear();
    [c.red, c.green, c.blue]
}

fn mix(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k.clamp(0.0, 1.0))
}

/// Repeatable pseudo random numbers from 0 to 1.
struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut h = self.0;
        h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((h ^ (h >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }

    fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.roll()
    }
}

fn matte(materials: &mut Assets<StandardMaterial>) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial { perceptual_roughness: 0.95, reflectance: 0.15, ..default() })
}

fn light(mut commands: Commands) {
    commands.spawn((
        DespawnOnExit(Screen::Mission),
        DirectionalLight { illuminance: 3900.0, color: Color::srgb(1.0, 0.95, 0.86), shadow_maps_enabled: true, ..default() },
        CascadeShadowConfigBuilder { num_cascades: 2, minimum_distance: 0.1, first_cascade_far_bound: 28.0, maximum_distance: 260.0, ..default() }.build(),
        Transform::default().looking_to(Vec3::new(0.52, -0.72, 0.46), Vec3::Y),
    ));
}

fn sky(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let (bands, sides) = (14, 28);
    let point = |i: usize, k: usize| {
        let up = (i as f32 / bands as f32 * 1.12 - 0.12).clamp(-0.12, 1.0) * std::f32::consts::FRAC_PI_2;
        let turn = k as f32 / sides as f32 * std::f32::consts::TAU;
        Vec3::new(up.cos() * turn.cos(), up.sin(), up.cos() * turn.sin()) * 60_000.0
    };
    let c = HORIZON.to_linear();
    let (low, middle, high) = ([c.red, c.green, c.blue], rgb(118, 163, 205), rgb(38, 84, 146));
    let color = |p: Vec3| {
        let k = (p.y / 60_000.0).max(0.0);
        if k < 0.35 { mix(low, middle, (k / 0.35).powf(0.75)) } else { mix(middle, high, (k - 0.35) / 0.65) }
    };
    let (mut positions, mut normals, mut colors) = (vec![], vec![], vec![]);
    for (i, k) in (0..bands).flat_map(|i| (0..sides).map(move |k| (i, k))) {
        let (a, b, c, d) = (point(i, k), point(i, k + 1), point(i + 1, k + 1), point(i + 1, k));
        for p in [a, b, c, a, c, d] {
            positions.push(p.to_array());
            normals.push((-p.normalize()).to_array());
            let c = color(p);
            colors.push([c[0], c[1], c[2], 1.0]);
        }
    }
    let mesh = Facets { positions, normals, colors }.mesh();
    commands.spawn((
        DespawnOnExit(Screen::Mission),
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(materials.add(StandardMaterial { unlit: true, fog_enabled: false, cull_mode: None, ..default() })),
        FollowsViewer,
        NotShadowCaster,
        NotShadowReceiver,
        Transform::default(),
    ));
}

fn sea(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let water = materials.add(StandardMaterial { perceptual_roughness: 0.5, reflectance: 0.28, ..default() });
    let (deep, bright, foam) = (rgb(28, 82, 122), rgb(44, 108, 146), rgb(215, 230, 235));
    let cells = 20;
    let size = CHUNK as f32 / cells as f32;
    let tiles: Vec<Handle<Mesh>> = (0..3)
        .map(|seed| {
            let mut dice = Dice(1000 + seed);
            let mut f = Facets::default();
            // Waves only tilt the shading, so that tiles fit together and the surface stays at sea level.
            for (i, k) in (0..cells).flat_map(|i| (0..cells).map(move |k| (i, k))) {
                let at = |i: usize, k: usize| Vec3::new(i as f32 * size, 0.0, k as f32 * size);
                let (a, b, c, d) = (at(i, k), at(i, k + 1), at(i + 1, k + 1), at(i + 1, k));
                for p in [[a, b, c], [a, c, d]] {
                    let tilt = Vec3::new(dice.between(-0.09, 0.09), 1.0, dice.between(-0.09, 0.09)).normalize();
                    f.shaded(p, tilt, mix(deep, bright, dice.roll()));
                }
            }
            for _ in 0..170 {
                let (p, long, wide, turn) = (Vec3::new(dice.roll() * CHUNK as f32, 0.25, dice.roll() * CHUNK as f32), dice.between(5.0, 17.0), dice.between(0.8, 2.2), dice.between(-0.5, 0.5));
                let along = Vec3::new(turn.cos(), 0.0, turn.sin()) * long;
                f.shaded([p - along, p + Vec3::Z * wide, p + along], Vec3::Y, foam);
            }
            meshes.add(f.mesh())
        })
        .collect();
    for (x, z) in (-SEA_REACH..=SEA_REACH).flat_map(|x| (-SEA_REACH..=SEA_REACH).map(move |z| (x, z))) {
        let pick = (x * 7 + z * 13).rem_euclid(3) as usize;
        commands.spawn((Mesh3d(tiles[pick].clone()), MeshMaterial3d(water.clone()), SeaTile(x, z), Anchor(SimVec::ZERO), NotShadowCaster, Transform::default(), DespawnOnExit(Screen::Mission)));
    }
    // The open sea beyond the tiles lies a little lower and is hidden by them nearby.
    let mut far = Facets::default();
    let (inner, outer) = ((SEA_REACH as f32 - 1.0) * CHUNK as f32, 90_000.0);
    let color = mix(deep, bright, 0.5);
    let ring = |r: f32, k: usize| Vec3::new([1.0, 1.0, -1.0, -1.0][k % 4] * r, -4.0, [-1.0, 1.0, 1.0, -1.0][k % 4] * r);
    for k in 0..4 {
        far.quad([ring(inner, k), ring(inner, k + 1), ring(outer, k + 1), ring(outer, k)], color);
    }
    commands.spawn((Mesh3d(meshes.add(far.mesh())), MeshMaterial3d(water), FollowsViewer, NotShadowCaster, NotShadowReceiver, Transform::default(), DespawnOnExit(Screen::Mission)));
}

fn ground(mut commands: Commands, session: Res<Session>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let terrain = session.world.terrain.clone();
    let mut chunks = HashMap::default();
    let reach = (terrain.half_size / CHUNK).ceil() as i32;
    for (x, z) in (-reach..reach).flat_map(|x| (-reach..reach).map(move |z| (x, z))) {
        let corner = DVec2::new(x as f64, z as f64) * CHUNK;
        let dry = (0..=16).flat_map(|i| (0..=16).map(move |k| (i, k))).any(|(i, k)| terrain.ground(corner.x + i as f64 * CHUNK / 16.0, corner.y + k as f64 * CHUNK / 16.0) > -6.0);
        if dry {
            chunks.insert((x, z), Chunk { detail: None, entity: None, leaving: None, task: None });
        }
    }
    commands.insert_resource(Ground { terrain, material: matte(&mut materials), chunks });
}

fn soil(height: f64, steep: f32, tint: f32) -> [f32; 3] {
    let (sand, grass, forest, rock, bare) = (rgb(196, 182, 140), rgb(98, 122, 66), rgb(62, 88, 52), rgb(118, 110, 100), rgb(142, 136, 126));
    let h = height as f32;
    let green = mix(grass, forest, tint * 1.3 - 0.15);
    let mut c = mix(sand, green, (h - 3.0) / 5.0);
    c = mix(c, bare, (h - 520.0) / 260.0);
    c = mix(c, rock, (steep - 0.45) / 0.25);
    let shade = 0.92 + 0.16 * tint;
    c.map(|v| v * shade)
}

fn terrain_mesh(terrain: &Terrain, x: i32, z: i32, cells: usize) -> Mesh {
    let corner = DVec2::new(x as f64, z as f64) * CHUNK;
    let step = CHUNK / cells as f64;
    let row = cells + 1;
    let heights: Vec<f64> = (0..row * row).map(|n| terrain.ground(corner.x + (n % row) as f64 * step, corner.y + (n / row) as f64 * step)).collect();
    let at = |i: usize, k: usize| Vec3::new((i as f64 * step) as f32, heights[k * row + i] as f32, (k as f64 * step) as f32);
    let mut f = Facets::default();
    let mut dice = Dice(((x as i64 * 73_856_093) ^ (z as i64 * 19_349_663)) as u64);
    for (i, k) in (0..cells).flat_map(|i| (0..cells).map(move |k| (i, k))) {
        let (a, b, c, d) = (at(i, k), at(i, k + 1), at(i + 1, k + 1), at(i + 1, k));
        for p in [[a, b, c], [a, c, d]] {
            let middle = (p[0] + p[1] + p[2]) / 3.0;
            if p.iter().all(|v| v.y < -8.0) {
                continue;
            }
            let steep = 1.0 - (p[1] - p[0]).cross(p[2] - p[0]).normalize().y;
            let patch = noise((corner + DVec2::new(middle.x as f64, middle.z as f64)) / 420.0) as f32;
            f.tri(p, soil(middle.y as f64, steep * 2.2, patch * 0.7 + dice.roll() * 0.3));
        }
    }
    // Skirts hide the gaps between chunks of different detail.
    let drop = Vec3::Y * step as f32 * 0.6;
    for n in 0..cells {
        for (a, b) in [(at(n + 1, 0), at(n, 0)), (at(n, cells), at(n + 1, cells)), (at(0, n), at(0, n + 1)), (at(cells, n + 1), at(cells, n))] {
            if a.y.max(b.y) > 0.0 {
                let color = soil(a.y as f64, 0.0, 0.5);
                f.shaded([a, b, b - drop], Vec3::Y, color);
                f.shaded([a, b - drop, a - drop], Vec3::Y, color);
            }
        }
    }
    if cells >= 32 {
        trees(terrain, &mut f, corner, &mut dice, if cells >= 64 { 900 } else { 330 });
    }
    f.mesh()
}

/// Trees give a sense of speed and height close to the ground.
fn trees(terrain: &Terrain, f: &mut Facets, corner: DVec2, dice: &mut Dice, count: usize) {
    for _ in 0..count {
        let local = DVec2::new(dice.roll() as f64, dice.roll() as f64) * CHUNK;
        let p = corner + local;
        let (size, tone) = (dice.between(5.0, 12.0), dice.roll());
        let airfield = terrain.strips.iter().any(|s| {
            let q = s.local(p.x, p.y).abs();
            q.x < 230.0 && q.y < s.half_length + 400.0
        });
        if airfield || noise(p / 420.0) < 0.42 {
            continue;
        }
        let height = terrain.ground(p.x, p.y);
        if !(8.0..430.0).contains(&height) || terrain.normal(p.x, p.y).y < 0.86 {
            continue;
        }
        let foot = Vec3::new(local.x as f32, height as f32 - 0.5, local.y as f32);
        let color = mix(rgb(44, 72, 40), rgb(78, 104, 52), tone);
        let corners: [Vec3; 4] = std::array::from_fn(|i| {
            let turn = i as f32 * std::f32::consts::FRAC_PI_2 + tone * 1.5;
            foot + Vec3::new(turn.cos() * size * 0.36, size * 0.12, turn.sin() * size * 0.36)
        });
        for i in 0..4 {
            f.tri([foot + Vec3::Y * size, corners[(i + 1) % 4], corners[i]], color);
        }
    }
}

fn stream_ground(mut commands: Commands, mut ground: ResMut<Ground>, mut meshes: ResMut<Assets<Mesh>>, view: Res<Viewpoint>, mut pending: ResMut<Pending>, mut swaps: ResMut<Swaps>) {
    let Ground { terrain, material, chunks } = &mut *ground;
    pending.0 = 0;
    for (&(x, z), chunk) in chunks.iter_mut() {
        if let Some(old) = chunk.leaving.take() {
            commands.entity(old).despawn();
        }
        let center = (DVec2::new(x as f64, z as f64) + 0.5) * CHUNK;
        let away = (center - DVec2::new(view.0.x, view.0.z)).abs() - CHUNK / 2.0;
        let distance = away.max(DVec2::ZERO).length().hypot(view.0.y.max(0.0) * 0.5);
        // A margin keeps chunks from switching back and forth at the border between two levels.
        let level = |distance: f64| DETAIL.iter().position(|(_, reach)| distance < *reach).unwrap();
        let wanted = match chunk.detail {
            Some(now) if level(distance * 1.08) == now || level(distance * 0.92) == now => now,
            _ => level(distance),
        };
        if let Some((detail, task)) = &mut chunk.task {
            if let Some(mesh) = check_ready(task) {
                chunk.leaving = chunk.entity.take();
                swaps.0 += chunk.leaving.is_some() as usize;
                // Chunks that turn out to be all seabed have no triangles.
                if mesh.count_vertices() > 0 {
                    let anchor = Anchor(SimVec::new(x as f64 * CHUNK, 0.0, z as f64 * CHUNK));
                    chunk.entity = Some(commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(material.clone()), anchor, NotShadowCaster, Transform::default(), DespawnOnExit(Screen::Mission))).id());
                }
                chunk.detail = Some(*detail);
                chunk.task = None;
            } else {
                pending.0 += 1;
            }
        } else if chunk.detail != Some(wanted) {
            let cells = DETAIL[wanted].0;
            let terrain = terrain.clone();
            chunk.task = Some((wanted, AsyncComputeTaskPool::get().spawn(async move { terrain_mesh(&terrain, x, z, cells) })));
            pending.0 += 1;
        }
    }
}

fn airfield(mut commands: Commands, session: Res<Session>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    for strip in &session.world.terrain.strips {
        spawn_airfield(&mut commands, strip, &mut meshes, &mut materials);
    }
}

fn spawn_airfield(commands: &mut Commands, strip: &kazakiri_terrain::Strip, meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) {
    let (length, width) = (strip.half_length as f32, strip.half_width as f32);
    let (asphalt, apron, paint) = (rgb(58, 60, 62), rgb(104, 106, 104), rgb(222, 222, 214));
    let mut flat = Facets::default();
    let mut slab = |x0: f32, x1: f32, z0: f32, z1: f32, y: f32, color: [f32; 3]| {
        flat.quad([Vec3::new(x0, y, z0), Vec3::new(x0, y, z1), Vec3::new(x1, y, z1), Vec3::new(x1, y, z0)], color);
    };
    slab(-width, width, -length, length, 0.02, asphalt);
    slab(width, 105.0, -60.0, -30.0, 0.02, apron);
    slab(width, 105.0, 760.0, 790.0, 0.02, apron);
    slab(75.0, 105.0, -30.0, 760.0, 0.02, apron);
    slab(105.0, 165.0, 180.0, 520.0, 0.02, apron);
    for k in 0..43 {
        let z = -length + 90.0 + k as f32 * 57.0;
        slab(-0.45, 0.45, z, z + 30.0, 0.05, paint);
    }
    for side in [-1.0, 1.0] {
        slab(side * (width - 1.5) - 0.45, side * (width - 1.5) + 0.45, -length, length, 0.05, paint);
        for end in [-1.0, 1.0] {
            for k in 0..6 {
                let x = side * (3.0 + k as f32 * 3.2);
                let (a, b) = (end * (length - 12.0), end * (length - 42.0));
                slab(x - 0.9, x + 0.9, a.min(b), a.max(b), 0.05, paint);
            }
            let (a, b) = (end * (length - 330.0), end * (length - 380.0));
            slab(side * 9.0 - 3.0, side * 9.0 + 3.0, a.min(b), a.max(b), 0.05, paint);
        }
    }
    let turn = Transform::from_rotation(strip.attitude().as_quat());
    // The bias keeps the thin markings above the ground at any distance.
    let painted = materials.add(StandardMaterial { perceptual_roughness: 0.95, reflectance: 0.15, depth_bias: 400.0, ..default() });
    commands.spawn((Mesh3d(meshes.add(flat.mesh())), MeshMaterial3d(painted), Anchor(strip.center), NotShadowCaster, turn, DespawnOnExit(Screen::Mission)));

    let mut solid = Facets::default();
    let (wall, roof, glass, red) = (rgb(168, 170, 164), rgb(96, 104, 100), rgb(40, 58, 70), rgb(170, 60, 44));
    for k in 0..4 {
        let z = 225.0 + k as f32 * 80.0;
        solid.cuboid(Vec3::new(192.0, 7.0, z), Vec3::new(24.0, 7.0, 30.0), wall);
        solid.cuboid(Vec3::new(192.0, 15.0, z), Vec3::new(25.0, 1.2, 31.0), roof);
        solid.cuboid(Vec3::new(167.6, 5.5, z), Vec3::new(0.5, 5.5, 22.0), roof);
    }
    solid.cuboid(Vec3::new(185.0, 12.0, 120.0), Vec3::new(4.5, 12.0, 4.5), wall);
    solid.cuboid(Vec3::new(185.0, 26.5, 120.0), Vec3::new(7.0, 2.5, 7.0), glass);
    solid.cuboid(Vec3::new(185.0, 29.6, 120.0), Vec3::new(7.6, 0.6, 7.6), red);
    for k in 0..=26 {
        let z = -length + k as f32 * 100.0;
        for side in [-1.0, 1.0] {
            solid.cuboid(Vec3::new(side * (width + 2.5), 0.3, z), Vec3::splat(0.3), rgb(235, 220, 150));
        }
    }
    commands.spawn((Mesh3d(meshes.add(solid.mesh())), MeshMaterial3d(matte(materials)), Anchor(strip.center), turn, DespawnOnExit(Screen::Mission)));
}

fn clouds(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let white = materials.add(StandardMaterial { perceptual_roughness: 1.0, reflectance: 0.0, emissive: LinearRgba::rgb(0.36, 0.39, 0.43), ..default() });
    let mut dice = Dice(77);
    let shapes: Vec<Handle<Mesh>> = (0..5)
        .map(|_| {
            let mut f = Facets::default();
            for _ in 0..6 {
                let (center, radius) = (Vec3::new(dice.between(-420.0, 420.0), dice.between(-20.0, 70.0), dice.between(-260.0, 260.0)), dice.between(130.0, 270.0));
                puff(&mut f, center, radius, &mut dice);
            }
            meshes.add(f.mesh())
        })
        .collect();
    for i in 0..150 {
        let place = SimVec::new(dice.between(-34_000.0, 34_000.0) as f64, dice.between(1300.0, 2600.0) as f64, dice.between(-34_000.0, 34_000.0) as f64);
        let turn = Quat::from_rotation_y(dice.roll() * 6.3);
        let scale = Vec3::new(dice.between(0.7, 1.9), dice.between(0.6, 1.1), dice.between(0.7, 1.9));
        commands.spawn((Mesh3d(shapes[i % shapes.len()].clone()), MeshMaterial3d(white.clone()), Anchor(place), NotShadowCaster, NotShadowReceiver, Transform::from_rotation(turn).with_scale(scale), DespawnOnExit(Screen::Mission)));
    }
}

/// Rough ball with a flat base.
fn puff(f: &mut Facets, center: Vec3, radius: f32, dice: &mut Dice) {
    let (rings, sides) = (4, 8);
    let points: Vec<Vec3> = (0..=rings)
        .flat_map(|i| (0..sides).map(move |k| (i, k)))
        .map(|(i, k)| {
            let up = (i as f32 / rings as f32 - 0.5) * std::f32::consts::PI;
            let turn = (k as f32 + 0.5 * (i % 2) as f32) / sides as f32 * std::f32::consts::TAU;
            let r = if i == 0 || i == rings { radius } else { radius * dice.between(0.86, 1.1) };
            let p = Vec3::new(up.cos() * turn.cos(), up.sin() * if i < 2 { 0.25 } else { 0.62 }, up.cos() * turn.sin()) * r;
            center + p
        })
        .collect();
    for (i, k) in (0..rings).flat_map(|i| (0..sides).map(move |k| (i, k))) {
        let at = |i: usize, k: usize| points[i * sides + k % sides];
        let (a, b, c, d) = (at(i, k), at(i, k + 1), at(i + 1, k + 1), at(i + 1, k));
        for p in [[a, c, b], [a, d, c]] {
            if (p[1] - p[0]).cross(p[2] - p[0]).length() > 1.0 {
                f.tri(p, [0.62, 0.63, 0.64]);
            }
        }
    }
}

/// Keeps the sea tiles around the camera and enlarges them with altitude, so that their edge stays in the haze.
fn move_sea(view: Res<Viewpoint>, mut scale: Local<f64>, mut tiles: Query<(&SeaTile, &mut Anchor, &mut Transform)>) {
    let wanted = match view.0.y {
        y if y < 1400.0 => 1.0,
        y if y < 3600.0 => 2.0,
        _ => 4.0,
    };
    // A margin keeps the size from switching back and forth.
    if *scale == 0.0 || (wanted != *scale && [1400.0, 3600.0].iter().all(|border: &f64| (view.0.y - border).abs() > 120.0)) {
        *scale = wanted;
    }
    let size = CHUNK * *scale;
    let home = (DVec2::new(view.0.x, view.0.z) / size).floor() * size;
    for (tile, mut anchor, mut transform) in &mut tiles {
        let place = SimVec::new(home.x + tile.0 as f64 * size, 0.0, home.y + tile.1 as f64 * size);
        if anchor.0 != place || transform.scale.x != *scale as f32 {
            anchor.0 = place;
            transform.scale = Vec3::new(*scale as f32, 1.0, *scale as f32);
        }
    }
}

fn follow_viewer(origin: Res<Origin>, view: Res<Viewpoint>, mut followers: Query<&mut Transform, With<FollowsViewer>>) {
    for mut t in &mut followers {
        t.translation = origin.local(view.0.with_y(0.0));
    }
}
