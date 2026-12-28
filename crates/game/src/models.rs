//! Models of units with their moving parts, flames and visible stores. Which parts move, and by what, comes from the model definitions.

use crate::place::{Origin, Phase, Screen, Stage, Viewpoint};
use crate::session::{Content, Session, Tick, begin};
use crate::view::View;
use crate::wrecks::{self, Wreck};
use bevy::asset::{LoadState, RecursiveDependencyLoadState};
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::VisibilitySystems;
use bevy::gltf::GltfExtras;
use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::world_serialization::{WorldAsset, WorldInstanceReady};
use kazakiri_data::model::{SETUP_INPUT, numbered};
use kazakiri_data::unit::{Component as Spec, Motion};
use kazakiri_data::{Id, Model};
use kazakiri_sim::flight::facing;
use kazakiri_sim::glam::{DQuat, DVec3};
use kazakiri_sim::kind::Place;
use kazakiri_sim::world::TICK;
use kazakiri_sim::{Kind, Unit, UnitId};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Root entity of a shown unit; its transform is the position and attitude of the center.
#[derive(Component)]
pub struct Shown {
    pub unit: UnitId,
    kind: Arc<Kind>,
    /// Last position and attitude of the unit after it was destroyed, and their time.
    fell: Option<(DVec3, DQuat, f64)>,
    joints: Vec<Joint>,
    /// Values of the animations and then of the slides in the order of the model.
    values: Vec<Smooth>,
    /// Parts of the cycles in the order of the model, each in the order in which it is shown.
    cycles: Vec<Vec<Option<Entity>>>,
    /// Parts of the `shows` in the order of the model.
    shows: Vec<Vec<Entity>>,
    hidden_inside: Vec<Entity>,
    /// All parts that are not always shown, each one once.
    fickle: Vec<Entity>,
    flames: Vec<Flame>,
    stores: Vec<Store>,
    /// Moving parts that carry the places in `POSTS`, with these places relative to the parts.
    posts: [Option<(Entity, Vec3)>; 3],
    /// Moving parts that carry instruments, with the way back from their place at rest.
    carriers: Vec<(String, Entity, Mat4)>,
}

/// Mounts from which the player looks: the seat, the sight, and the sight of a vehicle that is set up.
const POSTS: [&str; 3] = ["eye", "sight", "sight_up"];

/// Where these mounts of the player's unit are now, relative to its center in body axes.
#[derive(Resource, Default)]
pub struct Posts {
    unit: Option<UnitId>,
    places: [Option<DVec3>; 3],
    /// Movements since the rest of the parts that carry instruments, about the center of the unit.
    carriers: Vec<(String, Mat4)>,
}

impl Posts {
    /// Places of the seat and the sight on a unit. Until its model has moved they are those of the parts at rest.
    pub fn of(&self, unit: &Unit) -> [Option<DVec3>; 2] {
        let [eye, sight, raised] = if self.unit == Some(unit.id) { self.places } else { resting(&unit.kind) };
        [eye, raised.filter(|_| unit.is_set_up()).or(sight)]
    }

    /// Whether the sight of a unit stands on something that its setup has raised above the hull.
    pub fn is_raised(&self, unit: &Unit) -> bool {
        unit.is_set_up() && resting(&unit.kind)[2].is_some()
    }

    /// Movement of a part since its rest, if it carries instruments of a unit.
    pub fn moved(&self, unit: &Unit, part: &str) -> Mat4 {
        self.carriers.iter().find(|c| self.unit == Some(unit.id) && c.0 == part).map_or(Mat4::IDENTITY, |c| c.1)
    }
}

/// Places of `POSTS` relative to the center while all parts are at rest.
fn resting(kind: &Kind) -> [Option<DVec3>; 3] {
    POSTS.map(|name| kind.model.as_ref()?.mounts.get(name).map(|m| m.at - kind.center))
}

/// Part that turns about a hinge or moves along a line.
struct Joint {
    entity: Entity,
    /// Place and turn within the carrying part.
    rest: Transform,
    axis: Vec3,
    /// Animations and slides that add up, as indices into those of the model.
    animations: Vec<usize>,
    slides: Vec<usize>,
}

struct Flame {
    entity: Entity,
    mount: Transform,
    input: String,
    /// Length and width relative to the cone of unit size.
    size: Vec2,
}

/// Loaded unit on a mount of a launcher.
struct Store {
    entity: Entity,
    component: usize,
    mount: usize,
}

