//! Land and sea as squares that become finer toward the camera. Meshes are built in the background, and a square stays until everything that replaces it is there.

use super::gaze::{Gaze, Step};
use super::{Aimed, FallenTrees, Look};
use crate::place::{Anchor, Screen, Viewpoint};
use bevy::light::NotShadowCaster;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};
use kazakiri_sim::glam::{DVec2, DVec3 as SimVec};
use kazakiri_terrain::noise::noise;
use kazakiri_terrain::{Felled, Tree};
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

/// Makes the squares of a surface.
pub trait Builder: Send + Sync + 'static {
    fn mesh(&self, square: Square, felled: &Felled) -> Mesh;

    /// Whether squares of a level show a tree that stands in them.
    fn shows(&self, _level: i32, _tree: &Tree) -> bool {
        false
    }

    /// Height of the surface at a place.
    fn height(&self, _x: f64, _z: f64) -> f64 {
        0.0
    }
}

/// How far the squares of a surface reach.
pub enum Extent {
    /// Up to this distance from the center of the map in both directions.
    Map(f64),
    Endless,
}

enum State {
    Building(Task<Mesh>),
    Built(Box<Mesh>),
    /// Squares without any triangle have no entity.
    Shown(Option<Entity>),
}

/// A surface that is divided into squares.
pub struct Surface {
    extent: Extent,
    /// From the smallest to the largest squares.
    levels: RangeInclusive<i32>,
    /// Haze hides everything beyond this distance.
    reach: f64,
    builder: Arc<dyn Builder>,
    material: Handle<StandardMaterial>,
    squares: HashMap<Square, State>,
    /// Squares that are divided because of the camera, and because of the magnified sight.
    divided: HashSet<Square>,
    magnified: HashSet<Square>,
    /// Replaced squares, which stay for one more frame so that the surface never has a gap.
    leaving: Vec<Entity>,
    /// Fallen trees that new squares take into account.
    felled: Arc<Felled>,
    /// Squares in which a tree has fallen since their mesh was begun.
    stale: HashSet<Square>,
    /// New meshes of squares that are shown.
    renewals: HashMap<Square, Task<Mesh>>,
    gaze: Gaze,
    /// Squares that were begun when the surface last followed the magnified sight.
    awaited: Vec<Square>,
}

impl Surface {
    pub fn new(extent: Extent, levels: RangeInclusive<i32>, look: &Look, material: Handle<StandardMaterial>, builder: impl Builder) -> Surface {
        Surface {
            extent,
            levels,
            reach: *look.environment.visibility * 1.5,
            builder: Arc::new(builder),
            material,
            squares: default(),
            divided: default(),
            magnified: default(),
            leaving: vec![],
            felled: default(),
            stale: default(),
            renewals: default(),
            gaze: default(),
            awaited: vec![],
        }
    }

    /// Part of the height above the surface that counts as distance for the levels below 0.
    fn clearance(&self, p: SimVec) -> f64 {
        (p.y - self.builder.height(p.x, p.z)).max(0.0) * CLEARANCE_WEIGHT
    }

    /// Whether the camera is close enough for the parts of a square.
    fn is_near(&self, square: Square, view: SimVec, clearance: f64) -> bool {
        let margin = if self.divided.contains(&square) { MARGIN } else { 1.0 };
        let (near, height) = if square.level > 0 { (CLOSE, view.y.max(0.0) * HEIGHT_WEIGHT) } else { (NEAR, clearance) };
        square.distance(view, height) < near * margin * square.side()
    }

