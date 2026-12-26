//! The camera.

use crate::place::{Origin, Screen, Stage, Viewpoint};
use crate::session::{Session, Tick};
use bevy::core_pipeline::core_3d::CORE_3D_DEPTH_FORMAT;
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::prelude::*;
use bevy::render::render_resource::{TextureFormat, WgpuFeatures};
use bevy::render::renderer::{RenderAdapter, RenderDevice};
use kazakiri_data::unit::Motion;
use kazakiri_data::unit::motion::Aircraft;
use kazakiri_sim::flight::facing;
use kazakiri_sim::glam::{DQuat, DVec3};
use kazakiri_sim::{Kind, Unit, UnitId};

/// What the camera shows.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Subject {
    #[default]
    Player,
    Unit(UnitId),
    Place {
        eye: DVec3,
        turn: DQuat,
    },
}

#[derive(Resource)]
pub struct View {
    pub subject: Subject,
    /// Shows the player's unit from its seat as long as it exists.
    pub cockpit: bool,
    /// Orientation of the outside camera, which trails behind that of the unit.
    pub chase: DQuat,
    /// Free look as yaw and pitch.
    pub look: Vec2,
    pub distance: f32,
    /// Last known pose of the shown unit, which outlasts it.
    pub last: (DVec3, DQuat),
}

impl Default for View {
    fn default() -> Self {
        View { subject: Subject::Player, cockpit: false, chase: DQuat::IDENTITY, look: Vec2::ZERO, distance: 27.0, last: (DVec3::ZERO, DQuat::IDENTITY) }
    }
}

/// Distance from which a wreck is watched.
const WRECK_DISTANCE: f32 = 48.0;

impl View {
    /// Shows the player's unit from behind.
    pub fn behind(unit: &Unit) -> View {
        View { chase: unit.attitude, last: (unit.position, unit.attitude), ..default() }
    }

    /// Shows a unit from behind, slightly to the side, at a distance that fits its size.
    pub fn follow(unit: &Unit) -> View {
        View { subject: Subject::Unit(unit.id), chase: level(unit.attitude), look: Vec2::new(0.75, -0.06), distance: extent(&unit.kind) as f32 * 1.1 + 7.0, last: (unit.position, unit.attitude), ..default() }
    }

    fn unit<'a>(&self, session: &'a Session) -> Option<&'a Unit> {
        match self.subject {
            Subject::Player => session.player(),
            Subject::Unit(id) => session.world.get(id),
            Subject::Place { .. } => None,
        }
    }

    /// Position of the pilot's eye relative to the center, while the camera sits there.
    pub fn seat(&self, session: &Session) -> Option<DVec3> {
        let unit = session.player().filter(|u| self.cockpit && self.subject == Subject::Player && u.alive())?;
        Some(eye(&unit.kind) - unit.kind.center)
    }

    /// Turns the outside camera toward the attitude of the unit, or toward the horizon around a wreck.
    fn trail(&mut self, session: &Session) {
        let goal = match self.unit(session) {
            Some(unit) => {
                self.last = session.shown(unit);
                if unit.alive() {
                    self.last.1
                } else {
                    self.distance = self.distance.max(WRECK_DISTANCE);
                    level(self.chase)
                }
            }
            None => level(self.chase),
        };
        self.chase = self.chase.slerp(goal, 1.0 - (-3.5 * session.elapsed).exp()).normalize();
    }
}

/// Attitude with the same heading and without pitch and roll.
fn level(attitude: DQuat) -> DQuat {
    facing((attitude * DVec3::NEG_Z).with_y(0.0).normalize_or(DVec3::NEG_Z))
}

/// Position of the pilot's eye in the coordinates of the model. Without the mount `eye` it is estimated from the dimensions.
fn eye(kind: &Kind) -> DVec3 {
    if let Some(mount) = kind.model.as_ref().and_then(|m| m.mounts.get("eye")) {
        return mount.at;
    }
    match &kind.def.motion {
        Motion::Aircraft(a) => canopy(a),
        _ => kind.center + DVec3::Y * kind.hull.high.y,
    }
}

/// Usual place of the seat, below the highest point of the front half.
fn canopy(a: &Aircraft) -> DVec3 {
    let nose = a.hull.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
    let top = a.hull.iter().filter(|p| p.z <= nose + *a.length / 2.0).map(|p| p.y).fold(a.center.y, f64::max);
    DVec3::new(0.0, (top - 0.5).max(a.center.y), nose + *a.length * 0.28)
}

/// Rough length of a unit in metres.
pub fn extent(kind: &Kind) -> f64 {
    match &kind.def.motion {
        Motion::Aircraft(a) => *a.length,
        Motion::Ship(s) => *s.length,
        Motion::Vehicle(v) => *v.length,
        Motion::Missile(_) => 5.0,
        Motion::Cloud(_) | Motion::Fixed(_) => 25.0,
    }
}

/// Wanted number of samples per pixel.
#[derive(Resource)]
pub struct Samples(pub u32);

