//! What lies and stands on the ground of a map: roads, crossings, fields, woods, props, wires and names. It is computed once when the terrain is built, and the same map always gives the same layout.
//!
//! Points are world coordinates as in the rest of the crate: X to the east and Z to the south, which a `DVec2` holds as its `x` and `y`. Of things that lie on each other, later ones cover earlier ones, and roads cover everything else.

mod build;
mod fields;
mod grid;
mod misplaced;
mod roads;
mod shape;
mod streets;
mod town;
mod way;

use crate::noise::{noise, smooth};
use crate::trees::{Order, Stand};
pub use build::in_parallel;
use glam::{DQuat, DVec2, DVec3};
use grid::Grid;
use kazakiri_data::problem::Item;
use kazakiri_data::prop::Prop;
use kazakiri_data::{Color, Id, Plant, Surface, Text};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Side of the cells in which things are looked up.
pub const CELL: f64 = 32.0;
/// Width of the irregular edge of a cover relative to the width over which it fades.
const RAGGED: f64 = 3.3;

/// Definition that the layout uses.
#[derive(Clone, Debug)]
pub struct Used<T> {
    pub id: Id,
    pub value: Arc<T>,
}

/// Everything on the ground of a map. Entries refer to each other by their index.
#[derive(Clone, Default)]
pub struct Layout {
    pub surfaces: Vec<Used<Surface>>,
    pub props: Vec<Used<Prop>>,
    pub plants: Vec<Used<Plant>>,
    /// From the narrowest to the widest.
    pub roads: Vec<Road>,
    pub crossings: Vec<Crossing>,
    /// Areas with vegetation and an irregular edge or a sharp one.
    pub covers: Vec<Cover>,
    /// Fields, squares, yards and other ground with sharp edges.
    pub patches: Vec<Patch>,
    pub things: Vec<Thing>,
    pub wires: Vec<Wire>,
    pub names: Vec<Name>,
    /// Mistakes in the map with which it can still be used.
    pub remarks: Vec<Remark>,
    /// Points through which roads with a mistake should lead. They do not change the ground.
    pub lost: Vec<Vec<DVec2>>,
    pub(crate) pads: Vec<Pad>,
    /// Compositions in the middle of towns, by the names of these.
    squares: Vec<(String, streets::Square)>,
    /// Distances from the middle to the edge of towns for which all streets have been tried.
    pub(crate) reaches: BTreeMap<String, f64>,
    /// Plants on natural land and on covers.
    pub(crate) stands: Vec<Stand>,
    /// Plants on the patches of every surface.
    pub(crate) sown: Vec<Vec<(usize, Order)>>,
    /// Single plants.
    pub(crate) planted: Vec<Planted>,
    /// Road and piece of every item in `on_roads`.
    pieces: Vec<(u32, u32)>,
    on_roads: Grid,
    on_pads: Grid,
    on_patches: Grid,
    on_things: Grid,
    on_planted: Grid,
}

/// Mistake of the author of a map.
#[derive(Clone, Debug, PartialEq)]
pub struct Remark {
    /// Entry of the map that causes it.
    pub item: Item,
    pub message: String,
}

/// Plant that stands at a given place.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Planted {
    pub plant: u32,
    pub at: DVec2,
    pub heading: f32,
    /// Height from 0 for the smallest to 1 for the largest of its kind.
    pub size: f32,
    pub tone: f32,
    pub rank: f32,
}

/// Road with its middle line on the graded ground.
#[derive(Clone, Debug)]
pub struct Road {
    /// Name in the map, which several parts of a road may share, or that of the town with the number of the street.
    pub name: String,
    pub surface: usize,
    pub color: Color,
    /// Half of the width without the shoulders.
    pub half: f64,
    /// Width of the shoulder on each side.
    pub shoulder: f64,
    /// Two or more points, between which the road is straight.
    pub points: Vec<RoadPoint>,
}

#[derive(Clone, Copy, Debug)]
pub struct RoadPoint {
    pub at: DVec3,
    /// Way from the beginning of the road.
    pub way: f64,
    /// Horizontal direction to the right, along which the edges of both neighbouring pieces meet. It is longer than 1 in bends.
    pub right: DVec2,
}

