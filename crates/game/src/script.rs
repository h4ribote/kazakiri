//! Missions without a player, for checking the display.

use crate::place::{Origin, Stage, Viewpoint};
use crate::scenery::Pending;
use crate::session::{Scripted, Session};
use crate::view;
use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use kazakiri_sim::STEP;
use kazakiri_sim::glam::{DQuat, DVec3};
use std::path::PathBuf;

#[derive(Resource)]
struct Shot {
    folder: PathBuf,
    image: Handle<Image>,
    camera: Option<[f64; 5]>,
    after: f64,
    frames: u32,
}

/// Renders one picture of a mission without opening a window.
pub struct ShotPlugin {
    pub folder: PathBuf,
    pub camera: Option<[f64; 5]>,
    pub after: f64,
}

impl Plugin for ShotPlugin {
    fn build(&self, app: &mut App) {
        let mut image = Image::new_target_texture(1280, 720, TextureFormat::Rgba8UnormSrgb, None);
        image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        let image = app.world_mut().resource_mut::<Assets<Image>>().add(image);
        app.insert_resource(Scripted).insert_resource(Shot { folder: self.folder.clone(), image: image.clone(), camera: self.camera, after: self.after, frames: 0 });
        app.add_systems(Startup, move |mut commands: Commands| {
            commands.spawn((view::camera(), RenderTarget::Image(image.clone().into())));
        });
        app.add_systems(Update, (take.in_set(Stage::Simulate), aim.in_set(Stage::View).after(view::show)));
    }
}

fn take(mut commands: Commands, mut shot: ResMut<Shot>, mut session: ResMut<Session>, pending: Res<Pending>, saving: Query<(), With<Screenshot>>, mut exit: MessageWriter<AppExit>) {
    if shot.frames == 0 {
        for _ in 0..(shot.after / STEP) as usize {
            session.world.step(&[]);
        }
        session.advance(STEP * 1.5);
    }
    // The scene and the terrain around the camera need some frames to arrive.
    shot.frames = if pending.0 > 0 && shot.frames > 3 { 3 } else { shot.frames + 1 };
    if shot.frames == 40 {
        commands.spawn(Screenshot::image(shot.image.clone())).observe(save_to_disk(shot.folder.join("shot.png")));
    }
    if shot.frames > 45 && saving.is_empty() {
        exit.write(AppExit::Success);
    }
}

/// Puts the camera at the place given on the command line.
fn aim(shot: Res<Shot>, mut viewpoint: ResMut<Viewpoint>, mut origin: ResMut<Origin>, mut camera: Single<&mut Transform, With<Camera3d>>) {
    let Some([east, north, altitude, heading, pitch]) = shot.camera else { return };
    let eye = DVec3::new(east, altitude, -north);
    viewpoint.0 = eye;
    origin.move_to(eye);
    camera.translation = origin.local(eye);
    camera.rotation = (DQuat::from_rotation_y(-heading.to_radians()) * DQuat::from_rotation_x(pitch.to_radians())).as_quat();
}
