//! Drawing surface of the displays. Every frame starts empty; lines and areas end up in three meshes around the picture of the large map, and texts in reused nodes of the interface.
//!
//! Positions count from the upper left corner in units of the interface, whose size follows that of the window.

use crate::place::{Phase, Screen, Stage, Viewpoint};
use crate::view::View;
use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, CompareFunction, RenderPipelineDescriptor, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;
use bevy::text::{Font, FontHinting};
use kazakiri_sim::glam::{DQuat, DVec3};
use std::sync::Arc;

const SHADER: Handle<Shader> = uuid_handle!("6d0b3c52-0a51-4c8e-9c37-2f1d5a0c7e11");
const FONT: &[u8] = include_bytes!("../assets/BIZUDGothic-Regular.ttf");
/// The hints of the font reduce the underscore to nothing at some sizes.
pub const HINTING: FontHinting = FontHinting::Disabled;

/// Smallest window, in units, in which everything has room. A window of this size shows the interface in its natural size.
const NATURAL: Vec2 = Vec2::new(1130.0, 850.0);

pub const SHADOW: Color = Color::srgba(0.0, 0.03, 0.05, 0.85);
/// Background of texts, which keeps them readable over bright clouds and grass.
const PLATE: Color = Color::srgba(0.0, 0.05, 0.08, 0.56);
/// The same for small colored texts, which need more contrast.
const DARK_PLATE: Color = Color::srgba(0.0, 0.03, 0.05, 0.72);
/// Highest opacity of a background.
const DENSEST: f32 = 0.8;
/// Least opacity of a caption, which may stand for something that fades, and share of white in its color, which lifts dark reds off the trees.
const FIRM: f32 = 0.8;
const PALE: f32 = 0.25;

/// Width of lines relative to the one that is asked for, their least width in physical pixels, and the width of the dark rim around them.
const SLENDER: f32 = 0.7;
const THINNEST: f32 = 1.1;
const RIM: f32 = 1.6;

/// Width of one line of text. Letters of the font are half as wide as high, and Japanese characters twice that.
pub fn width(text: &str, size: f32) -> f32 {
    text.chars().map(|c| if c.is_ascii() { 0.5 } else { 1.0 }).sum::<f32>() * size
}

/// Whether a line may end between two characters: after a space, unless the name of a key like "." follows, and around Japanese characters except next to punctuation that belongs to the other one.
fn breaks(before: char, after: char) -> bool {
    let japanese = !before.is_ascii() || !after.is_ascii();
    (before == ' ' && !matches!(after, '.' | ',')) || (japanese && after != ' ' && !"、。，．・ー？！）」』】)".contains(after) && !"（「『【(".contains(before))
}

/// Divides a text into lines that are not wider than a limit.
pub fn wrap(text: &str, size: f32, widest: f32) -> String {
    let mut lines = vec![];
    for paragraph in text.lines() {
        let mut rest = paragraph;
        while width(rest, size) > widest {
            let (mut end, mut wide) = (None, 0.0);
            for ((_, a), (i, b)) in rest.char_indices().zip(rest.char_indices().skip(1)) {
                wide += width(a.encode_utf8(&mut [0; 4]), size);
                // A space at the end takes no room.
                if wide - if a == ' ' { size / 2.0 } else { 0.0 } > widest && end.is_some() {
                    break;
                }
                if breaks(a, b) {
                    end = Some(i);
                }
            }
            let Some(end) = end else { break };
            lines.push(rest[..end].trim_end());
            rest = &rest[end..];
        }
        lines.push(rest);
    }
    lines.join("\n")
}

/// Number of lines of a text, which is at least one.
pub fn rows(text: &str) -> f32 {
    text.lines().count().max(1) as f32
}

/// Room that a text takes, whose position counts for its upper edge.
pub fn area(at: Vec2, align: Align, size: f32, text: &str) -> Rect {
    let wide = text.lines().map(|l| width(l, size)).fold(0.0, f32::max);
    let left = match align {
        Align::Left => at.x,
        Align::Center => at.x - wide / 2.0,
        Align::Right => at.x - wide,
    };
    Rect::new(left, at.y, left + wide, at.y + size * LINE * rows(text))
}

/// Distance between lines relative to the size of the letters.
pub const LINE: f32 = 1.2;

/// Everything that fills the canvas anew. It rests while the picture cannot change.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Redraw;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Draw;

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

struct Label {
    at: Vec2,
    align: Align,
    size: f32,
    color: Color,
    text: String,
}

impl Label {
    fn area(&self) -> Rect {
        area(self.at, self.align, self.size, &self.text)
    }
}

