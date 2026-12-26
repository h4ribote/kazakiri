//! Computes a layout from the definition of a map.

use super::grid::Grid;
use super::roads::{self, Line};
use super::{CELL, Cover, Layout, Name, NameKind, Pad, Patch, Region, Solid, Thing, ThingId, Used, Wire, solids};
use crate::Terrain;
use crate::noise::Dice;
use crate::trees::{Habitat, Order, Stand, WOODS};
use anyhow::{Context, Result, anyhow};
use glam::{DVec2, DVec3};
use kazakiri_data::map::Landmark;
use kazakiri_data::pack::Entry;
use kazakiri_data::plant::Growths;
use kazakiri_data::problem::hint;
use kazakiri_data::quantity::{Length, Point};
use kazakiri_data::{Color, Id, Library, Map, Prop};
use std::collections::BTreeMap;

/// Share of its length by which a wire hangs down.
const SAG: f64 = 0.03;

/// Number that stands for the name of an entry of the map.
fn seed(table: &str, name: &str) -> u64 {
    let mix = |hash: u64, byte: u8| (hash ^ byte as u64).wrapping_mul(0x0000_0100_0000_01B3);
    table.bytes().chain(*b".").chain(name.bytes()).fold(0xCBF2_9CE4_8422_2325, mix)
}

/// Dice of an entry of the map, which do not depend on any other entry.
fn dice(table: &str, name: &str) -> Dice {
    Dice::new(seed(table, name))
}

/// Index of a definition among those that the layout uses, which takes it from the library if it is new.
fn index<T>(used: &mut Vec<Used<T>>, all: &BTreeMap<Id, Entry<T>>, kind: &str, id: &Id) -> Result<usize> {
    if let Some(i) = used.iter().position(|u| u.id == *id) {
        return Ok(i);
    }
    let entry = all.get(id).ok_or_else(|| anyhow!("there is no {kind} \"{id}\"; {}", hint(&id.0, all.keys().map(|k| k.0.as_str()))))?;
    used.push(Used { id: id.clone(), value: entry.value.clone() });
    Ok(used.len() - 1)
}

/// World coordinates of a position on the map.
fn place(p: Point) -> DVec2 {
    DVec2::from(p.xz())
}

/// Heading of a horizontal direction.
fn heading(ahead: DVec2) -> f64 {
    ahead.x.atan2(-ahead.y)
}

/// Things and what hangs between them while they are placed on finished ground.
struct Placer<'a> {
    terrain: &'a Terrain,
    library: &'a Library,
    props: Vec<Used<Prop>>,
    things: Vec<Thing>,
    wires: Vec<Wire>,
}

/// How a prop is put somewhere.
struct Placing {
    at: DVec3,
    heading: f64,
    lean: DVec2,
    scale: DVec3,
}

