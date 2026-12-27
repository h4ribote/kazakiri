//! Light, sky, haze and clouds.

use super::facets::{Facets, Rgb, linear, mix, scaled};
use super::{Look, SHADE_LAYER};
use crate::place::{Anchor, Origin, Screen, Viewpoint};
use crate::session::Session;
use bevy::camera::visibility::RenderLayers;
use bevy::light::{CascadeShadowConfig, CascadeShadowConfigBuilder, NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use kazakiri_data::unit::Motion;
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
/// Distance in metres up to which shadows are usually drawn.
const SHADE: f32 = 260.0;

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
    0.45 * (1.0 - (degrees(look) - 4.0).abs() / 14.0).clamp(0.0, 1.0)
}

/// Height of the sun in degrees.
fn degrees(look: &Look) -> f32 {
    look.environment.sun_elevation.to_degrees() as f32
}

/// Heights of the sun in degrees with the brightness of the sky relative to the day.
const TWILIGHT: [[f32; 2]; 4] = [[-14.0, 0.02], [-6.0, 0.10], [0.0, 0.5], [8.0, 1.0]];
/// Color of the night sky relative to that of the day.
const NIGHT: Rgb = [0.62, 0.85, 1.35];
/// Brightness of the moon relative to the sun, its color and its height in the sky opposite to the sun.
const MOONLIGHT: f32 = 0.045;
const MOON: Rgb = [0.66, 0.80, 1.0];
const MOON_HEIGHT: f32 = 0.65;
/// Half widths of the discs of the sun and the moon in radians.
const DISCS: [f32; 2] = [0.011, 0.009];
const STARS: usize = 420;

/// Brightness of the sky relative to the day. Equal steps of the height change it by equal ratios.
fn brightness(degrees: f32) -> f32 {
    let last = TWILIGHT.len() - 1;
    let i = TWILIGHT.iter().position(|t| degrees < t[0]).unwrap_or(last + 1);
    if i == 0 || i > last {
        return TWILIGHT[i.min(last)][1];
    }
    let ([a, low], [b, high]) = (TWILIGHT[i - 1], TWILIGHT[i]);
    low * (high / low).powf((degrees - a) / (b - a))
}

/// Share of the night, from 0 as long as the sun is above the horizon to 1.
fn night(degrees: f32) -> f32 {
    ((-1.0 - degrees) / 8.0).clamp(0.0, 1.0)
}

/// Color of the haze or the sky by day as it is at the height of the sun.
fn at_hour(look: &Look, color: Rgb) -> Rgb {
    let (bright, night) = (brightness(degrees(look)), night(degrees(look)));
    [0, 1, 2].map(|i| color[i] * bright * (1.0 + (NIGHT[i] - 1.0) * night))
}

/// Direction, color and brightness relative to the full sun of what lights the land: the sun, or later the moon on the other side.
fn lamp(look: &Look) -> Option<(Vec3, Rgb, f32)> {
    let height = degrees(look);
    if height > 0.0 {
        return Some((sun(look), linear(look.environment.sun_color), (height / 3.0 + 0.2).min(1.0)));
    }
    let sunward = sun(look).with_y(0.0).normalize_or(Vec3::Z);
    let moon = -sunward * MOON_HEIGHT.cos() + Vec3::Y * MOON_HEIGHT.sin();
    (night(height) > 0.0).then(|| (moon, MOON, MOONLIGHT * night(height)))
}

/// What effects need to know about the time of the day.
#[derive(Resource, Clone, Copy, Debug)]
pub struct Hour {
    /// Brightness relative to the day of what is drawn without lights, such as smoke.
    pub light: f32,
    /// Distance that lamps shine through the haze, as long as they are lit.
    pub lamps: Option<f64>,
}

impl Default for Hour {
    fn default() -> Self {
        Hour { light: 1.0, lamps: None }
    }
}

impl Hour {
    fn of(look: &Look) -> Hour {
        Hour { light: brightness(degrees(look)).powf(0.7), lamps: (degrees(look) < 1.0).then_some(*look.environment.visibility) }
    }
}

/// Light of a mission that is the same everywhere: that of the sky, the haze, and the brightness of the sun or the moon in lux.
pub struct Daylight {
    pub ambient: GlobalAmbientLight,
    pub fog: DistanceFog,
    pub sun: f32,
}

