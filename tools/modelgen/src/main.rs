//! Compiles a model description into a GLB, preview pictures and a report of geometric checks.

mod build;
mod building;
mod compare;
mod font;
mod hidden;
mod levels;
mod load;
mod mesh;
mod paint;
mod render;
mod spec;

use anyhow::{Result, bail};
use glam::{Mat4, Vec3};
use mesh::{Hinge, Node, Tri, bounds, floating};
use render::{Camera, render};
use serde_json::{Value, json};

struct Glb {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
    meshes: Vec<Value>,
    nodes: Vec<Value>,
}

impl Glb {
    fn indices(&mut self, data: &[u32]) -> usize {
        self.views.push(json!({"buffer": 0, "byteOffset": self.bin.len(), "byteLength": data.len() * 4, "target": 34963}));
        self.accessors.push(json!({"bufferView": self.views.len() - 1, "componentType": 5125, "count": data.len(), "type": "SCALAR"}));
        data.iter().for_each(|i| self.bin.extend(i.to_le_bytes()));
        self.accessors.len() - 1
    }

    fn vectors(&mut self, data: &[f32], kind: &str, width: usize, limits: bool) -> usize {
        self.views.push(json!({"buffer": 0, "byteOffset": self.bin.len(), "byteLength": data.len() * 4, "target": 34962}));
        let mut a = json!({"bufferView": self.views.len() - 1, "componentType": 5126, "count": data.len() / width, "type": kind});
        if limits {
            let fold = |f: fn(f32, f32) -> f32, s: f32| -> Vec<f32> { (0..width).map(|k| data.iter().skip(k).step_by(width).copied().fold(s, f)).collect() };
            a["min"] = json!(fold(f32::min, f32::MAX));
            a["max"] = json!(fold(f32::max, f32::MIN));
        }
        self.accessors.push(a);
        data.iter().for_each(|f| self.bin.extend(f.to_le_bytes()));
        self.accessors.len() - 1
    }

    /// Writes a node whose origin is its hinge, or the origin of its parent when it has none.
    fn node(&mut self, n: &Node, parent: Vec3) -> usize {
        let origin = n.hinge.as_ref().map_or(parent, |h| h.at);
        let mut primitives = vec![];
        for (material, glass) in [(0, false), (1, true)] {
            let tris: Vec<&Tri> = n.tris.iter().filter(|t| (t.c.a < 1.0) == glass).collect();
            if tris.is_empty() {
                continue;
            }
            // Corners that agree in position, normal and color become one vertex.
            let (mut pos, mut nor, mut col, mut index): (Vec<f32>, Vec<f32>, Vec<f32>, Vec<u32>) = (vec![], vec![], vec![], vec![]);
            let mut known = std::collections::HashMap::<[u32; 10], u32>::new();
            for (t, i) in tris.iter().flat_map(|t| (0..3).map(move |i| (t, i))) {
                let (p, n, c) = ((t.p[i] - origin).to_array(), t.n[i].to_array(), [t.c.rgb[0], t.c.rgb[1], t.c.rgb[2], t.c.a]);
                let corner = [p[0], p[1], p[2], n[0], n[1], n[2], c[0], c[1], c[2], c[3]].map(f32::to_bits);
                let next = known.len() as u32;
                index.push(*known.entry(corner).or_insert_with(|| {
                    pos.extend(p);
                    nor.extend(n);
                    col.extend(c);
                    next
                }));
            }
            let attributes = json!({
                "POSITION": self.vectors(&pos, "VEC3", 3, true),
                "NORMAL": self.vectors(&nor, "VEC3", 3, false),
                "COLOR_0": self.vectors(&col, "VEC4", 4, false),
            });
            primitives.push(json!({"attributes": attributes, "indices": self.indices(&index), "material": material}));
        }
        let children: Vec<usize> = n.children.iter().map(|c| self.node(c, origin)).collect();
        let mut out = json!({"name": n.name, "translation": (origin - parent).to_array()});
        if !primitives.is_empty() {
            self.meshes.push(json!({"name": n.name, "primitives": primitives}));
            out["mesh"] = json!(self.meshes.len() - 1);
        }
        if !children.is_empty() {
            out["children"] = json!(children);
        }
        if let Some(h) = &n.hinge {
            out["extras"] = json!({"hinge_axis": h.axis.to_array(), "hinge_range": [h.range.0, h.range.1]});
        }
        self.nodes.push(out);
        self.nodes.len() - 1
    }
}

