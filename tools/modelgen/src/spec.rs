//! Text format of a model. Axes: +X right, +Y up, +Z aft, in metres and degrees.

use serde::Deserialize;
use std::collections::BTreeMap;

pub type P3 = (f32, f32, f32);

/// sRGB colors by name.
pub type Palette = BTreeMap<String, (u8, u8, u8)>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub name: String,
    /// Name of another definition of which this one is a variant.
    /// Entries of `palette`, `alpha`, `prefabs`, `buildings`, `openings` and `views` then replace those with the same name or are added, `parts` are added, and `paints` and `far` replace all others when they are given.
    #[serde(default)]
    pub extends: Option<String>,
    /// Parts of the extended definition that a variant leaves out wherever they occur, by their name or by the prefab that a group uses.
    #[serde(default)]
    pub without: Vec<String>,
    /// Names of files of the type `Shared`, whose entries this definition can use as if they were its own.
    #[serde(default)]
    pub include: Vec<String>,
    #[serde(default)]
    pub palette: Palette,
    /// Opacity of translucent palette colors; others are opaque.
    #[serde(default)]
    pub alpha: BTreeMap<String, f32>,
    /// Reusable part lists referenced by `Group(use: "name")`.
    #[serde(default)]
    pub prefabs: BTreeMap<String, Vec<Part>>,
    /// Buildings to which others refer with `like`.
    #[serde(default)]
    pub buildings: BTreeMap<String, Building>,
    /// Windows and doors of buildings.
    #[serde(default)]
    pub openings: BTreeMap<String, Opening>,
    #[serde(default)]
    pub parts: Vec<Part>,
    /// Simple parts that stand for the model at greater distances, one list per level from near to far; those of a `Building` are added by themselves.
    /// The color `near` takes on what the near model shows at the same place.
    #[serde(default)]
    pub far: Vec<Vec<Part>>,
    /// Stands in the ground at y = 0, so that faces that look down from below it are left out.
    #[serde(default)]
    pub grounded: bool,
    /// Axes along which pieces of a wall or a fence join end to end; their levels of detail leave out the faces at both ends.
    #[serde(default)]
    pub open: Vec<Axis>,
    #[serde(default)]
    pub paints: Option<Vec<Paint>>,
    #[serde(default)]
    pub views: Vec<View>,
    /// Definitions that parts of the type `Model` place, by their name and colors.
    #[serde(skip)]
    pub models: BTreeMap<String, Model>,
}

/// Name under which a placed definition with its own colors is kept.
pub fn placed(model: &str, palette: &Palette) -> String {
    format!("{model} {palette:?}")
}

/// Entries for several definitions; those with the same name in a definition take precedence.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shared {
    #[serde(default)]
    pub palette: Palette,
    #[serde(default)]
    pub alpha: BTreeMap<String, f32>,
    #[serde(default)]
    pub prefabs: BTreeMap<String, Vec<Part>>,
    #[serde(default)]
    pub buildings: BTreeMap<String, Building>,
    #[serde(default)]
    pub openings: BTreeMap<String, Opening>,
}

/// House of one or more wings, whose walls, roofs and fittings follow from a few numbers and which derives its levels of detail by itself.
/// Entries that are left out come from the building that `like` names, or have the default given here.
#[derive(Deserialize, Clone, Default)]
#[serde(deny_unknown_fields, default)]
pub struct Building {
    pub name: String,
    /// Entry of `buildings`.
    pub like: Option<String>,
    /// Changes everything that is left to chance.
    pub seed: Option<u32>,
    /// Pieces of the footprint, which may overlap; openings that one of them would cover on another are left out.
    pub wings: Option<Vec<Wing>>,
    /// Height of the lowest floor above the ground, 0.3 by default.
    pub base: Option<f32>,
    /// Depth of the walls in the ground, 1 by default.
    pub depth: Option<f32>,
    /// Heights of the floors from the lowest up, one of 2.8 by default.
    pub floors: Option<Vec<f32>>,
    /// Color of the walls, `wall` by default.
    pub wall: Option<String>,
    pub roof: Option<Roof>,
    pub tiles: Option<Tiles>,
    /// Openings of all sides that have no list of their own.
    pub rhythm: Option<Rhythm>,
    /// Foot of the walls, with its height above the ground.
    pub plinth: Option<Band>,
    /// Band at every floor above the lowest.
    pub belt: Option<Band>,
    /// Band under the eaves, or around the top of a parapet.
    pub cornice: Option<Band>,
    pub corners: Option<Corners>,
    /// Spots of other colors on the walls.
    pub patches: Option<Vec<Patches>>,
    pub chimneys: Option<Vec<Chimney>>,
    pub stairs: Option<Vec<Stairs>>,
    /// Triangles up to which the first level of detail shows openings, balconies and awnings, the largest first; by default 60 and 12 more for every further wing.
    pub budget: Option<usize>,
}