impl Placer<'_> {
    fn prop(&mut self, id: &Id) -> Result<usize> {
        index(&mut self.props, &self.library.props, "prop", id)
    }

    fn add(&mut self, prop: usize, p: Placing, dice: &mut Dice) -> usize {
        let id = ThingId(self.things.len() as u32);
        let mut thing = Thing { id, prop, at: p.at, heading: p.heading, lean: p.lean, scale: p.scale, tint: (dice.roll() * 65_536.0) as u32, reach: 0.0, top: 0.0 };
        let solids: Vec<Solid> = solids(&self.props[prop].value, &thing).collect();
        for solid in solids {
            thing.reach = thing.reach.max(solid.center.distance(thing.foot()) + solid.half.length());
            thing.top = thing.top.max(solid.height[1] - thing.at.y);
        }
        self.things.push(thing);
        self.things.len() - 1
    }

    /// Puts a single prop at a height above the ground or the sea.
    fn single(&mut self, prop: usize, at: DVec2, heading: f64, height: f64, scale: f64, dice: &mut Dice) {
        let ground = self.terrain.surface(at.x, at.y);
        let lean = if self.props[prop].value.leans { self.lean(at, heading) } else { DVec2::ZERO };
        self.add(prop, Placing { at: DVec3::new(at.x, ground + height, at.y), heading, lean, scale: DVec3::splat(scale) }, dice);
    }

    /// Rise of the ground per metre toward the front and toward the right.
    fn lean(&self, at: DVec2, heading: f64) -> DVec2 {
        const REACH: f64 = 1.0;
        let ahead = DVec2::new(heading.sin(), -heading.cos());
        let rise = |along: DVec2| {
            let (a, b) = (at + along * REACH, at - along * REACH);
            (self.terrain.surface(a.x, a.y) - self.terrain.surface(b.x, b.y)) / (2.0 * REACH)
        };
        DVec2::new(rise(ahead), rise(ahead.perp()))
    }

    /// Whether a place lies on a road.
    fn on_road(&self, p: DVec2) -> bool {
        self.terrain.layout().road_at(p, 0.0).is_some()
    }

    /// Puts props along a line: pieces of a wall end to end, or single props at a distance from each other. Roads leave a gap.
    fn row(&mut self, id: &Id, points: &[DVec2], spacing: Option<Length>, dice: &mut Dice) -> Result<()> {
        let prop = self.prop(id)?;
        let value = self.props[prop].value.clone();
        if let Some(joint) = value.joint {
            for w in points.windows(2) {
                let count = (w[0].distance(w[1]) / *joint).round().max(1.0) as usize;
                for i in 0..count {
                    let [a, b] = [i, i + 1].map(|i| w[0].lerp(w[1], i as f64 / count as f64));
                    if [a, a.lerp(b, 0.5), b].into_iter().any(|p| self.on_road(p)) || a == b {
                        continue;
                    }
                    let [from, to] = [a, b].map(|p| self.terrain.surface(p.x, p.y));
                    let (middle, length) = (a.lerp(b, 0.5), a.distance(b));
                    let rise = (to - from) / length;
                    // A piece that leans is longer than its way on the map.
                    let scale = DVec3::new(1.0, 1.0, length * rise.hypot(1.0) / *joint);
                    self.add(prop, Placing { at: DVec3::new(middle.x, (from + to) / 2.0, middle.y), heading: heading(b - a), lean: DVec2::new(rise, 0.0), scale }, dice);
                }
            }
            return Ok(());
        }
        let spacing = *spacing.with_context(|| format!("\"{id}\" has no \"joint\", so that the distance between the props is needed"))?;
        let ways: Vec<f64> = points.windows(2).map(|w| w[0].distance(w[1])).collect();
        let whole: f64 = ways.iter().sum();
        let count = (whole / spacing).round().max(1.0) as usize;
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
            if self.on_road(at) {
                continue;
            }
            self.single(prop, at, heading(ahead), 0.0, 1.0, dice);
            let own = self.things.len() - 1;
            if let Some(before) = last {
                for point in value.wires.values() {
                    let [from, to] = [before, own].map(|t| self.things[t].place(*point));
                    self.wires.push(Wire { from, to, sag: from.distance(to) * SAG });
                }
            }
            last = Some(own);
        }
        Ok(())
    }
}

