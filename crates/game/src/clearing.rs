//! The room between the outside camera and the unit that it shows. Whatever else stands in it dissolves, so that the camera keeps its place and the player goes on aiming at the same point.

use crate::models::Posts;
use crate::place::Stage;
use crate::session::Session;
use crate::view::{Pose, View};
use bevy::asset::uuid_handle;
use bevy::prelude::*;
use bevy::render::render_resource::ShaderType;
use kazakiri_sim::Unit;
use kazakiri_sim::glam::{DQuat, DVec3};

const SHADER: Handle<Shader> = uuid_handle!("0b0d6b52-6a0f-4b0b-8f0c-6d1f2f7f5a10");
/// Half width of the room at the camera in metres.
const NEAR: f64 = 4.5;
/// Share of the width from the middle in which nothing at all is left.
const CORE: f32 = 0.6;
/// Size of the room at its end relative to the unit, whose length and height are seen from any side.
const SPARE: [f64; 2] = [1.1, 2.4];
/// Height of the floor above the camera, and that at the end above the lowest point of the unit, in metres.
const DEEP: f32 = -3.0;
const FOOT: f64 = 0.5;
/// Steps in which the room changes, relative to the distance of the unit, so that small movements of the camera leave the materials alone.
const STEP: f64 = 0.01;

/// Shape of the room in the space of the camera, as the shaders read it. The default has no room.
#[derive(Resource, ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct Clearing {
    end: Vec3,
    near: f32,
    size: Vec2,
    core: f32,
    floor: Vec2,
}

impl Clearing {
    /// Room before a unit at a place, as seen from a camera outside of it. It ends where the unit begins.
    fn before(unit: &Unit, position: DVec3, pose: &Pose) -> Clearing {
        let hull = &unit.kind.hull;
        let half = (hull.high - hull.low) / 2.0;
        let long = half.x.max(half.z);
        let to = pose.turn.inverse() * (position - pose.eye);
        let away = to.length();
        let share = (1.0 - long / away.max(0.1)).max(0.0);
        let step = |v: f64| ((v / (away * STEP)).round() * away * STEP) as f32;
        let end = to * share;
        let size = Vec2::new((long * SPARE[0] * share) as f32, (half.y * SPARE[1] * share) as f32).max(Vec2::ONE);
        let foot = step(position.y + hull.low.y + FOOT - pose.eye.y);
        Clearing { end: Vec3::new(step(end.x), step(end.y), step(end.z)), near: NEAR as f32, size, core: CORE, floor: Vec2::new(DEEP, foot) }
    }

    /// Share of a thing that is left at a place in the space of the camera and at a height above the camera.
    fn left(&self, place: Vec3, height: f32) -> f32 {
        if self.near == 0.0 {
            return 1.0;
        }
        let along = (place.dot(self.end) / self.end.length_squared().max(1e-3)).clamp(0.0, 1.0);
        let size = Vec2::splat(self.near).lerp(self.size, along);
        let away = (place - self.end * along) / size.extend(size.max_element());
        let below = 1.0 - smooth(0.0, 0.5, height - self.floor.x.lerp(self.floor.y, along));
        smooth(self.core, 1.0, away.length()).max(below)
    }

    /// Share that is left of the part of a unit that reaches farthest into the room.
    pub fn left_of(&self, unit: &Unit, (position, attitude): (DVec3, DQuat), pose: &Pose) -> f32 {
        const PLACES: usize = 16;
        let hull = &unit.kind.hull;
        if self.near == 0.0 || position.distance(pose.eye) > hull.reach() + self.end.length() as f64 + NEAR {
            return 1.0;
        }
        let left = |i: usize| {
            let at = pose.eye + pose.turn * (self.end * i as f32 / PLACES as f32).as_dvec3();
            let nearest = (attitude.inverse() * (at - position)).clamp(hull.low, hull.high);
            let from_eye = position + attitude * nearest - pose.eye;
            self.left((pose.turn.inverse() * from_eye).as_vec3(), from_eye.y as f32)
        };
        (0..=PLACES).map(left).fold(1.0, f32::min)
    }
}

