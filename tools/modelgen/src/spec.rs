//! Text format of a model. Axes: +X right, +Y up, +Z aft, in metres and degrees.

use serde::Deserialize;
use std::collections::BTreeMap;

pub type P3 = (f32, f32, f32);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub name: String,
    /// Name of another definition of which this one is a variant.
    /// Entries of `palette`, `alpha`, `prefabs` and `views` then replace those with the same name or are added, `parts` are added, and `paints` replace all others when they are given.
    #[serde(default)]
    pub extends: Option<String>,
    /// Parts of the extended definition that a variant leaves out wherever they occur, by their name or by the prefab that a group uses.
    #[serde(default)]
    pub without: Vec<String>,
    #[serde(default)]
    pub palette: BTreeMap<String, (u8, u8, u8)>,
    /// Opacity of translucent palette colors; others are opaque.
    #[serde(default)]
    pub alpha: BTreeMap<String, f32>,
    /// Reusable part lists referenced by `Group(use: "name")`.
    #[serde(default)]
    pub prefabs: BTreeMap<String, Vec<Part>>,
    #[serde(default)]
    pub parts: Vec<Part>,
    #[serde(default)]
    pub paints: Option<Vec<Paint>>,
    #[serde(default)]
    pub views: Vec<View>,
}

/// Extra perspective picture from an explicit camera.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct View {
    pub name: String,
    pub eye: P3,
    pub at: P3,
    #[serde(default = "fov")]
    pub fov: f32,
    /// Shows hinges at the end of their range.
    #[serde(default)]
    pub posed: bool,
    /// Turns single hinges, given by node name, to angles in degrees; it takes precedence over `posed`.
    #[serde(default)]
    pub pose: BTreeMap<String, f32>,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
pub enum Axis {
    X,
    Y,
    Z,
}

/// Recolors the skin inside a shape projected along an axis, cutting facets at its border.
/// The shape is exactly one of `outline`, `disc`, `line` and `text`, in (z, y) for X, (x, z) for Y and (x, y) for Z.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Paint {
    /// Palette color; required unless `cut` is set.
    #[serde(default)]
    pub color: Option<String>,
    /// Removes the skin instead of coloring it, which opens a hole for a hollow part placed behind it.
    #[serde(default)]
    pub cut: bool,
    /// Node name prefixes; empty means every node.
    #[serde(default)]
    pub on: Vec<String>,
    /// Palette colors that may be covered; empty means every color.
    #[serde(default)]
    pub over: Vec<String>,
    pub axis: Axis,
    /// Convex outline.
    #[serde(default)]
    pub outline: Vec<(f32, f32)>,
    /// Circle (a, b, radius, sides).
    #[serde(default)]
    pub disc: Option<(f32, f32, f32, usize)>,
    /// Open polyline of any shape, stroked with `width`.
    #[serde(default)]
    pub line: Vec<(f32, f32)>,
    /// Stencil lettering, stroked with `width`.
    #[serde(default)]
    pub text: Option<Text>,
    #[serde(default = "stroke")]
    pub width: f32,
    /// Shift of the shape per metre along the projection axis, which lets a paint run on over an edge at an angle.
    #[serde(default)]
    pub slant: (f32, f32),
    /// Nodes smaller than this are not cut but recolored as a whole when their center is inside.
    #[serde(default)]
    pub whole: f32,
    /// Limits along the projection axis.
    #[serde(default)]
    pub depth: Option<(f32, f32)>,
    /// 1 or -1 restricts painting to skin facing that way along the axis.
    #[serde(default)]
    pub facing: f32,
    #[serde(default)]
    pub mirror: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Text {
    /// Digits, capitals, hyphens and spaces.
    pub s: String,
    /// Start of the baseline.
    pub at: (f32, f32),
    /// Height of the characters.
    pub size: f32,
    /// Reads toward the negative first coordinate, as needed on right-hand sides (X, facing 1).
    #[serde(default)]
    pub flip: bool,
}

