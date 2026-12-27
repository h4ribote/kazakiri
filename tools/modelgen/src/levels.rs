//! Levels of detail: simple versions of a model that stand for it at greater distances.

use crate::build::{Builder, Detail};
use crate::hidden;
use crate::mesh::{Color, Node, Tri, bounds, lift};
use crate::render::{Camera, render};
use crate::spec::Model;
use anyhow::{Context, Result, bail};
use glam::Vec3;

pub const COUNT: usize = 2;

/// Largest deviation of the bounds from the near model at each level, as a share of the size.
const LIMITS: [f32; COUNT] = [0.08, 0.15];

/// Distances in metres at which the squares of the game become coarser at its medium detail, and the size of a model relative to such a distance below which a level takes over, as in `crates/game/src/scenery/cover.rs`.
const SQUARES: [f32; 7] = [80.0, 110.0, 300.0, 950.0, 2300.0, 5000.0, 11_000.0];
const SHARES: [f32; COUNT] = [0.15, 0.01];

/// Points at which the near model is looked up for the color of a face.
const SAMPLES: f32 = 400.0;

/// Share of a face from which its most frequent color stands for all of it.
const DOMINANT: f32 = 0.85;

/// Builds all levels of a model with one node each, or none when it has no parts for them.
pub fn build(model: &Model, near: &[Tri]) -> Result<Vec<Node>> {
    if model.far.len() > COUNT {
        bail!("`far` has {} lists of parts, but there are only {COUNT} levels", model.far.len());
    }
    let mut out: Vec<Node> = vec![];
    for (i, limit) in LIMITS.into_iter().enumerate() {
        let level = || format!("level {}", i + 1);
        let mut nodes = Builder { model, detail: Detail::Derived(i) }.parts(&model.parts).with_context(level)?;
        let mut derived = false;
        nodes.iter().for_each(|n| n.walk(&mut |n| derived |= !n.tris.is_empty()));
        if model.far.len() <= i && !derived {
            break;
        }
        if let Some(parts) = model.far.get(i) {
            nodes.extend(Builder { model, detail: Detail::Far(i) }.parts(parts).with_context(level)?);
        }
        hidden::remove(&mut nodes);
        let node = finish(model, nodes, near, limit).with_context(level)?;
        let finer = out.last().map_or(near.len(), |n| n.tris.len());
        if node.tris.len() > finer {
            bail!("level {}: has {} triangles, more than the {finer} of the level before it", i + 1, node.tris.len());
        }
        out.push(node);
    }
    Ok(out)
}

/// Checks the bounds of a level, colors its nodes and joins them.
fn finish(model: &Model, nodes: Vec<Node>, near: &[Tri], limit: f32) -> Result<Node> {
    let mut parts: Vec<Node> = vec![];
    nodes.iter().for_each(|n| n.walk(&mut |n| parts.extend((!n.alternate && !n.tris.is_empty()).then(|| Node { tris: n.tris.clone(), ..Node::new(&n.name) }))));
    if model.grounded {
        parts.iter_mut().for_each(Node::open_ground);
    }
    if parts.iter().all(|n| n.tris.is_empty()) {
        bail!("it has no parts");
    }
    let all: Vec<Tri> = parts.iter().flat_map(|n| n.tris.iter().cloned()).collect();
    check(near, &all, limit)?;
    let (lo, hi) = bounds(all.iter());
    for axis in &model.open {
        let along = lift(*axis, 0.0, 0.0, 1.0);
        let at_end = |t: &Tri| t.cross().normalize().dot(along).abs() > 0.99 && t.p.iter().all(|p| (*p - lo).dot(along).min((hi - *p).dot(along)) < 0.01);
        parts.iter_mut().for_each(|n| n.tris.retain(|t| !at_end(t)));
    }
    let mut out = Node::new(&model.name);
    for mut part in parts {
        tint(&mut part, &all, near, model.grounded)?;
        out.tris.extend(part.tris);
    }
    Ok(out)
}

/// Refuses a level whose bounds lie clearly beside those of the near model.
fn check(near: &[Tri], level: &[Tri], limit: f32) -> Result<()> {
    let ((lo, hi), (low, high)) = (bounds(near.iter()), bounds(level.iter()));
    let size = hi - lo;
    let slack = size.max(Vec3::splat(size.max_element() / 2.0)) * limit;
    for (axis, name) in ["x", "y", "z"].into_iter().enumerate() {
        for (end, wanted, found) in [("lowest", lo, low), ("highest", hi, high)] {
            if (wanted[axis] - found[axis]).abs() > slack[axis] {
                bail!("its {end} {name} is {:.2} and that of the near model {:.2}; they may differ by {:.2}", found[axis], wanted[axis], slack[axis]);
            }
        }
    }
    Ok(())
}

