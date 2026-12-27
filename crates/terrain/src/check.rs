//! Finds maps that make no sense.

use crate::strip::BLEND;
use crate::{Strip, Terrain};
use anyhow::{Context, Error, Result, anyhow, ensure};
use glam::DVec2;
use kazakiri_data::Library;
use kazakiri_data::map::{Airfield, Course, Layer, Map};
use kazakiri_data::problem::Item;
use kazakiri_data::quantity::Length;
use std::fmt;

/// Length in metres of all roads of a map, number of their ways that are searched, and number of the houses of all towns.
const MOST_ROADS: f64 = 2_000_000.0;
const MOST_SEARCHES: usize = 200;
const MOST_HOUSES: u32 = 20_000;

/// Mistake in an entry of a map, which the terrain leaves out.
#[derive(Clone, Debug, PartialEq)]
pub struct Flaw {
    pub item: Item,
    pub message: String,
    /// The cause lies in another definition or is found without the terrain, so that it is reported there.
    pub elsewhere: bool,
}

/// Everything that keeps the terrain of a map from being complete.
#[derive(Clone, Debug, Default)]
pub struct Flaws(pub Vec<Flaw>);

impl Flaws {
    /// Notes an error, whose outermost context names the entry.
    pub(crate) fn add(&mut self, e: Error) {
        let elsewhere = e.downcast_ref::<Missing>().is_some();
        let reason = |skipped: usize| e.chain().skip(skipped).map(|cause| cause.to_string()).collect::<Vec<_>>().join(": ");
        let (item, message) = match e.downcast_ref::<At>() {
            Some(At(table, name)) => (Item::default().key(table).key(name), reason(1)),
            None => (Item::default(), reason(0)),
        };
        self.0.push(Flaw { item, message, elsewhere });
    }

    /// Value of a result, or nothing after noting its error.
    pub(crate) fn take<T>(&mut self, result: Result<T>) -> Option<T> {
        result.map_err(|e| self.add(e)).ok()
    }
}

impl fmt::Display for Flaws {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let all: Vec<String> = self.0.iter().map(|flaw| if flaw.item == Item::default() { flaw.message.clone() } else { format!("{}: {}", flaw.item, flaw.message) }).collect();
        f.write_str(&all.join("\n"))
    }
}

impl std::error::Error for Flaws {}

/// Entry of a map by the table and the name in it, as the outermost context of an error.
#[derive(Debug)]
pub(crate) struct At(pub &'static str, pub String);

impl At {
    /// Entry to which a road of the layout belongs. Streets have the name of their town with a number.
    pub(crate) fn road(name: &str) -> At {
        name.split_once('.').map_or(At("roads", name.to_string()), |(town, _)| At("towns", town.to_string()))
    }
}

impl fmt::Display for At {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}", self.0, self.1)
    }
}

/// Cause of an error that is reported elsewhere, such as a definition that does not exist or has mistakes of its own.
#[derive(Debug)]
pub(crate) struct Missing(pub String);

impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Missing {}

/// Builds the terrain of every map, which finds all mistakes in their definitions.
pub fn check(library: &Library) -> Result<()> {
    for (id, map) in &library.maps {
        Terrain::new(map, library).with_context(|| format!("map \"{id}\""))?;
    }
    Ok(())
}

fn positive(name: &str, value: Length) -> Result<()> {
    ensure!(*value > 0.0, "{name} must be above 0m, but is {:.0}m", *value);
    Ok(())
}

/// Checks every value on its own and takes the entries with mistakes out of the map. Returns whether there can be a terrain at all.
pub(crate) fn values(map: &mut Map, flaws: &mut Flaws) -> bool {
    let whole = [flaws.take(positive("size", map.size)), flaws.take(positive("depth", map.depth))];
    map.layers.retain(|name, layer| flaws.take(layer_values(layer).with_context(|| At("layers", name.clone()))).is_some());
    map.areas.retain(|name, area| flaws.take(area.radius.map_or(Ok(()), |r| positive("radius", r)).with_context(|| At("areas", name.clone()))).is_some());
    map.airfields.retain(|name, airfield| flaws.take(airfield_values(airfield).with_context(|| At("airfields", name.clone()))).is_some());
    sums(map, flaws);
    let known: Vec<String> = map.airfields.keys().cloned().collect();
    let mut exists = |table: &'static str, name: &String, field: &Option<String>| {
        let unknown = field.as_ref().filter(|f| !known.contains(f));
        unknown.into_iter().for_each(|field| flaws.add(Error::new(Missing(format!("airfield \"{field}\" does not exist; the map has {known:?}"))).context(At(table, name.clone()))));
        unknown.is_none()
    };
    map.objects.retain(|name, object| exists("objects", name, &object.airfield));
    map.groups.retain(|name, group| exists("groups", name, &group.airfield));
    whole.iter().all(Option::is_some)
}