impl Layout {
    /// Roads and level ground, which shape the terrain below everything else. `terrain` still has its natural ground.
    pub(crate) fn grading(map: &Map, library: &Library, terrain: &Terrain) -> Result<Layout> {
        let mut layout = Layout::default();
        let mut lines = vec![];
        for (name, road) in &map.roads {
            let context = || format!("roads.{name}");
            let surface = index(&mut layout.surfaces, &library.surfaces, "surface", &road.surface).with_context(context)?;
            let value = layout.surfaces[surface].value.clone();
            let profile = value.road.as_ref().with_context(|| format!("the surface \"{}\" has no \"road\" entry", road.surface)).with_context(context)?;
            let mut through: Vec<DVec2> = road.through.iter().map(|p| place(*p)).collect();
            through.dedup();
            if through.len() < 2 {
                return Err(anyhow!("a road needs at least two different points").context(context()));
            }
            lines.push(Line::new(name, surface, pick(&value.colors, &mut dice("roads", name)), profile, through, road.straight));
        }
        let (roads, crossings) = roads::build(lines, |p| terrain.natural(p.x, p.y)).map_err(|(name, message)| anyhow!(message).context(format!("roads.{name}")))?;
        layout.pieces = roads.iter().enumerate().flat_map(|(r, road)| (0..road.points.len() - 1).map(move |i| (r as u32, i as u32))).collect();
        layout.on_roads = Grid::new(CELL, &roads.iter().flat_map(roads::reaches).collect::<Vec<_>>());
        (layout.roads, layout.crossings) = (roads, crossings);

        for (name, group) in &map.groups {
            let composition = library.compositions.get(&group.composition).ok_or_else(|| anyhow!("groups.{name}: there is no composition \"{}\"", group.composition))?;
            if let Some(pad) = &composition.value.pad {
                let center = place(map.placed(group.at, group.heading, group.airfield.as_ref()).0);
                let height = terrain.natural(center.x, center.y).max(0.0);
                let around = (0..32).map(|i| center + DVec2::from_angle(i as f64 / 32.0 * std::f64::consts::TAU) * (*pad.radius + *pad.blend));
                let difference = around.map(|p| (terrain.natural(p.x, p.y) - height).abs()).fold(0.0, f64::max);
                layout.pads.push(Pad { center, radius: *pad.radius, blend: *pad.blend, height, slope: 2.0 * difference / *pad.blend });
            }
        }
        layout.on_pads = Grid::new(CELL, &layout.pads.iter().map(|p| (p.center - p.radius - p.blend, p.center + p.radius + p.blend)).collect::<Vec<_>>());
        Ok(layout)
    }

    /// Adds everything that lies and stands on the ground. `terrain` has the roads and the level ground of this layout.
    pub(crate) fn furnishing(map: &Map, library: &Library, terrain: &Terrain) -> Result<Furnishing> {
        let mut out = Furnishing { surfaces: terrain.layout().surfaces.clone(), ..Furnishing::default() };
        out.grow(library, "wild.open", &map.wild.open, 1.0, Habitat::Open)?;
        out.grow(library, "wild.woods", &map.wild.woods, 1.0, Habitat::Woods)?;
        for (name, area) in &map.areas {
            let context = || format!("areas.{name}");
            let surface = index(&mut out.surfaces, &library.surfaces, "surface", &area.cover).with_context(context)?;
            let value = out.surfaces[surface].value.clone();
            let region = match (&area.at, &area.radius, &area.outline) {
                (Some(at), Some(radius), None) => Region::Circle { center: place(*at), radius: **radius },
                (None, None, Some(outline)) => Region::Outline(outline.iter().map(|p| place(*p)).collect()),
                _ => return Err(anyhow!("an area needs either \"at\" and \"radius\" or an \"outline\"").context(context())),
            };
            // The irregular edge reaches beyond the region.
            let (low, high) = region.bounds();
            let rim = *value.fade * super::RAGGED / 2.0;
            // Trees hinder vehicles, and bushes do not.
            let trees: f64 = value.growth.values().filter(|g| library.plants.get(&g.plant).is_some_and(|p| p.value.trunk.is_some())).filter_map(|g| g.density).sum();
            let color = pick(&value.colors, &mut dice("areas", name));
            out.covers.push(Cover { name: name.clone(), surface, color, region, fade: *value.fade, low: low - rim, high: high + rim, wooded: (trees * area.density / WOODS).min(1.0) });
            out.grow(library, &format!("areas.{name}"), &value.growth, area.density, Habitat::Cover(out.covers.len() - 1))?;
        }

        let mut placer = Placer { terrain, library, props: vec![], things: vec![], wires: vec![] };
        for (name, line) in &map.lines {
            let points: Vec<DVec2> = line.points.iter().map(|p| place(*p)).collect();
            placer.row(&line.prop, &points, line.spacing, &mut dice("lines", name)).with_context(|| format!("lines.{name}"))?;
        }
        for (name, group) in &map.groups {
            let context = || format!("groups.{name}");
            let mut dice = dice("groups", name);
            let composition = library.compositions.get(&group.composition).with_context(|| format!("there is no composition \"{}\"", group.composition)).with_context(context)?;
            let (origin, turn) = map.placed(group.at, group.heading, group.airfield.as_ref());
            let on_map = |p: &Point| place(p.from(origin, turn));
            for floor in composition.value.floors.values() {
                let surface = index(&mut out.surfaces, &library.surfaces, "surface", &floor.surface).with_context(context)?;
                let color = pick(&out.surfaces[surface].value.colors, &mut dice);
                out.patches.push(Patch::new(surface, color, floor.outline.iter().map(on_map).collect()));
            }
            for piece in composition.value.props.values() {
                let prop = placer.prop(&piece.prop).with_context(context)?;
                placer.single(prop, on_map(&piece.at), turn + *piece.heading, *piece.height, piece.scale, &mut dice);
            }
            for row in composition.value.lines.values() {
                placer.row(&row.prop, &row.points.iter().map(on_map).collect::<Vec<_>>(), row.spacing, &mut dice).with_context(context)?;
            }
        }
        for (name, object) in &map.objects {
            let Some(id) = &object.prop else { continue };
            let prop = placer.prop(id).with_context(|| format!("objects.{name}"))?;
            let (at, turn) = map.placed(object.at, object.heading, object.airfield.as_ref());
            placer.single(prop, place(at), turn, *object.height, object.scale, &mut dice("objects", name));
        }
        (out.props, out.things, out.wires) = (placer.props, placer.things, placer.wires);

        let towns = map.towns.values().map(|t| Name { text: t.name.clone(), at: place(t.at), kind: NameKind::Town(*t.radius) });
        let fields = map.airfields.values().map(|a| Name { text: a.name.clone(), at: place(a.at), kind: NameKind::Airfield });
        let places = map.places.values().filter_map(|p| if let Landmark::Named(p) = p { Some(Name { text: p.name.clone(), at: place(p.at), kind: NameKind::Place }) } else { None });
        out.names = towns.chain(fields).chain(places).collect();
        Ok(out)
    }

