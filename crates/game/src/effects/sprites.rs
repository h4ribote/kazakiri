//! Soft sprites in world coordinates that move and fade by themselves, and the one mesh that draws all of them.

use crate::place::Origin;
use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::mesh::{Indices, MeshVertexAttribute, MeshVertexBufferLayoutRef, PrimitiveTopology, VertexFormat};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;
use kazakiri_sim::UnitId;
use kazakiri_sim::glam::DVec3;
use std::collections::VecDeque;

pub const SHADER: Handle<Shader> = uuid_handle!("1f7a4b08-7c1e-4a53-8d8e-5b7f0e6a9d42");

/// Coordinates within a sprite, as described in the shader.
const SHAPE: MeshVertexAttribute = MeshVertexAttribute::new("SpriteShape", 731_604_118, VertexFormat::Float32x4);

/// Color in linear light with its opacity. Glowing colors add light instead of covering what lies behind.
#[derive(Clone, Copy, Debug)]
pub struct Tint {
    pub color: Vec3,
    pub alpha: f32,
    pub glow: f32,
}

impl Tint {
    pub const fn new(r: f32, g: f32, b: f32, alpha: f32) -> Tint {
        Tint { color: Vec3::new(r, g, b), alpha, glow: 0.0 }
    }

    pub const fn glowing(r: f32, g: f32, b: f32, alpha: f32) -> Tint {
        Tint { color: Vec3::new(r, g, b), alpha, glow: 1.0 }
    }

    pub fn faded(self, k: f32) -> Tint {
        Tint { alpha: self.alpha * k, ..self }
    }

    fn mix(self, other: Tint, k: f32) -> Tint {
        Tint { color: self.color.lerp(other.color, k), alpha: self.alpha + (other.alpha - self.alpha) * k, glow: self.glow + (other.glow - self.glow) * k }
    }

    fn premultiplied(self, light: f32) -> [f32; 4] {
        let c = self.color * self.alpha * light;
        [c.x, c.y, c.z, self.alpha * (1.0 - self.glow)]
    }
}

/// Freely moving sprite.
#[derive(Clone, Debug)]
pub struct Puff {
    pub at: DVec3,
    pub velocity: DVec3,
    /// Share of the speed that is lost per second.
    pub drag: f64,
    /// Upward acceleration.
    pub lift: f64,
    /// Below zero the puff waits, invisible and at rest.
    pub age: f32,
    pub life: f32,
    /// Radius at the beginning and at the end.
    pub radius: [f32; 2],
    pub tint: [Tint; 2],
    /// Time of movement over which the sprite is drawn out.
    pub streak: f32,
    /// Lies on the water instead of facing the viewer.
    pub flat: bool,
    /// Unit whose weapon has made it.
    pub source: Option<UnitId>,
}

impl Default for Puff {
    fn default() -> Self {
        Puff { at: DVec3::ZERO, velocity: DVec3::ZERO, drag: 0.0, lift: 0.0, age: 0.0, life: 1.0, radius: [1.0; 2], tint: [Tint::new(1.0, 1.0, 1.0, 1.0); 2], streak: 0.0, flat: false, source: None }
    }
}

impl Puff {
    /// Moves on and tells whether the puff still exists.
    pub fn step(&mut self, dt: f64) -> bool {
        self.age += dt as f32;
        if self.age < 0.0 {
            return true;
        }
        self.velocity.y += self.lift * dt;
        self.velocity *= (-self.drag * dt).exp();
        self.at += self.velocity * dt;
        self.age < self.life
    }
}

/// Look of a trail over the age of its points.
#[derive(Clone, Copy, Debug)]
pub struct TrailStyle {
    /// Time between two points.
    pub interval: f64,
    pub life: f32,
    /// Radius of a new point and its growth per second, which slows down with age.
    pub radius: f32,
    pub growth: f32,
    pub tint: [Tint; 2],
    pub flat: bool,
}

/// Connected line of points behind something that moves.
#[derive(Clone, Debug)]
pub struct Trail {
    pub style: TrailStyle,
    /// Points with their time, the oldest first.
    points: VecDeque<(DVec3, f64)>,
    /// The source still feeds the trail; its end follows the source between two points.
    pub fed: bool,
}

impl Trail {
    pub fn new(style: TrailStyle) -> Trail {
        Trail { style, points: VecDeque::new(), fed: true }
    }

