//! Terrain, sea, sky, clouds, airfields, and the things and plants on the land.

mod airfield;
mod cover;
mod cuts;
mod deep;
mod facets;
mod fade;
mod gaze;
mod ground;
mod lost;
mod paint;
mod sea;
mod shapes;
mod sheet;
mod sky;
mod tiles;
mod trees;
mod wires;

use crate::clearing::Clearing;
use crate::place::{Screen, Stage, place_anchors};
use crate::session::{Content, Session, begin};
use crate::settings::Settings;
use bevy::light::DirectionalLightShadowMap;
use bevy::prelude::*;
use deep::Deep;
use fade::{CoverMaterial, Paints};
use kazakiri_data::map::{Environment, Ground};
use kazakiri_sim::glam::DVec3;
use kazakiri_terrain::Felled;
pub use airfield::{is_paved, lamps};
pub use lost::Changes;
pub use sky::Hour;
use std::sync::Arc;
pub use tiles::Pending;
use tiles::{Dress, Extent, Surface, Surfaces, stream, turn};
use wires::WireMaterial;

/// Layer of meshes that only the sun sees.
const SHADE_LAYER: usize = 1;

/// Trees of the running mission that lie on the ground. The picture follows when the set grows; a new mission begins with an empty one.
#[derive(Resource, Default)]
pub struct FallenTrees(pub Felled);

/// Things of the map that have fallen or were destroyed in the running mission. The picture follows when changes are noted; a new mission begins without any.
#[derive(Resource, Default)]
pub struct ChangedThings(pub Changes);

/// World position on the ground or on a target that is seen through a magnified sight. The land around it becomes as fine as near the camera.
#[derive(Resource, Default)]
pub struct Aimed(pub Option<DVec3>);

/// Appearance of the running mission: the map with the changes of the mission.
#[derive(Resource)]
struct Look {
    environment: Environment,
    ground: Ground,
}

pub struct SceneryPlugin;

impl Plugin for SceneryPlugin {
    fn build(&self, app: &mut App) {
        fade::add_shader(app);
        wires::add_shader(app);
        app.init_resource::<Pending>()
            .init_resource::<FallenTrees>()
            .init_resource::<ChangedThings>()
            .init_resource::<Aimed>()
            .init_resource::<Settings>()
            .init_resource::<Clearing>()
            .init_resource::<Hour>()
            .insert_resource(DirectionalLightShadowMap { size: 2048 })
            .add_systems(OnEnter(Screen::Mission), (look, (sky::light, sky::dome, sky::clouds, airfield::spawn, surfaces)).chain().after(begin).run_if(resource_exists::<Session>))
            .add_systems(OnExit(Screen::Mission), |mut commands: Commands| {
                commands.remove_resource::<Surfaces>();
                commands.remove_resource::<Paints>();
                commands.remove_resource::<Look>();
                commands.remove_resource::<Deep>();
                commands.insert_resource(FallenTrees::default());
                commands.insert_resource(ChangedThings::default());
                commands.insert_resource(Aimed::default());
            })
            .add_systems(Update, (((fade::settle, stream).chain(), sky::surround, deep::bed::lay, deep::specks::float).before(place_anchors), (sky::haze, deep::submerge).chain(), sky::move_dome, sky::stretch_shadows, sea::move_backing, turn, fade::clear, wires::clear).in_set(Stage::Place));
    }
}

fn look(mut commands: Commands, content: Res<Content>, session: Res<Session>) {
    let mission = &session.world.mission().mission;
    let map = &content.library.maps[&mission.map].value;
    commands.insert_resource(Look { environment: map.environment.changed(&mission.environment), ground: map.ground.clone() });
}

fn surfaces(
    mut commands: Commands, (content, session, look, settings): (Res<Content>, Res<Session>, Res<Look>, Res<Settings>), mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>, mut covers: ResMut<Assets<CoverMaterial>>,
    mut lines: ResMut<Assets<WireMaterial>>,
) {
    let terrain = &session.world.terrain;
    let land = ground::Land::new(terrain.clone(), &look);
    let sea = sea::Sea::new(terrain.clone(), &look);
    let water = materials.add(StandardMaterial { perceptual_roughness: 0.5, reflectance: 0.28, ..default() });
    sea::spawn_backing(&mut commands, meshes.add(sea.backing()), water.clone());
    commands.insert_resource(Deep::new(water.clone(), &mut materials));
    let map = || Extent::Map(terrain.half_size);
    let mut all = vec![Surface::new(map(), ground::LEVELS, &look, facets::matte(&mut materials), land), Surface::new(Extent::Endless, 0..=6, &look, water, sea).seen_from_below()];
    let (paints, stock, detail) = (Paints::new(&mut covers), Arc::new(cover::Stock::new(terrain.clone(), content.library.clone())), settings.detail);
    let shown = cover::Cover { stock: stock.clone(), floor: facets::scaled(facets::linear(look.ground.forest), 0.9), detail };
    all.push(Surface::new(map(), cover::FINEST..=cover::COARSEST, &look, Dress::Cover(paints.clone()), shown));
    all.push(Surface::new(map(), cover::SHADE_LEVEL..=cover::COARSEST, &look, Dress::Shade(paints.plain()), cover::Shade { stock, detail }));
    if !terrain.layout().wires.is_empty() {
        all.push(Surface::new(map(), 0..=cover::COARSEST, &look, Dress::Wires(lines.add(WireMaterial::default())), wires::Wires::new(terrain.clone())));
    }
    commands.insert_resource(paints);
    commands.insert_resource(Surfaces(all));
}
