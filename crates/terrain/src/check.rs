//! Finds maps that make no sense.

use crate::strip::BLEND;
use crate::{Strip, Terrain};
use anyhow::{Context, Result, bail, ensure};
use glam::DVec2;
use kazakiri_data::Library;
use kazakiri_data::map::{Layer, Map};
use kazakiri_data::quantity::Length;

/// Most trees per square kilometre that a forest may ask for.
const DENSEST: f64 = 3000.0;

/// Builds the terrain of every map, which finds all mistakes in their definitions.
pub fn check(library: &Library) -> Result<()> {
    for (id, map) in &library.maps {
        Terrain::new(map).with_context(|| format!("map \"{id}\""))?;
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
        layer_values(layer).with_context(|| format!("layers.{name}"))?;
    }
    for (name, forest) in &map.forests {
        positive("radius", forest.radius).with_context(|| format!("forests.{name}"))?;
        ensure!((0.0..=DENSEST).contains(&forest.density), "forests.{name}: density must lie between 0 and {DENSEST} trees per square kilometre, but is {}", forest.density);
    }
    for (name, a) in &map.airfields {
        ensure!(*a.length >= 400.0, "airfields.{name}: length must be at least 400m, but is {:.0}m", *a.length);
        ensure!((15.0..=120.0).contains(&*a.width), "airfields.{name}: width must lie between 15m and 120m, but is {:.0}m", *a.width);
        positive("elevation", a.elevation).with_context(|| format!("airfields.{name}"))?;
    }
    for (name, object) in &map.objects {
        if let Some(field) = object.airfield.as_ref().filter(|f| !map.airfields.contains_key(*f)) {
            let known: Vec<&str> = map.airfields.keys().map(|k| k.as_str()).collect();
            bail!("objects.{name}: airfield \"{field}\" does not exist; the map has {known:?}");
        }
    }
    Ok(())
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

/// Checks what only shows in the finished terrain.
pub(crate) fn terrain(t: &Terrain) -> Result<()> {
    for a in &t.strips {
        ensure!(area(a, 0.0).all(|p| p.abs().max_element() <= t.half_size), "airfields.{}: the airfield lies beyond the size of the map", a.name);
        for b in t.strips.iter().filter(|b| b.name != a.name) {
            ensure!(area(b, 0.0).all(|p| a.outside(p.x, p.y) >= BLEND), "airfields.{}: overlaps with the airfield \"{}\"; their level areas need a distance of {BLEND:.0}m", a.name, b.name);
            ensure!(area(b, BLEND).all(|p| b.center.y <= a.ceiling(p.x, p.y)), "airfields.{}: the higher airfield \"{}\" blocks the approach", a.name, b.name);
        }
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
