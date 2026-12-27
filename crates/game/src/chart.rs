//! Picture of the land from above for the large map: heights with contour lines and light from the northwest, the sea, woods, towns and roads.

use crate::atlas::Atlas;
use crate::hud::Show;
use crate::place::Screen;
use crate::session::Session;
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};
use kazakiri_sim::glam::DVec2;
use kazakiri_terrain::Terrain;
use kazakiri_terrain::layout::in_parallel;

/// Pixels along a side of the picture, and rows that are painted together.
const SIDE: usize = 1536;
const BAND: usize = 32;

/// Shallow and deep sea, and the depth in metres from which it counts as deep.
pub const SEA: [[f32; 3]; 2] = [[0.085, 0.165, 0.205], [0.045, 0.095, 0.135]];
const DEEP: f64 = 40.0;
/// Width of the edge along which the sea passes into the deep one, as a share of the side.
const RIM: f64 = 0.1;
/// Land from the coast to the highest ground, dark enough for the marks on it.
const LAND: [[f32; 3]; 4] = [[0.155, 0.205, 0.145], [0.235, 0.240, 0.165], [0.300, 0.265, 0.200], [0.400, 0.380, 0.350]];
const CONTOUR: [f32; 3] = [0.58, 0.50, 0.35];
const SHORE: [f32; 3] = [0.52, 0.62, 0.50];
const ROAD: [f32; 3] = [0.50, 0.47, 0.40];
/// Shares of the color of a surface, of a contour line and of a road over what lies below.
const COVER: f32 = 0.30;
const LINE: f32 = 0.42;
const PAVED: f32 = 0.75;
/// Brightness of a surface on the map relative to its color in daylight.
const DUSK: f32 = 0.45;

/// Distance from the middle to the edge of the shown part up to which it gets a picture of its own, as a share of that of the whole map.
const CLOSE: f64 = 0.3;
/// Size of that picture as a multiple of the shown part, so that the map can be moved a little, and the largest multiple before a finer one is painted.
const AROUND: f64 = 1.5;
const COARSE: f64 = 3.0;
/// Half of the width of contour lines and coasts in pixels.
const THIN: f64 = 1.1;
const BOLD: f64 = 1.5;

type Pixel = [f32; 3];

/// The picture of the present map, which is painted when a player opens the map for the first time in a mission. Until that is done it is the plain sea.
///
/// Its upper half shows the whole map, and the lower one a small part of it that the player looks at.
#[derive(Resource)]
pub struct Chart {
    pub image: Handle<Image>,
    /// Changes with every new picture.
    pub version: u32,
    work: Work,
    /// The picture of the whole map and its highest ground.
    whole: Option<(Vec<u8>, f64)>,
    close: Option<Square>,
    /// Nothing better will be painted for what is shown.
    settled: bool,
}

enum Work {
    Idle,
    Whole(Task<(Vec<u8>, f64)>),
    Close(Square, Task<Vec<u8>>),
}

/// Part of the land that is painted.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Square {
    middle: DVec2,
    half: f64,
}

impl Square {
    fn holds(&self, low: DVec2, high: DVec2) -> bool {
        low.cmpge(self.middle - self.half).all() && high.cmple(self.middle + self.half).all()
    }
}

impl Chart {
    pub fn is_done(&self) -> bool {
        self.settled
    }

    /// Part of the picture that shows a part of a map with a half size best, as shares of the sides of the picture.
    pub fn part(&self, land: f64, low: DVec2, high: DVec2) -> Rect {
        let close = self.close.filter(|c| c.holds(low, high));
        let (square, below) = close.map_or((Square { middle: DVec2::ZERO, half: land }, 0.0), |c| (c, 0.5));
        // The outermost pixels would mix with the other half.
        let edge = 0.5 / SIDE as f64;
        let share = |p: DVec2| ((p - square.middle) / (2.0 * square.half) + 0.5).clamp(DVec2::splat(edge), DVec2::splat(1.0 - edge));
        let at = |p: DVec2| (share(p) * DVec2::new(1.0, 0.5) + DVec2::Y * below).as_vec2();
        Rect::from_corners(at(low), at(high))
    }

    /// Picture of its own that the shown part of the map needs and does not have yet.
    fn wanted(&self, land: f64, [low, high]: [DVec2; 2]) -> Option<Square> {
        let shown = Square { middle: (low + high) / 2.0, half: (high - low).max_element() / 2.0 };
        let suits = |c: Square| c.holds(low.max(DVec2::splat(-land)), high.min(DVec2::splat(land))) && c.half < COARSE * shown.half;
        (shown.half > 0.0 && shown.half < CLOSE * land &&!self.close.is_some_and(suits)).then_some(Square { half: AROUND * shown.half, ..shown })
    }

