//! Mesh nodes and the operations on them: skinning, transforms, smoothing and checks.

use crate::spec::Axis;
use glam::{Mat4, Quat, Vec2, Vec3};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Color {
    pub rgb: [f32; 3],
    pub a: f32,
}

impl Color {
    /// Stands for the color that the near model shows at the same place.
    pub const NEAR: Color = Color { rgb: [-1.0; 3], a: 1.0 };
}

#[derive(Clone)]
pub struct Tri {
    pub p: [Vec3; 3],
    pub n: [Vec3; 3],
    pub c: Color,
}

impl Tri {
    pub fn cross(&self) -> Vec3 {
        (self.p[1] - self.p[0]).cross(self.p[2] - self.p[0])
    }
}

#[derive(Clone)]
pub struct Hinge {
    pub at: Vec3,
    pub axis: Vec3,
    pub range: (f32, f32),
}

impl Hinge {
    /// Limit of the range that lies farther from the rest position.
    pub fn end(&self) -> f32 {
        if self.range.1.abs() >= self.range.0.abs() { self.range.1 } else { self.range.0 }
    }
}

/// All coordinates are model space in the rest pose, including those of children.
#[derive(Clone, Default)]
pub struct Node {
    pub name: String,
    pub tris: Vec<Tri>,
    pub hinge: Option<Hinge>,
    /// Starts a body that the game can hide or release.
    pub separate: bool,
    /// Shows another node at a later point of its movement, so that pictures and checks leave it out.
    pub alternate: bool,
    /// Holds flat details that lie on other parts and are open skins, which the checks leave out.
    pub sheet: bool,
    /// Closed skin that buries what lies in it and is not shown itself.
    pub ghost: bool,
    pub children: Vec<Node>,
    /// Outlines of lifting surfaces between two stations, as leading and trailing edge corners in ring order.
    pub planform: Vec<[Vec3; 4]>,
}

pub fn lift(axis: Axis, a: f32, b: f32, h: f32) -> Vec3 {
    match axis {
        Axis::X => Vec3::new(h, b, a),
        Axis::Y => Vec3::new(a, h, b),
        Axis::Z => Vec3::new(a, b, h),
    }
}

/// Inverse of `lift`: outline coordinates and height.
pub fn drop(axis: Axis, v: Vec3) -> (Vec2, f32) {
    match axis {
        Axis::X => (Vec2::new(v.z, v.y), v.x),
        Axis::Y => (Vec2::new(v.x, v.z), v.y),
        Axis::Z => (Vec2::new(v.x, v.y), v.z),
    }
}

/// Ear clipping that keeps the ring order and prefers well shaped ears.
pub fn triangulate(ring: &[Vec3]) -> Vec<[usize; 3]> {
    let n = ring.len();
    let normal: Vec3 = (0..n).map(|i| (ring[i] - ring[0]).cross(ring[(i + 1) % n] - ring[0])).sum();
    if normal.length() < 1e-9 {
        return vec![];
    }
    let u = normal.any_orthogonal_vector().normalize();
    let v = normal.normalize().cross(u);
    let p: Vec<Vec2> = ring.iter().map(|r| Vec2::new((*r - ring[0]).dot(u), (*r - ring[0]).dot(v))).collect();
    let side = |a: usize, b: usize, c: usize| (p[b] - p[a]).perp_dot(p[c] - p[a]);
    let mut left: Vec<usize> = (0..n).collect();
    let mut out = vec![];
    while left.len() > 2 {
        let m = left.len();
        let mut best = (f32::MIN, 0);
        for i in 0..m {
            let (a, b, c) = (left[(i + m - 1) % m], left[i], left[(i + 1) % m]);
            let area = side(a, b, c);
            let longest = (p[a] - p[b]).length_squared().max((p[b] - p[c]).length_squared()).max((p[c] - p[a]).length_squared()).max(1e-12);
            let blocked = left.iter().any(|&k| k != a && k != b && k != c && side(a, b, k) > 1e-9 && side(b, c, k) > 1e-9 && side(c, a, k) > 1e-9);
            let quality = if blocked || area <= 1e-9 { -1.0 - area.abs() } else { area / longest };
            if quality > best.0 {
                best = (quality, i);
            }
        }
        let i = best.1;
        out.push([left[(i + m - 1) % m], left[i], left[(i + 1) % m]]);
        left.remove(i);
    }
    out
}