fn write_glb(name: &str, nodes: &[Node], path: &str) -> Result<()> {
    let mut g = Glb { bin: vec![], views: vec![], accessors: vec![], meshes: vec![], nodes: vec![] };
    let roots: Vec<usize> = nodes.iter().map(|n| g.node(n, Vec3::ZERO)).collect();
    let glass = nodes.iter().any(|n| {
        let mut any = false;
        n.walk(&mut |n| any |= n.tris.iter().any(|t| t.c.a < 1.0));
        any
    });
    let mut materials = vec![json!({"name": "paint", "pbrMetallicRoughness": {"metallicFactor": 0.0, "roughnessFactor": 0.8}})];
    if glass {
        materials.push(json!({"name": "glass", "alphaMode": "BLEND", "pbrMetallicRoughness": {"metallicFactor": 0.0, "roughnessFactor": 0.1}}));
    }
    let doc = json!({
        "asset": {"version": "2.0", "generator": "modelgen"}, "scene": 0, "scenes": [{"name": name, "nodes": roots}],
        "nodes": g.nodes, "meshes": g.meshes, "accessors": g.accessors, "bufferViews": g.views, "materials": materials,
        "buffers": [{"byteLength": g.bin.len()}],
    });
    let mut text = serde_json::to_vec(&doc)?;
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut f = b"glTF".to_vec();
    [2, (28 + text.len() + g.bin.len()) as u32, text.len() as u32].iter().for_each(|v: &u32| f.extend(v.to_le_bytes()));
    f.extend(b"JSON");
    f.extend(&text);
    f.extend((g.bin.len() as u32).to_le_bytes());
    f.extend(b"BIN\0");
    f.extend(&g.bin);
    std::fs::write(path, f)?;
    Ok(())
}

/// Triangles of all nodes with every hinge at the angle that is given for its name.
fn flat(nodes: &[Node], angle: &dyn Fn(&str, &Hinge) -> f32) -> Vec<Tri> {
    let mut out = vec![];
    nodes.iter().for_each(|n| n.posed(angle, Mat4::IDENTITY, &mut out));
    out
}

/// Triangles in the position that a view shows, or nothing when it shows the rest position.
fn position(view: &spec::View, nodes: &[Node]) -> Result<Option<Vec<Tri>>> {
    let mut hinges = vec![];
    nodes.iter().for_each(|n| n.walk(&mut |n| hinges.extend(n.hinge.is_some().then(|| n.name.clone()))));
    if let Some(name) = view.pose.keys().find(|k| !hinges.contains(k)) {
        bail!("view {}: no hinge has the name \"{name}\"; the model has {}", view.name, hinges.join(", "));
    }
    let end = |h: &Hinge| if view.posed { h.end() } else { 0.0 };
    Ok((view.posed || !view.pose.is_empty()).then(|| flat(nodes, &|name, h| view.pose.get(name).copied().unwrap_or(end(h)))))
}

fn pictures(model: &spec::Model, nodes: &[Node], stem: &str) -> Result<()> {
    let (rest, posed) = (flat(nodes, &|_, _| 0.0), flat(nodes, &|_, h| h.end()));
    let positions = model.views.iter().map(|v| position(v, nodes)).collect::<Result<Vec<_>>>()?;
    let fit = |x: f32, y: f32, z: f32| Camera::Fit { dir: Vec3::new(x, y, z), up: Vec3::Y, far: false };
    let ortho = |dir: Vec3, up: Vec3| Camera::Fit { dir, up, far: true };
    let (w, h) = (720usize, 460usize);
    let panels = [
        (&rest, fit(-0.8, 0.45, -1.0)),
        (&rest, fit(0.9, 0.5, 1.0)),
        (&rest, ortho(Vec3::NEG_X, Vec3::Y)),
        (&rest, ortho(Vec3::Y, Vec3::X)),
        (&rest, ortho(Vec3::NEG_Z, Vec3::Y)),
        (&posed, fit(-0.75, -0.4, -1.0)),
    ];
    std::thread::scope(|s| -> Result<()> {
        let sheet: Vec<_> = panels.iter().map(|(t, c)| s.spawn(move || render(t, c, w, h))).collect();
        let hero = s.spawn(|| render(&rest, &fit(-0.85, 0.38, -1.0), 1600, 900));
        let extra: Vec<_> = model
            .views
            .iter()
            .zip(&positions)
            .map(|(v, position)| {
                let camera = Camera::At { eye: Vec3::from(v.eye), at: Vec3::from(v.at), fov: v.fov };
                let tris = position.as_ref().unwrap_or(&rest);
                (&v.name, s.spawn(move || render(tris, &camera, 1280, 800)))
            })
            .collect();
        let mut img = image::RgbImage::new(2 * w as u32, 3 * h as u32);
        for (i, p) in sheet.into_iter().enumerate() {
            image::imageops::replace(&mut img, &p.join().unwrap(), ((i % 2) * w) as i64, ((i / 2) * h) as i64);
        }
        img.save(format!("{stem}_sheet.png"))?;
        hero.join().unwrap().save(format!("{stem}_hero.png"))?;
        for (name, v) in extra {
            v.join().unwrap().save(format!("{stem}_view_{name}.png"))?;
        }
        Ok(())
    })
}

