//! Buildings: turns wings, roofs and lists of openings into mesh nodes, both for the near model and for its levels of detail.

use crate::build::{Builder, Detail, inflate};
use crate::mesh::{Color, Node, Tri};
use crate::spec::{Axis, Band, Building, Chimney, Opening, Roof, Rows, Side, Stairs, Tiles, Wing};
use anyhow::{Context, Result, bail};
use glam::{DVec2, Mat4, Vec2, Vec3};
use std::collections::BTreeMap;
use std::f32::consts::PI;

/// Distance of flat details from the skin that carries them.
const SHEET: f32 = 0.012;
/// Triangles of the first level for a building of one wing, and for every further wing.
const BUDGET: (usize, usize) = (60, 12);
/// Pieces of an arch.
const ARCH: usize = 4;

/// Takes entries that are missing in the first value from the second one, except those in brackets.
macro_rules! merge {
    ($own:expr, $base:expr, $kind:ident [$($kept:ident),*] { $($field:ident),* }) => {
        $kind { $($kept: $own.$kept,)* $($field: $own.$field.or($base.$field),)* }
    };
}

/// Replaces a value by itself with all entries of those that it is like.
fn resolve<T: Clone>(own: &T, all: &BTreeMap<String, T>, like: impl Fn(&T) -> Option<String>, join: impl Fn(T, T) -> T) -> Result<T> {
    let mut out = own.clone();
    let mut next = like(own);
    for _ in 0..16 {
        let Some(name) = next else { return Ok(out) };
        let base = all.get(&name).with_context(|| format!("nothing has the name \"{name}\"; there are {}", all.keys().cloned().collect::<Vec<_>>().join(", ")))?;
        next = like(base);
        out = join(out, base.clone());
    }
    bail!("`like` leads back to itself")
}