#[derive(Default)]
struct Shapes {
    points: Vec<Vec2>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Shapes {
    /// Line whose edges fade out over `soft`.
    fn line(&mut self, a: Vec2, b: Vec2, width: f32, soft: f32, color: [f32; 4]) {
        let side = (b - a).normalize_or(Vec2::X).perp();
        let first = self.points.len() as u32;
        let clear = [color[0], color[1], color[2], 0.0];
        let inner = (width - soft).max(0.0) / 2.0;
        for end in [a, b] {
            for (offset, color) in [(-inner - soft, clear), (-inner, color), (inner, color), (inner + soft, clear)] {
                self.points.push(end + side * offset);
                self.colors.push(color);
            }
        }
        for k in 0..3 {
            self.indices.extend([0, 1, 4, 1, 5, 4].map(|i| first + k + i));
        }
    }

    fn area(&mut self, corners: &[Vec2], color: [f32; 4]) {
        let first = self.points.len() as u32;
        self.points.extend(corners);
        self.colors.extend(corners.iter().map(|_| color));
        for k in 1..corners.len() as u32 - 1 {
            self.indices.extend([first, first + k, first + k + 1]);
        }
    }
}

/// Shapes that stay the same over many frames, so that the renderer keeps them until others take their place.
pub struct Layer {
    /// The dark rims below, and the lines and areas above.
    shapes: [Shapes; 2],
    /// Size of the window and of a pixel for which they were drawn.
    size: Vec2,
    pixel: f32,
}

impl Layer {
    /// Whether the window still has the size for which the shapes were drawn.
    pub fn fits(&self, canvas: &Canvas) -> bool {
        (self.size, self.pixel) == (canvas.size, canvas.pixel)
    }
}

/// Part of the picture of the map, in shares of its sides, with the area that it covers.
struct Chart {
    area: Rect,
    part: Rect,
}

#[derive(Resource, Default)]
pub struct Canvas {
    /// Size of the window in units.
    pub size: Vec2,
    /// Size of a physical pixel in units.
    pixel: f32,
    /// Dark rims and backgrounds, which lie below all lines.
    below: Shapes,
    above: Shapes,
    /// Everything that was drawn before the picture of the map, and the picture itself.
    beneath: Option<([Shapes; 2], Chart)>,
    /// What lies on that picture and below everything that was drawn after it.
    still: Option<Arc<Layer>>,
    labels: Vec<Label>,
    /// Number of the first of them that was written after the map.
    inner: usize,
    /// Areas that captions keep free.
    taken: Vec<Rect>,
    /// Area that the large map is going to cover, and that of the help on the left.
    covered: Option<Rect>,
    help: Option<Rect>,
    /// Backgrounds of texts, which tests look at.
    #[cfg(test)]
    plates: Vec<Rect>,
}

/// Space between the large map and what makes room for it, which includes the frame of a background.
pub const BESIDE: f32 = 10.0;

/// Corners of a rectangle, clockwise from the upper left.
fn corners(r: Rect) -> [Vec2; 4] {
    [r.min, Vec2::new(r.max.x, r.min.y), r.max, Vec2::new(r.min.x, r.max.y)]
}

fn linear(color: Color) -> [f32; 4] {
    color.to_linear().to_f32_array()
}

impl Canvas {
    fn clear(&mut self, size: Vec2, pixel: f32) {
        *self = Canvas { size, pixel, ..default() };
    }

    /// Line with a dark rim, which keeps it readable on any background.
    pub fn line(&mut self, a: Vec2, b: Vec2, width: f32, color: Color) {
        let c = linear(color);
        let width = (width * SLENDER).max(self.pixel * THINNEST);
        self.below.line(a, b, width + self.pixel * RIM, self.pixel, [0.0, 0.01, 0.01, 0.35 * c[3]]);
        self.above.line(a, b, width, self.pixel, c);
    }

    pub fn path(&mut self, points: &[Vec2], width: f32, color: Color) {
        points.windows(2).for_each(|w| self.line(w[0], w[1], width, color));
    }

    /// Part of a circle. Angles are clockwise from the top in radians.
    pub fn arc(&mut self, center: Vec2, radius: f32, from: f32, to: f32, width: f32, color: Color) {
        let steps = ((to - from).abs() * (radius.sqrt() * 2.0).max(6.0) / 2.0).ceil().max(1.0) as usize;
        let points: Vec<Vec2> = (0..=steps).map(|i| center + turned(from + (to - from) * i as f32 / steps as f32) * radius).collect();
        self.path(&points, width, color);
    }

    pub fn circle(&mut self, center: Vec2, radius: f32, width: f32, color: Color) {
        self.arc(center, radius, 0.0, std::f32::consts::TAU, width, color);
    }

    /// Filled circle below all lines.
    pub fn disc(&mut self, center: Vec2, radius: f32, color: Color) {
        let corners: Vec<Vec2> = (0..64).map(|i| center + turned(i as f32 / 64.0 * std::f32::consts::TAU) * radius).collect();
        self.below.area(&corners, linear(color));
    }

    /// Filled rectangle below all lines.
    pub fn panel(&mut self, a: Vec2, b: Vec2, color: Color) {
        self.below.area(&[a, Vec2::new(b.x, a.y), b, Vec2::new(a.x, b.y)], linear(color));
    }

