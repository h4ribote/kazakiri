//! The camera. Behind an aircraft it trails the attitude; around a ship or a vehicle it looks where the mouse looks, whatever the hull does.

use crate::hands::Handling;
use crate::models::Posts;
use crate::place::{Origin, Screen, Stage, Viewpoint};
use crate::scenery::Aimed;
use crate::session::{Session, Tick, begin, boarded};
use bevy::core_pipeline::core_3d::CORE_3D_DEPTH_FORMAT;
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::prelude::*;
use bevy::render::render_resource::{TextureFormat, WgpuFeatures};
use bevy::render::renderer::{RenderAdapter, RenderDevice};
use kazakiri_data::unit::{Class, Motion};
use kazakiri_data::{Instrument, Model};
use kazakiri_sim::flight::facing;
use kazakiri_sim::glam::{DQuat, DVec2, DVec3};
use kazakiri_sim::{Kind, Unit, UnitId};
use kazakiri_terrain::Terrain;
use std::f32::consts::{PI, TAU};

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
    /// The view keeps its direction in the world, as on ships and vehicles. `chase` then stays at north.
    pub free: bool,
    /// Yaw and pitch relative to the unit, or in the world if the view is free.
    pub look: Vec2,
    /// Looks through the sight.
    pub magnified: bool,
    pub power: f32,
    pub distance: f32,
    /// Shortest and longest distance that the player can choose.
    pub reach: [f32; 2],
    /// Height of the outside camera above the middle of the unit at least, so that the view passes above the unit.
    pub lift: f64,
    /// Last known pose of the shown unit, which outlasts it.
    pub last: (DVec3, DQuat),
    /// Part of the lean of the hull that a free view from inside shares.
    pub lean: f64,
    /// Magnification of the view from the cockpit of an aircraft.
    pub closeness: f32,
    /// The pilot looks at the instrument panel, and how far the head has come from its rest at 0 to there at 1.
    pub at_panel: bool,
    pub bent: f32,
    /// Heading of a helicopter or a drone up to which a free view has gone along with its turns, as a yaw like that of `look`. A seat before instruments is fixed to the airframe, as in an aircraft.
    pub heading: Option<f32>,
    /// Place on which a stabilized camera stays.
    pub anchor: Option<DVec3>,
    /// The unit is a submarine below periscope depth, and the outside camera goes there with it.
    pub under: bool,
}

impl Default for View {
    fn default() -> Self {
        View { subject: Subject::Player, cockpit: false, chase: DQuat::IDENTITY, free: false, look: Vec2::ZERO, magnified: false, power: 6.0, distance: 27.0, reach: [14.0, 160.0], lift: 0.0, last: (DVec3::ZERO, DQuat::IDENTITY), lean: 0.0, closeness: 1.0, at_panel: false, bent: 0.0, heading: None, anchor: None, under: false }
    }
}

/// Distance from which a wreck is watched.
const WRECK_DISTANCE: f32 = 48.0;
/// Opening angles of the camera outside and inside in degrees.
const OUTSIDE: f32 = 58.0;
const INSIDE: f32 = 66.0;
/// Opening angles in degrees of the view over working instruments, at rest and at the panel, and how far the lower edge of the picture then lies above and below the lowest instrument.
const REST: f64 = 62.0;
const PANEL: f64 = 32.0;
const CUT: f64 = 1.5;
const SPARE: f64 = 5.0;
/// Strongest magnification of the view from a cockpit.
const CLOSEST: f32 = 2.5;
/// Distance in metres by which the head moves to the side when the pilot looks there, and time in seconds in which it goes most of the way to the panel.
const SIDESTEP: f64 = 0.08;
const BEND: f32 = 0.12;
/// Weakest and strongest magnification of the sight.
const POWERS: [f32; 2] = [4.0, 8.0];
/// Pitch of a free view at first, of the same with a drone, which looks for something on the ground, and of the view that flies along behind a unit with a stick.
const LEVEL: f32 = -0.02;
const SCOUTS: f32 = -0.2;
const AHEAD: f32 = -0.06;
/// Distance to which the line of sight is followed.
const FARTHEST: f64 = 30_000.0;
/// Distance of the outside camera from the surface and from the ground at least.
const CLEARANCE: f64 = 1.5;