impl Road {
    /// Corners of the strip between two distances from the middle, positive to the right, on the piece that begins at a point. The strips of neighbouring pieces meet without a gap. Seen from above, the corners run clockwise if `left` is less than `right`.
    pub fn strip(&self, piece: usize, left: f64, right: f64) -> [DVec3; 4] {
        let corner = |p: &RoadPoint, offset: f64| p.at + DVec3::new(p.right.x, 0.0, p.right.y) * offset;
        let [a, b] = [&self.points[piece], &self.points[piece + 1]];
        [corner(a, left), corner(b, left), corner(b, right), corner(a, right)]
    }

    pub fn length(&self) -> f64 {
        self.points[self.points.len() - 1].way
    }

    /// Place beside a piece as its share of the piece and its distance from the middle to the right. Beyond the ends of the piece there is none.
    fn beside(&self, piece: usize, p: DVec2) -> Option<(f64, f64)> {
        let [a, b] = [&self.points[piece], &self.points[piece + 1]];
        let (from, to) = (flat(a.at), flat(b.at));
        let ahead = (to - from).normalize_or(DVec2::X);
        let offset = ahead.perp_dot(p - from);
        // Ways ahead from the lines through the ends along which the edges of the pieces meet.
        let past = |end: DVec2, right: DVec2| (p - end - right * offset).dot(ahead);
        let (before, after) = (past(from, a.right), past(to, b.right));
        // Rounding must not leave a gap between two pieces.
        (before > -1e-6 && after < 1e-6).then(|| ((before / (before - after).max(1e-9)).clamp(0.0, 1.0), offset))
    }

    /// Distance of a place from the middle of a piece, and the height of the road there.
    fn near(&self, piece: usize, p: DVec2) -> (f64, f64) {
        let [a, b] = [&self.points[piece], &self.points[piece + 1]];
        let (share, away) = self.beside(piece, p).map_or_else(
            || {
                let (away, share) = distance_to_segment(p, flat(a.at), flat(b.at));
                (share, away)
            },
            |(share, offset)| (share, offset.abs()),
        );
        (away, a.at.y + (b.at.y - a.at.y) * share)
    }

    /// Width of the bank between the shoulder and natural ground that lies higher or lower by a height. Banks are wider where the road cuts deeper.
    pub fn bank(change: f64) -> f64 {
        (roads::BANK[0] + 2.0 * change.abs()).min(roads::BANK[1])
    }

    /// Share from 0 to 1 with which the road decides about ground at a distance from its middle that it raises or lowers by a height.
    fn hold(&self, away: f64, change: f64) -> f64 {
        smooth(1.0 - (away - self.half - self.shoulder) / Road::bank(change))
    }
}

/// Place at which roads meet. The ground is level within its radius.
#[derive(Clone, Debug)]
pub struct Crossing {
    pub at: DVec3,
    pub radius: f64,
    pub arms: Vec<Arm>,
}

/// Road that leads away from a crossing.
#[derive(Clone, Copy, Debug)]
pub struct Arm {
    pub road: usize,
    /// Horizontal direction away from the crossing.
    pub away: DVec2,
    /// Way on the road at which the crossing lies.
    pub way: f64,
}

#[derive(Clone, Debug)]
pub enum Region {
    Circle { center: DVec2, radius: f64 },
    /// Corners in order around the area, which need not be convex.
    Outline(Vec<DVec2>),
}

impl Region {
    /// Distance from the edge, positive inside.
    fn depth(&self, p: DVec2) -> f64 {
        match self {
            Region::Circle { center, radius } => radius - p.distance(*center),
            Region::Outline(corners) => {
                let (mut inside, mut nearest) = (false, f64::INFINITY);
                for (i, a) in corners.iter().enumerate() {
                    let b = corners[(i + 1) % corners.len()];
                    nearest = nearest.min(distance_to_segment(p, *a, b).0);
                    if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
                        inside = !inside;
                    }
                }
                if inside { nearest } else { -nearest }
            }
        }
    }

    fn bounds(&self) -> (DVec2, DVec2) {
        match self {
            Region::Circle { center, radius } => (*center - *radius, *center + *radius),
            Region::Outline(corners) => bounds(corners),
        }
    }
}

