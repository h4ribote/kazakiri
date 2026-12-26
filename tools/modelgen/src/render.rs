//! Software renderer for headless previews, with one shadowed sun and translucent glass.

use crate::mesh::{Tri, bounds};
use glam::{Mat4, Vec2, Vec3, Vec4};

const SS: usize = 3;
const SHADOW: usize = 3072;

pub enum Camera {
    /// Looks from a direction and frames the whole model; far cameras approximate an orthographic view.
    Fit { dir: Vec3, up: Vec3, far: bool },
    /// Stands at a point; the vertical field of view is in degrees.
    At { eye: Vec3, at: Vec3, fov: f32 },
}

struct Shadow {
    m: Mat4,
    depth: Vec<f32>,
    texel: f32,
}

fn sun() -> Vec3 {
    Vec3::new(-0.5, 0.85, -0.42).normalize()
}

fn shadow(tris: &[Tri]) -> Shadow {
    let (lo, hi) = bounds(tris.iter());
    let (c, r) = ((lo + hi) / 2.0, (hi - lo).length() / 2.0);
    let view = Mat4::look_at_rh(c + sun() * r * 2.0, c, Vec3::Y);
    let scale = SHADOW as f32 / (2.0 * r);
    let m = Mat4::from_translation(Vec3::new(SHADOW as f32 / 2.0, SHADOW as f32 / 2.0, 0.0)) * Mat4::from_scale(Vec3::new(scale, scale, 1.0)) * view;
    let mut depth = vec![f32::MIN; SHADOW * SHADOW];
    for t in tris.iter().filter(|t| t.c.a >= 1.0) {
        let p = t.p.map(|v| m.transform_point3(v));
        raster(p.map(|v| v.truncate()), SHADOW, SHADOW, |i, b| {
            let z = b[0] * p[0].z + b[1] * p[1].z + b[2] * p[2].z;
            depth[i] = depth[i].max(z);
        });
    }
    Shadow { m, depth, texel: 1.0 / scale }
}

impl Shadow {
    fn lit(&self, p: Vec3, n: Vec3) -> f32 {
        let q = self.m.transform_point3(p + n * self.texel * 2.0);
        let mut sum = 0.0;
        for (dx, dy) in [(0.0, 0.0), (1.0, 0.4), (-0.4, 1.0), (-1.0, -0.4), (0.4, -1.0)] {
            let (x, y) = ((q.x + dx) as usize, (q.y + dy) as usize);
            let d = if x < SHADOW && y < SHADOW { self.depth[y * SHADOW + x] } else { f32::MIN };
            sum += if q.z + self.texel * 1.5 >= d { 0.2 } else { 0.0 };
        }
        sum
    }
}

/// Visits pixels of a triangle of either winding with their barycentric weights.
fn raster(p: [Vec2; 3], w: usize, h: usize, mut f: impl FnMut(usize, [f32; 3])) {
    let area = (p[1] - p[0]).perp_dot(p[2] - p[0]);
    if area.abs() < 1e-9 {
        return;
    }
    let (lo, hi) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
    if hi.x < 0.0 || hi.y < 0.0 || lo.x >= w as f32 || lo.y >= h as f32 {
        return;
    }
    for y in lo.y.max(0.0) as usize..=(hi.y as usize).min(h - 1) {
        for x in lo.x.max(0.0) as usize..=(hi.x as usize).min(w - 1) {
            let q = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let b = [(p[2] - p[1]).perp_dot(q - p[1]) / area, (p[0] - p[2]).perp_dot(q - p[2]) / area, (p[1] - p[0]).perp_dot(q - p[0]) / area];
            if b[0] >= 0.0 && b[1] >= 0.0 && b[2] >= 0.0 {
                f(y * w + x, b);
            }
        }
    }
}