/// Place, direction and opening angle in degrees of the camera.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub eye: DVec3,
    pub turn: DQuat,
    pub fov: f32,
    /// Angle in radians by which the middle of the picture lies above the line along which the player aims. It is negative before a panel, toward which the head bends.
    pub bow: f64,
}

impl Pose {
    pub fn forward(&self) -> DVec3 {
        self.turn * DVec3::NEG_Z
    }

    /// Direction in which the player aims with a free view.
    pub fn aim(&self) -> DVec3 {
        self.turn * DQuat::from_rotation_x(-self.bow) * DVec3::NEG_Z
    }
}

/// First place on land or water along a line that begins at a distance from a point. A line that begins under water ends on the ground or at the surface, and one that meets nothing ends far away.
fn meets(terrain: &Terrain, from: DVec3, along: DVec3, start: f64) -> DVec3 {
    let below = |way: f64| {
        let p = from + along * way;
        if from.y < 0.0 { p.y >= 0.0 || p.y <= terrain.ground(p.x, p.z) } else { p.y <= terrain.surface(p.x, p.z) }
    };
    let mut way = start;
    while way < FARTHEST && (along.y < 0.0 || from.y + along.y * way < terrain.top) {
        let next = way + 1.0 + way * 0.01;
        if below(next) {
            let (mut near, mut far) = (way, next);
            for _ in 0..16 {
                let middle = (near + far) / 2.0;
                if below(middle) { far = middle } else { near = middle }
            }
            return from + along * far;
        }
        way = next;
    }
    from + along * FARTHEST
}

/// Distance from the middle of a contact within which a line of sight meets something of its class.
fn breadth(class: Class) -> f64 {
    match class {
        Class::Ship => 40.0,
        Class::Submarine => 30.0,
        Class::Structure => 15.0,
        Class::Aircraft => 10.0,
        Class::Vehicle => 4.0,
        Class::Missile | Class::Torpedo | Class::Mine | Class::Shell | Class::Decoy => 0.0,
    }
}

/// Yaw and pitch of a direction in the world.
fn angles(direction: DVec3) -> Vec2 {
    let d = direction.normalize_or(DVec3::NEG_Z);
    DVec2::new((-d.x).atan2(-d.z), d.y.asin()).as_vec2()
}

impl View {
    /// Shows the player's unit from behind.
    pub fn behind(unit: &Unit) -> View {
        let last = (unit.position, unit.attitude);
        if Handling::of(&unit.kind) == Handling::Aircraft {
            return View { chase: unit.attitude, last, ..default() };
        }
        let size = extent(&unit.kind);
        let ahead = angles(unit.forward().with_y(0.0));
        // The highest equipment tells how far masts rise above the hull.
        let top = unit.kind.model.iter().flat_map(|m| m.mounts.values()).map(|m| m.at.y - unit.kind.center.y).fold(unit.kind.hull.high.y, f64::max);
        let handling = Handling::of(&unit.kind);
        let (flies, down) = (handling.is_in_the_air(), if handling == Handling::Drone { SCOUTS } else { LEVEL });
        let heading = flies.then_some(ahead.x);
        // The player looks over the rotor or the wings at what lies on the ground ahead.
        let top = if flies { top + size * 0.15 } else { top };
        View { free: true, look: Vec2::new(ahead.x, down), distance: size as f32 * 1.1 + 7.0, reach: [size as f32 * 0.6 + 4.0, size as f32 * 4.0 + 30.0], lift: top * 1.1 + size * 0.06, last, heading, under: !unit.raises_masts(), ..default() }
    }

    /// Follows the heading of the unit, and turns the free view with it if wanted. The sight never turns.
    pub fn go_along(&mut self, session: &Session, turns: bool) {
        let Some((before, unit)) = self.heading.zip(session.player().filter(|u| u.alive())) else { return };
        let now = angles((session.shown(unit).1 * DVec3::NEG_Z).with_y(0.0)).x;
        if turns && !self.magnified {
            self.turn(Vec2::new(before - now, 0.0));
        }
        self.heading = Some(now);
    }

    /// Keeps the free view from now on at the place in its middle, while the unit moves. The sky gives only a direction.
    pub fn stay(&mut self, session: &Session, posts: &Posts) {
        let place = self.gaze(session, posts);
        self.anchor = Some(place).filter(|p| p.distance(self.pose(session, posts).eye) < FARTHEST - 1.0);
    }