    /// Whether a square is close enough to the place in the magnified sight, which has the given clearance.
    fn is_aimed_at(&self, square: Square, place: SimVec, clearance: f64) -> bool {
        let margin = if self.magnified.contains(&square) { MARGIN } else { 1.0 };
        square.distance(place, clearance) < AIMED * margin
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

    /// Task that builds a square with the trees that lie now.
    fn begin(&self, square: Square) -> Task<Mesh> {
        let (builder, felled) = (self.builder.clone(), self.felled.clone());
        AsyncComputeTaskPool::get().spawn(async move { builder.mesh(square, &felled) })
    }

    /// Puts a mesh into the world. Squares without any triangle have no entity.
    fn show(&self, commands: &mut Commands, meshes: &mut Assets<Mesh>, square: Square, mesh: Mesh) -> Option<Entity> {
        let corner = square.corner();
        let anchor = Anchor(SimVec::new(corner.x, 0.0, corner.y));
        (mesh.count_vertices() > 0).then(|| commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(self.material.clone()), anchor, NotShadowCaster, Transform::default(), DespawnOnExit(Screen::Mission))).id())
    }

    /// Notes in which squares trees have fallen.
    fn notice(&mut self, felled: &Felled) {
        let fresh = &felled.falls()[self.felled.falls().len()..];
        if fresh.is_empty() {
            return;
        }
        for tree in fresh.iter().map(|f| &f.tree) {
            let place = DVec2::new(tree.foot.x, tree.foot.z);
            let shown = self.levels.clone().filter(|l| self.builder.shows(*l, tree)).map(|l| Square::at(l, place));
            self.stale.extend(shown.filter(|s| self.squares.contains_key(s)));
        }
        self.felled = Arc::new(felled.clone());
    }

    /// Replaces the squares in which trees have fallen and returns the number of those that still show them standing. A square that changes again while its new mesh is being built is built once more after it.
    fn renew(&mut self, commands: &mut Commands, meshes: &mut Assets<Mesh>) -> usize {
        self.stale.retain(|s| self.squares.contains_key(s));
        self.renewals.retain(|s, _| self.squares.contains_key(s));
        let due: Vec<Square> = self.stale.iter().copied().filter(|s| matches!(self.squares[s], State::Shown(_)) && !self.renewals.contains_key(s)).collect();
        for square in due {
            self.stale.remove(&square);
            self.renewals.insert(square, self.begin(square));
        }
        let ready: Vec<(Square, Mesh)> = self.renewals.iter_mut().filter_map(|(s, task)| check_ready(task).map(|mesh| (*s, mesh))).collect();
        for (square, mesh) in ready {
            self.renewals.remove(&square);
            let entity = self.show(commands, meshes, square, mesh);
            if let Some(State::Shown(Some(old))) = self.squares.insert(square, State::Shown(entity)) {
                self.leaving.push(old);
            }
        }
        self.stale.len() + self.renewals.len()
    }

    /// Follows the place in the magnified sight, once all squares of the last step are shown or no longer needed. The levels of the sea do not depend on it.
    fn aim(&mut self, aimed: Option<SimVec>, view: SimVec, seconds: f64) -> Step {
        let working = self.awaited.iter().any(|s| self.squares.get(s).is_some_and(|state| !matches!(state, State::Shown(_))));
        self.gaze.update(aimed.filter(|_| *self.levels.start() < 0), view, seconds, working)
    }

    /// Brings the surface up to date and returns the number of squares that are still being built, or at least one while the surface still has to follow the magnified sight.
    fn update(&mut self, commands: &mut Commands, meshes: &mut Assets<Mesh>, view: SimVec, aimed: Option<SimVec>, seconds: f64, felled: &Felled) -> usize {
        for entity in self.leaving.drain(..) {
            commands.entity(entity).despawn();
        }
        self.notice(felled);
        let step = self.aim(aimed, view, seconds);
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
                && let Some(mesh) = check_ready(task)
            {
                *state = State::Built(Box::new(mesh));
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
            let Some(State::Built(mesh)) = self.squares.remove(&square) else { unreachable!() };
            let entity = self.show(commands, meshes, square, *mesh);
            self.squares.insert(square, State::Shown(entity));
        }
        for square in replaced {
            if let Some(State::Shown(Some(entity))) = self.squares.remove(&square) {
                self.leaving.push(entity);
            }
        }
        building.len() + self.renew(commands, meshes) + (step == Step::Wait) as usize
    }
}

/// Surfaces of the running mission.
#[derive(Resource)]
pub struct Surfaces(pub Vec<Surface>);

/// Number of squares that are still being built.
#[derive(Resource, Default)]
pub struct Pending(pub usize);

