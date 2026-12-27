//! Lets whole models dissolve while they stand between the outside camera and its unit. Of ships with a deck only what stands in the way dissolves, so that the deck stays below the unit. The shadows stay.

use crate::clearing::Clearing;
use crate::models::{Cast, Posts, Rehearsal};
use crate::place::{Phase, Screen, Stage};
use crate::session::Session;
use crate::view::View;
use bevy::asset::uuid_handle;
use bevy::mesh::MeshTag;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use kazakiri_sim::{Unit, UnitId};

const SHADER: Handle<Shader> = uuid_handle!("c2a7c1de-8b0f-4a55-9b1f-3a3f6d0f7e21");
/// Time in seconds in which a model dissolves or returns.
const SECONDS: f32 = 0.35;
/// Shares of the room's edge at which a model begins to dissolve and to return, which lie apart so that it does not switch back and forth.
const LIMITS: [f32; 2] = [0.4, 0.9];

type VeilMaterial = ExtendedMaterial<StandardMaterial, Thinned>;

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug, Default)]
struct Thinned {
    /// Room in which every pixel dissolves by itself. The default has none.
    #[uniform(100)]
    clearing: Clearing,
}

impl MaterialExtension for Thinned {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Handle(SHADER)
    }
}

/// How much of a model is left.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Share {
    now: f32,
    leaves: bool,
}

impl Share {
    /// Goes on toward the goal that the room gives.
    fn step(&mut self, left: f32, seconds: f32) {
        self.leaves = left < LIMITS[self.leaves as usize];
        let goal = !self.leaves as u8 as f32;
        self.now += (goal - self.now).clamp(-seconds / SECONDS, seconds / SECONDS);
    }
}

/// Models that are not whole, and the dissolving versions of the materials that were needed so far, each for whole models and for those in which only the room is cleared.
#[derive(Resource, Default)]
struct Veils {
    shares: HashMap<UnitId, Share>,
    materials: [HashMap<AssetId<StandardMaterial>, Handle<VeilMaterial>>; 2],
}

impl Veils {
    fn material(&mut self, solid: &Handle<StandardMaterial>, in_room: bool, solids: &Assets<StandardMaterial>, veiled: &mut Assets<VeilMaterial>) -> Option<Handle<VeilMaterial>> {
        let materials = &mut self.materials[in_room as usize];
        if let Some(known) = materials.get(&solid.id()) {
            return Some(known.clone());
        }
        let made = veiled.add(VeilMaterial { base: solids.get(solid)?.clone(), extension: Thinned::default() });
        materials.insert(solid.id(), made.clone());
        Some(made)
    }
}

/// Whether only the parts of a unit that stand in the way dissolve.
fn is_cut(unit: &Unit) -> bool {
    unit.kind.def.deck().is_some()
}

/// The usual material of a part that dissolves.
#[derive(Component)]
struct Solid(Handle<StandardMaterial>);

pub struct VeilPlugin;

impl Plugin for VeilPlugin {
    fn build(&self, app: &mut App) {
        app.world_mut().resource_mut::<Assets<Shader>>().insert(SHADER.id(), Shader::from_wesl(include_str!("../assets/veil.wesl"), "kazakiri/veil.wesl")).unwrap();
        app.add_plugins(MaterialPlugin::<VeilMaterial>::default())
            .init_resource::<Veils>()
            .add_systems(OnExit(Screen::Mission), |mut veils: ResMut<Veils>| *veils = Veils::default())
            .add_systems(Update, (step, dress, clear).chain().in_set(Stage::Place).run_if(in_state(Screen::Mission).and_then(resource_exists::<Session>)))
            .add_systems(Update, rehearse.in_set(Stage::Place).run_if(in_state(Phase::Loading)));
    }
}

/// Decides how much of every model is left in this frame.
fn step(session: Res<Session>, view: Res<View>, posts: Res<Posts>, clearing: Res<Clearing>, time: Res<Time>, mut veils: ResMut<Veils>) {
    let own = view.unit(&session).map(|u| u.id);
    let pose = view.pose(&session, &posts);
    veils.shares.retain(|id, _| session.world.get(*id).is_some());
    for unit in session.world.units() {
        let left = if Some(unit.id) == own { 1.0 } else { clearing.left_of(unit, session.shown(unit), &pose) };
        let whole = Share { now: 1.0, leaves: false };
        let mut share = veils.shares.get(&unit.id).copied().unwrap_or(whole);
        if is_cut(unit) {
            share.leaves = left < 1.0;
        } else {
            share.step(left, time.delta_secs());
        }
        if share != whole {
            veils.shares.insert(unit.id, share);
        } else if veils.shares.contains_key(&unit.id) {
            // The parts get their usual materials back in the last step, in which the share is still noted.
            veils.shares.insert(unit.id, whole);
        }
    }
}

