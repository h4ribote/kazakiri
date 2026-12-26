//! Building blocks of the flat shaded landscape: triangles with colors.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{AttributeQuantization, MeshVertexAttribute, PrimitiveTopology, VertexAttributeValues, VertexFormat};
use bevy::prelude::*;
use kazakiri_data::Color as Written;

/// Linear red, green and blue.
pub type Rgb = [f32; 3];

pub fn linear(color: Written) -> Rgb {
    let [r, g, b] = color.0;
    let c = Color::srgb_u8(r, g, b).to_linear();
    [c.red, c.green, c.blue]
}

pub fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k.clamp(0.0, 1.0))
}

pub fn scaled(c: Rgb, k: f32) -> Rgb {
    c.map(|v| v * k)
}

/// Direction in which a triangle faces, whose corners run counterclockwise.
pub fn normal(p: [Vec3; 3]) -> Vec3 {
    (p[1] - p[0]).cross(p[2] - p[0]).normalize_or(Vec3::Y)
}

/// Mesh with the place and the size at which it is drawn.
pub struct Piece {
    pub mesh: Mesh,
    pub center: Vec3,
    pub scale: f32,
    /// Reach of the mesh from its origin before it is scaled, if the engine cannot find it out.
    pub bounds: Option<Vec3>,
}

impl From<Mesh> for Piece {
    fn from(mesh: Mesh) -> Piece {
        Piece { mesh, center: Vec3::ZERO, scale: 1.0, bounds: None }
    }
}

/// Triangle soup with flat normals and a color per corner.
#[derive(Default)]
pub struct Facets {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
}

impl Facets {
    pub fn tri(&mut self, p: [Vec3; 3], color: Rgb) {
        self.shaded(p, normal(p), [color; 3]);
    }

    pub fn shaded(&mut self, p: [Vec3; 3], normal: Vec3, colors: [Rgb; 3]) {
        self.positions.extend(p.map(|v| v.to_array()));
        self.normals.extend([normal.to_array(); 3]);
        self.colors.extend(colors.map(|c| [c[0], c[1], c[2], 1.0]));
    }

    pub fn quad(&mut self, p: [Vec3; 4], color: Rgb) {
        self.tri([p[0], p[1], p[2]], color);
        self.tri([p[0], p[2], p[3]], color);
    }

    pub fn cuboid(&mut self, center: Vec3, half: Vec3, color: Rgb) {
        for (a, b) in [(Vec3::X, Vec3::Y), (Vec3::Y, Vec3::Z), (Vec3::Z, Vec3::X)] {
            for side in [-1.0, 1.0] {
                let n = a.cross(b) * side;
                let p = [-a * side - b, a * side - b, a * side + b, -a * side + b].map(|v| center + half * (v + n));
                self.quad(p, color);
            }
        }
    }

    /// Mesh with packed normals and colors. Colors are linear, so that 8 bits would show steps in dark tones.
    pub fn mesh(self) -> Mesh {
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors);
        mesh.compress_normals().and_then(|m| m.quantize_colors(AttributeQuantization::Unorm16)).expect("both attributes have been inserted as floats");
        mesh
    }

    /// Smaller mesh for the material of the cover, which squares the colors, because their square roots need only 8 bits.
    pub fn packed(self) -> Piece {
        let points = || self.positions.iter().map(|p| Vec3::from(*p));
        let (low, high) = points().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(low, high), p| (low.min(p), high.max(p)));
        let center = if low.is_finite() { (low + high) / 2.0 } else { Vec3::ZERO };
        self.packed_about(center)
    }

    /// The same with a given origin of the mesh.
    pub fn packed_about(mut self, center: Vec3) -> Piece {
        if self.positions.is_empty() {
            return self.mesh().into();
        }
        self.colors.iter_mut().flatten().for_each(|v| *v = v.max(0.0).sqrt());
        let reach = self.positions.iter().map(|p| (Vec3::from(*p) - center).abs()).fold(Vec3::ZERO, Vec3::max);
        let scale = reach.max_element().max(1e-3);
        let whole = |v: f32| (v / scale * 32_767.0).round() as i16;
        let positions = self.positions.iter().map(|p| [whole(p[0] - center.x), whole(p[1] - center.y), whole(p[2] - center.z), 0]).collect();
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(MeshVertexAttribute { format: VertexFormat::Snorm16x4, ..Mesh::ATTRIBUTE_POSITION }, VertexAttributeValues::Snorm16x4(positions))
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors);
        mesh.compress_normals().and_then(|m| m.quantize_colors(AttributeQuantization::Unorm8)).expect("both attributes have been inserted as floats");
        Piece { mesh, center, scale, bounds: Some(reach / scale) }
    }

    /// Corners of all triangles, one after the other.
    #[cfg(test)]
    pub fn corners(&self) -> Vec<Vec3> {
        self.positions.iter().map(|p| Vec3::from(*p)).collect()
    }

    /// Adds a triangle with a normal for every corner.
    pub fn smooth(&mut self, p: [Vec3; 3], normals: [Vec3; 3], colors: [Rgb; 3]) {
        self.positions.extend(p.map(|v| v.to_array()));
        self.normals.extend(normals.map(|n| n.to_array()));
        self.colors.extend(colors.map(|c| [c[0], c[1], c[2], 1.0]));
    }
}

pub fn matte(materials: &mut Assets<StandardMaterial>) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial { perceptual_roughness: 0.95, reflectance: 0.15, ..default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertices_are_small() {
        let mut facets = Facets::default();
        facets.cuboid(Vec3::ZERO, Vec3::ONE, [0.2, 0.4, 0.1]);
        let mesh = facets.mesh();
        // Position, normal and color.
        assert_eq!((mesh.count_vertices(), mesh.get_vertex_size()), (36, 12 + 4 + 8));
        let mut facets = Facets::default();
        facets.cuboid(Vec3::ZERO, Vec3::ONE, [0.2, 0.4, 0.1]);
        let mesh = facets.packed().mesh;
        assert_eq!((mesh.count_vertices(), mesh.get_vertex_size()), (36, 8 + 4 + 4));
    }

    #[test]
    fn packed_positions_are_exact_to_a_centimetre() {
        let corners = [Vec3::new(3.0, 410.0, 127.0), Vec3::new(126.5, 428.0, 2.0), Vec3::new(64.13, 415.37, 60.71)];
        let mut facets = Facets::default();
        facets.tri(corners, [0.5; 3]);
        let Piece { mesh, center, scale, bounds } = facets.packed();
        let Some(VertexAttributeValues::Snorm16x4(all)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!("the positions have another format") };
        for (p, wanted) in all.iter().zip(corners) {
            let p = Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32) / 32_767.0;
            assert!((center + p * scale).distance(wanted) < 0.01 && p.abs().cmple(bounds.unwrap() + 1e-4).all());
        }
    }

    #[test]
    fn packing_keeps_dark_colors_apart() {
        let mut facets = Facets::default();
        facets.tri([Vec3::ZERO, Vec3::X, Vec3::Y], [0.004, 0.02, 1.0]);
        let mesh = facets.packed().mesh;
        let Some(VertexAttributeValues::Unorm8x4(colors)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR) else { panic!("the colors have another format") };
        let shown = colors[0].map(|v| (v as f32 / 255.0).powi(2));
        assert!((shown[0] / 0.004 - 1.0).abs() < 0.07 && (shown[1] / 0.02 - 1.0).abs() < 0.03 && shown[2] == 1.0, "{shown:?}");
    }
}
