//! Building blocks of the flat shaded landscape: triangles with colors, and repeatable chance.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{AttributeQuantization, PrimitiveTopology};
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

/// Triangle soup with flat normals and a color per corner.
#[derive(Default)]
pub struct Facets {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
}

impl Facets {
    pub fn tri(&mut self, p: [Vec3; 3], color: Rgb) {
        let normal = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or(Vec3::Y);
        self.shaded(p, normal, [color; 3]);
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
}

/// Repeatable pseudo random numbers from 0 to 1.
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Dice {
        Dice(seed)
    }

    /// Dice of a square on the map.
    pub fn at(x: i64, z: i64, salt: u64) -> Dice {
        Dice((x as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ (z as u64).wrapping_mul(0x1656_67B1_9E37_79F9) ^ salt.wrapping_mul(0x27D4_EB2F_1656_67C5))
    }

    pub fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut h = self.0;
        h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((h ^ (h >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.roll()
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
    }
}
