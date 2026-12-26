//! Land and sea as squares that become finer toward the camera. Meshes are built in the background, and a square stays until everything that replaces it is there.

use super::Look;
use crate::place::{Anchor, Screen, Viewpoint};
use bevy::light::NotShadowCaster;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};
use kazakiri_sim::glam::{DVec2, DVec3 as SimVec};
use kazakiri_terrain::noise::noise;
use std::sync::Arc;

/// Side of a square of level 0 in metres. Every level doubles it.
const FINEST: f64 = 512.0;
/// A square is divided when the camera is closer than this many of its sides.
const CLOSE: f64 = 1.3;
/// Extra distance before the parts of a divided square are joined again, which keeps squares from switching back and forth.
const MARGIN: f64 = 1.08;
/// Share of the camera height that counts as distance.
const HEIGHT_WEIGHT: f64 = 0.6;

/// Square of the map. Level 0 is the finest, and `x` and `z` count the squares of its level from the center of the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Square {
    pub level: u32,
    pub x: i32,
    pub z: i32,
}

impl Square {
    pub fn side(self) -> f64 {
        FINEST * (1u32 << self.level) as f64
    }

    /// Northwestern corner as world X and Z.
    pub fn corner(self) -> DVec2 {
        DVec2::new(self.x as f64, self.z as f64) * self.side()
    }

    /// Point of a grid with the given number of cells per side, relative to the corner. Points are moved at random to hide the grid; those on the border stay on it.
    pub fn point(self, i: usize, k: usize, cells: usize) -> DVec2 {
        let global = DVec2::new(self.x as f64 * cells as f64 + i as f64, self.z as f64 * cells as f64 + k as f64);
        let inside = |n: usize| if n.is_multiple_of(cells) { 0.0 } else { 1.0 };
        let inner = DVec2::new(inside(i), inside(k));
        let offset = DVec2::new(noise(global + DVec2::new(0.0, 5e5)), noise(global + DVec2::new(5e5, 0.0))) - 0.5;
        (DVec2::new(i as f64, k as f64) + offset * inner * 0.6) * self.side() / cells as f64
    }

    fn children(self) -> [Square; 4] {
        [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, k)| Square { level: self.level - 1, x: self.x * 2 + i, z: self.z * 2 + k })
    }

    fn overlaps(self, other: Square) -> bool {
        let level = self.level.max(other.level);
        let up = |s: Square| (s.x >> (level - s.level), s.z >> (level - s.level));
        up(self) == up(other)
    }

    fn distance(self, view: SimVec) -> f64 {
        let center = self.corner() + self.side() / 2.0;
        let away = (center - DVec2::new(view.x, view.z)).abs() - self.side() / 2.0;
        away.max(DVec2::ZERO).length().hypot(view.y.max(0.0) * HEIGHT_WEIGHT)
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
    /// Level of the largest squares.
    coarsest: u32,
    /// Haze hides everything beyond this distance.
    reach: f64,
    build: Arc<dyn Fn(Square) -> Mesh + Send + Sync>,
    material: Handle<StandardMaterial>,
    squares: HashMap<Square, State>,
    divided: HashSet<Square>,
    /// Replaced squares, which stay for one more frame so that the surface never has a gap.
    leaving: Vec<Entity>,
}

impl Surface {
    pub fn new(extent: Extent, coarsest: u32, look: &Look, material: Handle<StandardMaterial>, build: impl Fn(Square) -> Mesh + Send + Sync + 'static) -> Surface {
        Surface { extent, coarsest, reach: *look.environment.visibility * 1.5, build: Arc::new(build), material, squares: default(), divided: default(), leaving: vec![] }
    }

    /// Squares to show for a camera position.
    fn choose(&mut self, view: SimVec) -> HashSet<Square> {
        let level = self.coarsest;
        let side = Square { level, x: 0, z: 0 }.side();
        let range = |center: f64| match self.extent {
            Extent::Map(half) => (-(half / side).ceil() as i32, (half / side).ceil() as i32),
            Extent::Endless => (((center - self.reach) / side).floor() as i32, ((center + self.reach) / side).ceil() as i32),
        };
        let ((west, east), (north, south)) = (range(view.x), range(view.z));
        let mut open: Vec<Square> = (west..east).flat_map(|x| (north..south).map(move |z| Square { level, x, z })).collect();
        let (mut chosen, mut divided) = (HashSet::default(), HashSet::default());
        while let Some(square) = open.pop() {
            let distance = square.distance(view);
            let margin = if self.divided.contains(&square) { MARGIN } else { 1.0 };
            if distance > self.reach {
                continue;
            } else if square.level > 0 && distance < CLOSE * margin * square.side() {
                divided.insert(square);
                open.extend(square.children());
            } else {
                chosen.insert(square);
            }
        }
        self.divided = divided;
        chosen
    }

