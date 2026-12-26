//! Drawing on surfaces inside of the cockpit. Every frame starts empty, and everything, texts included, ends up in one mesh of lines and areas, which stays sharp at every distance and angle.

mod letters;

use crate::canvas::{Draw, Redraw};
use crate::place::{Origin, Screen};
use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, MeshVertexAttribute, MeshVertexBufferLayoutRef, PrimitiveTopology, VertexFormat};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;
use kazakiri_sim::glam::{DQuat, DVec3};
use std::f32::consts::TAU;

pub use letters::width;

const SHADER: Handle<Shader> = uuid_handle!("0f1e3f0e-50c5-4a21-8f0f-6d8f2f3f9a11");
const ALONG: MeshVertexAttribute = MeshVertexAttribute::new("Ink_Along", 0x6b61_0001, VertexFormat::Float32x3);
const EDGE: MeshVertexAttribute = MeshVertexAttribute::new("Ink_Edge", 0x6b61_0002, VertexFormat::Float32x3);

/// Distance in metres between the face of an instrument and the drawing on it, which keeps the drawing in front of the model.
const LIFT: f32 = 0.0012;
/// Color of the dark rim that keeps lines readable before a bright sky.
const RIM: [f32; 4] = [0.0, 0.02, 0.012, 0.5];

/// Flat surface in body axes. Places on it count in metres from its middle, to the right and up.
#[derive(Clone, Copy, Debug)]
pub struct Surface {
    pub at: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    /// Half of the width and height. Both are the radius of a round surface.
    pub half: Vec2,
    pub round: bool,
}

impl Surface {
    pub fn point(&self, p: Vec2) -> Vec3 {
        self.at + self.right * p.x + self.up * p.y + self.normal() * LIFT
    }

    fn normal(&self) -> Vec3 {
        self.right.cross(self.up)
    }

    /// Where a line of sight from an eye passes through the plane of the surface, or nothing if it does not meet the front side.
    pub fn seen(&self, eye: Vec3, direction: Vec3) -> Option<Vec2> {
        let along = self.normal().dot(direction.normalize_or_zero());
        let p = eye + direction.normalize_or_zero() * (self.normal().dot(self.at - eye) / along) - self.at;
        (along < -0.05).then(|| Vec2::new(p.dot(self.right), p.dot(self.up)))
    }

    /// Whether a place lies on the surface and at least a distance away from its edge.
    pub fn holds(&self, p: Vec2, margin: f32) -> bool {
        if self.round { p.length() <= self.half.x - margin } else { p.abs().cmple(self.half - margin).all() }
    }

    /// Part of a line that lies on the surface.
    fn cut(&self, a: Vec2, b: Vec2) -> Option<(Vec2, Vec2)> {
        let d = b - a;
        let (mut from, mut to) = (0.0f32, 1.0f32);
        if self.round {
            let (p, q) = (a.dot(d) / d.length_squared(), (a.length_squared() - self.half.x * self.half.x) / d.length_squared());
            let root = (p * p - q).sqrt();
            // Lines that miss the circle, or have no length, give no number here.
            if root.is_nan() || !p.is_finite() {
                return None;
            }
            (from, to) = (from.max(-p - root), to.min(-p + root));
        } else {
            for (start, way, limit) in [(a.x, d.x, self.half.x), (a.y, d.y, self.half.y)] {
                if way.abs() < 1e-9 {
                    if start.abs() > limit {
                        return None;
                    }
                    continue;
                }
                let (s, t) = ((-limit - start) / way, (limit - start) / way);
                (from, to) = (from.max(s.min(t)), to.min(s.max(t)));
            }
        }
        (from < to).then(|| (a + d * from, a + d * to))
    }

    /// Outline of the whole surface.
    pub fn outline(&self) -> Vec<Vec2> {
        let h = self.half;
        if self.round { circle(h.x) } else { vec![-h, Vec2::new(h.x, -h.y), h, Vec2::new(-h.x, h.y)] }
    }
}