    /// Brings the free view back behind the nose of the unit during a time in seconds.
    pub fn look_ahead(&mut self, seconds: f32) {
        let Some(heading) = self.heading else { return };
        let off = (self.look.x - heading + PI).rem_euclid(TAU) - PI;
        let left = (-6.0 * seconds).exp();
        self.look = Vec2::new(heading + off * left, AHEAD + (self.look.y - AHEAD) * left);
    }

    /// Shows a unit from behind, slightly to the side, at a distance that fits its size.
    pub fn follow(unit: &Unit) -> View {
        View { subject: Subject::Unit(unit.id), chase: level(unit.attitude), look: Vec2::new(0.75, -0.06), distance: extent(&unit.kind) as f32 * 1.1 + 7.0, last: (unit.position, unit.attitude), under: !unit.raises_masts(), ..default() }
    }

    pub fn turn(&mut self, delta: Vec2) {
        let look = self.look - delta;
        // A free view goes around without an end, and numbers of the usual size keep their precision.
        let yaw = if self.free { (look.x + PI).rem_euclid(TAU) - PI } else { look.x };
        self.look = Vec2::new(yaw, look.y.clamp(-1.4, 1.4));
    }

    /// Changes the magnification of the sight or of the view from an aircraft, or outside of them the distance.
    pub fn zoom(&mut self, lines: f32) {
        if self.magnified {
            self.power = (self.power * (1.0 + lines * 0.1)).clamp(POWERS[0], POWERS[1]);
        } else if self.cockpit && (!self.free || self.heading.is_some()) {
            self.closeness = (self.closeness * (1.0 + lines * 0.1)).clamp(1.0, CLOSEST);
        } else {
            self.distance = (self.distance * (1.0 - lines * 0.1)).clamp(self.reach[0], self.reach[1]);
        }
    }

    /// Moves the head on toward the panel or back during a time in seconds.
    pub fn bend(&mut self, seconds: f32) {
        let goal = self.at_panel as u8 as f32;
        self.bent = goal + (self.bent - goal) * (-seconds / BEND).exp();
        if (self.bent - goal).abs() < 1e-3 {
            self.bent = goal;
        }
    }

    /// Whether the player sits before working instruments, which then replace the flat displays.
    pub fn has_instruments(&self, session: &Session) -> bool {
        let equipped = |u: &&Unit| u.alive() && (u.flight().is_some() || u.hover().is_some()) && u.kind.model.as_ref().is_some_and(|m| !m.instruments.is_empty());
        self.cockpit && !self.magnified && self.subject == Subject::Player && session.player().filter(equipped).is_some()
    }

    /// Changes the place of the camera. A free view goes on showing the same place in its middle.
    pub fn move_eye(&mut self, session: &Session, posts: &Posts, change: impl FnOnce(&mut View)) {
        let place = self.gaze(session, posts);
        change(self);
        if self.free && place.distance(self.last.0) > self.distance as f64 * 2.0 {
            self.face(place, session, posts);
        }
    }

    /// Turns a free view so that a place lies in the middle. The outside camera moves with the turn, which takes some rounds.
    pub fn face(&mut self, place: DVec3, session: &Session, posts: &Posts) {
        for _ in 0..4 {
            self.look = angles(place - self.pose(session, posts).eye);
        }
    }

    /// Place in the middle of the picture: on land, on water, or on a contact that is seen there.
    pub fn gaze(&self, session: &Session, posts: &Posts) -> DVec3 {
        let pose = self.pose(session, posts);
        let along = pose.aim();
        // From outside only what lies beyond the unit is looked at.
        let start = if self.inside(session, posts) { 0.0 } else { self.distance as f64 };
        let surface = meets(&session.world.terrain, pose.eye, along, start);
        let now = session.time();
        let hits = session.world.known(session.world.player()).iter().filter_map(|c| {
            let offset = c.at(now) - pose.eye;
            let way = offset.dot(along);
            (way > start && (offset - along * way).length() < breadth(c.class)).then_some(way)
        });
        pose.eye + along * hits.fold(surface.distance(pose.eye), f64::min)
    }

