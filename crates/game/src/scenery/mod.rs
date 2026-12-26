//! Terrain, sea, sky, clouds and airfields of the map.

mod airfield;
mod facets;
mod ground;
mod sea;
mod sky;
mod tiles;

use crate::place::{Screen, Stage, place_anchors};
use crate::session::{Content, Session, begin};
use bevy::light::DirectionalLightShadowMap;
use bevy::prelude::*;
use kazakiri_data::map::{Environment, Ground};
pub use tiles::Pending;
use tiles::{Extent, Surface, Surfaces, stream};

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
            .insert_resource(DirectionalLightShadowMap { size: 2048 })
            .add_systems(OnEnter(Screen::Mission), (look, (sky::light, sky::dome, sky::clouds, airfield::spawn, surfaces)).chain().after(begin).run_if(resource_exists::<Session>))
            .add_systems(OnExit(Screen::Mission), |mut commands: Commands| {
                commands.remove_resource::<Surfaces>();
                commands.remove_resource::<Look>();
            })
            .add_systems(Update, ((stream, sky::surround).before(place_anchors), sky::move_dome, sea::move_backing).in_set(Stage::Place));
    }
}

fn look(mut commands: Commands, content: Res<Content>, session: Res<Session>) {
    let mission = &session.world.mission().mission;
    let map = &content.library.maps[&mission.map].value;
    commands.insert_resource(Look { environment: map.environment.changed(&mission.environment), ground: map.ground.clone() });
}

fn surfaces(mut commands: Commands, content: Res<Content>, session: Res<Session>, look: Res<Look>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let terrain = &session.world.terrain;
    let map = &content.library.maps[&session.world.mission().mission.map].value;
    let land = ground::Land::new(terrain.clone(), map, &look);
    let sea = sea::Sea::new(terrain.clone(), &look);
    let water = materials.add(StandardMaterial { perceptual_roughness: 0.5, reflectance: 0.28, ..default() });
    sea::spawn_backing(&mut commands, meshes.add(sea.backing()), water.clone());
    commands.insert_resource(Surfaces(vec![
        Surface::new(Extent::Map(terrain.half_size), 4, &look, facets::matte(&mut materials), move |square| land.mesh(square)),
        Surface::new(Extent::Endless, 6, &look, water, move |square| sea.mesh(square)),
    ]));
}
