//! One picture of a mission or of another part of the interface.

use super::{Calm, Target, draw_into_image, follow, save_picture};
use crate::atlas::{Atlas, unfold};
use crate::chart::Chart;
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
use kazakiri_sim::glam::{DQuat, DVec2, DVec3};
use std::path::PathBuf;

/// Length of the steps before the picture in seconds.
const STEP: f64 = 1.0 / 60.0;

/// Takes one picture without opening a window.
#[derive(Resource, Clone)]
pub struct ShotPlugin {
    pub folder: PathBuf,
    pub camera: Option<[f64; 5]>,
    /// Angles to the right and up in degrees, and the magnification in a cockpit; on the map kilometres to the east and north.
    pub look: Option<[f32; 3]>,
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
    let mut view = world.resource_mut::<View>();
    match shot.scene {
        Scene::Cockpit => view.cockpit = true,
        Scene::Panel => (view.cockpit, view.at_panel, view.bent) = (true, true, 1.0),
        Scene::Sight => view.magnified = true,
        _ => {}
    }
    if let Some([right, up, magnification]) = shot.look.filter(|_| shot.scene != Scene::Map) {
        (view.look, view.closeness) = (Vec2::new(-right, up).map(f32::to_radians), magnification);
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
        Scene::Map => {
            world.resource_mut::<Show>().large_map = true;
            if let Err(e) = world.run_system_cached(unfold) {
                error!("{e}");
            }
            if let Some([east, north, magnification]) = shot.look {
                world.resource_mut::<Atlas>().look(DVec2::new(east as f64, -north as f64) * 1000.0, magnification as f64);
            }
        }
        Scene::Mission | Scene::Cockpit | Scene::Panel | Scene::Sight | Scene::Menu | Scene::Problems => {}
        Scene::Help => world.resource_mut::<Show>().help = true,
        Scene::Pause => world.resource_mut::<NextState<Phase>>().set(Phase::Paused),
        Scene::Result => world.resource_mut::<NextState<Phase>>().set(Phase::Result),
    }
}

fn take(mut commands: Commands, shot: Res<ShotPlugin>, phase: Option<Res<State<Phase>>>, target: Res<Target>, (pending, chart): (Res<Pending>, Res<Chart>), saving: Query<(), With<Screenshot>>, mut calm: Local<Calm>, mut taken: Local<bool>, mut exit: MessageWriter<AppExit>) {
    let ready = match shot.scene {
        Scene::Menu | Scene::Problems => phase.is_none(),
        Scene::Map => chart.is_done(),
        _ => phase.is_some_and(|p| *p != Phase::Loading),
    };
    if *taken {
        if saving.is_empty() {
            exit.write(AppExit::Success);
        }
    } else if ready && calm.lasts(&pending, 30) {
        save_picture(&mut commands, &target, shot.folder.join("shot.png"));
        *taken = true;
    }
}