    pub fn pose(&self, session: &Session, posts: &Posts) -> Pose {
        if let Subject::Place { eye, turn } = self.subject {
            return Pose { eye, turn, fov: 62.0, bow: 0.0 };
        }
        let (position, attitude) = self.unit(session).map_or(self.last, |u| session.shown(u));
        let look = DQuat::from_rotation_y(self.look.x as f64) * DQuat::from_rotation_x(self.look.y as f64);
        let surface = |p: DVec3| session.world.terrain.surface(p.x, p.z);
        let magnified = |fov: f32| if self.magnified { 2.0 * ((fov / 2.0).to_radians().tan() / self.power).atan().to_degrees() } else { fov };
        if let Some(post) = self.post(session, posts) {
            let mut eye = position + attitude * post;
            let seated = self.heading.filter(|_| self.has_instruments(session));
            if !self.free || seated.is_some() {
                let aside = (self.look.x - seated.unwrap_or(0.0)) as f64;
                let look = DQuat::from_rotation_y(aside) * DQuat::from_rotation_x(self.look.y as f64);
                eye += attitude * DVec3::X * -aside.sin() * SIDESTEP;
                let model = session.player().and_then(|u| u.kind.model.as_ref()).filter(|_| self.has_instruments(session));
                let [fov, pitch] = model.map_or([INSIDE as f64, 0.0], |m| {
                    let [rest, panel] = stances(m);
                    [0, 1].map(|i| rest[i] + (panel[i] - rest[i]) * self.bent as f64)
                });
                let bow = pitch.to_radians();
                return Pose { eye, turn: attitude * look * DQuat::from_rotation_x(bow), fov: fov as f32 / self.closeness, bow };
            }
            eye.y = eye.y.max(surface(eye) + 0.4);
            let lean = if self.magnified { 0.0 } else { self.lean };
            return Pose { eye, turn: look * DQuat::from_rotation_z(lean), fov: if self.magnified { magnified(OUTSIDE) } else { INSIDE / self.closeness }, bow: 0.0 };
        }
        let turn = self.chase * look;
        let distance = self.distance as f64;
        let mut eye = position + turn * DVec3::new(0.0, (0.16 * distance).max(self.lift), distance);
        eye.y = if self.under { eye.y.max(session.world.terrain.ground(eye.x, eye.z) + CLEARANCE).min(-CLEARANCE) } else { eye.y.max(surface(eye) + CLEARANCE) };
        Pose { eye, turn, fov: magnified(OUTSIDE), bow: 0.0 }
    }

    /// Unit that is shown, as long as it exists.
    pub fn unit<'a>(&self, session: &'a Session) -> Option<&'a Unit> {
        match self.subject {
            Subject::Player => session.player(),
            Subject::Unit(id) => session.world.get(id),
            Subject::Place { .. } => None,
        }
    }

    /// Place of the camera relative to the center of the player's unit, while it sits there. Without a place for a sight or a seat the magnified view stays outside. Under water only a periscope above the surface is such a place.
    fn post(&self, session: &Session, posts: &Posts) -> Option<DVec3> {
        let unit = session.player().filter(|u| (self.cockpit || self.magnified) && self.subject == Subject::Player && u.alive())?;
        let [eye, sight] = posts.of(unit);
        if unit.submerged() {
            return sight.filter(|s| unit.place(*s).y > 0.0);
        }
        sight.filter(|_| self.magnified).or(eye).or_else(|| self.cockpit.then(|| estimate(&unit.kind)))
    }

    /// Whether the camera sits in the player's unit.
    pub fn inside(&self, session: &Session, posts: &Posts) -> bool {
        self.post(session, posts).is_some()
    }

    /// Turns the outside camera toward the attitude of the unit, or toward the horizon around a wreck.
    fn trail(&mut self, session: &Session) {
        let goal = match self.unit(session) {
            Some(unit) => {
                self.last = session.shown(unit);
                self.under = !unit.raises_masts();
                if unit.alive() {
                    self.last.1
                } else {
                    self.distance = self.distance.max(WRECK_DISTANCE);
                    level(self.chase)
                }
            }
            None => level(self.chase),
        };
        if self.free {
            let up = DQuat::from_rotation_y(-self.look.x as f64) * self.last.1 * DVec3::Y;
            self.lean += (-0.3 * up.x.atan2(up.y) - self.lean) * (1.0 - (-2.5 * session.elapsed).exp());
        } else {
            self.chase = self.chase.slerp(goal, 1.0 - (-3.5 * session.elapsed).exp()).normalize();
        }
    }
}

