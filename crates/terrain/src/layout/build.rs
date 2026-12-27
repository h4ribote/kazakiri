//! Computes a layout from the definition of a map: first the roads and streets, which shape the ground, and then everything that lies and stands on it.

use super::grid::Grid;
use super::misplaced::Owned;
use super::roads::{self, Line};
use super::shape::{Slab, Taken};
use super::streets::{self, Site, Square, Street};
use super::town::{Settled, footprint, usual_width};
use super::{CELL, Cover, Layout, Name, NameKind, Pad, Patch, Planted, Region, Remark, Thing, ThingId, Used, Wire, distance_to_segment, flat, solids, way};
use crate::noise::Dice;
use crate::trees::{GROVE, Habitat, Order, Stand, WOODS};
use crate::strip::{OVERRUN, SIDE};
use crate::{At, Flaws, Missing, Strip, Terrain};
use anyhow::{Context, Result, anyhow, ensure};
use glam::{DVec2, DVec3};
use kazakiri_data::map::{self, Landmark, Town};
use kazakiri_data::pack::Entry;
use kazakiri_data::plant::{Growth, Growths};
use kazakiri_data::problem::{Item, hint};
use kazakiri_data::quantity::{Length, Point};
use kazakiri_data::surface::Profile;
use kazakiri_data::{Color, Composition, Id, Library, Map, Plant, Prop, Surface};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Share of its length by which a wire hangs down.
const SAG: f64 = 0.03;
/// Lowest ground on which houses stand and fields lie.
const LOWEST: f64 = 3.0;
/// Way that streets and fields keep from runways.
const RUNWAY: f64 = 60.0;
/// Smallest radius of a bend that a truck can take.
const BEND: f64 = 8.0;
/// Things and single plants that a map can have, and width in cells up to which a thing counts once.
const MOST_THINGS: f64 = 500_000.0;
const WIDE: f64 = 4.0;

/// Results of a function for all items in their order, computed on all processors. The threads have the name of the one that asks.
pub fn in_parallel<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let run = || {
        let mut done = vec![];
        while let Some(item) = {
            let i = next.fetch_add(1, Ordering::Relaxed);
            items.get(i).map(|item| (i, item))
        } {
            done.push((item.0, work(item.1)));
        }
        done
    };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(items.len());
    let own = std::thread::current();
    let thread = || std::thread::Builder::new().name(own.name().unwrap_or_default().to_string());
    let mut all: Vec<(usize, R)> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..threads).map(|_| thread().spawn_scoped(scope, run).expect("the system starts threads")).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))).collect()
    });
    all.sort_by_key(|(i, _)| *i);
    all.into_iter().map(|(_, result)| result).collect()
}

/// Number that stands for the name of an entry of the map.
pub(super) fn seed(table: &str, name: &str) -> u64 {
    let mix = |hash: u64, byte: u8| (hash ^ byte as u64).wrapping_mul(0x0000_0100_0000_01B3);
    table.bytes().chain(*b".").chain(name.bytes()).fold(0xCBF2_9CE4_8422_2325, mix)
}

/// Dice of an entry of the map, which do not depend on any other entry.
pub(super) fn dice(table: &str, name: &str) -> Dice {
    Dice::new(seed(table, name))
}

/// Index of a definition among those that the layout uses, which takes it from the library if it is new.
pub(super) fn index<T>(used: &mut Vec<Used<T>>, all: &BTreeMap<Id, Entry<T>>, kind: &str, id: &Id) -> Result<usize> {
    if let Some(i) = used.iter().position(|u| u.id == *id) {
        return Ok(i);
    }
    let entry = find(all, kind, id)?;
    used.push(Used { id: id.clone(), value: entry.value.clone() });
    Ok(used.len() - 1)
}

pub(super) fn find<'a, T>(all: &'a BTreeMap<Id, Entry<T>>, kind: &str, id: &Id) -> Result<&'a Entry<T>> {
    all.get(id).ok_or_else(|| Missing(format!("there is no {kind} \"{id}\"; {}", hint(&id.0, all.keys().map(|k| k.0.as_str())))).into())
}

/// World coordinates of a position on the map.
fn place(p: Point) -> DVec2 {
    DVec2::from(p.xz())
}

/// Position on the map for a message.
fn on_map(p: DVec2) -> String {
    format!("[{:.0}, {:.0}]", p.x, 0.0 - p.y)
}

/// Heading of a horizontal direction.
pub(super) fn heading(ahead: DVec2) -> f64 {
    ahead.x.atan2(-ahead.y)
}

/// Horizontal direction of a heading.
fn direction(heading: f64) -> DVec2 {
    DVec2::new(heading.sin(), -heading.cos())
}

