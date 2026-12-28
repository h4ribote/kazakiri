//! Land and sea as squares that become finer toward the camera. Meshes are built in the background, and a square stays until everything that replaces it is there.

use super::facets::Piece;
use super::fade::{self, CoverMaterial, Dissolve, Paints};
use super::gaze::{Gaze, Step};
use super::lost::{Changes, Loss, Lost};
use super::wires::WireMaterial;
use super::{Aimed, ChangedThings, FallenTrees, Look, SHADE_LAYER};
use crate::place::{Anchor, Screen, Viewpoint};
use crate::session::Session;
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::RenderLayers;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};
use kazakiri_sim::glam::{DVec2, DVec3 as SimVec};
use kazakiri_terrain::Felled;
use kazakiri_terrain::noise::noise;
use std::ops::RangeInclusive;
use std::sync::Arc;

/// Side of a square of level 0 in metres. Every level doubles it.
const SIDE: f64 = 512.0;
/// A square is divided when the camera is closer than this many of its sides.
const CLOSE: f64 = 1.3;
/// The same for squares that are divided into those below level 0, which only cameras close to the ground need.
const NEAR: f64 = 0.7;
/// Distance in metres from the place in a magnified sight within which every square is divided.
const AIMED: f64 = 140.0;
/// Extra distance before the parts of a divided square are joined again, which keeps squares from switching back and forth.
const MARGIN: f64 = 1.08;
/// Share of the camera height that counts as distance.
const HEIGHT_WEIGHT: f64 = 0.6;
/// The same for the height above the ground and the levels below 0, which vanish under a camera at a height of about 100 m.
const CLEARANCE_WEIGHT: f64 = 3.5;

/// Coarsest level of the cover that can lie between the outside camera and its unit.
const CLEARED: i32 = -1;

/// Square of the map. The lower the level, the finer it is, and `x` and `z` count the squares of its level from the center of the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Square {
    pub level: i32,
    pub x: i32,
    pub z: i32,
}

impl Square {
    /// Finest level of any surface.
    pub const FINEST: i32 = -2;

    /// Square of a level that contains a place.
    pub fn at(level: i32, place: DVec2) -> Square {
        let index = (place / Square { level, x: 0, z: 0 }.side()).floor().as_ivec2();
        Square { level, x: index.x, z: index.y }
    }

    pub fn side(self) -> f64 {
        SIDE * 2f64.powi(self.level)
    }

    /// Distance from the camera up to which squares of a level are shown.
    pub fn reach(level: i32) -> f64 {
        Square { level: level + 1, x: 0, z: 0 }.side() * if level < 0 { NEAR } else { CLOSE }
    }

    /// Northwestern corner as world X and Z.
    pub fn corner(self) -> DVec2 {
        DVec2::new(self.x as f64, self.z as f64) * self.side()
    }

    /// World X and Z of a point of a grid with the given number of cells per side. Points are moved at random to hide the grid; those on the border stay on it.
    pub fn point(self, i: usize, k: usize, cells: usize) -> DVec2 {
        let global = DVec2::new(self.x as f64 * cells as f64 + i as f64, self.z as f64 * cells as f64 + k as f64);
        let inside = |n: usize| if n.is_multiple_of(cells) { 0.0 } else { 1.0 };
        let inner = DVec2::new(inside(i), inside(k));
        let offset = DVec2::new(noise(global + DVec2::new(0.0, 5e5)), noise(global + DVec2::new(5e5, 0.0))) - 0.5;
        (global + offset * inner * 0.6) * self.side() / cells as f64
    }

    fn children(self) -> [Square; 4] {
        [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, k)| Square { level: self.level - 1, x: self.x * 2 + i, z: self.z * 2 + k })
    }

    /// Square of the same or a coarser level that contains this one.
    pub fn parent(self, level: i32) -> Square {
        Square { level, x: self.x >> (level - self.level), z: self.z >> (level - self.level) }
    }

    fn overlaps(self, other: Square) -> bool {
        let level = self.level.max(other.level);
        self.parent(level) == other.parent(level)
    }

    /// Distance to the camera on the map, combined with the part of its height that counts.
    fn distance(self, view: SimVec, height: f64) -> f64 {
        let center = self.corner() + self.side() / 2.0;
        let away = (center - DVec2::new(view.x, view.z)).abs() - self.side() / 2.0;
        away.max(DVec2::ZERO).length().hypot(height)
    }
}

/// Part of a square that turns steadily.
pub struct Turning {
    /// With its origin on the axis.
    pub piece: Piece,
    /// Place relative to the corner of the square.
    pub rest: Transform,
    pub axis: Vec3,
    /// Radians per second, and the angle at the beginning.
    pub rate: f32,
    pub phase: f32,
}

/// Makes the squares of a surface.
pub trait Builder: Send + Sync + 'static {
    /// Everything that stands still in a square, relative to its corner.
    fn piece(&self, square: Square, lost: &Lost) -> Piece;

    /// Parts of a square that turn and are missing in its mesh. It is asked for them after the mesh.
    fn turning(&self, _square: Square, _lost: &Lost) -> Vec<Turning> {
        vec![]
    }

    /// Places whose squares of a level change with a loss.
    fn touched(&self, _level: i32, _loss: Loss) -> Vec<DVec2> {
        vec![]
    }

    /// Distance from the camera within which squares of a level are divided, where it differs from that of the ground. The height above the ground counts in full.
    fn reach(&self, _level: i32) -> Option<f64> {
        None
    }

    /// Height of the surface at a place.
    fn height(&self, _x: f64, _z: f64) -> f64 {
        0.0
    }

    /// Whether squares below level 0 also appear around the place in a magnified sight.
    fn follows_sight(&self) -> bool {
        true
    }
}

/// How far the squares of a surface reach.
pub enum Extent {
    /// Up to this distance from the center of the map in both directions.
    Map(f64),
    Endless,
}

/// How the squares of a surface are drawn.
#[derive(Clone)]
pub enum Dress {
    Ground(Handle<StandardMaterial>),
    /// Squares dissolve into those that take their place.
    Cover(Paints),
    /// Invisible squares that only cast shadows.
    Shade(Handle<CoverMaterial>),
    Wires(Handle<WireMaterial>),
}

impl From<Handle<StandardMaterial>> for Dress {
    fn from(material: Handle<StandardMaterial>) -> Dress {
        Dress::Ground(material)
    }
}

enum State {
    Building(Task<Piece>),
    Built(Box<Piece>),
    /// Squares without any triangle have no entity.
    Shown(Option<Entity>),
}

/// Something that nobody sees from under water, because it lies above the surface.
#[derive(Component)]
pub struct Above;