/// Checks what the entries of a map amount to together, so that its terrain is finished within a moment. The entry that is too much is taken out with all after it.
fn sums(map: &mut Map, flaws: &mut Flaws) {
    let (mut length, mut searches, mut houses) = (0.0, 0, 0);
    let too_much = map.roads.iter().position(|(name, road)| {
        length += road.through.windows(2).map(|w| (w[1].east - w[0].east).hypot(w[1].north - w[0].north)).sum::<f64>();
        searches += if road.course == Course::Search { road.through.len().saturating_sub(1) } else { 0 };
        let mistake = if length > MOST_ROADS {
            format!("with this road, the roads of the map are longer than {}km together", MOST_ROADS / 1000.0)
        } else if searches > MOST_SEARCHES {
            format!("with this road, the map has more than {MOST_SEARCHES} ways from point to point that have to be searched; give some roads the course \"curve\" and more points")
        } else {
            return false;
        };
        flaws.add(anyhow!(mistake).context(At("roads", name.clone())));
        true
    });
    too_much.into_iter().for_each(|first| map.roads.truncate(first));
    let too_much = map.towns.iter().position(|(name, town)| {
        houses += town.houses;
        if houses > MOST_HOUSES {
            flaws.add(anyhow!("with this town, the towns of the map have more than {MOST_HOUSES} houses together").context(At("towns", name.clone())));
        }
        houses > MOST_HOUSES
    });
    too_much.into_iter().for_each(|first| map.towns.truncate(first));
}

fn airfield_values(a: &Airfield) -> Result<()> {
    ensure!(*a.length >= 400.0, "length must be at least 400m, but is {:.0}m", *a.length);
    ensure!((15.0..=120.0).contains(&*a.width), "width must lie between 15m and 120m, but is {:.0}m", *a.width);
    positive("elevation", a.elevation)
}

fn layer_values(layer: &Layer) -> Result<()> {
    match layer {
        Layer::Island { radius, peak, roughness, .. } => {
            positive("radius", *radius)?;
            ensure!(**peak >= 0.0, "peak must not be below 0m, but is {:.0}m", **peak);
            ensure!((0.0..=1.0).contains(roughness), "roughness must lie between 0 and 1, but is {roughness}");
        }
        Layer::Heightmap { size, height, blend, .. } => {
            size.iter().try_for_each(|s| positive("size", *s))?;
            ensure!(height[0] != height[1], "height gives black and white the same height of {:.0}m", *height[0]);
            if let Some(blend) = blend {
                positive("blend", *blend)?;
                ensure!(**blend <= size[0].min(*size[1]) / 2.0, "blend must not exceed half of the shorter side, but is {:.0}m", **blend);
            }
        }
        Layer::Plateau { radius, blend, .. } => {
            positive("radius", *radius)?;
            positive("blend", *blend)?;
        }
    }
    Ok(())
}

/// Points in the level area of an airfield, or in a rim of the given width around it as well, close enough together to notice another airfield.
fn area(strip: &Strip, rim: f64) -> impl Iterator<Item = DVec2> + '_ {
    let half = strip.level() + rim;
    let count = (half / 50.0).ceil();
    let line = |n: f64| (0..=(n as i32) * 2).map(move |i| i as f64 / n - 1.0);
    line(count.x).flat_map(move |i| line(count.y).map(move |k| (i, k))).map(move |(i, k)| {
        let p = strip.place(i * half.x, k * half.y);
        DVec2::new(p.x, p.z)
    })
}

/// Checks the place of an airfield on the map and among the others.
fn site(t: &Terrain, a: &Strip) -> Result<()> {
    ensure!(area(a, 0.0).all(|p| p.abs().max_element() <= t.half_size), "the airfield lies beyond the size of the map");
    for b in t.strips.iter().filter(|b| b.name != a.name) {
        ensure!(area(b, 0.0).all(|p| a.outside(p.x, p.y) >= BLEND), "overlaps with the airfield \"{}\"; their level areas need a distance of {BLEND:.0}m", b.name);
        ensure!(area(b, BLEND).all(|p| b.center.y <= a.ceiling(p.x, p.y)), "the higher airfield \"{}\" blocks the approach", b.name);
    }
    Ok(())
}

/// Checks what only shows in the natural ground of a map, whose layers are those of the terrain.
pub(crate) fn terrain(t: &Terrain, map: &Map, flaws: &mut Flaws) {
    // An airfield in a wrong place is one mistake, whatever land it raises there.
    let placed: Vec<bool> = t.strips.iter().map(|strip| flaws.take(site(t, strip).with_context(|| At("airfields", strip.name.clone()))).is_some()).collect();
    let entries = map.layers.keys().map(|name| At("layers", name.clone())).chain(t.strips.iter().map(|s| At("airfields", s.name.clone())));
    for (i, (area, entry)) in t.areas.iter().zip(entries).enumerate() {
        let size = area.high - area.low;
        let step = (size.max_element() / 500.0).max(100.0);
        let count = (size / step).ceil();
        let mut places = (0..=count.x as usize).flat_map(|i| (0..=count.y as usize).map(move |k| area.low + DVec2::new(i as f64, k as f64) * step));
        // Every entry answers for the land that it raises itself.
        let raises = |p: DVec2| match t.shapes.get(i) {
            Some(shape) => area.contains(p) && shape.apply(p, -t.depth) > 0.0,
            None => placed[i - t.shapes.len()] && t.strips[i - t.shapes.len()].flatten(p.x, p.y, -t.depth) > 0.0,
        };
        if let Some(p) = places.find(|p| p.abs().max_element() > t.half_size && raises(*p) && t.ground(p.x, p.y) > 0.0) {
            let message = format!("there is land at [{:.0}, {:.0}], beyond the size of the map of {:.0}m; land must stay within {:.0}m of the center in each direction", p.x, 0.0 - p.y, t.half_size * 2.0, t.half_size);
            flaws.add(anyhow!(message).context(entry));
        }
    }
}