/// Circle that carries a track, in side view.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Carrier {
    pub z: f32,
    pub y: f32,
    /// Radius of the inner track surface.
    pub r: f32,
    /// Drop of the free span that follows this circle.
    #[serde(default)]
    pub sag: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HingeSpec {
    pub at: P3,
    pub axis: P3,
    #[serde(default = "range")]
    pub range: (f32, f32),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Part {
    /// Transforms, repeats, mirrors or hinges its children. Order: scale, rot, offset, repeat or radial, mirror.
    Group {
        #[serde(default)]
        name: String,
        #[serde(default)]
        parts: Vec<Part>,
        #[serde(default, rename = "use")]
        prefab: Option<String>,
        /// Pivot in the coordinates of the children; the children move together and may contain further hinges.
        #[serde(default)]
        hinge: Option<HingeSpec>,
        /// Keeps the children as a node of their own in the game file, so that the game can hide or release them.
        #[serde(default)]
        separate: bool,
        #[serde(default)]
        offset: P3,
        /// Rotation about X, then Y, then Z.
        #[serde(default)]
        rot: P3,
        #[serde(default = "one")]
        scale: f32,
        /// Copy count and step.
        #[serde(default)]
        repeat: Option<(usize, P3)>,
        /// Copy count and axis through the parent origin.
        #[serde(default)]
        radial: Option<(usize, Axis)>,
        #[serde(default)]
        mirror: bool,
    },
    /// Skin stretched over cross sections placed along Z.
    Loft {
        name: String,
        color: String,
        #[serde(default)]
        belly: Option<String>,
        #[serde(default)]
        front: Option<String>,
        #[serde(default)]
        back: Option<String>,
        #[serde(default = "eight")]
        sides: usize,
        /// Rings generated per gap by monotone cubic interpolation.
        #[serde(default = "one_u")]
        subdiv: usize,
        /// Crease angle below which shading is smoothed; 0 keeps flat facets.
        #[serde(default)]
        smooth: f32,
        /// Keeps only the upper half of the sections and turns it into a shell of this thickness, open at the ends and below.
        #[serde(default)]
        shell: Option<f32>,
        /// Colored bands (z from, z to, color) laid exactly on the skin; each lies in the first gap between rings that contains it.
        #[serde(default)]
        bands: Vec<(f32, f32, String)>,
        #[serde(default)]
        mirror: bool,
        sections: Vec<Section>,
    },
    /// Lifting surface or fin defined by spanwise stations, with hinged trailing edge surfaces.
    Wing {
        name: String,
        color: String,
        #[serde(default)]
        belly: Option<String>,
        #[serde(default)]
        round: bool,
        #[serde(default)]
        smooth: f32,
        #[serde(default)]
        mirror: bool,
        /// Counts toward the reported wing area.
        #[serde(default)]
        lift: bool,
        /// Chord fraction about which the whole surface turns.
        #[serde(default)]
        pivot: Option<f32>,
        stations: Vec<Station>,
        #[serde(default)]
        controls: Vec<Control>,
    },
    /// Box whose top face can be scaled and shifted aft.
    Block {
        name: String,
        color: String,
        #[serde(default)]
        mirror: bool,
        at: P3,
        size: P3,
        #[serde(default = "one2")]
        top: (f32, f32),
        #[serde(default)]
        shift: f32,
    },
    /// Cylinder or cone between two points.
    Tube {
        name: String,
        color: String,
        #[serde(default)]
        ends: Option<String>,
        #[serde(default)]
        mirror: bool,
        #[serde(default = "eight")]
        sides: usize,
        #[serde(default)]
        smooth: f32,
        from: P3,
        to: P3,
        r: (f32, f32),
    },
    /// Prism of a simple outline, which may be concave, between two heights along an axis.
    Extrude {
        name: String,
        color: String,
        #[serde(default)]
        ends: Option<String>,
        #[serde(default)]
        mirror: bool,
        axis: Axis,
        /// Points in (z, y) for X, (x, z) for Y and (x, y) for Z.
        outline: Vec<(f32, f32)>,
        from: f32,
        to: f32,
        /// Outline scale at `to` about the outline centre.
        #[serde(default = "one")]
        taper: f32,
        /// Wall thickness of a cup that is open at `from`, has its floor at `to` (in the `ends` color) and keeps the outline as its inner wall.
        #[serde(default)]
        hollow: Option<f32>,
    },
    /// Convex solid spanned by points, for angular armor and wedges.
    Hull {
        name: String,
        color: String,
        #[serde(default)]
        belly: Option<String>,
        #[serde(default)]
        mirror: bool,
        /// Adds the mirror image of every point, which gives one symmetric solid.
        #[serde(default)]
        sym: bool,
        points: Vec<P3>,
    },
    /// Round bar swept along a path with mitred corners.
    Pipe {
        name: String,
        color: String,
        #[serde(default)]
        mirror: bool,
        #[serde(default = "six")]
        sides: usize,
        #[serde(default)]
        smooth: f32,
        r: f32,
        /// Joins the last point to the first.
        #[serde(default)]
        closed: bool,
        /// Pieces per path segment along a Catmull-Rom curve; 1 keeps straight bars.
        #[serde(default = "one_u")]
        subdiv: usize,
        path: Vec<P3>,
    },
    /// Posts and continuous rails along a polyline, for guard rails, ladders, nets and grids.
    Rail {
        name: String,
        color: String,
        #[serde(default)]
        mirror: bool,
        path: Vec<P3>,
        /// Vector from the foot to the head of each post.
        #[serde(default = "up")]
        up: P3,
        /// Positions of the rails as fractions of `up`.
        #[serde(default = "rails")]
        rails: Vec<f32>,
        /// Largest gap between posts; 0 leaves the posts out.
        #[serde(default = "spacing")]
        spacing: f32,
        /// Post radius and rail radius.
        #[serde(default = "rail_r")]
        r: (f32, f32),
        #[serde(default = "three")]
        sides: usize,
    },
    /// Four legged lattice between two points, with a frame at every bay and braces on every face.
    Truss {
        name: String,
        color: String,
        #[serde(default)]
        mirror: bool,
        from: P3,
        to: P3,
        /// Half widths across the lattice at `from` and `to`; an upright lattice has them along X and Z.
        w: ((f32, f32), (f32, f32)),
        bays: usize,
        /// Leg radius and brace radius.
        r: (f32, f32),
        /// Crossed braces instead of alternating single ones.
        #[serde(default)]
        cross: bool,
    },
    /// Closed chain of link prefabs around circles, joined into one mesh.
    Track {
        name: String,
        /// Prefab with +Z along the travel, +Y away from the wheels and the inner surface at y = 0; its length is `pitch`.
        link: String,
        /// Link length in the prefab; links are stretched along Z so that `count` of them close the loop.
        pitch: f32,
        count: usize,
        x: f32,
        /// Shift along the loop in links.
        #[serde(default)]
        phase: f32,
        /// Number of parts `<name>_0`, `<name>_1` ... that show the same belt, each moved on by a further share of one link in the direction of forward travel.
        /// Pictures, checks and triangle counts take only the first one into account.
        #[serde(default = "one_u")]
        phases: usize,
        /// Counterclockwise in (z, y): over the top toward the front, then along the ground toward the rear.
        around: Vec<Carrier>,
        #[serde(default)]
        mirror: bool,
    },
}

impl Part {
    /// Tells whether the part has this name or is a group that uses the prefab with this name.
    pub fn is_called(&self, wanted: &str) -> bool {
        match self {
            Part::Group { name, prefab, .. } => name == wanted || prefab.as_deref() == Some(wanted),
            Part::Loft { name, .. }
            | Part::Wing { name, .. }
            | Part::Block { name, .. }
            | Part::Tube { name, .. }
            | Part::Extrude { name, .. }
            | Part::Hull { name, .. }
            | Part::Pipe { name, .. }
            | Part::Rail { name, .. }
            | Part::Truss { name, .. }
            | Part::Track { name, .. } => name == wanted,
        }
    }
}

#[derive(Deserialize, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct Section {
    pub z: f32,
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    /// Half width, height above y and depth below y.
    #[serde(default)]
    pub w: f32,
    #[serde(default)]
    pub t: f32,
    #[serde(default)]
    pub b: f32,
    /// Radius shorthand replacing w, t and b.
    #[serde(default)]
    pub r: Option<f32>,
    /// Superellipse exponent of the upper half: 1 is a diamond, 2 an ellipse, larger values approach a box.
    #[serde(default = "two")]
    pub e: f32,
    /// Exponent of the lower half when it differs.
    #[serde(default)]
    pub eb: Option<f32>,
    /// Aft shift per metre of height.
    #[serde(default)]
    pub rake: f32,
    /// Aft shift per squared metre of height, which bends a raked section into a curved stem.
    #[serde(default)]
    pub curve: f32,
    /// Aft shift per metre toward +X.
    #[serde(default)]
    pub skew: f32,
    /// Explicit outline relative to (x, y); every section of a loft then needs the same point count.
    #[serde(default)]
    pub pts: Vec<(f32, f32)>,
    /// Color of the skin from this section to the next when it differs from the loft.
    #[serde(default)]
    pub color: Option<String>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub struct Station {
    /// Leading edge position.
    pub at: P3,
    pub chord: f32,
    /// Absolute thickness.
    pub t: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Control {
    pub name: String,
    /// Span fractions covered by the surface.
    pub span: (f32, f32),
    /// Chord fraction of the hinge line, at least 0.7.
    pub hinge: f32,
    #[serde(default = "range")]
    pub range: (f32, f32),
}

fn eight() -> usize {
    8
}
fn six() -> usize {
    6
}
fn three() -> usize {
    3
}
fn stroke() -> f32 {
    0.015
}
fn up() -> P3 {
    (0.0, 1.0, 0.0)
}
fn rails() -> Vec<f32> {
    vec![0.5, 1.0]
}
fn spacing() -> f32 {
    2.0
}
fn rail_r() -> (f32, f32) {
    (0.035, 0.025)
}
fn one_u() -> usize {
    1
}
fn one() -> f32 {
    1.0
}
fn one2() -> (f32, f32) {
    (1.0, 1.0)
}
fn two() -> f32 {
    2.0
}
fn fov() -> f32 {
    30.0
}
fn range() -> (f32, f32) {
    (-25.0, 25.0)
}