/// Bridges the time between two ticks for values that change only then.
#[derive(Clone, Copy, Default)]
struct Smooth {
    from: f64,
    to: f64,
    since: f64,
    /// Time of the last picture.
    seen: f64,
}

/// Longest time between two pictures, in ticks, over which a value moves evenly. After a longer one, such as the run of a mission up to a single picture, it is shown as it is.
const BRIDGED: f64 = 4.0;

impl Smooth {
    fn follow(&mut self, value: f64, now: f64) -> f64 {
        let at = |s: &Smooth| s.from + (s.to - s.from) * ((now - s.since) / TICK).clamp(0.0, 1.0);
        if value != self.to {
            let from = if now - self.seen > BRIDGED * TICK { value } else { at(self) };
            *self = Smooth { from, to: value, since: now, seen: now };
        }
        self.seen = now;
        at(self)
    }
}

/// Scene of the model that carries the parts of a unit.
#[derive(Component)]
struct Body;

/// Scene whose definition only hides parts.
#[derive(Component)]
struct Plain(Arc<Model>);

/// Entities of the shown units.
#[derive(Resource, Default)]
pub struct Cast(pub HashMap<UnitId, Entity>);

/// Scenes of every model that can appear in the mission, loaded before it starts.
#[derive(Resource, Default)]
pub struct Wardrobe {
    scenes: HashMap<Id, Handle<WorldAsset>>,
    cone: Handle<Mesh>,
    fire: Handle<StandardMaterial>,
    core: Handle<StandardMaterial>,
}

impl Wardrobe {
    /// Whether every model has arrived. A file that cannot be read counts as arrived, and what depends on it stays invisible.
    pub fn complete(&self, assets: &AssetServer) -> bool {
        self.scenes.values().all(|s| matches!(assets.load_state(s), LoadState::Failed(_)) || matches!(assets.recursive_dependency_load_state(s), RecursiveDependencyLoadState::Loaded | RecursiveDependencyLoadState::Failed(_)))
    }
}

#[cfg(test)]
impl Wardrobe {
    /// Whether a model of the mission has arrived with everything that it needs.
    pub fn loaded(&self, id: &Id, assets: &AssetServer) -> bool {
        self.scenes.get(id).is_some_and(|s| assets.is_loaded_with_dependencies(s))
    }
}

pub struct ModelPlugin;

impl Plugin for ModelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Cast>()
            .init_resource::<Wardrobe>()
            .init_resource::<Posts>()
            .add_observer(find_parts)
            .add_systems(OnEnter(Screen::Mission), fill_wardrobe.after(begin).run_if(resource_exists::<Session>))
            .add_systems(OnExit(Screen::Mission), |mut cast: ResMut<Cast>| cast.0.clear())
            .add_systems(Tick, trace_fall)
            .add_systems(Update, (match_units, (place_units, wrecks::sink)).chain().in_set(Stage::Place))
            .add_systems(Update, rehearse.in_set(Stage::Place).run_if(in_state(Phase::Loading)))
            // After new scenes have been spawned, so that their first frame already shows the right pose.
            .add_systems(PostUpdate, ((move_parts, find_posts).chain(), show_flames, show_stores).before(TransformSystems::Propagate).before(VisibilitySystems::VisibilityPropagate).run_if(in_state(Screen::Mission).and_then(resource_exists::<Session>)));
    }
}

/// Path of a model file for the asset server, whose root is the folder of the packs.
fn asset_path(content: &Content, id: &Id) -> Option<String> {
    let entry = content.library.models.get(id)?;
    let folder = entry.folder.strip_prefix(&content.packs).ok()?;
    let steps = folder.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).chain([entry.value.file.clone()]);
    Some(steps.collect::<Vec<_>>().join("/"))
}

/// Ids of all units that a mission can show, including those that launchers release.
fn everyone(session: &Session, content: &Content) -> BTreeSet<Id> {
    let placed = session.world.mission().mission.units.values().map(|p| p.unit.clone());
    let mut open: Vec<Id> = session.world.units().iter().map(|u| u.kind.id.clone()).chain(placed).collect();
    let mut all = BTreeSet::new();
    while let Some(id) = open.pop() {
        if let Some(unit) = content.library.units.get(&id).filter(|_| !all.contains(&id)) {
            open.extend(unit.value.components.values().filter_map(|c| if let Spec::Launcher(l) = c { Some(l.unit.clone()) } else { None }));
            all.insert(id);
        }
    }
    all
}