/// Renders to RGB8 of the given size. Back faces are culled, so inverted geometry shows up as holes.
pub fn render(tris: &[Tri], camera: &Camera, out_w: usize, out_h: usize) -> image::RgbImage {
    let shadow = shadow(tris);
    let (w, h) = (out_w * SS, out_h * SS);
    let aspect = w as f32 / h as f32;
    let (lo, hi) = bounds(tris.iter());
    let (c, r) = ((lo + hi) / 2.0, (hi - lo).length());
    let (eye, vp, fit) = match camera {
        Camera::Fit { dir, up, far } => {
            let d = r * if *far { 40.0 } else { 2.2 };
            let eye = c + dir.normalize() * d;
            (eye, Mat4::perspective_infinite_rh(2.0 * (0.6 * r / d).atan(), aspect, r * 0.05) * Mat4::look_at_rh(eye, c, *up), true)
        }
        Camera::At { eye, at, fov } => (*eye, Mat4::perspective_infinite_rh(fov.to_radians(), aspect, 0.03) * Mat4::look_at_rh(*eye, *at, Vec3::Y), false),
    };
    let clip = |v: Vec3| vp * v.extend(1.0);
    let (mut mid, mut zoom) = (Vec2::ZERO, 1.0);
    if fit {
        let ndc = || tris.iter().flat_map(|t| t.p).map(clip).map(|q| q.truncate().truncate() / q.w);
        let (a, b) = (ndc().fold(Vec2::MAX, Vec2::min), ndc().fold(Vec2::MIN, Vec2::max));
        mid = (a + b) / 2.0;
        zoom = 1.88 / (b - a).max_element();
    }
    let near = if fit { r * 0.05 } else { 0.03 };
    let mut inv_depth = vec![0.0f32; w * h];
    let mut buf: Vec<[f32; 3]> = (0..w * h)
        .map(|i| {
            let k = (i / w) as f32 / h as f32;
            [0.34 + 0.22 * k, 0.44 + 0.18 * k, 0.55 + 0.12 * k]
        })
        .collect();
    let distance = |t: &Tri| ((t.p[0] + t.p[1] + t.p[2]) / 3.0 - eye).length_squared();
    let mut glass: Vec<&Tri> = tris.iter().filter(|t| t.c.a < 1.0).collect();
    glass.sort_by(|a, b| distance(b).total_cmp(&distance(a)));
    for t in tris.iter().filter(|t| t.c.a >= 1.0).chain(glass) {
        if t.cross().dot(eye - t.p[0]) <= 0.0 {
            continue;
        }
        let corners: Vec<(Vec4, Vec3, Vec3)> = (0..3).map(|i| (clip(t.p[i]), t.p[i], t.n[i])).collect();
        let mut poly = vec![];
        for i in 0..3 {
            let (a, b) = (corners[i], corners[(i + 1) % 3]);
            if a.0.w >= near {
                poly.push(a);
            }
            if (a.0.w >= near) != (b.0.w >= near) {
                let k = (near - a.0.w) / (b.0.w - a.0.w);
                poly.push((a.0.lerp(b.0, k), a.1.lerp(b.1, k), a.2.lerp(b.2, k)));
            }
        }
        for i in 1..poly.len().max(2) - 1 {
            let v = [poly[0], poly[i], poly[i + 1]];
            let screen = v.map(|q| {
                let n = (q.0.truncate().truncate() / q.0.w - mid) * zoom;
                Vec2::new((n.x * 0.5 + 0.5) * w as f32, (0.5 - n.y * 0.5) * h as f32)
            });
            let iw = v.map(|q| 1.0 / q.0.w);
            raster(screen, w, h, |px, b| {
                let k = [b[0] * iw[0], b[1] * iw[1], b[2] * iw[2]];
                let sum = k[0] + k[1] + k[2];
                if sum <= inv_depth[px] {
                    return;
                }
                let at = (v[0].1 * k[0] + v[1].1 * k[1] + v[2].1 * k[2]) / sum;
                let n = ((v[0].2 * k[0] + v[1].2 * k[1] + v[2].2 * k[2]) / sum).normalize();
                let direct = n.dot(sun()).max(0.0);
                let light = 0.26 + 0.2 * (n.y * 0.5 + 0.5) + if direct > 0.0 { 0.78 * direct * shadow.lit(at, n) } else { 0.0 };
                let a = t.c.a;
                (0..3).for_each(|i| buf[px][i] = buf[px][i] * (1.0 - a) + t.c.rgb[i] * light * a);
                if a >= 1.0 {
                    inv_depth[px] = sum;
                }
            });
        }
    }
    image::RgbImage::from_fn(out_w as u32, out_h as u32, |x, y| {
        let mut sum = [0.0f32; 3];
        for sy in 0..SS {
            for sx in 0..SS {
                let c = buf[(y as usize * SS + sy) * w + x as usize * SS + sx];
                (0..3).for_each(|i| sum[i] += c[i].min(1.0));
            }
        }
        image::Rgb(sum.map(|v| ((v / (SS * SS) as f32).powf(1.0 / 2.2) * 255.0) as u8))
    })
}