    /// Takes what lies and stands on the ground.
    pub(crate) fn furnish(&mut self, f: Furnishing) {
        (self.surfaces, self.props, self.plants, self.covers, self.patches, self.things, self.wires, self.names, self.stands) = (f.surfaces, f.props, f.plants, f.covers, f.patches, f.things, f.wires, f.names, f.stands);
        self.on_patches = Grid::new(CELL, &self.patches.iter().map(|p| (p.low, p.high)).collect::<Vec<_>>());
        self.on_things = Grid::new(CELL, &self.things.iter().map(|t| (t.foot() - t.reach, t.foot() + t.reach)).collect::<Vec<_>>());
    }
}

/// Part of a layout that is computed on the graded ground.
#[derive(Default)]
pub(crate) struct Furnishing {
    surfaces: Vec<Used<kazakiri_data::Surface>>,
    props: Vec<Used<Prop>>,
    plants: Vec<Used<kazakiri_data::Plant>>,
    covers: Vec<Cover>,
    patches: Vec<Patch>,
    things: Vec<Thing>,
    wires: Vec<Wire>,
    names: Vec<Name>,
    stands: Vec<Stand>,
}

impl Furnishing {
    /// Lets the plants of an entry grow in a habitat. Rows run in one direction in the whole of it.
    fn grow(&mut self, library: &Library, entry: &str, growths: &Growths, share: f64, habitat: Habitat) -> Result<()> {
        let along = DVec2::from_angle(dice("rows", entry).between(0.0, std::f32::consts::PI) as f64);
        let origin = if let Habitat::Cover(i) = habitat { (self.covers[i].low + self.covers[i].high) / 2.0 } else { DVec2::ZERO };
        for (name, growth) in growths {
            let context = || format!("{entry}: {name}");
            let plant = index(&mut self.plants, &library.plants, "plant", &growth.plant).with_context(context)?;
            let order = match (growth.density, growth.spacing) {
                (Some(density), None) => Order::Chance(density * share),
                (None, Some([rows, plants])) => Order::Rows { spacing: [*rows, *plants], origin, along },
                _ => return Err(anyhow!("either \"density\" or \"spacing\" is needed").context(context())),
            };
            self.stands.push(Stand { plant, habitat, order, seed: seed(entry, name) });
        }
        Ok(())
    }
}

fn pick(colors: &[Color], dice: &mut Dice) -> Color {
    colors[(dice.roll() * colors.len() as f32) as usize % colors.len()]
}