fn fill_wardrobe(mut wardrobe: ResMut<Wardrobe>, content: Res<Content>, session: Res<Session>, assets: Res<AssetServer>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let racks = |unit: &kazakiri_data::Unit| unit.components.values().filter_map(|c| if let Spec::Launcher(l) = c { l.rack.clone() } else { None }).collect::<Vec<_>>();
    let models = everyone(&session, &content).iter().map(|id| &content.library.units[id].value).flat_map(|u| u.model.clone().into_iter().chain(racks(u))).collect::<BTreeSet<_>>();
    let scenes = models.into_iter().filter_map(|id| Some((id.clone(), assets.load(GltfAssetLabel::Scene(0).from_asset(asset_path(&content, &id)?))))).collect();
    let mut glow = |color| materials.add(StandardMaterial { base_color: color, unlit: true, alpha_mode: AlphaMode::Add, fog_enabled: false, ..default() });
    let (fire, core) = (glow(Color::srgba(1.0, 0.42, 0.14, 0.42)), glow(Color::srgba(0.75, 0.70, 1.0, 0.75)));
    *wardrobe = Wardrobe { scenes, cone: meshes.add(Cone { radius: 1.0, height: 1.0 }.mesh().resolution(10)), fire, core };
}

/// Shows every model once behind the veil, so that the renderer has prepared all of them before the first one appears.
fn rehearse(mut commands: Commands, wardrobe: Res<Wardrobe>, view: Res<Viewpoint>, origin: Res<Origin>, camera: Single<&Transform, With<Camera3d>>, actors: Query<(), With<Rehearsal>>) {
    if !actors.is_empty() || view.0 == DVec3::ZERO {
        return;
    }
    let place = origin.local(view.0) + camera.forward() * 150.0;
    for scene in wardrobe.scenes.values() {
        commands.spawn((Rehearsal, WorldAssetRoot(scene.clone()), Transform::from_translation(place), DespawnOnExit(Phase::Loading), DespawnOnExit(Screen::Mission)));
    }
    for material in [&wardrobe.fire, &wardrobe.core] {
        commands.spawn((Rehearsal, Mesh3d(wardrobe.cone.clone()), MeshMaterial3d(material.clone()), NotShadowCaster, Transform::from_translation(place), DespawnOnExit(Phase::Loading), DespawnOnExit(Screen::Mission)));
    }
}

/// Shown only during the rehearsal.
#[derive(Component)]
pub struct Rehearsal;

/// Adds models of units that have appeared and removes those of units that are gone.
fn match_units(mut commands: Commands, wardrobe: Res<Wardrobe>, content: Res<Content>, session: Res<Session>, shown: Query<&Shown>, mut cast: ResMut<Cast>) {
    cast.0.retain(|unit, entity| {
        let exists = session.world.get(*unit).is_some();
        if !exists {
            // Sunken ships go on to the ground.
            let last = shown.get(*entity).ok().and_then(|s| Some((&s.kind, s.fell?)));
            match last.and_then(|(kind, (at, turn, time))| Wreck::of(kind, at, turn, &session.world.terrain, time)) {
                Some(wreck) => _ = commands.entity(*entity).remove::<Shown>().insert(wreck),
                None => commands.entity(*entity).despawn(),
            }
        }
        exists
    });
    for unit in session.world.units() {
        if cast.0.contains_key(&unit.id) {
            continue;
        }
        let kind = &unit.kind;
        let (Some(id), Some(model)) = (&kind.def.model, &kind.model) else { continue };
        let Some(scene) = wardrobe.scenes.get(id) else { continue };
        let root = commands.spawn((Transform::default(), Visibility::default(), DespawnOnExit(Screen::Mission))).id();
        commands.entity(root).with_child((Body, WorldAssetRoot(scene.clone()), Transform::from_translation(-kind.center.as_vec3())));

        let mut flames = vec![];
        for f in model.flames.values() {
            let Some(mount) = model.mounts.get(&f.mount) else { continue };
            let mount = Transform::from_translation((mount.at - kind.center).as_vec3());
            // A long outer flame and a short bright core.
            for (width, length, material) in [(1.0, 1.0, &wardrobe.fire), (0.62, 0.5, &wardrobe.core)] {
                let entity = commands.spawn((Mesh3d(wardrobe.cone.clone()), MeshMaterial3d(material.clone()), NotShadowCaster, Visibility::Hidden, Transform::default(), ChildOf(root))).id();
                flames.push(Flame { entity, mount, input: f.input.clone(), size: Vec2::new((f.radius * width) as f32, (f.length * length) as f32) });
            }
        }

        let mut stores = vec![];
        for (component, e) in kind.equipment.iter().enumerate() {
            let Spec::Launcher(launcher) = &e.spec else { continue };
            // The model hangs with its origin on the mount.
            let hangs = |place: &Place| Transform::from_translation(place.at.as_vec3()).with_rotation(facing(place.direction).as_quat());
            if let Some((scene, model)) = launcher.rack.as_ref().and_then(|id| Some((wardrobe.scenes.get(id)?, content.library.models.get(id)?.value.clone()))) {
                for place in e.mounts.iter().take(launcher.mounts.len()) {
                    commands.spawn((Plain(model.clone()), WorldAssetRoot(scene.clone()), hangs(place), ChildOf(root)));
                }
            }
            let Some(loaded) = content.kinds.get(&launcher.unit).ok().filter(|_| launcher.shown) else { continue };
            let (Some(scene), Some(model)) = (loaded.def.model.as_ref().and_then(|id| wardrobe.scenes.get(id)), &loaded.model) else { continue };
            for (mount, place) in e.mounts.iter().enumerate().take(launcher.mounts.len()) {
                let entity = commands.spawn((Plain(model.clone()), WorldAssetRoot(scene.clone()), hangs(place), ChildOf(root))).id();
                stores.push(Store { entity, component, mount });
            }
        }
        commands.entity(root).insert(Shown { unit: unit.id, kind: kind.clone(), fell: None, joints: vec![], values: vec![], cycles: vec![], shows: vec![], hidden_inside: vec![], fickle: vec![], flames, stores, posts: [None; 3], carriers: vec![] });
        cast.0.insert(unit.id, root);
    }
}

