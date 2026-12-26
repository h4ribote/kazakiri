//! Models of props as triangles in memory, from which the squares of the cover are merged.

use super::facets::{Facets, Rgb, linear};
use bevy::prelude::*;
use kazakiri_data::{Id, Library, Prop};
use std::collections::BTreeMap;
use std::path::Path;

/// Difference of the square roots of two linear color values up to which they are the same color.
const SAME: f32 = 0.025;
/// The same for a coarse model, whose colors are means of several ones.
const SIMILAR: f32 = 0.2;

#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub corners: [Vec3; 3],
    pub normals: [Vec3; 3],
    pub colors: [Rgb; 3],
    /// Tint of the prop that changes this triangle, by its index.
    tint: Option<u8>,
}

/// Part that turns steadily.
#[derive(Clone, Debug)]
pub struct Rotor {
    pub faces: Vec<Face>,
    /// Place of the part in the model.
    pub rest: Transform,
    pub axis: Vec3,
    /// Radians for one turn of the input.
    pub turn: f32,
}

/// Model of a prop in all its levels.
#[derive(Debug, Default)]
pub struct Shape {
    /// From near to far, without the parts that turn. A model whose file cannot be read has none.
    pub levels: Vec<Vec<Face>>,
    pub rotors: Vec<Rotor>,
    /// Side of the cube with the same surface, which tells from how far away the prop is seen.
    pub size: f32,
    /// Half of the width and of the length, and the height.
    pub bounds: Vec3,
}

/// Difference between two colors as the eye sees them.
fn difference(a: Rgb, b: Rgb) -> f32 {
    (0..3).map(|i| (a[i].max(0.0).sqrt() - b[i].max(0.0).sqrt()).abs()).fold(0.0, f32::max)
}

fn mean(colors: &[Rgb; 3]) -> Rgb {
    [0, 1, 2].map(|i| (colors[0][i] + colors[1][i] + colors[2][i]) / 3.0)
}

fn surface(faces: &[Face]) -> f32 {
    faces.iter().map(|f| (f.corners[1] - f.corners[0]).cross(f.corners[2] - f.corners[0]).length() / 2.0).sum()
}

/// Chooses which tint changes which triangle. A coarse model that does not contain a color any more has it mixed with others, so that the nearest color takes its place.
fn assign(faces: &mut [Face], tints: &[Rgb]) {
    for (n, tint) in tints.iter().enumerate() {
        let nearest = faces.iter().filter(|f| f.tint.is_none()).map(|f| mean(&f.colors)).min_by(|a, b| difference(*a, *tint).total_cmp(&difference(*b, *tint)));
        let Some(color) = nearest.filter(|c| difference(*c, *tint) < SIMILAR) else { continue };
        for f in faces.iter_mut().filter(|f| f.tint.is_none() && difference(mean(&f.colors), color) < SAME) {
            f.tint = Some(n as u8);
        }
    }
}

/// Collects the triangles of a node and of everything below it. Triangles of moving parts stay in the coordinates of their part.
struct Reader<'a> {
    data: &'a [u8],
    hidden: &'a [String],
    /// Moving parts with the angle of one turn.
    moving: &'a BTreeMap<&'a str, f32>,
    faces: Vec<Face>,
    rotors: Vec<Rotor>,
}

impl Reader<'_> {
    fn node(&mut self, node: &gltf::Node, above: Mat4, rotor: Option<usize>) {
        let own = Mat4::from_cols_array_2d(&node.transform().matrix());
        let (name, mut place, mut rotor) = (node.name().unwrap_or_default(), above * own, rotor);
        if self.hidden.iter().any(|h| h == name) {
            return;
        }
        if let (None, Some(turn)) = (rotor, self.moving.get(name)) {
            let hinge = || {
                let extras: serde_json::Value = serde_json::from_str(node.extras().as_ref()?.get()).ok()?;
                serde_json::from_value::<[f32; 3]>(extras.get("hinge_axis")?.clone()).ok()
            };
            let axis = Vec3::from(hinge().unwrap_or([1.0, 0.0, 0.0])).normalize_or(Vec3::X);
            rotor = Some(self.rotors.len());
            self.rotors.push(Rotor { faces: vec![], rest: Transform::from_matrix(place), axis, turn: *turn });
            place = Mat4::IDENTITY;
        }
        for primitive in node.mesh().iter().flat_map(|m| m.primitives()).filter(|p| p.mode() == gltf::mesh::Mode::Triangles) {
            let faces = self.triangles(&primitive, place);
            rotor.map_or(&mut self.faces, |r| &mut self.rotors[r].faces).extend(faces);
        }
        node.children().for_each(|child| self.node(&child, place, rotor));
    }

    fn triangles(&self, primitive: &gltf::Primitive, place: Mat4) -> Vec<Face> {
        let reader = primitive.reader(|_| Some(self.data));
        let Some(positions) = reader.read_positions() else { return vec![] };
        let positions: Vec<Vec3> = positions.map(|p| place.transform_point3(Vec3::from(p))).collect();
        let turn = Mat3::from_mat4(place).inverse().transpose();
        let normals: Option<Vec<Vec3>> = reader.read_normals().map(|all| all.map(|n| (turn * Vec3::from(n)).normalize_or(Vec3::Y)).collect());
        let [r, g, b, _] = primitive.material().pbr_metallic_roughness().base_color_factor();
        let colors: Option<Vec<Rgb>> = reader.read_colors(0).map(|all| all.into_rgb_f32().map(|c| [c[0] * r, c[1] * g, c[2] * b]).collect());
        let order: Vec<usize> = reader.read_indices().map_or_else(|| (0..positions.len()).collect(), |all| all.into_u32().map(|i| i as usize).collect());
        let face = |t: &[usize; 3]| {
            let corners = t.map(|i| positions.get(i).copied().unwrap_or_default());
            let flat = super::facets::normal(corners);
            Face { corners, normals: t.map(|i| normals.as_ref().and_then(|n| n.get(i).copied()).unwrap_or(flat)), colors: t.map(|i| colors.as_ref().and_then(|c| c.get(i).copied()).unwrap_or([r, g, b])), tint: None }
        };
        order.as_chunks::<3>().0.iter().map(face).collect()
    }
}