/// Number between 0 and 1 that depends on nothing but the seed and the keys.
fn draw(seed: u32, keys: &[usize]) -> f32 {
    let mix = |v: u64| {
        let v = v.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let v = (v ^ (v >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let v = (v ^ (v >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        v ^ (v >> 31)
    };
    (keys.iter().fold(mix(seed as u64), |h, k| mix(h ^ *k as u64)) >> 40) as f32 / (1u64 << 24) as f32
}

/// Side of a wing as seen from outside: `u` runs from its left to its right end and `n` points outward.
struct Edge {
    a: Vec3,
    u: Vec3,
    n: Vec3,
    length: f32,
}

impl Edge {
    fn at(&self, u: f32, y: f32, out: f32) -> Vec3 {
        self.a + self.u * u + Vec3::Y * y + self.n * out
    }

    /// Distance of a point (x, z) behind the wall.
    fn behind(&self, p: Vec2) -> f32 {
        -(Vec3::new(p.x, 0.0, p.y) - self.a).dot(self.n)
    }
}

/// Wing with everything resolved.
struct Body {
    /// Corners in (x, z), with every side running from left to right as seen from outside.
    ring: Vec<Vec2>,
    edges: Vec<Edge>,
    /// Lower edges of the floors, followed by that of the gable, which is also the height of the eaves.
    floors: Vec<f32>,
    roof: Roof,
    /// Thickness of the roof, measured upright.
    thick: f32,
    /// Slopes as side from which they rise, rise per metre, and height above the eaves over the wall.
    planes: Vec<(usize, f32, f32)>,
    wall: Color,
    rows: Vec<Option<Rows>>,
}

impl Body {
    fn new(wing: &Wing, spec: &Building, tiles: &Tiles, wall: Color) -> Result<Body> {
        let mut rows = [&wing.front, &wing.left, &wing.back, &wing.right].map(Clone::clone).to_vec();
        let ring = if wing.outline.is_empty() {
            let ((x0, x1), (z0, z1)) = (wing.x, wing.z);
            if x1 <= x0 || z1 <= z0 {
                bail!("a wing needs `x` and `z` with the smaller value first, or an `outline`");
            }
            if !wing.edges.is_empty() {
                bail!("`edges` belong to a wing with an `outline`");
            }
            vec![Vec2::new(x1, z0), Vec2::new(x0, z0), Vec2::new(x0, z1), Vec2::new(x1, z1)]
        } else {
            if rows.iter().any(Option::is_some) {
                bail!("a wing with an `outline` has `edges` instead of front, back, left and right");
            }
            let mut ring: Vec<Vec2> = wing.outline.iter().map(|p| Vec2::new(p.0, p.1)).collect();
            let n = ring.len();
            rows = (0..n).map(|i| wing.edges.get(i).cloned()).collect();
            let turn = |r: &[Vec2], i: usize| (r[(i + 1) % n] - r[i]).perp_dot(r[(i + 2) % n] - r[(i + 1) % n]);
            if n < 3 || !(0..n).all(|i| turn(&ring, i) * turn(&ring, 0) > 0.0) {
                bail!("the outline of a wing must be convex");
            }
            if turn(&ring, 0) > 0.0 {
                ring.reverse();
                rows.reverse();
                rows.rotate_left(1);
            }
            ring
        };
        let n = ring.len();
        let edges: Vec<Edge> = (0..n)
            .map(|i| {
                let (a, b) = (ring[i], ring[(i + 1) % n]);
                let u = (b - a).normalize();
                Edge { a: Vec3::new(a.x, 0.0, a.y), u: Vec3::new(u.x, 0.0, u.y), n: Vec3::new(-u.y, 0.0, u.x), length: a.distance(b) }
            })
            .collect();
        let mut floors = vec![wing.base.or(spec.base).unwrap_or(0.3)];
        for height in wing.floors.as_ref().or(spec.floors.as_ref()).unwrap_or(&vec![2.8]) {
            floors.push(floors[floors.len() - 1] + height);
        }
        let mut roof = wing.roof.or(spec.roof).unwrap_or(Roof::Gable { pitch: 20.0, along: None, eaves: 0.4, verge: 0.2 });
        // The end of a roof lies slightly before the wall below it, so that both never share a plane.
        if let Roof::Gable { verge, .. } | Roof::Shed { verge, .. } = &mut roof {
            *verge = verge.max(0.02);
        }
        let square = wing.outline.is_empty();
        if !square && matches!(roof, Roof::Gable { .. } | Roof::Shed { .. }) {
            bail!("a wing with an outline needs a hip or a flat roof");
        }
        let upright = |pitch: f32| tiles.thick / pitch.to_radians().cos();
        let mut body = Body { ring, edges, floors, roof, thick: 0.0, planes: vec![], wall, rows };
        match roof {
            Roof::Gable { pitch, along, .. } => {
                let along = along.unwrap_or(if body.edges[0].length >= body.edges[1].length { Axis::X } else { Axis::Z });
                let first = if along == Axis::X { 0 } else { 1 };
                body.thick = upright(pitch);
                body.planes = [first, first + 2].map(|e| (e, pitch.to_radians().tan(), body.thick)).to_vec();
            }
            Roof::Shed { pitch, high, .. } => {
                body.thick = upright(pitch);
                body.planes = vec![((edge_of(high) + 2) % 4, pitch.to_radians().tan(), body.thick)];
            }
            Roof::Hip { pitch, eaves } => {
                body.thick = tiles.thick;
                let center = body.ring.iter().sum::<Vec2>() / n as f32;
                let nearest = body.edges.iter().map(|e| e.behind(center)).fold(f32::MAX, f32::min);
                let rise = (nearest + eaves) * pitch.to_radians().tan();
                body.planes = (0..n)
                    .map(|i| {
                        let slope = if square { pitch.to_radians().tan() } else { rise / (body.edges[i].behind(center) + eaves) };
                        (i, slope, body.thick + eaves * slope)
                    })
                    .collect();
            }
            Roof::Flat { .. } => {}
        }
        Ok(body)
    }

    fn eave(&self) -> f32 {
        self.floors[self.floors.len() - 1]
    }

    /// Height of the outer side of the roof at a point (x, z).
    fn top(&self, p: Vec2) -> f32 {
        let over = self.planes.iter().map(|(e, slope, start)| start + self.edges[*e].behind(p) * slope).fold(f32::MAX, f32::min);
        self.eave() + if let Roof::Flat { parapet } = self.roof { parapet } else { over }
    }

    fn holds(&self, p: Vec3) -> bool {
        let flat = Vec2::new(p.x, p.z);
        self.edges.iter().all(|e| e.behind(flat) > 0.01) && p.y < self.top(flat) - 0.01
    }

    /// Outline of a wall in distance along the side and height, from a lower edge to the roof or to the given depth below its outer side.
    fn wall(&self, side: usize, low: f32, below: f32) -> Vec<Vec2> {
        let e = &self.edges[side];
        let top = |u: f32| {
            let p = e.at(u, 0.0, 0.0);
            let level = if let Roof::Hip { .. } = self.roof { self.eave() + self.thick } else { self.top(Vec2::new(p.x, p.z)) };
            Vec2::new(u, if below == 0.0 { self.top(Vec2::new(p.x, p.z)) } else { level - below })
        };
        let mut out = vec![Vec2::new(0.0, low), Vec2::new(e.length, low), top(e.length)];
        if matches!(self.roof, Roof::Gable { .. }) && self.planes[0].0 % 2 != side % 2 {
            out.push(top(e.length / 2.0));
        }
        out.push(top(0.0));
        out
    }

    /// Height of a wall outline at a distance along the side.
    fn limit(&self, side: usize, u: f32) -> f32 {
        let p = self.edges[side].at(u, 0.0, 0.0);
        if let Roof::Hip { .. } = self.roof { self.eave() } else { self.top(Vec2::new(p.x, p.z)) - self.thick }
    }

    /// Outer sides of the roof, each beginning with its lower edge.
    fn slopes(&self) -> Vec<Vec<Vec3>> {
        let slope = |k: usize, eaves: f32, verge: f32, far: f32| {
            let (e, rise, start) = (&self.edges[self.planes[k].0], self.planes[k].1, self.planes[k].2);
            [(-verge, -eaves), (e.length + verge, -eaves), (e.length + verge, far), (-verge, far)].map(|(u, t)| e.at(u, self.eave() + start + t * rise, -t)).to_vec()
        };
        match self.roof {
            Roof::Gable { eaves, verge, .. } => {
                let half = self.edges[(self.planes[0].0 + 1) % 4].length / 2.0;
                vec![slope(0, eaves, verge, half), slope(1, eaves, verge, half)]
            }
            Roof::Shed { eaves, verge, .. } => vec![slope(0, eaves, verge, self.edges[(self.planes[0].0 + 1) % 4].length + eaves)],
            Roof::Hip { eaves, .. } => {
                let ring = inflate(&self.ring, eaves);
                let n = ring.len();
                let center = ring.iter().sum::<Vec2>() / n as f32;
                let mut size = Vec2::new(self.edges[0].length, self.edges[1].length);
                size -= size.min_element();
                // End of the ridge that lies nearest to a corner; over an outline it is the same for all.
                let head = |p: Vec2| if n == 4 && self.planes.iter().all(|q| q.1 == self.planes[0].1) { center + (p - center).signum() * size / 2.0 } else { center };
                let lift = |p: Vec2| Vec3::new(p.x, self.top(p), p.y);
                (0..n)
                    .map(|i| {
                        let (a, b) = (ring[i], ring[(i + 1) % n]);
                        let mut out = vec![lift(a), lift(b), lift(head(b))];
                        if head(a).distance(head(b)) > 1e-3 {
                            out.push(lift(head(a)));
                        }
                        out
                    })
                    .collect()
            }
            Roof::Flat { .. } => vec![self.ring.iter().map(|p| Vec3::new(p.x, self.top(*p), p.y)).collect()],
        }
    }
}

fn edge_of(side: Side) -> usize {
    match side {
        Side::Front => 0,
        Side::Left => 1,
        Side::Back => 2,
        Side::Right => 3,
    }
}

/// Opening at its place on a side, with the middle of its lower edge at (u, y).
struct Placed {
    body: usize,
    side: usize,
    u: f32,
    y: f32,
    size: Vec2,
    opening: Opening,
    /// Belongs to the lowest floor.
    low: bool,
}

impl Placed {
    /// Half of the width together with open shutters.
    fn half(&self) -> f32 {
        if self.opening.shutters.is_some() { self.size.x } else { self.size.x / 2.0 }
    }

    /// Outline in distance along the side and height, counterclockwise from the lower left corner.
    fn hole(&self) -> Vec<Vec2> {
        let (half, rise) = (self.size.x / 2.0, self.opening.arch.unwrap_or(0.0));
        let spring = self.y + self.size.y - rise;
        let mut out = vec![Vec2::new(self.u - half, self.y), Vec2::new(self.u + half, self.y), Vec2::new(self.u + half, spring)];
        if rise > 0.0 {
            out.extend((1..ARCH).map(|k| k as f32 * PI / ARCH as f32).map(|a| Vec2::new(self.u + half * a.cos(), spring + rise * a.sin())));
        }
        out.push(Vec2::new(self.u - half, spring));
        out
    }
}

/// Divides a flat outline with holes, all counterclockwise, into counterclockwise triangles between the given points.
/// Of all lines between two points that cross nothing, the shortest ones become edges.
fn pierce(outline: &[Vec2], holes: &[Vec<Vec2>]) -> Result<Vec<[Vec2; 3]>> {
    let points: Vec<DVec2> = holes.iter().flatten().chain(outline).map(|p| p.as_dvec2()).collect();
    let n = points.len();
    let side = |a: usize, b: usize, p: DVec2| (points[b] - points[a]).perp_dot(p - points[a]) / points[a].distance(points[b]);
    let mut edges: Vec<(usize, usize)> = vec![];
    let mut start = 0;
    for count in holes.iter().map(Vec::len).chain([outline.len()]) {
        edges.extend((0..count).map(|i| (start + i, start + (i + 1) % count)));
        start += count;
    }
    let border = edges.clone();
    let within = |ring: &[Vec2], p: DVec2| {
        let crossed = |i: usize| {
            let (a, b) = (ring[i].as_dvec2(), ring[(i + 1) % ring.len()].as_dvec2());
            (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y)
        };
        (0..ring.len()).filter(|i| crossed(*i)).count() % 2 == 1
    };
    let mut lines: Vec<(usize, usize)> = (0..n).flat_map(|a| (a + 1..n).map(move |b| (a, b))).collect();
    lines.sort_by(|a, b| points[a.0].distance_squared(points[a.1]).total_cmp(&points[b.0].distance_squared(points[b.1])));
    for (a, b) in lines {
        let middle = (points[a] + points[b]) / 2.0;
        let touches = |p: usize| p != a && p != b && side(a, b, points[p]).abs() < 1e-6 && (points[p] - middle).length() < points[a].distance(points[b]) / 2.0;
        let crosses = |&(c, d): &(usize, usize)| {
            c != a && c != b && d != a && d != b && side(a, b, points[c]) * side(a, b, points[d]) < 0.0 && side(c, d, points[a]) * side(c, d, points[b]) < 0.0
        };
        let known = edges.iter().any(|e| *e == (a, b) || *e == (b, a));
        if !known && !(0..n).any(touches) && !edges.iter().any(crosses) && within(outline, middle) && !holes.iter().any(|h| within(h, middle)) {
            edges.push((a, b));
        }
    }
    let joined = |a: usize, b: usize| edges.contains(&(a, b)) || edges.contains(&(b, a));
    // Inner edges have a triangle on both sides, and those of the border on one: left of the outline and right of the holes.
    let inside = border.len() - outline.len();
    let mut out = vec![];
    for a in 0..n {
        let mut around: Vec<usize> = (0..n).filter(|b| *b != a && joined(a, *b)).collect();
        around.sort_by(|b, c| (points[*b] - points[a]).to_angle().total_cmp(&(points[*c] - points[a]).to_angle()));
        for (i, &b) in around.iter().enumerate() {
            let c = around[(i + 1) % around.len()];
            let hole = [(a, b), (b, c), (c, a)].iter().any(|e| border[..inside].contains(e));
            if a < b && a < c && joined(b, c) && side(a, b, points[c]) > 1e-6 && !hole {
                out.push([a, b, c]);
            }
        }
    }
    let area = |ring: &[Vec2]| (0..ring.len()).map(|i| ring[i].perp_dot(ring[(i + 1) % ring.len()])).sum::<f32>();
    let out: Vec<[Vec2; 3]> = out.into_iter().map(|t| t.map(|i| points[i].as_vec2())).collect();
    let (wanted, found) = (area(outline) - holes.iter().map(|h| area(h)).sum::<f32>(), out.iter().map(|t| area(t)).sum::<f32>());
    if (wanted - found).abs() > wanted * 1e-3 {
        bail!("dividing a wall of {wanted:.3} into triangles gave {found:.3}");
    }
    Ok(out)
}

/// Everything that is known about a building before it takes its shape.
struct Plan {
    spec: Building,
    tiles: Tiles,
    seed: u32,
    depth: f32,
    bodies: Vec<Body>,
    placed: Vec<Placed>,
}

impl Plan {
    /// Tells whether a point lies inside another wing.
    fn covered(&self, own: usize, p: Vec3) -> bool {
        self.bodies.iter().enumerate().any(|(i, b)| i != own && b.holds(p))
    }

    /// Pieces of a side that no other wing covers at a height.
    fn free(&self, body: usize, side: usize, y: f32) -> Vec<(f32, f32)> {
        let e = &self.bodies[body].edges[side];
        let count = (e.length / 0.05).ceil() as usize;
        let step = e.length / count as f32;
        let mut out: Vec<(f32, f32)> = vec![];
        let mut open = false;
        for i in 0..count {
            let free = !self.covered(body, e.at((i as f32 + 0.5) * step, y, 0.05));
            let (from, to) = (i as f32 * step, (i + 1) as f32 * step);
            match out.last_mut() {
                Some(last) if free && open => last.1 = to,
                _ if free => out.push((from, to)),
                _ => {}
            }
            open = free;
        }
        out
    }

    /// Plinth of a wing, which ends at its lowest floor and is missing where that lies on the ground.
    fn plinth(&self, body: usize) -> Option<Band> {
        let floor = self.bodies[body].floors[0];
        self.spec.plinth.clone().map(|p| Band { height: p.height.min(floor), ..p }).filter(|p| p.height > 0.0)
    }

    /// Lower edge of the walls of a wing above its plinth.
    fn foot(&self, body: usize) -> f32 {
        self.plinth(body).map_or(-self.depth, |p| p.height - 0.05)
    }

    /// Finds the place of every opening on one side.
    fn place(&self, body: usize, side: usize, openings: &BTreeMap<String, Opening>) -> Result<Vec<Placed>> {
        let b = &self.bodies[body];
        let find = |name: &str| -> Result<Opening> {
            let own = Opening { like: Some(name.into()), ..Default::default() };
            resolve(&own, openings, |o| o.like.clone(), |own, base| merge!(own, base, Opening [] { like, size, at, arch, depth, fill, reveal, panes, surround, sill, shutters, balcony, awning, steps, fit, or }))
        };
        if let Some(rows) = b.rows[side].as_ref().filter(|r| r.len() > b.floors.len()) {
            bail!("wing {body}, side {side}: openings are given for {} floors, but there are {} and a gable", rows.len(), b.floors.len() - 1);
        }
        let mut out = vec![];
        for floor in 0..b.floors.len() {
            let pieces = self.free(body, side, b.floors[floor] + 1.2);
            let free: f32 = pieces.iter().map(|p| p.1 - p.0).sum();
            let names: Vec<String> = match (&b.rows[side], &self.spec.rhythm) {
                (Some(rows), _) => rows.get(floor).cloned().unwrap_or_default(),
                (None, Some(r)) if floor + 1 < b.floors.len() && !r.of.is_empty() => {
                    let count = (free / r.step).floor() as usize;
                    (0..count).map(|i| r.of[(draw(self.seed, &[1, body, side, floor, i]) * r.of.len() as f32) as usize].clone()).collect()
                }
                _ => vec![],
            };
            for (i, name) in names.iter().enumerate().filter(|(_, n)| !n.is_empty()) {
                let mut opening = find(name)?;
                if let Some((other, chance)) = &opening.or
                    && draw(self.seed, &[2, body, side, floor, i]) < *chance
                {
                    opening = find(other)?;
                }
                let size = opening.size.with_context(|| format!("the opening \"{name}\" has no size"))?;
                let mut u = free * (i as f32 + 0.5) / names.len() as f32;
                // Skips the covered pieces.
                let mut behind = 0.0;
                for p in &pieces {
                    u += p.0 - behind;
                    behind = p.1;
                    if u <= p.1 {
                        break;
                    }
                }
                let placed = Placed { body, side, u, y: b.floors[floor] + opening.at.unwrap_or(0.0), size: Vec2::new(size.0, size.1), opening, low: floor == 0 };
                let (low, high, half) = (placed.y, placed.y + placed.size.y, placed.half());
                let points = [(u - half, low), (u + half, low), (u - half, high), (u + half, high)];
                if points.iter().any(|(u, y)| self.covered(body, b.edges[side].at(*u, *y, 0.05))) {
                    continue;
                }
                let fits = u - half > 0.02 && u + half < b.edges[side].length - 0.02 && low > self.foot(body) && points[2..].iter().all(|(u, y)| y + 0.03 < b.limit(side, *u));
                if !fits || out.iter().any(|p: &Placed| (p.u - u).abs() < p.half() + half && p.y < high && low < p.y + p.size.y) {
                    bail!("wing {body}, side {side}, floor {floor}: the opening \"{name}\" of {:.2} by {:.2} m has no room at {u:.2} m from the left end and {low:.2} m above the ground", half * 2.0, size.1);
                }
                out.push(placed);
            }
        }
        Ok(out)
    }

    /// Height of the highest roof at a point (x, z), or of the deck where that is flat.
    fn roof_at(&self, p: Vec2) -> Option<f32> {
        self.bodies.iter().filter(|b| b.edges.iter().all(|e| e.behind(p) > 0.0)).map(|b| if let Roof::Flat { .. } = b.roof { b.eave() } else { b.top(p) }).reduce(f32::max)
    }

    /// Outline of stairs in distance along the side and height: with steps, or as a simple slope.
    fn stairs(&self, s: &Stairs, steps: bool) -> Result<(&Edge, Vec<Vec2>, f32)> {
        let body = self.bodies.get(s.wing).context("the stairs name a wing that does not exist")?;
        let height = *body.floors.get(s.floor).context("the stairs lead to a floor that does not exist")?;
        let edge = body.edges.get(edge_of(s.side)).context("the stairs name a side that does not exist")?;
        let mut out = vec![Vec2::new(s.from, -self.depth)];
        let count = if steps { (height / 0.3).ceil() as usize } else { 1 };
        let (run, rise) = ((s.to - s.from) / count as f32, height / count as f32);
        if steps {
            out.extend((0..count).flat_map(|i| [0.0, 1.0].map(|k| Vec2::new(s.from + (i as f32 + k) * run, (i + 1) as f32 * rise))));
            // The landing continues the last step.
            out.pop();
        } else {
            out.extend([Vec2::new(s.from, 0.1), Vec2::new(s.to, height)]);
        }
        out.extend([Vec2::new(s.end, height), Vec2::new(s.end, -self.depth)]);
        Ok((edge, out, height))
    }
}

/// Mesh pieces of the near model.
#[derive(Default)]
struct Near {
    bodies: Vec<Node>,
    /// Closed pieces.
    trim: Node,
    /// Flat details on the skin of other pieces.
    sheets: Node,
}

impl Near {
    /// Adds a flat outline, counterclockwise as seen from the front.
    fn sheet(&mut self, ring: &[Vec3], color: Color) {
        self.sheets.polygon(ring, color);
    }

    /// Adds a rectangle on a wall.
    fn mark(&mut self, e: &Edge, (u0, u1): (f32, f32), (y0, y1): (f32, f32), out: f32, color: Color) {
        self.sheet(&[(u0, y0), (u1, y0), (u1, y1), (u0, y1)].map(|(u, y)| e.at(u, y, out)), color);
    }

    /// Adds a bar along a wall with a cross section in (distance from the wall, height).
    fn bar(&mut self, e: &Edge, (u0, u1): (f32, f32), section: &[(f32, f32)], color: Color) {
        let ring = |u: f32| section.iter().map(|(out, y)| e.at(u, *y, *out)).collect::<Vec<_>>();
        self.trim.skin(&[ring(u0), ring(u1)], color, color, color);
    }

    fn block(&mut self, e: &Edge, u: (f32, f32), (y0, y1): (f32, f32), (w0, w1): (f32, f32), color: Color) {
        self.bar(e, u, &[(w0, y0), (w1, y0), (w1, y1), (w0, y1)], color);
    }

    /// Adds a strip around a wing.
    fn band(&mut self, ring: &[Vec2], (y0, y1): (f32, f32), out: f32, color: Color) {
        let ring = inflate(ring, out);
        let level = |y: f32| ring.iter().map(|p| Vec3::new(p.x, y, p.y)).collect::<Vec<_>>();
        self.trim.skin(&[level(y0), level(y1)], color, color, color);
    }
}

impl Builder<'_> {
    pub fn building(&mut self, spec: &Building) -> Result<Vec<Node>> {
        let context = || format!("building \"{}\"", spec.name);
        let plan = self.plan(spec).with_context(context)?;
        let mut nodes = match self.detail {
            Detail::Near => self.near(&plan),
            Detail::Far(level) | Detail::Derived(level) => plan.far(level),
        }
        .with_context(context)?;
        nodes.iter_mut().for_each(|n| n.name = format!("{}.{}", spec.name, n.name));
        Ok(nodes)
    }

    fn plan(&self, spec: &Building) -> Result<Plan> {
        let spec = resolve(spec, &self.model.buildings, |b| b.like.clone(), |own, base| {
            merge!(own, base, Building [name] { like, seed, wings, base, depth, floors, wall, roof, tiles, rhythm, plinth, belt, cornice, corners, patches, chimneys, stairs, budget })
        })?;
        let tiles = spec.tiles.clone().unwrap_or_default();
        let color = |name: &Option<String>| if self.detail == Detail::Near { self.color(name.as_deref().unwrap_or("wall")) } else { Ok(Color::NEAR) };
        let wings = spec.wings.as_deref().unwrap_or_default();
        if wings.is_empty() {
            bail!("it needs at least one wing");
        }
        let bodies = wings.iter().map(|w| Body::new(w, &spec, &tiles, color(&w.wall.clone().or(spec.wall.clone()))?)).collect::<Result<Vec<_>>>()?;
        let mut plan = Plan { seed: spec.seed.unwrap_or(0), depth: spec.depth.unwrap_or(1.0), tiles, bodies, placed: vec![], spec };
        for (body, side) in (0..plan.bodies.len()).flat_map(|b| (0..plan.bodies[b].edges.len()).map(move |s| (b, s))) {
            let more = plan.place(body, side, &self.model.openings)?;
            plan.placed.extend(more);
        }
        Ok(plan)
    }

    fn near(&mut self, plan: &Plan) -> Result<Vec<Node>> {
        let mut out = Near::default();
        let mut fitted = vec![];
        for i in 0..plan.bodies.len() {
            let mut node = Node::new("walls");
            self.walls(plan, i, &mut node, &mut out)?;
            out.bodies.push(node);
            let mut roof = Node::new("roof");
            self.roof(plan, i, &mut roof, &mut out)?;
            out.bodies.push(roof);
            self.bands(plan, i, &mut out)?;
        }
        for p in &plan.placed {
            self.fittings(plan, p, &mut out)?;
            if let Some(name) = &p.opening.fit {
                let model = self.model;
                let e = &plan.bodies[p.body].edges[p.side];
                let m = Mat4::from_cols((-e.u).extend(0.0), Vec3::Y.extend(0.0), (-e.n).extend(0.0), e.at(p.u, p.y, 0.0).extend(1.0));
                let mut nodes = self.parts(model.prefabs.get(name).with_context(|| format!("unknown prefab {name}"))?)?;
                nodes.iter_mut().for_each(|n| n.transform(&m));
                fitted.extend(nodes);
            }
        }
        for c in plan.spec.chimneys.iter().flatten() {
            self.chimney(plan, c, &mut out)?;
        }
        for s in plan.spec.stairs.iter().flatten() {
            let (e, outline, height) = plan.stairs(s, true)?;
            let color = self.color(&s.color)?;
            let ring = |w: f32| outline.iter().map(|p| e.at(p.x, p.y, w)).collect::<Vec<_>>();
            out.trim.skin(&[ring(-0.02), ring(s.width)], color, color, color);
            if let Some((color, rail)) = &s.rail {
                let color = self.color(color)?;
                let (lean, back) = ((s.to - s.from).signum() * 0.02, height - 0.35);
                let side = [(s.from + lean, 0.1), (s.from + lean, 0.3 + rail), (s.to, height + rail), (s.end, height + rail), (s.end, back), (s.to, back)];
                let ring = |w: f32| side.iter().map(|(u, y)| e.at(*u, *y, w)).collect::<Vec<_>>();
                out.trim.skin(&[ring(s.width - 0.14), ring(s.width + 0.02)], color, color, color);
            }
        }
        self.corners(plan, &mut out)?;
        self.patches(plan, &mut out)?;
        let mut nodes = out.bodies;
        nodes.extend([Node { name: "trim".into(), ..out.trim }, Node { name: "sheets".into(), sheet: true, ..out.sheets }]);
        nodes.extend(fitted);
        nodes.retain(|n| !n.tris.is_empty() || !n.children.is_empty());
        Ok(nodes)
    }

    /// Closed skin of the walls of one wing, with the openings sunk into it.
    fn walls(&self, plan: &Plan, index: usize, node: &mut Node, out: &mut Near) -> Result<()> {
        let body = &plan.bodies[index];
        let (low, below) = (plan.foot(index), body.thick / 2.0);
        let mut upper = vec![];
        for (side, e) in body.edges.iter().enumerate() {
            let outline = body.wall(side, low, below);
            upper.extend(outline[3..].iter().map(|p| e.at(p.x, p.y, 0.0)));
            let own: Vec<&Placed> = plan.placed.iter().filter(|p| p.body == index && p.side == side).collect();
            let holes: Vec<Vec<Vec2>> = own.iter().map(|p| p.hole()).collect();
            for t in pierce(&outline, &holes)? {
                node.polygon(&t.map(|p| e.at(p.x, p.y, 0.0)), body.wall);
            }
            for (p, hole) in own.iter().zip(&holes) {
                let depth = p.opening.depth.unwrap_or(0.16);
                let reveal = self.color_or(&p.opening.reveal, body.wall)?;
                let fill = self.color(p.opening.fill.as_ref().context("an opening has no `fill`")?)?;
                for k in 0..hole.len() {
                    let (a, b) = (hole[k], hole[(k + 1) % hole.len()]);
                    node.polygon(&[e.at(a.x, a.y, 0.0), e.at(b.x, b.y, 0.0), e.at(b.x, b.y, -depth), e.at(a.x, a.y, -depth)], reveal);
                }
                node.polygon(&hole.iter().map(|q| e.at(q.x, q.y, -depth)).collect::<Vec<_>>(), fill);
                if let Some(panes) = &p.opening.panes {
                    let (color, edge) = (self.color(&panes.color)?, panes.border);
                    let height = p.size.y - p.opening.arch.unwrap_or(0.0);
                    let (y0, y1) = (p.y + height * panes.part.0, p.y + height * panes.part.1);
                    let (columns, rows) = (panes.count.0 as f32, panes.count.1 as f32);
                    let cell = Vec2::new((p.size.x - edge) / columns, (y1 - y0 - edge) / rows);
                    for (i, k) in (0..panes.count.0).flat_map(|i| (0..panes.count.1).map(move |k| (i as f32, k as f32))) {
                        let (u, y) = (p.u - p.size.x / 2.0 + edge + i * cell.x, y0 + edge + k * cell.y);
                        out.mark(e, (u, u + cell.x - edge), (y, y + cell.y - edge), SHEET - depth, color);
                    }
                }
            }
        }
        node.polygon(&body.ring.iter().rev().map(|p| Vec3::new(p.x, low, p.y)).collect::<Vec<_>>(), body.wall);
        match body.roof {
            Roof::Gable { .. } => {
                let ridge: Vec<Vec3> = upper.iter().copied().filter(|p| p.y > body.eave() + body.thick).collect();
                let (first, second) = (body.planes[0].0, body.planes[1].0);
                for side in [first, second] {
                    let e = &body.edges[side];
                    let ends = [0.0, e.length].map(|u| e.at(u, body.wall(side, low, below)[2].y, 0.0));
                    let near = |p: Vec3| ridge.iter().copied().min_by(|a, b| a.distance(p).total_cmp(&b.distance(p))).unwrap();
                    node.polygon(&[ends[0], ends[1], near(ends[1]), near(ends[0])], body.wall);
                }
            }
            Roof::Flat { parapet } => {
                let coping = self.color(&plan.tiles.coping)?;
                let top = body.eave() + parapet;
                let inner = inflate(&body.ring, -0.25);
                let n = inner.len();
                let level = |r: &[Vec2], i: usize, y: f32| Vec3::new(r[i % n].x, y, r[i % n].y);
                for i in 0..n {
                    node.polygon(&[level(&body.ring, i, top), level(&body.ring, i + 1, top), level(&inner, i + 1, top), level(&inner, i, top)], coping);
                    node.polygon(&[level(&inner, i, top), level(&inner, i + 1, top), level(&inner, i + 1, body.eave()), level(&inner, i, body.eave())], body.wall);
                }
                node.polygon(&(0..n).map(|i| level(&inner, i, body.eave())).collect::<Vec<_>>(), self.color(&plan.tiles.deck)?);
            }
            _ => node.polygon(&(0..body.edges.len()).map(|i| body.edges[i].at(0.0, body.wall(i, low, below).last().unwrap().y, 0.0)).collect::<Vec<_>>(), body.wall),
        }
        Ok(())
    }

    /// Closed roof over one wing, with its ridges, lines and repaired spots.
    fn roof(&self, plan: &Plan, index: usize, node: &mut Node, out: &mut Near) -> Result<()> {
        let body = &plan.bodies[index];
        if let Roof::Flat { .. } = body.roof {
            return Ok(());
        }
        let tiles = &plan.tiles;
        let (color, edge, under) = (self.color(&tiles.color)?, self.color(&tiles.edge)?, self.color(&tiles.under)?);
        let slopes = body.slopes();
        let down = |p: Vec3| p - Vec3::Y * body.thick;
        if let Roof::Hip { .. } = body.roof {
            slopes.iter().for_each(|s| node.polygon(s, color));
            slopes.iter().for_each(|s| node.polygon(&[s[1], s[0], down(s[0]), down(s[1])], edge));
            node.polygon(&slopes.iter().rev().map(|s| down(s[0])).collect::<Vec<_>>(), under);
        } else {
            // Cross sections at both ends, through the lower edges and the ridge.
            let section = |end: usize| -> Vec<Vec3> {
                let line: Vec<Vec3> = match &slopes[..] {
                    [a, b] => vec![a[end], a[3 - end], b[1 - end]],
                    s => vec![s[0][end], s[0][3 - end]],
                };
                line.iter().copied().chain(line.iter().rev().map(|p| down(*p))).collect()
            };
            node.skin(&[section(0), section(1)], edge, edge, edge);
            for t in &mut node.tris {
                let y = t.cross().normalize().y;
                t.c = if y > 0.3 { color } else if y < -0.3 { under } else { edge };
            }
        }
        if let Some(ridge) = &tiles.ridge {
            let ridge = self.color(ridge)?;
            let mut lines: Vec<(Vec3, Vec3)> = vec![];
            for s in &slopes {
                match (&s[..], body.roof) {
                    (_, Roof::Shed { .. }) => {}
                    ([_, _, b, a], Roof::Gable { .. }) => lines.push((*a, *b)),
                    ([_, end, b, a], _) => lines.extend([(*a, *b), (*end, *b)]),
                    ([_, end, b], _) => lines.push((*end, *b)),
                    _ => {}
                }
            }
            // Both slopes at a ridge name the same line.
            let mut done: Vec<(Vec3, Vec3)> = vec![];
            for (a, b) in lines {
                if done.iter().any(|(c, d)| (a.distance(*c) + b.distance(*d)).min(a.distance(*d) + b.distance(*c)) < 0.01) {
                    continue;
                }
                done.push((a, b));
                let side = (b - a).cross(Vec3::Y).normalize() * 0.15;
                let up = side.cross(b - a).normalize();
                let up = up * up.y.signum();
                let ring = |p: Vec3| vec![p - side - up * 0.1, p + side - up * 0.1, p + up * 0.09];
                out.trim.skin(&[ring(a), ring(b)], ridge, ridge, ridge);
            }
        }
        for (k, s) in slopes.iter().enumerate() {
            let along = (s[1] - s[0]).normalize();
            let normal = (s[1] - s[0]).cross(s[2] - s[0]).normalize();
            let rise = normal.cross(along);
            let at = |u: f32, v: f32| s[0] + along * u + rise * v + normal * SHEET;
            let flat = |p: Vec3| Vec2::new((p - s[0]).dot(along), (p - s[0]).dot(rise));
            let shape: Vec<Vec2> = s.iter().map(|p| flat(*p)).collect();
            let length = shape[1].x;
            // Height of the slope above a point of its lower edge.
            let height = |u: f32| {
                (1..shape.len()).filter_map(|i| {
                    let (a, b) = (shape[i], shape[(i + 1) % shape.len()]);
                    (u >= a.x.min(b.x) && u <= a.x.max(b.x) && (a.x - b.x).abs() > 1e-4).then(|| a.y + (b.y - a.y) * (u - a.x) / (b.x - a.x))
                }).fold(0.0, f32::max)
            };
            if let Some((color, step)) = &tiles.lines {
                let color = self.color(color)?;
                let count = (length / step).round() as usize;
                for i in 1..count {
                    let u = length * i as f32 / count as f32;
                    let half = step * 0.14;
                    let top = height(u - half).min(height(u + half)) - 0.12;
                    if top > 0.5 {
                        out.sheet(&[at(u - half, 0.0), at(u + half, 0.0), at(u + half, top), at(u - half, top)], color);
                    }
                }
            }
            if let Some((color, count)) = &tiles.patches {
                let color = self.color(color)?;
                for i in 0..*count {
                    let pick = |j: usize| draw(plan.seed, &[3, index, k, i, j]);
                    let (w, h) = (0.8 + 1.6 * pick(0), 0.5 + 1.1 * pick(1));
                    let u = (length - w) * pick(2);
                    let room = height(u).min(height(u + w)) - 0.15 - h;
                    if length > w && room > 0.0 {
                        let v = room * pick(3);
                        // Above the lines.
                        out.sheet(&[at(u, v), at(u + w, v), at(u + w, v + h), at(u, v + h)].map(|p| p + normal * SHEET), color);
                    }
                }
            }
        }
        Ok(())
    }

    fn bands(&self, plan: &Plan, index: usize, out: &mut Near) -> Result<()> {
        let body = &plan.bodies[index];
        let given = |b: &Option<Band>| b.clone().filter(|b| b.height > 0.0);
        if let Some(b) = plan.plinth(index) {
            out.band(&body.ring, (-plan.depth, b.height), b.out, self.color(&b.color)?);
        }
        if let Some(b) = given(&plan.spec.belt) {
            for y in &body.floors[1..body.floors.len() - 1] {
                out.band(&body.ring, (y - b.height, *y), b.out, self.color(&b.color)?);
            }
        }
        if let Some(b) = given(&plan.spec.cornice) {
            let color = self.color(&b.color)?;
            match body.roof {
                Roof::Flat { parapet } => {
                    let top = body.eave() + parapet;
                    for e in &body.edges {
                        out.block(e, (-b.out, e.length + b.out), (top - b.height, top + 0.03), (-0.12, b.out), color);
                    }
                }
                Roof::Hip { .. } => out.band(&body.ring, (body.eave() - b.height, body.eave() + 0.02), b.out, color),
                _ => {
                    for (side, slope, _) in &body.planes {
                        let e = &body.edges[*side];
                        let y = body.eave() - b.out * slope;
                        out.bar(e, (0.0, e.length), &[(-0.05, y - b.height), (b.out, y - b.height * 0.4), (b.out, y + 0.02), (-0.05, y + 0.02)], color);
                    }
                }
            }
        }
        Ok(())
    }

    fn fittings(&self, plan: &Plan, p: &Placed, out: &mut Near) -> Result<()> {
        let e = &plan.bodies[p.body].edges[p.side];
        let o = &p.opening;
        let (u0, u1, y0, y1) = (p.u - p.size.x / 2.0, p.u + p.size.x / 2.0, p.y, p.y + p.size.y);
        if let Some((color, width)) = &o.surround {
            let color = self.color(color)?;
            let inner = p.hole();
            let mut outer = inflate(&inner, *width);
            (outer[0].y, outer[1].y) = (y0, y0);
            for k in 1..inner.len() {
                let j = (k + 1) % inner.len();
                out.sheet(&[inner[k], outer[k], outer[j], inner[j]].map(|q| e.at(q.x, q.y, SHEET)), color);
            }
        }
        if let Some(color) = &o.sill {
            out.bar(e, (u0 - 0.1, u1 + 0.1), &[(-0.02, y0), (0.11, y0 - 0.015), (-0.02, y0 - 0.1)], self.color(color)?);
        }
        if let Some(color) = &o.shutters {
            let color = self.color(color)?;
            for (hinge, end) in [(u0, u0 - p.size.x / 2.0 + 0.03), (u1, u1 + p.size.x / 2.0 - 0.03)] {
                let ring = |y: f32| [(hinge, -0.004), (end, 0.07), (end, -0.02)].map(|(u, w)| e.at(u, y, w)).to_vec();
                out.trim.skin(&[ring(y0 + 0.01), ring(y1 - 0.01)], color, color, color);
            }
        }
        if let Some(b) = &o.balcony {
            let (color, rail) = (self.color(&b.color)?, self.color(&b.rail)?);
            let (u0, u1, top) = (u0 - b.over, u1 + b.over, y0 + 0.95);
            out.block(e, (u0, u1), (y0 - 0.16, y0 - 0.01), (-0.02, b.out), color);
            if b.bars > 0.0 {
                let edge = b.out - 0.04;
                let count = ((u1 - u0) / b.bars).round() as usize;
                out.mark(e, (u0, u1), (top - 0.05, top), edge, rail);
                for i in 0..=count {
                    let u = u0 + 0.02 + (u1 - u0 - 0.04) * i as f32 / count as f32;
                    out.mark(e, (u - 0.018, u + 0.018), (y0 - 0.02, top - 0.05), edge, rail);
                }
                // The sides show their inner face as well.
                let count = (b.out / b.bars).round() as usize;
                for (u, flip) in [(u0, false), (u0, true), (u1, false), (u1, true)] {
                    let mut strip = |w: (f32, f32), y: (f32, f32)| {
                        let mut ring = [(w.0, y.0), (w.1, y.0), (w.1, y.1), (w.0, y.1)].map(|(w, y)| e.at(u, y, w));
                        if flip {
                            ring.reverse();
                        }
                        out.sheet(&ring, rail);
                    };
                    strip((0.0, edge), (top - 0.05, top));
                    (1..count).map(|i| edge * i as f32 / count as f32).for_each(|w| strip((w - 0.018, w + 0.018), (y0 - 0.02, top - 0.05)));
                }
            } else {
                out.block(e, (u0, u1), (y0 - 0.1, top), (b.out - 0.12, b.out + 0.01), rail);
                for u in [(u0 - 0.01, u0 + 0.12), (u1 - 0.12, u1 + 0.01)] {
                    out.block(e, u, (y0 - 0.1, top), (-0.02, b.out - 0.06), rail);
                }
            }
        }
        if let Some(a) = &o.awning {
            let (u0, u1, top) = (u0 - a.over, u1 + a.over, y1 + 0.25);
            out.bar(e, (u0, u1), &[(-0.02, top), (a.out, top - a.drop), (-0.02, top - a.drop - 0.02)], self.color(&a.color)?);
            if let Some((color, count)) = &a.stripes {
                let color = self.color(color)?;
                let width = (u1 - u0) / (count * 2 + 1) as f32;
                for u in (0..*count).map(|i| u0 + width * (i * 2 + 1) as f32) {
                    let lift = SHEET / 2.0;
                    out.sheet(&[(u, a.out, top - a.drop), (u + width, a.out, top - a.drop), (u + width, 0.0, top), (u, 0.0, top)].map(|(u, w, y)| e.at(u, y + lift, w + lift)), color);
                }
            }
        }
        if let Some(color) = o.steps.as_ref().filter(|_| p.low) {
            let color = self.color(color)?;
            let count = (y0 / 0.2).ceil() as usize;
            for k in 0..count {
                let (more, y) = (k as f32, y0 * (count - k) as f32 / count as f32 - 0.01);
                out.block(e, (u0 - 0.2 - more * 0.12, u1 + 0.2 + more * 0.12), (-plan.depth, y), (-0.02, 0.45 + more * 0.32), color);
            }
        }
        Ok(())
    }

    fn chimney(&self, plan: &Plan, c: &Chimney, out: &mut Near) -> Result<()> {
        let (color, cap) = (self.color(&c.color)?, self.color(&c.cap)?);
        let at = Vec2::new(c.at.0, c.at.1);
        let roof = plan.roof_at(at).with_context(|| format!("the chimney at ({:.1}, {:.1}) stands over no wing", at.x, at.y))?;
        let (half, top) = (Vec2::new(c.size.0, c.size.1) / 2.0, roof + c.over);
        let ring = |grow: f32, y: f32| [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, z)| Vec3::new(at.x + x * (half.x + grow), y, at.y + z * (half.y + grow))).to_vec();
        out.trim.skin(&[ring(0.0, roof - half.max_element() - 0.2), ring(0.0, top)], color, color, color);
        out.trim.skin(&[ring(0.08, top - 0.02), ring(0.08, top + 0.1)], cap, cap, cap);
        let mut mouth = ring(-0.1, top + 0.1 + SHEET);
        mouth.reverse();
        out.sheet(&mouth, self.color("dark")?);
        Ok(())
    }

    /// Lays stones around the corners of the walls.
    fn corners(&self, plan: &Plan, out: &mut Near) -> Result<()> {
        let Some(c) = plan.spec.corners.as_ref().filter(|c| c.height > 0.0) else { return Ok(()) };
        let color = self.color(&c.color)?;
        let step = c.step.unwrap_or(c.height);
        for (index, body) in plan.bodies.iter().enumerate() {
            for i in 0..if c.front { 2 } else { body.edges.len() } {
                let before = (i + body.edges.len() - 1) % body.edges.len();
                let low = plan.foot(index).max(0.0) + 0.05;
                let count = ((body.limit(i, 0.0) - low - c.height * 0.5) / step).ceil().max(0.0) as usize;
                for k in 0..count {
                    let y = (low + k as f32 * step, (low + k as f32 * step + c.height).min(body.limit(i, 0.0)));
                    let (long, short) = if k % 2 == 0 { c.length } else { (c.length.1, c.length.0) };
                    let length = body.edges[before].length;
                    for (side, u) in [(i, (-0.02, long)), (before, (length - short, length + 0.02))] {
                        let e = &body.edges[side];
                        let covered = [u.0, u.1].iter().any(|u| plan.covered(index, e.at(*u, (y.0 + y.1) / 2.0, 0.03)));
                        let opened = plan.placed.iter().any(|p| p.body == index && p.side == side && p.u + p.half() > u.0 && p.u - p.half() < u.1 && p.y < y.1 && p.y + p.size.y > y.0);
                        if !covered && !opened {
                            out.mark(e, u, y, 0.02, color);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Scatters spots of other colors over the walls, away from openings.
    fn patches(&self, plan: &Plan, out: &mut Near) -> Result<()> {
        let sides: Vec<(usize, usize)> = (0..plan.bodies.len()).flat_map(|b| (0..plan.bodies[b].edges.len()).map(move |s| (b, s))).collect();
        let total: f32 = sides.iter().map(|(b, s)| plan.bodies[*b].edges[*s].length).sum();
        let mut taken: Vec<(usize, usize, Vec2, Vec2)> = plan.placed.iter().map(|p| (p.body, p.side, Vec2::new(p.u - p.half() - 0.1, p.y - 0.15), Vec2::new(p.u + p.half() + 0.1, p.y + p.size.y + 0.1))).collect();
        for (kind, patches) in plan.spec.patches.iter().flatten().enumerate() {
            let color = self.color(&patches.color)?;
            for i in 0..patches.count {
                // A spot without room is tried again elsewhere a few times.
                for attempt in 0..12 {
                    let pick = |j: usize| draw(plan.seed, &[4, kind, i, attempt, j]);
                    let mut along = pick(0) * total;
                    let (b, s) = sides.iter().copied().find(|(b, s)| {
                        along -= plan.bodies[*b].edges[*s].length;
                        along < 0.0
                    }).unwrap_or(sides[0]);
                    let (body, low) = (&plan.bodies[b], plan.foot(b).max(0.0) + 0.07);
                    let e = &body.edges[s];
                    let stone = Vec2::new(patches.size.0 * (0.6 + 0.4 * pick(1)), patches.size.1 * (0.6 + 0.4 * pick(2)));
                    let size = if patches.stones > 1 { stone * Vec2::new(2.5, patches.stones.div_ceil(2) as f32) } else { stone };
                    let u = 0.1 + (e.length - size.x - 0.2) * pick(3);
                    let y = low + ((body.limit(s, u) - low) * patches.below - size.y).max(0.0) * pick(4);
                    let (from, to) = (Vec2::new(u, y), Vec2::new(u, y) + size);
                    let corners = [from, Vec2::new(to.x, from.y), to, Vec2::new(from.x, to.y)];
                    let free = body.wall != color
                        && size.x + 0.2 < e.length
                        && corners.iter().all(|q| q.y + 0.05 < body.limit(s, q.x) && !plan.covered(b, e.at(q.x, q.y, 0.05)))
                        && !taken.iter().any(|t| t.0 == b && t.1 == s && t.2.cmplt(to).all() && from.cmplt(t.3).all());
                    if free {
                        taken.push((b, s, from, to));
                        if patches.stones > 1 {
                            for k in 0..patches.stones {
                                let (row, column) = ((k / 2) as f32, (k % 2) as f32);
                                let at = from + stone * Vec2::new(column + 0.5 * (row % 2.0), row);
                                out.mark(e, (at.x, at.x + stone.x - 0.05), (at.y, at.y + stone.y - 0.05), SHEET, color);
                            }
                        } else {
                            let shift = |k: usize| (Vec2::new(pick(5 + k), pick(9 + k)) - 0.5) * size * 0.3;
                            out.sheet(&[0, 1, 2, 3].map(|k| corners[k] + shift(k)).map(|q| e.at(q.x.clamp(0.0, e.length), q.y.max(low), SHEET)), color);
                        }
                        break;
                    }
                }
            }
        }
        Ok(())
    }
}

impl Plan {
    /// Simple walls and roofs, and at the first level the largest of the fittings.
    fn far(&self, level: usize) -> Result<Vec<Node>> {
        let color = Color::NEAR;
        let (mut walls, mut roof) = (Node::new("walls"), Node::new("roof"));
        let mut ghosts = vec![];
        for (index, body) in self.bodies.iter().enumerate() {
            let points: Vec<Vec3> = (0..body.edges.len()).flat_map(|i| body.wall(i, -self.depth, 0.0).into_iter().map(move |p| body.edges[i].at(p.x, p.y, 0.0))).collect();
            let mut ghost = Node { name: "inside".into(), ghost: true, ..Default::default() };
            ghost.hull(&points, color);
            ghosts.push(ghost);
            for side in 0..body.edges.len() {
                let e = &body.edges[side];
                let outline = body.wall(side, -self.depth, 0.0);
                let middle = outline.iter().sum::<Vec2>() / outline.len() as f32;
                if !outline.iter().map(|p| p.lerp(middle, 0.05).max(Vec2::new(0.0, 0.1))).all(|p| self.covered(index, e.at(p.x, p.y, 0.05))) {
                    walls.polygon(&outline.iter().map(|p| e.at(p.x, p.y, 0.0)).collect::<Vec<_>>(), color);
                }
            }
            for s in body.slopes() {
                roof.polygon(&s, color);
                if level == 0 && !matches!(body.roof, Roof::Flat { .. }) {
                    let down = Vec3::Y * body.thick;
                    roof.polygon(&[s[1], s[0], s[0] - down, s[1] - down], color);
                }
            }
        }
        if level > 0 {
            return Ok([vec![walls, roof], ghosts].concat());
        }
        let mut near = Near::default();
        for c in self.spec.chimneys.iter().flatten() {
            let (at, half) = (Vec2::new(c.at.0, c.at.1), Vec2::new(c.size.0, c.size.1) / 2.0);
            let y = self.roof_at(at).unwrap_or(0.0);
            let ring = |y: f32| [(1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)].map(|(x, z)| Vec3::new(at.x + x * half.x, y, at.y + z * half.y)).to_vec();
            let (low, high) = (ring(y - half.max_element() - 0.1), ring(y + c.over + 0.1));
            (0..4).for_each(|i| near.trim.polygon(&[low[i], low[(i + 1) % 4], high[(i + 1) % 4], high[i]], color));
            near.trim.polygon(&high, color);
        }
        for s in self.spec.stairs.iter().flatten() {
            let (e, outline, _) = self.stairs(s, false)?;
            let ring = |w: f32| outline.iter().map(|p| e.at(p.x, p.y, w)).collect::<Vec<_>>();
            let mut wedge = Node::default();
            wedge.skin(&[ring(-0.02), ring(s.width)], color, color, color);
            near.trim.tris.extend(front(wedge.tris, e));
        }
        // Fittings in the order of the area that they show.
        let mut pieces: Vec<(f32, Vec<Tri>)> = vec![];
        for p in &self.placed {
            let e = &self.bodies[p.body].edges[p.side];
            let (u0, u1, y) = (p.u - p.size.x / 2.0, p.u + p.size.x / 2.0, (p.y, p.y + p.size.y));
            let mut add = |area: f32, f: &dyn Fn(&mut Near)| {
                let mut piece = Near::default();
                f(&mut piece);
                pieces.push((area, front([piece.trim.tris, piece.sheets.tris].concat(), e)));
            };
            let area = p.size.x * p.size.y;
            add(area, &|n| n.mark(e, (u0, u1), y, 0.04, color));
            if p.opening.shutters.is_some() {
                add(area * 0.6, &|n| n.mark(e, (p.u - p.half(), p.u + p.half()), y, 0.03, color));
            }
            if let Some(a) = &p.opening.awning {
                let (u, top) = ((u0 - a.over, u1 + a.over), y.1 + 0.25);
                add(p.size.x * a.out, &|n| n.bar(e, u, &[(-0.02, top), (a.out, top - a.drop), (-0.02, top - a.drop - 0.02)], color));
            }
            if let Some(b) = &p.opening.balcony {
                let top = if b.bars > 0.0 { y.0 } else { y.0 + 0.95 };
                add(p.size.x * (top - y.0 + 0.4), &|n| n.block(e, (u0 - b.over, u1 + b.over), (y.0 - 0.16, top), (-0.02, b.out), color));
            }
        }
        pieces.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut count = walls.tris.len() + roof.tris.len() + near.trim.tris.len();
        let target = self.spec.budget.unwrap_or(BUDGET.0 + BUDGET.1 * (self.bodies.len() - 1));
        let mut fittings = Node::new("fittings");
        for (_, piece) in pieces {
            if count + piece.len() <= target {
                count += piece.len();
                fittings.tris.extend(piece);
            }
        }
        Ok([vec![walls, roof, Node { name: "trim".into(), ..near.trim }, fittings], ghosts].concat())
    }
}

/// Leaves out the triangles that turn toward the wall that carries them.
fn front(mut tris: Vec<Tri>, e: &Edge) -> Vec<Tri> {
    tris.retain(|t| t.cross().normalize().dot(e.n) > -0.9);
    tris
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::levels;
    use crate::mesh::bounds;
    use crate::spec::Model;

    fn model(house: &str) -> Model {
        let text = format!(
            r#"(name: "t", grounded: true,
            palette: {{"wall": (200, 200, 200), "roof": (150, 80, 60), "roof_edge": (120, 60, 50), "eave": (90, 80, 70), "deck": (170, 160, 150), "coping": (180, 170, 160), "glass": (20, 30, 40), "door": (90, 60, 40), "dark": (0, 0, 0), "trim": (210, 200, 180)}},
            openings: {{
                "window": (size: (0.9, 1.2), at: 0.9, fill: "glass"),
                "shutters": (like: "window", shutters: "trim", sill: "trim", panes: (color: "trim", count: (2, 2))),
                "arch": (size: (1.2, 2.2), arch: 0.5, fill: "door", surround: ("trim", 0.2)),
                "entry": (like: "arch", steps: "trim"),
                "balcony": (size: (0.9, 2.1), at: 0.02, fill: "glass", balcony: (color: "trim", out: 0.9, rail: "dark"), awning: (color: "trim", out: 0.8, drop: 0.3, stripes: ("dark", 2))),
                "maybe": (like: "window", or: ("arch", 0.5)),
            }},
            buildings: {{"base": (floors: [2.8, 2.6], roof: Hip(), like: "root"), "root": (floors: [3.0], seed: 7), "loop": (like: "loop")}},
            parts: [Building(name: "house", {house})])"#
        );
        crate::load::parse(&text).unwrap()
    }

    fn near(m: &Model) -> Result<Vec<Node>> {
        Builder { model: m, detail: Detail::Near }.parts(&m.parts)
    }

    fn plan(m: &Model) -> Plan {
        let crate::spec::Part::Building(spec) = &m.parts[0] else { unreachable!() };
        Builder { model: m, detail: Detail::Near }.plan(spec).unwrap()
    }

    /// Distances of all openings from the left end of a side.
    fn along(m: &Model, body: usize, side: usize) -> Vec<f32> {
        plan(m).placed.iter().filter(|p| p.body == body && p.side == side).map(|p| (p.u * 100.0).round() / 100.0).collect()
    }

    const ROOFS: [&str; 6] = ["Gable()", "Gable(along: Z, pitch: 30.0, verge: 0.0)", "Hip()", "Shed(high: left)", "Shed(high: back)", "Flat()"];
    const FRONT: &str = r#"front: [["window", "arch", "shutters"], ["shutters", "balcony", "window"]], back: [["arch", "", "window"]]"#;

    #[test]
    fn walls_and_roofs_are_closed() {
        let look = r#"tiles: (ridge: "trim", lines: ("dark", 0.8), patches: ("dark", 2)), plinth: (color: "trim", height: 0.3, out: 0.05), belt: (color: "trim", height: 0.2, out: 0.1), cornice: (color: "trim", height: 0.2, out: 0.1),
            corners: (color: "trim", length: (0.6, 0.3), height: 0.3), patches: [(color: "dark", count: 5, size: (0.5, 0.3)), (color: "trim", count: 2, size: (0.3, 0.2), stones: 3)],
            chimneys: [(at: (1.0, 0.5), color: "trim", cap: "trim")], stairs: [(side: right, from: 0.5, to: 3.0, end: 4.5, color: "trim", rail: ("dark", 0.8))]"#;
        let mut houses: Vec<String> = ROOFS.iter().map(|r| format!(r#"roof: {r}, floors: [2.9, 2.8], wings: [(x: (-4.5, 4.5), z: (-3.0, 3.5), {FRONT})], {look}"#)).collect();
        houses.push(r#"roof: Hip(), wings: [(outline: [(-2.0, -3.0), (2.0, -3.0), (3.0, 0.0), (0.5, 3.0), (-3.0, 1.0)], edges: [[["entry"]], [["window"]]])], tiles: (ridge: "trim")"#.into());
        houses.push(r#"roof: Flat(), wings: [(outline: [(-3.0, 1.0), (0.5, 3.0), (3.0, 0.0), (2.0, -3.0), (-2.0, -3.0)], edges: [[], [], [], [["entry"]]])], cornice: (color: "trim", height: 0.2, out: 0.1)"#.into());
        for house in houses {
            for n in near(&model(&house)).unwrap().iter().filter(|n| !n.sheet) {
                assert!(n.open_edges() == 0 && n.volume() > 0.0, "{}: {house}", n.name);
            }
        }
    }

    #[test]
    fn levels_keep_the_outline_with_few_triangles() {
        for (roof, expected) in ROOFS.into_iter().zip([14, 14, 14, 10, 10, 10]) {
            let m = model(&format!(r#"roof: {roof}, floors: [2.9, 2.8], wings: [(x: (-4.5, 4.5), z: (-3.0, 3.5), {FRONT})], chimneys: [(at: (1.0, 0.5), color: "trim", cap: "trim")]"#));
            let mut nodes = near(&m).unwrap();
            crate::hidden::remove(&mut nodes);
            nodes.iter_mut().for_each(Node::open_ground);
            let tris: Vec<Tri> = nodes.iter().flat_map(|n| n.tris.clone()).collect();
            let far = levels::build(&m, &tris).unwrap();
            assert_eq!((far.len(), far[1].tris.len()), (2, expected), "{roof}");
            assert!((40..=60).contains(&far[0].tris.len()), "{roof}: {}", far[0].tris.len());
            let ((lo, hi), (low, high)) = (bounds(tris.iter()), bounds(far[1].tris.iter()));
            assert!((lo.x - low.x).abs() < 0.05 && (hi.x - high.x).abs() < 0.05 && (lo.y - low.y).abs() < 1e-3, "{roof}");
            // The colors of the glass and of the door stand beside each other at the first level.
            let shown = |rgb: [f32; 3]| far[0].tris.iter().any(|t| t.c.rgb == rgb);
            let near = |name: &str| Builder { model: &m, detail: Detail::Near }.color(name).unwrap().rgb;
            assert!(shown(near("glass")) && shown(near("door")) && shown(near("wall")), "{roof}");
        }
    }

    #[test]
    fn openings_spread_over_the_free_length() {
        let wide = r#"(x: (-6.0, 6.0), z: (0.0, 5.0), front: [["window", "window", "window", "window"]])"#;
        assert_eq!(along(&model(&format!("wings: [{wide}]")), 0, 0), [1.5, 4.5, 7.5, 10.5]);
        // A wing before the middle divides the side, and one at the end shortens it.
        assert_eq!(along(&model(&format!("wings: [{wide}, (x: (-2.0, 2.0), z: (-3.0, 1.0))]")), 0, 0), [1.0, 3.0, 9.0, 11.0]);
        assert_eq!(along(&model(&format!("wings: [{wide}, (x: (2.0, 6.0), z: (-3.0, 1.0))]")), 0, 0), [5.0, 7.0, 9.0, 11.0]);
        // Gaps count, but show nothing.
        assert_eq!(along(&model(r#"wings: [(x: (-3.0, 3.0), z: (0.0, 5.0), front: [["window", "", "window"]])]"#), 0, 0), [1.0, 5.0]);
        assert_eq!(along(&model(r#"rhythm: (step: 2.0, of: ["window"]), wings: [(x: (-3.0, 3.0), z: (0.0, 4.0), left: [])]"#), 0, 0), [1.0, 3.0, 5.0]);
        assert!(along(&model(r#"rhythm: (step: 2.0, of: ["window"]), wings: [(x: (-3.0, 3.0), z: (0.0, 4.0), left: [])]"#), 0, 1).is_empty());
    }

    #[test]
    fn the_seed_decides_about_alternatives() {
        let sizes = |seed: u32| {
            let m = model(&format!(r#"seed: {seed}, wings: [(x: (-9.0, 9.0), z: (0.0, 5.0), front: [["maybe", "maybe", "maybe", "maybe", "maybe", "maybe", "maybe", "maybe"]])]"#));
            plan(&m).placed.iter().map(|p| p.size.y).collect::<Vec<_>>()
        };
        assert_eq!(sizes(1), sizes(1));
        assert!((2..12).any(|s| sizes(s) != sizes(1)));
        assert!(sizes(1).contains(&1.2) && sizes(1).contains(&2.2));
    }

    #[test]
    fn missing_entries_come_from_the_named_building() {
        let m = model(r#"like: "base", wings: [(x: (-3.0, 3.0), z: (0.0, 4.0))]"#);
        let p = plan(&m);
        assert_eq!((p.seed, p.bodies[0].floors.len()), (7, 3));
        assert!(matches!(p.bodies[0].roof, Roof::Hip { .. }));
    }

    #[test]
    fn mistakes_are_reported() {
        for (house, message) in [
            (r#"wings: []"#, "at least one wing"),
            (r#"wings: [(x: (3.0, -3.0), z: (0.0, 4.0))]"#, "smaller value first"),
            (r#"wings: [(outline: [(0.0, 0.0), (4.0, 0.0), (1.0, 1.0), (0.0, 4.0)], roof: Flat())]"#, "convex"),
            (r#"wings: [(outline: [(0.0, 0.0), (4.0, 0.0), (0.0, 4.0)])]"#, "hip or a flat roof"),
            (r#"like: "castle", wings: [(x: (-3.0, 3.0), z: (0.0, 4.0))]"#, "\"castle\"; there are base, loop, root"),
            (r#"like: "loop", wings: [(x: (-3.0, 3.0), z: (0.0, 4.0))]"#, "leads back to itself"),
            (r#"wings: [(x: (-3.0, 3.0), z: (0.0, 4.0), front: [["gate"]])]"#, "\"gate\""),
            (r#"wings: [(x: (-1.0, 1.0), z: (0.0, 4.0), front: [["window", "window", "window"]])]"#, "has no room"),
            (r#"wings: [(x: (-3.0, 3.0), z: (0.0, 4.0), front: [["window"], ["window"], ["window"]])]"#, "given for 3 floors"),
            (r#"wings: [(x: (-3.0, 3.0), z: (0.0, 4.0))], chimneys: [(at: (9.0, 0.0), color: "trim", cap: "trim")]"#, "over no wing"),
        ] {
            let error = format!("{:#}", near(&model(house)).err().unwrap_or_else(|| panic!("accepted: {house}")));
            assert!(error.contains(message), "{error}");
        }
    }
}