impl Node {
    pub fn new(name: &str) -> Self {
        Node { name: name.into(), ..Default::default() }
    }

    fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3, color: Color) {
        let n = (b - a).cross(c - a);
        if n.length() > 1e-8 {
            self.tris.push(Tri { p: [a, b, c], n: [n.normalize(); 3], c: color });
        }
    }

    /// Adds a flat outline, counterclockwise as seen from the side that it shows.
    pub fn polygon(&mut self, ring: &[Vec3], color: Color) {
        for [a, b, c] in triangulate(ring) {
            self.tri(ring[a], ring[b], ring[c], color);
        }
    }

    /// Adds a closed skin through rings of equal length, capped at both ends and facing outward.
    pub fn skin(&mut self, rings: &[Vec<Vec3>], color: Color, front: Color, back: Color) {
        self.banded(rings, &vec![color; rings.len()], front, back);
    }

    /// Like `skin`, with the color of each gap given by its first ring.
    pub fn banded(&mut self, rings: &[Vec<Vec3>], colors: &[Color], front: Color, back: Color) {
        let mut piece = Node::default();
        let n = rings[0].len();
        for (pair, &color) in rings.windows(2).zip(colors) {
            for i in 0..n {
                let j = (i + 1) % n;
                let (a, b, c, d) = (pair[0][i], pair[0][j], pair[1][j], pair[1][i]);
                if a.distance_squared(c) <= b.distance_squared(d) {
                    piece.tri(a, b, c, color);
                    piece.tri(a, c, d, color);
                } else {
                    piece.tri(a, b, d, color);
                    piece.tri(b, c, d, color);
                }
            }
        }
        let (first, last) = (&rings[0], &rings[rings.len() - 1]);
        for [a, b, c] in triangulate(first) {
            piece.tri(first[a], first[c], first[b], front);
        }
        for [a, b, c] in triangulate(last) {
            piece.tri(last[a], last[b], last[c], back);
        }
        if piece.volume() < 0.0 {
            piece.tris.iter_mut().for_each(flip);
        }
        self.tris.extend(piece.tris);
    }

    /// Adds a closed tube through rings whose last one connects to the first.
    pub fn torus(&mut self, rings: &[Vec<Vec3>], color: Color) {
        let mut piece = Node::default();
        let (m, n) = (rings.len(), rings[0].len());
        for (i, k) in (0..m).flat_map(|i| (0..n).map(move |k| (i, k))) {
            let (a, b) = (&rings[i], &rings[(i + 1) % m]);
            let j = (k + 1) % n;
            piece.tri(a[k], a[j], b[j], color);
            piece.tri(a[k], b[j], b[k], color);
        }
        if piece.volume() < 0.0 {
            piece.tris.iter_mut().for_each(flip);
        }
        self.tris.extend(piece.tris);
    }

    /// Adds the convex hull of a point set.
    pub fn hull(&mut self, points: &[Vec3], color: Color) {
        let n = points.len();
        let mut faces: Vec<(Vec3, f32)> = vec![];
        for (i, j, k) in (0..n).flat_map(|i| (i + 1..n).flat_map(move |j| (j + 1..n).map(move |k| (i, j, k)))) {
            let cross = (points[j] - points[i]).cross(points[k] - points[i]);
            if cross.length() < 1e-7 {
                continue;
            }
            for normal in [cross.normalize(), -cross.normalize()] {
                let d = normal.dot(points[i]);
                let known = faces.iter().any(|f| f.0.dot(normal) > 0.99999 && (f.1 - d).abs() < 1e-3);
                if !known && points.iter().all(|p| normal.dot(*p) <= d + 2e-4) {
                    faces.push((normal, d));
                }
            }
        }
        for (normal, d) in faces {
            let on: Vec<Vec3> = points.iter().copied().filter(|p| normal.dot(*p) > d - 4e-4).collect();
            let u = normal.any_orthonormal_vector();
            let v = normal.cross(u);
            let flat = |i: usize| Vec2::new(on[i].dot(u), on[i].dot(v));
            // Gift wrapping of the points on this face, counterclockwise around its normal.
            let start = (0..on.len()).min_by(|&a, &b| flat(a).x.total_cmp(&flat(b).x).then(flat(a).y.total_cmp(&flat(b).y))).unwrap();
            let mut ring = vec![start];
            while ring.len() <= on.len() {
                let at = flat(ring[ring.len() - 1]);
                let mut next: Option<usize> = None;
                for c in (0..on.len()).filter(|&c| flat(c).distance(at) >= 1e-5) {
                    let better = next.is_none_or(|n| {
                        let (best, to) = (flat(n) - at, flat(c) - at);
                        let turn = best.normalize().perp_dot(to.normalize());
                        turn < -1e-4 || (turn.abs() <= 1e-4 && to.length() > best.length())
                    });
                    if better {
                        next = Some(c);
                    }
                }
                match next {
                    Some(c) if flat(c).distance(flat(start)) >= 1e-5 => ring.push(c),
                    _ => break,
                }
            }
            let ring: Vec<Vec3> = ring.iter().map(|i| on[*i]).collect();
            for [a, b, c] in triangulate(&ring) {
                self.tri(ring[a], ring[b], ring[c], color);
            }
        }
    }

    pub fn volume(&self) -> f32 {
        let o = self.tris.first().map_or(Vec3::ZERO, |t| t.p[0]);
        self.tris.iter().map(|t| (t.p[0] - o).dot((t.p[1] - o).cross(t.p[2] - o)) / 6.0).sum()
    }

    /// Recolors downward facing skin of the base color.
    pub fn paint_belly(&mut self, base: Color, color: Color) {
        for t in &mut self.tris {
            if t.c == base && t.cross().normalize().y < -0.35 {
                t.c = color;
            }
        }
    }

    pub fn smooth(&mut self, degrees: f32) {
        if degrees <= 0.0 {
            return;
        }
        let limit = degrees.to_radians().cos();
        let mut at: HashMap<_, Vec<Vec3>> = HashMap::new();
        for t in &self.tris {
            t.p.iter().for_each(|p| at.entry(key(*p)).or_default().push(t.cross()));
        }
        for t in &mut self.tris {
            let own = t.cross().normalize();
            for i in 0..3 {
                t.n[i] = at[&key(t.p[i])].iter().filter(|c| c.normalize().dot(own) >= limit).sum::<Vec3>().normalize();
            }
        }
    }

    /// Tells whether the node moves, hides or leaves independently of its parent.
    pub fn is_body(&self) -> bool {
        self.hinge.is_some() || self.separate
    }

    /// Joins everything that moves together, which leaves one node per body.
    pub fn merged(name: &str, nodes: &[Node]) -> Node {
        fn gather(n: &Node, into: &mut Node) {
            if n.is_body() {
                let mut body = Node { name: n.name.clone(), hinge: n.hinge.clone(), separate: n.separate, alternate: n.alternate, tris: n.tris.clone(), ..Default::default() };
                n.children.iter().for_each(|c| gather(c, &mut body));
                into.children.push(body);
            } else {
                into.tris.extend(n.tris.iter().cloned());
                n.children.iter().for_each(|c| gather(c, into));
            }
        }
        let mut root = Node::new(name);
        nodes.iter().for_each(|n| gather(n, &mut root));
        root
    }

    pub fn walk(&self, f: &mut impl FnMut(&Node)) {
        f(self);
        self.children.iter().for_each(|c| c.walk(f));
    }

    pub fn walk_mut(&mut self, f: &mut impl FnMut(&mut Node)) {
        f(self);
        self.children.iter_mut().for_each(|c| c.walk_mut(f));
    }

    /// Applies a similarity transform; a mirroring one also reverses winding and hinge direction.
    pub fn transform(&mut self, m: &Mat4) {
        let mirrored = m.determinant() < 0.0;
        self.walk_mut(&mut |n| {
            for t in &mut n.tris {
                t.p = t.p.map(|p| m.transform_point3(p));
                t.n = t.n.map(|v| m.transform_vector3(v).normalize());
                if mirrored {
                    flip_winding(t);
                }
            }
            n.planform.iter_mut().flatten().for_each(|p| *p = m.transform_point3(*p));
            if let Some(h) = &mut n.hinge {
                h.at = m.transform_point3(h.at);
                h.axis = m.transform_vector3(h.axis).normalize() * if mirrored { -1.0 } else { 1.0 };
            }
        });
    }

    /// Leaves out the faces below y = 0 that look straight down.
    pub fn open_ground(&mut self) {
        self.walk_mut(&mut |n| n.tris.retain(|t| t.cross().normalize().y > -0.99 || t.p.iter().any(|p| p.y > -1e-3)));
    }

    pub fn suffix(&mut self, s: &str) {
        self.walk_mut(&mut |n| n.name.push_str(s));
    }

    /// Triangles with every hinge turned by the angle in degrees that is given for its name.
    pub fn posed(&self, angle: &dyn Fn(&str, &Hinge) -> f32, parent: Mat4, out: &mut Vec<Tri>) {
        if self.alternate {
            return;
        }
        let mut m = parent;
        if let Some(h) = &self.hinge {
            let q = Quat::from_axis_angle(h.axis, angle(&self.name, h).to_radians());
            m = m * Mat4::from_translation(h.at) * Mat4::from_quat(q) * Mat4::from_translation(-h.at);
        }
        out.extend(self.tris.iter().map(|t| Tri { p: t.p.map(|p| m.transform_point3(p)), n: t.n.map(|n| m.transform_vector3(n)), c: t.c }));
        self.children.iter().for_each(|c| c.posed(angle, m, out));
    }

    /// Edges that are not matched by an opposite edge.
    pub fn open_edges(&self) -> usize {
        let mut edges: HashMap<_, i32> = HashMap::new();
        for t in &self.tris {
            for i in 0..3 {
                let (a, b) = (key(t.p[i]), key(t.p[(i + 1) % 3]));
                if a < b {
                    *edges.entry((a, b)).or_default() += 1;
                } else {
                    *edges.entry((b, a)).or_default() -= 1;
                }
            }
        }
        edges.values().filter(|v| **v != 0).count()
    }
}