    /// Extends the trail to a place.
    pub fn feed(&mut self, at: DVec3, now: f64) {
        self.fed = true;
        // The newest point travels with the source until its interval is over.
        let settled = self.points.len() < 2 || self.points[self.points.len() - 1].1 - self.points[self.points.len() - 2].1 >= self.style.interval;
        if !settled {
            self.points.pop_back();
        }
        self.points.push_back((at, now));
    }

    /// Forgets old points and tells whether anything is left.
    pub fn trim(&mut self, now: f64) -> bool {
        while self.points.front().is_some_and(|p| now - p.1 > self.style.life as f64) {
            self.points.pop_front();
        }
        self.fed || self.points.len() > 1
    }

    fn radius(&self, age: f32) -> f32 {
        self.style.radius + self.style.growth * age / (1.0 + age * 0.12)
    }

    #[cfg(test)]
    pub fn ends(&self) -> Option<(DVec3, DVec3)> {
        Some((self.points.front()?.0, self.points.back()?.0))
    }
}

struct Quad {
    depth: f32,
    corners: [Vec3; 4],
    colors: [[f32; 4]; 4],
    shapes: [[f32; 4]; 4],
}

/// Collects the sprites of a frame, relative to the render origin.
pub struct Batch<'a> {
    origin: &'a Origin,
    pub eye: DVec3,
    /// Direction toward the sun, from which sprites are lit.
    sun: Vec3,
    /// Brightness relative to the day of what does not glow.
    pub light: f32,
    /// Size of a pixel relative to its distance.
    pub pixel: f32,
    /// Unit from whose inside the viewer looks. The smoke of its own weapons is thin, so that it does not hide what they hit.
    pub inside: Option<UnitId>,
    /// Velocity of the unit with which the viewer moves.
    pub carried: DVec3,
    quads: Vec<Quad>,
}

/// Sprites are drawn this much nearer to the eye, so that flat ones stay above the water at any distance.
const NEARER: f64 = 0.996;
/// Smallest radius of a sprite, and that of a tracer, in pixels.
const THINNEST: f32 = 0.75;
const TRACE: f32 = 1.7;
/// The same for the lamp of a runway.
const LAMP: f32 = 2.2;
/// Distance in metres from which the bright head of a tracer is not seen apart from its tail.
const HEADLESS: f32 = 1500.0;
/// Time in seconds for which the eye keeps the light of a tracer.
const EXPOSURE: f64 = 0.018;
/// Distances from the eye in radii of a sprite at which it is invisible, and from which it is fully visible.
const NEAREST: [f32; 2] = [0.7, 2.5];
/// Time in seconds that a sprite which rushes toward the viewer takes at least to fade.
const PASSING: f64 = 0.1;
/// Share of the opacity that is left of the own smoke for a viewer inside of the unit.
const OWN: f32 = 0.04;