    /// Background for texts between two corners, with its opacity relative to the usual one.
    pub fn plate(&mut self, a: Vec2, b: Vec2, strength: f32) {
        let (a, b) = (a - Vec2::new(8.0, 5.0), b + Vec2::new(8.0, 5.0));
        self.panel(a, b, PLATE.with_alpha((PLATE.alpha() * strength).min(DENSEST)));
        self.reserve(a, b);
        #[cfg(test)]
        self.plates.push(Rect::from_corners(a, b));
    }

    /// Announces the large map, which `chart` draws at the end. Captions keep away from its area.
    pub fn cover(&mut self, area: Rect) {
        self.covered = Some(area);
        self.reserve(area.min, area.max);
    }

    /// Announces the area of the help, which stands on the left.
    pub fn explain(&mut self, area: Rect) {
        self.help = Some(area);
        self.reserve(area.min, area.max);
    }

    /// Right edge of the help, or zero without it.
    pub fn help_edge(&self) -> f32 {
        self.help.map_or(0.0, |help| help.max.x)
    }

    /// Left and right end of what the help and the large map leave free between two heights.
    pub fn free_between(&self, top: f32, bottom: f32) -> [f32; 2] {
        let meets = |r: &Rect| r.min.y < bottom && r.max.y > top;
        [self.help.filter(meets).map_or(0.0, |help| help.max.x), self.covered.filter(meets).map_or(self.size.x, |map| map.min.x)]
    }

    /// Right edge of the free part of the picture beside the large map.
    pub fn edge(&self) -> f32 {
        self.covered.map_or(self.size.x, |map| map.min.x)
    }

    /// Place of the middle of something whose half width is given. It moves to the left where the large map would cover it.
    pub fn beside(&self, at: Vec2, half: f32) -> Vec2 {
        match self.covered {
            Some(map) if at.y < map.max.y => at.with_x(at.x.min(map.min.x - BESIDE - half)),
            _ => at,
        }
    }

    /// Keeps captions away from an area between two corners.
    pub fn reserve(&mut self, a: Vec2, b: Vec2) {
        self.taken.push(Rect::from_corners(a, b));
    }

    /// Filled shape with convex outline.
    pub fn fill(&mut self, corners: &[Vec2], color: Color) {
        for i in 0..corners.len() {
            self.line(corners[i], corners[(i + 1) % corners.len()], 1.0, color);
        }
        self.above.area(corners, linear(color));
    }

    /// Color that comes in from the edges of the picture and fades out over a depth.
    pub fn rim(&mut self, depth: f32, color: Color) {
        let (outer, inner) = (Rect::from_corners(Vec2::ZERO, self.size), Rect::from_corners(Vec2::splat(depth), self.size - depth));
        let (full, first) = (linear(color), self.below.points.len() as u32);
        self.below.points.extend(corners(outer).into_iter().chain(corners(inner)));
        self.below.colors.extend((0..8).map(|i| [full[0], full[1], full[2], if i < 4 { full[3] } else { 0.0 }]));
        for i in 0..4 {
            let next = (i + 1) % 4;
            self.below.indices.extend([i, next, i + 4, next, next + 4, i + 4].map(|k| first + k));
        }
    }

    /// Text whose upper edge is at the given height.
    pub fn text(&mut self, at: Vec2, align: Align, size: f32, color: Color, text: impl Into<String>) {
        self.labels.push(Label { at, align, size, color, text: text.into() });
    }

    /// Text that captions do not cover. One around a middle makes room for the large map.
    pub fn notice(&mut self, at: Vec2, align: Align, size: f32, color: Color, text: impl Into<String>) {
        let text = text.into();
        let at = if align == Align::Center { self.beside(at, area(at, align, size, &text).width() / 2.0) } else { at };
        self.taken.push(area(at, align, size, &text));
        self.text(at, align, size, color, text);
    }

    /// Whether something already lies in an area.
    pub fn is_taken(&self, area: Rect) -> bool {
        self.taken.iter().any(|t| !t.intersect(area).is_empty())
    }

    /// Text next to something that moves, at the first of several places that is free. Without one it is left out, so that the more important captions come first.
    pub fn caption(&mut self, places: &[(Vec2, Align)], size: f32, color: Color, text: impl Into<String>) {
        let text = text.into();
        let inside = Rect::from_corners(Vec2::ZERO, self.size);
        for &(at, align) in places {
            let room = area(at, align, size, &text).inflate(2.0);
            if inside.contains(room.min) && inside.contains(room.max) && !self.is_taken(room) {
                self.panel(room.min - Vec2::X * 2.0, room.max + Vec2::X * 2.0, DARK_PLATE);
                self.taken.push(room);
                return self.text(at, align, size, color.mix(&Color::WHITE, PALE).with_alpha(color.alpha().max(FIRM)), text);
            }
        }
    }

    /// Covers an area and every line in it with a color, and a part of the area with a part of the picture of the map, given in shares of its sides. Texts that reach into the area disappear, because they always lie above all lines. What is drawn afterwards lies on top.
    pub fn chart(&mut self, whole: Rect, area: Rect, part: Rect, color: Color) {
        self.labels.retain(|l| l.area().intersect(whole).is_empty());
        self.inner = self.labels.len();
        self.above.area(&corners(whole), linear(color));
        self.beneath = Some(([std::mem::take(&mut self.below), std::mem::take(&mut self.above)], Chart { area, part }));
    }