/// Distance to the first triangle that faces a ray, and the triangle.
fn first(tris: &[Tri], from: Vec3, dir: Vec3) -> Option<(f32, &Tri)> {
    let mut best: Option<(f32, &Tri)> = None;
    for t in tris {
        let (e, f) = (t.p[1] - t.p[0], t.p[2] - t.p[0]);
        let p = dir.cross(f);
        let det = e.dot(p);
        if det <= 1e-12 {
            continue;
        }
        let s = from - t.p[0];
        let (u, q) = (s.dot(p) / det, s.cross(e));
        let (v, at) = (dir.dot(q) / det, f.dot(q) / det);
        if u >= -1e-5 && v >= -1e-5 && u + v <= 1.00001 && at >= 0.0 && best.is_none_or(|b| at < b.0) {
            best = Some((at, t));
        }
    }
    best
}

/// Points spread evenly over a triangle.
fn spread(t: &Tri, step: f32) -> impl Iterator<Item = Vec3> {
    let p = t.p;
    let n = ((0..3).map(|i| p[i].distance(p[(i + 1) % 3])).fold(0.0, f32::max) / step).ceil().clamp(2.0, 60.0) as usize;
    (0..n).flat_map(move |i| {
        (0..n - i).flat_map(move |j| {
            let at = move |a: f32, b: f32| p[0] + (p[1] - p[0]) * ((i as f32 + a) / n as f32) + (p[2] - p[0]) * ((j as f32 + b) / n as f32);
            [Some(at(1.0 / 3.0, 1.0 / 3.0)), (i + j + 1 < n).then(|| at(2.0 / 3.0, 2.0 / 3.0))].into_iter().flatten()
        })
    })
}

/// Replaces the color `near` on every flat face by what the near model shows where the face is visible: the most frequent color when little else is there, otherwise the mean.
/// Faces with this color that other parts of the level cover entirely are left out.
fn tint(node: &mut Node, level: &[Tri], near: &[Tri], grounded: bool) -> Result<()> {
    let (lo, hi) = bounds(near.iter());
    let reach = (hi - lo).max_element() * 0.05;
    let mut done = vec![false; node.tris.len()];
    for i in 0..node.tris.len() {
        if done[i] || node.tris[i].c != Color::NEAR {
            continue;
        }
        let (normal, at) = (node.tris[i].cross().normalize(), node.tris[i].p[0]);
        let flat = |t: &Tri| t.c == Color::NEAR && t.cross().normalize().dot(normal) > 0.9999 && t.p.iter().all(|p| (*p - at).dot(normal).abs() < 1e-3);
        // Triangles in one plane belong to one face as far as they are joined by common edges.
        let mut face = vec![i];
        done[i] = true;
        let mut next = 0;
        while let Some(&k) = face.get(next) {
            next += 1;
            let joined = |t: &Tri| t.p.iter().filter(|p| node.tris[k].p.iter().any(|q| q.distance(**p) < 1e-3)).count() > 1;
            let more: Vec<usize> = (i..node.tris.len()).filter(|k| !done[*k] && flat(&node.tris[*k]) && joined(&node.tris[*k])).collect();
            more.iter().for_each(|k| done[*k] = true);
            face.extend(more);
        }
        let area: f32 = face.iter().map(|k| node.tris[*k].cross().length() / 2.0).sum();
        let mut found: Vec<(Color, f32)> = vec![];
        let mut covered = true;
        for p in face.iter().flat_map(|k| spread(&node.tris[*k], (area / SAMPLES).sqrt() * 1.5)) {
            if grounded && p.y < 0.0 {
                continue;
            }
            let from = p + normal * reach;
            if first(level, from, -normal).is_some_and(|(d, _)| d < reach - 1e-3) {
                continue;
            }
            covered = false;
            if let Some((_, t)) = first(near, from, -normal).filter(|(d, _)| *d < reach * 4.0) {
                match found.iter_mut().find(|f| f.0 == t.c) {
                    Some(f) => f.1 += 1.0,
                    None => found.push((t.c, 1.0)),
                }
            }
        }
        if covered {
            continue;
        }
        let total: f32 = found.iter().map(|f| f.1).sum();
        let Some(top) = found.iter().max_by(|a, b| a.1.total_cmp(&b.1)) else {
            bail!("{}: the near model shows nothing at its face around {:.2}, so it needs a color of its own", node.name, (node.tris[i].p[0] + node.tris[i].p[1] + node.tris[i].p[2]) / 3.0);
        };
        let mean = [0, 1, 2].map(|k| found.iter().map(|(c, n)| c.rgb[k] * n).sum::<f32>() / total);
        let rgb = if top.1 >= total * DOMINANT { top.0.rgb } else { mean };
        for k in face {
            node.tris[k].c = Color { rgb, a: 1.0 };
        }
    }
    node.tris.retain(|t| t.c != Color::NEAR);
    Ok(())
}

