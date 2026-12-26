//! Removes triangles that lie inside other parts, such as end caps and roots.
//!
//! Only closed, opaque parts that move together bury each other, so the result holds for every viewpoint and every position of every hinge.

use crate::mesh::{Node, Tri, bounds};
use glam::Vec3;

const LEAF: usize = 4;
/// Distance of the probes above the skin.
const LIFT: f32 = 0.0006;
/// Distance of the rim probes from the edge and from each other.
const RIM: f32 = 0.001;
const RIM_STEP: f32 = 0.02;

struct Bvh<'a> {
    tris: Vec<&'a Tri>,
    /// Box, first triangle or right child, and triangle count, which is zero for inner nodes whose left child follows directly.
    nodes: Vec<(Vec3, Vec3, usize, usize)>,
}

impl<'a> Bvh<'a> {
    fn new(tris: Vec<&'a Tri>) -> Self {
        let mut b = Bvh { tris, nodes: vec![] };
        let n = b.tris.len();
        b.split(0, n);
        b
    }

    fn split(&mut self, from: usize, to: usize) {
        let (lo, hi) = bounds(self.tris[from..to].iter().copied());
        let me = self.nodes.len();
        self.nodes.push((lo, hi, from, to - from));
        if to - from <= LEAF {
            return;
        }
        let axis = (hi - lo).max_position();
        let center = |t: &Tri| t.p[0][axis] + t.p[1][axis] + t.p[2][axis];
        self.tris[from..to].sort_by(|a, b| center(a).total_cmp(&center(b)));
        let mid = (from + to) / 2;
        self.split(from, mid);
        self.nodes[me].2 = self.nodes.len();
        self.nodes[me].3 = 0;
        self.split(mid, to);
    }

    /// Number of closed skins around a point: how often a ray leaves one minus how often it enters one.
    fn skins(&self, from: Vec3, dir: Vec3) -> i32 {
        let inv = dir.recip();
        let (mut stack, mut depth, mut sum) = ([0usize; 64], 1, 0);
        while depth > 0 {
            depth -= 1;
            let i = stack[depth];
            let (lo, hi, first, count) = self.nodes[i];
            let (a, b) = ((lo - from) * inv, (hi - from) * inv);
            if a.min(b).max_element().max(0.0) > a.max(b).min_element() {
                continue;
            }
            if count == 0 {
                stack[depth] = first;
                stack[depth + 1] = i + 1;
                depth += 2;
            } else {
                sum += self.tris[first..first + count].iter().map(|t| crossing(t, from, dir)).sum::<i32>();
            }
        }
        sum
    }
}

/// 1 when the ray leaves through the triangle, -1 when it enters and 0 when it misses.
fn crossing(t: &Tri, from: Vec3, dir: Vec3) -> i32 {
    let (e, f) = (t.p[1] - t.p[0], t.p[2] - t.p[0]);
    let p = dir.cross(f);
    let det = e.dot(p);
    if det.abs() < 1e-14 {
        return 0;
    }
    let s = from - t.p[0];
    let u = s.dot(p) / det;
    let q = s.cross(e);
    let v = dir.dot(q) / det;
    if u < 0.0 || v < 0.0 || u + v > 1.0 || f.dot(q) / det <= 0.0 {
        0
    } else if det < 0.0 {
        1
    } else {
        -1
    }
}

/// Points just inside the corners and edges of a triangle, where a part that is mostly buried sticks out, followed by a grid over the whole triangle.
fn probes(t: &Tri) -> impl Iterator<Item = Vec3> {
    let p = t.p;
    let center = (p[0] + p[1] + p[2]) / 3.0;
    let corners = p.into_iter().flat_map(move |a| [RIM, RIM * 3.0].map(|d| a.lerp(center, (d / a.distance(center)).min(0.5))));
    let longest = (0..3).map(|i| p[i].distance(p[(i + 1) % 3])).fold(0.0, f32::max);
    let rim = (0..3).flat_map(move |i| {
        let (a, b, c) = (p[i], p[(i + 1) % 3], p[(i + 2) % 3]);
        let length = a.distance(b);
        let count = ((length / RIM_STEP).ceil() as usize).clamp(3, 1000);
        let height = (b - a).cross(c - a).length() / length;
        let inset = (RIM / height).min(0.3);
        (0..count).map(move |k| a.lerp(b, (k as f32 + 0.5) / count as f32).lerp(c, inset))
    });
    let steps = ((longest / RIM_STEP).ceil() as usize).clamp(3, 64);
    let grid = (0..steps).flat_map(move |i| {
        (0..steps - i).map(move |j| {
            let k = 1.0 / steps as f32;
            p[0] + (p[1] - p[0]) * (i as f32 + 0.33) * k + (p[2] - p[0]) * (j as f32 + 0.33) * k
        })
    });
    corners.chain(rim).chain(grid)
}