impl<'a> Batch<'a> {
    pub fn new(origin: &'a Origin, eye: DVec3, sun: Vec3) -> Batch<'a> {
        Batch { origin, eye, sun, light: 1.0, pixel: 0.001, inside: None, carried: DVec3::ZERO, quads: vec![] }
    }

    /// Stretched sprite from `a` to `b` with radii and colors at both ends, which moves toward or away from the viewer at a speed. Without `joined` the ends are round.
    fn capsule(&mut self, [a, b]: [DVec3; 2], radius: [f32; 2], tint: [Tint; 2], speed: f64, flat: bool, joined: bool) {
        let near = |p: DVec3| self.eye + (p - self.eye) * NEARER;
        let (a, b) = (self.origin.local(near(a)), self.origin.local(near(b)));
        let eye = self.origin.local(self.eye);
        let middle = (a + b) / 2.0;
        let normal = if flat { Vec3::Y } else { (eye - middle).normalize_or(Vec3::Y) };
        // Direction of the line as the viewer sees it. A line that points at the viewer becomes a disc.
        let seen = (b - a) - normal * (b - a).dot(normal);
        let along = seen.try_normalize().unwrap_or_else(|| normal.any_orthonormal_vector());
        let side = normal.cross(along);
        let length = a.distance(b);
        let mut quad = Quad { depth: middle.distance(eye), corners: [Vec3::ZERO; 4], colors: [[0.0; 4]; 4], shapes: [[0.0; 4]; 4] };
        for (i, (end, across)) in [(0, -1.0), (0, 1.0), (1, 1.0), (1, -1.0)].into_iter().enumerate() {
            let (sign, place) = [(-1.0, a), (1.0, b)][end];
            // Sprites thinner than a pixel become fainter instead, so that they do not flicker.
            let r = radius[end].max(place.distance(eye) * self.pixel * THINNEST).max(0.001);
            // The quad extends by one radius beyond both ends.
            let offset = side * across * r + along * sign * r;
            quad.corners[i] = place + offset;
            // Smoke is brighter on the side of the sun; glowing parts are not lit.
            let light = 1.0 + (1.0 - tint[end].glow) * (self.light * (1.0 + 0.22 * (offset / r).dot(self.sun)) - 1.0);
            // What faces the viewer fades before it could fill the picture, and what is fast begins farther away, so that it never vanishes at once.
            let (gone, full) = (NEAREST[0] * r, (NEAREST[1] * r).max((speed * PASSING) as f32));
            let clear = if flat { 1.0 } else { ((place.distance(eye) - gone) / (full - gone)).clamp(0.0, 1.0) };
            quad.colors[i] = tint[end].faded(radius[end] / r * clear).premultiplied(light);
            let far = length / r + 1.0;
            quad.shapes[i] = match (joined, end) {
                (true, 0) => [across, 0.0, -1.0, far],
                (true, _) => [across, 0.0, far, -1.0],
                (false, _) => [across, sign, 1.0, 1.0],
            };
        }
        self.quads.push(quad);
    }

    pub fn puff(&mut self, p: &Puff) {
        if p.age < 0.0 {
            return;
        }
        let k = p.age / p.life;
        // Smoke swells quickly at first.
        let radius = p.radius[0] + (p.radius[1] - p.radius[0]) * k.sqrt();
        let own = p.source.is_some() && p.source == self.inside;
        let tint = p.tint[0].mix(p.tint[1], k).faded(if own { OWN } else { 1.0 });
        let tail = p.at - p.velocity * p.streak as f64;
        self.capsule([tail, p.at], [radius; 2], [tint; 2], p.velocity.distance(self.carried), p.flat, false);
    }

    /// Glowing round with a bright head and a tail that fades, which has burned for a time. The eye sees the light of a tracer and not its size, so that it hardly becomes fainter with the distance. It is too thin to fill the picture, however fast it passes.
    pub fn tracer(&mut self, at: DVec3, velocity: DVec3, burned: f64, size: f32, [glow, hot]: [Tint; 2]) {
        let real = 0.045 * size;
        let far = at.distance(self.eye) as f32;
        let radius = real.max(far * self.pixel * TRACE);
        let strength = (real / radius).powf(0.15).max(0.7);
        let tail = at - velocity * EXPOSURE.min(burned);
        self.capsule([tail, at], [radius * 0.8, radius], [glow.faded(0.15), glow.faded(strength)], 0.0, false, false);
        if far < HEADLESS {
            self.capsule([at - (at - tail) * 0.3, at], [radius * 0.65; 2], [hot.faded(0.0), hot.faded(strength)], 0.0, false, false);
        }
    }

    /// Round sprite at rest.
    pub fn dot(&mut self, at: DVec3, radius: f32, tint: Tint) {
        self.capsule([at, at], [radius; 2], [tint; 2], self.carried.length(), false, false);
    }

    /// Lamp that shines in the dark. It is never smaller than some pixels, and haze dims it over the given distance.
    pub fn lamp(&mut self, at: DVec3, tint: Tint, visibility: f64) {
        let far = at.distance(self.eye);
        let radius = (far as f32 * self.pixel * LAMP).max(0.35);
        self.capsule([at, at], [radius; 2], [tint.faded((-1.5 * far / visibility).exp() as f32); 2], 0.0, false, false);
    }

    pub fn trail(&mut self, t: &Trail, now: f64) {
        let look = |time: f64| {
            let age = (now - time) as f32;
            let k = (age / t.style.life).clamp(0.0, 1.0);
            (t.radius(age), t.style.tint[0].mix(t.style.tint[1], k).faded(1.0 - k))
        };
        for (a, b) in t.points.iter().zip(t.points.iter().skip(1)) {
            let ((ra, ta), (rb, tb)) = (look(a.1), look(b.1));
            self.capsule([a.0, b.0], [ra, rb], [ta, tb], self.carried.length(), t.style.flat, true);
        }
    }

    /// Mesh with the farthest sprites first. It always contains something, which keeps the renderer prepared.
    pub fn mesh(mut self) -> Mesh {
        if self.quads.is_empty() {
            self.dot(self.eye + DVec3::Y, 0.01, Tint::new(0.0, 0.0, 0.0, 0.0));
        }
        self.quads.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        let positions: Vec<Vec3> = self.quads.iter().flat_map(|q| q.corners).collect();
        let colors: Vec<[f32; 4]> = self.quads.iter().flat_map(|q| q.colors).collect();
        let shapes: Vec<[f32; 4]> = self.quads.iter().flat_map(|q| q.shapes).collect();
        let indices = (0..self.quads.len() as u32).flat_map(|i| [0, 1, 2, 0, 2, 3].map(|k| i * 4 + k)).collect();
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
            .with_inserted_attribute(SHAPE, shapes)
            .with_inserted_indices(Indices::U32(indices))
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct SpriteMaterial {}

impl Material for SpriteMaterial {
    fn vertex_shader() -> ShaderRef {
        ShaderRef::Handle(SHADER)
    }

    fn fragment_shader() -> ShaderRef {
        ShaderRef::Handle(SHADER)
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    /// Smoke is drawn before the glass of cockpits, through which it is seen.
    fn depth_bias(&self) -> f32 {
        -1e6
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(_: &MaterialPipeline, descriptor: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef, _: MaterialPipelineKey<Self>) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.vertex.buffers = vec![layout.0.get_layout(&[Mesh::ATTRIBUTE_POSITION.at_shader_location(0), Mesh::ATTRIBUTE_COLOR.at_shader_location(1), SHAPE.at_shader_location(2)])?];
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLE: TrailStyle = TrailStyle { interval: 0.1, life: 2.0, radius: 1.0, growth: 1.0, tint: [Tint::new(1.0, 1.0, 1.0, 1.0); 2], flat: false };

    fn flown(dt: f64) -> Trail {
        let mut trail = Trail::new(STYLE);
        for i in 0..=(1.5 / dt).round() as usize {
            trail.feed(DVec3::X * 300.0 * i as f64 * dt, i as f64 * dt);
        }
        trail
    }

    #[test]
    fn trails_reach_from_the_start_to_the_source() {
        for dt in [1.0 / 120.0, 1.0 / 60.0, 1.0 / 20.0] {
            let trail = flown(dt);
            let (first, last) = trail.ends().unwrap();
            assert!(first.x == 0.0 && (last.x - 450.0).abs() < 1e-6);
            assert!((10..=17).contains(&trail.points.len()), "{} points at {dt}", trail.points.len());
        }
    }

    #[test]
    fn trails_disappear_with_age() {
        let mut trail = flown(0.05);
        assert!(trail.trim(3.0) && trail.ends().unwrap().0.x > 250.0);
        trail.fed = false;
        assert!(!trail.trim(4.0));
    }

    #[test]
    fn sprites_hold_still_when_the_origin_moves() {
        let eye = DVec3::new(5000.0, 300.0, -9000.0);
        let trail = flown(0.05);
        let seen = |origin: DVec3| {
            let origin = Origin(origin);
            let mut batch = Batch::new(&origin, eye, Vec3::Y);
            batch.trail(&trail, 1.5);
            batch.quads.iter().flat_map(|q| q.corners).map(|c| c.as_dvec3() + origin.0).collect::<Vec<_>>()
        };
        let (a, b) = (seen(DVec3::ZERO), seen(DVec3::new(5120.0, 0.0, -9216.0)));
        assert!(!a.is_empty() && a.iter().zip(&b).all(|(a, b)| a.distance(*b) < 0.02));
    }

    /// Highest opacity of what a batch has drawn.
    fn opacity(batch: &Batch) -> f32 {
        batch.quads.iter().flat_map(|q| q.colors).map(|c| c[3]).fold(0.0, f32::max)
    }

    #[test]
    fn sprites_fade_before_they_fill_the_picture() {
        let origin = Origin::default();
        let seen = |distance: f64| {
            let mut batch = Batch::new(&origin, DVec3::ZERO, Vec3::Y);
            batch.dot(DVec3::NEG_Z * distance, 2.0, STYLE.tint[0]);
            opacity(&batch)
        };
        assert_eq!([seen(1.0), seen(6.0), seen(500.0)], [0.0, 1.0, 1.0]);
        assert!((0.2..0.8).contains(&seen(3.2)), "{}", seen(3.2));
    }

    #[test]
    fn fast_sprites_fade_over_several_frames() {
        let origin = Origin::default();
        // Opacities of a puff that comes toward a viewer who flies past it, frame by frame.
        let seen = |carried: f64| -> Vec<f32> {
            let distances = (0..).map(|i| 60.0 - i as f64 * carried / 60.0).take_while(|d| *d > 0.0);
            distances
                .map(|distance| {
                    let mut batch = Batch { carried: DVec3::NEG_Z * carried, ..Batch::new(&origin, DVec3::ZERO, Vec3::Y) };
                    batch.puff(&Puff { at: DVec3::NEG_Z * distance, radius: [0.6; 2], ..default() });
                    opacity(&batch)
                })
                .collect()
        };
        for carried in [60.0, 220.0, 400.0] {
            let fading = seen(carried);
            assert!(fading[0] == 1.0 && *fading.last().unwrap() < 0.2, "{fading:?}");
            assert!(fading.windows(2).all(|w| (w[0] - w[1]).abs() < 0.25), "{fading:?} at {carried} m/s");
        }
        // Smoke that travels with the viewer is as clear as before.
        let still = |carried: f64| {
            let mut batch = Batch { carried: DVec3::X * carried, ..Batch::new(&origin, DVec3::ZERO, Vec3::Y) };
            batch.puff(&Puff { at: DVec3::NEG_Z * 2.0, velocity: DVec3::X * carried, radius: [0.6; 2], ..default() });
            opacity(&batch)
        };
        assert_eq!([still(0.0), still(220.0)], [1.0; 2]);
    }

    #[test]
    fn own_smoke_is_thin_from_inside() {
        let origin = Origin::default();
        let seen = |inside: Option<UnitId>, puff: Puff| {
            let mut batch = Batch { inside, ..Batch::new(&origin, DVec3::ZERO, Vec3::Y) };
            batch.puff(&Puff { at: DVec3::NEG_Z * 20.0, ..puff });
            opacity(&batch)
        };
        let (own, other) = (Some(UnitId(3)), Some(UnitId(4)));
        let smoke = |source| Puff { source, ..Puff::default() };
        assert!(seen(own, smoke(own)) < 0.2);
        assert_eq!([seen(own, smoke(other)), seen(own, smoke(None)), seen(None, smoke(None)), seen(None, smoke(own))], [1.0; 4]);
    }

    #[test]
    fn tracers_stay_visible_far_away() {
        let origin = Origin::default();
        // Opacity and width in pixels of a tracer that crosses at a distance.
        let seen = |distance: f64, size: f32| {
            let mut batch = Batch::new(&origin, DVec3::ZERO, Vec3::Y);
            batch.tracer(DVec3::NEG_Z * distance, DVec3::X * 900.0, 1.0, size, [STYLE.tint[0]; 2]);
            let [_, _, right, left] = batch.quads[0].corners;
            (opacity(&batch), right.distance(left) / (distance as f32 * batch.pixel))
        };
        for (distance, size) in [(300.0, 1.0), (3000.0, 1.0), (3000.0, 1.75)] {
            let (opacity, width) = seen(distance, size);
            assert!(opacity > 0.6 && (3.0..4.0).contains(&width), "{opacity:.2} and {width:.1} pixels at {distance} m");
        }
        // Close to the viewer it has its real width.
        assert!(seen(20.0, 1.0).1 * 20.0 * 0.001 < 0.1);
    }

    #[test]
    fn far_sprites_are_drawn_first() {
        let origin = Origin::default();
        let mut batch = Batch::new(&origin, DVec3::ZERO, Vec3::Y);
        for distance in [30.0, 500.0, 90.0] {
            batch.dot(DVec3::NEG_Z * distance, 1.0, STYLE.tint[0]);
        }
        let mesh = batch.mesh();
        let depths: Vec<f32> = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap().iter().step_by(4).map(|p| -p[2]).collect();
        assert!(depths.windows(2).all(|w| w[0] > w[1]), "{depths:?}");
    }
}