/// A surface that is divided into squares.
pub struct Surface {
    extent: Extent,
    /// From the smallest to the largest squares.
    levels: RangeInclusive<i32>,
    /// Haze hides everything beyond this distance.
    reach: f64,
    builder: Arc<dyn Builder>,
    dress: Dress,
    /// It hides everything above it from a viewer under water, and is not hidden itself.
    lid: bool,
    /// The viewer is under water.
    under: bool,
    /// Time of the frame, from which squares appear and vanish.
    now: f32,
    squares: HashMap<Square, State>,
    /// Squares that are divided because of the camera, and because of the magnified sight.
    divided: HashSet<Square>,
    magnified: HashSet<Square>,
    /// Replaced squares, which stay for one more frame so that the surface never has a gap.
    leaving: Vec<Entity>,
    /// Losses that new squares take into account.
    lost: Arc<Lost>,
    /// Squares in which something was lost since their mesh was begun.
    stale: HashSet<Square>,
    /// New meshes of squares that are shown.
    renewals: HashMap<Square, Task<Piece>>,
    gaze: Gaze,
    /// Squares that were begun when the surface last followed the magnified sight.
    awaited: Vec<Square>,
}

impl Surface {
    pub fn new(extent: Extent, levels: RangeInclusive<i32>, look: &Look, dress: impl Into<Dress>, builder: impl Builder) -> Surface {
        Surface {
            extent,
            levels,
            reach: *look.environment.visibility * 1.5,
            builder: Arc::new(builder),
            dress: dress.into(),
            lid: false,
            under: false,
            now: 0.0,
            squares: default(),
            divided: default(),
            magnified: default(),
            leaving: vec![],
            lost: default(),
            stale: default(),
            renewals: default(),
            gaze: default(),
            awaited: vec![],
        }
    }

    /// The same as the surface of the sea, which is seen from below as well.
    pub fn seen_from_below(self) -> Surface {
        Surface { lid: true, ..self }
    }

    /// Part of the height above the surface that counts as distance for the levels below 0.
    fn clearance(&self, p: SimVec) -> f64 {
        (p.y - self.builder.height(p.x, p.z)).max(0.0) * CLEARANCE_WEIGHT
    }

    /// Whether the camera is close enough for the parts of a square.
    fn is_near(&self, square: Square, view: SimVec, clearance: f64) -> bool {
        let margin = if self.divided.contains(&square) { MARGIN } else { 1.0 };
        if let Some(reach) = self.builder.reach(square.level) {
            return square.distance(view, clearance / CLEARANCE_WEIGHT) < reach * margin;
        }
        let (near, height) = if square.level > 0 { (CLOSE, view.y.max(0.0) * HEIGHT_WEIGHT) } else { (NEAR, clearance) };
        square.distance(view, height) < near * margin * square.side()
    }

    /// Whether a square is close enough to the place in the magnified sight, which has the given clearance. The finest squares of the ground are fine enough for a sight.
    fn is_aimed_at(&self, square: Square, place: SimVec, clearance: f64) -> bool {
        let margin = if self.magnified.contains(&square) { MARGIN } else { 1.0 };
        square.level > Square::FINEST && square.distance(place, clearance) < AIMED * margin
    }

    /// Squares to show for a camera position and the place in the magnified sight.
    fn choose(&mut self, view: SimVec) -> HashSet<Square> {
        let clearance = self.clearance(view);
        let aimed = self.gaze.place.map(|p| (p, self.clearance(p)));
        let level = *self.levels.end();
        let side = Square { level, x: 0, z: 0 }.side();
        let range = |center: f64| match self.extent {
            Extent::Map(half) => (-(half / side).ceil() as i32, (half / side).ceil() as i32),
            Extent::Endless => (((center - self.reach) / side).floor() as i32, ((center + self.reach) / side).ceil() as i32),
        };
        let ((west, east), (north, south)) = (range(view.x), range(view.z));
        let mut open: Vec<Square> = (west..east).flat_map(|x| (north..south).map(move |z| Square { level, x, z })).collect();
        let (mut chosen, mut divided, mut magnified) = (HashSet::default(), HashSet::default(), HashSet::default());
        while let Some(square) = open.pop() {
            if square.distance(view, view.y.max(0.0) * HEIGHT_WEIGHT) > self.reach {
                continue;
            }
            let divisible = square.level > *self.levels.start();
            let near = divisible && self.is_near(square, view, clearance);
            let aimed_at = divisible && aimed.is_some_and(|(place, clearance)| self.is_aimed_at(square, place, clearance));
            if near {
                divided.insert(square);
            }
            if aimed_at {
                magnified.insert(square);
            }
            if near || aimed_at {
                open.extend(square.children());
            } else {
                chosen.insert(square);
            }
        }
        (self.divided, self.magnified) = (divided, magnified);
        chosen
    }

    /// Task that builds a square with the losses that are known now.
    fn begin(&self, square: Square) -> Task<Piece> {
        let (builder, lost) = (self.builder.clone(), self.lost.clone());
        AsyncComputeTaskPool::get().spawn(async move { builder.piece(square, &lost) })
    }

    /// Puts a mesh into the world. Squares without any triangle have no entity. Those of the cover appear slowly, unless they only show a loss.
    fn show(&self, commands: &mut Commands, meshes: &mut Assets<Mesh>, square: Square, piece: Piece, slowly: bool) -> Option<Entity> {
        let Piece { mesh, center, scale, bounds } = piece;
        if mesh.count_vertices() == 0 {
            return None;
        }
        let corner = square.corner();
        let anchor = Anchor(SimVec::new(corner.x, 0.0, corner.y) + center.as_dvec3());
        let shape = Mesh3d(meshes.add(mesh));
        let mut entity = commands.spawn((shape, anchor, Transform::from_scale(Vec3::splat(scale)), DespawnOnExit(Screen::Mission)));
        bounds.into_iter().for_each(|b| _ = entity.insert(Aabb::from_min_max(-b, b)));
        if !self.lid {
            entity.insert((Above, if self.under { Visibility::Hidden } else { Visibility::Inherited }));
        }
        match &self.dress {
            Dress::Ground(material) => _ = entity.insert((MeshMaterial3d(material.clone()), NotShadowCaster)),
            Dress::Shade(material) => _ = entity.insert((MeshMaterial3d(material.clone()), RenderLayers::layer(SHADE_LAYER))),
            Dress::Wires(material) => _ = entity.insert((MeshMaterial3d(material.clone()), NotShadowCaster, NotShadowReceiver)),
            Dress::Cover(paints) => {
                let near = square.level <= CLEARED;
                fade::paint(&mut entity, paints, near, slowly.then_some(self.now));
                for part in self.builder.turning(square, &self.lost) {
                    let turning = Turns { rest: part.rest.rotation, axis: part.axis, rate: part.rate, phase: part.phase };
                    // The transform of the square applies to its parts as well.
                    let place = Transform { translation: (part.rest.translation - center) / scale, rotation: part.rest.rotation, scale: part.rest.scale * part.piece.scale / scale };
                    let (mesh, reach) = (Mesh3d(meshes.add(part.piece.mesh)), Vec3::ONE);
                    entity.with_children(|square| fade::paint(&mut square.spawn((mesh, place, turning, Aabb::from_min_max(-reach, reach))), paints, near, slowly.then_some(self.now)));
                }
            }
        }
        Some(entity.id())
    }

