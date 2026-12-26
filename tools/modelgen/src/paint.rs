//! Paints skin by cutting its facets along stencils, then removes every vertex that the cuts left without a purpose.
//!
//! Facets share vertices by index and every cut of an edge is recorded, so that both facets at the edge receive the same vertex and a closed skin stays closed.

use crate::mesh::{Color, Node, Tri, bounds, drop, triangulate};
use crate::spec::Axis;
use glam::{Vec2, Vec3};
use std::collections::HashMap;

/// Distance within which vertices are one.
const WELD: f32 = 1e-4;
/// Distance within which a vertex counts as lying on a cutting line.
const ON_LINE: f32 = 3e-5;
/// Height below which a triangle is replaced by turning the edge it lies on.
const SLIVER: f32 = 2e-5;

/// Region of a paint after mirroring and orientation are resolved; the outline is counterclockwise.
#[derive(Clone)]
pub struct Stencil {
    pub axis: Axis,
    pub outline: Vec<Vec2>,
    pub depth: Option<(f32, f32)>,
    pub facing: f32,
    /// Shift of the outline per metre along the axis.
    pub slant: Vec2,
    /// Colors that may be covered; empty means every color.
    pub over: Vec<Color>,
    /// Size below which a node is recolored as a whole instead of being cut.
    pub whole: f32,
    /// None removes the skin.
    pub color: Option<Color>,
}

/// Facet of the unpainted skin, which defines plane and shading of everything cut from it.
struct Source {
    tri: Tri,
    normal: Vec3,
    flat: bool,
}

impl Source {
    /// Shading normal at a point of the facet.
    fn shade(&self, p: Vec3) -> Vec3 {
        if self.flat {
            return self.normal;
        }
        let [a, b, c] = self.tri.p;
        let weight = |u: Vec3, v: Vec3| (u - p).cross(v - p).dot(self.normal).max(0.0);
        (self.tri.n[0] * weight(b, c) + self.tri.n[1] * weight(c, a) + self.tri.n[2] * weight(a, b)).normalize()
    }
}

#[derive(Clone)]
struct Face {
    ring: Vec<usize>,
    source: usize,
    color: Color,
}

#[derive(Default)]
struct Skin {
    at: Vec<Vec3>,
    grid: HashMap<[i32; 3], Vec<usize>>,
    /// Vertex that divides an edge, stored under the ordered ends of the edge.
    splits: HashMap<(usize, usize), usize>,
    sources: Vec<Source>,
    faces: Vec<Face>,
    /// Doubled area taken away by paints without a color.
    removed: f32,
}

