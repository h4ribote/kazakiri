//! The camera.

use crate::place::{Origin, Screen, Stage, Viewpoint};
use crate::scenery::haze;
use crate::session::Session;
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::prelude::*;
use kazakiri_sim::glam::{DQuat, DVec3};

#[derive(Resource)]
pub struct View {
    pub cockpit: bool,
    /// Orientation of the outside camera, which trails behind that of the unit.
    pub chase: DQuat,
    /// Free look as yaw and pitch.
    pub look: Vec2,
    pub distance: f32,
}

impl Default for View {
    fn default() -> Self {
        View { cockpit: false, chase: DQuat::IDENTITY, look: Vec2::ZERO, distance: 27.0 }
    }
}

impl View {
    /// Turns the outside camera toward the attitude of the unit.
    pub fn trail(&mut self, attitude: DQuat, dt: f64) {
        self.chase = self.chase.slerp(attitude, 1.0 - (-3.5 * dt).exp()).normalize();
    }
}

pub struct ViewPlugin;

impl Plugin for ViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<View>().add_systems(OnEnter(Screen::Mission), reset.after(crate::session::begin)).add_systems(Update, show.in_set(Stage::View));
    }
}

fn reset(mut view: ResMut<View>, session: Option<Res<Session>>) {
    let attitude = session.as_ref().and_then(|s| s.player()).map_or(DQuat::IDENTITY, |u| u.attitude);
    *view = View { chase: attitude, ..default() };
}

pub fn camera() -> impl Bundle {
    (
        Camera3d::default(),
        Projection::from(PerspectiveProjection { fov: 62f32.to_radians(), near: 0.08, far: 120_000.0, ..default() }),
        Transform::default(),
        // Colors reach the screen as they are chosen, which suits flat facets and saves a full screen pass of color grading.
        (Tonemapping::None, DebandDither::Disabled),
        haze(),
        IsDefaultUiCamera,
    )
}

/// Places the camera and settles the origin of this frame.
pub fn show(time: Res<Time>, session: Res<Session>, mut view: ResMut<View>, mut viewpoint: ResMut<Viewpoint>, mut origin: ResMut<Origin>, camera: Single<(&mut Transform, &mut Projection), With<Camera3d>>) {
    let Some(unit) = session.player() else { return };
    let (position, attitude) = session.shown(unit);
    view.trail(attitude, time.delta_secs_f64());
    let (mut transform, mut projection) = camera.into_inner();
    let look = DQuat::from_rotation_y(view.look.x as f64) * DQuat::from_rotation_x(view.look.y as f64);
    let eye = unit.kind.model.as_ref().and_then(|m| m.mounts.get("eye")).filter(|_| view.cockpit);
    let (eye, turn, fov) = match eye {
        Some(mount) => (position + attitude * (mount.at - unit.kind.center), attitude * look, 66.0),
        None => {
            let turn = view.chase * look;
            let mut eye = position + turn * DVec3::new(0.0, 0.16, 1.0) * view.distance as f64;
            eye.y = eye.y.max(session.world.terrain.surface(eye.x, eye.z) + 1.5);
            (eye, turn, 58.0)
        }
    };
    viewpoint.0 = eye;
    if origin.is_far_from(eye) {
        origin.move_to(eye);
    }
    transform.translation = origin.local(eye);
    transform.rotation = turn.as_quat();
    if let Projection::Perspective(p) = &mut *projection {
        p.fov = f32::to_radians(fov);
    }
}