    /// Brings the surface up to date and returns the number of squares that are still being built.
    fn update(&mut self, commands: &mut Commands, meshes: &mut Assets<Mesh>, view: SimVec) -> usize {
        for entity in self.leaving.drain(..) {
            commands.entity(entity).despawn();
        }
        let chosen = self.choose(view);
        for &square in &chosen {
            self.squares.entry(square).or_insert_with(|| {
                let build = self.build.clone();
                State::Building(AsyncComputeTaskPool::get().spawn(async move { build(square) }))
            });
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
        for (square, state) in &mut self.squares {
            if !matches!(state, State::Built(_)) || waiting.iter().any(|w| w.overlaps(*square)) {
                continue;
            }
            let State::Built(mesh) = std::mem::replace(state, State::Shown(None)) else { unreachable!() };
            if mesh.count_vertices() > 0 {
                let corner = square.corner();
                let anchor = Anchor(SimVec::new(corner.x, 0.0, corner.y));
                let entity = commands.spawn((Mesh3d(meshes.add(*mesh)), MeshMaterial3d(self.material.clone()), anchor, NotShadowCaster, Transform::default(), DespawnOnExit(Screen::Mission)));
                *state = State::Shown(Some(entity.id()));
            }
        }
        for square in replaced {
            if let Some(State::Shown(Some(entity))) = self.squares.remove(&square) {
                self.leaving.push(entity);
            }
        }
        building.len()
    }
}

/// Surfaces of the running mission.
#[derive(Resource)]
pub struct Surfaces(pub Vec<Surface>);

/// Number of squares that are still being built.
#[derive(Resource, Default)]
pub struct Pending(pub usize);

pub fn stream(mut commands: Commands, mut surfaces: ResMut<Surfaces>, mut meshes: ResMut<Assets<Mesh>>, view: Res<Viewpoint>, mut pending: ResMut<Pending>) {
    pending.0 = surfaces.0.iter_mut().map(|s| s.update(&mut commands, &mut meshes, view.0)).sum();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::{Origin, PlacePlugin, Stage};
    use crate::scenery::SceneryPlugin;
    use crate::session::{Chosen, Content, SessionPlugin};
    use bevy::state::app::StatesPlugin;
    use kazakiri_data::pack::Entry;
    use kazakiri_data::{Id, IndexMap, Library};
    use kazakiri_sim::Kinds;
    use std::path::Path;

    /// The game without a window, with the mission of the standard pack and the same mission on a map without land.
    fn game() -> App {
        let mut library = Library::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        let entry = library.missions[&"std:training".into()].clone();
        let map = library.maps[&entry.value.map].clone();
        let bare = kazakiri_data::Map { layers: IndexMap::new(), ..(*map.value).clone() };
        library.maps.insert("test:bare".into(), Entry { value: Arc::new(bare), ..map });
        let mission = kazakiri_data::Mission { map: "test:bare".into(), ..(*entry.value).clone() };
        library.missions.insert("test:bare".into(), Entry { value: Arc::new(mission), ..entry });
        let kinds = Kinds::new(&library).unwrap();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin)).init_asset::<Mesh>().init_asset::<StandardMaterial>();
        app.insert_resource(Content { library: Arc::new(library), kinds, packs: "packs".into() }).insert_resource(Chosen("std:training".into())).init_state::<Screen>();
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
        let islands = enter(&mut app, "std:training");
        let mut last = islands;
        for (mission, wanted) in [("test:bare", None), ("std:training", Some(islands)), ("test:bare", None), ("std:training", Some(islands))] {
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
        app.insert_resource(Chosen("std:training".into()));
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
        enter(&mut app, "std:training");
        let mut replaced = 0;
        for frame in 0..400 {
            let far = frame as f64 * 45.0;
            app.world_mut().resource_mut::<Viewpoint>().0 = SimVec::new(-3000.0 + far, 60.0 + far * 0.2, 2000.0 - far * 0.6);
            app.update();
            let (view, origin) = (app.world().resource::<Viewpoint>().0, app.world().resource::<Origin>().0);
            let mut anchored = app.world_mut().query::<(&Anchor, &Transform)>();
            assert!(anchored.iter(app.world()).all(|(a, t)| t.translation == (a.0 - origin).as_vec3()));
            for surface in &app.world().resource::<Surfaces>().0 {
                replaced += surface.leaving.len();
                assert!(surface.leaving.iter().all(|e| app.world().get_entity(*e).is_ok()));
                let shown: Vec<Square> = surface.squares.iter().filter(|(_, s)| matches!(s, State::Shown(_))).map(|(s, _)| *s).collect();
                assert!(surface.squares.values().all(|s| !matches!(s, State::Shown(Some(e)) if app.world().get_entity(*e).is_err())));
                for (x, z) in (-6..=6).flat_map(|x| (-6..=6).map(move |z| (x as f64 * 900.0 + 1.0, z as f64 * 900.0 + 1.0))) {
                    let place = Square { level: 0, x: ((view.x + x) / FINEST).floor() as i32, z: ((view.z + z) / FINEST).floor() as i32 };
                    assert_eq!(shown.iter().filter(|s| s.overlaps(place)).count(), 1, "frame {frame}, {x} {z} from the camera");
                }
            }
        }
        assert!(replaced > 50, "only {replaced} squares were replaced");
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
            assert!((a.corner() + a.point(16, k, 16)).distance(b.corner() + b.point(0, k, 16)) < 1e-9);
            assert_eq!(b.point(0, k, 16).x, 0.0);
        }
    }
}
