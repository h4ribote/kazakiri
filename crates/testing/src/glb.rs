//! Small GLB files made of boxes.

use kazakiri_data::Color;
use serde_json::{Value, json};

/// A part whose boxes reach from one corner to the opposite one, in its own coordinates.
#[derive(Clone, Default)]
pub struct Part<'a> {
    pub name: &'a str,
    /// Index of the part that carries it.
    pub above: Option<usize>,
    pub at: [f32; 3],
    pub hinge: Option<[f32; 3]>,
    pub color: u32,
    pub boxes: Vec<[[f32; 3]; 2]>,
}

/// Corners of the triangles of a box, which are seen from outside.
fn corners([low, high]: [[f32; 3]; 2]) -> Vec<[f32; 3]> {
    let side = |axis: usize, far: bool| {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        let corner = move |a: bool, b: bool| {
            let mut p = low;
            for (i, up) in [(axis, far), (u, a), (v, b)] {
                p[i] = if up { high[i] } else { low[i] };
            }
            p
        };
        let all = [corner(false, false), corner(true, false), corner(true, true), corner(false, false), corner(true, true), corner(false, true)];
        if far { all } else { [all[0], all[2], all[1], all[3], all[5], all[4]] }
    };
    (0..3).flat_map(|axis| [side(axis, false), side(axis, true)]).flatten().collect()
}

/// The boat that the guide for authors of packs describes, whose turret carries a barrel.
pub fn boat() -> Vec<u8> {
    let part = |name, above, at, hinge, low, high| Part { name, above, at, hinge, color: 0x70808c, boxes: vec![[low, high]] };
    file(&[
        part("hull", None, [0.0; 3], None, [-3.0, -1.0, 0.0], [3.0, 1.6, 24.0]),
        part("crew", Some(0), [0.0, 4.6, 9.4], None, [-0.3, 0.0, -0.3], [0.3, 1.2, 0.3]),
        part("turret", Some(0), [0.0, 1.6, 5.5], Some([0.0, 1.0, 0.0]), [-1.0, 0.0, -1.2], [1.0, 1.8, 1.2]),
        part("barrel", Some(2), [0.0, 1.4, -1.0], None, [-0.08, -0.08, -2.0], [0.08, 0.08, 0.0]),
        part("rudder", Some(0), [0.0, -0.5, 23.5], Some([0.0, 1.0, 0.0]), [-0.05, -1.0, 0.0], [0.05, 0.4, 0.8]),
    ])
}

/// Content of a GLB file with parts.
pub fn file(parts: &[Part]) -> Vec<u8> {
    let (mut data, mut views, mut accessors, mut meshes, mut materials, mut nodes): (Vec<u8>, Vec<Value>, Vec<Value>, Vec<Value>, Vec<Value>, Vec<Value>) = Default::default();
    for (i, part) in parts.iter().enumerate() {
        let children: Vec<usize> = (0..parts.len()).filter(|c| parts[*c].above == Some(i)).collect();
        let mut node = json!({ "name": part.name, "translation": part.at });
        if !children.is_empty() {
            node["children"] = json!(children);
        }
        if let Some(hinge) = part.hinge {
            node["extras"] = json!({ "hinge_axis": hinge });
        }
        let points: Vec<[f32; 3]> = part.boxes.iter().flat_map(|b| corners(*b)).collect();
        if !points.is_empty() {
            let end = |pick: fn(f32, f32) -> f32| points.iter().copied().reduce(|a, b| [0, 1, 2].map(|i| pick(a[i], b[i]))).unwrap();
            node["mesh"] = json!(meshes.len());
            meshes.push(json!({ "primitives": [{ "attributes": { "POSITION": accessors.len() }, "material": materials.len() }] }));
            let [r, g, b] = Color::hex(part.color).linear();
            materials.push(json!({ "pbrMetallicRoughness": { "baseColorFactor": [r, g, b, 1.0], "metallicFactor": 0.0 } }));
            accessors.push(json!({ "bufferView": views.len(), "componentType": 5126, "count": points.len(), "type": "VEC3", "min": end(f32::min), "max": end(f32::max) }));
            views.push(json!({ "buffer": 0, "byteOffset": data.len(), "byteLength": points.len() * 12 }));
            data.extend(points.iter().flatten().flat_map(|v| v.to_le_bytes()));
        }
        nodes.push(node);
    }
    let roots: Vec<usize> = (0..parts.len()).filter(|i| parts[*i].above.is_none()).collect();
    let mut content = json!({ "asset": { "version": "2.0" }, "scene": 0, "scenes": [{ "nodes": roots }], "nodes": nodes });
    if !data.is_empty() {
        for (key, list) in [("meshes", meshes), ("materials", materials), ("accessors", accessors), ("bufferViews", views)] {
            content[key] = Value::Array(list);
        }
        content["buffers"] = json!([{ "byteLength": data.len() }]);
    }
    let mut text = content.to_string();
    text += &" ".repeat(text.len().next_multiple_of(4) - text.len());
    let chunks: Vec<(&[u8], &[u8])> = [(&b"JSON"[..], text.as_bytes()), (b"BIN\0", data.as_slice())].into_iter().filter(|(_, d)| !d.is_empty()).collect();
    let mut all = b"glTF".to_vec();
    all.extend(2u32.to_le_bytes());
    all.extend((12 + chunks.iter().map(|(_, d)| 8 + d.len() as u32).sum::<u32>()).to_le_bytes());
    for (kind, content) in chunks {
        all.extend((content.len() as u32).to_le_bytes());
        all.extend(kind);
        all.extend(content);
    }
    all
}