    /// Draws shapes for a window like this one that are laid on the map again in later frames. Texts have no place among them.
    pub fn keep(&self, draw: impl FnOnce(&mut Canvas)) -> Arc<Layer> {
        let mut own = Canvas { size: self.size, pixel: self.pixel, ..default() };
        draw(&mut own);
        Arc::new(Layer { shapes: [own.below, own.above], size: self.size, pixel: self.pixel })
    }

    /// Lays such shapes on the picture of the map.
    pub fn lay(&mut self, layer: Arc<Layer>) {
        self.still = Some(layer);
    }

    #[cfg(test)]
    pub fn still(&self) -> Option<&Arc<Layer>> {
        self.still.as_ref()
    }

    /// Texts beside the large map, and the backgrounds of texts, with the areas that they take.
    #[cfg(test)]
    pub fn around_map(&self) -> Vec<(String, Rect)> {
        let texts = self.labels[..self.inner].iter().map(|l| (l.text.clone(), l.area()));
        texts.chain(self.plates.iter().map(|p| ("a background".to_string(), *p))).collect()
    }

    /// Areas of all backgrounds of texts in the order in which they were drawn.
    #[cfg(test)]
    pub fn backgrounds(&self) -> &[Rect] {
        &self.plates
    }

    /// Area of the first background behind a text that contains some words.
    #[cfg(test)]
    pub fn background(&self, words: &str) -> Option<Rect> {
        let texts = self.labels.iter().filter(|l| l.text.contains(words)).map(|l| l.area().center());
        texts.filter_map(|middle| self.plates.iter().copied().find(|p| p.contains(middle))).next()
    }

    /// Mesh of everything that lies in one of the sheets.
    fn mesh(&self, sheet: Sheet) -> Mesh {
        match sheet {
            Sheet::Beneath => {
                let Some((shapes, Chart { area, part })) = &self.beneath else { return mesh(self.size, &[], None) };
                mesh(self.size, &shapes.each_ref(), Some((corners(*area), corners(*part))))
            }
            Sheet::Still => self.still.as_ref().map_or_else(|| mesh(self.size, &[], None), |layer| mesh(layer.size, &layer.shapes.each_ref(), None)),
            Sheet::Above => mesh(self.size, &[&self.below, &self.above], None),
        }
    }
}

/// Mesh of lines and areas on a canvas with a size, and above them an area that shows a part of the picture of the map. It always contains something, which keeps the renderer prepared.
fn mesh(size: Vec2, all: &[&Shapes], picture: Option<([Vec2; 4], [Vec2; 4])>) -> Mesh {
    /// Place in the picture of the map for shapes that show nothing of it.
    const PLAIN: [f32; 2] = [-1.0; 2];
    let (mut positions, mut colors, mut parts, mut indices) = (vec![[0.0; 3]; 3], vec![[0.0; 4]; 3], vec![PLAIN; 3], vec![0, 1, 2]);
    let mut add = |shapes: &Shapes| {
        let first = positions.len() as u32;
        positions.extend(shapes.points.iter().map(|p| [p.x / size.x * 2.0 - 1.0, 1.0 - p.y / size.y * 2.0, 0.0]));
        colors.extend_from_slice(&shapes.colors);
        indices.extend(shapes.indices.iter().map(|i| first + i));
    };
    all.iter().for_each(|shapes| add(shapes));
    if let Some((area, _)) = &picture {
        let mut shown = Shapes::default();
        shown.area(area, [1.0; 4]);
        add(&shown);
    }
    let shown = picture.map_or(vec![], |(_, part)| part.map(|p| p.to_array()).to_vec());
    parts.resize(positions.len() - shown.len(), PLAIN);
    parts.extend(shown);
    let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    mesh.with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions).with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors).with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, parts).with_inserted_indices(Indices::U32(indices))
}

/// Direction on the canvas for an angle that counts clockwise from the top.
pub fn turned(angle: f32) -> Vec2 {
    Vec2::new(angle.sin(), -angle.cos())
}

/// Finds the place on the canvas of things in the world.
pub struct Lens {
    pub eye: DVec3,
    turn: DQuat,
    size: Vec2,
    /// Distance of the canvas from the eye in units.
    focus: f32,
}

impl Lens {
    pub fn new(eye: DVec3, turn: DQuat, fov: f32, size: Vec2) -> Lens {
        Lens { eye, turn, size, focus: size.y / 2.0 / (fov / 2.0).tan() }
    }

    /// Direction in the world of the middle of the canvas.
    pub fn forward(&self) -> DVec3 {
        self.turn * DVec3::NEG_Z
    }

    /// Angle between the middle and the left or right edge in radians.
    pub fn half_width(&self) -> f32 {
        (self.size.x / 2.0 / self.focus).atan()
    }