/// Tells for every triangle whether some probe on it lies outside all solids.
fn exposed(tris: &[Tri], solids: &[Tri]) -> Vec<bool> {
    if solids.is_empty() {
        return vec![true; tris.len()];
    }
    let bvh = Bvh::new(solids.iter().collect());
    // A ray that grazes an edge can miscount, so a point counts as buried only when three directions agree.
    let dirs = [Vec3::new(0.531, 0.767, 0.359), Vec3::new(-0.823, 0.217, -0.525), Vec3::new(0.293, -0.641, 0.709)].map(Vec3::normalize);
    let check = |t: &Tri| {
        let lift = t.cross().normalize() * LIFT;
        probes(t).any(|p| dirs.iter().any(|d| bvh.skins(p + lift, *d) < 1))
    };
    let size = tris.len().div_ceil(std::thread::available_parallelism().map_or(1, |n| n.get()) * 4).max(1);
    std::thread::scope(|s| {
        let jobs: Vec<_> = tris.chunks(size).map(|part| s.spawn(move || part.iter().map(check).collect::<Vec<_>>())).collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
    })
}

/// Visits every node with the number of the body it belongs to; hinges and separate groups start a new one.
fn bodies(nodes: &mut [Node], own: usize, count: &mut usize, f: &mut impl FnMut(&mut Node, usize)) {
    for n in nodes {
        let body = if n.is_body() {
            *count += 1;
            *count
        } else {
            own
        };
        f(n, body);
        bodies(&mut n.children, body, count, f);
    }
}

fn prune(nodes: &mut Vec<Node>) {
    nodes.iter_mut().for_each(|n| prune(&mut n.children));
    nodes.retain(|n| !n.ghost && (!n.tris.is_empty() || !n.children.is_empty()));
}

/// Drops buried triangles, then ghosts and nodes left empty, and returns the number of triangles.
pub fn remove(nodes: &mut Vec<Node>) -> usize {
    let (mut skins, mut solids): (Vec<Vec<Tri>>, Vec<Vec<Tri>>) = (vec![], vec![]);
    bodies(nodes, 0, &mut 0, &mut |n, body| {
        let count = skins.len().max(body + 1);
        skins.resize_with(count, Vec::new);
        solids.resize_with(count, Vec::new);
        if !n.ghost {
            skins[body].extend(n.tris.iter().cloned());
        }
        if n.tris.iter().all(|t| t.c.a >= 1.0) && n.open_edges() == 0 {
            solids[body].extend(n.tris.iter().cloned());
        }
    });
    let mut keep: Vec<_> = skins.iter().zip(&solids).map(|(s, o)| exposed(s, o).into_iter()).collect();
    let mut removed = 0;
    bodies(nodes, 0, &mut 0, &mut |n, body| {
        if n.ghost {
            return;
        }
        n.tris.retain(|_| {
            let exposed = keep[body].next().unwrap();
            removed += !exposed as usize;
            exposed
        })
    });
    prune(nodes);
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{Color, Hinge};

    const GREY: Color = Color { rgb: [0.5; 3], a: 1.0 };

    fn slab(name: &str, half: Vec3, y: f32, c: Color) -> Node {
        let quad = |h: f32| [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, z)| Vec3::new(x * half.x, y + h * half.y, z * half.z)).to_vec();
        let mut n = Node::new(name);
        n.skin(&[quad(-1.0), quad(1.0)], c, c, c);
        n
    }

    fn cube(name: &str, half: f32) -> Node {
        slab(name, Vec3::splat(half), 0.0, GREY)
    }

    #[test]
    fn buried_parts_disappear() {
        let mut nodes = vec![cube("outer", 1.0), cube("inner", 0.5)];
        assert_eq!(remove(&mut nodes), 12);
        assert_eq!(nodes.len(), 1);
    }

    #[test]
    fn ghosts_bury_without_being_shown() {
        let mut nodes = vec![Node { ghost: true, ..cube("ghost", 1.0) }, cube("inner", 0.5), cube("outer", 2.0)];
        nodes[2].tris.pop();
        assert_eq!(remove(&mut nodes), 12);
        assert_eq!(nodes.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(), ["outer"]);
    }

    #[test]
    fn sides_that_barely_stick_out_stay() {
        // A strap that is sunk into a box and rises 4 mm above it, so that only its bottom is buried entirely.
        let mut nodes = vec![cube("box", 1.0), slab("strap", Vec3::new(0.1, 0.252, 0.9), 0.752, GREY)];
        assert_eq!(remove(&mut nodes), 2);
    }

    #[test]
    fn faces_across_a_narrow_gap_stay() {
        // Two slabs 2 mm apart hide their inner faces from almost every direction.
        let half = Vec3::new(1.0, 0.1, 1.0);
        let mut nodes = vec![slab("low", half, 0.0, GREY), slab("high", half, 0.202, GREY)];
        assert_eq!(remove(&mut nodes), 0);
    }

    #[test]
    fn glass_and_open_skins_bury_nothing() {
        let mut open = cube("open", 1.0);
        open.tris.pop();
        for shell in [slab("glass", Vec3::ONE, 0.0, Color { a: 0.4, ..GREY }), open] {
            assert_eq!(remove(&mut vec![shell, cube("inner", 0.5)]), 0);
        }
    }

    #[test]
    fn parts_behind_a_hinge_or_a_separate_part_stay() {
        let mut door = cube("door", 1.0);
        door.hinge = Some(Hinge { at: Vec3::ONE, axis: Vec3::Y, range: (0.0, 90.0) });
        let mut store = cube("store", 1.0);
        store.separate = true;
        for cover in [door, store] {
            let mut nodes = vec![cover, cube("inner", 0.5)];
            assert_eq!(remove(&mut nodes), 0);
            assert_eq!(nodes.len(), 2);
        }
    }
}
