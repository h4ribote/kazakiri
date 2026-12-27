//! Picture of the land from above for the large map: heights with contour lines and light from the northwest, the sea, woods, towns and roads.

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

type Pixel = [f32; 3];

/// The picture of the present map, which is painted when a player opens the map for the first time in a mission. Until that is done it is the plain sea.
#[derive(Resource)]
pub struct Chart {
    pub image: Handle<Image>,
    work: Work,
}

enum Work {
    Blank,
    Painting(Task<Vec<u8>>),
    Done,
}

impl Chart {
    pub fn is_done(&self) -> bool {
        matches!(self.work, Work::Done)
    }
}

pub struct ChartPlugin;

impl Plugin for ChartPlugin {
    fn build(&self, app: &mut App) {
        let image = app.world_mut().resource_mut::<Assets<Image>>().add(blank());
        app.insert_resource(Chart { image, work: Work::Blank }).add_systems(OnEnter(Screen::Mission), clean).add_systems(Update, go_on.run_if(resource_exists::<Session>));
    }
}

fn picture(pixels: Vec<u8>, side: usize) -> Image {
    let size = Extent3d { width: side as u32, height: side as u32, depth_or_array_layers: 1 };
    let mut image = Image::new(size, TextureDimension::D2, pixels, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
    let (clamp, linear) = (ImageAddressMode::ClampToEdge, ImageFilterMode::Linear);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor { address_mode_u: clamp, address_mode_v: clamp, mag_filter: linear, min_filter: linear, ..default() });
    image
}

fn blank() -> Image {
    picture(bytes(&[SEA[1]]), 1)
}

/// Forgets the map of the mission before.
fn clean(mut chart: ResMut<Chart>, mut images: ResMut<Assets<Image>>) {
    let _ = images.insert(chart.image.id(), blank());
    chart.work = Work::Blank;
}

/// Begins the painting when it is needed, and takes it over when it is finished.
fn go_on(session: Res<Session>, show: Res<Show>, mut chart: ResMut<Chart>, mut images: ResMut<Assets<Image>>) {
    match &mut chart.work {
        Work::Blank if show.large_map => {
            let terrain = session.world.terrain.clone();
            chart.work = Work::Painting(AsyncComputeTaskPool::get().spawn(async move { bytes(&paint(&terrain, SIDE)) }));
        }
        Work::Painting(task) => {
            if let Some(pixels) = check_ready(task) {
                let _ = images.insert(chart.image.id(), picture(pixels, SIDE));
                chart.work = Work::Done;
            }
        }
        Work::Blank | Work::Done => {}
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

/// Colors of the whole map from the northwest corner on, row by row.
fn paint(terrain: &Terrain, side: usize) -> Vec<Pixel> {
    let step = 2.0 * terrain.half_size / side as f64;
    let place = |column: usize, row: usize| DVec2::new(column as f64 + 0.5, row as f64 + 0.5) * step - terrain.half_size;
    let bands: Vec<usize> = (0..side).step_by(BAND).collect();
    let rows = |first: usize| first..(first + BAND).min(side);
    let heights: Vec<f64> = in_parallel(&bands, |first| rows(*first).flat_map(|row| (0..side).map(move |column| (column, row))).map(|(c, r)| place(c, r)).map(|p| terrain.ground(p.x, p.y)).collect::<Vec<f64>>()).concat();
    let highest = heights.iter().copied().fold(1.0, f64::max);
    let contour = interval(highest);
    let band = |first: &usize| -> Vec<Pixel> {
        let mut pixels: Vec<Pixel> = Vec::with_capacity(BAND * side);
        for (column, row) in rows(*first).flat_map(|row| (0..side).map(move |column| (column, row))) {
            let at = |c: usize, r: usize| heights[r.min(side - 1) * side + c.min(side - 1)];
            let (here, right, below) = (at(column, row), at(column + 1, row), at(column, row + 1));
            let mut color = if here > 0.0 {
                let light = ((right + below - 2.0 * here) / step).atan() as f32;
                let ground = land(here / highest);
                if light < 0.0 { mix(ground, [0.0; 3], (-0.7 * light).min(0.6)) } else { mix(ground, [1.0; 3], (0.35 * light).min(0.35)) }
            } else {
                // At the edge of the picture the sea has the color of what lies beyond it.
                let rim = column.min(row).min(side - 1 - column.max(row)) as f64 / (side as f64 * RIM);
                mix(SEA[0], SEA[1], (-here / DEEP).max(1.0 - rim).min(1.0) as f32)
            };
            let level = |height: f64| (height / contour).floor();
            if [right, below].iter().any(|h| (*h > 0.0) != (here > 0.0)) {
                color = mix(color, SHORE, 0.8);
            } else if here > 0.0 && [right, below].iter().any(|h| level(*h) != level(here)) {
                color = mix(color, CONTOUR, LINE);
            }
            pixels.push(color);
        }
        cover(terrain, &mut pixels, &heights[first * side..], *first, side, step);
        pixels
    };
    in_parallel(&bands, band).concat()
}

/// Adds woods, towns and fields on land and roads to a band of rows, whose heights are given.
fn cover(terrain: &Terrain, pixels: &mut [Pixel], heights: &[f64], first: usize, side: usize, step: f64) {
    let (layout, half) = (terrain.layout(), terrain.half_size);
    let rows = pixels.len() / side;
    let place = |column: usize, row: usize| DVec2::new(column as f64 + 0.5, (first + row) as f64 + 0.5) * step - half;
    let low = DVec2::new(-half, first as f64 * step - half);
    let high = low + DVec2::new(2.0 * half, rows as f64 * step);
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
        let pixels = paint(&terrain, side);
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
    }
}