impl Daylight {
    pub(super) fn of(look: &Look) -> Daylight {
        let e = &look.environment;
        let [r, g, b] = at_hour(look, linear(e.haze));
        let strongest = r.max(g).max(b).max(1e-3);
        let strength = glow_strength(look) / SUNLIGHT_SHOWN;
        Daylight {
            ambient: GlobalAmbientLight { color: Color::linear_rgb(r / strongest, g / strongest, b / strongest), brightness: 90.0 + 590.0 * daylight(look), ..default() },
            fog: DistanceFog {
                color: Color::linear_rgb(r, g, b),
                directional_light_color: if strength > 0.0 && sun(look).y > 0.0 { Color::linear_rgb(strength, strength, strength) } else { Color::NONE },
                directional_light_exponent: GLOW,
                falloff: FogFalloff::from_visibility_squared(*e.visibility as f32),
            },
            sun: lamp(look).map_or(0.0, |(.., strength)| SUNLIGHT * strength),
        }
    }
}

pub fn light(mut commands: Commands, look: Res<Look>, mut clear: ResMut<ClearColor>, mut ambient: ResMut<GlobalAmbientLight>, cameras: Query<Entity, With<Camera3d>>) {
    let day = Daylight::of(&look);
    clear.0 = day.fog.color;
    commands.insert_resource(Hour::of(&look));
    *ambient = day.ambient;
    for camera in &cameras {
        commands.entity(camera).insert(day.fog.clone());
    }
    if let Some((direction, [r, g, b], _)) = lamp(&look) {
        commands.spawn((
            DespawnOnExit(Screen::Mission),
            DirectionalLight { illuminance: day.sun, color: Color::linear_rgb(r, g, b), shadow_maps_enabled: true, ..default() },
            CascadeShadowConfigBuilder { num_cascades: 2, minimum_distance: 0.1, first_cascade_far_bound: 28.0, maximum_distance: SHADE, ..default() }.build(),
            Transform::default().looking_to(-direction, Vec3::Y),
            RenderLayers::from_layers(&[0, SHADE_LAYER]),
        ));
    }
}

/// Gives the haze to a camera that has appeared after the start of the mission, as it does when the program starts with one.
pub fn haze(mut commands: Commands, look: Res<Look>, cameras: Query<Entity, (With<Camera3d>, Without<DistanceFog>)>) {
    for camera in &cameras {
        commands.entity(camera).insert(Daylight::of(&look).fog);
    }
}

/// Small stars of different brightness, which become visible with the night.
fn stars(f: &mut Facets, visible: f32) {
    let mut dice = Dice::new(5);
    for _ in 0..STARS {
        let (turn, up) = (dice.roll() * TAU, dice.between(0.03, 1.0));
        let direction = Vec3::new((1.0 - up * up).sqrt() * turn.cos(), up, (1.0 - up * up).sqrt() * turn.sin());
        let (right, above) = direction.any_orthonormal_pair();
        let size = dice.between(0.0006, 0.0011);
        // Stars fade in the haze above the horizon.
        let bright = dice.between(0.25, 1.0).powi(2) * visible * (up * 6.0).min(1.0);
        let edge = [0.0, 1.0, 2.0].map(|k: f32| (direction + (right * (k * TAU / 3.0).cos() + above * (k * TAU / 3.0).sin()) * size * 1.6) * DOME * 0.985);
        f.shaded(edge, Vec3::Y, [[0.85 * bright, 0.92 * bright, bright]; 3]);
    }
}