/// Wood, meadow or other area with a surface.
#[derive(Clone, Debug)]
pub struct Cover {
    /// Name in the map.
    pub name: String,
    pub surface: usize,
    pub color: Color,
    pub region: Region,
    /// Width over which it passes into the ground around it, or 0 for a sharp edge.
    pub fade: f64,
    /// Lowest and highest corner of the rectangle outside of which it has no share.
    pub low: DVec2,
    pub high: DVec2,
    /// Direction of the rows of plants, and of anything else that runs through the area: along its longest edge, or by chance in a circle.
    pub along: DVec2,
    /// How much its plants look like a dense wood, from 0 to 1.
    pub(crate) wooded: f64,
}

impl Cover {
    fn new(name: &str, surface: usize, color: Color, region: Region, fade: f64, wooded: f64) -> Cover {
        // The irregular edge reaches beyond the region.
        let (low, high) = region.bounds();
        let rim = fade * RAGGED / 2.0;
        let along = match &region {
            Region::Circle { .. } => DVec2::from_angle(build::dice("rows", name).within([0.0, std::f64::consts::PI])),
            Region::Outline(corners) => longest_edge(corners),
        };
        Cover { name: name.into(), surface, color, region, fade, low: low - rim, high: high + rim, along, wooded }
    }

    /// Share of the ground at a place from 0 to 1 that belongs to the cover, with its irregular edge.
    pub fn share(&self, p: DVec2) -> f64 {
        if p.cmplt(self.low).any() || p.cmpgt(self.high).any() {
            return 0.0;
        }
        let depth = self.region.depth(p);
        if self.fade > 0.0 { smooth((depth - (noise(p / 260.0) - 0.5) * RAGGED * self.fade) / self.fade) } else { (depth >= 0.0) as u8 as f64 }
    }
}

/// Convex piece of ground with a sharp edge.
#[derive(Clone, Debug)]
pub struct Patch {
    pub surface: usize,
    pub color: Color,
    /// Corners in the order in which X turns toward Z, which is clockwise as seen from above.
    pub outline: Vec<DVec2>,
    pub low: DVec2,
    pub high: DVec2,
    /// Direction of the rows of plants, and of anything else that runs through a field.
    pub along: DVec2,
}

impl Patch {
    pub(crate) fn new(surface: usize, color: Color, mut outline: Vec<DVec2>) -> Patch {
        let area: f64 = (0..outline.len()).map(|i| outline[i].perp_dot(outline[(i + 1) % outline.len()])).sum();
        if area < 0.0 {
            outline.reverse();
        }
        let (low, high) = bounds(&outline);
        let along = longest_edge(&outline);
        Patch { surface, color, outline, low, high, along }
    }

    pub fn contains(&self, p: DVec2) -> bool {
        self.depth(p) >= 0.0
    }

    /// Distance from the nearest edge, positive inside.
    pub(crate) fn depth(&self, p: DVec2) -> f64 {
        let sides = self.outline.iter().zip(self.outline.iter().cycle().skip(1));
        sides.filter(|(a, b)| a != b).map(|(a, b)| (*b - *a).normalize().perp_dot(p - *a)).fold(f64::INFINITY, f64::min)
    }
}

/// Level ground around a place.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pad {
    pub center: DVec2,
    pub radius: f64,
    pub blend: f64,
    pub height: f64,
    /// About the highest slope around it.
    pub slope: f64,
}

/// Rectangle in which the natural ground is changed, with the greatest height to which it is raised and the highest slope of level places.
pub(crate) struct Graded {
    pub low: DVec2,
    pub high: DVec2,
    pub top: f64,
    pub slope: f64,
}

/// Names a thing on its map by its index in `Layout::things`. The same definition of the map always gives the same names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ThingId(pub u32);