/// Gives the camera the wanted number of samples. Every graphics processor has 1 and 4, but not all have 2.
fn smooth(samples: Option<Res<Samples>>, adapter: Option<Res<RenderAdapter>>, device: Option<Res<RenderDevice>>, mut cameras: Query<&mut Msaa, With<Camera3d>>) {
    let wanted = samples.map_or(4, |s| s.0);
    let has = |format| adapter.as_ref().is_some_and(|a| a.get_texture_format_features(format).flags.sample_count_supported(wanted));
    let special = device.is_some_and(|d| d.features().contains(WgpuFeatures::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES));
    let usable = wanted == 1 || (special && has(TextureFormat::Rgba8UnormSrgb) && has(CORE_3D_DEPTH_FORMAT));
    cameras.iter_mut().for_each(|mut m| *m = Msaa::from_samples(if usable { wanted } else { 4 }));
}

pub struct ViewPlugin;

impl Plugin for ViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<View>()
            .add_systems(PostStartup, smooth)
            .add_systems(OnEnter(Screen::Mission), reset.after(crate::session::begin))
            .add_systems(Tick, |session: Res<Session>, mut view: ResMut<View>| view.trail(&session))
            .add_systems(Update, show.in_set(Stage::View));
    }
}

fn reset(mut view: ResMut<View>, session: Option<Res<Session>>) {
    *view = session.as_ref().and_then(|s| s.player()).map(View::behind).unwrap_or_default();
}

pub fn camera() -> impl Bundle {
    (
        Camera3d::default(),
        Projection::from(PerspectiveProjection { fov: 62f32.to_radians(), near: 0.08, far: 120_000.0, ..default() }),
        Transform::default(),
        // Colors reach the screen as they are chosen, which suits flat facets and saves a full screen pass of color grading.
        (Tonemapping::None, DebandDither::Disabled),
        IsDefaultUiCamera,
    )
}

/// Places the camera and settles the origin of this frame.
fn show(session: Res<Session>, view: Res<View>, mut viewpoint: ResMut<Viewpoint>, mut origin: ResMut<Origin>, camera: Single<(&mut Transform, &mut Projection), With<Camera3d>>) {
    let (position, attitude) = view.unit(&session).map_or(view.last, |u| session.shown(u));
    let look = DQuat::from_rotation_y(view.look.x as f64) * DQuat::from_rotation_x(view.look.y as f64);
    let (eye, turn, fov) = match (view.subject, view.seat(&session)) {
        (Subject::Place { eye, turn }, _) => (eye, turn, 62.0),
        (_, Some(seat)) => (position + attitude * seat, attitude * look, 66.0),
        _ => {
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
    let (mut transform, mut projection) = camera.into_inner();
    transform.translation = origin.local(eye);
    transform.rotation = turn.as_quat();
    if let Projection::Perspective(p) = &mut *projection {
        p.fov = f32::to_radians(fov);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::{Anchor, place_anchors};
    use crate::session::tests::flight;
    use kazakiri_data::Library;
    use kazakiri_sim::Kinds;

    #[test]
    fn world_holds_still_when_the_origin_moves() {
        let mut app = App::new();
        let landmark = DVec3::new(300.0, 20.0, -4000.0);
        let mark = app.world_mut().spawn((Anchor(landmark), Transform::default())).id();
        let camera = app.world_mut().spawn((Camera3d::default(), Transform::default(), Projection::default())).id();
        app.init_resource::<Origin>().init_resource::<Viewpoint>().init_resource::<View>().insert_resource(flight());
        app.add_systems(Update, (|mut session: ResMut<Session>| session.advance(0.1), show, place_anchors).chain());
        let (mut moves, mut last) = (0, DVec3::ZERO);
        for i in 0..250 {
            app.update();
            let at = |e: Entity| app.world().get::<Transform>(e).unwrap().translation.as_dvec3();
            let eye = app.world().resource::<Viewpoint>().0;
            assert!((at(mark) - at(camera)).distance(landmark - eye) < 0.01, "the landmark jumps in frame {i}");
            let origin = app.world().resource::<Origin>().0;
            moves += (origin != last) as usize;
            last = origin;
        }
        assert!(moves > 3);
    }

    #[test]
    fn a_lost_unit_is_still_looked_at() {
        let mut session = flight();
        let mut view = View::behind(session.player().unwrap());
        view.cockpit = true;
        assert!(view.seat(&session).is_some());
        view.subject = Subject::Unit(UnitId(9999));
        view.last.0 = DVec3::new(1.0, 2.0, 3.0);
        session.advance(0.1);
        view.trail(&session);
        assert!(view.seat(&session).is_none() && view.last.0 == DVec3::new(1.0, 2.0, 3.0));
    }

    #[test]
    fn aircraft_without_an_eye_have_a_seat_below_their_canopy() {
        let library = Library::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        let kinds = Kinds::new(&library).unwrap();
        let kind = kinds.get(&"std:interceptor".into()).unwrap();
        let guess = canopy(&kind.aircraft.as_ref().unwrap().spec);
        assert!(guess.distance(eye(kind)) < 0.5, "{guess} instead of {}", eye(kind));
    }

    #[test]
    fn level_keeps_only_the_heading() {
        let banked = facing(DVec3::new(1.0, 0.8, 0.0)) * DQuat::from_rotation_z(1.2);
        assert!((level(banked) * DVec3::NEG_Z).distance(DVec3::X) < 1e-9);
        assert!((level(banked) * DVec3::Y).distance(DVec3::Y) < 1e-9);
    }
}
