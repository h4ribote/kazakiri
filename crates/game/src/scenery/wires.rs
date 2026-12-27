//! Wires that hang between poles.

use super::facets::Piece;
use super::lost::{Loss, Lost};
use super::sky::Hour;
use super::tiles::{Builder, Square};
use super::trees::local;
use crate::clearing::Clearing;
use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::mesh::{Indices, MeshVertexAttribute, MeshVertexBufferLayoutRef, PrimitiveTopology, VertexFormat};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError};
use bevy::shader::{ShaderDefVal, ShaderRef};
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_terrain::Terrain;
use kazakiri_terrain::layout::{ThingId, Wire};
use std::collections::BTreeMap;
use std::sync::Arc;

const SHADER: Handle<Shader> = uuid_handle!("b8f6f0a2-7f0e-4e7e-8a3c-2f0f4b0a9d17");
const SIDE: MeshVertexAttribute = MeshVertexAttribute::new("WireSide", 0x5749_5245, VertexFormat::Float32);
/// Level of the squares that contain wires.
const LEVEL: i32 = 0;
/// Distance at which wires have become invisible.
const REACH: f64 = 1000.0;
/// Length of the straight pieces of a wire near its middle.
const PIECE: f64 = 7.0;
/// Distance within which the end of a wire belongs to a point of a prop.
const TOUCH: f64 = 0.05;

pub struct Wires {
    terrain: Arc<Terrain>,
    /// Wires by the square in which they begin.
    squares: BTreeMap<[i32; 2], Vec<Wire>>,
}

fn start(wire: &Wire) -> DVec2 {
    DVec2::new(wire.from.x, wire.from.z)
}

impl Wires {
    pub fn new(terrain: Arc<Terrain>) -> Wires {
        let mut squares: BTreeMap<[i32; 2], Vec<Wire>> = BTreeMap::new();
        for wire in &terrain.layout().wires {
            let square = Square::at(LEVEL, start(wire));
            squares.entry([square.x, square.z]).or_default().push(*wire);
        }
        Wires { terrain, squares }
    }

    /// Places at which wires are fixed to a thing.
    fn ends(&self, thing: ThingId) -> Vec<DVec3> {
        let layout = self.terrain.layout();
        let thing = layout.thing(thing);
        layout.prop(thing).wires.values().map(|p| thing.place(*p)).collect()
    }
}

fn hangs_on(wire: &Wire, ends: &[DVec3]) -> bool {
    ends.iter().any(|e| e.distance(wire.from) < TOUCH || e.distance(wire.to) < TOUCH)
}

/// Points of a wire from one end to the other. It hangs in a parabola.
fn curve(wire: &Wire) -> Vec<DVec3> {
    let count = (wire.from.distance(wire.to) / PIECE).ceil().clamp(4.0, 24.0) as usize;
    let point = |i: usize| {
        let k = i as f64 / count as f64;
        wire.from.lerp(wire.to, k) - DVec3::Y * wire.sag * 4.0 * k * (1.0 - k)
    };
    (0..=count).map(point).collect()
}

impl Builder for Wires {
    fn piece(&self, square: Square, lost: &Lost) -> Piece {
        let (mut positions, mut along, mut sides, mut indices) = (vec![], vec![], vec![], vec![]);
        if square.level == LEVEL {
            let broken: Vec<DVec3> = lost.things.things().flat_map(|id| self.ends(id)).collect();
            for wire in self.squares.get(&[square.x, square.z]).into_iter().flatten().filter(|w| !hangs_on(w, &broken)) {
                let points: Vec<Vec3> = curve(wire).into_iter().map(|p| local(p, square.corner())).collect();
                for (i, p) in points.iter().enumerate() {
                    let (before, after) = (points[i.saturating_sub(1)], points[(i + 1).min(points.len() - 1)]);
                    let first = positions.len() as u32;
                    if i > 0 {
                        indices.extend([first - 2, first - 1, first, first, first - 1, first + 1]);
                    }
                    positions.extend([p.to_array(); 2]);
                    along.extend([(after - before).normalize_or(Vec3::X).to_array(); 2]);
                    sides.extend([-1.0f32, 1.0]);
                }
            }
        }
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, along)
            .with_inserted_attribute(SIDE, sides)
            .with_inserted_indices(Indices::U32(indices))
            .into()
    }

    fn reach(&self, level: i32) -> Option<f64> {
        Some(if level > LEVEL { REACH } else { 0.0 })
    }

    fn touched(&self, level: i32, loss: Loss) -> Vec<DVec2> {
        let Loss::Thing(id) = loss else { return vec![] };
        let ends = if level == LEVEL { self.ends(id) } else { vec![] };
        if ends.is_empty() { vec![] } else { self.squares.values().flatten().filter(|w| hangs_on(w, &ends)).map(start).collect() }
    }

    fn height(&self, x: f64, z: f64) -> f64 {
        self.terrain.surface(x, z)
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone, Default)]
pub struct WireMaterial {
    /// Room in which wires vanish.
    #[uniform(0)]
    clearing: Clearing,
    /// Brightness relative to the day.
    #[uniform(1)]
    light: f32,
}

