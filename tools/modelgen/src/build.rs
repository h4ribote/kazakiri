//! Turns a model description into mesh nodes.

use crate::font::glyph;
use crate::mesh::{Color, Hinge, Node, lift};
use crate::paint::{Stencil, paint};
use crate::spec::{Axis, Carrier, Model, P3, Paint, Part, Section, Station};
use anyhow::{Context, Result, bail};
use glam::{EulerRot, Mat4, Quat, Vec2, Vec3};
use std::f32::consts::TAU;

fn v3(t: P3) -> Vec3 {
    Vec3::new(t.0, t.1, t.2)
}

const MIRROR: Mat4 = Mat4::from_cols_array(&[-1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);

/// What a builder makes of a list of parts.
#[derive(Clone, Copy, PartialEq)]
pub enum Detail {
    Near,
    /// All parts for a level of detail, in which the color `near` is known.
    Far(usize),
    /// Only what buildings among the parts show at a level of detail.
    Derived(usize),
}

pub struct Builder<'a> {
    pub model: &'a Model,
    pub detail: Detail,
}

fn mirrored(nodes: Vec<Node>, mirror: bool) -> Vec<Node> {
    if !mirror {
        return nodes;
    }
    let mut out = vec![];
    for mut right in nodes {
        let mut left = right.clone();
        left.transform(&MIRROR);
        left.suffix("_l");
        right.suffix("_r");
        out.extend([left, right]);
    }
    out
}

fn ring(s: &Section, sides: usize) -> Vec<Vec3> {
    let place = |x: f32, y: f32| Vec3::new(s.x + x, s.y + y, s.z + s.rake * y + s.curve * y * y + s.skew * x);
    if !s.pts.is_empty() {
        return s.pts.iter().map(|p| place(p.0, p.1)).collect();
    }
    let (w, t, b) = s.r.map_or((s.w, s.t, s.b), |r| (r, r, r));
    (0..sides)
        .map(|k| {
            let (sin, cos) = (k as f32 / sides as f32 * TAU).sin_cos();
            let e = if sin < 0.0 { s.eb.unwrap_or(s.e) } else { s.e };
            let pow = |v: f32| if v.abs() < 1e-5 { 0.0 } else { v.signum() * v.abs().powf(2.0 / e) };
            place(pow(cos) * w, pow(sin) * if sin >= 0.0 { t } else { b })
        })
        .collect()
}

/// Upper half of a section joined to an inner copy of itself.
fn shell_ring(s: &Section, sides: usize, wall: f32) -> Vec<Vec3> {
    let (w, t) = s.r.map_or((s.w, s.t), |r| (r, r));
    let inner = Section { w: (w - wall).max(0.002), t: (t - wall).max(0.001), r: None, ..s.clone() };
    let half = sides / 2 + 1;
    ring(s, sides).into_iter().take(half).chain(ring(&inner, sides).into_iter().take(half).rev()).collect()
}

/// Moves every edge of a simple outline outward by `d`.
pub fn inflate(outline: &[Vec2], d: f32) -> Vec<Vec2> {
    let n = outline.len();
    let turn = (0..n).map(|i| outline[i].perp_dot(outline[(i + 1) % n])).sum::<f32>().signum();
    let normal = |i: usize| {
        let e = (outline[(i + 1) % n] - outline[i % n]).normalize();
        Vec2::new(e.y, -e.x) * turn
    };
    (0..n)
        .map(|i| {
            let (a, b) = (normal(i + n - 1), normal(i));
            outline[i] + (a + b) * d / (1.0 + a.dot(b)).max(0.2)
        })
        .collect()
}

/// One rectangle per polyline segment, lengthened so that corners close.
fn strokes(line: &[Vec2], width: f32) -> Vec<Vec<Vec2>> {
    line.windows(2)
        .map(|s| {
            let along = (s[1] - s[0]).normalize_or_zero() * width / 2.0;
            let (a, b, side) = (s[0] - along, s[1] + along, along.perp());
            vec![a - side, b - side, b + side, a + side]
        })
        .collect()
}

/// Convex outlines that together form the shape of a paint.
fn shapes(p: &Paint) -> Result<Vec<Vec<Vec2>>> {
    let points = |l: &[(f32, f32)]| -> Vec<Vec2> { l.iter().map(|q| Vec2::new(q.0, q.1)).collect() };
    match (&p.outline[..], p.disc, &p.line[..], &p.text) {
        (o, None, [], None) if o.len() > 2 => Ok(vec![points(o)]),
        ([], Some((a, b, r, n)), [], None) if n > 2 => Ok(vec![(0..n).map(|k| Vec2::new(a, b) + Vec2::from_angle(k as f32 / n as f32 * TAU) * r).collect()]),
        ([], None, l, None) if l.len() > 1 => Ok(strokes(&points(l), p.width)),
        ([], None, [], Some(t)) => {
            let mut out = vec![];
            for (i, c) in t.s.chars().enumerate() {
                for s in glyph(c).with_context(|| format!("the stroke font has no character \"{c}\""))? {
                    let place = |q: &(f32, f32)| {
                        let a = (q.0 + i as f32 * 0.9) * t.size;
                        Vec2::new(t.at.0 + if t.flip { -a } else { a }, t.at.1 + q.1 * t.size)
                    };
                    out.extend(strokes(&s.iter().map(place).collect::<Vec<_>>(), p.width));
                }
            }
            Ok(out)
        }
        _ => bail!("give exactly one of outline (three points or more), disc, line (two points or more) and text"),
    }
}

/// Tells whether a node name starts with one of the prefixes; an empty list accepts every node.
fn matches(on: &[String], name: &str) -> bool {
    on.is_empty() || on.iter().any(|o| name.starts_with(o.as_str()))
}