/// Names of parts that a definition mentions but its file does not contain.
fn missing(model: &Model, exists: impl Fn(&str) -> bool) -> BTreeSet<&str> {
    let moved = model.animations.values().flat_map(|a| &a.parts).chain(model.slides.values().flat_map(|s| &s.parts));
    let carriers = model.mounts.values().filter_map(|m| m.part.as_ref()).chain(model.instruments.values().filter_map(|i| i.part()));
    let switched = model.cycles.values().flat_map(|c| &c.parts).chain(model.shows.values().flat_map(|s| &s.parts));
    moved.chain(switched).chain(carriers).chain(&model.hidden).chain(&model.hidden_from_cockpit).map(|p| p.as_str()).filter(|p| !exists(p)).collect()
}

fn hinge_axis(extras: &str) -> Option<Vec3> {
    let value: serde_json::Value = serde_json::from_str(extras).ok()?;
    let list: Vec<f32> = value.get("hinge_axis")?.as_array()?.iter().filter_map(|v| v.as_f64()).map(|v| v as f32).collect();
    <[f32; 3]>::try_from(list).ok().map(|a| Vec3::from(a).normalize_or(Vec3::X))
}

/// Radius in metres below which a part casts no shadow, because nobody would miss it.
const SHADOWLESS: f32 = 0.8;