/// Rectangle around everything in a composition, as `[right, ahead]` from its origin.
fn extent(composition: &Composition, library: &Library) -> Option<(DVec2, DVec2)> {
    let floors = composition.floors.values().flat_map(|f| f.outline.iter().map(|p| DVec2::new(p.east, p.north)));
    let rows = composition.lines.values().flat_map(|l| l.points.iter().map(|p| DVec2::new(p.east, p.north)));
    let props = composition.props.values().filter_map(|piece| library.props.get(&piece.prop).map(|p| (piece, footprint(&p.value)))).flat_map(|(piece, (low, high))| {
        let (sin, cos) = piece.heading.sin_cos();
        [low, high, DVec2::new(low.x, high.y), DVec2::new(high.x, low.y)].map(|p| {
            // Models have their rear where the second coordinate grows.
            let (right, ahead) = (p.x * piece.scale, -p.y * piece.scale);
            DVec2::new(piece.at.east + right * cos + ahead * sin, piece.at.north - right * sin + ahead * cos)
        })
    });
    floors.chain(rows).chain(props).map(|p| (p, p)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// Rectangle in the world of a composition with the given extent.
fn covered((low, high): (DVec2, DVec2), at: DVec2, ahead: DVec2) -> Slab {
    let (middle, half) = ((low + high) / 2.0, (high - low) / 2.0);
    Slab { center: at + ahead.perp() * middle.x + ahead * middle.y, ahead, half }
}

/// Course of all roads and streets before they shape the ground.
pub(crate) struct Course {
    /// Layout with level ground alone.
    layout: Layout,
    lines: Vec<Line>,
}

impl Course {
    /// Layout with all roads but those with the given names. `terrain` still has its natural ground.
    pub(crate) fn grade(&self, terrain: &Terrain, without: &BTreeSet<String>) -> Layout {
        let mut layout = self.layout.clone();
        let lines = self.lines.iter().filter(|l| !without.contains(&l.road.name)).cloned().collect();
        // Without roads, only the level ground changes the heights.
        let (roads, crossings) = roads::build(lines, terrain.limit(), |p| layout.grade(p, terrain.natural(p.x, p.y)).0);
        layout.pieces = roads.iter().enumerate().flat_map(|(r, road)| (0..road.points.len() - 1).map(move |i| (r as u32, i as u32))).collect();
        layout.on_roads = Grid::new(CELL, terrain.limit(), &roads.iter().flat_map(roads::reaches).collect::<Vec<_>>());
        (layout.roads, layout.crossings) = (roads, crossings);
        layout
    }
}

/// What keeps a search from finding a way between two places, as the end of a message. The function tells whether there would be a way if roads kept their distance only from some airfields and could cross water of any depth.
fn barrier(strips: &[Strip], finds: impl Fn(&dyn Fn(&Strip) -> bool, bool) -> bool) -> String {
    let distances = format!("roads with the course \"search\" keep {:.0}m from the sides of a runway and {:.0}m from its ends", SIDE + RUNWAY, OVERRUN + RUNWAY);
    let water = format!("water that is more than {:.0}m deep", roads::DEEPEST);
    if let Some(strip) = strips.iter().find(|strip| finds(&|other| other.name != strip.name, false)) {
        format!("the airfield \"{}\" is in the way; {distances}", strip.name)
    } else if !strips.is_empty() && finds(&|_| false, false) {
        format!("several airfields are in the way; {distances}")
    } else if finds(&|_| true, true) {
        format!("{water} is in the way; move the points, or raise the ground between them with a layer")
    } else if finds(&|_| false, true) {
        format!("airfields and {water} are in the way; {distances}")
    } else {
        "the road would have to turn too sharply; move the points farther apart".into()
    }
}

/// Mistake of a town whose whole ground is too low for houses.
fn sunken(town: &Town, natural: impl Fn(DVec2) -> f64) -> Option<String> {
    let center = place(town.at);
    let mut around = (1..=8).flat_map(|ring| (0..24).map(move |i| DVec2::from_angle(i as f64 / 24.0 * std::f64::consts::TAU) * ring as f64 / 8.0)).map(|p| center + p * *town.radius);
    let height = natural(center);
    if height > LOWEST || around.any(|p| natural(p) > LOWEST) {
        return None;
    }
    let depth = if height < 0.0 { format!("in the sea, which is {:.0}m deep at its middle", (-height).ceil()) } else { format!("on ground that is only {height:.1}m high at its middle") };
    Some(format!("the town lies {depth}; houses stand on land that is higher than {LOWEST:.0}m"))
}

/// Parts of a road that do not run beside others. Where it would, the traffic takes the other road, from which the parts branch off. The map ends at the limit.
fn branches(points: &[DVec2], others: &[Line], limit: f64) -> Vec<Vec<DVec2>> {
    /// Distance from another road within which a road runs beside it, and the way on which it turns away.
    const APART: f64 = 26.0;
    const TURN: f64 = 45.0;
    /// Longest way beside another road that is only a crossing, and shortest part of a road.
    const CROSSING: f64 = 90.0;
    const SHORTEST: f64 = 70.0;
    /// Distance within which the point after a cut lies near the other road.
    const AROUND: f64 = 100.0;
    let pieces: Vec<&[DVec2]> = others.iter().flat_map(|l| l.points.windows(2)).collect();
    let grid = Grid::new(2.0 * CELL, limit, &pieces.iter().map(|w| (w[0].min(w[1]), w[0].max(w[1]))).collect::<Vec<_>>());
    let nearest = |p: DVec2, reach: f64| {
        let places = grid.within(p - reach, p + reach).into_iter().map(|i| pieces[i as usize]).map(|w| {
            let (distance, share) = distance_to_segment(p, w[0], w[1]);
            (distance, w[0].lerp(w[1], share))
        });
        places.min_by(|a, b| a.0.total_cmp(&b.0)).filter(|n| n.0 < reach)
    };
    let length = |points: &[DVec2]| points.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>();
    let beside: Vec<bool> = points.iter().map(|p| nearest(*p, APART).is_some()).collect();
    // Runs of points with the same answer. Crossings belong to the parts around them.
    let mut free: Vec<(usize, usize)> = vec![];
    let mut from = 0;
    for i in 1..=points.len() {
        if i < points.len() && beside[i] == beside[from] {
            continue;
        }
        let inner = from > 0 && i < points.len();
        if !beside[from] || (inner && length(&points[from..i]) < CROSSING) {
            match free.last_mut().filter(|(_, end)| *end == from) {
                Some((_, end)) => *end = i,
                None => free.push((from, i)),
            }
        }
        from = i;
    }
    let parts = free.into_iter().filter(|(from, to)| *to - *from > 1 && length(&points[*from..*to]) > SHORTEST).map(|(from, to)| {
        let mut part = points[from..to].to_vec();
        for is_cut in [from > 0, to < points.len()] {
            if let Some((_, place)) = nearest(part[0], AROUND).filter(|_| is_cut) {
                let next = part.iter().position(|p| p.distance(place) > TURN).unwrap_or(part.len() - 1);
                part.splice(..next, [place]);
            }
            part.reverse();
        }
        part
    });
    parts.collect()
}

impl Layout {
    /// Finds the course of all roads and streets, and the level ground.
    pub(crate) fn course(map: &Map, library: &Library, terrain: &Terrain, flaws: &mut Flaws) -> Course {
        let mut layout = Layout::default();
        let natural = |p: DVec2| terrain.natural(p.x, p.y);
        // Compositions of the map keep streets away. Those that do not exist are noted when their parts are placed.
        let mut blocked = Taken::default();
        for group in map.groups.values() {
            let Some(composition) = library.compositions.get(&group.composition) else { continue };
            let (at, turn) = map.placed(group.at, group.heading, group.airfield.as_ref());
            let center = place(at);
            if let Some(pad) = &composition.value.pad {
                layout.level(center, *pad.radius, *pad.blend, natural(center).max(0.0), natural);
            }
            extent(&composition.value, library).into_iter().for_each(|e| _ = blocked.add(covered(e, center, direction(turn))));
        }
        let open = |p: DVec2| {
            let near = Slab { center: p, ahead: DVec2::X, half: DVec2::splat(6.0) };
            let height = natural(p);
            (height > LOWEST && terrain.strips.iter().all(|s| s.outside(p.x, p.y) > RUNWAY) && blocked.is_free(&near, None)).then_some(height)
        };

        let profile = |id: &Id| -> Result<Profile> { find(&library.surfaces, "surface", id)?.value.road.clone().ok_or_else(|| Missing(format!("the surface \"{id}\" has no \"road\" entry")).into()) };
        let line = |road: &map::Road| -> Result<Vec<DVec2>> {
            let steepest = profile(&road.surface)?.steepest.tan();
            let mut through: Vec<DVec2> = road.through.iter().map(|p| place(*p)).collect();
            through.dedup();
            ensure!(through.len() > 1, "a road needs at least two different points");
            match road.course {
                map::Course::Straight => return Ok(roads::straight(&through)),
                map::Course::Curve => return Ok(roads::curve(&through)),
                map::Course::Search => {}
            }
            // Roads cut through small humps, so that only the mean height around a place matters.
            let mean = |p: DVec2| (natural(p) * 2.0 + [DVec2::X, DVec2::Y, DVec2::NEG_X, DVec2::NEG_Y].map(|d| natural(p + d * 30.0)).iter().sum::<f64>()) / 6.0;
            let mut found = vec![through[0]];
            for w in through.windows(2) {
                let coming = if let [.., a, b] = found[..] { Some(b - a) } else { None };
                let search = |keeps: &dyn Fn(&Strip) -> bool, deep: bool| {
                    let passable = |p: DVec2| ((deep || natural(p) > -roads::DEEPEST) && terrain.strips.iter().all(|s| !keeps(s) || s.outside(p.x, p.y) > RUNWAY)).then(|| mean(p));
                    way::search(w[0], w[1], steepest, coming, passable)
                };
                let way = search(&|_| true, false).with_context(|| format!("there is no way from {} to {} that a road could take: {}", on_map(w[0]), on_map(w[1]), barrier(&terrain.strips, |keeps, deep| search(keeps, deep).is_some())))?;
                found.extend(way);
            }
            Ok(roads::curve(&found))
        };
        layout.sort_pads(terrain.limit());
        let all: Vec<(&String, &map::Road)> = map.roads.iter().collect();
        let mut lines = vec![];
        for ((name, road), points) in all.iter().zip(in_parallel(&all, |(_, road)| line(road))) {
            let dry = points.and_then(|points| match roads::drowned(&points, |p| layout.grade(p, natural(p)).0) {
                Some(message) => Err(anyhow!(message)),
                None => Ok(points),
            });
            let whole = dry.and_then(|points| Ok((points, index(&mut layout.surfaces, &library.surfaces, "surface", &road.surface)?, profile(&road.surface)?)));
            let Some((points, surface, profile)) = flaws.take(whole.with_context(|| At("roads", name.to_string()))) else {
                layout.lost.push(road.through.iter().map(|p| place(*p)).collect());
                continue;
            };
            let colors = &layout.surfaces[surface].value.colors;
            let bend = roads::sharpest(&points).filter(|(_, radius)| *radius < BEND && road.course == map::Course::Curve);
            if let Some((at, radius)) = bend {
                let message = format!("the road turns with a radius of {radius:.0}m at {}, and trucks need {BEND:.0}m; move the points around this place farther apart", on_map(at));
                layout.remarks.push(Remark { item: Item::default().key("roads").key(name).key("through"), message });
            }
            let color = pick(colors, &mut dice("roads", name));
            let parts = if road.course == map::Course::Search { branches(&points, &lines, terrain.limit()).iter().map(|p| roads::curve(p)).collect() } else { vec![points] };
            lines.extend(parts.into_iter().map(|points| Line::new(name.to_string(), surface, color, &profile, points)));
        }
        roads::join(&mut lines, terrain.limit());
        for (name, town) in map.towns.iter().filter(|(_, town)| town.houses > 0) {
            if let Some(message) = sunken(town, natural) {
                layout.remarks.push(Remark { item: Item::default().key("towns").key(name).key("at"), message });
                continue;
            }
            let planned = layout.streets(name, town, library, &mut lines, &open);
            flaws.take(planned.with_context(|| At("towns", name.clone())));
        }
        // The squares of the towns have added their level ground.
        layout.sort_pads(terrain.limit());
        Course { layout, lines }
    }

    /// Sorts the level ground by its place within a limit from the center.
    fn sort_pads(&mut self, limit: f64) {
        self.on_pads = Grid::new(CELL, limit, &self.pads.iter().map(|p| (p.center - p.radius - p.blend, p.center + p.radius + p.blend)).collect::<Vec<_>>());
    }

    /// Names of the streets without houses that the others do not need to reach each other, and how far every town reaches. `terrain` has all streets of this layout.
    pub(crate) fn idle_streets(map: &Map, library: &Library, terrain: &Terrain) -> (BTreeSet<String>, BTreeMap<String, f64>) {
        if map.towns.is_empty() {
            return Default::default();
        }
        let (mut used, mut reaches) = (BTreeSet::new(), BTreeMap::new());
        for ((name, _), settled) in map.towns.iter().zip(Furnishing::begin(map, library, terrain).settle(map)) {
            let Ok(settled) = settled else { continue };
            used.extend(settled.roads());
            reaches.insert(name.clone(), settled.reach);
        }
        let layout = terrain.layout();
        let count = layout.roads.len();
        used.extend((0..count).filter(|r| map.roads.contains_key(&layout.roads[*r].name)));
        let mut beside = vec![BTreeSet::new(); count];
        for (a, b) in layout.crossings.iter().flat_map(|c| c.arms.iter().flat_map(|a| c.arms.iter().map(|b| (a.road, b.road)))) {
            beside[a].insert(b);
        }
        // Number of groups of used streets between which no street leads.
        let groups = |idle: &BTreeSet<usize>| {
            let mut seen = idle.clone();
            let mut groups = 0;
            for start in &used {
                let mut open = if seen.insert(*start) { vec![*start] } else { vec![] };
                groups += open.len();
                while let Some(road) = open.pop() {
                    open.extend(beside[road].iter().filter(|r| seen.insert(**r)));
                }
            }
            groups
        };
        let mut idle = BTreeSet::new();
        let whole = groups(&idle);
        for street in (0..count).filter(|r| !used.contains(r)) {
            idle.insert(street);
            if groups(&idle) > whole {
                idle.remove(&street);
            }
        }
        (idle.into_iter().map(|r| layout.roads[r].name.clone()).collect(), reaches)
    }

    /// Notes level ground.
    fn level(&mut self, center: DVec2, radius: f64, blend: f64, height: f64, natural: impl Fn(DVec2) -> f64) {
        let around = (0..32).map(|i| center + DVec2::from_angle(i as f64 / 32.0 * std::f64::consts::TAU) * (radius + blend));
        let difference = around.map(|p| (natural(p) - height).abs()).fold(0.0, f64::max);
        self.pads.push(Pad { center, radius, blend, height, slope: 2.0 * difference / blend });
    }

    /// Plans the streets of a town and the place of the composition in its middle.
    fn streets(&mut self, name: &str, town: &Town, library: &Library, lines: &mut Vec<Line>, open: &dyn Fn(DVec2) -> Option<f64>) -> Result<()> {
        let style = &find(&library.styles, "style", &town.style)?.value;
        let surfaces = [Some(&style.street), style.lane.as_ref()].map(|id| id.map(|id| index(&mut self.surfaces, &library.surfaces, "surface", id)).transpose());
        let [street, lane] = surfaces;
        let street = street?.context("a style needs a street")?;
        let surfaces = [street, lane?.unwrap_or(street)];
        let values = surfaces.map(|i| self.surfaces[i].value.clone());
        let mut profiles = vec![];
        for value in &values {
            profiles.push(value.road.as_ref().ok_or_else(|| Missing(format!("the surface \"{}\" has no \"road\" entry", value.name.get("en"))))?);
        }
        let (center, radius) = (place(town.at), *town.radius);
        // Parts of the roads that lead through the town.
        let mut roads = vec![];
        for line in lines.iter() {
            for run in line.points.split(|p| p.distance(center) > radius + 100.0).filter(|run| run.len() > 1) {
                roads.push(Street { points: run.to_vec(), edge: line.edge() });
            }
        }
        let width = usual_width(style, |id| library.props.get(id).map(|p| footprint(&p.value)));
        let composition = style.center.as_ref().map(|id| find(&library.compositions, "composition", id)).transpose()?;
        let site = Site {
            center,
            radius,
            block: style.block.map(|b| *b),
            edges: [0, 1].map(|i| *profiles[i].width / 2.0 + *profiles[i].shoulder),
            steepest: [0, 1].map(|i| profiles[i].steepest.tan()),
            // Crossings, slopes and passages take a part of both sides.
            needed: town.houses as f64 * width * 0.95,
            extent: composition.and_then(|c| extent(&c.value, library)),
            ground: open,
        };
        let plan = streets::plan(site, roads, &mut dice("streets", name));
        for (i, (street, outer)) in plan.streets.into_iter().enumerate() {
            let k = outer as usize;
            let name = format!("{name}.{}", i + 1);
            let color = pick(&values[k].colors, &mut dice("roads", &name));
            lines.push(Line::new(name, surfaces[k], color, profiles[k], roads::straight(&street.points)));
        }
        match (plan.square, composition) {
            (Some(square), Some(composition)) => {
                if let Some(pad) = &composition.value.pad {
                    self.level(square.at, *pad.radius, *pad.blend, square.height, |p| open(p).unwrap_or(square.height));
                }
                self.squares.push((name.to_string(), square));
            }
            (None, Some(_)) => {
                let message = format!("there is no level place beside the streets for \"{}\"; move the town, or lead a road through its middle", style.center.as_ref().map_or("", |id| &id.0));
                self.remarks.push(Remark { item: Item::default().key("towns").key(name).key("at"), message });
            }
            _ => {}
        }
        Ok(())
    }

    /// Everything that lies and stands on the ground. `terrain` has the roads and the level ground of this layout.
    pub(crate) fn furnishing(map: &Map, library: &Library, terrain: &Terrain, flaws: &mut Flaws) -> Finished {
        let mut out = Furnishing::begin(map, library, terrain);
        out.misplaced(map);
        for ((name, town), settled) in map.towns.iter().zip(out.settle(map)) {
            // A town in the sea has its remark already.
            if town.houses > 0 && sunken(town, |p| terrain.natural(p.x, p.y)).is_some() {
                continue;
            }
            let built = settled.and_then(|settled| {
                out.ask(town.houses as f64, None, 1.0)?;
                out.town(name, town, settled)
            });
            out.flaws.take(built.with_context(|| At("towns", name.clone())));
        }
        out.cultivate(map);
        for (name, road) in &map.roads {
            let lined = out.beside(name, &road.beside);
            out.flaws.take(lined.with_context(|| At("roads", name.clone())));
        }
        out.roadsides();

        let towns = map.towns.values().map(|t| Name { text: t.name.clone(), at: place(t.at), kind: NameKind::Town(*t.radius) });
        let fields = map.airfields.values().map(|a| Name { text: a.name.clone(), at: place(a.at), kind: NameKind::Airfield });
        let places = map.places.values().filter_map(|p| if let Landmark::Named(p) = p { Some(Name { text: p.name.clone(), at: place(p.at), kind: NameKind::Place }) } else { None });
        out.names = towns.chain(fields).chain(places).collect();
        out.finish(flaws)
    }

    /// Takes what lies and stands on the ground, sorted by its place within a limit from the center.
    pub(crate) fn furnish(&mut self, f: Finished, limit: f64) {
        (self.surfaces, self.props, self.plants, self.covers, self.patches, self.things, self.wires, self.names) = (f.surfaces, f.props, f.plants, f.covers, f.patches, f.things, f.wires, f.names);
        (self.stands, self.sown, self.planted) = (f.stands, f.sown, f.planted);
        self.remarks.extend(f.remarks);
        self.on_patches = Grid::new(CELL, limit, &self.patches.iter().map(|p| (p.low, p.high)).collect::<Vec<_>>());
        self.on_things = Grid::new(CELL, limit, &self.things.iter().map(|t| (t.foot() - t.reach, t.foot() + t.reach)).collect::<Vec<_>>());
        self.on_planted = Grid::new(GROVE, limit, &self.planted.iter().map(|p| (p.at, p.at)).collect::<Vec<_>>());
    }
}

impl<'a> Furnishing<'a> {
    /// Adds what the map places itself: areas, lines, groups, objects, and the compositions in the middle of towns.
    fn begin(map: &Map, library: &'a Library, terrain: &'a Terrain) -> Furnishing<'a> {
        let mut out = Furnishing::new(library, terrain);
        for (entry, growths, habitat) in [("open", &map.wild.open, Habitat::Open), ("woods", &map.wild.woods, Habitat::Woods)] {
            let grown = out.grow(&format!("wild.{entry}"), growths, 1.0, habitat);
            out.flaws.take(grown.with_context(|| At("wild", entry.into())));
        }
        for (name, area) in &map.areas {
            let covered = out.area(name, area);
            out.flaws.take(covered.with_context(|| At("areas", name.clone())));
        }
        out.areas = out.covers.len();

        for (name, line) in &map.lines {
            let points: Vec<DVec2> = line.points.iter().map(|p| place(*p)).collect();
            let row = Row { prop: line.prop.as_ref(), plant: line.plant.as_ref(), spacing: line.spacing };
            let first = (out.things.len(), out.wires.len());
            let set = out.row(&row, &points, &mut dice("lines", name));
            out.flaws.take(set.with_context(|| At("lines", name.clone())));
            out.own("lines", name, "points", first);
            (first.0..out.things.len()).for_each(|thing| out.block(thing));
        }
        for (name, group) in &map.groups {
            let (at, turn) = map.placed(group.at, group.heading, group.airfield.as_ref());
            let first = (out.things.len(), out.wires.len());
            let set = find(&library.compositions, "composition", &group.composition).and_then(|c| out.group(&c.value, at, turn, &mut dice("groups", name)).map(|()| c));
            let Some(composition) = out.flaws.take(set.with_context(|| At("groups", name.clone()))) else { continue };
            out.own("groups", name, "at", first);
            if let Some(slab) = extent(&composition.value, library).map(|e| covered(e, place(at), direction(turn))).filter(|slab| out.meets_roadway(slab)) {
                // Only things in the way are a mistake, and not a road that leads into the group.
                let on_road = |t: &Thing| out.solid_parts(t).any(|s| out.meets_roadway(&s));
                let first = out.things.iter().filter(|t| slab.grown(1.0).touches(&Slab { center: t.foot(), ahead: DVec2::X, half: DVec2::splat(0.1) })).find(|t| on_road(t));
                if let Some(thing) = first {
                    let message = format!("\"{}\" of the group stands on a road at {}", out.props[thing.prop].id, on_map(thing.foot()));
                    out.remark(Item::default().key("groups").key(name).key("at"), message);
                }
            }
        }
        for (name, object) in &map.objects {
            let first = (out.things.len(), out.wires.len());
            let Some(id) = &object.prop else {
                out.own("objects", name, "at", first);
                continue;
            };
            let asked = out.prop(id).and_then(|prop| out.ask(1.0, Some(prop), object.scale).map(|()| prop));
            let Some(prop) = out.flaws.take(asked.with_context(|| At("objects", name.clone()))) else { continue };
            let (at, turn) = map.placed(object.at, object.heading, object.airfield.as_ref());
            let thing = out.single(prop, place(at), turn, *object.height, object.scale, &mut dice("objects", name));
            out.block(thing);
            out.own("objects", name, "at", first);
            if out.solid_parts(&out.things[thing]).any(|s| out.meets_roadway(&s)) {
                out.remark(Item::default().key("objects").key(name).key("at"), format!("\"{id}\" stands on a road at {}", on_map(place(at))));
            }
        }

        for (town, square) in &terrain.layout().squares {
            let Some(composition) = library.styles.get(&map.towns[town].style).and_then(|s| s.value.center.as_ref()).and_then(|id| library.compositions.get(id)) else { continue };
            let Square { at, ahead, slab, .. } = *square;
            let origin = Point { east: at.x, north: -at.y };
            let set = out.group(&composition.value, origin, heading(ahead), &mut dice("squares", town));
            out.flaws.take(set.with_context(|| At("towns", town.clone())));
            out.walls.add(slab);
        }
        out
    }

    /// Notes that an entry has placed all things and wires from the given numbers on.
    fn own(&mut self, table: &'static str, name: &str, place: &'static str, (thing, wire): (usize, usize)) {
        self.owned.push(Owned { table, name: name.into(), place, things: thing..self.things.len(), wires: wire..self.wires.len() });
    }

    /// Covers an area of the map with its surface and the plants on it.
    fn area(&mut self, name: &str, area: &map::Area) -> Result<()> {
        let region = match (&area.at, &area.radius, &area.outline) {
            (Some(at), Some(radius), None) => Region::Circle { center: place(*at), radius: **radius },
            (None, None, Some(outline)) => Region::Outline(outline.iter().map(|p| place(*p)).collect()),
            _ => return Err(Missing("an area needs either \"at\" and \"radius\" or an \"outline\"".into()).into()),
        };
        let surface = self.surface(&area.cover)?;
        let value = self.surfaces[surface].value.clone();
        let color = pick(&value.colors, &mut dice("areas", name));
        self.covers.push(Cover::new(name, surface, color, region, *value.fade, (self.trees(&value.growth) * area.density / WOODS).min(1.0)));
        self.grow(&format!("areas.{name}"), &value.growth, area.density, Habitat::Cover(self.covers.len() - 1))
    }
}

/// Props or plants that stand in a row.
pub(super) struct Row<'a> {
    pub prop: Option<&'a Id>,
    pub plant: Option<&'a Id>,
    pub spacing: Option<Length>,
}