/// Catmull-Rom curve through the points.
fn curve(p: &[Vec3], subdiv: usize, closed: bool) -> Vec<Vec3> {
    if subdiv < 2 {
        return p.to_vec();
    }
    let n = p.len() as isize;
    let get = |i: isize| if closed { p[i.rem_euclid(n) as usize] } else { p[i.clamp(0, n - 1) as usize] };
    let mut out = vec![];
    for i in 0..if closed { n } else { n - 1 } {
        let (a, b, c, d) = (get(i - 1), get(i), get(i + 1), get(i + 2));
        for j in 0..subdiv {
            let t = j as f32 / subdiv as f32;
            out.push(0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - a - 3.0 * c + d) * t * t * t));
        }
    }
    if !closed {
        out.push(get(n - 1));
    }
    out
}

/// Rings around a path that turn with it without twisting and widen at corners to keep the bar thickness.
/// The first side faces `head`, or half a side away from the horizontal without it.
fn sweep(p: &[Vec3], r: f32, sides: usize, closed: bool, head: Option<Vec3>) -> Vec<Vec<Vec3>> {
    let n = p.len();
    let step = |i: usize| (p[(i + 1) % n] - p[i % n]).normalize();
    let dirs: Vec<(Vec3, Vec3)> = (0..n)
        .map(|i| match (closed, i) {
            (false, 0) => (step(0), step(0)),
            (false, i) if i == n - 1 => (step(n - 2), step(n - 2)),
            _ => (step(i + n - 1), step(i)),
        })
        .collect();
    let first = dirs[0].0;
    let half = TAU / sides as f32 / 2.0;
    let mut u = match head {
        Some(h) => Quat::from_axis_angle(first, -half) * h.reject_from(first).normalize(),
        None if first.y.abs() < 0.9 => first.cross(Vec3::Y).normalize(),
        None => first.any_orthonormal_vector(),
    };
    let mut rings = vec![];
    for (i, (before, after)) in dirs.iter().enumerate() {
        let plane = (*before + *after).normalize();
        if i > 0 {
            u = (Quat::from_rotation_arc(dirs[i - 1].1, *before) * u).normalize();
        }
        let v = before.cross(u);
        rings.push(
            (0..sides)
                .map(|k| {
                    let (s, c) = (k as f32 / sides as f32 * TAU + half).sin_cos();
                    let o = (u * c + v * s) * r;
                    p[i] + o - *before * (o.dot(plane) / before.dot(plane).max(0.3))
                })
                .collect(),
        );
        u = (Quat::from_rotation_arc(*before, *after) * u).normalize();
    }
    rings
}

/// Adds a straight bar.
fn strut(node: &mut Node, a: Vec3, b: Vec3, r: f32, sides: usize, c: Color) {
    let head = (b - a).normalize().any_orthogonal_vector();
    node.skin(&sweep(&[a, b], r, sides, false, Some(head)), c, c, c);
}

/// Closed polyline in (z, y) that wraps every circle on its outer side.
fn belt(name: &str, around: &[Carrier]) -> Result<Vec<Vec2>> {
    let n = around.len();
    let center = |i: usize| Vec2::new(around[i % n].z, around[i % n].y);
    let normal = |i: usize| {
        let d = center(i + 1) - center(i);
        d.to_angle() - ((around[i % n].r - around[(i + 1) % n].r) / d.length()).acos()
    };
    let mut path = vec![];
    for i in 0..n {
        let (start, end) = (normal(i + n - 1), normal(i));
        let mut turn = (end - start).rem_euclid(TAU);
        if turn > TAU - 0.002 {
            turn = 0.0;
        }
        if turn > TAU * 0.8 {
            bail!("{name}: circle {i} lies inside the loop and does not touch it");
        }
        let pieces = (turn / 0.06).ceil().max(1.0) as usize;
        path.extend((0..=pieces).map(|k| center(i) + Vec2::from_angle(start + turn * k as f32 / pieces as f32) * around[i].r));
        if around[i].sag > 0.0 {
            let (a, b) = (path[path.len() - 1], center(i + 1) + Vec2::from_angle(end) * around[(i + 1) % n].r);
            path.extend((1..12).map(|k| k as f32 / 12.0).map(|t| a.lerp(b, t) - Vec2::Y * 4.0 * around[i].sag * t * (1.0 - t)));
        }
    }
    path.push(path[0]);
    Ok(path)
}

/// Inserts rings with a monotone cubic, so that the skin never bulges past its sections.
fn subdivide(rings: Vec<Vec<Vec3>>, z: &[f32], subdiv: usize) -> Vec<Vec<Vec3>> {
    if subdiv < 2 {
        return rings;
    }
    let (n, m) = (rings.len(), rings[0].len());
    let step = |i: usize| z[i + 1] - z[i];
    let slope = |i: usize, k: usize| if step(i).abs() < 1e-5 { Vec3::ZERO } else { (rings[i + 1][k] - rings[i][k]) / step(i) };
    let tangent = |i: usize, k: usize| -> Vec3 {
        if i == 0 {
            return slope(0, k);
        }
        if i == n - 1 {
            return slope(n - 2, k);
        }
        let (a, b) = (slope(i - 1, k), slope(i, k));
        let mean = |a: f32, b: f32| if a * b <= 0.0 { 0.0 } else { 2.0 * a * b / (a + b) };
        Vec3::new(mean(a.x, b.x), mean(a.y, b.y), mean(a.z, b.z))
    };
    let mut out = vec![];
    for i in 0..n - 1 {
        out.push(rings[i].clone());
        if step(i).abs() < 1e-5 {
            continue;
        }
        for j in 1..subdiv {
            let t = j as f32 / subdiv as f32;
            let (t2, t3) = (t * t, t * t * t);
            out.push(
                (0..m)
                    .map(|k| {
                        rings[i][k] * (2.0 * t3 - 3.0 * t2 + 1.0)
                            + tangent(i, k) * step(i) * (t3 - 2.0 * t2 + t)
                            + rings[i + 1][k] * (3.0 * t2 - 2.0 * t3)
                            + tangent(i + 1, k) * step(i) * (t3 - t2)
                    })
                    .collect(),
            );
        }
    }
    out.push(rings[n - 1].clone());
    out
}