/// Prop on the map.
#[derive(Clone, Copy, Debug)]
pub struct Thing {
    pub id: ThingId,
    pub prop: usize,
    /// Where the origin of the model stands.
    pub at: DVec3,
    /// Clockwise from north.
    pub heading: f64,
    /// Rise per metre toward the front and toward the right, for props that lean with the ground.
    pub lean: DVec2,
    /// Size relative to the model across, up and along.
    pub scale: DVec3,
    /// Number by chance that chooses among the tints of the prop.
    pub tint: u32,
    /// Radius of the upright cylinder around `at` that contains its solids, and the height of its top above `at`.
    pub reach: f64,
    pub top: f64,
}

/// Solid part of a thing as an upright box in the world.
#[derive(Clone, Copy, Debug)]
pub struct Solid {
    pub center: DVec2,
    /// Horizontal direction of its length.
    pub ahead: DVec2,
    /// Half of the width and of the length.
    pub half: DVec2,
    /// Lowest and highest point.
    pub height: [f64; 2],
}

impl Solid {
    /// Horizontal distance of a place from the box, which is 0 inside.
    pub fn distance(&self, p: DVec2) -> f64 {
        let line = p - self.center;
        (DVec2::new(line.dot(self.ahead.perp()), line.dot(self.ahead)).abs() - self.half).max(DVec2::ZERO).length()
    }
}

impl Thing {
    /// Turns the axes of the model into those of the world.
    pub fn attitude(&self) -> DQuat {
        DQuat::from_rotation_y(-self.heading) * DQuat::from_rotation_x(self.lean.x.atan()) * DQuat::from_rotation_z(self.lean.y.atan())
    }

    /// Place in the world of a point of the model.
    pub fn place(&self, point: DVec3) -> DVec3 {
        self.at + self.attitude() * (point * self.scale)
    }

    fn foot(&self) -> DVec2 {
        flat(self.at)
    }
}

/// Solid parts of a thing with a given prop, which may be its own or the ruin of it. Those of a leaning thing stay upright and move with the middle of their lower face.
pub fn solids<'a>(prop: &'a Prop, thing: &'a Thing) -> impl Iterator<Item = Solid> + 'a {
    let turn = DQuat::from_rotation_y(-thing.heading);
    prop.solids.values().map(move |s| {
        let foot = thing.place(s.at);
        // A box that is turned in the model stretches with the axes of the model.
        let along = DVec3::new(s.heading.sin(), 0.0, -s.heading.cos()) * thing.scale;
        let across = DVec3::new(s.heading.cos(), 0.0, s.heading.sin()) * thing.scale;
        Solid { center: flat(foot), ahead: flat(turn * along).normalize(), half: DVec2::new(*s.size[0] * across.length(), *s.size[2] * along.length()) / 2.0, height: [foot.y, foot.y + s.size[1] * thing.scale.y] }
    })
}

/// Wire that hangs between two things.
#[derive(Clone, Copy, Debug)]
pub struct Wire {
    pub from: DVec3,
    pub to: DVec3,
    /// How far its middle hangs below the straight line.
    pub sag: f64,
}

/// Name on the map of the player.
#[derive(Clone, Debug)]
pub struct Name {
    pub text: Text,
    pub at: DVec2,
    pub kind: NameKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NameKind {
    /// With the radius of the town.
    Town(f64),
    Airfield,
    Place,
}

/// Place on a road.
#[derive(Clone, Copy, Debug)]
pub struct OnRoad {
    pub road: usize,
    pub piece: usize,
    /// Way from the beginning of the road.
    pub way: f64,
    /// Distance from the middle to the right.
    pub offset: f64,
    /// Height of the middle of the road.
    pub height: f64,
}

pub(crate) fn flat(p: DVec3) -> DVec2 {
    DVec2::new(p.x, p.z)
}

fn bounds(points: &[DVec2]) -> (DVec2, DVec2) {
    points.iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(low, high), p| (low.min(*p), high.max(*p)))
}

/// Direction of the longest edge of an outline.
fn longest_edge(outline: &[DVec2]) -> DVec2 {
    let edges = outline.iter().zip(outline.iter().cycle().skip(1)).map(|(a, b)| *b - *a);
    edges.max_by(|a, b| a.length_squared().total_cmp(&b.length_squared())).unwrap_or(DVec2::X).normalize_or(DVec2::X)
}