/// Part of a layout that is computed on the graded ground.
pub(crate) struct Finished {
    surfaces: Vec<Used<Surface>>,
    props: Vec<Used<Prop>>,
    plants: Vec<Used<Plant>>,
    covers: Vec<Cover>,
    patches: Vec<Patch>,
    things: Vec<Thing>,
    wires: Vec<Wire>,
    names: Vec<Name>,
    stands: Vec<Stand>,
    sown: Vec<Vec<(usize, Order)>>,
    planted: Vec<Planted>,
    remarks: Vec<Remark>,
}

/// Work on this part, with the ground that is taken already.
pub(crate) struct Furnishing<'a> {
    pub(super) library: &'a Library,
    pub(super) terrain: &'a Terrain,
    pub(super) surfaces: Vec<Used<Surface>>,
    pub(super) props: Vec<Used<Prop>>,
    plants: Vec<Used<Plant>>,
    pub(super) covers: Vec<Cover>,
    /// Number of the areas of the map, whose covers are the first ones.
    pub(super) areas: usize,
    pub(super) patches: Vec<Patch>,
    pub(super) things: Vec<Thing>,
    pub(super) wires: Vec<Wire>,
    names: Vec<Name>,
    stands: Vec<Stand>,
    planted: Vec<Planted>,
    remarks: Vec<Remark>,
    /// What every line, group and object of the map has placed.
    pub(super) owned: Vec<Owned>,
    /// Mistakes of the entries that are left out.
    pub(super) flaws: Flaws,
    /// Houses and other solid things, plots of houses, and pieces of fences.
    pub(super) walls: Taken,
    pub(super) yards: Taken,
    fences: Taken,
    /// Number of things and single plants that the map has asked for so far.
    asked: f64,
}

