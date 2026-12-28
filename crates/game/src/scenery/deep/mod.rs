//! Under water: the light that fades with the depth, the surface from below, the bottom, and what floats in the water.

pub mod bed;
pub mod specks;

use super::Look;
use super::facets::{Rgb, linear, mix, scaled};
use super::sea::Backing;
use super::sky::{Cloud, Daylight, Dome, Hour};
use super::tiles::Above;
use crate::place::Viewpoint;
use bevy::prelude::*;

/// Distance in metres that is seen through the water.
const CLEARNESS: f32 = 330.0;
/// Depths in metres at which the light of the sky and that of the sun have become fainter by a factor of e.
const SKYLIGHT: f32 = 90.0;
const SUNBEAMS: f32 = 30.0;
/// Shares of the light of the sky that the water and what is in it never fall below, so that a boat stays visible at any depth.
const GLOOM: [f32; 2] = [0.3, 0.5];
/// Depth in metres down to which the water has the tint of the shallows, and the share of that tint at the surface.
const TINTED: f32 = 14.0;
const TINT: f32 = 0.45;
/// Brightness of the specks relative to the water around them, and the change from which their material follows.
const GLINT: f32 = 1.5;
const NOTICED: f32 = 0.004;

/// What changes while the viewer is under water.
#[derive(Resource)]
pub struct Deep {
    under: bool,
    /// Materials of the sea, of its bottom with everything on it, and of what floats in it.
    water: Handle<StandardMaterial>,
    ground: Handle<StandardMaterial>,
    specks: Handle<StandardMaterial>,
}

impl Deep {
    pub fn new(water: Handle<StandardMaterial>, materials: &mut Assets<StandardMaterial>) -> Deep {
        // Leaves and specks are seen from both sides.
        let ground = materials.add(StandardMaterial { perceptual_roughness: 0.95, reflectance: 0.15, cull_mode: None, ..default() });
        let specks = materials.add(StandardMaterial { base_color: Color::BLACK, unlit: true, cull_mode: None, ..default() });
        Deep { under: false, water, ground, specks }
    }
}

/// Share of the light of the sky at a depth, which falls toward a least one.
fn skylight(depth: f32, least: f32) -> f32 {
    least + (1.0 - least) * (-depth / SKYLIGHT).exp()
}

/// Color of the water at a depth.
fn murk(look: &Look, light: f32, depth: f32) -> Rgb {
    let open = mix(linear(look.ground.sea_deep), linear(look.ground.sea_bright), 0.6);
    let near = mix(open, linear(look.ground.sea_shallow), TINT * (-depth / TINTED).exp());
    scaled(near, light * skylight(depth, GLOOM[0]))
}

/// Changes light, haze and sky when the viewer goes below the surface or comes up again, and keeps the light in step with the depth.
pub fn submerge(
    view: Res<Viewpoint>, look: Res<Look>, hour: Res<Hour>, mut deep: ResMut<Deep>, mut materials: ResMut<Assets<StandardMaterial>>, (mut clear, mut ambient): (ResMut<ClearColor>, ResMut<GlobalAmbientLight>), mut fog: Query<&mut DistanceFog>, mut lights: Query<&mut DirectionalLight>,
    mut above: Query<&mut Visibility, Or<(With<Dome>, With<Cloud>, With<Backing>, With<Above>)>>,
) {
    let depth = -view.0.y as f32;
    let under = depth > 0.0;
    if !under && !deep.under {
        return;
    }
    let mut day = Daylight::of(&look);
    if under {
        let [r, g, b] = murk(&look, hour.light, depth);
        let strongest = r.max(g).max(b).max(1e-4);
        day.fog = DistanceFog { color: Color::linear_rgb(r, g, b), directional_light_color: Color::NONE, falloff: FogFalloff::from_visibility_squared(CLEARNESS), ..day.fog };
        // The water swallows the red light first.
        day.ambient = GlobalAmbientLight { color: Color::linear_rgb(0.3 + 0.7 * r / strongest, 0.4 + 0.6 * g / strongest, 1.0), brightness: day.ambient.brightness * skylight(depth, GLOOM[1]), ..day.ambient };
        day.sun *= (-depth / SUNBEAMS).exp();
        // They are pale rather than blue.
        let glint = scaled(mix([r, g, b], [strongest; 3], 0.5), GLINT);
        let shown = materials.get(&deep.specks).map(|m| m.base_color.to_linear());
        if shown.is_none_or(|c| [c.red, c.green, c.blue].iter().zip(glint).any(|(a, b)| (a - b).abs() > NOTICED))
            && let Some(mut specks) = materials.get_mut(&deep.specks)
        {
            specks.base_color = Color::linear_rgb(glint[0], glint[1], glint[2]);
        }
    }
    clear.0 = day.fog.color;
    *ambient = day.ambient;
    fog.iter_mut().for_each(|mut f| *f = day.fog.clone());
    // Water scatters the light of the sun, so that nothing casts a sharp shadow in it.
    lights.iter_mut().for_each(|mut l| (l.illuminance, l.shadow_maps_enabled) = (day.sun, !under));
    if under == deep.under {
        return;
    }
    deep.under = under;
    above.iter_mut().for_each(|mut v| *v = if under { Visibility::Hidden } else { Visibility::Inherited });
    if let Some(mut water) = materials.get_mut(&deep.water) {
        // From below, the sea is lit by the sky behind it.
        let [r, g, b] = if under { scaled(linear(look.ground.sea_shallow), 0.35 * hour.light) } else { [0.0; 3] };
        (water.cull_mode, water.double_sided, water.emissive) = if under { (None, true, LinearRgba::rgb(r, g, b)) } else { (StandardMaterial::default().cull_mode, false, LinearRgba::BLACK) };
    }
}