/// Direction on a surface for an angle that counts clockwise from the top.
pub fn turned(angle: f32) -> Vec2 {
    Vec2::new(angle.sin(), angle.cos())
}

/// Corners of a circle around the origin.
pub fn circle(radius: f32) -> Vec<Vec2> {
    (0..40).map(|i| turned(i as f32 / 40.0 * TAU) * radius).collect()
}

/// How a line or a text is drawn: its width in metres and its color.
#[derive(Clone, Copy)]
pub struct Pen {
    pub width: f32,
    pub color: Color,
    /// Pixels of dark rim around lines before a bright background.
    pub rim: f32,
}

impl Pen {
    pub fn new(width: f32, color: Color) -> Pen {
        Pen { width, color, rim: 0.0 }
    }
}

/// Everything that is drawn in the cockpit during one frame.
#[derive(Resource, Default)]
pub struct Ink {
    /// Position and attitude of the aircraft that carries the surfaces.
    pub pose: (DVec3, DQuat),
    points: Vec<Vec3>,
    colors: Vec<[f32; 4]>,
    along: Vec<Vec3>,
    edges: Vec<[f32; 3]>,
    indices: Vec<u32>,
    /// Every text of the frame with its color.
    #[cfg(test)]
    pub texts: Vec<(String, Color)>,
}

impl Ink {
    fn stroke(&mut self, a: Vec3, b: Vec3, width: f32, rim: f32, color: [f32; 4]) {
        let first = self.points.len() as u32;
        let along = (b - a).normalize_or(Vec3::X);
        for (p, side) in [(a, -1.0), (a, 1.0), (b, -1.0), (b, 1.0)] {
            self.points.push(p);
            self.colors.push(color);
            self.along.push(along);
            self.edges.push([side, width, rim]);
        }
        self.indices.extend([0, 1, 2, 1, 3, 2].map(|i| first + i));
    }

    /// Line between two points in body axes, which nothing cuts off.
    fn free_line(&mut self, a: Vec3, b: Vec3, pen: Pen) {
        let color = pen.color.to_linear().to_f32_array();
        if pen.rim > 0.0 {
            self.stroke(a, b, pen.width, pen.rim, [RIM[0], RIM[1], RIM[2], RIM[3] * color[3]]);
        }
        self.stroke(a, b, pen.width, 0.0, color);
    }

    pub fn line(&mut self, on: &Surface, a: Vec2, b: Vec2, pen: Pen) {
        if let Some((a, b)) = on.cut(a, b) {
            // Corners of a path close when the ends reach a little beyond them.
            let reach = (b - a).normalize_or_zero() * pen.width * 0.35;
            self.free_line(on.point(a - reach), on.point(b + reach), pen);
        }
    }

    pub fn path(&mut self, on: &Surface, points: &[Vec2], pen: Pen) {
        points.windows(2).for_each(|w| self.line(on, w[0], w[1], pen));
    }

    /// Path that returns to its beginning.
    pub fn ring(&mut self, on: &Surface, points: &[Vec2], pen: Pen) {
        (0..points.len()).for_each(|i| self.line(on, points[i], points[(i + 1) % points.len()], pen));
    }

    /// Part of a circle between two angles, which count clockwise from the top.
    pub fn arc(&mut self, on: &Surface, middle: Vec2, radius: f32, from: f32, to: f32, pen: Pen) {
        let steps = ((to - from).abs() * 6.4).ceil().max(1.0) as usize;
        let points: Vec<Vec2> = (0..=steps).map(|i| middle + turned(from + (to - from) * i as f32 / steps as f32) * radius).collect();
        self.path(on, &points, pen);
    }

    /// Filled shape with convex outline. Its corners have to lie on the surface.
    pub fn area(&mut self, on: &Surface, corners: &[Vec2], color: Color) {
        if corners.len() < 3 {
            return;
        }
        let (first, color) = (self.points.len() as u32, color.to_linear().to_f32_array());
        for p in corners {
            self.points.push(on.point(*p));
            self.colors.push(color);
            self.along.push(Vec3::ZERO);
            self.edges.push([0.0; 3]);
        }
        (1..corners.len() as u32 - 1).for_each(|k| self.indices.extend([first, first + k, first + k + 1]));
    }