/// Openings of a side: one list per floor from the lowest up, with names of openings from left to right as seen from outside, evenly spread over the free length of the wall.
/// An empty name leaves a gap, and a list beyond the last floor belongs to the gable.
pub type Rows = Vec<Vec<String>>;

/// Rectangle of the footprint between two values of X and of Z, or any convex outline in (x, z).
#[derive(Deserialize, Clone, Default)]
#[serde(deny_unknown_fields, default)]
pub struct Wing {
    pub x: (f32, f32),
    pub z: (f32, f32),
    pub outline: Vec<(f32, f32)>,
    /// These replace the entries of the building.
    pub base: Option<f32>,
    pub floors: Option<Vec<f32>>,
    pub wall: Option<String>,
    pub roof: Option<Roof>,
    /// Openings toward -Z, +Z, -X and +X.
    pub front: Option<Rows>,
    pub back: Option<Rows>,
    pub left: Option<Rows>,
    pub right: Option<Rows>,
    /// Openings of the sides of an outline, the first of which runs from the first to the second point.
    pub edges: Vec<Rows>,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Front,
    Back,
    Left,
    Right,
}

/// Roof with its pitch in degrees and its overhang beyond the walls at the eaves and at the gables.
#[derive(Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub enum Roof {
    /// Two slopes with the ridge along X or Z, by default along the longer side.
    Gable {
        #[serde(default = "pitch")]
        pitch: f32,
        #[serde(default)]
        along: Option<Axis>,
        #[serde(default = "eaves")]
        eaves: f32,
        #[serde(default = "verge")]
        verge: f32,
    },
    /// Slopes from every side; over an outline they meet in one point.
    Hip {
        #[serde(default = "pitch")]
        pitch: f32,
        #[serde(default = "eaves")]
        eaves: f32,
    },
    /// One slope that rises toward a side.
    Shed {
        #[serde(default = "shed_pitch")]
        pitch: f32,
        high: Side,
        #[serde(default = "verge")]
        eaves: f32,
        #[serde(default = "verge")]
        verge: f32,
    },
    /// Level deck behind a parapet.
    Flat {
        #[serde(default = "parapet")]
        parapet: f32,
    },
}

/// Look of all roofs of a building.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields, default)]
pub struct Tiles {
    pub color: String,
    /// Colors of the edges and of the underside.
    pub edge: String,
    pub under: String,
    /// Color of the deck and of the top of the parapet of flat roofs.
    pub deck: String,
    pub coping: String,
    pub thick: f32,
    /// Raised line of tiles along ridges and hips.
    pub ridge: Option<String>,
    /// Color of stripes down the slopes and the distance between them, of which each covers about a quarter.
    pub lines: Option<(String, f32)>,
    /// Color and number of repaired spots.
    pub patches: Option<(String, usize)>,
}

/// Openings at a regular distance, each drawn from the list.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Rhythm {
    pub step: f32,
    pub of: Vec<String>,
}

/// Strip around the walls; a height of 0 leaves it out.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Band {
    pub color: String,
    pub height: f32,
    pub out: f32,
}

/// Stones that alternate between long and short at the corners of the walls.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Corners {
    pub color: String,
    /// Longer and shorter length.
    pub length: (f32, f32),
    pub height: f32,
    /// Distance from one stone to the next; the default leaves no gap.
    #[serde(default)]
    pub step: Option<f32>,
    /// Lays them only at both ends of the front.
    #[serde(default)]
    pub front: bool,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Patches {
    pub color: String,
    pub count: usize,
    /// Largest width and height of a spot, or of each stone of a group.
    pub size: (f32, f32),
    /// Number of stones that each spot shows in rows of two, as where plaster has come off; 1 is a single irregular spot.
    #[serde(default = "one_u")]
    pub stones: usize,
    /// Share of the wall, measured from the ground, in which they lie.
    #[serde(default = "one")]
    pub below: f32,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Chimney {
    /// Position in (x, z).
    pub at: (f32, f32),
    #[serde(default = "chimney")]
    pub size: (f32, f32),
    /// Height above the roof at this place.
    #[serde(default = "one")]
    pub over: f32,
    pub color: String,
    pub cap: String,
}

/// Solid stairs along a wall up to a floor, with a landing at their end.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Stairs {
    /// Number of the wing, from 0.
    #[serde(default)]
    pub wing: usize,
    pub side: Side,
    /// Distances from the left end of the side as seen from outside: foot of the stairs, their head, and far end of the landing.
    pub from: f32,
    pub to: f32,
    pub end: f32,
    /// Number of the floor, from 0.
    #[serde(default = "one_u")]
    pub floor: usize,
    #[serde(default = "one")]
    pub width: f32,
    pub color: String,
    /// Color and height of a low wall on the outer side.
    #[serde(default)]
    pub rail: Option<(String, f32)>,
}