#[cfg(test)]
mod tests {
    use super::bed::Bed;
    use super::specks::Specks;
    use super::*;
    use kazakiri_data::map::{Environment, Ground};
    use kazakiri_sim::glam::DVec3;

    fn look() -> Look {
        Look { environment: Environment::default(), ground: Ground::default() }
    }

    fn app() -> App {
        let mut app = crate::tests::app();
        app.insert_resource(crate::session::tests::afloat()).insert_resource(look()).insert_resource(Hour::default()).init_resource::<Viewpoint>().init_resource::<ClearColor>().init_resource::<GlobalAmbientLight>();
        let mut materials = Assets::<StandardMaterial>::default();
        let water = materials.add(StandardMaterial::default());
        app.insert_resource(Deep::new(water, &mut materials)).insert_resource(materials).insert_resource(Assets::<Mesh>::default());
        let day = Daylight::of(&look());
        app.world_mut().spawn(day.fog.clone());
        app.world_mut().spawn(DirectionalLight { illuminance: day.sun, ..default() });
        app.world_mut().spawn((Dome, Visibility::Inherited));
        app.world_mut().spawn((Above, Visibility::Inherited));
        app.add_systems(Update, (submerge, bed::lay, specks::float));
        app
    }

    /// Distance of the haze, brightness of the sun, whether the sky is shown, and pieces of the bottom, with the viewer at a height.
    fn seen(app: &mut App, at: DVec3) -> (FogFalloff, f32, bool, usize) {
        app.world_mut().resource_mut::<Viewpoint>().0 = at;
        app.update();
        let world = app.world_mut();
        let fog = world.query::<&DistanceFog>().single(world).unwrap().falloff.clone();
        let sun = world.query::<&DirectionalLight>().single(world).unwrap().illuminance;
        let sky = *world.query_filtered::<&Visibility, With<Dome>>().single(world).unwrap() != Visibility::Hidden;
        let land = *world.query_filtered::<&Visibility, With<Above>>().single(world).unwrap() != Visibility::Hidden;
        assert_eq!(sky, land);
        (fog, sun, sky, world.query::<&Bed>().iter(world).count())
    }

    #[test]
    fn everything_returns_when_the_viewer_comes_up() {
        let mut app = app();
        let sea = DVec3::new(-30_000.0, 0.0, 30_000.0);
        let before = seen(&mut app, sea + DVec3::Y * 20.0);
        assert!(before.2 && before.3 == 0);
        let shallow = seen(&mut app, sea - DVec3::Y * 5.0);
        let deep = seen(&mut app, sea - DVec3::Y * 40.0);
        assert!(!shallow.2 && shallow.3 > 0 && deep.3 > shallow.3 && before.1 > shallow.1 && shallow.1 > deep.1);
        assert_ne!(format!("{:?}", before.0), format!("{:?}", deep.0));
        let water = app.world().resource::<Deep>().water.clone();
        let culled = |app: &App| app.world().resource::<Assets<StandardMaterial>>().get(&water).unwrap().cull_mode.is_some();
        assert!(!culled(&app));
        let after = seen(&mut app, sea + DVec3::Y * 20.0);
        assert_eq!(format!("{before:?}"), format!("{after:?}"));
        assert!(culled(&app));
    }

    #[test]
    fn the_bottom_and_the_specks_follow_a_viewer_under_water() {
        let mut app = app();
        let place = DVec3::new(-15_000.0, -30.0, 1000.0);
        let count = |app: &mut App, at: DVec3, frames: usize| {
            (0..frames).for_each(|_| _ = seen(app, at));
            let world = app.world_mut();
            (world.query::<&Bed>().iter(world).count(), world.query::<&Specks>().iter(world).count())
        };
        let first = count(&mut app, place, 1);
        let whole = count(&mut app, place, 30);
        assert!(first.0 < whole.0 && whole.0 > 15 && whole.1 == 8, "{first:?} at first, and {whole:?} after a while");
        assert_eq!(count(&mut app, place, 1), whole, "nothing is added when the viewer rests");
        let far = count(&mut app, place + DVec3::X * 3000.0, 30);
        assert!(far.0 < 40 && far.1 == 8, "{far:?} after a long way");
        assert_eq!(count(&mut app, place + DVec3::Y * 40.0, 2), (0, 0));
    }

    #[test]
    fn light_fades_with_the_depth_and_green_light_first() {
        let colors: Vec<Rgb> = [1.0, 15.0, 60.0, 200.0].map(|depth| murk(&look(), 1.0, depth)).into();
        assert!(colors.windows(2).all(|c| (0..3).all(|i| c[1][i] < c[0][i])), "{colors:?}");
        assert!(colors[0][1] / colors[0][2] > 1.1 * colors[2][1] / colors[2][2], "{colors:?}");
    }
}