/// Clears the same room in all ships whose parts dissolve by themselves.
fn clear(clearing: Res<Clearing>, veils: Res<Veils>, mut veiled: ResMut<Assets<VeilMaterial>>) {
    for id in veils.materials[1].values() {
        if veiled.get(id).is_some_and(|m| m.extension.clearing != *clearing)
            && let Some(mut material) = veiled.get_mut(id)
        {
            material.extension.clearing = *clearing;
        }
    }
}

/// Gives the parts of these models their materials and tags.
fn dress(
    mut commands: Commands, session: Res<Session>, mut veils: ResMut<Veils>, cast: Res<Cast>, children: Query<&Children>, mut parts: Query<(Option<&MeshMaterial3d<StandardMaterial>>, Option<&Solid>, Option<&mut MeshTag>), With<Mesh3d>>, solids: Res<Assets<StandardMaterial>>,
    mut veiled: ResMut<Assets<VeilMaterial>>,
) {
    let shares: Vec<(UnitId, Share)> = veils.shares.iter().map(|(id, s)| (*id, *s)).collect();
    for (id, share) in shares {
        let Some(root) = cast.0.get(&id) else { continue };
        let whole = share.now >= 1.0 && !share.leaves;
        let in_room = session.world.get(id).is_some_and(is_cut);
        for part in children.iter_descendants(*root) {
            let Ok((usual, solid, tag)) = parts.get_mut(part) else { continue };
            let left = MeshTag::new((share.now * 255.0).round() as u32);
            match (usual, solid) {
                (None, Some(solid)) if whole => _ = commands.entity(part).insert(MeshMaterial3d(solid.0.clone())).remove::<(MeshMaterial3d<VeilMaterial>, MeshTag, Solid)>(),
                (None, Some(_)) => {
                    if let Some(mut tag) = tag {
                        tag.set_if_neq(left);
                    }
                }
                (Some(usual), None) if !whole => {
                    if let Some(material) = veils.material(&usual.0, in_room, &solids, &mut veiled) {
                        commands.entity(part).insert((MeshMaterial3d(material), left, Solid(usual.0.clone()))).remove::<MeshMaterial3d<StandardMaterial>>();
                    }
                }
                _ => {}
            }
        }
        if whole {
            veils.shares.remove(&id);
        }
    }
}

/// Shows a dissolving version of every part during the rehearsal, so that the renderer has prepared it before the first model dissolves.
fn rehearse(mut commands: Commands, mut veils: ResMut<Veils>, parts: Query<(Entity, &Mesh3d, &MeshMaterial3d<StandardMaterial>), Added<MeshMaterial3d<StandardMaterial>>>, parents: Query<&ChildOf>, actors: Query<(), With<Rehearsal>>, solids: Res<Assets<StandardMaterial>>, mut veiled: ResMut<Assets<VeilMaterial>>) {
    for (part, mesh, usual) in &parts {
        if [part].into_iter().chain(parents.iter_ancestors(part)).any(|e| actors.contains(e))
            && let Some(material) = veils.material(&usual.0, false, &solids, &mut veiled)
        {
            commands.spawn((mesh.clone(), MeshMaterial3d(material), MeshTag::new(128), Transform::default(), ChildOf(part)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_dissolve_softly_and_do_not_flicker() {
        let mut share = Share { now: 1.0, leaves: false };
        let mut run = |left: f32, frames: usize| -> Vec<f32> {
            (0..frames)
                .map(|_| {
                    share.step(left, 1.0 / 60.0);
                    share.now
                })
                .collect()
        };
        let away = run(0.0, 40);
        assert!(away[0] > 0.9 && away[39] == 0.0 && away.windows(2).all(|w| (0.0..0.06).contains(&(w[0] - w[1]))), "{away:?}");
        assert_eq!(run(0.7, 10), [0.0; 10], "it stays away at the edge of the room");
        assert_eq!(*run(1.0, 40).last().unwrap(), 1.0);
        assert_eq!(run(0.7, 10), [1.0; 10], "and stays whole there");
    }
}