fn edge(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

/// Drops repeated vertices and spikes that run out and straight back.
fn clean(mut ring: Vec<usize>) -> Vec<usize> {
    while ring.len() > 2 {
        let n = ring.len();
        if let Some(i) = (0..n).find(|&i| ring[i] == ring[(i + 1) % n]) {
            ring.remove(i);
        } else if let Some(i) = (0..n).find(|&i| ring[(i + n - 1) % n] == ring[(i + 1) % n]) {
            ring.remove(i);
        } else {
            break;
        }
    }
    ring
}

impl Skin {
    fn new(tris: &[Tri]) -> Skin {
        let mut skin = Skin::default();
        for t in tris {
            let ring = clean(t.p.map(|p| skin.vertex(p)).to_vec());
            if ring.len() == 3 {
                let normal = t.cross().normalize();
                skin.faces.push(Face { ring, source: skin.sources.len(), color: t.c });
                skin.sources.push(Source { tri: t.clone(), normal, flat: t.n.iter().all(|n| n.dot(normal) > 0.9999) });
            }
        }
        skin
    }

    /// Index of the vertex at a point, which is created when none is close enough.
    fn vertex(&mut self, p: Vec3) -> usize {
        let cell = (p / WELD).floor().as_ivec3().to_array();
        let mut best = (WELD * WELD, None);
        for k in 0..27 {
            let near = [cell[0] + k % 3 - 1, cell[1] + k / 3 % 3 - 1, cell[2] + k / 9 - 1];
            for &i in self.grid.get(&near).into_iter().flatten() {
                let d = self.at[i].distance_squared(p);
                if d < best.0 {
                    best = (d, Some(i));
                }
            }
        }
        best.1.unwrap_or_else(|| {
            self.at.push(p);
            self.grid.entry(cell).or_default().push(self.at.len() - 1);
            self.at.len() - 1
        })
    }

    /// Doubled area of a ring.
    fn area(&self, ring: &[usize]) -> f32 {
        (2..ring.len()).map(|i| (self.at[ring[i - 1]] - self.at[ring[0]]).cross(self.at[ring[i]] - self.at[ring[0]])).sum::<Vec3>().length()
    }

    fn total(&self) -> f32 {
        self.faces.iter().map(|f| self.area(&f.ring)).sum()
    }

    /// Ring with all recorded edge vertices inserted.
    fn expand(&self, ring: &[usize]) -> Vec<usize> {
        fn walk(splits: &HashMap<(usize, usize), usize>, a: usize, b: usize, out: &mut Vec<usize>) {
            match splits.get(&edge(a, b)) {
                Some(&v) => {
                    walk(splits, a, v, out);
                    walk(splits, v, b, out);
                }
                None => out.push(a),
            }
        }
        let mut out = vec![];
        (0..ring.len()).for_each(|i| walk(&self.splits, ring[i], ring[(i + 1) % ring.len()], &mut out));
        clean(out)
    }

    /// Vertex where the distance changes its sign along an undivided edge.
    fn cut(&mut self, a: usize, b: usize, da: f32, db: f32) -> usize {
        let ((a, da), (b, db)) = if a < b { ((a, da), (b, db)) } else { ((b, db), (a, da)) };
        let k = da / (da - db);
        let v = self.vertex(self.at[a].lerp(self.at[b], k));
        // A vertex shortens both halves of the edge it divides, which keeps chains of divisions finite.
        let (whole, left, right) = (self.at[a].distance(self.at[b]), self.at[a].distance(self.at[v]), self.at[v].distance(self.at[b]));
        if v == a || v == b {
            v
        } else if left < whole && right < whole {
            self.splits.insert((a, b), v);
            v
        } else if k < 0.5 {
            a
        } else {
            b
        }
    }

    /// Divides a convex ring into the parts with positive and with negative distance.
    fn clip(&mut self, ring: &[usize], distance: &dyn Fn(Vec3) -> f32) -> (Vec<usize>, Vec<usize>) {
        let ring = self.expand(ring);
        let n = ring.len();
        let d: Vec<f32> = ring.iter().map(|&i| distance(self.at[i])).collect();
        if !d.iter().any(|v| *v < -ON_LINE) {
            return (ring, vec![]);
        }
        let Some(start) = (0..n).find(|&i| d[i] > ON_LINE && d[(i + n - 1) % n] <= ON_LINE) else {
            return (vec![], ring);
        };
        let count = (0..n).take_while(|k| d[(start + k) % n] > ON_LINE).count();
        let (before, last, after) = ((start + n - 1) % n, (start + count - 1) % n, (start + count) % n);
        let enter = if d[before] < -ON_LINE { self.cut(ring[before], ring[start], d[before], d[start]) } else { ring[before] };
        let leave = if d[after] < -ON_LINE { self.cut(ring[last], ring[after], d[last], d[after]) } else { ring[after] };
        let mut inside = vec![enter];
        inside.extend((0..count).map(|k| ring[(start + k) % n]));
        inside.push(leave);
        let mut outside = vec![leave];
        outside.extend((count..n).map(|k| ring[(start + k) % n]));
        outside.push(enter);
        (clean(inside), clean(outside))
    }

    fn apply(&mut self, s: &Stencil, lo: Vec3, hi: Vec3) {
        let flat = |v: Vec3| {
            let (p, h) = drop(s.axis, v);
            p - s.slant * h
        };
        let allowed = |c: Color| s.over.is_empty() || s.over.contains(&c);
        let n = s.outline.len();
        if s.whole > 0.0 && (hi - lo).max_element() < s.whole {
            let center = (lo + hi) / 2.0;
            let within = (0..n).all(|i| (s.outline[(i + 1) % n] - s.outline[i]).perp_dot(flat(center) - s.outline[i]) >= 0.0);
            let height = drop(s.axis, center).1;
            if let (true, Some(color)) = (within && s.depth.is_none_or(|(a, b)| height >= a && height <= b), s.color) {
                self.faces.iter_mut().filter(|f| allowed(f.color)).for_each(|f| f.color = color);
            }
            return;
        }
        let mut borders: Vec<Box<dyn Fn(Vec3) -> f32>> = vec![];
        for i in 0..n {
            let (a, dir) = (s.outline[i], (s.outline[(i + 1) % n] - s.outline[i]).normalize_or_zero());
            borders.push(Box::new(move |v| dir.perp_dot(flat(v) - a)));
        }
        if let Some((low, high)) = s.depth {
            let axis = s.axis;
            borders.push(Box::new(move |v| drop(axis, v).1 - low));
            borders.push(Box::new(move |v| high - drop(axis, v).1));
        }
        for f in std::mem::take(&mut self.faces) {
            let toward = drop(s.axis, self.sources[f.source].normal).1;
            if (s.facing != 0.0 && toward * s.facing < 0.08) || !allowed(f.color) || s.color == Some(f.color) {
                self.faces.push(f);
                continue;
            }
            let (mut inside, mut rest) = (f.ring.clone(), vec![]);
            for border in &borders {
                let (keep, cut) = self.clip(&inside, border);
                inside = keep;
                rest.push(cut);
                if inside.len() < 3 {
                    break;
                }
            }
            if inside.len() < 3 || self.area(&inside) < 1e-7 {
                self.faces.push(f);
                continue;
            }
            match s.color {
                Some(color) => self.faces.push(Face { ring: inside, color, ..f }),
                None => self.removed += self.area(&inside),
            }
            self.faces.extend(rest.into_iter().filter(|r| r.len() > 2).map(|ring| Face { ring, ..f }));
        }
    }

    /// Replaces every face by triangles that use all vertices recorded on its edges.
    fn triangulate(&mut self) {
        for f in std::mem::take(&mut self.faces) {
            let ring = self.expand(&f.ring);
            if ring.len() == 3 {
                self.faces.push(Face { ring, ..f });
            } else if ring.len() > 3 {
                let points: Vec<Vec3> = ring.iter().map(|&i| self.at[i]).collect();
                self.faces.extend(triangulate(&points).into_iter().map(|t| Face { ring: t.map(|k| ring[k]).to_vec(), ..f }));
            }
        }
    }

    fn cross(&self, v: &[usize]) -> Vec3 {
        (self.at[v[1]] - self.at[v[0]]).cross(self.at[v[2]] - self.at[v[0]])
    }

    /// Removes triangles without height by joining their middle vertex to the triangle across their longest edge.
    fn turn_slivers(&mut self) {
        let bad = |s: &Skin, f: &Face| -> Option<usize> {
            let length = |i: usize| s.at[f.ring[i]].distance(s.at[f.ring[(i + 1) % 3]]);
            let long = (0..3).max_by(|a, b| length(*a).total_cmp(&length(*b))).unwrap();
            (s.cross(&f.ring).dot(s.sources[f.source].normal) < length(long) * SLIVER).then_some(long)
        };
        for _ in 0..24 {
            let slivers: Vec<(usize, usize)> = self.faces.iter().enumerate().filter_map(|(i, f)| Some((i, bad(self, f)?))).collect();
            if slivers.is_empty() {
                return;
            }
            let mut across: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
            for (i, f) in self.faces.iter().enumerate() {
                (0..3).for_each(|k| across.entry((f.ring[k], f.ring[(k + 1) % 3])).or_default().push(i));
            }
            let mut touched = vec![false; self.faces.len()];
            let mut added = vec![];
            for (i, long) in slivers {
                let ring = &self.faces[i].ring;
                let (a, b, p) = (ring[long], ring[(long + 1) % 3], ring[(long + 2) % 3]);
                let Some(&j) = across.get(&(b, a)).into_iter().flatten().find(|j| !touched[**j] && **j != i) else { continue };
                if touched[i] {
                    continue;
                }
                (touched[i], touched[j]) = (true, true);
                let c = *self.faces[j].ring.iter().find(|v| **v != a && **v != b).unwrap();
                if c != p {
                    added.extend([[b, p, c], [p, a, c]].map(|r| Face { ring: r.to_vec(), ..self.faces[j].clone() }));
                }
            }
            if !touched.contains(&true) {
                return;
            }
            let mut index = 0;
            self.faces.retain(|_| {
                index += 1;
                !touched[index - 1]
            });
            self.faces.extend(added);
        }
    }

    /// Moves vertices onto a neighbor and drops the triangles in between wherever facets, shading, outlines and color borders stay exactly as they are.
    fn simplify(&mut self) {
        let size = self.at.iter().fold(0.0f32, |m, p| m.max(p.abs().max_element()));
        let slack = 4e-6 + size * 2e-7;
        let mut around: Vec<Vec<usize>> = vec![vec![]; self.at.len()];
        self.faces.iter().enumerate().for_each(|(i, f)| f.ring.iter().for_each(|&v| around[v].push(i)));
        let mut dead = vec![false; self.faces.len()];
        let mut changed = true;
        while changed {
            changed = false;
            for v in 0..self.at.len() {
                if around[v].is_empty() {
                    continue;
                }
                let targets = self.targets(&around[v], v);
                let reach = targets.iter().map(|&u| self.at[u].distance(self.at[v])).fold(0.0, f32::max);
                let mut best: Option<(f32, usize)> = None;
                for u in targets {
                    if let Some(quality) = self.collapse(&around[v], v, u, slack * reach)
                        && best.is_none_or(|b| quality > b.0)
                    {
                        best = Some((quality, u));
                    }
                }
                let Some((_, u)) = best else { continue };
                for f in std::mem::take(&mut around[v]) {
                    if self.faces[f].ring.contains(&u) {
                        self.faces[f].ring.iter().filter(|w| **w != v).for_each(|&w| around[w].retain(|g| *g != f));
                        dead[f] = true;
                    } else {
                        self.faces[f].ring.iter_mut().filter(|w| **w == v).for_each(|w| *w = u);
                        around[u].push(f);
                    }
                }
                changed = true;
            }
        }
        let mut index = 0;
        self.faces.retain(|_| {
            index += 1;
            !dead[index - 1]
        });
    }

    /// Tells whether two faces look like one: the same color on the same plane, and on the same facet where shading is smooth.
    fn alike(&self, a: &Face, b: &Face) -> bool {
        let (s, t) = (&self.sources[a.source], &self.sources[b.source]);
        a.color == b.color && (a.source == b.source || (s.flat && t.flat && s.normal.dot(t.normal) > 0.9999))
    }

    /// Neighbors onto which a vertex can move without bending a border between unlike faces: all of them inside an area, the two along a straight border, and none elsewhere.
    fn targets(&self, fan: &[usize], v: usize) -> Vec<usize> {
        let mut spokes: Vec<(usize, Vec<usize>)> = vec![];
        for &f in fan {
            for &w in self.faces[f].ring.iter().filter(|w| **w != v) {
                match spokes.iter_mut().find(|s| s.0 == w) {
                    Some(s) => s.1.push(f),
                    None => spokes.push((w, vec![f])),
                }
            }
        }
        let border: Vec<usize> = spokes.iter().filter(|(_, f)| f.len() != 2 || !self.alike(&self.faces[f[0]], &self.faces[f[1]])).map(|s| s.0).collect();
        match border[..] {
            [] => spokes.iter().map(|s| s.0).collect(),
            [a, b] => {
                let (p, q, r) = (self.at[a], self.at[v], self.at[b]);
                let along = (r - p).normalize_or_zero();
                let straight = (q - p).cross(along).length() < ON_LINE * 2.0 && (q - p).dot(r - q) > 0.0;
                if straight { border } else { vec![] }
            }
            _ => vec![],
        }
    }

    /// Shape quality of the worst triangle after moving `v` onto `u`, or nothing when the move would leave the surface or fold it.
    fn collapse(&self, fan: &[usize], v: usize, u: usize, slack: f32) -> Option<f32> {
        // Doubled area gained per facet and color, which is zero unless triangles overlap after the move.
        let mut gains: Vec<(usize, f32)> = vec![];
        let mut quality = f32::MAX;
        for &f in fan {
            let face = &self.faces[f];
            let source = &self.sources[face.source];
            let mut gain = -self.cross(&face.ring).length();
            if !face.ring.contains(&u) {
                let moved: Vec<usize> = face.ring.iter().map(|&w| if w == v { u } else { w }).collect();
                let c = self.cross(&moved);
                let longest = (0..3).map(|i| self.at[moved[i]].distance_squared(self.at[moved[(i + 1) % 3]])).fold(0.0, f32::max);
                if source.normal.dot(self.at[u] - self.at[v]).abs() > 5e-5 || c.dot(source.normal) < longest.sqrt() * SLIVER * 2.0 || c.normalize().dot(source.normal) < 0.9995 {
                    return None;
                }
                quality = quality.min(c.length() / longest);
                gain += c.length();
            }
            match gains.iter_mut().find(|g| self.alike(&self.faces[g.0], face)) {
                Some(g) => g.1 += gain,
                None => gains.push((f, gain)),
            }
        }
        gains.iter().all(|g| g.1.abs() < slack).then_some(quality)
    }

    /// Doubled area of every color and the same weighted by position, which changes when a color border moves.
    fn moments(&self) -> Vec<(Color, f32, Vec3)> {
        let mut out: Vec<(Color, f32, Vec3)> = vec![];
        for f in &self.faces {
            let area = self.area(&f.ring);
            let moment = (self.at[f.ring[0]] + self.at[f.ring[1]] + self.at[f.ring[2]] - self.at[0] * 3.0) * area / 3.0;
            match out.iter_mut().find(|m| m.0 == f.color) {
                Some(m) => (m.1, m.2) = (m.1 + area, m.2 + moment),
                None => out.push((f.color, area, moment)),
            }
        }
        out
    }

    fn tris(&self) -> Vec<Tri> {
        self.faces
            .iter()
            .map(|f| {
                let p = [0, 1, 2].map(|i| self.at[f.ring[i]]);
                Tri { p, n: p.map(|q| self.sources[f.source].shade(q)), c: f.color }
            })
            .collect()
    }
}

/// Applies stencils in order and returns descriptions of anything that did not keep the skin intact.
pub fn paint(node: &mut Node, stencils: &[&Stencil]) -> Vec<String> {
    if node.tris.is_empty() {
        return vec![];
    }
    let (lo, hi) = bounds(node.tris.iter());
    let (closed, volume, area) = (node.open_edges() == 0, node.volume(), node.tris.iter().map(|t| t.cross().length()).sum::<f32>());
    let mut skin = Skin::new(&node.tris);
    stencils.iter().for_each(|s| skin.apply(s, lo, hi));
    skin.triangulate();
    skin.turn_slivers();
    let before = skin.moments();
    skin.simplify();
    let after = skin.moments();
    let kept = skin.total();
    node.tris = skin.tris();
    let mut problems = vec![];
    let size = (hi - lo).length();
    let slack = area * WELD + 1e-7;
    if before.iter().any(|(c, a, m)| !after.iter().any(|(d, b, n)| c == d && (a - b).abs() < slack && m.distance(*n) < slack * size)) {
        problems.push(format!("{}: merging facets moved a color border", node.name));
    }
    if (kept + skin.removed - area).abs() > area * 1e-3 + 1e-6 {
        problems.push(format!("{}: painting changed the skin area from {area:.5} to {kept:.5} with {:.5} cut away", node.name, skin.removed));
    }
    if closed && skin.removed == 0.0 {
        let open = node.open_edges();
        if open > 0 {
            problems.push(format!("{}: painting left {open} open edges", node.name));
        }
        if (node.volume() - volume).abs() > area * WELD + 1e-7 {
            problems.push(format!("{}: painting changed the volume from {volume:.6} to {:.6}", node.name, node.volume()));
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = Color { rgb: [1.0, 0.0, 0.0], a: 1.0 };
    const BLUE: Color = Color { rgb: [0.0, 0.0, 1.0], a: 1.0 };
    const GREY: Color = Color { rgb: [0.5, 0.5, 0.5], a: 1.0 };

    fn ring(z: f32, r: f32, sides: usize) -> Vec<Vec3> {
        (0..sides).map(|k| Vec2::from_angle(k as f32 / sides as f32 * std::f32::consts::TAU) * r).map(|p| Vec3::new(p.x, p.y, z)).collect()
    }

    fn cube() -> Node {
        let quad = |z: f32| vec![Vec3::new(-1.0, -1.0, z), Vec3::new(1.0, -1.0, z), Vec3::new(1.0, 1.0, z), Vec3::new(-1.0, 1.0, z)];
        let mut n = Node::new("cube");
        n.skin(&[quad(-1.0), quad(1.0)], GREY, GREY, GREY);
        n
    }

    fn barrel() -> Node {
        let mut n = Node::new("barrel");
        n.skin(&[ring(-1.0, 0.8, 16), ring(0.0, 1.0, 16), ring(1.0, 0.8, 16)], GREY, GREY, GREY);
        n.smooth(60.0);
        n
    }

    fn stencil(axis: Axis, outline: &[(f32, f32)], color: Option<Color>) -> Stencil {
        let outline = outline.iter().map(|p| Vec2::new(p.0, p.1)).collect();
        Stencil { axis, outline, depth: None, facing: 0.0, slant: Vec2::ZERO, over: vec![], whole: 0.0, color }
    }

    fn colored(n: &Node, c: Color) -> f32 {
        n.tris.iter().filter(|t| t.c == c).map(|t| t.cross().length() / 2.0).sum()
    }

    #[test]
    fn overlapping_paints_keep_skins_closed() {
        for mut n in [cube(), barrel()] {
            let mut layers = vec![];
            for i in 0..12 {
                let a = i as f32 * 0.73;
                let at = |k: f32| (0.5 * a.cos() + 0.6 * (a + k * 1.9).cos(), 0.5 * a.sin() + 0.6 * (a + k * 1.9).sin());
                let mut s = stencil([Axis::X, Axis::Y, Axis::Z][i % 3], &[at(0.0), at(1.0), at(2.0)], Some(if i % 2 == 0 { RED } else { BLUE }));
                s.facing = [0.0, 1.0, -1.0][i / 3 % 3];
                s.slant = Vec2::new(0.1 * (i % 4) as f32, 0.0);
                s.over = if i % 5 == 4 { vec![GREY] } else { vec![] };
                layers.push(s);
            }
            assert_eq!(paint(&mut n, &layers.iter().collect::<Vec<_>>()), Vec::<String>::new());
            assert_eq!(n.open_edges(), 0);
            assert!(colored(&n, RED) > 0.1 && colored(&n, BLUE) > 0.1 && colored(&n, GREY) > 0.1);
        }
    }

    #[test]
    fn one_sided_paint_covers_its_outline_exactly() {
        let mut n = cube();
        let mut s = stencil(Axis::Z, &[(-0.5, -0.25), (0.5, -0.25), (0.5, 0.25), (-0.5, 0.25)], Some(RED));
        s.facing = 1.0;
        assert!(paint(&mut n, &[&s]).is_empty());
        assert!((colored(&n, RED) - 0.5).abs() < 1e-4);
        assert!(n.tris.iter().filter(|t| t.c == RED).all(|t| t.p.iter().all(|p| p.z > 0.999)));
    }

    #[test]
    fn paint_keeps_its_shape_and_not_only_its_area() {
        // With this height a corner of the shape could slide to a corner of the cube, parallel to the diagonal, without changing any area.
        for i in 0..60 {
            let w = 0.2 + 0.012 * i as f32;
            let h = w / (1.0 + 2.0 * w);
            let corners = [(-w, -h), (w, -h), (w, h), (-w, h)];
            let mut n = cube();
            let mut s = stencil(Axis::Z, &corners, Some(RED));
            s.facing = 1.0;
            assert!(paint(&mut n, &[&s]).is_empty());
            let red: Vec<Vec3> = n.tris.iter().filter(|t| t.c == RED).flat_map(|t| t.p).collect();
            assert!(red.iter().all(|p| p.x.abs() < w + 1e-3 && p.y.abs() < h + 1e-3), "w={w} h={h}");
            assert!((colored(&n, RED) - 4.0 * w * h).abs() < 1e-3);
        }
    }

    #[test]
    fn covered_paint_leaves_no_trace() {
        let mut n = cube();
        let square = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)];
        assert!(paint(&mut n, &[&stencil(Axis::Z, &square, Some(RED)), &stencil(Axis::Z, &square, Some(GREY))]).is_empty());
        assert_eq!(n.tris.len(), 12);
    }

    #[test]
    fn over_and_depth_limit_the_paint() {
        let mut n = cube();
        let all = [(-2.0, -2.0), (2.0, -2.0), (2.0, 2.0), (-2.0, 2.0)];
        let mut low = stencil(Axis::Y, &all, Some(RED));
        low.depth = Some((-2.0, 0.0));
        let mut rest = stencil(Axis::Y, &all, Some(BLUE));
        rest.over = vec![GREY];
        assert!(paint(&mut n, &[&low, &rest]).is_empty());
        assert!((colored(&n, RED) - 12.0).abs() < 1e-3 && (colored(&n, BLUE) - 12.0).abs() < 1e-3);
        assert_eq!(n.open_edges(), 0);
    }

    #[test]
    fn whole_recolors_small_nodes_without_cutting() {
        let mut n = cube();
        let mut s = stencil(Axis::Z, &[(-0.1, -0.1), (0.1, -0.1), (0.1, 0.1), (-0.1, 0.1)], Some(RED));
        s.whole = 3.0;
        assert!(paint(&mut n, &[&s]).is_empty());
        assert_eq!(n.tris.len(), 12);
        assert!((colored(&n, RED) - 24.0).abs() < 1e-3);
    }

    #[test]
    fn cut_opens_a_hole_of_the_right_size() {
        let mut n = cube();
        let mut s = stencil(Axis::Y, &[(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)], None);
        s.facing = 1.0;
        assert!(paint(&mut n, &[&s]).is_empty());
        assert!((colored(&n, GREY) - 23.0).abs() < 1e-3);
        assert_eq!(n.open_edges(), 4);
    }

    #[test]
    fn smooth_shading_survives_painting() {
        let mut n = barrel();
        assert!(paint(&mut n, &[&stencil(Axis::X, &[(-0.4, -0.4), (0.4, -0.4), (0.4, 0.4), (-0.4, 0.4)], Some(RED))]).is_empty());
        for t in n.tris.iter().filter(|t| t.c == RED) {
            for (p, s) in t.p.iter().zip(t.n) {
                assert!(s.is_normalized() && s.dot(Vec3::new(p.x, p.y, 0.0).normalize()) > 0.95);
            }
        }
    }
}
