//! Content of a GLB file: its parts with their places and hinges, the other files that it needs, and its surface.

use crate::{Color, Vec3};
use glam::{DMat4, DQuat, Vec4};
use serde_json::Value;
use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;

/// Difference of the square roots of two linear color values up to which they are the same color.
pub const SAME: f32 = 0.025;

/// What the description of a GLB file says about its content.
pub struct Outline {
    /// All nodes in the order of the file.
    pub parts: Vec<Part>,
    /// Paths of pictures and buffers outside of the file, relative to its folder.
    pub files: Vec<String>,
}

/// A node with its place at rest within the part that carries it.
pub struct Part {
    pub name: String,
    pub above: Option<usize>,
    at: Vec3,
    turn: DQuat,
    scale: Vec3,
    /// Axis about which animations turn it, in its own coordinates.
    pub hinge: Vec3,
}

/// Triangle in the coordinates of the model at rest.
#[derive(Clone)]
pub struct Face {
    pub part: usize,
    pub corners: [Vec3; 3],
    /// Mean of its corners in linear values.
    pub color: [f32; 3],
    /// Lets the light through.
    pub clear: bool,
    /// Is seen from behind as well.
    pub both: bool,
}

fn numbers<const N: usize>(value: &Value) -> Option<[f64; N]> {
    value.as_array()?.iter().filter_map(Value::as_f64).collect::<Vec<_>>().try_into().ok()
}

impl Part {
    fn new(node: &Value) -> Part {
        let (scale, turn, at) = match numbers::<16>(&node["matrix"]) {
            Some(matrix) => DMat4::from_cols_array(&matrix).to_scale_rotation_translation(),
            None => (numbers(&node["scale"]).map_or(Vec3::ONE, Vec3::from_array), numbers(&node["rotation"]).map_or(DQuat::IDENTITY, |r| DQuat::from_array(r).normalize()), numbers(&node["translation"]).map_or(Vec3::ZERO, Vec3::from_array)),
        };
        let hinge = numbers(&node["extras"]["hinge_axis"]).map_or(Vec3::X, Vec3::from_array).normalize_or(Vec3::X);
        Part { name: node["name"].as_str().unwrap_or_default().to_string(), above: None, at, turn, scale, hinge }
    }

    #[cfg(test)]
    pub fn named(name: &str) -> Part {
        Part::new(&serde_json::json!({ "name": name }))
    }
}

impl Outline {
    /// Names of all parts.
    pub fn names(&self) -> BTreeSet<&str> {
        self.parts.iter().map(|p| p.name.as_str()).filter(|n| !n.is_empty()).collect()
    }

    /// A part and those that carry it, from the inside to the outside.
    pub fn chain(&self, part: usize) -> impl Iterator<Item = usize> {
        // A damaged file may contain parts that carry each other.
        std::iter::successors(Some(part), |p| self.parts[*p].above).take(self.parts.len())
    }

    /// Place of a part in the model while every part is turned about its hinge by an angle in radians.
    pub fn place(&self, part: usize, angle: impl Fn(&Part) -> f64) -> DMat4 {
        self.chain(part).map(|i| &self.parts[i]).fold(DMat4::IDENTITY, |place, p| DMat4::from_scale_rotation_translation(p.scale, p.turn * DQuat::from_axis_angle(p.hinge, angle(p)), p.at) * place)
    }
}

/// Reads the JSON chunk that follows the file header. The geometry is not loaded.
pub fn outline(path: &Path) -> Result<Outline, String> {
    let not_glb = || "it is not a GLB file".to_string();
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    // Magic, version and length of the file, then length and type of the first chunk.
    let mut header = [0; 20];
    file.read_exact(&mut header).map_err(|_| not_glb())?;
    if &header[..4] != b"glTF" || &header[16..] != b"JSON" {
        return Err(not_glb());
    }
    let length = u32::from_le_bytes([header[12], header[13], header[14], header[15]]) as u64;
    let mut json = vec![];
    file.take(length).read_to_end(&mut json).map_err(|e| e.to_string())?;
    let content: Value = serde_json::from_slice(&json).map_err(|e| format!("its description cannot be read: {e}"))?;
    let uris = |list: &str| -> Vec<String> { content[list].as_array().into_iter().flatten().filter_map(|entry| entry["uri"].as_str()).map(str::to_string).collect() };
    let files = [uris("images"), uris("buffers")].concat().into_iter().filter(|uri| !uri.starts_with("data:")).map(|uri| decoded(&uri)).collect();
    let nodes = content["nodes"].as_array().map_or(&[][..], |n| n);
    let mut parts: Vec<Part> = nodes.iter().map(Part::new).collect();
    for (i, node) in nodes.iter().enumerate() {
        for child in node["children"].as_array().into_iter().flatten().filter_map(Value::as_u64) {
            if let Some(part) = parts.get_mut(child as usize) {
                part.above = Some(i);
            }
        }
    }
    Ok(Outline { parts, files })
}