    /// Place of a direction in the world, or `None` behind the viewer.
    pub fn direction(&self, d: DVec3) -> Option<Vec2> {
        let p = (self.turn.inverse() * d.normalize_or_zero()).as_vec3();
        (p.z < -0.05).then(|| self.size / 2.0 + Vec2::new(p.x, -p.y) / -p.z * self.focus)
    }

    /// Like `direction`, but only within the canvas without its margin.
    pub fn inside(&self, d: DVec3, margin: f32) -> Option<Vec2> {
        self.direction(d).filter(|p| p.cmpge(Vec2::splat(margin)).all() && p.cmple(self.size - margin).all())
    }

    /// Direction on the canvas in which something outside of it lies.
    pub fn toward(&self, d: DVec3) -> Vec2 {
        let p = self.turn.inverse() * d;
        Vec2::new(p.x as f32, -p.y as f32).normalize_or(Vec2::Y)
    }

    /// Angle around the viewer at which a direction lies, clockwise from ahead in radians.
    pub fn around(&self, d: DVec3) -> f32 {
        let p = self.turn.inverse() * d;
        p.x.atan2(-p.z) as f32
    }
}

/// The lens of the camera of this frame.
pub fn lens(canvas: &Canvas, viewpoint: &Viewpoint, camera: (&Transform, &Projection)) -> Lens {
    let fov = if let Projection::Perspective(p) = camera.1 { p.fov } else { 1.0 };
    Lens::new(viewpoint.0, camera.0.rotation.as_dquat().normalize(), fov, canvas.size)
}

/// Draws colored shapes over the finished picture.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct Overlay {
    /// Picture of the map.
    #[texture(0)]
    #[sampler(1)]
    chart: Handle<Image>,
    sheet: Sheet,
}

impl Material for Overlay {
    fn vertex_shader() -> ShaderRef {
        ShaderRef::Handle(SHADER)
    }