    /// Text with the middle of its lower edge, or one end of it, at a place: `align` is -1 for text that begins there, 0 for its middle, and 1 for text that ends there.
    pub fn text(&mut self, on: &Surface, at: Vec2, align: f32, height: f32, pen: Pen, text: &str) {
        #[cfg(test)]
        self.texts.push((text.to_string(), pen.color));
        let mut corner = at - Vec2::X * width(text) * height * (align + 1.0) / 2.0;
        for c in text.chars() {
            for stroke in letters::glyph(c) {
                let points: Vec<Vec2> = stroke.iter().map(|p| corner + Vec2::from(*p) * height).collect();
                self.path(on, &points, pen);
            }
            corner.x += letters::STEP * height;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Mesh of everything. It always contains something, which keeps the renderer prepared.
    fn mesh(&mut self) -> Mesh {
        if self.points.is_empty() {
            self.stroke(Vec3::ZERO, Vec3::X, 0.0, 0.0, [0.0; 4]);
        }
        let take = std::mem::take(self);
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, take.points)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, take.colors)
            .with_inserted_attribute(ALONG, take.along)
            .with_inserted_attribute(EDGE, take.edges)
            .with_inserted_indices(Indices::U32(take.indices))
    }
}

/// Draws the shapes with their own colors, hidden by whatever lies in front of them.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct Paint {}

impl Material for Paint {
    fn vertex_shader() -> ShaderRef {
        ShaderRef::Handle(SHADER)
    }