    /// Joins the halves of the picture, and tells everybody.
    fn renew(&mut self, close: Option<(Square, Vec<u8>)>, images: &mut Assets<Image>) {
        let Some((whole, _)) = &self.whole else { return };
        let (square, below) = close.map_or_else(|| (None, bytes(&[SEA[1]]).repeat(SIDE * SIDE)), |(s, pixels)| (Some(s), pixels));
        let _ = images.insert(self.image.id(), picture([whole.as_slice(), &below].concat(), SIDE, 2 * SIDE));
        (self.close, self.version) = (square, self.version + 1);
    }
}

pub struct ChartPlugin;

impl Plugin for ChartPlugin {
    fn build(&self, app: &mut App) {
        let image = app.world_mut().resource_mut::<Assets<Image>>().add(blank());
        app.insert_resource(Chart { image, version: 0, work: Work::Idle, whole: None, close: None, settled: false }).add_systems(OnEnter(Screen::Mission), clean).add_systems(Update, go_on.run_if(resource_exists::<Session>));
    }
}

fn picture(pixels: Vec<u8>, width: usize, height: usize) -> Image {
    let size = Extent3d { width: width as u32, height: height as u32, depth_or_array_layers: 1 };
    let mut image = Image::new(size, TextureDimension::D2, pixels, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
    let (clamp, linear) = (ImageAddressMode::ClampToEdge, ImageFilterMode::Linear);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor { address_mode_u: clamp, address_mode_v: clamp, mag_filter: linear, min_filter: linear, ..default() });
    image
}

fn blank() -> Image {
    picture(bytes(&[SEA[1]]), 1, 1)
}

/// Forgets the map of the mission before.
fn clean(mut chart: ResMut<Chart>, mut images: ResMut<Assets<Image>>) {
    let _ = images.insert(chart.image.id(), blank());
    *chart = Chart { image: chart.image.clone(), version: chart.version + 1, work: Work::Idle, whole: None, close: None, settled: false };
}

/// Begins the painting when it is needed, and takes it over when it is finished.
fn go_on(session: Res<Session>, show: Res<Show>, atlas: Res<Atlas>, mut chart: ResMut<Chart>, mut images: ResMut<Assets<Image>>) {
    match std::mem::replace(&mut chart.work, Work::Idle) {
        Work::Whole(mut task) => match check_ready(&mut task) {
            Some(whole) => {
                chart.whole = Some(whole);
                chart.renew(None, &mut images);
            }
            None => chart.work = Work::Whole(task),
        },
        Work::Close(square, mut task) => match check_ready(&mut task) {
            Some(pixels) => chart.renew(Some((square, pixels)), &mut images),
            None => chart.work = Work::Close(square, task),
        },
        Work::Idle => {}
    }
    if !matches!(chart.work, Work::Idle) || !show.large_map {
        return;
    }
    let terrain = session.world.terrain.clone();
    let pool = AsyncComputeTaskPool::get();
    let land = Square { middle: DVec2::ZERO, half: terrain.half_size };
    match chart.whole.as_ref().map(|(_, highest)| *highest) {
        None => {
            chart.work = Work::Whole(pool.spawn(async move {
                let heights = heights(&terrain, land, SIDE);
                let highest = heights.iter().copied().fold(1.0, f64::max);
                (bytes(&paint(&terrain, land, SIDE, &heights, highest)), highest)
            }));
        }
        Some(highest) => {
            let wanted = chart.wanted(land.half, atlas.bounds());
            chart.settled = wanted.is_none();
            if let Some(square) = wanted {
                chart.work = Work::Close(square, pool.spawn(async move { bytes(&paint(&terrain, square, SIDE, &heights(&terrain, square, SIDE), highest)) }));
            }
        }
    }
}

fn bytes(pixels: &[Pixel]) -> Vec<u8> {
    pixels.iter().flat_map(|p| [p[0], p[1], p[2], 1.0]).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8).collect()
}

fn mix(a: Pixel, b: Pixel, share: f32) -> Pixel {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * share)
}

/// Height between two contour lines, for at most about eight of them up to the highest ground.
pub fn interval(highest: f64) -> f64 {
    [5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0].into_iter().find(|step| highest / step <= 8.0).unwrap_or(1000.0)
}

fn land(share: f64) -> Pixel {
    let at = share.clamp(0.0, 1.0).sqrt() * (LAND.len() - 1) as f64;
    let i = (at as usize).min(LAND.len() - 2);
    mix(LAND[i], LAND[i + 1], (at - i as f64) as f32)
}

fn rows(first: usize, side: usize) -> impl Iterator<Item = (usize, usize)> {
    (first..(first + BAND).min(side)).flat_map(move |row| (0..side).map(move |column| (column, row)))
}