    fn fragment_shader() -> ShaderRef {
        ShaderRef::Handle(SHADER)
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    /// Large enough to be drawn after every other transparent mesh, and one sheet after the other.
    fn depth_bias(&self) -> f32 {
        1e9 + 1e8 * self.sheet as u8 as f32
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(_: &MaterialPipeline, descriptor: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef, _: MaterialPipelineKey<Self>) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.vertex.buffers = vec![layout.0.get_layout(&[Mesh::ATTRIBUTE_POSITION.at_shader_location(0), Mesh::ATTRIBUTE_COLOR.at_shader_location(1), Mesh::ATTRIBUTE_UV_0.at_shader_location(2)])?];
        descriptor.primitive.cull_mode = None;
        if let Some(depth) = &mut descriptor.depth_stencil {
            depth.depth_compare = Some(CompareFunction::Always);
        }
        Ok(())
    }
}

/// Meshes of the lines and areas, from the lowest to the topmost.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
enum Sheet {
    /// What the large map covers, and the picture of the land.
    Beneath,
    /// What stays the same on the map.
    Still,
    /// Everything on the map and, while it is closed, all displays.
    Above,
}

/// Reused text node with its place in the list of labels.
#[derive(Component)]
struct Slot(usize);

pub struct CanvasPlugin;

impl Plugin for CanvasPlugin {
    fn build(&self, app: &mut App) {
        app.world_mut().resource_mut::<Assets<Shader>>().insert(SHADER.id(), Shader::from_wesl(include_str!("../assets/overlay.wesl"), "kazakiri/overlay.wesl")).unwrap();
        // Every text uses the default font.
        app.world_mut().resource_mut::<Assets<Font>>().insert(AssetId::default(), Font::from_bytes(FONT.to_vec())).unwrap();
        app.add_plugins(MaterialPlugin::<Overlay>::default())
            .init_resource::<Canvas>()
            .add_systems(OnEnter(Screen::Mission), spread_sheet)
            .add_systems(PreUpdate, (fit, renew))
            .configure_sets(Update, (Redraw.in_set(Stage::Display).run_if(changes), Draw.in_set(Redraw)))
            .add_systems(Update, (wipe.before(Draw), print.after(Draw)).in_set(Redraw));
    }
}

/// Whether the displays may differ from those of the last frame. Behind the panels only a new size of the window changes them.
fn changes(phase: Option<Res<State<Phase>>>, view: Res<View>, scale: Res<UiScale>, camera: Single<&Camera, With<Camera3d>>, mut last: Local<Option<Vec2>>) -> bool {
    let size = camera.logical_viewport_size();
    let resized = std::mem::replace(&mut *last, size) != size;
    let still = phase.is_some_and(|p| matches!(**p, Phase::Paused | Phase::Result) && !p.is_changed()) && !view.is_changed();
    !still || resized || scale.is_changed()
}

/// Size of the interface relative to its natural size, in steps that avoid new glyphs during every movement of the window border.
fn scale_for(window: Vec2) -> f32 {
    ((window / NATURAL).min_element().clamp(0.6, 4.0) * 20.0).round() / 20.0
}

fn fit(camera: Query<&Camera, With<Camera3d>>, mut scale: ResMut<UiScale>) {
    let Some(size) = camera.iter().next().and_then(|c| c.logical_viewport_size()) else { return };
    let wanted = scale_for(size);
    if scale.0 != wanted {
        scale.0 = wanted;
    }
}

fn spread_sheet(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<Overlay>>, chart: Res<crate::chart::Chart>) {
    for sheet in [Sheet::Beneath, Sheet::Still, Sheet::Above] {
        let mesh = meshes.add(mesh(Vec2::ONE, &[], None));
        commands.spawn((sheet, Mesh3d(mesh), MeshMaterial3d(materials.add(Overlay { chart: chart.image.clone(), sheet })), NoFrustumCulling, NotShadowCaster, NotShadowReceiver, DespawnOnExit(Screen::Mission)));
    }
}

/// Hands a new picture of the map to the renderer, which keeps the one that a material had when it was made.
fn renew(chart: Res<crate::chart::Chart>, mut materials: ResMut<Assets<Overlay>>, mut painted: Local<u32>) {
    if std::mem::replace(&mut *painted, chart.version) != chart.version {
        materials.iter_mut().for_each(drop);
    }
}

fn wipe(mut canvas: ResMut<Canvas>, scale: Res<UiScale>, camera: Single<&Camera, With<Camera3d>>) {
    let size = camera.logical_viewport_size().unwrap_or(Vec2::new(1600.0, 900.0));
    canvas.clear(size / scale.0, 1.0 / (scale.0 * camera.target_scaling_factor().unwrap_or(1.0)));
}

/// What the lower sheets hold: whether the map was open, and the shapes that stay the same.
#[derive(Default)]
struct Held {
    open: bool,
    still: Option<Arc<Layer>>,
}

impl Held {
    /// Takes note of a new picture, and tells whether a sheet differs from what it holds already.
    fn changes(&mut self, canvas: &Canvas, sheet: Sheet) -> bool {
        match sheet {
            Sheet::Beneath => {
                let open = canvas.beneath.is_some();
                std::mem::replace(&mut self.open, open) || open
            }
            Sheet::Still => {
                let before = std::mem::replace(&mut self.still, canvas.still.clone());
                before.as_ref().map(Arc::as_ptr) != canvas.still.as_ref().map(Arc::as_ptr)
            }
            Sheet::Above => true,
        }
    }
}

fn print(mut commands: Commands, canvas: Res<Canvas>, mut meshes: ResMut<Assets<Mesh>>, sheets: Query<(&Sheet, &Mesh3d)>, mut held: Local<Held>, mut slots: Query<(&Slot, &mut Text, &mut TextFont, &mut TextColor, &mut TextShadow, &mut TextLayout, &mut Node, &mut UiTransform, &mut Visibility)>) {
    for (sheet, mesh) in &sheets {
        if held.changes(&canvas, *sheet) {
            let _ = meshes.insert(mesh.id(), canvas.mesh(*sheet));
        }
    }

    let mut used = 0;
    for (slot, mut text, mut font, mut color, mut shadow, mut layout, mut node, mut transform, mut visibility) in &mut slots {
        used = used.max(slot.0 + 1);
        let Some(label) = canvas.labels.get(slot.0) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        visibility.set_if_neq(Visibility::Inherited);
        if text.0 != label.text {
            text.0.clone_from(&label.text);
        }
        let (new_font, new_color, new_shadow, new_layout, new_node, new_transform) = style(label);
        font.set_if_neq(new_font);
        if *color != new_color {
            (*color, *shadow) = (new_color, new_shadow);
        }
        if layout.justify != new_layout.justify {
            *layout = new_layout;
        }
        node.set_if_neq(new_node);
        transform.set_if_neq(new_transform);
    }
    for (i, label) in canvas.labels.iter().enumerate().skip(used) {
        commands.spawn((Slot(i), Text::new(label.text.clone()), HINTING, style(label), DespawnOnExit(Screen::Mission)));
    }
}

fn style(label: &Label) -> (TextFont, TextColor, TextShadow, TextLayout, Node, UiTransform) {
    let (justify, shift) = match label.align {
        Align::Left => (Justify::Left, 0.0),
        Align::Center => (Justify::Center, -50.0),
        Align::Right => (Justify::Right, -100.0),
    };
    (
        TextFont::from_font_size(FontSize::Px(label.size)),
        TextColor(label.color),
        // The shadow fades together with the text.
        TextShadow { offset: Vec2::splat(1.2), color: SHADOW.with_alpha(SHADOW.alpha() * label.color.alpha()) },
        TextLayout::justify(justify).with_no_wrap(),
        Node { position_type: PositionType::Absolute, left: px(label.at.x), top: px(label.at.y), ..default() },
        UiTransform::from_translation(Val2::percent(shift, 0.0)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lens() -> Lens {
        // Looks to the east.
        Lens::new(DVec3::new(100.0, 50.0, 0.0), DQuat::from_rotation_y(-std::f64::consts::FRAC_PI_2), 1.0, Vec2::new(1600.0, 900.0))
    }

    #[test]
    fn directions_land_where_they_are_seen() {
        let lens = lens();
        assert!(lens.direction(DVec3::X).unwrap().distance(Vec2::new(800.0, 450.0)) < 1e-3);
        // South is to the right of someone who looks east, and the upper edge is half the opening angle up.
        assert!(lens.direction(DVec3::new(1.0, 0.0, 0.3)).unwrap().x > 900.0);
        assert!(lens.direction(DVec3::new(0.5f64.cos(), 0.5f64.sin(), 0.0)).unwrap().y.abs() < 0.01);
        assert_eq!(lens.direction(DVec3::NEG_X), None);
        assert_eq!(lens.inside(DVec3::new(0.5f64.cos(), 0.5f64.sin(), 0.0), 20.0), None);
    }

    #[test]
    fn cues_point_to_the_shorter_side() {
        let lens = lens();
        assert!(lens.toward(DVec3::new(-1.0, 0.0, 0.4)).x > 0.99);
        assert!(lens.toward(DVec3::new(-1.0, 0.0, -0.4)).x < -0.99);
        assert!(lens.toward(DVec3::new(0.0, 1.0, 0.0)).y < -0.99);
    }

    #[test]
    fn directions_lie_around_the_viewer() {
        // Ahead, to the right, behind and to the left of someone who looks east.
        let around = [DVec3::X, DVec3::Z, DVec3::new(-1.0, 0.0, 1e-6), DVec3::NEG_Z].map(|d| lens().around(d).to_degrees().round());
        assert_eq!(around, [0.0, 90.0, 180.0, -90.0]);
    }

    #[test]
    fn interface_fits_small_and_large_windows() {
        for window in [(960.0, 540.0), (1280.0, 720.0), (1024.0, 768.0), (1600.0, 900.0), (3840.0, 2160.0), (960.0, 1080.0)].map(Vec2::from) {
            let units = window / scale_for(window);
            assert!(units.cmpge(NATURAL * 0.96).all(), "{window} has only {units} units");
            assert!((units / NATURAL).min_element() < 1.04, "{window} has {units} units");
        }
    }

    #[test]
    fn lines_break_where_they_may() {
        assert_eq!(wrap("Find every hostile ship", 10.0, 80.0), "Find every\nhostile ship");
        assert_eq!(wrap("one\nand two", 10.0, 80.0), "one\nand two");
        assert_eq!(wrap("Press the key . to wait", 10.0, 70.0), "Press the\nkey . to wait");
        // The full stop stays with its sentence.
        assert_eq!(wrap("敵艦を探せ。", 10.0, 50.0), "敵艦を探\nせ。");
        assert_eq!(wrap("距離は 40 km だ", 10.0, 60.0), "距離は 40 km\nだ");
        assert_eq!(wrap("Unbreakable", 10.0, 20.0), "Unbreakable");
        for text in ["Fly along the northern coast of the main island, find every hostile ship and report it", "本島の北岸に沿って飛び、二つの水道の間にいる敵艦をすべて見つけて位置を報告する"] {
            let lines = wrap(text, 16.0, 200.0);
            assert!(lines.lines().count() > 2 && lines.lines().all(|l| width(l, 16.0) <= 200.0), "{lines}");
        }
    }

    #[test]
    fn captions_give_way_to_more_important_ones() {
        let mut canvas = Canvas { size: Vec2::new(800.0, 600.0), ..default() };
        let places = [(Vec2::new(400.0, 300.0), Align::Center), (Vec2::new(400.0, 340.0), Align::Center)];
        for text in ["first", "second", "third"] {
            canvas.caption(&places, 14.0, Color::WHITE, text);
        }
        assert_eq!(canvas.labels.iter().map(|l| (l.text.as_str(), l.at.y)).collect::<Vec<_>>(), [("first", 300.0), ("second", 340.0)]);
        canvas.caption(&[(Vec2::new(790.0, 100.0), Align::Center)], 14.0, Color::WHITE, "outside");
        canvas.plate(Vec2::ZERO, Vec2::splat(100.0), 1.0);
        canvas.caption(&[(Vec2::new(50.0, 50.0), Align::Center)], 14.0, Color::WHITE, "covered");
        assert_eq!(canvas.labels.len(), 2);
    }

    #[test]
    fn colored_texts_stand_out_from_clouds_and_trees() {
        let light = |c: Color| c.to_linear().luminance();
        // Contrast of a text on a background that lies half transparent over a part of the scenery.
        let contrast = |text: Color, plate: Color, behind: Color| {
            let (front, back) = (light(text) + 0.05, light(behind.mix(&plate.with_alpha(1.0), plate.alpha())) + 0.05);
            front.max(back) / front.min(back)
        };
        let (cloud, tree) = (Color::srgb(0.95, 0.96, 0.98), Color::srgb(0.10, 0.16, 0.10));
        assert!(contrast(crate::hud::GREEN, PLATE, cloud) > 3.0);
        for behind in [cloud, tree] {
            for color in [crate::hud::RED, crate::hud::BLUE, crate::hud::AMBER] {
                assert!(contrast(color.mix(&Color::WHITE, PALE), DARK_PLATE, behind) > 3.5, "{color:?} before {behind:?}");
            }
        }
    }

    #[test]
    fn the_map_covers_what_was_drawn_before_and_nothing_that_follows() {
        let mut canvas = Canvas { size: Vec2::splat(100.0), ..default() };
        canvas.line(Vec2::ZERO, Vec2::ONE, 1.0, Color::WHITE);
        let whole = Rect::new(10.0, 10.0, 90.0, 90.0);
        canvas.chart(whole, Rect::new(20.0, 10.0, 90.0, 90.0), Rect::new(0.0, 0.25, 0.5, 0.75), Color::BLACK);
        canvas.fill(&[Vec2::ZERO, Vec2::X, Vec2::Y], Color::WHITE);
        let parts = |sheet: Sheet| {
            let mesh = canvas.mesh(sheet);
            let Some(bevy::mesh::VertexAttributeValues::Float32x2(parts)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0) else { panic!("no places in the picture") };
            parts.clone()
        };
        let below = parts(Sheet::Beneath);
        let shown: Vec<usize> = (0..below.len()).filter(|i| below[*i][0] >= 0.0).collect();
        assert_eq!(shown.iter().map(|i| below[*i]).collect::<Vec<_>>(), [[0.0, 0.25], [0.5, 0.25], [0.5, 0.75], [0.0, 0.75]]);
        assert!(shown[0] > 3 + 16 && shown[3] + 1 == below.len(), "it covers the line that was drawn before: {shown:?} of {}", below.len());
        let above = parts(Sheet::Above);
        assert!(above.len() > 3 && above.iter().all(|p| p[0] < 0.0), "what follows lies in the sheet above");
        assert_eq!(parts(Sheet::Still).len(), 3);
    }

    #[test]
    fn sheets_are_renewed_only_when_they_change() {
        let whole = Rect::new(0.0, 0.0, 50.0, 50.0);
        let mut held = Held::default();
        let mut frame = |layer: Option<&Arc<Layer>>| {
            let mut canvas = Canvas { size: Vec2::splat(100.0), ..default() };
            if let Some(layer) = layer {
                canvas.chart(whole, whole, whole, Color::BLACK);
                canvas.lay(layer.clone());
            }
            [Sheet::Beneath, Sheet::Still, Sheet::Above].map(|sheet| held.changes(&canvas, sheet))
        };
        let canvas = Canvas { size: Vec2::splat(100.0), ..default() };
        let [land, other] = [10.0, 20.0].map(|x| canvas.keep(|c| c.line(Vec2::ZERO, Vec2::X * x, 1.0, Color::WHITE)));
        assert_eq!([frame(None), frame(Some(&land)), frame(Some(&land)), frame(Some(&other))], [[false, false, true], [true; 3], [true, false, true], [true; 3]]);
        assert_eq!([frame(None), frame(None)], [[true; 3], [false, false, true]], "the closed map leaves nothing behind");
        assert!(land.fits(&canvas) && !land.fits(&Canvas { size: Vec2::splat(120.0), ..default() }));
    }

    #[test]
    fn no_text_from_outside_lies_on_the_map() {
        let mut canvas = Canvas { size: Vec2::new(1000.0, 600.0), ..default() };
        let map = Rect::new(500.0, 10.0, 990.0, 500.0);
        canvas.cover(map);
        // One reaches into the map, one lies in it, one ends before it and one stands below it.
        for (x, y) in [(480.0, 100.0), (700.0, 300.0), (400.0, 200.0), (700.0, 550.0)] {
            canvas.text(Vec2::new(x, y), Align::Left, 20.0, Color::WHITE, format!("{x}"));
        }
        canvas.notice(Vec2::new(500.0, 400.0), Align::Center, 20.0, Color::WHITE, "moves aside");
        canvas.chart(map, map, Rect::new(0.0, 0.0, 1.0, 1.0), Color::BLACK);
        canvas.text(Vec2::new(700.0, 300.0), Align::Left, 20.0, Color::WHITE, "town");
        let texts: Vec<&str> = canvas.labels.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["400", "700", "moves aside", "town"]);
        assert!(canvas.around_map().iter().all(|(_, area)| area.intersect(map).is_empty()) && canvas.around_map().len() == 3);
        assert_eq!(canvas.beside(Vec2::new(500.0, 550.0), 90.0).x, 500.0, "below the map there is room");
    }

    #[test]
    fn shapes_refer_to_their_own_points() {
        let mut canvas = Canvas::default();
        canvas.circle(Vec2::splat(50.0), 20.0, 1.0, Color::WHITE);
        canvas.fill(&[Vec2::ZERO, Vec2::X, Vec2::Y], Color::WHITE);
        canvas.rim(10.0, Color::WHITE);
        for s in [&canvas.below, &canvas.above] {
            assert!(!s.points.is_empty() && s.points.len() == s.colors.len() && s.indices.iter().all(|i| (*i as usize) < s.points.len()));
        }
    }
}
