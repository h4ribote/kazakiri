//! Light, sky, haze and clouds.

use super::facets::{Facets, Rgb, linear, mix, scaled};
use super::{Look, SHADE_LAYER};
use crate::place::{Anchor, Origin, Screen, Viewpoint};
use bevy::camera::visibility::RenderLayers;
use bevy::light::{CascadeShadowConfigBuilder, NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use kazakiri_sim::glam::DVec3 as SimVec;
use kazakiri_terrain::noise::Dice;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Radius of the sky, which lies behind everything else.
const DOME: f32 = 105_000.0;
/// Brightness of the high sun in lux, and its brightness on the screen for a white surface.
const SUNLIGHT: f32 = 3900.0;
const SUNLIGHT_SHOWN: f32 = 3.9;
/// Width of the glow around a low sun; larger values make it narrower.
const GLOW: f32 = 12.0;

/// Follows the camera horizontally.
#[derive(Component)]
pub struct Dome;

/// Place of a cloud in a pattern that repeats in all directions.
#[derive(Component)]
pub struct Cloud {
    place: SimVec,
    period: f64,
}

/// Direction to the sun.
fn sun(look: &Look) -> Vec3 {
    let (heading, up) = (*look.environment.sun_heading as f32, *look.environment.sun_elevation as f32);
    Vec3::new(heading.sin() * up.cos(), up.sin(), -heading.cos() * up.cos())
}

/// Daylight from 0 in the night to 1.
fn daylight(look: &Look) -> f32 {
    ((look.environment.sun_elevation.to_degrees() as f32 + 6.0) / 24.0).clamp(0.0, 1.0)
}

/// Color that haze and sky add in a direction from which a low sun shines.
fn glow(look: &Look, direction: Vec3) -> Rgb {
    scaled(linear(look.environment.sun_color), glow_strength(look) * direction.dot(sun(look)).max(0.0).powf(GLOW))
}

fn glow_strength(look: &Look) -> f32 {
    let degrees = look.environment.sun_elevation.to_degrees() as f32;
    0.45 * (1.0 - (degrees - 4.0).abs() / 14.0).clamp(0.0, 1.0)
}

pub fn light(mut commands: Commands, look: Res<Look>, mut clear: ResMut<ClearColor>, mut ambient: ResMut<GlobalAmbientLight>, cameras: Query<Entity, With<Camera3d>>) {
    let e = &look.environment;
    let [r, g, b] = linear(e.haze);
    let haze = Color::linear_rgb(r, g, b);
    clear.0 = haze;
    let strongest = r.max(g).max(b).max(1e-3);
    *ambient = GlobalAmbientLight { color: Color::linear_rgb(r / strongest, g / strongest, b / strongest), brightness: 90.0 + 590.0 * daylight(&look), ..default() };
    let strength = glow_strength(&look) / SUNLIGHT_SHOWN;
    let fog = DistanceFog {
        color: haze,
        directional_light_color: if strength > 0.0 && sun(&look).y > 0.0 { Color::linear_rgb(strength, strength, strength) } else { Color::NONE },
        directional_light_exponent: GLOW,
        falloff: FogFalloff::from_visibility_squared(*e.visibility as f32),
    };
    for camera in &cameras {
        commands.entity(camera).insert(fog.clone());
    }
    let direction = sun(&look);
    if direction.y > 0.0 {
        let [r, g, b] = linear(e.sun_color);
        commands.spawn((
            DespawnOnExit(Screen::Mission),
            DirectionalLight { illuminance: SUNLIGHT, color: Color::linear_rgb(r, g, b), shadow_maps_enabled: true, ..default() },
            CascadeShadowConfigBuilder { num_cascades: 2, minimum_distance: 0.1, first_cascade_far_bound: 28.0, maximum_distance: 260.0, ..default() }.build(),
            Transform::default().looking_to(-direction, Vec3::Y),
            RenderLayers::from_layers(&[0, SHADE_LAYER]),
        ));
    }
}

pub fn dome(mut commands: Commands, look: Res<Look>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let (haze, high) = (linear(look.environment.haze), linear(look.environment.sky));
    let color = |direction: Vec3| {
        // The haze is thickest just above the horizon.
        let k = ((direction.y - 0.02) / 0.98).max(0.0).powf(0.55);
        let glow = glow(&look, direction);
        // Equal steps of brightness ratios keep the colors between haze and sky vivid.
        [0, 1, 2].map(|i| (haze[i].max(1e-4).powf(1.0 - k) * high[i].max(1e-4).powf(k) + glow[i]).min(1.0))
    };
    let (bands, sides) = (16, 40);
    let mut f = Facets::default();
    let point = |i: usize, k: usize| {
        // Bands are narrow near the horizon, where the color changes most.
        let up = if i == 0 { -0.12 } else { ((i - 1) as f32 / (bands - 1) as f32).powf(1.6) * FRAC_PI_2 };
        let turn = k as f32 / sides as f32 * TAU;
        Vec3::new(up.cos() * turn.cos(), up.sin(), up.cos() * turn.sin())
    };
    for (i, k) in (0..bands).flat_map(|i| (0..sides).map(move |k| (i, k))) {
        let (a, b, c, d) = (point(i, k), point(i, k + 1), point(i + 1, k + 1), point(i + 1, k));
        for t in [[a, b, c], [a, c, d]] {
            f.shaded(t.map(|p| p * DOME), Vec3::Y, t.map(color));
        }
    }
    let center = sun(&look);
    if center.y > -0.02 {
        let (right, up) = center.any_orthonormal_pair();
        let edge = |k: usize| {
            let turn = k as f32 / 12.0 * TAU;
            (center + (right * turn.cos() + up * turn.sin()) * 0.011) * DOME * 0.98
        };
        let disc = mix(linear(look.environment.sun_color), [1.0; 3], 0.6);
        for k in 0..12 {
            f.shaded([center * DOME * 0.98, edge(k), edge(k + 1)], Vec3::Y, [disc; 3]);
        }
    }
    let material = materials.add(StandardMaterial { unlit: true, fog_enabled: false, cull_mode: None, ..default() });
    commands.spawn((Mesh3d(meshes.add(f.mesh())), MeshMaterial3d(material), Dome, NotShadowCaster, NotShadowReceiver, Transform::default(), DespawnOnExit(Screen::Mission)));
}

pub fn move_dome(origin: Res<Origin>, view: Res<Viewpoint>, mut dome: Query<&mut Transform, With<Dome>>) {
    for mut t in &mut dome {
        t.translation = origin.local(view.0.with_y(0.0));
    }
}

pub fn clouds(mut commands: Commands, look: Res<Look>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let e = &look.environment;
    if e.clouds <= 0.0 {
        return;
    }
    let mut dice = Dice::new(77);
    let shapes: Vec<Handle<Mesh>> = (0..8).map(|_| meshes.add(cloud(&mut dice))).collect();
    let glow = scaled(linear(e.haze), 0.4 * (0.15 + 0.85 * daylight(&look)));
    let white = materials.add(StandardMaterial { perceptual_roughness: 1.0, reflectance: 0.0, emissive: LinearRgba::rgb(glow[0], glow[1], glow[2]), ..default() });
    let period = (*e.visibility * 2.4).clamp(16_000.0, 90_000.0);
    // Clouds that lie at random overlap, so that their total area exceeds the covered share.
    let area = -(1.0 - e.clouds.min(0.96)).ln() * period * period;
    let size = 1.0 + 1.6 * e.clouds * e.clouds;
    let mean = FOOTPRINT * (size * size) as f32;
    let (base, thickness) = (*e.cloud_base as f32, (e.cloud_top - *e.cloud_base) as f32);
    for i in 0..(area / mean as f64) as usize {
        let place = SimVec::new(dice.roll() as f64 * period, (base + thickness * 0.15 * dice.roll()) as f64, dice.roll() as f64 * period);
        let wide = size as f32 * dice.between(0.6, 1.35);
        let height = (thickness * 0.85).min(620.0 * wide) * dice.between(0.45, 1.0);
        let scale = Vec3::new(wide, height, wide * dice.between(0.8, 1.2));
        let turn = Quat::from_rotation_y(dice.roll() * TAU);
        let shape = shapes[i % shapes.len()].clone();
        commands.spawn((Mesh3d(shape), MeshMaterial3d(white.clone()), Cloud { place, period }, Anchor(place), NotShadowCaster, NotShadowReceiver, Transform::from_rotation(turn).with_scale(scale), DespawnOnExit(Screen::Mission)));
    }
}

/// Mean area in square metres that a cloud of scale 1 covers.
const FOOTPRINT: f32 = 1_900_000.0;

/// Heap of rough balls with a common flat base and a height of 1.
fn cloud(dice: &mut Dice) -> Mesh {
    let mut f = Facets::default();
    for i in 0..5 {
        let reach = if i == 0 { 0.0 } else { 1.0 };
        let center = Vec3::new(dice.between(-560.0, 560.0), 0.0, dice.between(-300.0, 300.0)) * reach;
        let radius = dice.between(330.0, 520.0) * (1.25 - 0.4 * reach);
        let height = if i == 0 { 1.0 } else { dice.between(0.4, 0.8) };
        puff(&mut f, center, Vec3::new(radius, height, radius), dice);
    }
    f.mesh()
}

/// Rough half ball with a flat base.
fn puff(f: &mut Facets, center: Vec3, size: Vec3, dice: &mut Dice) {
    const WHITE: Rgb = [0.52, 0.53, 0.54];
    let (rings, sides) = (3, 7);
    let mut points: Vec<Vec3> = vec![];
    for (i, k) in (0..rings).flat_map(|i| (0..sides).map(move |k| (i, k))) {
        let up = [0.0, 0.22, 0.6][i] * PI / 2.0 + 0.1;
        let turn = (k as f32 + 0.5 * (i % 2) as f32) / sides as f32 * TAU;
        let wide = if i == 0 { 0.86 } else { dice.between(0.88, 1.1) };
        let tall = if i == 0 { 0.0 } else { up.sin() * dice.between(0.85, 1.1) };
        points.push(center + size * Vec3::new(up.cos() * turn.cos() * wide, tall.min(1.0), up.cos() * turn.sin() * wide));
    }
    let top = center + size * Vec3::Y;
    // Normals belong to the shape at its usual height, because the height of the mesh is 1.
    let mut face = |t: [Vec3; 3]| {
        let raised = t.map(|p| p * Vec3::new(1.0, 500.0, 1.0));
        let normal = (raised[1] - raised[0]).cross(raised[2] - raised[0]).normalize_or(Vec3::Y);
        f.shaded(t, (normal * Vec3::new(1.0, 500.0, 1.0)).normalize(), [WHITE; 3]);
    };
    let at = |i: usize, k: usize| points[i * sides + k % sides];
    for k in 0..sides {
        for i in 0..rings - 1 {
            let (a, b, c, d) = (at(i, k), at(i, k + 1), at(i + 1, k + 1), at(i + 1, k));
            face([a, c, b]);
            face([a, d, c]);
        }
        face([at(rings - 1, k), top, at(rings - 1, k + 1)]);
        face([center, at(0, k), at(0, k + 1)]);
    }
}

/// Repeats the pattern of the clouds around the camera.
pub fn surround(view: Res<Viewpoint>, mut clouds: Query<(&Cloud, &mut Anchor)>) {
    for (cloud, mut anchor) in &mut clouds {
        let near = |view: f64, place: f64| place + ((view - place) / cloud.period).round() * cloud.period;
        let place = SimVec::new(near(view.0.x, cloud.place.x), cloud.place.y, near(view.0.z, cloud.place.z));
        if anchor.0 != place {
            anchor.0 = place;
        }
    }
}