/// Reads the surface of all parts of a file with a known outline.
pub fn faces(path: &Path, outline: &Outline) -> Result<Vec<Face>, String> {
    let content = gltf::Gltf::open(path).map_err(|e| e.to_string())?;
    let data = content.blob.as_deref().unwrap_or_default();
    let mut faces = vec![];
    for node in content.nodes() {
        let place = outline.place(node.index(), |_| 0.0);
        for primitive in node.mesh().iter().flat_map(|m| m.primitives()).filter(|p| p.mode() == gltf::mesh::Mode::Triangles) {
            let reader = primitive.reader(|buffer| matches!(buffer.source(), gltf::buffer::Source::Bin).then_some(data));
            let Some(positions) = reader.read_positions() else { continue };
            let positions: Vec<Vec3> = positions.map(|p| place.transform_point3(p.map(f64::from).into())).collect();
            let material = primitive.material();
            let base = Vec4::from(material.pbr_metallic_roughness().base_color_factor());
            let colors: Option<Vec<Vec4>> = reader.read_colors(0).map(|all| all.into_rgba_f32().map(|c| Vec4::from(c) * base).collect());
            let order: Vec<usize> = reader.read_indices().map_or_else(|| (0..positions.len()).collect(), |all| all.into_u32().map(|i| i as usize).collect());
            for t in order.as_chunks::<3>().0 {
                let Some(corners) = t.iter().map(|i| positions.get(*i).copied()).collect::<Option<Vec<_>>>() else { continue };
                let color = t.iter().map(|i| colors.as_ref().and_then(|c| c.get(*i).copied()).unwrap_or(base)).sum::<Vec4>() / 3.0;
                // A mirrored part has its corners in the opposite order.
                let [a, b, c] = [corners[0], corners[1], corners[2]];
                let corners = if place.determinant() < 0.0 { [a, c, b] } else { [a, b, c] };
                faces.push(Face { part: node.index(), corners, color: color.truncate().to_array(), clear: material.alpha_mode() == gltf::material::AlphaMode::Blend, both: material.double_sided() });
            }
        }
    }
    Ok(faces)
}

/// Difference between two linear colors as the eye sees them.
pub fn difference(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i].max(0.0).sqrt() - b[i].max(0.0).sqrt()).abs()).fold(0.0, f32::max)
}

/// Colors of a surface with their shares of it, the largest first. Those that nobody can tell apart count as one.
pub fn colors(faces: &[Face]) -> Vec<(Color, f64)> {
    let area = |f: &Face| (f.corners[1] - f.corners[0]).cross(f.corners[2] - f.corners[0]).length() / 2.0;
    let mut exact: std::collections::BTreeMap<[u8; 3], f64> = Default::default();
    for face in faces {
        *exact.entry(Color::from_linear(face.color).0).or_default() += area(face);
    }
    let whole = exact.values().sum::<f64>().max(f64::MIN_POSITIVE);
    let mut exact: Vec<(Color, f64)> = exact.into_iter().map(|(c, a)| (Color(c), a / whole)).collect();
    exact.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut all: Vec<(Color, f64)> = vec![];
    for (color, share) in exact {
        match all.iter_mut().find(|(c, _)| difference(c.linear(), color.linear()) < SAME) {
            Some((_, sum)) => *sum += share,
            None => all.push((color, share)),
        }
    }
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    all
}

/// Text of a URI, in which a percent sign and two hexadecimal digits stand for one byte.
fn decoded(uri: &str) -> String {
    let mut bytes = vec![];
    let mut rest = uri.as_bytes();
    while let [first, tail @ ..] = rest {
        let code = tail.get(..2).filter(|_| *first == b'%').and_then(|digits| u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok());
        bytes.push(code.unwrap_or(*first));
        rest = if code.is_some() { &tail[2..] } else { tail };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escaped_paths_are_decoded() {
        assert_eq!(decoded("blue%20paint/%E9%9D%92.png"), "blue paint/\u{9752}.png");
        assert_eq!(decoded("100%.png"), "100%.png");
    }

    #[test]
    fn parts_carry_each_other() {
        let node = |text: &str| Part::new(&serde_json::from_str(text).unwrap());
        let turret = node(r#"{ "name": "turret", "translation": [0, 2, 5], "extras": { "hinge_axis": [0, 2, 0] } }"#);
        let mut barrel = node(r#"{ "name": "barrel", "matrix": [1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0.5,-1,1] }"#);
        barrel.above = Some(0);
        assert_eq!((turret.hinge, barrel.hinge), (Vec3::Y, Vec3::X));
        let outline = Outline { parts: vec![turret, barrel], files: vec![] };
        let muzzle = |angle: f64| outline.place(1, |p| if p.name == "turret" { angle } else { 0.0 }).transform_point3(Vec3::NEG_Z);
        assert!(muzzle(0.0).distance(Vec3::new(0.0, 2.5, 3.0)) < 1e-9);
        // A positive angle about the upright axis turns to the left.
        assert!(muzzle(std::f64::consts::FRAC_PI_2).distance(Vec3::new(-2.0, 2.5, 5.0)) < 1e-9);
    }

    #[test]
    fn alike_colors_count_as_one() {
        let face = |color: Color, side: f64| Face { part: 0, corners: [Vec3::ZERO, Vec3::X * side, Vec3::Y], color: color.linear(), clear: false, both: false };
        let found = colors(&[face(Color::hex(0x804020), 1.0), face(Color::hex(0x2040c0), 6.0), face(Color::hex(0x814020), 2.5), face(Color::hex(0x804020), 0.5)]);
        assert_eq!(found.iter().map(|(c, _)| *c).collect::<Vec<_>>(), [Color::hex(0x2040c0), Color::hex(0x814020)]);
        assert!((found[0].1 - 0.6).abs() < 1e-9 && (found[1].1 - 0.4).abs() < 1e-9);
    }
}