fn read(path: &Path, hidden: &[String], moving: &BTreeMap<&str, f32>) -> Result<(Vec<Face>, Vec<Rotor>), String> {
    let content = gltf::Gltf::open(path).map_err(|e| e.to_string())?;
    let data = content.blob.as_deref().unwrap_or_default();
    let mut reader = Reader { data, hidden, moving, faces: vec![], rotors: vec![] };
    let scene = content.default_scene().or_else(|| content.scenes().next()).ok_or("it contains no scene")?;
    scene.nodes().for_each(|node| reader.node(&node, Mat4::IDENTITY, None));
    Ok((reader.faces, reader.rotors))
}

impl Shape {
    /// Reads the model of a prop. A file that cannot be read is reported and leaves out its level.
    pub fn load(library: &Library, prop: &Prop) -> Shape {
        let Some(entry) = library.models.get(&prop.model) else { return Shape::default() };
        let model = &entry.value;
        // Nothing steers the parts of a prop. Whatever scans turns steadily, and everything else rests.
        let moving: BTreeMap<&str, f32> = model.animations.values().filter(|a| a.input.ends_with(".scan")).flat_map(|a| a.parts.iter().map(|p| (p.as_str(), ((*a.to[1] - *a.to[0]) / (a.from[1] - a.from[0])) as f32))).collect();
        let tints: Vec<Rgb> = prop.tints.values().map(|t| linear(t.color)).collect();
        let mut shape = Shape::default();
        for file in std::iter::once(&model.file).chain(&model.levels) {
            match read(&entry.folder.join(file), &model.hidden, &moving) {
                Ok((mut faces, mut rotors)) => {
                    assign(&mut faces, &tints);
                    if shape.levels.is_empty() {
                        rotors.iter_mut().for_each(|r| assign(&mut r.faces, &tints));
                        shape.rotors = rotors;
                    } else {
                        // Coarse models of parts that turn are shown at rest.
                        faces.extend(rotors.iter().flat_map(resting));
                    }
                    shape.levels.push(faces);
                }
                Err(e) => warn!("the file \"{file}\" of the model \"{}\" cannot be shown: {e}", prop.model),
            }
        }
        let first = shape.levels.first().map_or(&[][..], |l| l);
        let area = surface(first) + shape.rotors.iter().map(|r| surface(&r.faces)).sum::<f32>();
        shape.size = (area / 6.0).sqrt();
        shape.bounds = first.iter().flat_map(|f| f.corners).fold(Vec3::ZERO, |b, p| b.max(Vec3::new(p.x.abs(), p.y, p.z.abs())));
        shape
    }

    /// All models of the props that a map uses and of what they leave behind, by the ids of the props.
    pub fn load_all<'a>(library: &Library, used: impl Iterator<Item = &'a Id>) -> BTreeMap<Id, Shape> {
        let mut shapes = BTreeMap::new();
        for id in used {
            let mut next = Some(id);
            while let Some((id, entry)) = next.filter(|id| !shapes.contains_key(*id)).and_then(|id| Some((id, library.props.get(id)?))) {
                shapes.insert(id.clone(), Shape::load(library, &entry.value));
                next = entry.value.ruin.as_ref();
            }
        }
        shapes
    }
}

/// Triangles of a part that turns, in the coordinates of the model.
pub fn resting(rotor: &Rotor) -> impl Iterator<Item = Face> {
    let (place, turn) = (rotor.rest.to_matrix(), rotor.rest.rotation);
    rotor.faces.iter().map(move |f| Face { corners: f.corners.map(|p| place.transform_point3(p)), normals: f.normals.map(|n| turn * n), ..*f })
}

