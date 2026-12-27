//! Finds maps that make no sense.

use crate::strip::BLEND;
use crate::{Strip, Terrain};
use anyhow::{Context, Result, anyhow, bail, ensure};
use glam::DVec2;
use kazakiri_data::Library;
use kazakiri_data::map::{Airfield, Course, Layer, Map};
use kazakiri_data::quantity::Length;
use std::fmt;

/// Length in metres of all roads of a map, number of their ways that are searched, and number of the houses of all towns.
const MOST_ROADS: f64 = 2_000_000.0;
const MOST_SEARCHES: usize = 200;
const MOST_HOUSES: u32 = 20_000;

/// Entry of a map at which its terrain cannot be built, by the table and the name in it. It is the outermost context of an error.
#[derive(Debug)]
pub struct At(pub &'static str, pub String);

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

/// Cause of an error: a definition that the map uses and that does not exist or has mistakes of its own.
#[derive(Debug)]
pub struct Missing(pub String);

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

/// Checks every value on its own.
pub(crate) fn values(map: &Map) -> Result<()> {
    positive("size", map.size)?;
    positive("depth", map.depth)?;
    for (name, layer) in &map.layers {
        layer_values(layer).with_context(|| At("layers", name.clone()))?;
    }
    for (name, area) in &map.areas {
        area.radius.map_or(Ok(()), |r| positive("radius", r)).with_context(|| At("areas", name.clone()))?;
    }
    for (name, airfield) in &map.airfields {
        airfield_values(airfield).with_context(|| At("airfields", name.clone()))?;
    }
    sums(map)?;
    for (name, object) in &map.objects {
        if let Some(field) = object.airfield.as_ref().filter(|f| !map.airfields.contains_key(*f)) {
            let known: Vec<&str> = map.airfields.keys().map(|k| k.as_str()).collect();
            bail!("objects.{name}: airfield \"{field}\" does not exist; the map has {known:?}");
        }
    }
    Ok(())
}

/// Checks what the entries of a map amount to together, so that its terrain is finished within a moment.
fn sums(map: &Map) -> Result<()> {
    let (mut length, mut searches, mut houses) = (0.0, 0, 0);
    for (name, road) in &map.roads {
        length += road.through.windows(2).map(|w| (w[1].east - w[0].east).hypot(w[1].north - w[0].north)).sum::<f64>();
        searches += if road.course == Course::Search { road.through.len() - 1 } else { 0 };
        let mistake = if length > MOST_ROADS {
            format!("with this road, the roads of the map are longer than {}km together", MOST_ROADS / 1000.0)
        } else if searches > MOST_SEARCHES {
            format!("with this road, the map has more than {MOST_SEARCHES} ways from point to point that have to be searched; give some roads the course \"curve\" and more points")
        } else {
            continue;
        };
        return Err(anyhow!(mistake).context(At("roads", name.clone())));
    }
    for (name, town) in &map.towns {
        houses += town.houses;
        if houses > MOST_HOUSES {
            return Err(anyhow!("with this town, the towns of the map have more than {MOST_HOUSES} houses together").context(At("towns", name.clone())));
        }
    }
    Ok(())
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

/// Checks what only shows in the finished terrain.
pub(crate) fn terrain(t: &Terrain) -> Result<()> {
    for strip in &t.strips {
        site(t, strip).with_context(|| At("airfields", strip.name.clone()))?;
    }
    for area in &t.areas {
        let size = area.high - area.low;
        let step = (size.max_element() / 500.0).max(100.0);
        let count = (size / step).ceil();
        for (i, k) in (0..=count.x as usize).flat_map(|i| (0..=count.y as usize).map(move |k| (i, k))) {
            let p = area.low + DVec2::new(i as f64, k as f64) * step;
            if p.abs().max_element() > t.half_size && t.ground(p.x, p.y) > 0.0 {
                bail!("there is land at [{:.0}, {:.0}], beyond the size of the map of {:.0}m; land must stay within {:.0}m of the center in each direction", p.x, -p.y, t.half_size * 2.0, t.half_size);
            }
        }
    }
    Ok(())
}