pub fn clear(clearing: Res<Clearing>, hour: Res<Hour>, mut materials: ResMut<Assets<WireMaterial>>) {
    let old: Vec<_> = materials.iter().filter(|(_, m)| m.clearing != *clearing || m.light != hour.light).map(|(id, _)| id).collect();
    for id in old {
        if let Some(mut material) = materials.get_mut(id) {
            (material.clearing, material.light) = (*clearing, hour.light);
        }
    }
}

impl Material for WireMaterial {
    fn vertex_shader() -> ShaderRef {
        ShaderRef::Handle(SHADER)
    }

    fn fragment_shader() -> ShaderRef {
        ShaderRef::Handle(SHADER)
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(_: &MaterialPipeline, descriptor: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef, _: MaterialPipelineKey<Self>) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.vertex.buffers = vec![layout.0.get_layout(&[Mesh::ATTRIBUTE_POSITION.at_shader_location(0), Mesh::ATTRIBUTE_NORMAL.at_shader_location(1), SIDE.at_shader_location(2)])?];
        // Both stages are compiled from the whole file.
        let reach = ShaderDefVal::Int("REACH".into(), REACH as i32);
        descriptor.fragment.iter_mut().for_each(|f| f.shader_defs.push(reach.clone()));
        descriptor.vertex.shader_defs.push(reach);
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

pub fn add_shader(app: &mut App) {
    if let Some(mut shaders) = app.world_mut().get_resource_mut::<Assets<Shader>>() {
        shaders.insert(SHADER.id(), Shader::from_wesl(include_str!("../../assets/wires.wesl"), "kazakiri/wires.wesl")).unwrap();
        app.add_plugins(MaterialPlugin::<WireMaterial>::default());
    } else {
        app.init_asset::<WireMaterial>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wires_hang_between_their_ends() {
        let wire = Wire { from: DVec3::new(0.0, 9.0, 0.0), to: DVec3::new(50.0, 13.0, 0.0), sag: 1.5 };
        let points = curve(&wire);
        assert_eq!((points[0], points[points.len() - 1]), (wire.from, wire.to));
        let middle = points[points.len() / 2];
        assert!((middle.y - 9.5).abs() < 0.1, "{middle}");
    }

    #[test]
    fn wires_break_with_their_poles() {
        let library = kazakiri_testing::library();
        let terrain = Arc::new(Terrain::new(&library.maps[&"test:grounds".into()], &library).unwrap());
        let wires = Wires::new(terrain.clone());
        let layout = terrain.layout();
        let count = |lost: &Lost| -> usize { wires.squares.keys().map(|[x, z]| wires.piece(Square { level: LEVEL, x: *x, z: *z }, lost).mesh.count_vertices()).sum() };
        let all = count(&Lost::default());
        assert!(!layout.wires.is_empty() && all > 0);
        // A pole in the middle of the line carries four wires, two to each side.
        let poles: Vec<ThingId> = layout.things.iter().filter(|t| !layout.prop(t).wires.is_empty()).map(|t| t.id).collect();
        let pole = poles[poles.len() / 2];
        let mut lost = Lost::default();
        lost.things.note(pole, None, None);
        let gone: usize = layout.wires.iter().filter(|w| hangs_on(w, &wires.ends(pole))).map(|w| curve(w).len() * 2).sum();
        assert!(gone > 0 && count(&lost) == all - gone);
        assert_eq!(wires.touched(LEVEL, Loss::Thing(pole)).len(), 4);
        // Other things carry none.
        let wall = layout.things.iter().find(|t| layout.prop(t).wires.is_empty()).unwrap();
        assert!(wires.touched(LEVEL, Loss::Thing(wall.id)).is_empty());
    }
}