/// Distance of a place from a straight line between two points, and the share of the line at which it is nearest.
fn distance_to_segment(p: DVec2, a: DVec2, b: DVec2) -> (f64, f64) {
    let line = b - a;
    let share = ((p - a).dot(line) / line.length_squared().max(1e-12)).clamp(0.0, 1.0);
    (p.distance(a + line * share), share)
}

impl Layout {
    pub fn thing(&self, id: ThingId) -> &Thing {
        &self.things[id.0 as usize]
    }

    /// Prop of a thing.
    pub fn prop(&self, thing: &Thing) -> &Prop {
        &self.props[thing.prop].value
    }

    /// Colors of the model of a thing with those that take their place.
    pub fn tints(&self, thing: &Thing) -> impl Iterator<Item = (Color, Color)> {
        self.prop(thing).tints.values().map(|t| (t.color, t.becomes[thing.tint as usize % t.becomes.len()]))
    }

    /// Things whose solids may touch a circle, in the order of their ids.
    pub fn things_near(&self, at: DVec2, reach: f64) -> impl Iterator<Item = &Thing> {
        self.on_things.within(at - reach, at + reach).into_iter().map(|i| &self.things[i as usize]).filter(move |t| t.foot().distance_squared(at) <= (reach + t.reach).powi(2))
    }

    /// Things whose solids may touch a straight line, whatever its height, in the order of their ids.
    pub fn things_along(&self, a: DVec2, b: DVec2) -> impl Iterator<Item = &Thing> {
        self.on_things.along(a, b).into_iter().map(|i| &self.things[i as usize]).filter(move |t| distance_to_segment(t.foot(), a, b).0 <= t.reach)
    }

    /// Things that stand in a square, given by its lowest corner and its side. Every thing stands in exactly one of the squares of a grid.
    pub fn things_in(&self, corner: DVec2, side: f64) -> impl Iterator<Item = &Thing> {
        self.on_things.within(corner, corner + side).into_iter().map(|i| &self.things[i as usize]).filter(move |t| t.foot().cmpge(corner).all() && t.foot().cmplt(corner + side).all())
    }

    /// Solid parts of a thing.
    pub fn solids<'a>(&'a self, thing: &'a Thing) -> impl Iterator<Item = Solid> + 'a {
        solids(self.prop(thing), thing)
    }

    /// Patches that may touch a rectangle, from the lowest to the topmost.
    pub fn patches_in(&self, low: DVec2, high: DVec2) -> impl Iterator<Item = (usize, &Patch)> {
        let touches = move |p: &Patch| p.low.cmplt(high).all() && p.high.cmpgt(low).all();
        self.on_patches.within(low, high).into_iter().map(|i| (i as usize, &self.patches[i as usize])).filter(move |(_, p)| touches(p))
    }

    /// Covers that may have a share of a rectangle, from the lowest to the topmost.
    pub fn covers_in(&self, low: DVec2, high: DVec2) -> impl Iterator<Item = (usize, &Cover)> {
        self.covers.iter().enumerate().filter(move |(_, c)| c.low.cmplt(high).all() && c.high.cmpgt(low).all())
    }

    /// Pieces of roads with their shoulders and banks that may touch a rectangle, as the index of the road and that of the piece, from the lowest to the topmost.
    pub fn pieces_in(&self, low: DVec2, high: DVec2) -> impl Iterator<Item = (usize, usize)> {
        self.on_roads.within(low, high).into_iter().map(|i| self.pieces[i as usize]).map(|(road, piece)| (road as usize, piece as usize))
    }

    /// Topmost road at a place, with its shoulders widened by a margin.
    pub fn road_at(&self, p: DVec2, margin: f64) -> Option<OnRoad> {
        let on = |i: &u32| {
            let (road, piece) = (self.pieces[*i as usize].0 as usize, self.pieces[*i as usize].1 as usize);
            let r = &self.roads[road];
            let (share, offset) = r.beside(piece, p).filter(|(_, offset)| offset.abs() <= r.half + r.shoulder + margin)?;
            let (a, b) = (&r.points[piece], &r.points[piece + 1]);
            Some(OnRoad { road, piece, way: a.way + (b.way - a.way) * share, offset, height: a.at.y + (b.at.y - a.at.y) * share })
        };
        self.on_roads.at(p).iter().rev().find_map(on)
    }

