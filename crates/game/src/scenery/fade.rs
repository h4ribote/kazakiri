//! Material of things and plants, the slow change from one square to another that takes its place, and what vanishes before the outside camera.

use crate::clearing::Clearing;
use bevy::asset::uuid_handle;
use bevy::light::NotShadowCaster;
use bevy::mesh::{MeshTag, MeshVertexBufferLayoutRef};
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError};
use bevy::shader::{ShaderDefVal, ShaderRef};

const SHADER: Handle<Shader> = uuid_handle!("5f0c5a0e-3f39-4c0b-9a53-0c2c1a6a7d41");
/// Time in which a square appears or vanishes.
const SECONDS: f32 = 0.7;
/// Marks a square that vanishes.
const VANISHES: u32 = 1 << 31;

pub type CoverMaterial = ExtendedMaterial<StandardMaterial, Dissolving>;

/// Whether the material belongs to squares that appear or vanish, and to squares near the camera, in which the room before its unit is cleared.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
#[bind_group_data(Key)]
pub struct Dissolving {
    key: Key,
    #[uniform(100)]
    clearing: Clearing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    dissolves: bool,
    near: bool,
}

impl From<&Dissolving> for Key {
    fn from(d: &Dissolving) -> Key {
        d.key
    }
}

impl MaterialExtension for Dissolving {
    fn vertex_shader() -> ShaderRef {
        ShaderRef::Handle(SHADER)
    }

    fn fragment_shader() -> ShaderRef {
        ShaderRef::Handle(SHADER)
    }

    fn enable_prepass() -> bool {
        false
    }

    fn specialize(_: &MaterialExtensionPipeline, descriptor: &mut RenderPipelineDescriptor, _: &MeshVertexBufferLayoutRef, key: MaterialExtensionKey<Self>) -> Result<(), SpecializedMeshPipelineError> {
        // The vertex shader is compiled from the same file and has to know the same definitions.
        let Key { dissolves, near } = key.bind_group_data;
        for defs in [&mut descriptor.vertex.shader_defs].into_iter().chain(descriptor.fragment.iter_mut().map(|f| &mut f.shader_defs)) {
            if dissolves {
                defs.extend(["DISSOLVES".into(), ShaderDefVal::Int("DISSOLVE_MILLISECONDS".into(), (SECONDS * 1000.0) as i32)]);
            }
            if near {
                defs.push("CLEARS".into());
            }
        }
        Ok(())
    }
}

/// Looks of the cover, each for distant squares and for those near the camera.
#[derive(Clone, Resource)]
pub struct Paints {
    still: [Handle<CoverMaterial>; 2],
    dissolving: [Handle<CoverMaterial>; 2],
}

impl Paints {
    pub fn new(materials: &mut Assets<CoverMaterial>) -> Paints {
        let mut add = |dissolves| [false, true].map(|near| materials.add(CoverMaterial { base: StandardMaterial { perceptual_roughness: 0.95, reflectance: 0.15, ..default() }, extension: Dissolving { key: Key { dissolves, near }, clearing: default() } }));
        Paints { still: add(false), dissolving: add(true) }
    }

    /// Look of what never changes.
    pub fn plain(&self) -> Handle<CoverMaterial> {
        self.still[0].clone()
    }
}

/// Clears the same room in all near squares.
pub fn clear(clearing: Res<Clearing>, paints: Option<Res<Paints>>, mut materials: ResMut<Assets<CoverMaterial>>) {
    let Some(paints) = paints else { return };
    for near in [&paints.still[1], &paints.dissolving[1]] {
        if materials.get(near).is_some_and(|m| m.extension.clearing != *clearing)
            && let Some(mut material) = materials.get_mut(near)
        {
            material.extension.clearing = *clearing;
        }
    }
}

/// Gives a square or a part of it its material. With a time, it appears slowly from then on. The shadows come from other meshes.
pub fn paint(entity: &mut EntityCommands, paints: &Paints, near: bool, appears: Option<f32>) {
    entity.insert((NotShadowCaster, Near(near)));
    match appears {
        Some(now) => entity.insert((MeshMaterial3d(paints.dissolving[near as usize].clone()), MeshTag::new(milliseconds(now)), Dissolve { since: now, vanishes: false })),
        None => entity.insert(MeshMaterial3d(paints.still[near as usize].clone())),
    };
}

/// Whether a square, or a part of it, is near the camera.
#[derive(Component, Clone, Copy)]
pub struct Near(bool);

/// Square, or a part of it, that appears or vanishes.
#[derive(Component, Clone, Copy)]
pub struct Dissolve {
    since: f32,
    vanishes: bool,
}

fn milliseconds(time: f32) -> u32 {
    (time.rem_euclid(3600.0) * 1000.0) as u32
}

/// Lets a square vanish with all of its parts. One that was still appearing begins at the density that it had reached.
pub fn vanish(commands: &mut Commands, paints: &Paints, entity: Entity, now: f32) {
    let paints = paints.clone();
    commands.queue(move |world: &mut World| {
        let parts: Vec<Entity> = world.get::<Children>(entity).map_or(vec![], |c| c.to_vec());
        for e in std::iter::once(entity).chain(parts) {
            let shown = world.get::<Dissolve>(e).map_or(1.0, |d| ((now - d.since) / SECONDS).clamp(0.0, 1.0));
            let since = now - (1.0 - shown) * SECONDS;
            let near = world.get::<Near>(e).is_some_and(|n| n.0);
            world.entity_mut(e).insert((MeshMaterial3d(paints.dissolving[near as usize].clone()), MeshTag::new(milliseconds(since) | VANISHES), Dissolve { since, vanishes: true }));
        }
    });
}

/// Ends the changes that have lasted long enough.
pub fn settle(mut commands: Commands, time: Res<Time>, paints: Option<Res<Paints>>, squares: Query<(Entity, &Dissolve, &Near)>) {
    let Some(paints) = paints else { return };
    for (entity, d, near) in squares.iter().filter(|(_, d, _)| time.elapsed_secs() - d.since > SECONDS) {
        if d.vanishes {
            // Parts may already be gone together with their square.
            commands.entity(entity).try_despawn();
        } else {
            commands.entity(entity).remove::<Dissolve>().insert(MeshMaterial3d(paints.still[near.0 as usize].clone()));
        }
    }
}

pub fn add_shader(app: &mut App) {
    if let Some(mut shaders) = app.world_mut().get_resource_mut::<Assets<Shader>>() {
        shaders.insert(SHADER.id(), Shader::from_wesl(include_str!("../../assets/cover.wesl"), "kazakiri/cover.wesl")).unwrap();
        app.add_plugins(MaterialPlugin::<CoverMaterial>::default());
    } else {
        app.init_asset::<CoverMaterial>();
    }
}