pub fn stream(mut commands: Commands, mut surfaces: ResMut<Surfaces>, mut meshes: ResMut<Assets<Mesh>>, time: Res<Time>, view: Res<Viewpoint>, aimed: Res<Aimed>, fallen: Res<FallenTrees>, mut pending: ResMut<Pending>) {
    pending.0 = surfaces.0.iter_mut().map(|s| s.update(&mut commands, &mut meshes, view.0, aimed.0, time.delta_secs_f64(), &fallen.0)).sum();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::{Origin, PlacePlugin, Stage};
    use crate::scenery::{SceneryPlugin, ground, paint};
    use crate::session::{Chosen, Content, Session, SessionPlugin};
    use bevy::state::app::StatesPlugin;
    use bevy::time::TimeUpdateStrategy;
    use kazakiri_data::map::{Environment, Ground};
    use kazakiri_data::pack::Entry;
    use kazakiri_data::{Id, IndexMap};
    use kazakiri_sim::Kinds;
    use kazakiri_terrain::Terrain;

    /// The game without a window, with a mission on the archipelago for tests and the same mission on a map without land.
    fn game() -> App {
        let mut library = kazakiri_testing::library();
        let training = kazakiri_testing::on_archipelago(&mut library, "std:training");
        let entry = library.missions[&training].clone();
        let map = library.maps[&entry.value.map].clone();
        let bare = kazakiri_data::Map { layers: IndexMap::new(), ..(*map.value).clone() };
        library.maps.insert("test:bare".into(), Entry { value: Arc::new(bare), ..map });
        let mission = kazakiri_data::Mission { map: "test:bare".into(), ..(*entry.value).clone() };
        library.missions.insert("test:bare".into(), Entry { value: Arc::new(mission), ..entry });
        let kinds = Kinds::new(&library).unwrap();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin)).init_asset::<Mesh>().init_asset::<StandardMaterial>();
        app.insert_resource(Content { library: Arc::new(library), kinds, packs: "packs".into() }).insert_resource(Chosen("test:training".into())).init_state::<Screen>();
        app.init_resource::<ClearColor>().init_resource::<GlobalAmbientLight>();
        app.add_plugins((PlacePlugin, SessionPlugin, SceneryPlugin));
        app.add_systems(Update, (|view: Res<Viewpoint>, mut origin: ResMut<Origin>| if origin.is_far_from(view.0) { origin.move_to(view.0) }).in_set(Stage::View));
        app
    }

    fn change(app: &mut App, screen: Screen) {
        app.world_mut().resource_mut::<NextState<Screen>>().set(screen);
        app.update();
    }

    /// Runs frames until every square is there.
    fn settle(app: &mut App) {
        for _ in 0..4000 {
            app.update();
            if app.world().resource::<Pending>().0 == 0 {
                return app.update();
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the terrain is never complete");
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
        let mut replaced = 0;
        for frame in 0..4000 {
            app.update();
            let centers = || std::iter::once(app.world().resource::<Viewpoint>().0).chain(app.world().resource::<Aimed>().0);
            for surface in &app.world().resource::<Surfaces>().0 {
                replaced += surface.leaving.len();
                assert!(surface.leaving.iter().all(|e| app.world().get_entity(*e).is_ok()));
                let shown: Vec<Square> = surface.squares.iter().filter(|(_, s)| matches!(s, State::Shown(_))).map(|(s, _)| *s).collect();
                assert!(surface.squares.values().all(|s| !matches!(s, State::Shown(Some(e)) if app.world().get_entity(*e).is_err())));
                for (center, x, z) in centers().flat_map(|c| (-6..=6).flat_map(move |x| (-6..=6).map(move |z| (c, x as f64 * spacing + 1.0, z as f64 * spacing + 1.0)))) {
                    let place = Square::at(Square::FINEST, DVec2::new(center.x + x, center.z + z));
                    assert_eq!(shown.iter().filter(|s| s.overlaps(place)).count(), 1, "frame {frame}, {x} {z} from {center}");
                }
            }
            if !complete || app.world().resource::<Pending>().0 == 0 {
                return replaced;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the terrain is never complete");
    }

    /// Puts the camera at a height above the ground.
    fn look_from(app: &mut App, x: f64, height: f64, z: f64) -> SimVec {
        let view = SimVec::new(x, app.world().resource::<Session>().world.terrain.surface(x, z) + height, z);
        app.world_mut().resource_mut::<Viewpoint>().0 = view;
        view
    }

    /// Squares of the land and what shows them.
    fn land(app: &App) -> HashMap<Square, Option<Entity>> {
        let shown = |state: &State| if let State::Shown(e) = state { Some(*e) } else { None };
        app.world().resource::<Surfaces>().0[0].squares.iter().filter_map(|(s, state)| shown(state).map(|e| (*s, e))).collect()
    }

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
        // The first trees are visible at every distance, and the last ones only from nearby.
        for (tree, visible) in [(near[0], true), (near[near.len() - 1], true), (distant[0], true), (distant[distant.len() - 1], false)] {
            let before = land(&app);
            assert!(fell(&mut app, tree));
            assert_eq!(replaced_without_gap(&mut app, 70.0, true), visible as usize);
            let after = land(&app);
            assert!(before.keys().all(|s| after.contains_key(s)));
            let changed: Vec<Square> = after.iter().filter(|(s, e)| before.get(*s) != Some(*e)).map(|(s, _)| *s).collect();
            let place = DVec2::new(tree.foot.x, tree.foot.z);
            let wanted: Vec<Square> = after.keys().copied().filter(|s| visible && Square::at(s.level, place) == *s).collect();
            assert_eq!(changed, wanted);
            assert_eq!((before.len(), wanted.len()), (after.len(), visible as usize));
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

    #[test]
    fn farmland_costs_little_more_than_wild_land() {
        let look = Look { environment: Environment::default(), ground: Ground::default() };
        let library = kazakiri_testing::library();
        let wild = kazakiri_testing::entry("name = 'Wild'\nsize = '10km'\n[layers.land]\ntype = 'plateau'\nat = [0, 0]\nradius = '3km'\nheight = '40m'\nblend = '600m'");
        let mut surfaces = [Terrain::new(&wild, &library).unwrap(), paint::tests::farmland()].map(|t| Surface::new(Extent::Map(t.half_size), ground::LEVELS, &look, Handle::default(), ground::Land::new(Arc::new(t), &look)));
        for height in [2.0, 150.0, 3000.0] {
            let [wild, farmed] = surfaces.each_mut().map(|s| {
                let squares = s.choose(SimVec::new(100.0, 40.0 + height, 100.0));
                squares.into_iter().map(|q| s.builder.mesh(q, &Felled::default()).count_vertices() / 3).sum::<usize>()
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