fn find_parts(
    ready: On<WorldInstanceReady>, mut commands: Commands, bodies: Query<&ChildOf, With<Body>>, plain: Query<&Plain>, parents: Query<&ChildOf>, children: Query<&Children>, mut shown: Query<&mut Shown>,
    nodes: Query<(&Name, &Transform, Option<&GltfExtras>)>, transforms: Query<&Transform>, bounds: Query<&Aabb>, (paints, materials): (Query<&MeshMaterial3d<StandardMaterial>>, Res<Assets<StandardMaterial>>), mut checked: Local<BTreeSet<Id>>,
) {
    // Glass and the disc of a turning rotor let the light through.
    let clear = |entity| paints.get(entity).ok().and_then(|p| materials.get(&p.0)).is_some_and(|m| m.alpha_mode == AlphaMode::Blend);
    let mut simplify = |model: &Model, hidden: &BTreeSet<&str>| {
        for entity in children.iter_descendants(ready.entity) {
            if nodes.get(entity).is_ok_and(|(name, ..)| hidden.contains(name.as_str()) || model.hidden.iter().any(|h| h == name.as_str())) {
                commands.entity(entity).insert(Visibility::Hidden);
            }
            if bounds.get(entity).is_ok_and(|b| Vec3::from(b.half_extents).length() < SHADOWLESS) || clear(entity) {
                commands.entity(entity).insert(NotShadowCaster);
            }
        }
    };
    if let Ok(Plain(model)) = plain.get(ready.entity) {
        return simplify(model, &covered_at_rest(model));
    }
    let Ok(root) = bodies.get(ready.entity).map(|b| b.parent()) else { return };
    let Ok(mut shown) = shown.get_mut(root) else { return };
    let kind = shown.kind.clone();
    let Some(model) = &kind.model else { return };
    simplify(model, &BTreeSet::new());
    shown.values = vec![Smooth::default(); model.animations.len() + model.slides.len()];
    let mut parts: HashMap<&str, Entity> = HashMap::default();
    for entity in children.iter_descendants(ready.entity) {
        let Ok((name, transform, extras)) = nodes.get(entity) else { continue };
        parts.insert(name.as_str(), entity);
        let named = |parts: &[String]| parts.iter().any(|p| p == name.as_str());
        let animations: Vec<usize> = model.animations.values().enumerate().filter(|(_, a)| named(&a.parts)).map(|(i, _)| i).collect();
        let slides: Vec<usize> = model.slides.values().enumerate().filter(|(_, s)| named(&s.parts)).map(|(i, _)| i).collect();
        if !animations.is_empty() || !slides.is_empty() {
            let axis = extras.and_then(|e| hinge_axis(&e.value)).unwrap_or(Vec3::X);
            shown.joints.push(Joint { entity, rest: *transform, axis, animations, slides });
        }
        if model.hidden_from_cockpit.iter().any(|h| h == name.as_str()) {
            shown.hidden_inside.push(entity);
        }
    }

    shown.cycles = model.cycles.values().map(|c| c.parts.iter().map(|p| parts.get(p.as_str()).copied()).collect()).collect();
    shown.shows = model.shows.values().map(|s| s.parts.iter().filter_map(|p| parts.get(p.as_str()).copied()).collect()).collect();
    let fickle: BTreeSet<Entity> = shown.cycles.iter().flatten().flatten().chain(shown.shows.iter().flatten()).chain(&shown.hidden_inside).copied().collect();
    shown.fickle = fickle.into_iter().collect();

    if let Some(id) = kind.def.model.as_ref().filter(|id| checked.insert((*id).clone())) {
        missing(model, |p| parts.contains_key(p)).iter().for_each(|p| warn!("model \"{id}\" has no part \"{p}\""));
    }

    // Stores and flames on moving parts become children of these parts. Definitions give their places at rest and relative to the model.
    let resting = |part: Entity| {
        let mut chain = transforms.get(part).copied().unwrap_or_default();
        for above in parents.iter_ancestors(part).take_while(|e| *e != root) {
            chain = transforms.get(above).copied().unwrap_or_default() * chain;
        }
        chain
    };
    let carrier = |mount: &str| model.mounts.get(mount).and_then(|m| m.part.as_deref()).and_then(|p| parts.get(p)).copied();
    let on_part = |part: Entity, pose: Transform| Transform::from_matrix(resting(part).to_matrix().inverse() * pose.to_matrix());
    let shown = &mut *shown;
    let post = |name: &str| carrier(name).map(|part| (part, on_part(part, Transform::from_translation((model.mounts[name].at - kind.center).as_vec3())).translation));
    shown.posts = POSTS.map(post);
    let carriers: BTreeSet<&String> = model.instruments.values().filter_map(|i| i.part()).collect();
    shown.carriers = carriers.into_iter().filter_map(|name| parts.get(name.as_str()).map(|part| (name.clone(), *part, resting(*part).to_matrix().inverse()))).collect();
    for s in &shown.stores {
        let Spec::Launcher(launcher) = &kind.equipment[s.component].spec else { continue };
        if let Some(part) = carrier(&launcher.mounts[s.mount]) {
            let pose = transforms.get(s.entity).copied().unwrap_or_default();
            commands.entity(s.entity).insert((on_part(part, pose), ChildOf(part)));
        }
    }
    let mounts = model.flames.values().filter(|f| model.mounts.contains_key(&f.mount)).flat_map(|f| [&f.mount; 2]);
    for (f, mount) in shown.flames.iter_mut().zip(mounts) {
        if let Some(part) = carrier(mount) {
            f.mount = on_part(part, f.mount);
            commands.entity(f.entity).insert(ChildOf(part));
        }
    }
}

/// Follows destroyed units until they are gone.
fn trace_fall(session: Res<Session>, mut shown: Query<&mut Shown>) {
    for unit in session.world.units().iter().filter(|u| !u.alive()) {
        if let Some(mut s) = shown.iter_mut().find(|s| s.unit == unit.id) {
            s.fell = Some((unit.position, unit.attitude, session.time()));
        }
    }
}

