//! Terrain, sea, sky, clouds and airfields of the map.

mod airfield;
mod cuts;
mod facets;
mod gaze;
mod ground;
mod paint;
mod sea;
mod sheet;
mod sky;
mod tiles;
mod trees;

use crate::place::{Screen, Stage, place_anchors};
use crate::session::{Content, Session, begin};
use bevy::light::DirectionalLightShadowMap;
use bevy::prelude::*;
use kazakiri_data::map::{Environment, Ground};
use kazakiri_sim::glam::DVec3;
use kazakiri_terrain::Felled;
pub use tiles::Pending;
use tiles::{Extent, Surface, Surfaces, stream};

/// Trees of the running mission that lie on the ground. The picture follows when the set grows; a new mission begins with an empty one.
#[derive(Resource, Default)]
pub struct FallenTrees(pub Felled);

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
        app.init_resource::<Pending>()
            .init_resource::<FallenTrees>()
            .init_resource::<Aimed>()
            .insert_resource(DirectionalLightShadowMap { size: 2048 })
            .add_systems(OnEnter(Screen::Mission), (look, (sky::light, sky::dome, sky::clouds, airfield::spawn, surfaces)).chain().after(begin).run_if(resource_exists::<Session>))
            .add_systems(OnExit(Screen::Mission), |mut commands: Commands| {
                commands.remove_resource::<Surfaces>();
                commands.remove_resource::<Look>();
                commands.insert_resource(FallenTrees::default());
                commands.insert_resource(Aimed::default());
            })
            .add_systems(Update, ((stream, sky::surround).before(place_anchors), sky::move_dome, sea::move_backing).in_set(Stage::Place));
    }
}

fn look(mut commands: Commands, content: Res<Content>, session: Res<Session>) {
    let mission = &session.world.mission().mission;
    let map = &content.library.maps[&mission.map].value;
    commands.insert_resource(Look { environment: map.environment.changed(&mission.environment), ground: map.ground.clone() });
}

fn surfaces(mut commands: Commands, session: Res<Session>, look: Res<Look>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let terrain = &session.world.terrain;
    let land = ground::Land::new(terrain.clone(), &look);
    let sea = sea::Sea::new(terrain.clone(), &look);
    let water = materials.add(StandardMaterial { perceptual_roughness: 0.5, reflectance: 0.28, ..default() });
    sea::spawn_backing(&mut commands, meshes.add(sea.backing()), water.clone());
    commands.insert_resource(Surfaces(vec![
        Surface::new(Extent::Map(terrain.half_size), ground::LEVELS, &look, facets::matte(&mut materials), land),
        Surface::new(Extent::Endless, 0..=6, &look, water, sea),
    ]));
}