/// Opening angle and pitch in degrees of the view from the seat of a model with instruments, at rest and at the panel. At rest the sky and the instruments share the picture, however deep the panel reaches.
fn stances(model: &Model) -> [[f64; 2]; 2] {
    let eye = model.mounts.get("eye").map_or(DVec3::ZERO, |m| m.at);
    let ahead = model.instruments.values().filter(|i| !matches!(i, Instrument::HeadUp(_))).map(|i| i.face()).filter(|f| f.at.z < eye.z);
    let lowest = ahead.map(|f| f.at - f.up * f.half[1] - eye).map(|way| (-way.y).atan2(-way.z).to_degrees()).fold(0.0, f64::max);
    let rest = (REST / 2.0 - CUT - lowest).clamp(-14.0, -5.0);
    [[REST, rest], [PANEL, (PANEL / 2.0 - SPARE - lowest).clamp(-50.0, rest)]]
}

/// Attitude with the same heading and without pitch and roll.
fn level(attitude: DQuat) -> DQuat {
    facing((attitude * DVec3::NEG_Z).with_y(0.0).normalize_or(DVec3::NEG_Z))
}

/// Position of the seat relative to the center of a unit whose model has no mount `eye`, estimated from the dimensions.
fn estimate(kind: &Kind) -> DVec3 {
    match &kind.def.motion {
        Motion::Aircraft(a) => canopy(&a.hull, *a.length, a.center) - kind.center,
        Motion::Helicopter(h) => canopy(&h.hull, extent(kind), h.center) - kind.center,
        _ => DVec3::Y * (kind.hull.high.y + 0.5),
    }
}

/// Usual place of the seat in a hull of a length, below the highest point of the front half.
fn canopy(hull: &[DVec3], length: f64, center: DVec3) -> DVec3 {
    let nose = hull.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
    let top = hull.iter().filter(|p| p.z <= nose + length / 2.0).map(|p| p.y).fold(center.y, f64::max);
    DVec3::new(0.0, (top - 0.5).max(center.y), nose + length * 0.28)
}

/// Rough length of a unit in metres.
pub fn extent(kind: &Kind) -> f64 {
    match &kind.def.motion {
        Motion::Aircraft(a) => *a.length,
        Motion::Helicopter(_) => kind.hull.high.z - kind.hull.low.z,
        Motion::Ship(s) => *s.length,
        Motion::Vehicle(v) => *v.length,
        Motion::Missile(_) | Motion::Torpedo(_) | Motion::Buoy(_) => 5.0,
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
            .init_resource::<Gaze>()
            .add_systems(PostStartup, smooth)
            .add_systems(OnEnter(Screen::Mission), reset.after(begin))
            .add_systems(Tick, (change_unit.run_if(boarded), |session: Res<Session>, mut view: ResMut<View>| view.trail(&session)).chain())
            .add_systems(Update, show.in_set(Stage::View));
    }
}