pub fn dome(mut commands: Commands, look: Res<Look>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let (haze, high) = (at_hour(&look, linear(look.environment.haze)), at_hour(&look, linear(look.environment.sky)));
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
    let night = night(degrees(&look));
    if night > 0.0 {
        stars(&mut f, night);
    }
    let moon = lamp(&look).filter(|_| night > 0.0).map(|(direction, color, _)| (direction, scaled(color, 0.3 + 0.6 * night), DISCS[1]));
    let disc = mix(linear(look.environment.sun_color), [1.0; 3], 0.6);
    let sun = Some((sun(&look), disc, DISCS[0])).filter(|(center, ..)| center.y > -0.02);
    for (center, color, size) in sun.into_iter().chain(moon) {
        let (right, up) = center.any_orthonormal_pair();
        let edge = |k: usize| {
            let turn = k as f32 / 12.0 * TAU;
            (center + (right * turn.cos() + up * turn.sin()) * size) * DOME * 0.98
        };
        for k in 0..12 {
            f.shaded([center * DOME * 0.98, edge(k), edge(k + 1)], Vec3::Y, [color; 3]);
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
    let glow = scaled(at_hour(&look, linear(e.haze)), 0.4 * (0.15 + 0.85 * daylight(&look)));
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

/// Distance up to which shadows are drawn, given the distances and lengths of the ships in the world. That of a long ship reaches farther than the usual ones.
fn shade(ships: impl Iterator<Item = (f64, f64)>) -> f32 {
    /// Distance in lengths up to which the shadow of a ship is worth it, and the steps in metres in which the limit changes, so that edges do not flicker all the time.
    const WORTH: f64 = 3.0;
    const STEPS: f64 = 100.0;
    let reach = ships.filter(|(distance, length)| *distance < (WORTH + 0.5) * length).map(|(distance, length)| (distance + length).min(WORTH * length)).fold(0.0, f64::max);
    SHADE.max(((reach / STEPS).ceil() * STEPS) as f32)
}

pub fn stretch_shadows(session: Res<Session>, view: Res<Viewpoint>, mut lights: Query<&mut CascadeShadowConfig>) {
    let ships = session.world.units().iter().filter_map(|u| if let Motion::Ship(s) = &u.kind.def.motion { Some((u.position.distance(view.0), *s.length)) } else { None });
    let limit = shade(ships);
    for mut config in &mut lights {
        if config.bounds.last() != Some(&limit) {
            *config.bounds.last_mut().unwrap() = limit;
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_data::map::{Environment, Ground};
    use kazakiri_data::quantity::Angle;

    fn at(degrees: f64) -> Look {
        Look { environment: Environment { sun_elevation: Angle(degrees.to_radians()), ..default() }, ground: Ground::default() }
    }

    fn tone(c: Rgb) -> f32 {
        c[0] * 0.2 + c[1] * 0.7 + c[2] * 0.1
    }

    #[test]
    fn the_sky_follows_the_sun() {
        let haze = linear(Environment::default().haze);
        let seen = |degrees: f64| at_hour(&at(degrees), haze);
        assert_eq!([seen(8.0), seen(14.0), seen(46.0)], [haze; 3], "by day it has the colors of the map");
        let tones: Vec<f32> = (0..=60).map(|i| tone(seen(10.0 - i as f64 * 0.5))).collect();
        assert!(tones.windows(2).all(|w| w[1] <= w[0] && w[1] > w[0] * 0.8), "it darkens evenly: {tones:?}");
        assert!(tones[60] < tones[0] * 0.03 && tones[60] > 0.0, "nights are dark but not black");
        let night = seen(-30.0);
        assert!(night[2] / night[0] > haze[2] / haze[0] * 2.0, "and bluer than the day");
    }

    #[test]
    fn a_camera_that_comes_late_gets_the_haze_as_well() {
        let mut app = crate::tests::app();
        app.insert_resource(at(46.0)).add_systems(Update, haze);
        app.update();
        let camera = app.world_mut().spawn(Camera3d::default()).id();
        app.update();
        let fog = app.world().get::<DistanceFog>(camera).expect("the camera has haze");
        assert_eq!(format!("{fog:?}"), format!("{:?}", Daylight::of(&at(46.0)).fog));
    }

    #[test]
    fn the_shadow_of_a_long_ship_is_drawn_as_a_whole() {
        let reach = |ships: &[(f64, f64)]| shade(ships.iter().copied());
        assert_eq!([reach(&[]), reach(&[(100.0, 30.0)]), reach(&[(5000.0, 285.0)])], [SHADE; 3]);
        assert!([200.0, 400.0, 560.0].iter().all(|d| reach(&[(*d, 285.0)]) as f64 >= d + 285.0));
        assert_eq!(reach(&[(300.0, 285.0), (100.0, 30.0)]), reach(&[(300.0, 285.0)]));
    }

    #[test]
    fn something_always_lights_the_land_from_above() {
        for degrees in [-60.0, -20.0, -4.0, 0.5, 5.0, 46.0] {
            let (direction, _, strength) = lamp(&at(degrees)).unwrap();
            assert!(direction.y > 0.0 && (strength < 0.05) == (degrees < 0.0), "{direction} with {strength} at {degrees}");
        }
        assert_eq!(lamp(&at(14.0)).unwrap().2, 1.0);
        let [day, dusk] = [46.0, -8.0].map(|d| Hour::of(&at(d)));
        assert!(day.light == 1.0 && day.lamps.is_none() && dusk.light < 0.3 && dusk.lamps.is_some());
    }
}
