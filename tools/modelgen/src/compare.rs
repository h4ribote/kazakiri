//! Compares pictures of the same name in two directories.

use anyhow::{Context, Result, bail};
use std::path::Path;

/// Difference of a color channel, out of 255, from which a pixel counts as different.
const THRESHOLD: u8 = 24;

/// Side of the enlarged region and its magnification.
const REGION: u32 = 160;
const ZOOM: u32 = 4;

/// Prints the share of differing pixels per picture and the box around them; fails when a picture is missing or has another size.
/// With a third directory it also writes, for every changed picture, the region that changed most: old, new and the differing pixels in white.
pub fn compare(old: &Path, new: &Path, out: Option<&Path>) -> Result<()> {
    if let Some(dir) = out {
        std::fs::create_dir_all(dir)?;
    }
    let mut names: Vec<_> = std::fs::read_dir(old)?.collect::<std::io::Result<Vec<_>>>()?.into_iter().map(|e| e.file_name()).filter(|n| Path::new(n).extension().is_some_and(|e| e == "png")).collect();
    names.sort();
    if names.is_empty() {
        bail!("{} contains no pictures", old.display());
    }
    std::thread::scope(|s| {
        let jobs: Vec<_> = names.iter().map(|n| s.spawn(move || describe(&old.join(n), &new.join(n), out.map(|o| o.join(n))))).collect();
        for (name, job) in names.iter().zip(jobs) {
            println!("{}: {}", name.display(), job.join().unwrap()?);
        }
        Ok(())
    })
}

/// Enlarged old and new picture and the differing pixels around the busiest spot.
fn enlarge(a: &image::RgbImage, b: &image::RgbImage, different: &[(u32, u32)]) -> image::RgbImage {
    let mut counts = std::collections::HashMap::<(u32, u32), usize>::new();
    let cell = REGION / 2;
    different.iter().for_each(|(x, y)| *counts.entry((x / cell, y / cell)).or_default() += 1);
    let (x, y) = counts.into_iter().max_by_key(|(at, n)| (*n, *at)).map_or((0, 0), |(at, _)| at);
    let corner = |v: u32, size: u32| (v * cell).saturating_sub(cell / 2).min(size.saturating_sub(REGION));
    let (x, y) = (corner(x, a.width()), corner(y, a.height()));
    let marked: std::collections::HashSet<_> = different.iter().copied().collect();
    let side = REGION * ZOOM;
    image::RgbImage::from_fn(side * 3, side, |px, py| {
        let at = ((x + px % side / ZOOM).min(a.width() - 1), (y + py / ZOOM).min(a.height() - 1));
        match px / side {
            0 => *a.get_pixel(at.0, at.1),
            1 => *b.get_pixel(at.0, at.1),
            _ => image::Rgb([if marked.contains(&at) { 255 } else { 0 }; 3]),
        }
    })
}

fn describe(old: &Path, new: &Path, out: Option<std::path::PathBuf>) -> Result<String> {
    let open = |p: &Path| -> Result<image::RgbImage> { Ok(image::open(p).with_context(|| p.display().to_string())?.to_rgb8()) };
    let (a, b) = (open(old)?, open(new)?);
    if a.dimensions() != b.dimensions() {
        bail!("{}: the pictures have different sizes", old.display());
    }
    let different: Vec<(u32, u32)> = a.enumerate_pixels().filter(|(x, y, p)| p.0.iter().zip(b.get_pixel(*x, *y).0).any(|(p, q)| p.abs_diff(q) > THRESHOLD)).map(|(x, y, _)| (x, y)).collect();
    if let (Some(path), false) = (out, different.is_empty()) {
        enlarge(&a, &b, &different).save(path)?;
    }
    let share = different.len() as f32 * 100.0 / (a.width() * a.height()) as f32;
    let (xs, ys) = (different.iter().map(|p| p.0), different.iter().map(|p| p.1));
    let place = match (xs.clone().min(), xs.max(), ys.clone().min(), ys.max()) {
        (Some(x0), Some(x1), Some(y0), Some(y1)) => format!(" within x {x0}..{x1}, y {y0}..{y1}"),
        _ => String::new(),
    };
    Ok(format!("{} pixels differ ({share:.3}%){place}", different.len()))
}