/// Moves the camera to the unit that the player has taken over. Whoever sat inside sits inside again.
fn change_unit(mut view: ResMut<View>, session: Res<Session>) {
    if view.subject == Subject::Player
        && let Some(unit) = session.player()
    {
        *view = View { cockpit: view.cockpit, ..View::behind(unit) };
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

/// Place that the last picture has shown in its middle, for guns and displays. Only a free view looks for one.
#[derive(Resource, Default)]
pub struct Gaze(pub DVec3);

/// Places the camera and settles the origin of this frame. A sight also tells the scenery at what it looks, unless that is the sky.
fn show(session: Res<Session>, mut view: ResMut<View>, posts: Res<Posts>, mut viewpoint: ResMut<Viewpoint>, (mut gaze, mut aimed): (ResMut<Gaze>, ResMut<Aimed>), mut origin: ResMut<Origin>, camera: Single<(&mut Transform, &mut Projection), With<Camera3d>>) {
    if let Some(place) = view.anchor {
        view.face(place, &session, &posts);
    }
    let Pose { eye, turn, fov, .. } = view.pose(&session, &posts);
    if view.free {
        gaze.0 = view.gaze(&session, &posts);
    }
    aimed.0 = Some(gaze.0).filter(|place| view.free && view.magnified && place.distance(eye) < FARTHEST - 1.0);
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
        let mut app = crate::tests::app();
        let landmark = DVec3::new(300.0, 20.0, -4000.0);
        let mark = app.world_mut().spawn((Anchor(landmark), Transform::default())).id();
        let camera = app.world_mut().spawn((Camera3d::default(), Transform::default(), Projection::default())).id();
        app.init_resource::<Origin>().init_resource::<Viewpoint>().init_resource::<View>().init_resource::<Posts>().init_resource::<Aimed>().init_resource::<Gaze>().insert_resource(flight());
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
        let posts = Posts::default();
        assert!(view.inside(&session, &posts));
        view.subject = Subject::Unit(UnitId(9999));
        view.last.0 = DVec3::new(1.0, 2.0, 3.0);
        session.advance(0.1);
        view.trail(&session);
        assert!(!view.inside(&session, &posts) && view.last.0 == DVec3::new(1.0, 2.0, 3.0));
    }

    #[test]
    fn a_free_view_keeps_its_place_when_the_camera_moves() {
        let session = crate::session::tests::afloat();
        let posts = Posts::default();
        let mut view = View::behind(session.player().unwrap());
        view.look.y = -0.02;
        view.turn(Vec2::new(-2.0, 0.0));
        let place = view.gaze(&session, &posts);
        assert!(place.y.abs() < 0.1 && place.distance(view.last.0) > 800.0, "{place}");
        for (cockpit, magnified) in [(true, false), (true, true), (false, false), (false, true), (false, false)] {
            view.move_eye(&session, &posts, |v| (v.cockpit, v.magnified) = (cockpit, magnified));
            let pose = view.pose(&session, &posts);
            let error = pose.forward().angle_between(place - pose.eye);
            assert!(error < 1e-3 && (pose.eye.distance(view.last.0) < 50.0) == (cockpit || magnified), "{error} rad from {}", pose.eye);
        }
        view.magnified = true;
        assert!((4.0..8.1).contains(&(OUTSIDE / view.pose(&session, &posts).fov)));
    }

    #[test]
    fn the_camera_stays_above_the_surface() {
        let session = crate::session::tests::afloat();
        let mut view = View::behind(session.player().unwrap());
        for pitch in [-1.4, -0.5, 0.0, 0.6, 1.4] {
            view.look.y = pitch;
            for yaw in 0..12 {
                view.look.x = yaw as f32 * 0.5;
                let eye = view.pose(&session, &Posts::default()).eye;
                assert!(eye.y >= session.world.terrain.surface(eye.x, eye.z) + 1.0, "{eye} at {pitch}");
                // Behind a submarine that has gone down, it stays between the ground and the surface.
                let below = View { under: true, last: view.last, ..View::behind(session.player().unwrap()) };
                let eye = View { look: view.look, ..below }.pose(&session, &Posts::default()).eye;
                let ground = session.world.terrain.ground(eye.x, eye.z);
                assert!(eye.y <= -1.0 && eye.y > ground + 1.0, "{eye} above {ground} at {pitch}");
            }
        }
    }

    #[test]
    fn lines_under_water_end_at_the_ground_or_the_surface() {
        let session = flight();
        let terrain = &session.world.terrain;
        let from = DVec3::new(-30_000.0, -20.0, 30_000.0);
        let [up, down] = [0.1, -0.1].map(|y| meets(terrain, from, DVec3::new(0.6, y, -0.8).normalize(), 0.0));
        assert!(up.y.abs() < 0.1 && (down.y - terrain.ground(down.x, down.z)).abs() < 0.1 && down.y < -40.0, "{up} and {down}");
    }

    #[test]
    fn lines_end_at_the_first_land_or_water() {
        let session = flight();
        let terrain = &session.world.terrain;
        let down = meets(terrain, DVec3::new(-30_000.0, 100.0, 30_000.0), DVec3::new(-0.6, -0.1, 0.8).normalize(), 0.0);
        assert!(down.y.abs() < 0.1 && (down.distance(DVec3::new(-30_600.0, 0.0, 30_800.0)) < 1.0), "{down}");
        // The main island rises between the point and the horizon.
        let from = DVec3::new(-3000.0, 40.0, 0.0);
        let hill = meets(terrain, from, DVec3::X, 0.0);
        assert!((terrain.ground(hill.x, hill.z) - 40.0).abs() < 1.0 && !terrain.blocks(from, hill - DVec3::X * 40.0), "{hill}");
        assert_eq!(meets(terrain, from, DVec3::Y, 0.0).y, 40.0 + FARTHEST);
    }

    #[test]
    fn aircraft_without_an_eye_have_a_seat_below_their_canopy() {
        let library = Library::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        let kinds = Kinds::new(&library).unwrap();
        let kind = kinds.get(&"std:interceptor".into()).unwrap();
        let spec = &kind.aircraft.as_ref().unwrap().spec;
        let guess = canopy(&spec.hull, *spec.length, spec.center);
        let eye = kind.model.as_ref().unwrap().mounts["eye"].at;
        assert!(guess.distance(eye) < 0.5, "{guess} instead of {eye}");
    }

    #[test]
    fn the_head_goes_to_the_panel_and_back() {
        let session = flight();
        let posts = Posts::default();
        let mut view = View { cockpit: true, ..View::behind(session.player().unwrap()) };
        assert!(view.has_instruments(&session));
        let down = |view: &View| {
            let pose = view.pose(&session, &posts);
            let (_, attitude) = session.shown(session.player().unwrap());
            [pose.fov as f64, (attitude.inverse() * pose.forward()).y.asin().to_degrees()]
        };
        let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 0.1 && (a[1] - b[1]).abs() < 0.1;
        let [rest, panel] = stances(session.player().unwrap().kind.model.as_ref().unwrap());
        assert!(near(down(&view), rest), "{:?}", down(&view));
        view.at_panel = true;
        (0..60).for_each(|_| view.bend(1.0 / 60.0));
        assert!(near(down(&view), panel), "{:?}", down(&view));
        view.zoom(100.0);
        assert!((down(&view)[0] - PANEL / CLOSEST as f64).abs() < 0.1);
        view.zoom(-100.0);
        view.at_panel = false;
        view.bend(10.0);
        assert!(near(down(&view), rest));

        // The eye goes to the side to which the pilot looks, but stays in the cockpit.
        let eye = |view: &View| view.pose(&session, &posts).eye;
        let rest = eye(&view);
        view.turn(Vec2::new(1.2, 0.0));
        let right = session.shown(session.player().unwrap()).1 * DVec3::X;
        assert!((0.05..0.1).contains(&(eye(&view) - rest).dot(right)), "{}", eye(&view) - rest);
        view.cockpit = false;
        assert!(!view.has_instruments(&session));
    }

    #[test]
    fn every_cockpit_shows_the_sky_and_its_instruments() {
        let library = kazakiri_data::Library::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        let equipped: Vec<_> = library.models.iter().filter(|(_, m)| !m.value.instruments.is_empty()).collect();
        assert!(equipped.len() >= 10);
        for (id, model) in equipped {
            let model = &model.value;
            let eye = model.mounts["eye"].at;
            let [rest, panel] = stances(model);
            let edge = |[fov, pitch]: [f64; 2], side: f64| pitch + side * fov / 2.0;
            assert!(edge(rest, 1.0) > 15.0, "{id}: the sky above the horizon");
            for (name, instrument) in &model.instruments {
                let face = instrument.face();
                let angle = |p: DVec3| (p - eye).y.atan2(eye.z - p.z).to_degrees();
                let (low, middle, high) = (angle(face.at - face.up * face.half[1]), angle(face.at), angle(face.at + face.up * face.half[1]));
                assert!(edge(rest, -1.0) < middle, "{id}: {name} at rest");
                assert!(matches!(instrument, Instrument::HeadUp(_)) || edge(panel, -1.0) < low, "{id}: {name} at the panel");
                assert!(!matches!(instrument, Instrument::HeadUp(_)) || (high > 1.0 && low < -5.0), "{id}: the horizon lies on the glass");
            }
        }
    }

    #[test]
    fn level_keeps_only_the_heading() {
        let banked = facing(DVec3::new(1.0, 0.8, 0.0)) * DQuat::from_rotation_z(1.2);
        assert!((level(banked) * DVec3::NEG_Z).distance(DVec3::X) < 1e-9);
        assert!((level(banked) * DVec3::Y).distance(DVec3::Y) < 1e-9);
    }
}
