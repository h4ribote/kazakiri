//! Models of units. Which parts move, and by what, comes from the model definitions.

use crate::place::{Origin, Screen, Stage};
use crate::session::{Content, Session};
use crate::view::View;
use bevy::gltf::GltfExtras;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;
use kazakiri_data::{Id, Model};
use kazakiri_sim::UnitId;
use std::sync::Arc;

/// Root entity of a shown unit; its transform is the position and attitude of the center.
#[derive(Component)]
pub struct Shown {
    pub unit: UnitId,
    model: Arc<Model>,
    parts: HashMap<String, Part>,
}

struct Part {
    entity: Entity,
    rest: Quat,
    axis: Vec3,
}

/// Entities of the shown units.
#[derive(Resource, Default)]
pub struct Cast(pub HashMap<UnitId, Entity>);

pub struct ModelPlugin;

impl Plugin for ModelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Cast>()
            .add_observer(find_parts)
            .add_systems(OnExit(Screen::Mission), |mut cast: ResMut<Cast>| cast.0.clear())
            .add_systems(Update, (match_units, place_units, move_parts).chain().in_set(Stage::Place));
    }
}

/// Path of a model file for the asset server, whose root is the folder of the packs.
fn asset_path(content: &Content, id: &Id) -> Option<String> {
    let entry = content.library.models.get(id)?;
    let folder = entry.folder.components().rev().take(3).collect::<Vec<_>>();
    let folder: Vec<String> = folder.iter().rev().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    Some(format!("{}/{}", folder.join("/"), entry.value.file))
}

/// Adds models of units that have appeared and removes those of units that are gone.
fn match_units(mut commands: Commands, assets: Res<AssetServer>, content: Res<Content>, session: Res<Session>, mut cast: ResMut<Cast>) {
    cast.0.retain(|unit, entity| {
        let exists = session.world.get(*unit).is_some();
        if !exists {
            commands.entity(*entity).despawn();
        }
        exists
    });
    for unit in session.world.units() {
        if cast.0.contains_key(&unit.id) {
            continue;
        }
        let (Some(id), Some(model)) = (&unit.kind.def.model, &unit.kind.model) else { continue };
        let Some(path) = asset_path(&content, id) else { continue };
        let root = commands.spawn((Shown { unit: unit.id, model: model.clone(), parts: HashMap::default() }, Transform::default(), Visibility::default(), DespawnOnExit(Screen::Mission))).id();
        commands.entity(root).with_child((WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(path))), Transform::from_translation(-unit.kind.center.as_vec3())));
        cast.0.insert(unit.id, root);
    }
}

fn hinge_axis(extras: &str) -> Option<Vec3> {
    let value: serde_json::Value = serde_json::from_str(extras).ok()?;
    let list: Vec<f32> = value.get("hinge_axis")?.as_array()?.iter().filter_map(|v| v.as_f64()).map(|v| v as f32).collect();
    <[f32; 3]>::try_from(list).ok().map(|a| Vec3::from(a).normalize())
}

fn find_parts(ready: On<WorldInstanceReady>, mut commands: Commands, parents: Query<&ChildOf>, children: Query<&Children>, mut shown: Query<&mut Shown>, nodes: Query<(&Name, &Transform, Option<&GltfExtras>)>) {
    let Ok(owner) = parents.get(ready.entity) else { return };
    let Ok(mut shown) = shown.get_mut(owner.parent()) else { return };
    for entity in children.iter_descendants(ready.entity) {
        let Ok((name, transform, extras)) = nodes.get(entity) else { continue };
        if shown.model.hidden.iter().any(|h| h == name.as_str()) {
            commands.entity(entity).insert(Visibility::Hidden);
        }
        let axis = extras.and_then(|e| hinge_axis(&e.value)).unwrap_or(Vec3::X);
        shown.parts.insert(name.to_string(), Part { entity, rest: transform.rotation, axis });
    }
}

fn place_units(session: Res<Session>, origin: Res<Origin>, mut shown: Query<(&Shown, &mut Transform)>) {
    for (s, mut t) in &mut shown {
        if let Some(unit) = session.world.get(s.unit) {
            let (position, attitude) = session.shown(unit);
            t.translation = origin.local(position);
            t.rotation = attitude.as_quat();
        }
    }
}

fn move_parts(session: Res<Session>, view: Res<View>, shown: Query<&Shown>, mut parts: Query<(&mut Transform, &mut Visibility), Without<Shown>>) {
    for s in &shown {
        let Some(unit) = session.world.get(s.unit) else { continue };
        let mut angles: HashMap<&str, f64> = HashMap::default();
        for a in s.model.animations.values() {
            let Some(value) = unit.input(&a.input) else { continue };
            let k = (value - a.from[0]) / (a.from[1] - a.from[0]);
            let angle = a.to[0] + (a.to[1] - *a.to[0]) * k;
            a.parts.iter().for_each(|p| *angles.entry(p).or_default() += angle);
        }
        for (name, angle) in angles {
            if let Some((part, Ok((mut t, _)))) = s.parts.get(name).map(|p| (p, parts.get_mut(p.entity))) {
                t.rotation = part.rest * Quat::from_axis_angle(part.axis, angle as f32);
            }
        }
        let inside = view.cockpit && s.unit == session.world.player();
        for name in &s.model.hidden_from_cockpit {
            if let Some(Ok((_, mut v))) = s.parts.get(name).map(|p| parts.get_mut(p.entity)) {
                v.set_if_neq(if inside { Visibility::Hidden } else { Visibility::Inherited });
            }
        }
    }
}