    fn fragment_shader() -> ShaderRef {
        ShaderRef::Handle(SHADER)
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    /// Large enough to be drawn after every pane of glass, and before the canvas.
    fn depth_bias(&self) -> f32 {
        1e8
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(_: &MaterialPipeline, descriptor: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef, _: MaterialPipelineKey<Self>) -> Result<(), SpecializedMeshPipelineError> {
        let attributes = [Mesh::ATTRIBUTE_POSITION.at_shader_location(0), Mesh::ATTRIBUTE_COLOR.at_shader_location(1), ALONG.at_shader_location(2), EDGE.at_shader_location(3)];
        descriptor.vertex.buffers = vec![layout.0.get_layout(&attributes)?];
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// Mesh of the ink.
#[derive(Component)]
pub struct Sheet;

pub struct InkPlugin;

impl Plugin for InkPlugin {
    fn build(&self, app: &mut App) {
        app.world_mut().resource_mut::<Assets<Shader>>().insert(SHADER.id(), Shader::from_wesl(include_str!("../assets/ink.wesl"), "kazakiri/ink.wesl")).unwrap();
        app.add_plugins(MaterialPlugin::<Paint>::default()).init_resource::<Ink>().add_systems(OnEnter(Screen::Mission), spread).add_systems(Update, print.after(Draw).in_set(Redraw));
    }
}

fn spread(mut commands: Commands, mut ink: ResMut<Ink>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<Paint>>) {
    let mesh = Mesh3d(meshes.add(ink.mesh()));
    commands.spawn((Sheet, mesh, MeshMaterial3d(materials.add(Paint {})), Transform::default(), NoFrustumCulling, NotShadowCaster, NotShadowReceiver, DespawnOnExit(Screen::Mission)));
}

/// Hands the drawing to the renderer, which leaves the ink empty for the next frame.
pub fn print(mut ink: ResMut<Ink>, origin: Res<Origin>, mut meshes: ResMut<Assets<Mesh>>, sheet: Single<(&Mesh3d, &mut Transform), With<Sheet>>, mut blank: Local<bool>) {
    let empty = ink.is_empty();
    // An empty sheet stays as it is.
    if empty && *blank {
        return;
    }
    *blank = empty;
    let (mesh, mut transform) = sheet.into_inner();
    let (position, attitude) = ink.pose;
    *transform = Transform { translation: origin.local(position), rotation: attitude.as_quat(), scale: Vec3::ONE };
    let _ = meshes.insert(mesh.0.id(), ink.mesh());
}

#[cfg(test)]
pub mod tests {
    use super::*;

    impl Ink {
        /// Places of all points on a surface, without the lift.
        pub fn places(&self, on: &Surface) -> Vec<Vec2> {
            self.points.iter().map(|p| *p - on.at).filter(|p| (p.dot(on.normal()) - LIFT).abs() < 1e-5).map(|p| Vec2::new(p.dot(on.right), p.dot(on.up))).collect()
        }

        /// Points with the colors of their lines, in body axes.
        pub fn colored(&self, color: Color) -> Vec<Vec3> {
            let wanted = color.to_linear().to_f32_array();
            self.points.iter().zip(&self.colors).filter(|(_, c)| **c == wanted).map(|(p, _)| *p).collect()
        }
    }

    pub fn surface(round: bool) -> Surface {
        Surface { at: Vec3::new(0.0, 0.0, -0.8), right: Vec3::X, up: Vec3::Y, half: Vec2::splat(0.1), round }
    }

    #[test]
    fn lines_end_at_the_edge_of_their_surface() {
        for round in [false, true] {
            let on = surface(round);
            let mut ink = Ink::default();
            for i in 0..60 {
                let d = turned(i as f32 * 0.7) * 0.3;
                ink.line(&on, d + Vec2::new(0.02, -0.03), -d, Pen::new(0.001, Color::WHITE));
            }
            ink.text(&on, Vec2::new(0.09, 0.05), -1.0, 0.03, Pen::new(0.001, Color::WHITE), "8888");
            let places = ink.places(&on);
            assert!(places.len() > 200 && places.iter().all(|p| on.holds(*p, -0.0005)), "round: {round}");
            assert!(places.iter().any(|p| p.length() > 0.095), "lines reach the edge");
            let before = ink.points.len();
            ink.line(&on, Vec2::new(0.2, -0.3), Vec2::new(0.2, 0.3), Pen::new(0.001, Color::WHITE));
            assert_eq!(ink.points.len(), before, "a line beside the surface vanishes");
        }
    }

    #[test]
    fn symbols_lie_on_the_line_of_sight_from_every_eye() {
        // Tilted glass, whose upper edge is nearer to the eye.
        let up = Vec3::new(0.0, 0.95, 0.31).normalize();
        let on = Surface { at: Vec3::new(0.0, 0.0, -0.8), right: Vec3::X, up, half: Vec2::splat(0.15), round: false };
        for (eye, direction) in [(Vec3::ZERO, Vec3::new(0.05, -0.04, -1.0)), (Vec3::new(0.06, 0.02, 0.05), Vec3::new(-0.02, 0.1, -1.0))] {
            let p = on.seen(eye, direction).unwrap();
            let there = on.at + on.right * p.x + on.up * p.y;
            assert!((there - eye).angle_between(direction) < 1e-4, "{eye}");
        }
        assert_eq!(on.seen(Vec3::ZERO, Vec3::Z), None, "nothing behind the head is seen on the glass");
    }

    #[test]
    fn texts_take_the_room_that_their_width_says() {
        let on = surface(false);
        for (align, from) in [(-1.0, 0.0), (0.0, -0.5), (1.0, -1.0)] {
            let mut ink = Ink::default();
            ink.text(&on, Vec2::ZERO, align, 0.02, Pen::new(0.0, Color::WHITE), "HOH");
            let xs: Vec<f32> = ink.places(&on).iter().map(|p| p.x).collect();
            let (low, high) = (xs.iter().copied().fold(f32::MAX, f32::min), xs.iter().copied().fold(f32::MIN, f32::max));
            let wide = width("HOH") * 0.02;
            assert!((low - from * wide).abs() < 1e-5 && (high - low - wide).abs() < 1e-5, "{low} to {high} at {align}");
        }
    }
}