fn place_units(session: Res<Session>, origin: Res<Origin>, mut shown: Query<(&Shown, &mut Transform)>) {
    for (s, mut t) in &mut shown {
        if let Some(unit) = session.world.get(s.unit) {
            let (position, attitude) = session.shown(unit);
            t.set_if_neq(Transform { translation: origin.local(position), rotation: attitude.as_quat(), scale: Vec3::ONE });
        }
    }
}

/// Whether an input changes only once per tick, as the directions of components and the stages of a setup do.
fn ticks(input: &str) -> bool {
    input.starts_with(SETUP_INPUT) || input.rsplit_once('.').is_some_and(|(_, part)| !matches!(part, "recoil" | "spin") && numbered(part).is_none())
}

/// Value between two ends that belongs to an input between two others.
fn along(input: f64, from: [f64; 2], to: [f64; 2]) -> f64 {
    to[0] + (to[1] - to[0]) * (input - from[0]) / (from[1] - from[0])
}

/// Index of the part of a cycle that an input shows.
fn turn_of(input: f64, length: f64, parts: usize) -> usize {
    ((input / length).rem_euclid(1.0) * parts as f64) as usize % parts
}

/// Parts that something does not show while it hangs on a mount, where every input is 0.
fn covered_at_rest(model: &Model) -> BTreeSet<&str> {
    model.shows.values().filter(|s| !(s.from[0]..=s.from[1]).contains(&0.0)).flat_map(|s| &s.parts).map(String::as_str).collect()
}

/// Parts that a unit does not show now, because of the cycles and the ranges of its model. A range without its input hides nothing.
fn covered(unit: &Unit, model: &Model, cycles: &[Vec<Option<Entity>>], shows: &[Vec<Entity>]) -> Vec<Entity> {
    let mut covered = vec![];
    for (cycle, parts) in model.cycles.values().zip(cycles) {
        let turn = parts[turn_of(unit.input(&cycle.input).unwrap_or(0.0), *cycle.length, parts.len())];
        covered.extend(parts.iter().filter(|p| **p != turn).flatten());
    }
    for (show, parts) in model.shows.values().zip(shows) {
        if unit.input(&show.input).is_some_and(|value| !(show.from[0]..=show.from[1]).contains(&value)) {
            covered.extend(parts);
        }
    }
    covered
}

fn move_parts(session: Res<Session>, view: Res<View>, posts: Res<Posts>, mut shown: Query<(Entity, &mut Shown)>, mut parts: Query<&mut Transform, Without<Shown>>, mut visible: Query<&mut Visibility>) {
    let inside = view.inside(&session, &posts);
    let now = session.time();
    for (root, mut s) in &mut shown {
        let Shown { unit, kind, joints, values, cycles, shows, hidden_inside, fickle, .. } = &mut *s;
        let (Some(unit), Some(model)) = (session.world.get(*unit), &kind.model) else { continue };
        let own = inside && unit.id == session.world.player();
        // The sight of a ship looks past its masts and funnels in every direction, and so do a periscope and a sight on a raised mast.
        let past = own && if matches!(kind.def.motion, Motion::Ship(_)) { view.magnified || unit.submerged() } else { view.magnified && posts.is_raised(unit) };
        if let Ok(mut v) = visible.get_mut(root) {
            v.set_if_neq(if past { Visibility::Hidden } else { Visibility::Inherited });
        }
        if !fickle.is_empty() {
            let mut covered = covered(unit, model, cycles, shows);
            covered.extend(hidden_inside.iter().filter(|_| own));
            for part in fickle.iter() {
                if let Ok(mut v) = visible.get_mut(*part) {
                    v.set_if_neq(if covered.contains(part) { Visibility::Hidden } else { Visibility::Inherited });
                }
            }
        }
        // Angles of the animations and then ways of the slides.
        let turns = model.animations.values().map(|a| (&a.input, a.from, a.to.map(|a| *a)));
        let ways = model.slides.values().map(|s| (&s.input, s.from, s.to.map(|w| *w)));
        let mut moves = vec![0.0; values.len()];
        for (((input, from, to), smooth), moved) in turns.chain(ways).zip(values.iter_mut()).zip(&mut moves) {
            let Some(value) = unit.input(input) else { continue };
            *moved = along(if ticks(input) { smooth.follow(value, now) } else { value }, from, to);
        }
        let (angles, ways) = moves.split_at(model.animations.len().min(moves.len()));
        for joint in joints {
            if let Ok(mut t) = parts.get_mut(joint.entity) {
                let angle: f64 = joint.animations.iter().map(|i| angles[*i]).sum();
                let way: DVec3 = joint.slides.iter().map(|i| model.slides[*i].direction.normalize_or_zero() * ways[*i]).sum();
                let turn = Quat::from_axis_angle(joint.axis, (angle % std::f64::consts::TAU) as f32);
                t.set_if_neq(Transform { translation: joint.rest.translation + way.as_vec3(), rotation: joint.rest.rotation * turn, scale: joint.rest.scale });
            }
        }
    }
}