/// Part name without its group and without the suffixes of copies and mirror images.
fn family(name: &str) -> &str {
    let own = name.rsplit('.').next().unwrap_or(name);
    let digits = |s: &'static str| move |c: char| c.is_ascii_digit() || s.contains(c);
    own.trim_end_matches(digits("_")).trim_end_matches("_l").trim_end_matches("_r").trim_end_matches(digits("_"))
}

fn list_parts(nodes: &[Node]) {
    let mut sums = std::collections::BTreeMap::<&str, (usize, usize)>::new();
    fn add<'a>(n: &'a Node, sums: &mut std::collections::BTreeMap<&'a str, (usize, usize)>) {
        if !n.tris.is_empty() && !n.alternate {
            let s = sums.entry(family(&n.name)).or_default();
            *s = (s.0 + 1, s.1 + n.tris.len());
        }
        n.children.iter().for_each(|c| add(c, sums));
    }
    nodes.iter().for_each(|n| add(n, &mut sums));
    let mut sums: Vec<_> = sums.into_iter().collect();
    sums.sort_by_key(|(_, (_, t))| std::cmp::Reverse(*t));
    sums.iter().for_each(|(name, (n, t))| println!("  {t:6} triangles in {n:3} x {name}"));
}

/// Area seen from above and span of all surfaces that count as wings.
fn wings(nodes: &[Node]) -> (f32, f32) {
    let (mut area, mut left, mut right) = (0.0, 0.0f32, 0.0f32);
    nodes.iter().for_each(|n| {
        n.walk(&mut |n| {
            for q in &n.planform {
                area += (q[2] - q[0]).cross(q[3] - q[1]).y.abs() / 2.0;
                q.iter().for_each(|p| (left, right) = (left.min(p.x), right.max(p.x)));
            }
        })
    });
    (area, right - left)
}