/// Window or door that is sunk into a wall.
/// Entries that are left out come from the opening that `like` names, or have the default given here.
#[derive(Deserialize, Clone, Default)]
#[serde(deny_unknown_fields, default)]
pub struct Opening {
    pub like: Option<String>,
    /// Width and height.
    pub size: Option<(f32, f32)>,
    /// Lower edge above the floor, 0 by default.
    pub at: Option<f32>,
    /// Height of the arch at the top, which is part of the height; none by default.
    pub arch: Option<f32>,
    /// Distance of the fill behind the wall, 0.16 by default.
    pub depth: Option<f32>,
    /// Color of what closes the opening.
    pub fill: Option<String>,
    /// Color of the sides of the opening, that of the wall by default.
    pub reveal: Option<String>,
    pub panes: Option<Panes>,
    /// Color and width of a flat frame on the wall.
    pub surround: Option<(String, f32)>,
    /// Color of a ledge below.
    pub sill: Option<String>,
    /// Color of open shutters on both sides.
    pub shutters: Option<String>,
    pub balcony: Option<Balcony>,
    pub awning: Option<Awning>,
    /// Color of steps from the ground, which only openings of the lowest floor have.
    pub steps: Option<String>,
    /// Prefab that faces -Z, placed with its origin on the wall in the middle of the lower edge.
    pub fit: Option<String>,
    /// Another opening that takes its place with a chance between 0 and 1.
    pub or: Option<(String, f32)>,
}

/// Evenly divided panels on the fill of an opening.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Panes {
    pub color: String,
    /// Columns and rows.
    pub count: (usize, usize),
    /// Width of the frame around and between them.
    #[serde(default = "border")]
    pub border: f32,
    /// Shares of the height between which they lie.
    #[serde(default = "whole")]
    pub part: (f32, f32),
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Balcony {
    pub color: String,
    pub out: f32,
    /// Length beyond the opening on each side.
    #[serde(default = "beyond")]
    pub over: f32,
    /// Color of the railing.
    pub rail: String,
    /// Distance between its bars; 0 makes it a solid wall.
    #[serde(default = "bars")]
    pub bars: f32,
}

/// Slanted cover above an opening.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Awning {
    pub color: String,
    pub out: f32,
    pub drop: f32,
    #[serde(default = "beyond")]
    pub over: f32,
    /// Color and number of stripes.
    #[serde(default)]
    pub stripes: Option<(String, usize)>,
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
    Building(Box<Building>),
    /// Another definition, found like one that is extended, to look at several models together.
    Model {
        model: String,
        #[serde(default)]
        at: P3,
        /// Turned clockwise as seen from above, in degrees.
        #[serde(default)]
        heading: f32,
        /// Shows a level of detail instead of the near model.
        #[serde(default)]
        level: usize,
        /// Colors that replace those of the model.
        #[serde(default)]
        palette: Palette,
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
            Part::Building(b) => b.name == wanted,
            Part::Model { model, .. } => model == wanted,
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

impl Default for Tiles {
    fn default() -> Self {
        let color = |name: &str| String::from(name);
        Tiles { color: color("roof"), edge: color("roof_edge"), under: color("eave"), deck: color("deck"), coping: color("coping"), thick: 0.14, ridge: None, lines: None, patches: None }
    }
}

fn pitch() -> f32 {
    20.0
}
fn shed_pitch() -> f32 {
    12.0
}
fn eaves() -> f32 {
    0.4
}
fn verge() -> f32 {
    0.2
}
fn parapet() -> f32 {
    0.5
}
fn chimney() -> (f32, f32) {
    (0.6, 0.6)
}
fn border() -> f32 {
    0.07
}
fn whole() -> (f32, f32) {
    (0.0, 1.0)
}
fn beyond() -> f32 {
    0.3
}
fn bars() -> f32 {
    0.3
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