/// Finds the places from which the player looks after the parts that carry them have moved.
fn find_posts(session: Res<Session>, cast: Res<Cast>, shown: Query<&Shown>, transforms: Query<&Transform>, parents: Query<&ChildOf>, mut posts: ResMut<Posts>) {
    let Some(unit) = session.player() else { return };
    let mut places = resting(&unit.kind);
    let mut carriers = vec![];
    if let Some((root, s)) = cast.0.get(&unit.id).and_then(|root| Some((*root, shown.get(*root).ok()?))) {
        for (name, part, back) in &s.carriers {
            let chain = [*part].into_iter().chain(parents.iter_ancestors(*part)).take_while(|e| *e != root);
            let now = chain.fold(Mat4::IDENTITY, |below, e| transforms.get(e).map_or(below, |t| t.to_matrix() * below));
            carriers.push((name.clone(), now * *back));
        }
        for (place, (part, at)) in places.iter_mut().zip(s.posts).filter_map(|(place, post)| Some((place, post?))) {
            let mut p = transforms.get(part).map_or(at, |t| t.transform_point(at));
            for above in parents.iter_ancestors(part).take_while(|e| *e != root) {
                p = transforms.get(above).map_or(p, |t| t.transform_point(p));
            }
            *place = Some(p.as_dvec3());
        }
    }
    *posts = Posts { unit: Some(unit.id), places, carriers };
}

fn show_flames(session: Res<Session>, shown: Query<&Shown>, mut flames: Query<(&mut Transform, &mut Visibility)>) {
    for s in &shown {
        let Some(unit) = session.world.get(s.unit) else { continue };
        for (i, f) in s.flames.iter().enumerate() {
            let Ok((mut t, mut v)) = flames.get_mut(f.entity) else { continue };
            let strength = if unit.alive() { unit.input(&f.input).unwrap_or(0.0) as f32 } else { 0.0 };
            if strength < 0.02 {
                v.set_if_neq(Visibility::Hidden);
                continue;
            }
            v.set_if_neq(Visibility::Inherited);
            let wave = 1.0 + 0.07 * (session.time() * 61.0 + i as f64 * 2.0).sin() as f32;
            let length = f.size.y * strength * wave;
            // The cone points along +Y in its own space and stands with its base in the nozzle.
            t.set_if_neq(f.mount * Transform { translation: Vec3::Z * length / 2.0, rotation: Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), scale: Vec3::new(f.size.x, length, f.size.x) });
        }
    }
}

/// Whether a mount still carries something. Mounts are emptied in turn, beginning with the first.
pub fn is_loaded(mount: usize, mounts: usize, full: u32, left: u32) -> bool {
    let used = full.saturating_sub(left) as usize;
    (used..full.max(left) as usize).take(mounts).any(|n| n % mounts == mount)
}