/// Heights of the pixels of a square from the northwest corner on, row by row.
fn heights(terrain: &Terrain, square: Square, side: usize) -> Vec<f64> {
    let step = 2.0 * square.half / side as f64;
    let place = |(column, row): (usize, usize)| DVec2::new(column as f64 + 0.5, row as f64 + 0.5) * step + square.middle - square.half;
    let bands: Vec<usize> = (0..side).step_by(BAND).collect();
    in_parallel(&bands, |first| rows(*first, side).map(place).map(|p| terrain.ground(p.x, p.y)).collect::<Vec<f64>>()).concat()
}

/// Share of a line with a width through all places with a level that covers a pixel, from the height at its middle and those at its neighbors to the west, the east, the north and the south.
fn drawn(level: f64, here: f64, around: [f64; 4], width: f64) -> f32 {
    let (lowest, highest) = around.iter().fold((here, here), |(low, high), h| (low.min(*h), high.max(*h)));
    let rise = ((around[1] - around[0]) / 2.0).hypot((around[3] - around[2]) / 2.0);
    if (lowest..highest).contains(&level) { (width - (here - level).abs() / rise.max(1e-9)).clamp(0.0, 1.0) as f32 } else { 0.0 }
}

/// Colors of the pixels of a square, whose heights are given together with that of the highest ground of the map.
fn paint(terrain: &Terrain, square: Square, side: usize, heights: &[f64], highest: f64) -> Vec<Pixel> {
    let step = 2.0 * square.half / side as f64;
    let whole = square.half >= terrain.half_size;
    let bands: Vec<usize> = (0..side).step_by(BAND).collect();
    // A small part has room for more lines.
    let contour = interval(highest * (2.0 * square.half / terrain.half_size).min(1.0));
    let band = |first: &usize| -> Vec<Pixel> {
        let mut pixels: Vec<Pixel> = Vec::with_capacity(BAND * side);
        for (column, row) in rows(*first, side) {
            let at = |c: usize, r: usize| heights[r.min(side - 1) * side + c.min(side - 1)];
            let (here, right, below) = (at(column, row), at(column + 1, row), at(column, row + 1));
            let mut color = if here > 0.0 {
                let light = ((right + below - 2.0 * here) / step).atan() as f32;
                let ground = land(here / highest);
                if light < 0.0 { mix(ground, [0.0; 3], (-0.7 * light).min(0.6)) } else { mix(ground, [1.0; 3], (0.35 * light).min(0.35)) }
            } else {
                // At the edge of the picture the sea has the color of what lies beyond it.
                let rim = if whole { column.min(row).min(side - 1 - column.max(row)) as f64 / (side as f64 * RIM) } else { 1.0 };
                mix(SEA[0], SEA[1], (-here / DEEP).max(1.0 - rim).min(1.0) as f32)
            };
            let around = [at(column.saturating_sub(1), row), right, at(column, row.saturating_sub(1)), below];
            let level = (here / contour).round() * contour;
            if level > 0.0 {
                color = mix(color, CONTOUR, LINE * drawn(level, here, around, THIN));
            }
            pixels.push(mix(color, SHORE, 0.8 * drawn(0.0, here, around, BOLD)));
        }
        cover(terrain, &mut pixels, &heights[first * side..], *first, side, (square.middle - square.half, step));
        pixels
    };
    in_parallel(&bands, band).concat()
}