/// Factors by which the tints of a prop change the colors of its model, in the order of its tints.
pub fn factors(tints: impl Iterator<Item = (kazakiri_data::Color, kazakiri_data::Color)>) -> Vec<Rgb> {
    let factor = |(from, to)| {
        let (from, to) = (linear(from), linear(to));
        [0, 1, 2].map(|i| (to[i] / from[i].max(0.002)).min(20.0))
    };
    tints.map(factor).collect()
}

/// Adds triangles that are moved by a function. The matrix turns normals.
pub fn add<'a>(f: &mut Facets, faces: impl IntoIterator<Item = &'a Face>, factors: &[Rgb], place: impl Fn(Vec3) -> Vec3, turn: Mat3) {
    for face in faces {
        let factor = face.tint.and_then(|t| factors.get(t as usize)).copied().unwrap_or([1.0; 3]);
        let colors = face.colors.map(|c| [0, 1, 2].map(|i| (c[i] * factor[i]).min(1.0)));
        f.smooth(face.corners.map(&place), face.normals.map(|n| (turn * n).normalize_or(Vec3::Y)), colors);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> Library {
        kazakiri_testing::library()
    }

    fn prop(model: &str, tints: &str) -> Prop {
        toml::from_str(&format!("name = 'Prop'\nmodel = '{model}'\n{tints}")).unwrap()
    }

    #[test]
    fn levels_are_ever_coarser_and_keep_their_size() {
        let library = library();
        for name in ["cottage_1", "townhouse_1", "stone_wall", "hedge", "car_1", "church", "lighthouse"] {
            let shape = Shape::load(&library, &prop(&format!("std:{name}"), ""));
            let counts: Vec<usize> = shape.levels.iter().map(Vec::len).collect();
            assert!(counts.len() == 3 && counts.is_sorted_by(|a, b| a > b) && counts[2] <= 60, "{name}: {counts:?}");
            let tops: Vec<f32> = shape.levels.iter().map(|l| l.iter().flat_map(|f| f.corners).map(|p| p.y).fold(0.0, f32::max)).collect();
            assert!(tops.iter().all(|t| (t / tops[0] - 1.0).abs() < 0.25), "{name}: {tops:?}");
        }
        let size = |name: &str| Shape::load(&library, &prop(&format!("std:{name}"), "")).size;
        assert!(size("lighthouse") > size("cottage_1") && size("cottage_1") > size("car_1") && size("car_1") > size("bench"));
    }

    #[test]
    fn a_tint_changes_the_walls_at_every_level() {
        let library = library();
        let prop = prop("std:townhouse_1", "[tints]\nwall = { color = '#d0a874', becomes = ['#4060ff'] }");
        let factors = factors(prop.tints.values().map(|t| (t.color, t.becomes[0])));
        let shape = Shape::load(&library, &prop);
        assert_eq!(shape.levels.len(), 3);
        for (level, faces) in shape.levels.iter().enumerate() {
            let changed: Vec<Face> = faces.iter().filter(|f| f.tint.is_some()).copied().collect();
            let share = surface(&changed) / surface(faces);
            assert!((0.2..0.85).contains(&share), "level {level}: {share:.2} of the surface has changed");
            // Walls turn from ochre to blue, and nothing else is chosen.
            for f in changed {
                let [r, _, b] = mean(&f.colors);
                assert!(r > b && r * factors[0][0] < b * factors[0][2], "level {level}: {:?}", f.colors);
            }
        }
    }

    #[test]
    fn parts_that_scan_are_kept_apart() {
        let library = library();
        let shape = Shape::load(&library, &prop("std:wind_turbine", ""));
        let [rotor] = &shape.rotors[..] else { panic!("{} rotors", shape.rotors.len()) };
        assert!(rotor.rest.translation.distance(Vec3::new(0.0, 32.0, -2.2)) < 1e-3 && rotor.axis == Vec3::Z && (rotor.turn - std::f32::consts::TAU).abs() < 1e-4);
        assert!(!rotor.faces.is_empty() && !shape.levels[0].is_empty());
        let highest = |faces: &mut dyn Iterator<Item = Face>| faces.flat_map(|f| f.corners).map(|p| p.y).fold(0.0, f32::max);
        // The blades reach high above the tower, also in the coarse models, which contain them.
        let blades = highest(&mut resting(rotor));
        assert!(blades > highest(&mut shape.levels[0].iter().copied()) + 5.0);
        assert!((highest(&mut shape.levels[1].iter().copied()) - blades).abs() < 3.0);
    }

    #[test]
    fn what_a_prop_leaves_behind_is_loaded_too() {
        let mut library = library();
        kazakiri_testing::furnish(&mut library);
        let shapes = Shape::load_all(&library, [Id::from("test:wall")].iter());
        assert_eq!(shapes.keys().map(|k| k.0.as_str()).collect::<Vec<_>>(), ["test:hedge", "test:wall"]);
        assert!(shapes.values().all(|s| s.size > 0.0));
    }
}