fn show_stores(session: Res<Session>, shown: Query<&Shown>, mut visible: Query<&mut Visibility>) {
    for s in &shown {
        let Some(unit) = session.world.get(s.unit) else { continue };
        for store in &s.stores {
            let Spec::Launcher(launcher) = &s.kind.equipment[store.component].spec else { continue };
            let loaded = is_loaded(store.mount, launcher.mounts.len(), launcher.count, unit.equipment[store.component].count);
            if let Ok(mut v) = visible.get_mut(store.entity) {
                v.set_if_neq(if loaded { Visibility::Inherited } else { Visibility::Hidden });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded(mounts: usize, full: u32, left: u32) -> Vec<usize> {
        (0..mounts).filter(|m| is_loaded(*m, mounts, full, left)).collect()
    }

    #[test]
    fn mounts_empty_in_turn() {
        assert_eq!([4, 3, 1, 0].map(|left| loaded(4, 4, left)), [vec![0, 1, 2, 3], vec![1, 2, 3], vec![3], vec![]]);
        assert_eq!([6, 4, 3, 1].map(|left| loaded(2, 6, left)), [vec![0, 1], vec![0, 1], vec![0, 1], vec![1]], "a magazine refills its mounts");
        assert_eq!(loaded(4, 2, 2), [0, 1]);
        assert_eq!(loaded(4, 4, 8), [0, 1, 2, 3], "a mission may load more than the definition");
    }

    #[test]
    fn cycles_show_their_parts_in_turn_in_both_directions() {
        let shown = |inputs: &[f64]| inputs.iter().map(|i| turn_of(*i, 0.2, 4)).collect::<Vec<_>>();
        assert_eq!(shown(&[0.0, 0.06, 0.11, 0.16, 0.21, 1000.06]), [0, 1, 2, 3, 0, 1]);
        assert_eq!(shown(&[-0.01, -0.06, -0.16, -1e-20]), [3, 2, 0, 0]);
    }

    #[test]
    fn parts_are_shown_while_every_range_holds_their_input() {
        let session = crate::session::tests::afloat();
        let ship = session.player().unwrap();
        let launcher = ship.kind.equipment.iter().zip(&ship.equipment).find(|(e, state)| matches!(e.spec, Spec::Launcher(_)) && state.count > 1).unwrap();
        let (name, count) = (&launcher.0.name, launcher.1.count as f64);
        let [a, b, c, d] = [1, 2, 3, 4].map(|i| Entity::from_raw_u32(i).unwrap());
        let hidden = |[low, high]: [f64; 2]| {
            let text = format!("file = 'a.glb'\nshows.full = {{ parts = ['a', 'b'], input = '{name}.count', from = [{low}, {high}] }}\nshows.any = {{ parts = ['b', 'c'], input = '{name}.count', from = [0, 5000] }}\nshows.other = {{ parts = ['d'], input = 'nothing.count', from = [7, 7] }}");
            let model: Model = toml::from_str(&text).unwrap();
            covered(ship, &model, &[], &[vec![a, b], vec![b, c], vec![d]])
        };
        assert_eq!([hidden([count, count]), hidden([0.0, count]), hidden([count, 5000.0])], [vec![], vec![], vec![]], "both ends belong to the range, and units without the input show everything");
        assert_eq!([hidden([count + 1.0, 5000.0]), hidden([0.0, count - 1.0])], [vec![a, b], vec![a, b]]);
    }

    #[test]
    fn unknown_parts_are_found() {
        let text = "file = 'a.glb'\nhidden = ['tank', 'cover']\n[mounts]\ngun = { at = [0, 0, 0], part = 'turret' }\n[animations]\nturn = { parts = ['turret', 'drum'], input = 'gun.azimuth', to = ['0rad', '1rad'] }\n[slides]\nrecoil = { parts = ['barrel'], input = 'gun.recoil', to = ['0m', '0.4m'] }\n[cycles]\ntrack = { parts = ['tank', 'belt'], input = 'travel_l', length = '0.2m' }";
        let model: Model = toml::from_str(text).unwrap();
        assert_eq!(missing(&model, |p| p == "turret" || p == "tank"), BTreeSet::from(["barrel", "belt", "cover", "drum"]));
        assert!(missing(&model, |_| true).is_empty());
    }

    #[test]
    fn only_directions_of_components_wait_for_ticks() {
        assert!(ticks("gun.azimuth") && ticks("radar.scan") && ticks("setup.spin"));
        assert!(!["gun.recoil", "gun.recoil_2", "gun.spin", "travel_l"].into_iter().any(ticks));
    }

    #[test]
    fn inputs_stand_for_values_between_two_ends() {
        assert_eq!([0.0, 0.5, 1.0].map(|i| along(i, [0.0, 1.0], [0.0, 0.4])), [0.0, 0.2, 0.4]);
        assert_eq!(along(15.0, [10.0, 20.0], [1.0, -1.0]), 0.0);
    }

    #[test]
    fn values_of_components_move_evenly_between_ticks() {
        let mut s = Smooth::default();
        let shown: Vec<f64> = (0..60).map(|i| s.follow((i / 6) as f64, i as f64 * TICK / 6.0)).collect();
        assert!(shown[12..].windows(2).all(|w| (w[1] - w[0] - 1.0 / 6.0).abs() < 1e-9), "{shown:?}");
        // The clock stands still at a picture that is taken long after the previous one.
        assert_eq!([s.follow(30.0, 4.0), s.follow(30.0, 4.0)], [30.0; 2]);
    }
}