    /// Takes a square out of the world that others have replaced.
    fn retire(&mut self, commands: &mut Commands, entity: Entity) {
        match &self.dress {
            Dress::Cover(paints) => fade::vanish(commands, paints, entity, self.now),
            _ => self.leaving.push(entity),
        }
    }

    /// Notes which squares have to change because of new losses.
    fn notice(&mut self, felled: &Felled, things: &Changes) {
        let fresh: Vec<Loss> = self.lost.fresh(felled, things).collect();
        if fresh.is_empty() {
            return;
        }
        for loss in fresh {
            let touched = self.levels.clone().flat_map(|l| self.builder.touched(l, loss).into_iter().map(move |p| Square::at(l, p)));
            self.stale.extend(touched.filter(|s| self.squares.contains_key(s)));
        }
        self.lost = Arc::new(Lost { trees: felled.clone(), things: things.clone() });
    }

    /// Replaces the squares in which something was lost and returns the number of those that still show it. A square that changes again while its new mesh is being built is built once more after it.
    fn renew(&mut self, commands: &mut Commands, meshes: &mut Assets<Mesh>) -> usize {
        self.stale.retain(|s| self.squares.contains_key(s));
        self.renewals.retain(|s, _| self.squares.contains_key(s));
        let due: Vec<Square> = self.stale.iter().copied().filter(|s| matches!(self.squares[s], State::Shown(_)) && !self.renewals.contains_key(s)).collect();
        for square in due {
            self.stale.remove(&square);
            self.renewals.insert(square, self.begin(square));
        }
        let ready: Vec<(Square, Piece)> = self.renewals.iter_mut().filter_map(|(s, task)| check_ready(task).map(|piece| (*s, piece))).collect();
        for (square, piece) in ready {
            self.renewals.remove(&square);
            let entity = self.show(commands, meshes, square, piece, false);
            if let Some(State::Shown(Some(old))) = self.squares.insert(square, State::Shown(entity)) {
                self.leaving.push(old);
            }
        }
        self.stale.len() + self.renewals.len()
    }

    /// Follows the place in the magnified sight, once all squares of the last step are shown or no longer needed. The levels of the sea do not depend on it.
    fn aim(&mut self, aimed: Option<SimVec>, view: SimVec, seconds: f64) -> Step {
        let working = self.awaited.iter().any(|s| self.squares.get(s).is_some_and(|state| !matches!(state, State::Shown(_))));
        self.gaze.update(aimed.filter(|_| *self.levels.start() < 0 && self.builder.follows_sight()), view, seconds, working)
    }

    /// Brings the surface up to date and returns the number of squares that are still being built, or at least one while the surface still has to follow the magnified sight.
    fn update(&mut self, commands: &mut Commands, meshes: &mut Assets<Mesh>, view: SimVec, aimed: Option<SimVec>, time: &Time, felled: &Felled, things: &Changes) -> usize {
        for entity in self.leaving.drain(..) {
            commands.entity(entity).despawn();
        }
        self.now = time.elapsed_secs();
        self.under = view.y < 0.0;
        self.notice(felled, things);
        let step = self.aim(aimed, view, time.delta_secs_f64());
        let chosen = self.choose(view);
        let new: Vec<Square> = chosen.iter().copied().filter(|s| !self.squares.contains_key(s)).collect();
        for &square in &new {
            self.squares.insert(square, State::Building(self.begin(square)));
        }
        if step == Step::Follow {
            self.awaited = new;
        }
        let mut building = vec![];
        let mut old = vec![];
        self.squares.retain(|square, state| {
            if let State::Building(task) = state
                && let Some(piece) = check_ready(task)
            {
                *state = State::Built(Box::new(piece));
            }
            match state {
                State::Shown(_) if !chosen.contains(square) => old.push(*square),
                _ if !chosen.contains(square) => return false,
                State::Building(_) => building.push(*square),
                _ => {}
            }
            true
        });
        let (waiting, replaced): (Vec<Square>, Vec<Square>) = old.into_iter().partition(|o| building.iter().any(|b| b.overlaps(*o)));
        let built: Vec<Square> = self.squares.iter().filter(|(s, state)| matches!(state, State::Built(_)) && !waiting.iter().any(|w| w.overlaps(**s))).map(|(s, _)| *s).collect();
        for square in built {
            let Some(State::Built(piece)) = self.squares.remove(&square) else { unreachable!() };
            let entity = self.show(commands, meshes, square, *piece, true);
            self.squares.insert(square, State::Shown(entity));
        }
        for square in replaced {
            if let Some(State::Shown(Some(entity))) = self.squares.remove(&square) {
                self.retire(commands, entity);
            }
        }
        building.len() + self.renew(commands, meshes) + (step == Step::Wait) as usize
    }
}

/// Surfaces of the running mission.
#[derive(Resource)]
pub struct Surfaces(pub Vec<Surface>);

/// Number of squares that are still being built or change slowly.
#[derive(Resource, Default)]
pub struct Pending(pub usize);

pub fn stream(mut commands: Commands, mut surfaces: ResMut<Surfaces>, mut meshes: ResMut<Assets<Mesh>>, time: Res<Time>, view: Res<Viewpoint>, aimed: Res<Aimed>, lost: (Res<FallenTrees>, Res<ChangedThings>), dissolving: Query<(), With<Dissolve>>, mut pending: ResMut<Pending>) {
    let (trees, things) = lost;
    let building: usize = surfaces.0.iter_mut().map(|s| s.update(&mut commands, &mut meshes, view.0, aimed.0, &time, &trees.0, &things.0)).sum();
    pending.0 = building + dissolving.iter().count();
}

/// Turns steadily about an axis through its origin.
#[derive(Component)]
pub struct Turns {
    rest: Quat,
    axis: Vec3,
    rate: f32,
    phase: f32,
}