fn station_at(stations: &[Station], cum: &[f32], f: f32) -> Station {
    let target = f * cum[cum.len() - 1];
    let i = (1..cum.len() - 1).find(|&i| cum[i] >= target).unwrap_or(cum.len() - 1);
    let k = ((target - cum[i - 1]) / (cum[i] - cum[i - 1])).clamp(0.0, 1.0);
    let (a, b) = (stations[i - 1], stations[i]);
    let p = v3(a.at).lerp(v3(b.at), k);
    Station { at: (p.x, p.y, p.z), chord: a.chord + (b.chord - a.chord) * k, t: a.t + (b.t - a.t) * k }
}

impl Builder<'_> {
    pub fn color(&self, name: &str) -> Result<Color> {
        if self.detail != Detail::Near && name == "near" {
            return Ok(Color::NEAR);
        }
        let c = self.model.palette.get(name).with_context(|| format!("unknown color {name}"))?;
        let a = self.model.alpha.get(name).copied().unwrap_or(1.0);
        Ok(Color { rgb: [c.0, c.1, c.2].map(|v| (v as f32 / 255.0).powf(2.2)), a })
    }

    pub fn color_or(&self, name: &Option<String>, base: Color) -> Result<Color> {
        name.as_ref().map_or(Ok(base), |n| self.color(n))
    }

    pub fn parts(&mut self, parts: &[Part]) -> Result<Vec<Node>> {
        let mut out = vec![];
        for p in parts {
            out.extend(self.part(p)?);
        }
        Ok(out)
    }

    fn part(&mut self, part: &Part) -> Result<Vec<Node>> {
        if matches!(self.detail, Detail::Derived(_)) && !matches!(part, Part::Group { .. } | Part::Building(_)) {
            return Ok(vec![]);
        }
        match part {
            Part::Group { name, parts, prefab, hinge, separate, offset, rot, scale, repeat, radial, mirror } => {
                let mut nodes = self.parts(parts)?;
                if let Some(p) = prefab {
                    let model = self.model;
                    nodes.extend(self.parts(model.prefabs.get(p).with_context(|| format!("unknown prefab {p}"))?)?);
                }
                if let Some(h) = hinge {
                    let hinge = Some(Hinge { at: v3(h.at), axis: v3(h.axis).normalize(), range: h.range });
                    nodes = vec![Node { name: name.clone(), hinge, separate: *separate, children: nodes, ..Default::default() }];
                } else if !name.is_empty() {
                    nodes.iter_mut().for_each(|n| n.walk_mut(&mut |n| n.name = format!("{name}.{}", n.name)));
                    if *separate {
                        nodes = vec![Node { name: name.clone(), separate: true, children: nodes, ..Default::default() }];
                    }
                } else if *separate {
                    bail!("a separate group needs a name");
                }
                let q = Quat::from_euler(EulerRot::ZYX, rot.2.to_radians(), rot.1.to_radians(), rot.0.to_radians());
                let m = Mat4::from_scale_rotation_translation(Vec3::splat(*scale), q, v3(*offset));
                nodes.iter_mut().for_each(|n| n.transform(&m));
                let copies: Vec<Mat4> = match (repeat, radial) {
                    (Some(_), Some(_)) => bail!("{name}: use either repeat or radial"),
                    (Some((n, step)), _) => (0..*n).map(|i| Mat4::from_translation(v3(*step) * i as f32)).collect(),
                    (_, Some((n, axis))) => {
                        let axis = match axis {
                            Axis::X => Vec3::X,
                            Axis::Y => Vec3::Y,
                            Axis::Z => Vec3::Z,
                        };
                        (0..*n).map(|i| Mat4::from_axis_angle(axis, TAU * i as f32 / *n as f32)).collect()
                    }
                    _ => return Ok(mirrored(nodes, *mirror)),
                };
                let mut out = vec![];
                for (i, m) in copies.iter().enumerate() {
                    for mut n in nodes.iter().cloned() {
                        n.transform(m);
                        n.suffix(&format!("_{i}"));
                        out.push(n);
                    }
                }
                Ok(mirrored(out, *mirror))
            }
            Part::Loft { name, color, belly, front, back, sides, subdiv, smooth, shell, bands, mirror, sections } => {
                if sections.len() < 2 {
                    bail!("{name}: a loft needs two sections");
                }
                let base = self.color(color)?;
                let rings: Vec<_> = sections.iter().map(|s| shell.map_or_else(|| ring(s, *sides), |wall| shell_ring(s, *sides, wall))).collect();
                if rings.iter().any(|r| r.len() != rings[0].len()) {
                    bail!("{name}: sections have different point counts");
                }
                let z: Vec<f32> = sections.iter().map(|s| s.z).collect();
                // Nominal z and gap color of every ring, following the same pattern as `subdivide`.
                let (mut at, mut gaps) = (vec![], vec![]);
                for (i, s) in sections.iter().enumerate() {
                    let step = z.get(i + 1).map_or(0.0, |next| next - z[i]);
                    let count = if step.abs() < 1e-5 { 1 } else { (*subdiv).max(1) };
                    for j in 0..count {
                        at.push(z[i] + step * j as f32 / count as f32);
                        gaps.push(self.color_or(&s.color, base)?);
                    }
                }
                let mut rings = subdivide(rings, &z, *subdiv);
                for (from, to, color) in bands {
                    let gap = (0..at.len() - 1).find(|&i| at[i].min(at[i + 1]) <= from.min(*to) && at[i].max(at[i + 1]) >= from.max(*to));
                    let i = gap.with_context(|| format!("{name}: the band at {from} must lie within one gap between rings"))?;
                    let ends = if at[i] < at[i + 1] { [from.min(*to), from.max(*to)] } else { [from.max(*to), from.min(*to)] };
                    let (a, b, z0, z1, plain) = (rings[i].clone(), rings[i + 1].clone(), at[i], at[i + 1], gaps[i]);
                    for (j, end) in ends.into_iter().enumerate() {
                        let k = (end - z0) / (z1 - z0);
                        rings.insert(i + 1 + j, a.iter().zip(&b).map(|(p, q)| p.lerp(*q, k)).collect());
                        at.insert(i + 1 + j, end);
                        gaps.insert(i + 1 + j, plain);
                    }
                    gaps[i + 1] = self.color(color)?;
                }
                let mut node = Node::new(name);
                node.banded(&rings, &gaps, self.color_or(front, base)?, self.color_or(back, base)?);
                if let Some(b) = belly {
                    node.paint_belly(base, self.color(b)?);
                }
                node.smooth(*smooth);
                Ok(mirrored(vec![node], *mirror))
            }
            Part::Block { name, color, mirror, at, size, top, shift } => {
                let (o, s, c) = (v3(*at), v3(*size) / 2.0, self.color(color)?);
                let quad = |y: f32, kx: f32, kz: f32, dz: f32| -> Vec<Vec3> {
                    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].iter().map(|(x, z)| o + Vec3::new(x * s.x * kx, y, z * s.z * kz + dz)).collect()
                };
                let mut node = Node::new(name);
                node.skin(&[quad(-s.y, 1.0, 1.0, 0.0), quad(s.y, top.0, top.1, *shift)], c, c, c);
                Ok(mirrored(vec![node], *mirror))
            }
            Part::Tube { name, color, ends, mirror, sides, smooth, from, to, r } => {
                let (a, b, c) = (v3(*from), v3(*to), self.color(color)?);
                let q = Quat::from_rotation_arc(Vec3::Z, (b - a).normalize());
                let circle = |o: Vec3, r: f32| -> Vec<Vec3> {
                    (0..*sides)
                        .map(|k| {
                            let (s, c) = ((k as f32 + 0.5) / *sides as f32 * TAU).sin_cos();
                            o + q * Vec3::new(c * r, s * r, 0.0)
                        })
                        .collect()
                };
                let e = self.color_or(ends, c)?;
                let mut node = Node::new(name);
                node.skin(&[circle(a, r.0), circle(b, r.1)], c, e, e);
                node.smooth(*smooth);
                Ok(mirrored(vec![node], *mirror))
            }
            Part::Extrude { name, color, ends, mirror, axis, outline, from, to, taper, hollow } => {
                let c = self.color(color)?;
                let outline: Vec<Vec2> = outline.iter().map(|p| Vec2::new(p.0, p.1)).collect();
                let mid = outline.iter().sum::<Vec2>() / outline.len() as f32;
                let level = |o: &[Vec2], h: f32, k: f32| -> Vec<Vec3> { o.iter().map(|p| mid + (*p - mid) * k).map(|p| lift(*axis, p.x, p.y, h)).collect() };
                let e = self.color_or(ends, c)?;
                let mut node = Node::new(name);
                if let Some(wall) = hollow {
                    let outer = inflate(&outline, *wall);
                    let back = to + wall * (to - from).signum();
                    node.skin(&[level(&outline, *to, *taper), level(&outline, *from, 1.0), level(&outer, *from, 1.0), level(&outer, back, *taper)], c, e, c);
                } else {
                    node.skin(&[level(&outline, *from, 1.0), level(&outline, *to, *taper)], c, e, e);
                }
                Ok(mirrored(vec![node], *mirror))
            }
            Part::Hull { name, color, belly, mirror, sym, points } => {
                let c = self.color(color)?;
                let mut all: Vec<Vec3> = points.iter().map(|p| v3(*p)).collect();
                if *sym {
                    all.extend(points.iter().filter(|p| p.0.abs() > 1e-5).map(|p| Vec3::new(-p.0, p.1, p.2)));
                }
                let mut node = Node::new(name);
                node.hull(&all, c);
                if let Some(b) = belly {
                    node.paint_belly(c, self.color(b)?);
                }
                Ok(mirrored(vec![node], *mirror))
            }
            Part::Pipe { name, color, mirror, sides, smooth, r, closed, subdiv, path } => {
                if path.len() < 2 + *closed as usize {
                    bail!("{name}: a pipe needs two points, or three when it is closed");
                }
                let points: Vec<Vec3> = path.iter().map(|p| v3(*p)).collect();
                let c = self.color(color)?;
                let mut node = Node::new(name);
                let rings = sweep(&curve(&points, *subdiv, *closed), *r, *sides, *closed, None);
                if *closed { node.torus(&rings, c) } else { node.skin(&rings, c, c, c) }
                node.smooth(*smooth);
                Ok(mirrored(vec![node], *mirror))
            }
            Part::Rail { name, color, mirror, path, up, rails, spacing, r, sides } => {
                if path.len() < 2 {
                    bail!("{name}: a rail needs two points");
                }
                let (c, up, path) = (self.color(color)?, v3(*up), path.iter().map(|p| v3(*p)).collect::<Vec<_>>());
                let mut node = Node::new(name);
                for f in rails {
                    let bar: Vec<Vec3> = path.iter().map(|p| *p + up * *f).collect();
                    node.skin(&sweep(&bar, r.1, *sides, false, Some(up)), c, c, c);
                }
                if *spacing > 0.0 {
                    let mut feet = vec![path[0]];
                    for w in path.windows(2) {
                        let n = (w[0].distance(w[1]) / spacing - 1e-3).ceil().max(1.0) as usize;
                        feet.extend((1..=n).map(|i| w[0].lerp(w[1], i as f32 / n as f32)));
                    }
                    feet.iter().for_each(|p| strut(&mut node, *p, *p + up, r.0, *sides, c));
                }
                Ok(mirrored(vec![node], *mirror))
            }
            Part::Truss { name, color, mirror, from, to, w, bays, r, cross } => {
                let (a, b, c) = (v3(*from), v3(*to), self.color(color)?);
                let q = Quat::from_rotation_arc(Vec3::Y, (b - a).normalize());
                // Bay heights shrink with the width so that every bay keeps the same proportions.
                let ratio = ((w.1.0 + w.1.1) / (w.0.0 + w.0.1)).powf(1.0 / *bays as f32);
                let sum = |n: usize| (0..n).map(|i| ratio.powi(i as i32)).sum::<f32>();
                let corner = |bay: usize, k: usize| {
                    let t = sum(bay) / sum(*bays);
                    let (x, z) = (w.0.0 + (w.1.0 - w.0.0) * t, w.0.1 + (w.1.1 - w.0.1) * t);
                    let (sx, sz) = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)][k % 4];
                    a.lerp(b, t) + q * Vec3::new(x * sx, 0.0, z * sz)
                };
                let mut node = Node::new(name);
                for k in 0..4 {
                    strut(&mut node, corner(0, k), corner(*bays, k), r.0, 4, c);
                    for bay in 0..*bays {
                        strut(&mut node, corner(bay + 1, k), corner(bay + 1, k + 1), r.1, 3, c);
                        if *cross || (bay + k) % 2 == 0 {
                            strut(&mut node, corner(bay, k), corner(bay + 1, k + 1), r.1, 3, c);
                        }
                        if *cross || (bay + k) % 2 == 1 {
                            strut(&mut node, corner(bay, k + 1), corner(bay + 1, k), r.1, 3, c);
                        }
                    }
                }
                Ok(mirrored(vec![node], *mirror))
            }
            Part::Track { name, link, pitch, count, x, phase, phases, around, mirror } => {
                let path = belt(name, around)?;
                let mut cum = vec![0.0f32];
                for w in path.windows(2) {
                    cum.push(cum[cum.len() - 1] + w[0].distance(w[1]));
                }
                let total = cum[cum.len() - 1];
                let step = total / *count as f32;
                let at = |s: f32| -> Vec2 {
                    let s = s.rem_euclid(total);
                    let i = cum.partition_point(|c| *c <= s).clamp(1, cum.len() - 1);
                    path[i - 1].lerp(path[i], ((s - cum[i - 1]) / (cum[i] - cum[i - 1]).max(1e-6)).clamp(0.0, 1.0))
                };
                let model = self.model;
                let shape = self.parts(model.prefabs.get(link).with_context(|| format!("unknown prefab {link}"))?)?;
                // The loop is laid in the direction in which the links move during forward travel.
                let belt = |phase: f32| {
                    let mut node = Node::new(name);
                    for i in 0..*count {
                        let (a, b) = (at((i as f32 + phase) * step), at((i as f32 + 1.0 + phase) * step));
                        let (mid, dir) = ((a + b) / 2.0, (b - a).normalize());
                        let (forward, out) = (Vec3::new(0.0, dir.y, dir.x), Vec3::new(0.0, -dir.x, dir.y));
                        let m = Mat4::from_cols(out.cross(forward).extend(0.0), out.extend(0.0), (forward * step / *pitch).extend(0.0), Vec3::new(*x, mid.y, mid.x).extend(1.0));
                        for mut n in shape.iter().cloned() {
                            n.transform(&m);
                            n.tris.iter_mut().for_each(|t| t.n = [t.cross().normalize(); 3]);
                            node.tris.extend(n.tris);
                        }
                    }
                    node
                };
                let nodes = match *phases {
                    0 => bail!("{name}: a track needs at least one phase"),
                    1 => vec![belt(*phase)],
                    n => (0..n).map(|k| Node { name: format!("{name}_{k}"), separate: true, alternate: k > 0, ..belt(phase + k as f32 / n as f32) }).collect(),
                };
                let start = path[0] - Vec2::new(around[0].z, around[0].y);
                println!("  {name}: loop={total:.3} link={step:.4} first joint at {:.2} degrees on the first circle", start.to_angle().to_degrees() + phase * step / around[0].r * 180.0 / std::f32::consts::PI);
                Ok(mirrored(nodes, *mirror))
            }
            Part::Wing { .. } => self.wing(part),
            Part::Building(spec) => self.building(spec),
            Part::Model { model, at, heading, level, palette } => {
                let placed = &self.model.models[&crate::spec::placed(model, palette)];
                let mut near = Node::merged(model, &Builder { model: placed, detail: Detail::Near }.whole()?);
                if *level > 0 {
                    let mut tris = vec![];
                    near.posed(&|_, _| 0.0, Mat4::IDENTITY, &mut tris);
                    near = crate::levels::build(placed, &tris)?.into_iter().nth(level - 1).with_context(|| format!("{model} has no level {level}"))?;
                }
                // Its own checks have passed or failed before, and its skin is open where hidden faces were left out.
                near.walk_mut(&mut |n| n.sheet = true);
                near.transform(&Mat4::from_rotation_translation(Quat::from_rotation_y(-heading.to_radians()), v3(*at)));
                Ok(vec![near])
            }
        }
    }

    /// Painted nodes of the whole model without hidden faces.
    fn whole(&mut self) -> Result<Vec<Node>> {
        let mut nodes = self.parts(&self.model.parts)?;
        self.paint(&mut nodes)?;
        crate::hidden::remove(&mut nodes);
        if self.model.grounded {
            nodes.iter_mut().for_each(Node::open_ground);
        }
        Ok(nodes)
    }

    fn wing(&mut self, part: &Part) -> Result<Vec<Node>> {
        let Part::Wing { name, color, belly, round, smooth, mirror, lift, pivot, stations, controls } = part else { unreachable!() };
        let base = self.color(color)?;
        let mut cum = vec![0.0f32];
        for w in stations.windows(2) {
            cum.push(cum[cum.len() - 1] + (v3(w[1].at) - v3(w[0].at)).truncate().length());
        }
        let total = cum[cum.len() - 1];
        if total < 1e-4 {
            bail!("{name}: stations must be spread across X or Y");
        }
        let (first, last) = (v3(stations[0].at), v3(stations[stations.len() - 1].at));
        let up = Vec3::Z.cross((last - first).with_z(0.0)).normalize();
        let mut cuts: Vec<f32> = cum.iter().map(|c| c / total).collect();
        for c in controls {
            if c.hinge < 0.7 {
                bail!("{name}/{}: hinge must be at or behind 0.7 chord", c.name);
            }
            cuts.extend([c.span.0, c.span.1]);
        }
        cuts.sort_by(f32::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
        let owner = |a: f32, b: f32| controls.iter().position(|c| (a + b) / 2.0 > c.span.0 && (a + b) / 2.0 < c.span.1);
        let at = |s: &Station, chord: f32, h: f32| v3(s.at) + Vec3::Z * s.chord * chord + up * s.t * 0.5 * h;
        let profile: &[(f32, f32)] = if *round { &[(0.015, 0.34), (0.08, 0.72), (0.28, 1.0), (0.5, 0.9), (0.7, 0.62)] } else { &[(0.25, 1.0), (0.7, 0.8)] };
        let tail = profile[profile.len() - 1].1;
        let mut wing = Node::new(name);
        let mut i = 0;
        while i + 1 < cuts.len() {
            let who = owner(cuts[i], cuts[i + 1]);
            let mut j = i + 1;
            while j + 1 < cuts.len() && owner(cuts[j], cuts[j + 1]) == who {
                j += 1;
            }
            let sts: Vec<_> = cuts[i..=j].iter().map(|f| station_at(stations, &cum, *f)).collect();
            let section = |s: &Station| -> Vec<Vec3> {
                let mut r = vec![at(s, 0.0, 0.0)];
                r.extend(profile.iter().map(|(c, h)| at(s, *c, *h)));
                match who {
                    Some(k) if controls[k].hinge > 0.7001 => {
                        let h = controls[k].hinge;
                        let th = tail * (1.0 - h) / 0.3;
                        r.extend([at(s, h, th), at(s, h, -th)]);
                    }
                    Some(_) => {}
                    None => r.push(at(s, 1.0, 0.0)),
                }
                r.extend(profile.iter().rev().map(|(c, h)| at(s, *c, -*h)));
                r
            };
            wing.skin(&sts.iter().map(section).collect::<Vec<_>>(), base, base, base);
            if let Some(k) = who {
                let c = &controls[k];
                let th = tail * (1.0 - c.hinge) / 0.3;
                let mut node = Node::new(&c.name);
                node.skin(&sts.iter().map(|s| vec![at(s, c.hinge, th), at(s, 1.0, 0.0), at(s, c.hinge, -th)]).collect::<Vec<_>>(), base, base, base);
                let (a, b) = (at(&sts[0], c.hinge, 0.0), at(&sts[sts.len() - 1], c.hinge, 0.0));
                node.hinge = Some(Hinge { at: a, axis: (b - a).normalize(), range: c.range });
                wing.children.push(node);
            }
            i = j;
        }
        if let Some(p) = pivot {
            wing.hinge = Some(Hinge { at: at(&stations[0], *p, 0.0), axis: (last - first).with_z(0.0).normalize(), range: (-25.0, 25.0) });
        }
        if *lift {
            wing.planform = stations.windows(2).map(|w| [at(&w[0], 0.0, 0.0), at(&w[1], 0.0, 0.0), at(&w[1], 1.0, 0.0), at(&w[0], 1.0, 0.0)]).collect();
        }
        let belly = belly.as_ref().map(|b| self.color(b)).transpose()?;
        wing.walk_mut(&mut |n| {
            if let Some(b) = belly {
                n.paint_belly(base, b);
            }
            n.smooth(*smooth);
        });
        Ok(mirrored(vec![wing], *mirror))
    }

    /// Paints in list order, so later entries cover earlier ones, and returns the problems found in the painted skin.
    pub fn paint(&self, nodes: &mut [Node]) -> Result<Vec<String>> {
        let mut layers: Vec<(&Vec<String>, Stencil)> = vec![];
        for (i, p) in self.model.paints.iter().flatten().enumerate() {
            let stencils = self.stencils(p).with_context(|| format!("paint {i}"))?;
            let mut hits = 0;
            nodes.iter().for_each(|n| n.walk(&mut |n| hits += matches(&p.on, &n.name) as usize));
            if hits == 0 {
                bail!("paint {i}: no node matches {:?}", p.on);
            }
            layers.extend(stencils.into_iter().map(|s| (&p.on, s)));
        }
        let mut problems = vec![];
        for node in nodes.iter_mut() {
            node.walk_mut(&mut |n| {
                let own: Vec<&Stencil> = layers.iter().filter(|(on, _)| matches(on, &n.name)).map(|(_, s)| s).collect();
                problems.extend(paint(n, &own));
            });
        }
        Ok(problems)
    }

    fn stencils(&self, p: &Paint) -> Result<Vec<Stencil>> {
        let color = match (&p.color, p.cut) {
            (Some(c), false) => Some(self.color(c)?),
            (None, true) => None,
            _ => bail!("give either a color or cut"),
        };
        let over = p.over.iter().map(|c| self.color(c)).collect::<Result<Vec<_>>>()?;
        let mut out = vec![];
        for mut outline in shapes(p)? {
            let area = |o: &[Vec2]| (0..o.len()).map(|k| o[k].perp_dot(o[(k + 1) % o.len()])).sum::<f32>();
            if area(&outline) < 0.0 {
                outline.reverse();
            }
            let n = outline.len();
            if (0..n).any(|k| (outline[(k + 1) % n] - outline[k]).perp_dot(outline[(k + 2) % n] - outline[(k + 1) % n]) < -1e-6) {
                bail!("the outline must be convex");
            }
            let s = Stencil { axis: p.axis, outline, depth: p.depth, facing: p.facing, slant: Vec2::from(p.slant), over: over.clone(), whole: p.whole, color };
            if p.mirror {
                let mut twin = s.clone();
                if p.axis == Axis::X {
                    twin.depth = s.depth.map(|(a, b)| (-b, -a));
                    twin.facing = -s.facing;
                    twin.slant = -s.slant;
                } else {
                    twin.outline.iter_mut().for_each(|v| v.x = -v.x);
                    twin.outline.reverse();
                    twin.slant.x = -s.slant.x;
                }
                out.push(twin);
            }
            out.push(s);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(parts: &str, paints: &str) -> Result<Vec<Node>> {
        let text = format!(
            "(name: \"t\", palette: {{\"a\": (99, 99, 99), \"b\": (200, 0, 0)}}, prefabs: {{\"link\": [Block(name: \"pad\", color: \"a\", at: (0.0, 0.02, 0.0), size: (0.3, 0.04, 0.09))]}}, parts: [{parts}], paints: [{paints}])"
        );
        let model = crate::load::parse(&text)?;
        let mut builder = Builder { model: &model, detail: Detail::Near };
        let mut nodes = builder.parts(&model.parts)?;
        let problems = builder.paint(&mut nodes)?;
        assert!(problems.is_empty(), "{problems:?}");
        Ok(nodes)
    }

    fn painted(nodes: &[Node]) -> f32 {
        let mut area = 0.0;
        nodes.iter().for_each(|n| n.walk(&mut |n| area += n.tris.iter().filter(|t| t.c.rgb[0] > 0.5).map(|t| t.cross().length() / 2.0).sum::<f32>()));
        area
    }

    #[test]
    fn every_part_type_is_closed_before_and_after_painting() {
        let parts = [
            "Loft(name: \"p\", color: \"a\", sides: 12, subdiv: 3, smooth: 50.0, sections: [(z: 0.0, r: 0.2), (z: 1.0, r: 0.5, rake: 0.1, curve: 0.05, skew: 0.1, color: \"b\"), (z: 2.0, r: 0.3)])",
            "Loft(name: \"p\", color: \"a\", sides: 12, shell: 0.05, bands: [(0.2, 0.4, \"b\")], sections: [(z: 0.0, w: 0.4, t: 0.3), (z: 1.0, w: 0.5, t: 0.4)])",
            "Wing(name: \"p\", color: \"a\", mirror: true, pivot: 0.5, stations: [(at: (0.2, 0.0, 0.0), chord: 1.0, t: 0.1), (at: (1.5, 0.1, 0.4), chord: 0.6, t: 0.05)], controls: [(name: \"p_flap\", span: (0.2, 0.8), hinge: 0.75)])",
            "Block(name: \"p\", color: \"a\", at: (0.0, 0.0, 0.0), size: (1.0, 0.6, 2.0), top: (0.7, 0.8), shift: 0.1)",
            "Tube(name: \"p\", color: \"a\", ends: \"b\", from: (0.0, 0.0, 0.0), to: (0.3, 0.4, 1.0), r: (0.3, 0.1))",
            "Extrude(name: \"p\", color: \"a\", axis: Y, from: 0.0, to: 0.4, outline: [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.5, 0.3), (0.0, 1.0)])",
            "Extrude(name: \"p\", color: \"a\", axis: X, from: 0.3, to: -0.4, taper: 0.8, hollow: 0.04, outline: [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)])",
            "Hull(name: \"p\", color: \"a\", sym: true, points: [(0.5, 0.0, 0.0), (0.8, 0.2, 1.0), (0.3, 0.7, 0.4), (0.0, 0.5, -0.5), (0.6, 0.6, 1.2)])",
            "Pipe(name: \"p\", color: \"a\", r: 0.05, subdiv: 4, path: [(0.0, 0.0, 0.0), (0.5, 0.3, 0.2), (0.6, 0.0, 1.0)])",
            "Pipe(name: \"p\", color: \"a\", r: 0.05, closed: true, path: [(0.0, 0.0, 0.0), (0.5, 0.0, 0.0), (0.5, 0.0, 0.5), (0.0, 0.2, 0.5)])",
            "Rail(name: \"p\", color: \"a\", path: [(0.0, 0.0, 0.0), (0.0, 0.0, 3.0), (2.0, 0.5, 3.0)])",
            "Truss(name: \"p\", color: \"a\", from: (0.0, 0.0, 0.0), to: (0.0, 5.0, 0.5), w: ((1.0, 0.8), (0.4, 0.3)), bays: 4, r: (0.06, 0.03), cross: true)",
            "Track(name: \"p\", link: \"link\", pitch: 0.1, count: 40, x: 0.5, around: [(z: 0.0, y: 0.4, r: 0.2, sag: 0.02), (z: 1.5, y: 0.4, r: 0.2)])",
        ];
        for part in parts {
            for paints in ["", "(color: \"b\", axis: Y, outline: [(-0.4, -0.1), (0.6, 0.1), (0.2, 0.9)]), (color: \"a\", axis: X, line: [(-1.0, 0.1), (0.4, 0.2), (0.9, 0.0)], width: 0.03, facing: 1.0, mirror: true)"] {
                for n in build(part, paints).unwrap() {
                    n.walk(&mut |n| assert!(n.open_edges() == 0 && (n.tris.is_empty() || n.volume() > 0.0), "{part}"));
                }
            }
        }
    }

    #[test]
    fn track_phases_move_on_in_forward_travel() {
        let track = |more: &str| build(&format!("Track(name: \"belt\", link: \"link\", pitch: 0.1, count: 40, x: 0.5, {more} around: [(z: 0.0, y: 0.4, r: 0.2), (z: 1.5, y: 0.4, r: 0.2)])"), "").unwrap();
        let phases = track("phases: 4, mirror: true,");
        let names = phases.iter().map(|n| n.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names, ["belt_0_l", "belt_0_r", "belt_1_l", "belt_1_r", "belt_2_l", "belt_2_r", "belt_3_l", "belt_3_r"]);
        let shown = phases.iter().filter(|n| !n.alternate).map(|n| n.name.as_str()).collect::<Vec<_>>();
        assert_eq!(shown, ["belt_0_l", "belt_0_r"]);
        let shape = |n: &Node| n.tris.iter().flat_map(|t| t.p).collect::<Vec<_>>();
        assert_eq!(shape(&phases[1]), shape(&track("")[0]));

        // The links on the ground move to the rear, those on top to the front, and four steps make up one link.
        let step = (2.0 * 1.5 + TAU * 0.2) / 40.0;
        for (k, side) in (1..4).flat_map(|k| [(k, 0), (k, 1)]) {
            for (before, after) in shape(&phases[side]).into_iter().zip(shape(&phases[2 * k + side])).filter(|(b, _)| (0.3..1.2).contains(&b.z)) {
                let along = if before.y < 0.4 { 1.0 } else { -1.0 };
                assert!(after.distance(before + Vec3::Z * along * step * k as f32 / 4.0) < 1e-3, "phase {k}: {before} moves to {after}");
            }
        }
    }

    #[test]
    fn only_the_first_track_phase_is_drawn() {
        let nodes = build("Track(name: \"belt\", link: \"link\", pitch: 0.1, count: 40, x: 0.5, phases: 4, around: [(z: 0.0, y: 0.4, r: 0.2), (z: 1.5, y: 0.4, r: 0.2)])", "").unwrap();
        let game = Node::merged("t", &nodes);
        assert_eq!(game.children.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(), ["belt_0", "belt_1", "belt_2", "belt_3"]);
        let mut drawn = vec![];
        game.posed(&|_, _| 0.0, Mat4::IDENTITY, &mut drawn);
        assert_eq!(drawn.len(), nodes[0].tris.len());
    }

    #[test]
    fn mirrored_paint_covers_both_sides() {
        let block = "Block(name: \"p\", color: \"a\", at: (0.0, 0.0, 0.0), size: (4.0, 1.0, 4.0))";
        let once = painted(&build(block, "(color: \"b\", axis: Y, facing: 1.0, outline: [(0.5, 0.0), (1.5, 0.0), (1.5, 1.0)])").unwrap());
        let twice = painted(&build(block, "(color: \"b\", axis: Y, facing: 1.0, mirror: true, outline: [(0.5, 0.0), (1.5, 0.0), (1.5, 1.0)])").unwrap());
        assert!((once - 0.5).abs() < 1e-4 && (twice - 1.0).abs() < 1e-4);
        let sides = painted(&build(block, "(color: \"b\", axis: X, facing: 1.0, mirror: true, outline: [(0.0, 0.0), (1.0, 0.0), (1.0, 0.4)])").unwrap());
        assert!((sides - 0.4).abs() < 1e-4);
    }

    #[test]
    fn lines_and_text_have_their_width() {
        let block = "Block(name: \"p\", color: \"a\", at: (0.0, 0.0, 0.0), size: (4.0, 1.0, 4.0))";
        let line = painted(&build(block, "(color: \"b\", axis: Y, facing: 1.0, line: [(-1.0, 0.0), (1.0, 0.0)], width: 0.1)").unwrap());
        assert!((line - 0.21).abs() < 1e-4);
        let text = painted(&build(block, "(color: \"b\", axis: Y, facing: 1.0, text: (s: \"1\", at: (0.0, 0.0), size: 1.0), width: 0.1)").unwrap());
        assert!((text - 0.11).abs() < 1e-4);
    }

    #[test]
    fn mistakes_in_paints_are_reported() {
        let block = "Block(name: \"p\", color: \"a\", at: (0.0, 0.0, 0.0), size: (1.0, 1.0, 1.0))";
        for paint in [
            "(color: \"b\", axis: Y, stroke: 0.1, outline: [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)])",
            "(color: \"b\", axis: Y)",
            "(axis: Y, outline: [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)])",
            "(color: \"b\", axis: Y, on: [\"q\"], outline: [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)])",
            "(color: \"b\", axis: Y, outline: [(0.0, 0.0), (1.0, 0.0), (0.2, 0.2), (0.0, 1.0)])",
            "(color: \"b\", axis: Y, text: (s: \"a\", at: (0.0, 0.0), size: 1.0))",
        ] {
            assert!(build(block, paint).is_err(), "{paint}");
        }
    }

    #[test]
    fn placed_models_stand_and_turn_like_things_on_a_map() {
        let mut model: Model = crate::load::parse("(name: \"t\", parts: [Model(model: \"m\", at: (100.0, 5.0, 0.0), heading: 90.0)])").unwrap();
        let placed = "(name: \"m\", palette: {\"a\": (99, 99, 99)}, parts: [Block(name: \"b\", color: \"a\", at: (0.0, 0.0, -10.0), size: (1.0, 1.0, 1.0))])";
        model.models.insert(crate::spec::placed("m", &Default::default()), crate::load::parse(placed).unwrap());
        let nodes = Builder { model: &model, detail: Detail::Near }.parts(&model.parts).unwrap();
        let (lo, hi) = crate::mesh::bounds(nodes[0].tris.iter());
        // Its front, which pointed to -Z, points to +X.
        assert!(((lo + hi) / 2.0).distance(Vec3::new(110.0, 5.0, 0.0)) < 1e-3, "{lo} {hi}");
    }

    #[test]
    fn unknown_fields_are_reported() {
        assert!(build("Tube(name: \"p\", color: \"a\", radius: 1.0, from: (0.0, 0.0, 0.0), to: (0.0, 0.0, 1.0), r: (0.1, 0.1))", "").is_err());
        assert!(build("Loft(name: \"p\", color: \"a\", sections: [(z: 0.0, r: 0.1, tint: \"b\"), (z: 1.0, r: 0.1)])", "").is_err());
    }

    #[test]
    fn folded_wings_count_toward_the_wing_area() {
        let wing = "Group(name: \"fold\", mirror: true, hinge: (at: (1.0, 0.0, 0.0), axis: (0.0, 0.0, 1.0)), parts: [Wing(name: \"p\", color: \"a\", lift: true, stations: [(at: (1.0, 0.0, 0.0), chord: 2.0, t: 0.1), (at: (3.0, 0.0, 1.0), chord: 1.0, t: 0.1)])])";
        let (area, span) = crate::wings(&build(wing, "").unwrap());
        assert!((area - 6.0).abs() < 1e-3 && (span - 6.0).abs() < 1e-3);
    }
}
