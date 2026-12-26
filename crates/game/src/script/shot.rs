//! One picture of a mission or of another part of the interface.

use super::{Calm, Target, draw_into_image, follow, save_picture};
use crate::combat::aim;
use crate::hud::Show;
use crate::menu::Menu;
use crate::options::{Scene, Size};
use crate::place::{Phase, Stage};
use crate::scenery::Pending;
use crate::session::{Scripted, tick};
use crate::view::{Subject, View};
use bevy::prelude::*;
use bevy::render::view::screenshot::Screenshot;
use kazakiri_sim::glam::{DQuat, DVec3};
use std::path::PathBuf;

/// Length of the steps before the picture in seconds.
const STEP: f64 = 1.0 / 60.0;

/// Takes one picture without opening a window.
#[derive(Resource, Clone)]
pub struct ShotPlugin {
    pub folder: PathBuf,
    pub camera: Option<[f64; 5]>,
    pub follow: Option<String>,
    pub after: f64,
    pub scene: Scene,
    pub size: Size,
}

impl Plugin for ShotPlugin {
    fn build(&self, app: &mut App) {
        draw_into_image(app, self.size);
        app.insert_resource(Scripted).insert_resource(self.clone());
        app.world_mut().resource_mut::<Menu>().listing_problems = self.scene == Scene::Problems;
        app.add_systems(Update, (prepare.run_if(resource_exists::<State<Phase>>.and_then(in_state(Phase::Running)).and_then(run_once)), take).chain().after(Stage::Simulate).before(Stage::View));
    }
}

/// Lets the mission run up to the moment of the picture and arranges what it shows.
fn prepare(world: &mut World) {
    let shot = world.resource::<ShotPlugin>().clone();
    match shot.scene {
        Scene::Cockpit => world.resource_mut::<View>().cockpit = true,
        Scene::Sight => world.resource_mut::<View>().magnified = true,
        _ => {}
    }
    for _ in 0..(shot.after / STEP).round() as usize {
        // Turrets point where the picture will show it.
        if let Err(e) = world.run_system_cached(aim) {
            error!("{e}");
        }
        tick(world, STEP);
    }
    if let Some(name) = &shot.follow
        && !follow(world, name)
    {
        return;
    }
    if let Some([east, north, altitude, heading, pitch]) = shot.camera {
        world.resource_mut::<View>().subject = Subject::Place { eye: DVec3::new(east, altitude, -north), turn: DQuat::from_rotation_y(-heading.to_radians()) * DQuat::from_rotation_x(pitch.to_radians()) };
    }
    match shot.scene {
        Scene::Mission | Scene::Cockpit | Scene::Sight | Scene::Menu | Scene::Problems => {}
        Scene::Help => world.resource_mut::<Show>().help = true,
        Scene::Pause => world.resource_mut::<NextState<Phase>>().set(Phase::Paused),
        Scene::Result => world.resource_mut::<NextState<Phase>>().set(Phase::Result),
    }
}

fn take(mut commands: Commands, shot: Res<ShotPlugin>, phase: Option<Res<State<Phase>>>, target: Res<Target>, pending: Res<Pending>, saving: Query<(), With<Screenshot>>, mut calm: Local<Calm>, mut taken: Local<bool>, mut exit: MessageWriter<AppExit>) {
    let ready = if matches!(shot.scene, Scene::Menu | Scene::Problems) { phase.is_none() } else { phase.is_some_and(|p| *p != Phase::Loading) };
    if *taken {
        if saving.is_empty() {
            exit.write(AppExit::Success);
        }
    } else if ready && calm.lasts(&pending, 30) {
        save_picture(&mut commands, &target, shot.folder.join("shot.png"));
        *taken = true;
    }
}