const USAGE: &str = "usage: modelgen <model.ron> [--game] [--parts] [--keep-hidden]\n       modelgen compare <old directory> <new directory> [directory for enlarged differences]\n  --game         also writes <model>_game.glb with one mesh per moving part, and <model>_1.glb and <model>_2.glb for greater distances\n  --parts        lists triangles by part name\n  --keep-hidden  keeps triangles that lie inside other parts";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [command, old, new, out @ ..] = &args[..]
        && command == "compare"
        && out.len() < 2
    {
        return compare::compare(old.as_ref(), new.as_ref(), out.first().map(|o| o.as_ref()));
    }
    let (flags, paths): (Vec<_>, Vec<_>) = args.into_iter().partition(|a| a.starts_with("--"));
    let [path] = &paths[..] else { bail!(USAGE) };
    if let Some(flag) = flags.iter().find(|f| !["--game", "--parts", "--keep-hidden"].contains(&f.as_str())) {
        bail!("unknown option {flag}\n{USAGE}");
    }
    let has = |flag: &str| flags.iter().any(|f| f == flag);
    let model = load::load(path.as_ref())?;
    let mut builder = build::Builder { model: &model, detail: build::Detail::Near };
    let mut nodes = builder.parts(&model.parts)?;

    let mut problems = vec![];
    let mut solid = vec![];
    let mut hinges = 0;
    fn collect<'a>(n: &'a Node, solid: &mut Vec<&'a Node>, hinges: &mut usize) {
        *hinges += n.hinge.is_some() as usize;
        if !n.tris.is_empty() {
            solid.push(n);
        }
        n.children.iter().for_each(|c| collect(c, solid, hinges));
    }
    nodes.iter().for_each(|n| collect(n, &mut solid, &mut hinges));
    for n in solid.iter().filter(|n| !n.sheet) {
        let (open, volume) = (n.open_edges(), n.volume());
        if open > 0 || volume <= 0.0 {
            problems.push(format!("{}: open_edges={open} volume={volume:.5}", n.name));
        }
    }
    solid.retain(|n| !n.alternate);
    let (lo, hi) = bounds(solid.iter().flat_map(|n| n.tris.iter()));
    let size = hi - lo;
    let closed: Vec<&Node> = solid.iter().copied().filter(|n| !n.sheet).collect();
    problems.extend(floating(&closed, size.max_element() * 0.0005).into_iter().map(|n| format!("{n}: floating, touches nothing connected to the main body")));

    let (parts, unpainted) = (solid.len(), solid.iter().map(|n| n.tris.len()).sum::<usize>());
    problems.extend(builder.paint(&mut nodes)?);
    let (wing_area, wing_span) = wings(&nodes);
    let hidden = if has("--keep-hidden") { 0 } else { hidden::remove(&mut nodes) };
    if model.grounded {
        nodes.iter_mut().for_each(Node::open_ground);
    }
    let (mut tris, mut alternate) = (0, 0);
    nodes.iter().for_each(|n| n.walk(&mut |n| if n.alternate { alternate += n.tris.len() } else { tris += n.tris.len() }));
    let stem = path.trim_end_matches(".ron");
    write_glb(&model.name, &nodes, &format!("{stem}.glb"))?;
    if has("--game") {
        // The pictures then show the merged model, which has to look the same.
        nodes = vec![Node::merged(&model.name, &nodes)];
        write_glb(&model.name, &nodes, &format!("{stem}_game.glb"))?;
        let mut bodies = 0;
        nodes.iter().for_each(|n| n.walk(&mut |_| bodies += 1));
        println!("  game file: {bodies} nodes");
        let near = flat(&nodes, &|_, _| 0.0);
        let levels = levels::build(&model, &near)?;
        for (i, level) in levels.iter().enumerate() {
            write_glb(&model.name, std::slice::from_ref(level), &format!("{stem}_{}.glb", i + 1))?;
            println!("  level {}: triangles={}", i + 1, level.tris.len());
        }
        if !levels.is_empty() {
            levels::picture(&near, &levels).save(format!("{stem}_levels.png"))?;
        }
    }
    pictures(&model, &nodes, stem)?;
    println!("{}: triangles={tris} (unpainted {unpainted}, hidden and removed {hidden}) parts={parts} hinges={hinges}", model.name);
    println!("  length={:.2} width={:.2} height={:.2} lowest_y={:.2}", size.z, size.x, size.y, lo.y);
    if alternate > 0 {
        println!("  further track phases: {alternate} triangles");
    }
    if wing_area > 0.0 {
        println!("  wing_area={wing_area:.1} span={wing_span:.1}");
    }
    if has("--parts") {
        list_parts(&nodes);
    }
    problems.iter().for_each(|p| println!("  FAIL {p}"));
    if !problems.is_empty() {
        bail!("geometry checks failed: {}", problems.len());
    }
    println!("geometry checks passed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two nested hinges at the origin, the inner one carrying a small box around (0, 0, -1).
    fn gun() -> Vec<Node> {
        let grey = mesh::Color { rgb: [0.5; 3], a: 1.0 };
        let quad = |z: f32| [(-0.1, -0.1), (0.1, -0.1), (0.1, 0.1), (-0.1, 0.1)].map(|(x, y)| Vec3::new(x, y, z)).to_vec();
        let mut barrel = Node::new("barrel");
        barrel.skin(&[quad(-1.1), quad(-0.9)], grey, grey, grey);
        let hinge = |axis: Vec3, range: (f32, f32)| Some(Hinge { at: Vec3::ZERO, axis, range });
        let elevation = Node { name: "elevation".into(), hinge: hinge(Vec3::X, (-10.0, 60.0)), children: vec![barrel], ..Default::default() };
        vec![Node { name: "azimuth".into(), hinge: hinge(Vec3::Y, (-90.0, 40.0)), children: vec![elevation], ..Default::default() }]
    }

    fn middle(view: &str) -> Result<Vec3> {
        let options = ron::Options::default().with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME);
        let view: spec::View = options.from_str(&format!("(name: \"v\", eye: (0.0, 0.0, 0.0), at: (0.0, 0.0, 1.0), {view})"))?;
        let (lo, hi) = bounds(position(&view, &gun())?.unwrap_or_else(|| flat(&gun(), &|_, _| 0.0)).iter());
        Ok((lo + hi) / 2.0)
    }

    #[test]
    fn views_turn_the_named_hinges() {
        assert!(middle("").unwrap().distance(Vec3::NEG_Z) < 1e-5);
        assert!(middle("pose: {\"azimuth\": -90.0}").unwrap().distance(Vec3::X) < 1e-5);
        assert!(middle("pose: {\"elevation\": 90.0}").unwrap().distance(Vec3::Y) < 1e-5);
        // The hinge without an angle goes to the far end of its range.
        assert!(middle("posed: true, pose: {\"elevation\": 0.0}").unwrap().distance(Vec3::X) < 1e-5);
    }

    #[test]
    fn views_refuse_unknown_hinges() {
        let error = middle("pose: {\"barrel\": 10.0}").unwrap_err().to_string();
        assert!(error.contains("barrel") && error.contains("azimuth, elevation"), "{error}");
    }
}