/// Passes evenly from 0 to 1 between two values.
fn smooth(from: f32, to: f32, value: f32) -> f32 {
    let k = ((value - from) / (to - from)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

pub struct ClearingPlugin;

impl Plugin for ClearingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Clearing>().add_systems(Update, clear.after(Stage::View).before(Stage::Place));
        app.world_mut().resource_mut::<Assets<Shader>>().insert(SHADER.id(), Shader::from_wesl(include_str!("../assets/clearing.wesl"), "kazakiri/clearing.wesl")).unwrap();
    }
}

/// Clears the room for the camera of this frame. Nothing is cleared for a camera inside of the unit or without one.
fn clear(session: Option<Res<Session>>, view: Res<View>, posts: Res<Posts>, mut clearing: ResMut<Clearing>) {
    let room = session.and_then(|session| {
        let unit = view.unit(&session).filter(|_| !view.inside(&session, &posts))?;
        Some(Clearing::before(unit, session.shown(unit).0, &view.pose(&session, &posts)))
    });
    clearing.set_if_neq(room.unwrap_or_default());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::{afloat, ashore, flight};

    /// The view from behind of a session, and the room before the unit.
    fn behind(session: &Session) -> (Clearing, Pose, DVec3) {
        let unit = session.player().unwrap();
        let pose = View::behind(unit).pose(session, &Posts::default());
        let position = session.shown(unit).0;
        (Clearing::before(unit, position, &pose), pose, position)
    }

    #[test]
    fn the_way_to_the_unit_is_clear_and_the_unit_is_not() {
        for session in [ashore(), afloat(), flight()] {
            let (room, pose, position) = behind(&session);
            let unit = session.player().unwrap();
            let left = |p: DVec3| room.left((pose.turn.inverse() * (p - pose.eye)).as_vec3(), (p.y - pose.eye.y) as f32);
            let long = unit.kind.hull.high.z;
            assert_eq!([0.0, 0.2, 0.4].map(|k| left(pose.eye.lerp(position, k))), [0.0; 3], "{}", unit.name);
            assert!(left(position) > 0.9 && left(position + (position - pose.eye) * 0.5) == 1.0, "{} is not cleared itself", unit.name);
            let aside = pose.turn * DVec3::X;
            assert_eq!([-1.0, 1.0].map(|side| left(pose.eye + aside * side * NEAR * 1.05)), [1.0; 2], "beside the camera everything stays");
            assert_eq!([-1.0, 1.0].map(|side| left(position + aside * side * (long + 3.0))), [1.0; 2], "beside the unit everything stays");
            let foot = position.y + unit.kind.hull.low.y;
            assert_eq!([0.0, 0.5, 1.0].map(|k| left(pose.eye.lerp(position, k).with_y(foot.min(pose.eye.y - 4.0)))), [1.0; 3], "what the unit stands on stays");
        }
    }

    #[test]
    fn a_unit_vanishes_only_when_it_stands_in_the_way() {
        let session = ashore();
        let (room, pose, position) = behind(&session);
        let unit = session.player().unwrap();
        let left = |at: DVec3| room.left_of(unit, (at, unit.attitude), &pose);
        let back = (pose.eye - position).with_y(0.0).normalize();
        let distance = (pose.eye - position).with_y(0.0).length();
        let side = back.cross(DVec3::Y);
        assert_eq!(left(position + back * distance), 0.0, "the camera is inside");
        assert_eq!(left(position + back * distance * 0.75), 0.0, "it hides the unit");
        assert_eq!(left(position + back * (distance + 14.0)), 1.0, "it follows behind the camera");
        assert_eq!([-1.0, 1.0].map(|k| left(position + side * k * 9.0)), [1.0; 2], "it drives beside the unit");
        assert_eq!(left(position - back * 15.0), 1.0, "it drives ahead");
        assert_eq!(Clearing::default().left_of(unit, (position, unit.attitude), &pose), 1.0);
    }

    #[test]
    fn a_place_becomes_solid_evenly() {
        let (room, ..) = behind(&ashore());
        let seen: Vec<f32> = (0..=60).map(|i| room.left(Vec3::X * i as f32 * 0.1, 0.0)).collect();
        assert!(seen[0] == 0.0 && seen[60] == 1.0 && seen.windows(2).all(|w| (0.0..0.15).contains(&(w[1] - w[0]))), "{seen:?}");
    }
}