pub fn turn(session: Res<Session>, mut parts: Query<(&Turns, &mut Transform)>) {
    for (t, mut transform) in &mut parts {
        let angle = (session.time() * t.rate as f64 + t.phase as f64) % std::f64::consts::TAU;
        transform.rotation = t.rest * Quat::from_axis_angle(t.axis, angle as f32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::{Origin, PlacePlugin, Stage};
    use crate::scenery::{SceneryPlugin, ground, paint};
    use crate::session::{Chosen, Content, SessionPlugin};
    use crate::settings::{Detail, Settings};
    use bevy::camera::CameraProjection;
    use bevy::camera::primitives::{Frustum, MeshAabb};
    use bevy::math::Affine3A;
    use bevy::shape::ViewFrustum;
    use bevy::state::app::StatesPlugin;
    use bevy::time::TimeUpdateStrategy;
    use kazakiri_data::map::{Environment, Ground};
    use kazakiri_data::pack::Entry;
    use kazakiri_data::{Id, IndexMap};
    use kazakiri_sim::Kinds;
    use kazakiri_terrain::{Terrain, Tree};

    /// Frames of at least 5 ms without a finished square after which a test gives up.
    const STUCK: usize = 24_000;

    /// The game without a window, with a mission on the archipelago for tests and the same mission on a map without land.
    fn game() -> App {
        game_with(|_| {})
    }

    /// The same with further content.
    fn game_with(add: impl Fn(&mut kazakiri_data::Library)) -> App {
        let mut library = kazakiri_testing::library();
        let training = kazakiri_testing::on_archipelago(&mut library, "std:training");
        add(&mut library);
        let entry = library.missions[&training].clone();
        let map = library.maps[&entry.value.map].clone();
        let bare = kazakiri_data::Map { layers: IndexMap::new(), ..(*map.value).clone() };
        library.maps.insert("test:bare".into(), Entry { value: Arc::new(bare), ..map });
        let mission = kazakiri_data::Mission { map: "test:bare".into(), ..(*entry.value).clone() };
        library.missions.insert("test:bare".into(), Entry { value: Arc::new(mission), ..entry });
        let kinds = Kinds::new(&library).unwrap();
        let mut app = crate::tests::app();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin)).init_asset::<Mesh>().init_asset::<StandardMaterial>();
        let terrains = crate::tests::ready::terrains(&library);
        app.insert_resource(Content { library: Arc::new(library), kinds, terrains, packs: "packs".into() }).insert_resource(Chosen("test:training".into())).init_state::<Screen>();
        app.init_resource::<ClearColor>().init_resource::<GlobalAmbientLight>();
        app.add_plugins((PlacePlugin, SessionPlugin, SceneryPlugin));
        app.add_systems(Update, (|view: Res<Viewpoint>, mut origin: ResMut<Origin>| if origin.is_far_from(view.0) { origin.move_to(view.0) }).in_set(Stage::View));
        app
    }

    fn change(app: &mut App, screen: Screen) {
        app.world_mut().resource_mut::<NextState<Screen>>().set(screen);
        app.update();
    }

    /// Runs frames until every square is there, for as long as the number of missing squares goes on changing.
    fn settle(app: &mut App) {
        let (mut last, mut idle) = (usize::MAX, 0);
        while idle < STUCK {
            app.update();
            let pending = app.world().resource::<Pending>().0;
            if pending == 0 {
                return app.update();
            }
            idle = if pending == last { idle + 1 } else { 0 };
            last = pending;
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the terrain is never complete: {last} squares are missing");
    }

    fn enter(app: &mut App, mission: &str) -> usize {
        app.insert_resource(Chosen(Id(mission.into())));
        change(app, Screen::Mission);
        settle(app);
        app.world_mut().query::<&Mesh3d>().iter(app.world()).count()
    }

    #[test]
    fn missions_leave_nothing_behind() {
        let mut app = game();
        app.update();
        // Resources count as entities as well, and some of them appear with the first mission.
        let mut entities = None;
        let islands = enter(&mut app, "test:training");
        let mut last = islands;
        for (mission, wanted) in [("test:bare", None), ("test:training", Some(islands)), ("test:bare", None), ("test:training", Some(islands))] {
            change(&mut app, Screen::Menu);
            app.update();
            assert_eq!(app.world_mut().query::<&Transform>().iter(app.world()).count(), 0);
            let count = app.world_mut().query::<Entity>().iter(app.world()).count();
            assert_eq!(count, *entities.get_or_insert(count));
            assert_eq!(app.world().resource::<Assets<Mesh>>().len(), 0);
            assert_eq!(app.world().resource::<Assets<StandardMaterial>>().len(), 0);
            let count = enter(&mut app, mission);
            assert!(wanted.is_none_or(|w| w == count) && count != last, "{count} meshes in {mission}, {last} before");
            last = count;
        }
        // The first mission ends while its squares are still being built.
        change(&mut app, Screen::Menu);
        app.insert_resource(Chosen("test:training".into()));
        change(&mut app, Screen::Mission);
        change(&mut app, Screen::Menu);
        let bare = enter(&mut app, "test:bare");
        change(&mut app, Screen::Menu);
        assert_eq!(enter(&mut app, "test:bare"), bare);
    }

    #[test]
    fn flying_shows_no_gaps() {
        let mut app = game();
        app.update();
        enter(&mut app, "test:training");
        let mut replaced = 0;
        for frame in 0..400 {
            let far = frame as f64 * 45.0;
            app.world_mut().resource_mut::<Viewpoint>().0 = SimVec::new(-3000.0 + far, 60.0 + far * 0.2, 2000.0 - far * 0.6);
            replaced += replaced_without_gap(&mut app, 900.0, frame % 25 == 0);
            let origin = app.world().resource::<Origin>().0;
            let mut anchored = app.world_mut().query::<(&Anchor, &Transform)>();
            assert!(anchored.iter(app.world()).all(|(a, t)| t.translation == (a.0 - origin).as_vec3()));
        }
        assert!(replaced > 50, "only {replaced} squares were replaced");
    }

    /// Runs one frame, or as many as it takes until every square is there, and returns the number of squares that were replaced. In each frame every place around the camera and in the magnified sight has to be covered once, up to six times the given distance.
    fn replaced_without_gap(app: &mut App, spacing: f64, complete: bool) -> usize {
        let (mut replaced, mut frame) = (0, 0);
        let (mut last, mut idle) = (usize::MAX, 0);
        while idle < STUCK {
            app.update();
            let centers = || std::iter::once(app.world().resource::<Viewpoint>().0).chain(app.world().resource::<Aimed>().0);
            for surface in &app.world().resource::<Surfaces>().0 {
                replaced += surface.leaving.len();
                assert!(surface.leaving.iter().all(|e| app.world().get_entity(*e).is_ok()));
                let shown: Vec<Square> = surface.squares.iter().filter(|(_, s)| matches!(s, State::Shown(_))).map(|(s, _)| *s).collect();
                assert!(surface.squares.values().all(|s| !matches!(s, State::Shown(Some(e)) if app.world().get_entity(*e).is_err())));
                for (center, x, z) in centers().flat_map(|c| (-6..=6).flat_map(move |x| (-6..=6).map(move |z| (c, x as f64 * spacing + 1.0, z as f64 * spacing + 1.0)))) {
                    let place = Square::at(*surface.levels.start(), DVec2::new(center.x + x, center.z + z));
                    assert_eq!(shown.iter().filter(|s| s.overlaps(place)).count(), 1, "frame {frame}, {x} {z} from {center}");
                }
            }
            let pending = app.world().resource::<Pending>().0;
            if !complete || pending == 0 {
                return replaced;
            }
            idle = if pending == last { idle + 1 } else { 0 };
            (last, frame) = (pending, frame + 1);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the terrain is never complete: {last} squares are missing");
    }

    /// Puts the camera at a height above the ground.
    fn look_from(app: &mut App, x: f64, height: f64, z: f64) -> SimVec {
        let view = SimVec::new(x, app.world().resource::<Session>().world.terrain.surface(x, z) + height, z);
        app.world_mut().resource_mut::<Viewpoint>().0 = view;
        view
    }

    /// Squares of a surface and what shows them.
    fn shown(app: &App, surface: usize) -> HashMap<Square, Option<Entity>> {
        let shown = |state: &State| if let State::Shown(e) = state { Some(*e) } else { None };
        app.world().resource::<Surfaces>().0[surface].squares.iter().filter_map(|(s, state)| shown(state).map(|e| (*s, e))).collect()
    }

    /// The same for the land.
    fn land(app: &App) -> HashMap<Square, Option<Entity>> {
        shown(app, 0)
    }

    /// Places of the surfaces of the cover and of its shadows.
    const COVER: usize = 2;
    const SHADE: usize = 3;

    /// Trees within a distance of a place, those of distant views first.
    fn trees(app: &App, at: SimVec, reach: f64) -> Vec<Tree> {
        let mut trees: Vec<Tree> = app.world().resource::<Session>().world.terrain.trees_near(at.x, at.z, reach).collect();
        trees.sort_by(|a, b| a.rank.total_cmp(&b.rank));
        trees
    }

    /// Lets a tree fall and returns whether it was still standing.
    fn fell(app: &mut App, tree: Tree) -> bool {
        app.world_mut().resource_mut::<FallenTrees>().0.fell(tree, 1.0)
    }

    /// Dense part of a planned forest.
    const WOOD: [f64; 2] = [3246.0, 5038.0];

    #[test]
    fn driving_through_a_wood_shows_no_gaps() {
        let mut app = game();
        app.update();
        enter(&mut app, "test:training");
        let (mut replaced, mut fallen) = (0, 0);
        for frame in 0..300 {
            let view = look_from(&mut app, WOOD[0] - 450.0 + frame as f64 * 3.0, 2.5, WOOD[1]);
            // Trees fall in every frame in which the camera reaches one, also while the squares around it are being built.
            for tree in trees(&app, view, 6.0) {
                fallen += fell(&mut app, tree) as usize;
            }
            replaced += replaced_without_gap(&mut app, 70.0, frame % 25 == 0);
        }
        assert!(replaced > 50 && fallen > 5, "{replaced} squares were replaced for {fallen} trees");
    }

    #[test]
    fn a_falling_tree_changes_only_its_square() {
        let mut app = game();
        app.update();
        enter(&mut app, "test:training");
        let view = look_from(&mut app, WOOD[0], 2.5, WOOD[1]);
        settle(&mut app);
        let far = SimVec::new(2679.0, 0.0, -2941.0);
        let (near, distant) = (trees(&app, view, 100.0), trees(&app, far, 900.0));
        // The first trees are visible at every distance, and the last ones of a grove only from nearby, where they also cast shadows.
        let hidden = *distant.iter().rfind(|t| distant.iter().filter(|o| o.id.grove == t.id.grove).count() > 3).unwrap();
        for (tree, visible, shadow) in [(near[0], true, true), (near[near.len() - 1], true, true), (distant[0], true, false), (hidden, false, false)] {
            let before = [0, 1, COVER, SHADE].map(|i| shown(&app, i));
            assert!(fell(&mut app, tree));
            assert_eq!(replaced_without_gap(&mut app, 70.0, true), visible as usize + shadow as usize);
            let after = [0, 1, COVER, SHADE].map(|i| shown(&app, i));
            for ((before, after), changes) in before.iter().zip(&after).zip([false, false, visible, shadow]) {
                assert!(before.keys().all(|s| after.contains_key(s)));
                let changed: Vec<Square> = after.iter().filter(|(s, e)| before.get(*s) != Some(*e)).map(|(s, _)| *s).collect();
                let place = DVec2::new(tree.foot.x, tree.foot.z);
                let wanted: Vec<Square> = after.keys().copied().filter(|s| changes && Square::at(s.level, place) == *s).collect();
                assert_eq!(changed, wanted);
                assert_eq!((before.len(), wanted.len()), (after.len(), changes as usize));
            }
        }
        change(&mut app, Screen::Menu);
        app.update();
        assert!(app.world().resource::<FallenTrees>().0.falls().is_empty(), "a new mission begins with all trees standing");
    }

    /// Aims the magnified sight at a place on the ground.
    fn aim_at(app: &mut App, x: f64, z: f64) {
        let height = app.world().resource::<Session>().world.terrain.surface(x, z);
        app.insert_resource(Aimed(Some(SimVec::new(x, height, z))));
    }

    /// Squares of the land and of the sea that are being built.
    fn work(app: &App) -> usize {
        app.world().resource::<Surfaces>().0.iter().flat_map(|s| s.squares.values()).filter(|s| !matches!(s, State::Shown(_))).count()
    }

    /// The game with a camera at the height of a commander, after everything has been built, and with 60 frames per second.
    fn commander() -> (App, SimVec) {
        let mut app = game();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs(1) / 60));
        app.update();
        enter(&mut app, "test:training");
        let view = look_from(&mut app, WOOD[0], 2.5, WOOD[1]);
        settle(&mut app);
        (app, view)
    }

    #[test]
    fn a_magnified_sight_refines_only_the_land_around_its_place() {
        let (mut app, view) = commander();
        let squares = |app: &App, i: usize| -> HashSet<Square> { app.world().resource::<Surfaces>().0[i].squares.keys().copied().collect() };
        let (before, sea) = (squares(&app, 0), squares(&app, 1));
        for (east, south) in [(1500.0, 0.0), (900.0, -2700.0), (1060.0, 1060.0)] {
            let place = SimVec::new(view.x + east, 0.0, view.z + south);
            aim_at(&mut app, place.x, place.z);
            replaced_without_gap(&mut app, 60.0, true);
            let after = squares(&app, 0);
            let near = |s: &&Square| s.distance(place, 0.0) < 130.0;
            assert!(after.iter().filter(near).all(|s| s.level == Square::FINEST));
            // The square of the place and at least its four neighbours.
            assert!(after.iter().filter(near).count() >= 5);
            // Far from the place everything is as before, and the finer squares cost no more than those near the camera.
            assert!(before.iter().filter(|s| s.distance(place, 0.0) > AIMED * MARGIN).all(|s| after.contains(s)));
            assert!(after.len() <= before.len() + 45, "{} squares instead of {}", after.len(), before.len());
            assert!(squares(&app, 1) == sea, "the sea has changed");
        }
        app.insert_resource(Aimed(None));
        replaced_without_gap(&mut app, 60.0, true);
        assert!(squares(&app, 0) == before, "the land is not as before");
    }

    #[test]
    fn a_magnified_sight_follows_without_gaps_and_without_a_queue() {
        let (mut app, view) = commander();
        let squares = |app: &App| -> HashSet<Square> { land(app).into_keys().collect() };
        let start = squares(&app);
        // A sweep across the land at 45 degrees per second begins nothing.
        let around = |angle: f64| (view.x + angle.cos() * 1500.0, view.z + angle.sin() * 1500.0);
        for frame in 0..120 {
            let (x, z) = around(frame as f64 * -0.013);
            aim_at(&mut app, x, z);
            assert_eq!(replaced_without_gap(&mut app, 60.0, false), 0);
            assert_eq!(work(&app), 0);
        }
        assert!(squares(&app) == start, "the land has changed");
        // A target that drives away is followed.
        let (x, z) = around(-1.55);
        replaced_without_gap(&mut app, 60.0, true);
        let mut replaced = 0;
        for frame in 0..400 {
            let far = frame as f64 * 0.75;
            aim_at(&mut app, x + far, z);
            replaced += replaced_without_gap(&mut app, 60.0, frame % 20 == 0);
            let below = Square::at(Square::FINEST, DVec2::new(x + far, z));
            assert!(squares(&app).contains(&below), "the ground is coarse after {far} m");
        }
        assert!(replaced > 5);
        // The line of sight jumps between a ridge and the ground behind it.
        for frame in 0..160 {
            let depth = if frame / 20 % 2 == 0 { 1000.0 } else { 2200.0 };
            aim_at(&mut app, view.x + depth, view.z);
            replaced_without_gap(&mut app, 60.0, false);
            assert!(work(&app) < 60, "{} squares are being built", work(&app));
        }
        replaced_without_gap(&mut app, 60.0, true);
        // A new mission begins without a sight.
        change(&mut app, Screen::Menu);
        app.update();
        assert!(app.world().resource::<Aimed>().0.is_none());
    }

    #[test]
    fn only_cameras_near_the_ground_need_finer_squares() {
        let mut app = game();
        app.update();
        enter(&mut app, "test:training");
        for [x, z] in [WOOD, [0.0, 0.0], [7350.0, -730.0], [11_800.0, 6300.0]] {
            for (height, finer) in [(2.5, true), (30.0, true), (60.0, true), (105.0, false), (300.0, false), (2000.0, false)] {
                let view = look_from(&mut app, x, height, z);
                let surfaces = &mut app.world_mut().resource_mut::<Surfaces>().0;
                assert!(surfaces[1].choose(view).iter().all(|s| s.level >= 0), "the sea stays as it is");
                let all = surfaces[0].choose(view);
                let levels = std::mem::replace(&mut surfaces[0].levels, 0..=4);
                let before = surfaces[0].choose(view);
                surfaces[0].levels = levels;
                assert_eq!(all != before, finer, "from {height} m");
                let near = |s: &Square| s.distance(view, 0.0);
                assert!(all.iter().filter(|s| s.level < 0).all(|s| near(s) < 800.0));
                assert!(before.iter().filter(|s| near(s) > 400.0).all(|s| all.contains(s)));
                assert!(all.len() < before.len() + 50, "{} squares instead of {}", all.len(), before.len());
                if height < 5.0 {
                    let below = Square::at(Square::FINEST, DVec2::new(view.x, view.z));
                    assert!(all.contains(&below));
                    assert!(all.iter().filter(|s| near(s) < 150.0).all(|s| s.level == Square::FINEST));
                }
            }
        }
    }

    /// Number and size of meshes.
    #[derive(Clone, Copy, Debug, Default)]
    struct Load {
        triangles: usize,
        meshes: usize,
        bytes: usize,
    }

    /// Everything that a camera sees of the ground with the sea, and of the cover with the wires, and everything that casts shadows around it.
    #[derive(Clone, Copy, Debug, Default)]
    struct Cost {
        ground: Load,
        cover: Load,
        shade: Load,
    }

    impl Cost {
        /// Triangles in the picture.
        fn seen(&self) -> usize {
            self.ground.triangles + self.cover.triangles
        }
    }

    /// Looks from a place in a direction, given as the heading in degrees.
    fn cost(app: &App, view: SimVec, heading: f32, pitch: f32) -> Cost {
        let turn = Quat::from_rotation_y(-heading.to_radians()) * Quat::from_rotation_x(pitch.to_radians());
        let lens = PerspectiveProjection { fov: 62f32.to_radians(), aspect_ratio: 16.0 / 9.0, near: 0.08, far: 120_000.0, ..default() };
        let clip = lens.get_clip_from_view() * Mat4::from_quat(turn).inverse();
        let frustum = Frustum(ViewFrustum::from_clip_from_world(&clip));
        let meshes = app.world().resource::<Assets<Mesh>>();
        let mut cost = Cost::default();
        for (i, surface) in app.world().resource::<Surfaces>().0.iter().enumerate() {
            for entity in surface.squares.values().filter_map(|s| if let State::Shown(e) = s { *e } else { None }) {
                let entity = app.world().entity(entity);
                let mesh = meshes.get(&entity.get::<Mesh3d>().unwrap().0).unwrap();
                let place = Affine3A::from_scale_rotation_translation(entity.get::<Transform>().unwrap().scale, Quat::IDENTITY, (entity.get::<Anchor>().unwrap().0 - view).as_vec3());
                let bounds = entity.get::<Aabb>().copied().unwrap_or_else(|| mesh.get_aabb().unwrap());
                if i != SHADE && !frustum.intersects_obb(&bounds, &place, true, false) {
                    continue;
                }
                let load = match i {
                    SHADE => &mut cost.shade,
                    _ if i < COVER => &mut cost.ground,
                    _ => &mut cost.cover,
                };
                load.triangles += mesh.indices().map_or(mesh.count_vertices(), |i| i.len()) / 3;
                load.meshes += 1;
                load.bytes += mesh.count_vertices() * mesh.get_vertex_size() as usize + mesh.get_index_buffer_bytes().map_or(0, |b| b.len());
            }
        }
        cost
    }

    /// Map with a town of several hundred houses, garden walls and streets on a plain, surrounded by striped fields, scrub and woods.
    fn town() -> String {
        let mut map = "name = 'Town'\nsize = '12km'\ndepth = '40m'\n[layers.land]\ntype = 'island'\nat = [0, 0]\nradius = '4km'\npeak = '200m'\nseed = 6\n".to_string();
        map += "[layers.plain]\ntype = 'plateau'\nat = [0, 0]\nradius = '900m'\nheight = '30m'\nblend = '900m'\n[wild.woods]\ntrees = { plant = 'std:conifer', density = 2500 }\n";
        // The mission begins on this airfield.
        map += "[airfields.home]\nname = 'Home'\nat = [0, 2500]\nheading = '90deg'\nlength = '2400m'\nelevation = '30m'\n";
        map += "[areas.scrub]\ncover = 'test:scrub'\nat = [1200, 0]\nradius = '700m'\n[areas.wood]\ncover = 'test:wood'\nat = [-1200, 0]\nradius = '700m'\n";
        let props = ["townhouse_1", "cottage_1", "shop", "townhouse_4", "villa", "cottage_3", "townhouse_2"];
        for (row, n) in (0..24).flat_map(|row| (-14..14).map(move |n| (row, n))) {
            let (x, y) = (n as f64 * 13.0 + if n < 0 { -1.0 } else { 14.0 }, row as f64 * 24.0 - 288.0);
            map += &format!("[objects.h{row}_{}]\nprop = 'std:{}'\nat = [{x}, {y}]\nheading = '{}deg'\n", n + 14, props[(row * 5 + n + 14) as usize % props.len()], row % 2 * 180);
        }
        map += "[roads.main]\nsurface = 'std:main_road'\nthrough = [[0, -1500], [0, 0], [0, 1800]]\n";
        // The rows of houses face each other in pairs across a street, and have a wall between their gardens.
        for row in 0..24 {
            let y = row as f64 * 24.0 - 276.0;
            map += &match row % 2 {
                0 => format!("[roads.r{row}]\nsurface = 'test:track'\nthrough = [[-200, {y}], [0, {y}], [200, {y}]]\n"),
                _ => format!("[lines.w{row}]\nprop = 'std:stone_wall'\npoints = [[-190, {y}], [190, {y}]]\n"),
            };
        }
        for (i, k) in (-9..9).flat_map(|i| (-5..5).map(move |k| (i, k))).filter(|(i, k)| !(-3..3).contains(i) || !(-2..2).contains(k)) {
            let (x, y) = (i * 90, k * 170);
            map += &format!("[areas.f{}_{}]\ncover = 'test:furrows'\noutline = [[{x}, {y}], [{x}, {}], [{}, {}], [{}, {y}]]\n", i + 9, k + 5, y + 168, x + 88, y + 168, x + 88);
        }
        map
    }

    /// The game on the map of the town.
    fn game_in_town(detail: Detail) -> App {
        let mut app = game_with(|library| {
            library.surfaces.insert("test:furrows".into(), kazakiri_testing::entry("name = 'Furrows'\ncolors = ['#a89970', '#7f6c5b']\nrows = { width = '3m' }"));
            let map: kazakiri_data::Map = toml::from_str(&town()).unwrap();
            let entry = library.maps[&"test:archipelago".into()].clone();
            library.maps.insert("test:town".into(), Entry { value: Arc::new(map), ..entry });
            let entry = library.missions[&"test:training".into()].clone();
            let mission = kazakiri_data::Mission { map: "test:town".into(), ..(*entry.value).clone() };
            library.missions.insert("test:town".into(), Entry { value: Arc::new(mission), ..entry });
        });
        app.insert_resource(Settings { detail, ..Settings::default() });
        app.update();
        enter(&mut app, "test:town");
        app
    }

    #[test]
    fn the_detail_scales_the_cost_of_the_cover() {
        let costs = [Detail::Low, Detail::Medium, Detail::High].map(|detail| {
            let mut app = game_in_town(detail);
            let view = look_from(&mut app, 0.0, 2.0, 270.0);
            settle(&mut app);
            // Bytes of the ground and of the cover in views all around.
            (0..6).map(|i| cost(&app, view, i as f32 * 60.0, -5.0)).fold([0; 2], |sum, c| [sum[0] + c.ground.bytes, sum[1] + c.cover.bytes])
        });
        assert!(costs[0][1] < costs[1][1] * 9 / 10 && costs[1][1] < costs[2][1] * 9 / 10, "{costs:?}");
        assert!(costs.iter().all(|c| c[0] == costs[0][0]), "the ground has changed: {costs:?}");
    }

    #[test]
    fn a_lost_house_changes_only_its_squares() {
        let mut app = game_in_town(Detail::Medium);
        look_from(&mut app, 0.0, 2.0, 270.0);
        settle(&mut app);
        let terrain = app.world().resource::<Session>().world.terrain.clone();
        let house = *terrain.layout().things_near(DVec2::new(14.0, 288.0), 5.0).next().unwrap();
        let place = DVec2::new(house.at.x, house.at.z);
        // Shells turn the house into a ruin, and the ruin into nothing. Its place is seen in the cover and in the shadows.
        for losses in 1..=2 {
            let before = [0, 1, COVER, SHADE].map(|i| shown(&app, i));
            let world = &mut app.world_mut().resource_mut::<Session>().world;
            let by = world.player();
            for _ in 0..40 {
                if world.statics().losses().len() < losses {
                    world.release(&"std:shell_120".into(), by, house.at + SimVec::new(1.0, 1.0, 30.0), SimVec::NEG_Z * 900.0, None).unwrap();
                    (0..30).for_each(|_| world.step(&[]));
                }
            }
            let list = world.statics().losses().to_vec();
            assert_eq!((list.len(), list.iter().all(|l| l.thing == house.id), list[losses - 1].ruin.is_some()), (losses, true, losses == 1));
            app.world_mut().resource_mut::<ChangedThings>().0.follow(&list);
            settle(&mut app);
            let after = [0, 1, COVER, SHADE].map(|i| shown(&app, i));
            for (i, (before, after)) in before.iter().zip(&after).enumerate() {
                let changed: Vec<Square> = after.iter().filter(|(s, e)| before.get(*s) != Some(*e)).map(|(s, _)| *s).collect();
                assert_eq!(changed.len(), (i > 1) as usize, "surface {i}");
                assert!(changed.iter().all(|s| Square::at(s.level, place) == *s));
            }
        }
    }

    #[test]
    fn a_dense_town_keeps_to_the_budget_and_shows_only_coarse_houses_from_above() {
        let mut app = game_in_town(Detail::Medium);
        let terrain = app.world().resource::<Session>().world.terrain.clone();
        assert!(terrain.layout().roads.len() == 13 && terrain.layout().covers.len() > 150);
        // The view from above lies beyond the reach of the finest models, so that the houses need fewer triangles.
        for (x, z, height, least) in [(0.0, 270.0, 2.0, 100_000), (-200.0, 0.0, 2.0, 100_000), (0.0, 0.0, 120.0, 50_000)] {
            let view = look_from(&mut app, x, height, z);
            settle(&mut app);
            let costs = (0..12).map(|i| cost(&app, view, i as f32 * 30.0, -5.0));
            let worst = costs.max_by_key(Cost::seen).unwrap();
            println!("from {x} {z} at {height} m: {worst:?}");
            // The houses are there, and they leave room for the ground.
            assert!((least..600_000).contains(&worst.cover.triangles), "from {x} {z} at {height} m: {worst:?}");
            assert!(worst.seen() < 1_000_000 && worst.ground.bytes + worst.cover.bytes < 60_000_000, "from {x} {z} at {height} m: {worst:?}");
            assert!(worst.shade.triangles < 150_000, "from {x} {z} at {height} m: {worst:?}");
        }
    }

    /// Names of the places on a map, given by east, north and height above the ground, from which too much is seen.
    fn too_costly(map: &str, places: &[(&'static str, f64, f64, f64)]) -> Vec<&'static str> {
        let mission = format!("name = 'Look'\nmap = '{map}'\nplayer = 'own'\nsides.blue = {{ name = 'Blue', color = '#0000ff' }}\nunits.own = {{ unit = 'std:interceptor', side = 'blue', start = {{ at = [0, 0], altitude = '2km', speed = '200m/s' }} }}");
        let mut app = game_with(|library| {
            library.missions.insert("test:look".into(), kazakiri_testing::entry(&mission));
        });
        app.insert_resource(Settings::default());
        app.update();
        enter(&mut app, "test:look");
        let mut excess = vec![];
        for &(name, east, north, height) in places {
            let start = std::time::Instant::now();
            let view = look_from(&mut app, east, height, -north);
            settle(&mut app);
            let built = start.elapsed().as_secs_f64();
            let worst = (0..12).map(|i| cost(&app, view, i as f32 * 30.0, if height > 100.0 { -20.0 } else { -3.0 })).max_by_key(Cost::seen).unwrap();
            println!("{name}: built in {built:.1} s, {} triangles in view, {:.1} MB, {worst:?}", worst.seen(), (worst.ground.bytes + worst.cover.bytes + worst.shade.bytes) as f64 / 1e6);
            if worst.seen() >= 1_000_000 || worst.ground.bytes + worst.cover.bytes >= 100_000_000 {
                excess.push(name);
            }
        }
        excess
    }

    #[test]
    #[ignore = "takes minutes without optimization"]
    fn the_largest_map_keeps_to_the_budget() {
        let places = [("street in the port", 5905.0, 712.0, 2.0), ("over the port", 5900.0, 300.0, 150.0), ("market town", -3900.0, 700.0, 2.0), ("farmland", -4500.0, -300.0, 2.0), ("over the farmland", -4000.0, -500.0, 150.0), ("macchia", 4500.0, 400.0, 2.0), ("over the pines", -1000.0, 5200.0, 300.0), ("high", 0.0, -3000.0, 3000.0)];
        assert_eq!(too_costly("std:kalvessa", &places), Vec::<&str>::new());
    }

    #[test]
    #[ignore = "takes minutes without optimization"]
    fn the_northern_woods_keep_to_the_budget() {
        let places = [("in the wood", -1500.0, 6100.0, 2.0), ("edge of the wood", -1500.0, 4650.0, 2.0), ("over the wood", -1500.0, 5000.0, 150.0), ("mixed wood", 1500.0, -5200.0, 2.0), ("wood beside the town", 6000.0, 2300.0, 60.0), ("high", 0.0, 0.0, 3000.0)];
        assert_eq!(too_costly("std:lowlands", &places), Vec::<&str>::new());
    }

    #[test]
    fn farmland_costs_little_more_than_wild_land() {
        let look = Look { environment: Environment::default(), ground: Ground::default() };
        let library = kazakiri_testing::library();
        let wild = kazakiri_testing::entry("name = 'Wild'\nsize = '10km'\n[layers.land]\ntype = 'plateau'\nat = [0, 0]\nradius = '3km'\nheight = '40m'\nblend = '600m'");
        let mut surfaces = [Terrain::new(&wild, &library).unwrap(), paint::tests::farmland()].map(|t| Surface::new(Extent::Map(t.half_size), ground::LEVELS, &look, Handle::default(), ground::Land::new(Arc::new(t), &look)));
        for height in [2.0, 150.0, 3000.0] {
            let [wild, farmed] = surfaces.each_mut().map(|s| {
                let squares = s.choose(SimVec::new(100.0, 40.0 + height, 100.0));
                squares.into_iter().map(|q| s.builder.piece(q, &Lost::default()).mesh.count_vertices() / 3).sum::<usize>()
            });
            assert!(farmed * 2 < wild * 3, "{farmed} triangles instead of {wild} from {height} m");
        }
    }

    #[test]
    fn squares_overlap_only_with_their_own_parts() {
        let square = Square { level: 2, x: -1, z: 3 };
        for child in square.children() {
            assert!(child.overlaps(square) && square.overlaps(child));
            assert!(child.children().iter().all(|c| c.overlaps(square)));
            assert!(!child.overlaps(Square { x: 0, ..square }));
            assert!(square.children().iter().filter(|c| c.overlaps(child)).count() == 1);
        }
    }

    #[test]
    fn neighbours_share_their_border() {
        let (a, b) = (Square { level: 0, x: -3, z: 7 }, Square { level: 0, x: -2, z: 7 });
        for k in 0..=16 {
            assert_eq!(a.point(16, k, 16), b.point(0, k, 16));
            assert_eq!(b.point(0, k, 16).x, b.corner().x);
        }
    }
}