fn key(v: Vec3) -> [i32; 3] {
    (v * 10000.0).round().as_ivec3().to_array()
}

fn flip_winding(t: &mut Tri) {
    t.p.swap(1, 2);
    t.n.swap(1, 2);
}

fn flip(t: &mut Tri) {
    flip_winding(t);
    t.n = t.n.map(|n| -n);
}

pub fn bounds<'a>(tris: impl Iterator<Item = &'a Tri>) -> (Vec3, Vec3) {
    tris.flat_map(|t| t.p).fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)))
}

/// Names of nodes that do not touch the largest connected body within the tolerance.
pub fn floating(nodes: &[&Node], tolerance: f32) -> Vec<String> {
    let grow = Vec3::splat(tolerance);
    let boxes: Vec<Vec<(Vec3, Vec3)>> = nodes.iter().map(|n| n.tris.iter().map(|t| bounds([t].into_iter())).map(|(a, b)| (a - grow, b + grow)).collect()).collect();
    let hulls: Vec<(Vec3, Vec3)> = nodes.iter().map(|n| bounds(n.tris.iter())).map(|(a, b)| (a - grow, b + grow)).collect();
    let meet = |a: &(Vec3, Vec3), b: &(Vec3, Vec3)| a.0.cmple(b.1).all() && b.0.cmple(a.1).all();
    let mut group: Vec<usize> = (0..nodes.len()).collect();
    for i in 0..nodes.len() {
        for j in 0..i {
            if group[i] == group[j] || !meet(&hulls[i], &hulls[j]) {
                continue;
            }
            if boxes[i].iter().filter(|a| meet(a, &hulls[j])).any(|a| boxes[j].iter().any(|b| meet(a, b))) {
                let (from, to) = (group[i], group[j]);
                group.iter_mut().filter(|g| **g == from).for_each(|g| *g = to);
            }
        }
    }
    let mut size: HashMap<usize, usize> = HashMap::new();
    (0..nodes.len()).for_each(|i| *size.entry(group[i]).or_default() += nodes[i].tris.len());
    let main = size.iter().max_by_key(|(_, n)| **n).map(|(g, _)| *g);
    (0..nodes.len()).filter(|i| Some(group[*i]) != main).map(|i| nodes[i].name.clone()).collect()
}
