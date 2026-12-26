//! Heights from grayscale images.

use anyhow::{Context, Result, bail, ensure};
use glam::DVec2;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

/// Heights in rows from north to south, from 0 for black to 1 for white.
pub(crate) struct Relief {
    columns: usize,
    rows: usize,
    values: Vec<f32>,
}

impl Relief {
    pub fn load(path: &Path) -> Result<Relief> {
        Self::read(path).with_context(|| path.display().to_string())
    }

    fn read(path: &Path) -> Result<Relief> {
        let limits = png::Limits { bytes: 1 << 30 };
        let mut decoder = png::Decoder::new_with_limits(BufReader::new(File::open(path)?), limits);
        decoder.set_transformations(png::Transformations::IDENTITY);
        let mut image = decoder.read_info()?;
        let (columns, rows) = (image.info().width as usize, image.info().height as usize);
        let (color, depth) = image.output_color_type();
        if color != png::ColorType::Grayscale || !matches!(depth, png::BitDepth::Eight | png::BitDepth::Sixteen) {
            bail!("a height map is a grayscale image with 8 or 16 bits, but this one is {color:?} with {} bits", depth as u8);
        }
        ensure!(columns >= 4 && rows >= 4, "a height map has at least 4 x 4 pixels, but this one has {columns} x {rows}");
        let mut bytes = vec![0; image.output_buffer_size().context("the image is too large")?];
        image.next_frame(&mut bytes)?;
        let values = match depth {
            png::BitDepth::Sixteen => bytes.as_chunks().0.iter().map(|b| u16::from_be_bytes(*b) as f32 / 65535.0).collect(),
            _ => without_terraces(bytes.iter().map(|b| *b as f32).collect(), columns).iter().map(|v| v / 255.0).collect(),
        };
        Ok(Relief { columns, rows, values })
    }

    /// Highest slope between neighbouring pixels of an image that is stretched to a size, with a margin for the curve between them.
    pub fn slope(&self, size: DVec2) -> f64 {
        let across = self.values.chunks_exact(self.columns).flat_map(|row| row.windows(2)).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        let down = self.values.iter().zip(&self.values[self.columns..]).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        1.5 * (DVec2::new(across as f64, down as f64) * DVec2::new(self.columns as f64, self.rows as f64) / size).length()
    }

    /// Value at a place in the image, where `[0, 0]` is its northwest and `[1, 1]` its southeast corner.
    pub fn sample(&self, at: DVec2) -> f64 {
        let p = at * DVec2::new(self.columns as f64, self.rows as f64) - 0.5;
        let cell = p.floor();
        let (x, z) = (weights(p.x - cell.x), weights(p.y - cell.y));
        let index = |i: f64, n: usize| (i as isize).clamp(0, n as isize - 1) as usize;
        let columns: [usize; 4] = std::array::from_fn(|i| index(cell.x + i as f64 - 1.0, self.columns));
        let sum: f64 = (0..4)
            .map(|k| {
                let row = index(cell.y + k as f64 - 1.0, self.rows) * self.columns;
                z[k] * (0..4).map(|i| x[i] * self.values[row + columns[i]] as f64).sum::<f64>()
            })
            .sum();
        sum.clamp(0.0, 1.0)
    }
}

/// Weights of four neighbours in a Catmull-Rom spline, which passes through the pixels without a kink.
fn weights(t: f64) -> [f64; 4] {
    [((2.0 - t) * t - 1.0) * t / 2.0, ((3.0 * t - 5.0) * t * t + 2.0) / 2.0, ((4.0 - 3.0 * t) * t + 1.0) * t / 2.0, (t - 1.0) * t * t / 2.0]
}

/// Smooths the levels of an 8 bit image as far as every pixel still rounds to its original value, so that gentle slopes do not become stairs.
fn without_terraces(levels: Vec<f32>, columns: usize) -> Vec<f32> {
    let rows = levels.len() / columns;
    let mut smooth = levels.clone();
    for radius in [32, 16, 8, 4, 2, 1, 1, 1] {
        let turned = averaged(&smooth, columns, radius);
        let blurred = averaged(&turned, rows, radius);
        for ((s, b), level) in smooth.iter_mut().zip(blurred).zip(&levels) {
            *s = b.clamp((level - 0.5).max(0.0), (level + 0.5).min(255.0));
        }
    }
    smooth
}

/// Running mean along the rows, returned with rows and columns exchanged.
fn averaged(values: &[f32], columns: usize, radius: usize) -> Vec<f32> {
    let rows = values.len() / columns;
    let mut result = vec![0.0; values.len()];
    for (r, row) in values.chunks_exact(columns).enumerate() {
        let at = |i: isize| row[i.clamp(0, columns as isize - 1) as usize] as f64;
        let reach = radius as isize;
        let mut sum: f64 = (-reach..=reach).map(at).sum();
        for c in 0..columns {
            result[c * rows + r] = (sum / (2 * radius + 1) as f64) as f32;
            sum += at(c as isize + reach + 1) - at(c as isize - reach);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_pass_through_the_pixels() {
        let values: Vec<f32> = (0..30).map(|i| ((i * 7) % 11) as f32 / 10.0).collect();
        let relief = Relief { columns: 6, rows: 5, values: values.clone() };
        for (i, v) in values.iter().enumerate() {
            let at = DVec2::new((i % 6) as f64 + 0.5, (i / 6) as f64 + 0.5) / DVec2::new(6.0, 5.0);
            assert!((relief.sample(at) - *v as f64).abs() < 1e-6);
        }
    }

    #[test]
    fn coarse_levels_become_an_even_slope() {
        // A plane that rises by one level every 25 pixels.
        let (columns, rows) = (200, 60);
        let plane = |i: usize| 40.0 + (i % columns) as f32 / 25.0;
        let levels: Vec<f32> = (0..columns * rows).map(|i| plane(i).round()).collect();
        let smooth = without_terraces(levels.clone(), columns);
        let row = &smooth[30 * columns..31 * columns];
        for i in 40..160 {
            assert!((row[i] - plane(i)).abs() < 0.25, "{} instead of {}", row[i], plane(i));
            assert!((row[i + 1] - row[i]) < 0.12, "step of {} levels", row[i + 1] - row[i]);
        }
        assert!(smooth.iter().zip(&levels).all(|(s, l)| (s - l).abs() <= 0.5));
    }
}