/// Distances at which the levels take over in the game, which measures a model by its surface.
fn takeovers(near: &[Tri]) -> [f32; COUNT] {
    let size = (near.iter().map(|t| t.cross().length() / 2.0).sum::<f32>() / 6.0).sqrt();
    SHARES.map(|share| SQUARES.into_iter().find(|d| size <= d * share).unwrap_or(SQUARES[SQUARES.len() - 1]))
}

/// Picture of the levels in columns: large, then in the pixels of a screen at the two distances at which one takes over from the other.
pub fn picture(near: &[Tri], levels: &[Node]) -> image::RgbImage {
    const SIZE: (u32, u32) = (560, 350);
    let (lo, hi) = bounds(near.iter());
    let (center, size) = ((lo + hi) / 2.0, (hi - lo).length());
    let shown: Vec<&[Tri]> = std::iter::once(near).chain(levels.iter().map(|n| &n.tris[..])).collect();
    // Height of a pixel at a distance of 1 with a field of view of 58 degrees on 1080 lines.
    let pixel = 2.0 * 29f32.to_radians().tan() / 1080.0;
    // Every model fills about half of its picture, which each of these factors divides evenly.
    let zoom = |distance: f32| [35, 14, 10, 7, 5, 2, 1].into_iter().find(|z| *z as f32 * size < SIZE.1 as f32 * 0.7 * pixel * distance).unwrap_or(1);
    let [first, second] = takeovers(near);
    let rows = [(size * 1.7, 1), (first, zoom(first)), (second, zoom(second))];
    let mut out = image::RgbImage::new(SIZE.0 * shown.len() as u32, SIZE.1 * rows.len() as u32);
    for (row, (distance, zoom)) in rows.into_iter().enumerate() {
        let eye = center + Vec3::new(-0.7, 0.28, -1.0).normalize() * distance;
        let (w, h) = (SIZE.0 / zoom, SIZE.1 / zoom);
        let fov = if row == 0 { 26.0 } else { 2.0 * (h as f32 * pixel / 2.0).atan().to_degrees() };
        for (column, tris) in shown.iter().enumerate() {
            let small = render(tris, &Camera::At { eye, at: center, fov }, w as usize, h as usize);
            let large = image::imageops::resize(&small, w * zoom, h * zoom, image::imageops::FilterType::Nearest);
            image::imageops::replace(&mut out, &large, column as i64 * SIZE.0 as i64, row as i64 * SIZE.1 as i64);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grey wall of 10 by 4 m with a dark window that covers the given width of it.
    fn levels(window: f32, far: &str) -> Result<Vec<Node>> {
        open_levels("", window, far)
    }

    /// The same with an axis along which the wall is a piece of a line.
    fn open_levels(open: &str, window: f32, far: &str) -> Result<Vec<Node>> {
        let text = format!(
            "(name: \"t\", grounded: true, open: [{open}], palette: {{\"wall\": (200, 200, 200), \"dark\": (0, 0, 0)}}, parts: [
                Block(name: \"wall\", color: \"wall\", at: (0.0, 1.5, 0.0), size: (10.0, 5.0, 4.0)),
                Block(name: \"window\", color: \"dark\", at: (0.0, 2.0, -2.0), size: ({window}, 4.0, 0.2)),
            ], far: [{far}])"
        );
        let model = crate::load::parse(&text)?;
        let mut nodes = Builder { model: &model, detail: Detail::Near }.parts(&model.parts)?;
        hidden::remove(&mut nodes);
        nodes.iter_mut().for_each(Node::open_ground);
        let near: Vec<Tri> = nodes.iter().flat_map(|n| n.tris.clone()).collect();
        build(&model, &near)
    }

    const PLAIN: &str = "[Block(name: \"wall\", color: \"near\", at: (0.0, 1.5, 0.0), size: (10.0, 5.0, 4.0))]";
    const POINTED: &str = "[Hull(name: \"wall\", color: \"near\", points: [(-5.0, -1.0, -2.0), (5.0, -1.0, -2.0), (-5.0, 4.0, -2.0), (5.0, 4.0, -2.0), (0.0, 1.0, 2.0)])]";

    fn front(node: &Node) -> f32 {
        node.tris.iter().find(|t| t.cross().normalize().z < -0.99).unwrap().c.rgb[0]
    }

    #[test]
    fn faces_take_the_mean_color_above_the_ground() {
        let grey = (200.0f32 / 255.0).powf(2.2);
        let level = |window: f32| levels(window, &format!("{PLAIN}, {POINTED}")).unwrap();
        assert!((front(&level(4.0)[0]) - grey * 0.6).abs() < 0.02);
        assert!((front(&level(4.0)[1]) - grey * 0.6).abs() < 0.02);
        // Little of another color leaves the main color exactly as it is.
        assert_eq!(front(&level(1.0)[0]), grey);
    }

    #[test]
    fn faces_leave_out_what_other_parts_of_the_level_show() {
        let split = "[Block(name: \"wall\", color: \"near\", at: (0.0, 1.5, 0.0), size: (10.0, 5.0, 4.0)), Block(name: \"window\", color: \"near\", at: (0.0, 2.0, -2.05), size: (4.0, 4.0, 0.2))]";
        let wide = levels(4.0, &format!("{split}, {POINTED}")).unwrap();
        let mut seen: Vec<f32> = wide[0].tris.iter().filter(|t| t.cross().normalize().z < -0.99).map(|t| t.c.rgb[0]).collect();
        seen.dedup();
        assert_eq!(seen, [(200.0f32 / 255.0).powf(2.2), 0.0]);
    }

    #[test]
    fn faces_in_the_ground_are_left_out() {
        assert_eq!(levels(4.0, &format!("{PLAIN}, {POINTED}")).unwrap()[0].tris.len(), 10);
    }

    #[test]
    fn unfit_levels_are_refused() {
        let error = |far: &str| format!("{:#}", levels(4.0, far).err().unwrap());
        let low = PLAIN.replace("(10.0, 5.0, 4.0)", "(10.0, 3.0, 4.0)");
        assert!(error(&format!("{low}, {POINTED}")).contains("lowest y is 0.00 and that of the near model -1.00"));
        assert!(error(&format!("{PLAIN}, {low}")).contains("level 2"));
        assert!(error(&format!("{POINTED}, {PLAIN}")).contains("has 10 triangles, more than the 6"));
        assert!(error(&format!("{PLAIN}, {PLAIN}, {PLAIN}")).contains("only 2 levels"));
        assert!(error(&format!("{PLAIN}, []")).contains("no parts"));
        assert!(levels(4.0, "").unwrap().is_empty());
        assert_eq!(levels(4.0, PLAIN).unwrap().len(), 1);
    }

    #[test]
    fn models_with_moving_parts_need_no_levels() {
        let text = "(name: \"t\", palette: {\"a\": (9, 9, 9)}, parts: [Group(name: \"door\", hinge: (at: (0.0, 0.0, 0.0), axis: (0.0, 1.0, 0.0)), parts: [Block(name: \"leaf\", color: \"a\", at: (0.0, 0.0, 0.0), size: (1.0, 1.0, 1.0))])])";
        let model: Model = crate::load::parse(text).unwrap();
        let nodes = Builder { model: &model, detail: Detail::Near }.parts(&model.parts).unwrap();
        assert!(build(&model, &nodes[0].children[0].tris).unwrap().is_empty());
    }

    #[test]
    fn larger_models_keep_their_detail_for_a_longer_distance() {
        let cube = |side: f32| {
            let text = format!("(name: \"t\", palette: {{\"a\": (9, 9, 9)}}, parts: [Block(name: \"cube\", color: \"a\", at: (0.0, 0.0, 0.0), size: ({side:.1}, {side:.1}, {side:.1}))])");
            let model: Model = crate::load::parse(&text).unwrap();
            takeovers(&Builder { model: &model, detail: Detail::Near }.parts(&model.parts).unwrap()[0].tris)
        };
        assert_eq!([1.0, 8.0, 14.0, 40.0].map(cube), [[80.0, 110.0], [80.0, 950.0], [110.0, 2300.0], [300.0, 5000.0]]);
    }

    #[test]
    fn pieces_of_a_line_have_open_ends() {
        let ends = |open: &str| open_levels(open, 4.0, PLAIN).unwrap()[0].tris.iter().filter(|t| t.cross().normalize().x.abs() > 0.99).count();
        assert_eq!((ends(""), ends("X"), ends("Z")), (4, 0, 4));
    }}
