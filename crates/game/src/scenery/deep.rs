//! Under water: the light that fades with the depth, the surface from below, and the bottom around the viewer.

use super::Look;
use super::facets::{self, Facets, Rgb, linear, mix, scaled};
use super::sea::Backing;
use super::sky::{Cloud, Daylight, Dome, Hour};
use crate::place::{Anchor, Screen, Viewpoint};
use crate::session::Session;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use kazakiri_sim::glam::DVec3;
use kazakiri_terrain::Terrain;
use kazakiri_terrain::noise::Dice;

/// Distance in metres that is seen through the water.
const CLEARNESS: f32 = 330.0;
/// Depths in metres at which the light of the sky and that of the sun have become fainter by a factor of e.
const SKYLIGHT: f32 = 90.0;
const SUNBEAMS: f32 = 30.0;
/// Shares of the light of the sky that the water and what is in it never fall below, so that a boat stays visible at any depth.
const GLOOM: [f32; 2] = [0.3, 0.5];
/// Cells of the bottom around the viewer in each direction, and the side of one in metres.
const CELLS: i32 = 24;
const CELL: f64 = 20.0;
/// Cells by which the viewer moves until the bottom is made again.
const MOVED: f64 = 4.0;

/// What changes while the viewer is under water.
#[derive(Resource)]
pub struct Deep {
    under: bool,
    /// Materials of the sea and of its bottom.
    water: Handle<StandardMaterial>,
    ground: Handle<StandardMaterial>,
}

impl Deep {
    pub fn new(water: Handle<StandardMaterial>, materials: &mut Assets<StandardMaterial>) -> Deep {
        Deep { under: false, water, ground: facets::matte(materials) }
    }
}

/// Part of the bottom around the viewer.
#[derive(Component)]
pub struct Bed;

/// Share of the light of the sky at a depth, which falls toward a least one.
fn skylight(depth: f32, least: f32) -> f32 {
    least + (1.0 - least) * (-depth / SKYLIGHT).exp()
}

/// Color of the water at a depth.
fn murk(look: &Look, light: f32, depth: f32) -> Rgb {
    scaled(mix(linear(look.ground.sea_deep), linear(look.ground.sea_bright), 0.6), light * skylight(depth, GLOOM[0]))
}

/// Changes light, haze and sky when the viewer goes below the surface or comes up again, and keeps the light in step with the depth.
pub fn submerge(
    view: Res<Viewpoint>, look: Res<Look>, hour: Res<Hour>, mut deep: ResMut<Deep>, mut materials: ResMut<Assets<StandardMaterial>>, (mut clear, mut ambient): (ResMut<ClearColor>, ResMut<GlobalAmbientLight>), mut fog: Query<&mut DistanceFog>, mut lights: Query<&mut DirectionalLight>,
    mut above: Query<&mut Visibility, Or<(With<Dome>, With<Cloud>, With<Backing>)>>,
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
    }
    clear.0 = day.fog.color;
    *ambient = day.ambient;
    fog.iter_mut().for_each(|mut f| *f = day.fog.clone());
    lights.iter_mut().for_each(|mut l| l.illuminance = day.sun);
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

/// Shows the bottom around a viewer under water, and takes it away above.
pub fn lay_bed(mut commands: Commands, view: Res<Viewpoint>, look: Res<Look>, session: Res<Session>, deep: Res<Deep>, mut meshes: ResMut<Assets<Mesh>>, beds: Query<(Entity, &Anchor), With<Bed>>) {
    let near = |at: DVec3| (at - view.0).with_y(0.0).abs().max_element() < MOVED * CELL;
    let under = view.0.y < 0.0;
    if under && beds.iter().any(|(_, anchor)| near(anchor.0)) || !under && beds.is_empty() {
        return;
    }
    beds.iter().for_each(|(bed, _)| commands.entity(bed).despawn());
    if !under {
        return;
    }
    let middle = (view.0 / CELL).round().with_y(0.0) * CELL;
    let mesh = meshes.add(bed(&session.world.terrain, &look, middle));
    commands.spawn((Bed, Mesh3d(mesh), MeshMaterial3d(deep.ground.clone()), Anchor(middle), Transform::default(), NotShadowCaster, NotShadowReceiver, DespawnOnExit(Screen::Mission)));
}

/// Facets of the ground below the sea around a place that lies on the grid of the cells.
fn bed(terrain: &Terrain, look: &Look, middle: DVec3) -> Mesh {
    let row = (2 * CELLS + 1) as usize;
    let point = |n: usize| {
        let (x, z) = ((n % row) as f64 * CELL - CELLS as f64 * CELL, (n / row) as f64 * CELL - CELLS as f64 * CELL);
        Vec3::new(x as f32, terrain.ground(middle.x + x, middle.z + z).min(1.0) as f32, z as f32)
    };
    let points: Vec<Vec3> = (0..row * row).map(point).collect();
    let sand = scaled(linear(look.ground.beach), 0.6);
    let mut f = Facets::default();
    for (i, k) in (0..row - 1).flat_map(|k| (0..row - 1).map(move |i| (i, k))) {
        let [a, b, c, d] = [(i, k), (i, k + 1), (i + 1, k + 1), (i + 1, k)].map(|(i, k)| points[k * row + i]);
        // The shade belongs to the place, so that the bottom stays the same while the viewer moves.
        let place = [(middle.x / CELL) as i64 + i as i64, (middle.z / CELL) as i64 + k as i64];
        let mut dice = Dice::at(place[0], place[1], 71);
        for t in if dice.roll() < 0.5 { [[a, b, c], [a, c, d]] } else { [[a, b, d], [b, c, d]] } {
            f.tri(t, scaled(sand, 1.0 + dice.between(-0.16, 0.16)));
        }
    }
    f.mesh()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_data::map::{Environment, Ground};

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
        app.add_systems(Update, (submerge, lay_bed));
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
        assert!(!shallow.2 && (shallow.3, deep.3) == (1, 1) && before.1 > shallow.1 && shallow.1 > deep.1);
        assert_ne!(format!("{:?}", before.0), format!("{:?}", deep.0));
        let water = app.world().resource::<Deep>().water.clone();
        let culled = |app: &App| app.world().resource::<Assets<StandardMaterial>>().get(&water).unwrap().cull_mode.is_some();
        assert!(!culled(&app));
        let after = seen(&mut app, sea + DVec3::Y * 20.0);
        assert_eq!(format!("{before:?}"), format!("{after:?}"));
        assert!(culled(&app));
    }

    #[test]
    fn the_bottom_follows_the_viewer_without_changing_its_shape() {
        let session = crate::session::tests::afloat();
        let corners = |middle: DVec3| {
            let mesh = bed(&session.world.terrain, &look(), middle);
            let points: Vec<DVec3> = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap().iter().map(|p| Vec3::from(*p).as_dvec3() + middle).collect();
            points.into_iter().map(|p| format!("{:.0} {:.0} {:.1}", p.x, p.z, p.y)).collect::<std::collections::BTreeSet<_>>()
        };
        let place = DVec3::new(-15_000.0, 0.0, 1000.0);
        let (a, b) = (corners(place), corners(place + DVec3::X * 4.0 * CELL));
        assert!(a.intersection(&b).count() > a.len() * 9 / 10, "{} of {}", a.intersection(&b).count(), a.len());
    }
}