    /// Surface that covers a place, or `None` on natural ground. Shoulders belong to their road.
    pub fn surface_at(&self, p: DVec2) -> Option<usize> {
        if let Some(on) = self.road_at(p, 0.0) {
            return Some(self.roads[on.road].surface);
        }
        self.patch_at(p).map(|i| self.patches[i].surface).or_else(|| self.covers.iter().rev().find(|c| c.share(p) > 0.5).map(|c| c.surface))
    }

    /// Whether plants that grow by chance keep away from a road or a thing at a place.
    pub(crate) fn is_taken(&self, p: DVec2) -> bool {
        const VERGE: f64 = 2.0;
        self.road_at(p, VERGE).is_some() || self.things_near(p, 1.0).any(|t| t.reach > 0.0 && self.solids(t).any(|s| s.distance(p) < 1.0))
    }

    /// Topmost patch at a place.
    pub(crate) fn patch_at(&self, p: DVec2) -> Option<usize> {
        self.on_patches.at(p).iter().rev().map(|i| *i as usize).find(|i| self.patches[*i].contains(p))
    }

    /// Single plants in a square.
    pub(crate) fn planted_in(&self, corner: DVec2, side: f64) -> impl Iterator<Item = (u32, &Planted)> {
        self.on_planted.within(corner, corner + side).into_iter().map(|i| (i, &self.planted[i as usize])).filter(move |(_, p)| p.at.cmpge(corner).all() && p.at.cmplt(corner + side).all())
    }

    /// Lets roads and pads cut and fill ground of the given height. The second value is the share from 0 to 1 that the natural ground loses.
    pub(crate) fn grade(&self, p: DVec2, height: f64) -> (f64, f64) {
        let (mut sum, mut weights, mut natural) = (0.0, 0.0, 1.0);
        let mut add = |level: f64, share: f64| {
            // Whatever has its full share alone decides about the height.
            let weight = share / (1.0 - share + 1e-9);
            sum += level * weight;
            weights += weight;
            natural *= 1.0 - share;
        };
        // Of the pieces of one road only the nearest counts.
        let mut nearest: Option<(u32, f64, f64)> = None;
        for i in self.on_roads.at(p) {
            let (road, piece) = self.pieces[*i as usize];
            if nearest.is_some_and(|(r, ..)| r != road) {
                nearest.take().into_iter().for_each(|(r, away, level)| add(level, self.roads[r as usize].hold(away, level - height)));
            }
            let (away, level) = self.roads[road as usize].near(piece as usize, p);
            if nearest.is_none_or(|(_, best, _)| away < best) {
                nearest = Some((road, away, level));
            }
        }
        nearest.into_iter().for_each(|(r, away, level)| add(level, self.roads[r as usize].hold(away, level - height)));
        for pad in self.on_pads.at(p).iter().map(|i| &self.pads[*i as usize]) {
            add(pad.height, smooth(1.0 - (p.distance(pad.center) - pad.radius) / pad.blend));
        }
        if weights == 0.0 { (height, 0.0) } else { (sum / weights, 1.0 - natural) }
    }

    /// Whether a road or a pad may change the ground of a rectangle.
    pub(crate) fn reaches(&self, low: DVec2, high: DVec2) -> bool {
        !self.on_roads.within(low, high).is_empty() || !self.on_pads.within(low, high).is_empty()
    }

    /// Where roads and pads change the ground, if there are any.
    pub(crate) fn graded(&self) -> Option<Graded> {
        let roads = self.roads.iter().flat_map(|r| r.points.iter().map(move |p| (flat(p.at), r.half + r.shoulder + roads::BANK[1], p.at.y, 0.0)));
        let pads = self.pads.iter().map(|p| (p.center, p.radius + p.blend, p.height, p.slope));
        let parts = roads.chain(pads).map(|(at, reach, top, slope)| Graded { low: at - reach, high: at + reach, top, slope });
        parts.reduce(|a, b| Graded { low: a.low.min(b.low), high: a.high.max(b.high), top: a.top.max(b.top), slope: a.slope.max(b.slope) })
    }
}