/// Adds woods, towns and fields on land and roads to a band of rows, whose heights are given together with the northwest corner of the picture and the size of a pixel.
fn cover(terrain: &Terrain, pixels: &mut [Pixel], heights: &[f64], first: usize, side: usize, (corner, step): (DVec2, f64)) {
    let layout = terrain.layout();
    let rows = pixels.len() / side;
    let low = corner + DVec2::Y * first as f64 * step;
    let place = |column: usize, row: usize| low + DVec2::new(column as f64 + 0.5, row as f64 + 0.5) * step;
    let high = low + DVec2::new(side as f64, rows as f64) * step;
    let within = |a: DVec2, b: DVec2| {
        let (a, b) = (((a - low) / step).max(DVec2::ZERO), ((b - low) / step).min(DVec2::new(side as f64, rows as f64)));
        (a.y as usize..(b.y.max(0.0).ceil() as usize).min(rows)).flat_map(move |r| (a.x as usize..(b.x.max(0.0).ceil() as usize).min(side)).map(move |c| (c, r)))
    };
    let dusk = |color: kazakiri_data::Color| color.0.map(|v| v as f32 / 255.0 * DUSK);
    for (_, area) in layout.covers_in(low, high) {
        for (c, r) in within(area.low, area.high).filter(|(c, r)| heights[r * side + c] > 0.0) {
            let share = area.share(place(c, r)) as f32;
            pixels[r * side + c] = mix(pixels[r * side + c], dusk(area.color), COVER * 2.0 * share);
        }
    }
    for (_, patch) in layout.patches_in(low, high) {
        for (c, r) in within(patch.low, patch.high).filter(|(c, r)| patch.contains(place(*c, *r))) {
            pixels[r * side + c] = mix(pixels[r * side + c], dusk(patch.color), COVER);
        }
    }
    for (road, piece) in layout.pieces_in(low - step, high + step) {
        let road = &layout.roads[road];
        let [a, b] = [piece, piece + 1].map(|i| DVec2::new(road.points[i].at.x, road.points[i].at.z));
        // Narrow streets would only darken the towns.
        let reach = road.half.max(0.45 * step);
        for (c, r) in within(a.min(b) - reach, a.max(b) + reach) {
            let (p, line) = (place(c, r), b - a);
            let along = ((p - a).dot(line) / line.length_squared().max(1e-9)).clamp(0.0, 1.0);
            if p.distance(a + line * along) < reach {
                pixels[r * side + c] = mix(pixels[r * side + c], ROAD, PAVED);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contour_lines_stay_apart() {
        assert_eq!([30.0, 130.0, 430.0, 1500.0, 9000.0].map(interval), [5.0, 20.0, 100.0, 200.0, 1000.0]);
    }

    #[test]
    fn the_picture_shows_land_sea_and_roads_where_they_are() {
        let library = kazakiri_testing::library();
        let terrain = Terrain::new(&library.maps[&"std:lowlands".into()], &library).unwrap();
        let side = 256;
        let land = Square { middle: DVec2::ZERO, half: terrain.half_size };
        let pixels = paint(&terrain, land, side, &heights(&terrain, land, side), 224.0);
        assert_eq!(pixels.len(), side * side);
        let step = 2.0 * terrain.half_size / side as f64;
        let color = |p: DVec2| {
            let at = ((p + terrain.half_size) / step).as_uvec2();
            pixels[at.y as usize * side + at.x as usize]
        };
        let (mut wet, mut dry) = (0, 0);
        for (i, k) in (0..40).flat_map(|i| (0..40).map(move |k| (i, k))) {
            let p = DVec2::new(i as f64 + 0.5, k as f64 + 0.5) / 20.0 * terrain.half_size - terrain.half_size;
            let around = [DVec2::ZERO, DVec2::X, DVec2::Y, DVec2::NEG_X, DVec2::NEG_Y].map(|d| terrain.ground(p.x + d.x * 2.0 * step, p.y + d.y * 2.0 * step));
            let [red, _, blue] = color(p);
            if around.iter().all(|h| *h < -1.0) {
                assert!(blue > red * 1.5, "sea at {p}");
                wet += 1;
            } else if around.iter().all(|h| *h > 1.0) {
                assert!(blue < red * 1.5, "land at {p}");
                dry += 1;
            }
        }
        assert!(wet > 50 && dry > 50, "{wet} {dry}");
        let road = terrain.layout().roads.last().unwrap();
        let on = road.points.iter().filter(|p| color(DVec2::new(p.at.x, p.at.z))[0] > 0.3).count();
        assert!(on * 10 > road.points.len() * 8, "{on} of {}", road.points.len());
        // The same road through the middle of a small part.
        let middle = DVec2::new(road.points[road.points.len() / 2].at.x, road.points[road.points.len() / 2].at.z);
        let part = Square { middle, half: 500.0 };
        let pixels = paint(&terrain, part, side, &heights(&terrain, part, side), 224.0);
        assert!(pixels[side * side / 2 + side / 2][0] > 0.3);
    }

    #[test]
    fn a_small_part_gets_a_picture_of_its_own() {
        let mut chart = Chart { image: Handle::default(), version: 0, work: Work::Idle, whole: None, close: None, settled: false };
        let shown = |x: f64, half: f64| [DVec2::new(x - half, -half), DVec2::new(x + half, half)];
        assert_eq!(chart.wanted(20_000.0, shown(0.0, 10_000.0)), None);
        let square = chart.wanted(20_000.0, shown(3000.0, 2000.0)).unwrap();
        assert_eq!(square, Square { middle: DVec2::new(3000.0, 0.0), half: 3000.0 });
        let [low, high] = shown(3000.0, 2000.0);
        assert!(chart.part(20_000.0, low, high).max.y < 0.5, "until then the whole map has to do");
        chart.close = Some(square);
        assert_eq!(chart.part(20_000.0, low, high), Rect::new(1.0 / 6.0, 0.5 + 1.0 / 12.0, 5.0 / 6.0, 1.0 - 1.0 / 12.0));
        let again = [(3500.0, 2000.0), (4500.0, 2000.0), (3000.0, 900.0), (3000.0, 2900.0)].map(|(x, half)| chart.wanted(20_000.0, shown(x, half)).is_some());
        assert_eq!(again, [false, true, true, false]);
    }
}