impl<'a> Furnishing<'a> {
    fn new(library: &'a Library, terrain: &'a Terrain) -> Furnishing<'a> {
        Furnishing {
            library,
            terrain,
            surfaces: terrain.layout().surfaces.clone(),
            props: vec![],
            plants: vec![],
            covers: vec![],
            areas: 0,
            patches: vec![],
            things: vec![],
            wires: vec![],
            names: vec![],
            stands: vec![],
            planted: vec![],
            remarks: vec![],
            owned: vec![],
            flaws: Flaws::default(),
            walls: Taken::default(),
            yards: Taken::default(),
            fences: Taken::default(),
            asked: 0.0,
        }
    }

    /// Notes that a number of things of a size, or of plants without a prop, are about to be placed, and fails if they are more than a map can have. Large things count as often as their bodies need room in memory.
    pub(super) fn ask(&mut self, count: f64, prop: Option<usize>, scale: f64) -> Result<()> {
        let width = prop.map_or(0.0, |p| {
            let (low, high) = footprint(&self.props[p].value);
            2.0 * low.abs().max(high.abs()).length() * scale / CELL
        });
        let had_room = self.asked <= MOST_THINGS;
        self.asked += count * (width / WIDE).powi(2).max(1.0);
        if self.asked <= MOST_THINGS {
            return Ok(());
        }
        let message = format!("with this entry the map asks for more than {MOST_THINGS} things and single plants, of which those wider than {:.0}m count several times; use fewer of them, larger distances or smaller areas", WIDE * CELL);
        // Only the first entry that is too much gets the message.
        Err(if had_room { anyhow!(message) } else { Missing(message).into() })
    }

    /// Ends the work and hands over the mistakes, after which the terrain is free again.
    fn finish(mut self, flaws: &mut Flaws) -> Finished {
        // Plants of the surfaces of patches, which may be new ones.
        let mut sown = vec![];
        for surface in 0..self.surfaces.len() {
            let value = self.surfaces[surface].value.clone();
            let mut orders = vec![];
            if self.patches.iter().any(|p| p.surface == surface) {
                for growth in value.growth.values() {
                    let plant = self.plant(&growth.plant).and_then(|plant| Ok((plant, order(growth, 1.0)?)));
                    orders.extend(self.flaws.take(plant));
                }
            }
            sown.push(orders);
        }
        flaws.0.append(&mut self.flaws.0);
        let Furnishing { surfaces, props, plants, covers, patches, things, wires, names, stands, planted, remarks, .. } = self;
        Finished { surfaces, props, plants, covers, patches, things, wires, names, stands, sown, planted, remarks }
    }

    pub(super) fn remark(&mut self, item: Item, message: String) {
        self.remarks.push(Remark { item, message });
    }

    pub(super) fn surface(&mut self, id: &Id) -> Result<usize> {
        index(&mut self.surfaces, &self.library.surfaces, "surface", id)
    }

    pub(super) fn prop(&mut self, id: &Id) -> Result<usize> {
        index(&mut self.props, &self.library.props, "prop", id)
    }

    pub(super) fn plant(&mut self, id: &Id) -> Result<usize> {
        index(&mut self.plants, &self.library.plants, "plant", id)
    }

    pub(super) fn color(&self, surface: usize, dice: &mut Dice) -> Color {
        pick(&self.surfaces[surface].value.colors, dice)
    }

    /// Trees per square kilometre that hinder vehicles.
    fn trees(&self, growths: &Growths) -> f64 {
        growths.values().filter(|g| self.library.plants.get(&g.plant).is_some_and(|p| p.value.trunk.is_some())).filter_map(|g| g.density).sum()
    }

    /// Lets the plants of an entry grow in a habitat. Rows run in one direction in the whole of it.
    pub(super) fn grow(&mut self, entry: &str, growths: &Growths, share: f64, habitat: Habitat) -> Result<()> {
        let (origin, along) = match habitat {
            Habitat::Cover(i) => ((self.covers[i].low + self.covers[i].high) / 2.0, self.covers[i].along),
            _ => (DVec2::ZERO, DVec2::from_angle(dice("rows", entry).within([0.0, std::f64::consts::PI]))),
        };
        for (name, growth) in growths {
            let context = || format!("{entry}: {name}");
            let plant = self.plant(&growth.plant).with_context(context)?;
            let order = order(growth, share).with_context(context)?;
            self.stands.push(Stand { plant, habitat, order, origin, along, seed: seed(entry, name) });
        }
        Ok(())
    }

    /// Finds places for the houses of all towns.
    fn settle(&self, map: &Map) -> Vec<Result<Settled<'a>>> {
        let towns: Vec<(&String, &Town)> = map.towns.iter().collect();
        in_parallel(&towns, |(name, town)| self.houses(name, town, &find(&self.library.styles, "style", &town.style)?.value, place(town.at)))
    }

    /// Whether a rectangle touches a road with its shoulders, widened by a margin.
    pub(super) fn meets_road(&self, slab: &Slab, margin: f64) -> bool {
        self.meets(slab, |road| road.half + road.shoulder + margin)
    }

    /// Whether a rectangle touches a road between its shoulders.
    pub(super) fn meets_roadway(&self, slab: &Slab) -> bool {
        self.meets(slab, |road| road.half)
    }

    fn meets(&self, slab: &Slab, side: impl Fn(&super::Road) -> f64) -> bool {
        let layout = self.terrain.layout();
        let (low, high) = slab.bounds();
        layout.pieces_in(low, high).any(|(road, piece)| {
            let road = &layout.roads[road];
            Slab::along(flat(road.points[piece].at), flat(road.points[piece + 1].at), side(road)).touches(slab)
        })
    }

    /// Solid parts of a thing as rectangles.
    fn solid_parts<'b>(&'b self, thing: &'b Thing) -> impl Iterator<Item = Slab> + 'b {
        solids(&self.props[thing.prop].value, thing).map(|s| Slab { center: s.center, ahead: s.ahead, half: s.half })
    }

    /// Takes the ground below a thing.
    fn block(&mut self, thing: usize) {
        let parts: Vec<Slab> = self.solid_parts(&self.things[thing]).collect();
        parts.into_iter().for_each(|slab| _ = self.walls.add(slab));
    }

    /// Height at which something with walls stands on uneven ground with its front ahead, or nothing if the ground is too steep, too low or on an airfield. Its walls reach a little into the ground.
    pub(super) fn stand(&self, slab: &Slab) -> Option<f64> {
        /// Depth of the walls below the ground at the door, and height of the ground at a wall.
        const WALLS: f64 = 0.8;
        const BURIED: f64 = 1.7;
        let ground = |x: f64, y: f64| {
            let p = slab.at(slab.half.x * x, slab.half.y * y);
            self.terrain.ground(p.x, p.y)
        };
        let heights = [(-1.0, 1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (0.0, -1.0), (0.0, 0.0), (-1.0, 0.0), (1.0, 0.0), (0.0, 1.0)].map(|(x, y)| ground(x, y));
        let (low, high) = heights.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), h| (low.min(*h), high.max(*h)));
        let height = ground(0.0, 1.0).min(low + WALLS);
        let clear = self.terrain.strips.iter().all(|s| s.outside(slab.center.x, slab.center.y) > 30.0);
        (low > 1.5 && high - height < BURIED && clear).then_some(height)
    }

    /// Adds a thing at a height and returns its number.
    pub(super) fn place(&mut self, prop: usize, at: DVec3, heading: f64, dice: &mut Dice) -> usize {
        self.add(prop, at, heading, DVec2::ZERO, DVec3::ONE, dice)
    }

    fn add(&mut self, prop: usize, at: DVec3, heading: f64, lean: DVec2, scale: DVec3, dice: &mut Dice) -> usize {
        let id = ThingId(self.things.len() as u32);
        let mut thing = Thing { id, prop, at, heading, lean, scale, tint: (dice.roll() * 65_536.0) as u32, reach: 0.0, top: 0.0 };
        for solid in solids(&self.props[prop].value, &thing).collect::<Vec<_>>() {
            thing.reach = thing.reach.max(solid.center.distance(thing.foot()) + solid.half.length());
            thing.top = thing.top.max(solid.height[1] - thing.at.y);
        }
        self.things.push(thing);
        self.things.len() - 1
    }

    /// Puts a single prop at a height above the ground or the sea.
    pub(super) fn single(&mut self, prop: usize, at: DVec2, heading: f64, height: f64, scale: f64, dice: &mut Dice) -> usize {
        let ground = self.terrain.surface(at.x, at.y);
        let lean = if self.props[prop].value.leans { self.lean(at, heading) } else { DVec2::ZERO };
        self.add(prop, DVec3::new(at.x, ground + height, at.y), heading, lean, DVec3::splat(scale), dice)
    }

    /// Rise of the ground per metre toward the front and toward the right.
    fn lean(&self, at: DVec2, heading: f64) -> DVec2 {
        const REACH: f64 = 1.0;
        let ahead = direction(heading);
        let rise = |along: DVec2| {
            let (a, b) = (at + along * REACH, at - along * REACH);
            (self.terrain.surface(a.x, a.y) - self.terrain.surface(b.x, b.y)) / (2.0 * REACH)
        };
        DVec2::new(rise(ahead), rise(ahead.perp()))
    }

    /// Puts a piece of a wall between two places on the ground.
    pub(super) fn piece(&mut self, prop: usize, joint: f64, a: DVec2, b: DVec2, dice: &mut Dice) {
        let [from, to] = [a, b].map(|p| self.terrain.surface(p.x, p.y));
        let (middle, length) = (a.midpoint(b), a.distance(b));
        let rise = (to - from) / length;
        // A piece that leans is longer than its way on the map.
        let scale = DVec3::new(1.0, 1.0, length * rise.hypot(1.0) / joint);
        self.add(prop, DVec3::new(middle.x, (from + to) / 2.0, middle.y), heading(b - a), DVec2::new(rise, 0.0), scale, dice);
    }

    /// Hangs wires between two things of the same kind.
    pub(super) fn wire(&mut self, before: usize, after: usize) {
        let value = self.props[self.things[after].prop].value.clone();
        for point in value.wires.values() {
            let [from, to] = [before, after].map(|t| self.things[t].place(*point));
            self.wires.push(Wire { from, to, sag: from.distance(to) * SAG });
        }
    }

    /// Lets a plant stand at a place, unless nothing grows there. Without a heading, it looks anywhere.
    pub(super) fn plant_at(&mut self, plant: usize, at: DVec2, heading: Option<f64>, dice: &mut Dice) {
        let looks = |dice: &mut Dice| heading.unwrap_or_else(|| dice.within([0.0, std::f64::consts::TAU]));
        let planted = Planted { plant: plant as u32, at, heading: looks(dice) as f32, size: dice.roll(), tone: dice.roll(), rank: dice.roll() };
        self.planted.push(planted);
    }

    /// Puts pieces of a fence or plants around a plot, except where another fence stands already.
    pub(super) fn fence(&mut self, row: &Row, points: &[DVec2], dice: &mut Dice) -> Result<()> {
        self.line(row, points, true, dice)
    }

    /// Puts props or plants along a line: pieces of a wall end to end, or single ones at a distance from each other. Roads leave a gap.
    pub(super) fn row(&mut self, row: &Row, points: &[DVec2], dice: &mut Dice) -> Result<()> {
        self.line(row, points, false, dice)
    }

    fn line(&mut self, row: &Row, points: &[DVec2], single_fence: bool, dice: &mut Dice) -> Result<()> {
        let on_road = |p: DVec2| self.terrain.layout().road_at(p, 0.0).is_some();
        let prop = row.prop.map(|id| self.prop(id)).transpose()?;
        let joint = prop.and_then(|p| self.props[p].value.joint);
        if let (Some(prop), Some(joint)) = (prop, joint) {
            for w in points.windows(2) {
                let count = (w[0].distance(w[1]) / *joint).round().max(1.0);
                self.ask(count, Some(prop), 1.0)?;
                let count = count as usize;
                for i in 0..count {
                    let [a, b] = [i, i + 1].map(|i| w[0].lerp(w[1], i as f64 / count as f64));
                    let near = Slab { center: a.midpoint(b), ahead: DVec2::X, half: DVec2::splat(0.6) };
                    if a.distance(b) < 0.3 || [a, a.midpoint(b), b].into_iter().any(on_road) || (single_fence && !self.fences.is_free(&near, None)) {
                        continue;
                    }
                    self.fences.add(near);
                    self.piece(prop, *joint, a, b, dice);
                }
            }
            return Ok(());
        }
        let plant = row.plant.map(|id| self.plant(id)).transpose()?;
        let spacing = *row.spacing.ok_or_else(|| {
            Missing(match row.prop {
                Some(id) => format!("\"{id}\" has no \"joint\", so that the distance between the props is needed"),
                None => "the distance between the plants is needed".into(),
            })
        })?;
        let ways: Vec<f64> = points.windows(2).map(|w| w[0].distance(w[1])).collect();
        let whole: f64 = ways.iter().sum();
        let count = (whole / spacing).round().max(1.0);
        self.ask(count, prop, 1.0)?;
        let count = count as usize;
        let mut last: Option<usize> = None;
        for i in 0..=count {
            let mut left = whole * i as f64 / count as f64;
            let piece = ways.iter().position(|way| {
                let here = left <= way + 1e-6;
                left -= if here { 0.0 } else { *way };
                here
            });
            let piece = piece.unwrap_or(ways.len() - 1);
            let (a, b) = (points[piece], points[piece + 1]);
            let at = a.lerp(b, (left / ways[piece].max(1e-9)).clamp(0.0, 1.0));
            // At a corner the prop looks between both directions.
            let after = if (ways[piece] - left).abs() < 1e-6 && piece + 2 < points.len() { points[piece + 2] } else { b };
            let ahead = (b - a).normalize_or(DVec2::X) + (after - if after == b { a } else { b }).normalize_or(DVec2::X);
            if on_road(at) {
                continue;
            }
            if let Some(plant) = plant {
                self.plant_at(plant, at, Some(heading(ahead)), dice);
            }
            if let Some(prop) = prop {
                let own = self.single(prop, at, heading(ahead), 0.0, 1.0, dice);
                last.replace(own).into_iter().for_each(|before| self.wire(before, own));
            }
        }
        Ok(())
    }

    /// Puts the parts of a composition around its origin.
    fn group(&mut self, composition: &Composition, origin: Point, turn: f64, dice: &mut Dice) -> Result<()> {
        let on_map = |p: &Point| place(p.from(origin, turn));
        for floor in composition.floors.values() {
            let surface = self.surface(&floor.surface)?;
            let color = self.color(surface, dice);
            self.patches.push(Patch::new(surface, color, floor.outline.iter().map(on_map).collect()));
        }
        let first = self.things.len();
        for piece in composition.props.values() {
            let prop = self.prop(&piece.prop)?;
            self.ask(1.0, Some(prop), piece.scale)?;
            self.single(prop, on_map(&piece.at), turn + *piece.heading, *piece.height, piece.scale, dice);
        }
        for line in composition.lines.values() {
            let row = Row { prop: line.prop.as_ref(), plant: line.plant.as_ref(), spacing: line.spacing };
            self.row(&row, &line.points.iter().map(on_map).collect::<Vec<_>>(), dice)?;
        }
        (first..self.things.len()).for_each(|thing| self.block(thing));
        extent(composition, self.library).into_iter().for_each(|e| _ = self.yards.add(covered(e, place(origin), direction(turn))));
        Ok(())
    }
}

/// How the plants of an entry stand.
fn order(growth: &Growth, share: f64) -> Result<Order> {
    match (growth.density, growth.spacing) {
        (Some(density), None) => Ok(Order::Chance(density * share)),
        (None, Some([rows, plants])) => Ok(Order::Rows([*rows, *plants])),
        _ => Err(Missing("either \"density\" or \"spacing\" is needed".into()).into()),
    }
}

fn pick(colors: &[Color], dice: &mut Dice) -> Color {
    colors[(dice.roll() * colors.len() as f32) as usize % colors.len()]
}
