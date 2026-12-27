//! Things and plants on the land. Everything in a square is merged into one mesh, coarser with the distance, and a coarse version of the near squares casts their shadows.

use super::facets::{Facets, Piece, Rgb, scaled};
use super::lost::{Fate, Loss, Lost};
use super::shapes::{self, Shape};
use super::tiles::{Builder, Square, Turning};
use super::trees::{Detail, Kind, Pose, fern, local};
use crate::settings;
use bevy::prelude::*;
use kazakiri_data::{Id, Library, Prop};
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_terrain::layout::Thing;
use kazakiri_terrain::noise::{Dice, noise, smooth};
use kazakiri_terrain::{GROVE, Terrain, Tree};
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

/// Finest and coarsest level of the squares. The finest one is finer than that of the ground, because the models near the camera have most triangles.
pub const FINEST: i32 = Square::FINEST - 1;
pub const COARSEST: i32 = 4;
/// Distances in metres within which squares are divided, for the levels from the second finest to the coarsest.
const REACH: [f64; 7] = [80.0, 110.0, 300.0, 950.0, 2300.0, 5000.0, 11_000.0];
/// Most plants of a grove that squares of the levels from -1 on show. Those that are left stand for the others with wider crowns.
const CROWD: [f64; 5] = [120.0, 24.0, 5.5, 2.0, 1.0];
/// Greatest factor by which a crown becomes wider.
const WIDEST: f64 = 4.0;
/// Height of a plant relative to its distance below which it is left out.
const LOWEST: f64 = 0.0011;
/// Size of a thing relative to its distance from which its finest and its second model are shown, and below which it is left out.
const FINE: f64 = 0.15;
const COARSE: f64 = 0.01;
const VISIBLE: f64 = 0.0012;
/// Coarsest level whose squares show parts that turn.
const TURNING: i32 = 0;
/// Level of the squares that cast shadows, and the distance that they cover, which is a little more than that of the shadows.
pub const SHADE_LEVEL: i32 = Square::FINEST;
const SHADE_REACH: f64 = 290.0;
/// Level whose plants cast shadows.
const SHADE_PLANTS: i32 = -1;
/// Size of what casts shadows relative to what is shown, so that coarse shapes stay inside the fine ones and cast no shadows on them.
const SHRUNK: f32 = 0.94;
/// Size of the smallest things that cast a shadow.
const SHADELESS: f32 = 0.45;
/// Seconds for one turn of a part that turns.
const TURN: f32 = 4.0;
/// Undergrowth in woods near the camera per square kilometre.
const FERNS: f64 = 30_000.0;

/// Distance from which on squares of a level are shown at the medium detail.
fn nearest(level: i32) -> f64 {
    if level <= FINEST { 0.0 } else { REACH[(level - FINEST - 1) as usize] }
}

/// Models and plants of a map, shared by the squares that are shown and those that cast shadows.
pub struct Stock {
    terrain: Arc<Terrain>,
    library: Arc<Library>,
    kinds: Vec<Kind>,
    /// Read in the background by the first square.
    shapes: OnceLock<BTreeMap<Id, Shape>>,
}

/// Plants of a grove that a level shows, with the factors for the width of their crowns.
type Selection = Vec<(Tree, f32)>;

impl Stock {
    pub fn new(terrain: Arc<Terrain>, library: Arc<Library>) -> Stock {
        let kinds = terrain.layout().plants.iter().map(|p| Kind::new(&p.value)).collect();
        Stock { terrain, library, kinds, shapes: OnceLock::new() }
    }

    fn shapes(&self) -> &BTreeMap<Id, Shape> {
        self.shapes.get_or_init(|| Shape::load_all(&self.library, self.terrain.layout().props.iter().map(|p| &p.id)))
    }

    /// What stands in the place of a thing now, with whether it has fallen in a direction.
    fn stands(&self, thing: &Thing, lost: &Lost) -> Option<(&Prop, &Shape, Option<f64>)> {
        let (other, fallen) = match lost.things.fate(thing.id) {
            None => (None, None),
            Some(Fate::Stands(id)) => (Some(id), None),
            Some(Fate::Lies(id, heading)) => (id.as_ref(), Some(*heading)),
            Some(Fate::Gone) => return None,
        };
        let used = &self.terrain.layout().props[thing.prop];
        let (id, prop) = match other {
            Some(id) => (id, &*self.library.props.get(id)?.value),
            None => (&used.id, &*used.value),
        };
        Some((prop, self.shapes().get(id)?, fallen))
    }

    /// Adds a thing with one of its models, whose own size may be changed.
    fn thing(&self, f: &mut Facets, thing: &Thing, corner: DVec2, look: (&Prop, &Shape, Option<f64>), level: usize, rotors: bool, size: Vec3) {
        let (prop, shape, fallen) = look;
        let (matrix, foot) = self.placed(thing, prop, shape, fallen);
        let matrix = matrix * Mat3::from_diagonal(size);
        let foot = local(foot, corner);
        let factors = shapes::factors(prop.tints.values().map(|t| (t.color, t.becomes[thing.tint as usize % t.becomes.len()])));
        let normals = matrix.inverse().transpose();
        shapes::add(f, &shape.levels[level], &factors, |p| foot + matrix * p, normals);
        if rotors {
            let faces: Vec<shapes::Face> = shape.rotors.iter().flat_map(shapes::resting).collect();
            shapes::add(f, &faces, &factors, |p| foot + matrix * p, normals);
        }
    }

    /// Matrix and world position that move the model of a thing to its place.
    fn placed(&self, thing: &Thing, prop: &Prop, shape: &Shape, fallen: Option<f64>) -> (Mat3, DVec3) {
        let scale = thing.scale.as_vec3();
        let turn = Mat3::from_rotation_y(-thing.heading as f32);
        let matrix = if prop.joint.is_some() {
            // Pieces of a line follow the ground, but their posts stay upright, so that neighbours meet.
            let rise = thing.lean.as_vec2();
            let shear = Mat3::from_cols(Vec3::new(1.0, rise.y, 0.0), Vec3::Y, Vec3::new(0.0, -rise.x, 1.0));
            turn * shear * Mat3::from_diagonal(Vec3::new(scale.x, scale.y, scale.z / rise.x.hypot(1.0)))
        } else {
            Mat3::from_quat(thing.attitude().as_quat()) * Mat3::from_diagonal(scale)
        };
        let Some(heading) = fallen else { return (matrix, thing.at) };
        let along = Vec3::new(heading.sin() as f32, 0.0, -heading.cos() as f32);
        let half = (turn.transpose() * along).abs().dot(shape.bounds * scale * Vec3::new(1.0, 0.0, 1.0));
        let height = shape.bounds.y * scale.y;
        if height < 3.0 * half {
            return (matrix * Mat3::from_diagonal(Vec3::new(1.06, 0.22, 1.06)), thing.at);
        }
        let tip = thing.at + (along * height).as_dvec3();
        let rise = (self.terrain.surface(tip.x, tip.z) - thing.at.y) as f32 / height;
        let lying = Quat::from_rotation_arc(Vec3::Y, (along + Vec3::Y * rise).normalize());
        // Arms and stays sink into the ground.
        (Mat3::from_quat(lying) * matrix, thing.at + DVec3::Y * half.min(height * 0.05) as f64)
    }

    /// Plants that a level shows of a grove, with `share` times as many as at the medium detail. Every kind keeps its share of the ground that the crowns cover.
    fn grove(&self, grove: [i32; 2], level: i32, share: f64) -> Selection {
        if level < -1 {
            return self.terrain.grove(grove, 1.0).map(|t| (t, 1.0)).collect();
        }
        let Some(crowd) = CROWD.get((level + 1) as usize).map(|c| c * share) else { return vec![] };
        let tall = |t: &Tree| t.height > nearest(level) * LOWEST;
        let mut part = if level <= 0 { 0.25 } else { 0.125 };
        let trees: Vec<Tree> = loop {
            let found: Vec<Tree> = self.terrain.grove(grove, part).filter(tall).collect();
            if part >= 1.0 || found.len() as f64 > crowd {
                break found;
            }
            part = (part * 4.0f64).min(1.0);
        };
        if trees.len() as f64 <= crowd {
            return trees.into_iter().map(|t| (t, 1.0)).collect();
        }
        let mut kinds: BTreeMap<usize, (Vec<Tree>, f64)> = BTreeMap::new();
        for tree in trees {
            let kind = kinds.entry(tree.plant).or_default();
            kind.1 += (tree.height * self.terrain.layout().plants[tree.plant].value.width).powi(2);
            kind.0.push(tree);
        }
        let covered: f64 = kinds.values().map(|k| k.1).sum();
        let mut chosen = vec![];
        for (mut trees, own) in kinds.into_values() {
            // Far away, a kind that covers little of the grove is left to the others.
            let most = ((crowd * own / covered).round() as usize).max((level < 2) as usize);
            if most == 0 {
                continue;
            }
            trees.sort_by(|a, b| a.rank.total_cmp(&b.rank));
            // The rank of the first plant that is left out is the share of those that remain.
            let mut kept = trees.get(most).map_or(part, |t| t.rank).max(1e-6);
            if self.kinds[trees[0].plant].is_row() {
                // Every second, fourth or eighth plant remains, and becomes as long as the gaps. Longer ones would reach far beyond the ends of their rows.
                kept = 2f64.powf(kept.log2().floor()).max(if level > 0 { 0.125 } else { 0.25 });
                let longer = kept.recip() as f32;
                chosen.extend(trees.into_iter().filter(|t| t.rank < kept).map(|t| (t, longer)));
                continue;
            }
            let wide = kept.recip().sqrt().min(WIDEST) as f32;
            chosen.extend(trees.into_iter().take(most).map(|t| (t, wide)));
        }
        chosen
    }

    /// Adds as many of the plants in a square as the given level shows, with crowns of the given width.
    fn plants(&self, f: &mut Facets, square: Square, level: i32, detail: Detail, share: f64, width: f32, lost: &Lost) {
        let corner = square.corner();
        let (low, high) = ((corner / GROVE).as_ivec2(), ((corner + square.side()) / GROVE).as_ivec2());
        for grove in (low.x..high.x).flat_map(|x| (low.y..high.y).map(move |z| [x, z])) {
            for (tree, wide) in self.grove(grove, level, share) {
                let kind = &self.kinds[tree.plant];
                match lost.trees.get(tree.id) {
                    Some(fall) => kind.draw(f, &Pose::fallen(&self.terrain, fall, corner), &tree, width, detail),
                    None => kind.draw(f, &Pose::standing(&tree, kind.has_trunk(), corner), &tree, wide * width, detail),
                }
            }
        }
    }
}

/// Model of a thing with a size that squares of a level show, if they show the thing at all.
fn choose(size: f32, level: i32, models: usize) -> Option<usize> {
    let share = size as f64 / nearest(level).max(1.0);
    let wanted = if level <= FINEST || share > FINE { 0 } else if share > COARSE { 1 } else { 2 };
    (share > VISIBLE && models > 0).then(|| wanted.min(models - 1))
}

fn size(thing: &Thing, shape: &Shape) -> f32 {
    shape.size * thing.scale.as_vec3().max_element()
}

/// What the squares show.
pub struct Cover {
    pub stock: Arc<Stock>,
    /// Color of the undergrowth in woods.
    pub floor: Rgb,
    pub detail: settings::Detail,
}

impl Cover {
    /// Adds undergrowth in woods, which is higher and darker than the grass of the ground.
    fn undergrowth(&self, f: &mut Facets, square: Square) {
        let terrain = &self.stock.terrain;
        let (corner, side) = (square.corner(), square.side());
        let mut dice = Dice::at(square.x as i64, square.z as i64, 31);
        for _ in 0..(FERNS * self.detail.share() * (side / 1000.0).powi(2)) as usize {
            let p = DVec2::new(dice.roll() as f64, dice.roll() as f64) * side;
            let (size, turn, luck, tone) = (dice.between(0.4, 0.9), dice.between(0.0, 6.0), dice.roll() as f64, dice.between(0.9, 1.5));
            let q = corner + p;
            // Plants hide the view exactly where they grow, so that this also leaves out roads, fields and bare ground.
            if terrain.woods(q) < 0.3 || luck >= smooth((noise(q / 17.0) - 0.25) / 0.4) || terrain.foliage(q).top == 0.0 {
                continue;
            }
            let slope = terrain.slope(q).as_vec2();
            let ground = Vec3::new(-slope.x, 1.0, -slope.y).normalize();
            fern(f, local(DVec3::new(q.x, terrain.ground(q.x, q.y), q.y), corner), ground, size, turn, scaled(self.floor, tone));
        }
    }
}

/// Plants by the level of the squares.
fn detail(level: i32) -> Detail {
    match level {
        ..=FINEST => Detail::Near,
        -2..=-1 => Detail::Middle,
        0 => Detail::Far,
        _ => Detail::Distant,
    }
}

impl Builder for Cover {
    fn piece(&self, square: Square, lost: &Lost) -> Piece {
        let mut f = Facets::default();
        let corner = square.corner();
        for thing in self.stock.terrain.layout().things_in(corner, square.side()) {
            let Some(look) = self.stock.stands(thing, lost) else { continue };
            let turns = !look.1.rotors.is_empty() && look.2.is_none();
            let Some(level) = choose(size(thing, look.1), square.level, look.1.levels.len()) else { continue };
            // Parts that turn have an entity of their own and need the finest model around them.
            let level = if turns && square.level <= TURNING { 0 } else { level };
            self.stock.thing(&mut f, thing, corner, look, level, level == 0 && !(turns && square.level <= TURNING), Vec3::ONE);
        }
        self.stock.plants(&mut f, square, square.level, detail(square.level), self.detail.share(), 1.0, lost);
        if square.level == FINEST {
            self.undergrowth(&mut f, square);
        }
        f.packed()
    }

    fn turning(&self, square: Square, lost: &Lost) -> Vec<Turning> {
        let layout = self.stock.terrain.layout();
        if square.level > TURNING || self.stock.shapes().values().all(|s| s.rotors.is_empty()) {
            return vec![];
        }
        let mut found = vec![];
        for thing in layout.things_in(square.corner(), square.side()) {
            let Some((prop, shape, None)) = self.stock.stands(thing, lost) else { continue };
            if shape.rotors.is_empty() || choose(size(thing, shape), square.level, shape.levels.len()).is_none() {
                continue;
            }
            let factors = shapes::factors(prop.tints.values().map(|t| (t.color, t.becomes[thing.tint as usize % t.becomes.len()])));
            let place = Transform { translation: local(thing.at, square.corner()), rotation: thing.attitude().as_quat(), scale: thing.scale.as_vec3() };
            for rotor in &shape.rotors {
                let mut f = Facets::default();
                shapes::add(&mut f, &rotor.faces, &factors, |p| p, Mat3::IDENTITY);
                found.push(Turning { piece: f.packed_about(Vec3::ZERO), rest: place * rotor.rest, axis: rotor.axis, rate: rotor.turn / TURN, phase: thing.id.0 as f32 * 2.4 });
            }
        }
        found
    }

    fn reach(&self, level: i32) -> Option<f64> {
        Some(nearest(level) * self.detail.distance())
    }

    fn touched(&self, level: i32, loss: Loss) -> Vec<DVec2> {
        match loss {
            Loss::Tree(tree) => {
                let shown = self.stock.grove(tree.id.grove, level, self.detail.share()).iter().any(|(t, _)| t.id == tree.id);
                if shown { vec![DVec2::new(tree.foot.x, tree.foot.z)] } else { vec![] }
            }
            Loss::Thing(id) => {
                let thing = self.stock.terrain.layout().thing(id);
                let whole = self.stock.stands(thing, &Lost::default());
                let shown = whole.is_some_and(|(_, shape, _)| choose(size(thing, shape), level, shape.levels.len()).is_some());
                if shown { vec![DVec2::new(thing.at.x, thing.at.z)] } else { vec![] }
            }
        }
    }

    fn height(&self, x: f64, z: f64) -> f64 {
        self.stock.terrain.surface(x, z)
    }
}

/// Coarse version of everything near the camera, which is invisible and casts shadows. It is the same at every distance, so that shadows do not change while the camera moves.
pub struct Shade {
    pub stock: Arc<Stock>,
    pub detail: settings::Detail,
}

impl Builder for Shade {
    fn piece(&self, square: Square, lost: &Lost) -> Piece {
        let mut f = Facets::default();
        if square.level == SHADE_LEVEL {
            for thing in self.stock.terrain.layout().things_in(square.corner(), square.side()) {
                if let Some(look) = self.stock.stands(thing, lost).filter(|l| size(thing, l.1) > SHADELESS && !l.1.levels.is_empty()) {
                    let level = 1.min(look.1.levels.len() - 1);
                    // The pieces of a line keep their length, so that light does not fall between them.
                    let size = if look.0.joint.is_some() { Vec3::new(SHRUNK * SHRUNK, SHRUNK, 1.0) } else { Vec3::splat(SHRUNK) };
                    self.stock.thing(&mut f, thing, square.corner(), look, level, level == 0, size);
                }
            }
            self.stock.plants(&mut f, square, SHADE_PLANTS, Detail::Middle, self.detail.share(), SHRUNK * SHRUNK, lost);
        }
        f.packed()
    }

    fn reach(&self, level: i32) -> Option<f64> {
        Some(if level > SHADE_LEVEL { SHADE_REACH } else { 0.0 })
    }

    fn touched(&self, level: i32, loss: Loss) -> Vec<DVec2> {
        let place = match loss {
            Loss::Tree(tree) => tree.foot,
            Loss::Thing(id) => self.stock.terrain.layout().thing(id).at,
        };
        if level == SHADE_LEVEL { vec![DVec2::new(place.x, place.z)] } else { vec![] }
    }

    fn follows_sight(&self) -> bool {
        false
    }

    fn height(&self, x: f64, z: f64) -> f64 {
        self.stock.terrain.surface(x, z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_data::Plant;
    use kazakiri_data::plant::Form;
    use kazakiri_terrain::Felled;

    fn stock(map: &str) -> Stock {
        let library = kazakiri_testing::library();
        let terrain = Terrain::new(&library.maps[&map.into()], &library).unwrap();
        Stock::new(Arc::new(terrain), Arc::new(library))
    }

    /// Grove in the middle of the planned wood of `test:grounds`, and one in its dense scrub.
    const WOOD: [i32; 2] = [3, -20];
    const SCRUB: [i32; 2] = [10, -24];

    #[test]
    fn fallen_trees_lie_in_the_direction_of_their_fall() {
        let stock = stock("test:archipelago");
        let terrain = &stock.terrain;
        // Trees that stand alone, so that nothing else rises above the ground around them.
        let alone = |t: &Tree| terrain.trees_near(t.foot.x, t.foot.z, t.height * 2.5).count() == 1;
        let trees: Vec<Tree> = terrain.trees_near(3246.0, 5013.0, 400.0).filter(alone).take(6).collect();
        assert_eq!(trees.len(), 6);
        for (n, tree) in trees.iter().enumerate() {
            let heading = n as f64;
            let mut felled = Felled::default();
            felled.fell(*tree, heading);
            let fallen = Lost { trees: felled, ..Lost::default() };
            let top = tree.foot + DVec3::new(heading.sin(), 0.0, -heading.cos()) * tree.height;
            for level in FINEST..=0 {
                let square = Square::at(level, DVec2::new(tree.foot.x, tree.foot.z));
                // Places in the mesh with their height above the ground.
                let points = |lost: &Lost| -> Vec<DVec3> {
                    let mut f = Facets::default();
                    stock.plants(&mut f, square, level, detail(level), 1.0, 1.0, lost);
                    let world = |p: Vec3| p.as_dvec3() + DVec3::new(square.corner().x, 0.0, square.corner().y);
                    f.corners().into_iter().map(world).map(|p| p.with_y(p.y - terrain.ground(p.x, p.z))).collect()
                };
                let distance = |p: &DVec3, to: DVec3| (p.x - to.x).hypot(p.z - to.z);
                let highest = |points: &[DVec3]| points.iter().filter(|p| distance(p, tree.foot) < tree.height * 1.2).map(|p| p.y).fold(0.0, f64::max);
                let lies = |points: &[DVec3]| points.iter().any(|p| distance(p, top) < 0.3 && (0.1..0.5).contains(&p.y));
                let (standing, fallen) = (points(&Lost::default()), points(&fallen));
                assert!((highest(&standing) - tree.height + 0.5).abs() < 0.1 && !lies(&standing), "level {level}: {:.1} m", highest(&standing));
                assert!(highest(&fallen) < tree.height * 0.3 && lies(&fallen), "level {level}: {:.1} m", highest(&fallen));
            }
        }
    }

    #[test]
    fn every_form_keeps_its_size_and_becomes_cheaper() {
        let tree = Tree { foot: DVec3::ZERO, height: 10.0, tone: 0.5, ..stock("test:grounds").terrain.grove(WOOD, 1.0).next().unwrap() };
        let forms = [Form::Cone, Form::Ball, Form::Spindle, Form::Umbrella, Form::Palm, Form::Column, Form::Loose, Form::Thicket, Form::Blades, Form::Trellis];
        for (form, trunk) in forms.into_iter().map(|f| (f, !matches!(f, Form::Thicket | Form::Blades | Form::Trellis))).chain([(Form::Ball, false)]) {
            let text = "name = 'Plant'\nform = 'cone'\nheight = ['5m', '10m']\nwidth = 0.6\ncrown = 0.2\nleaves = ['#2f4428', '#567a48']";
            let mut plant: Plant = toml::from_str(text).unwrap();
            (plant.form, plant.trunk) = (form, trunk.then(|| toml::from_str::<BTreeMap<String, _>>("t = '0.4m'").unwrap().remove("t").unwrap()));
            let kind = Kind::new(&plant);
            let counts = [(Detail::Near, 15..=46), (Detail::Middle, 6..=15), (Detail::Far, 3..=13), (Detail::Distant, 3..=8)].map(|(detail, allowed)| {
                let mut f = Facets::default();
                kind.draw(&mut f, &Pose::standing(&tree, trunk, DVec2::ZERO), &tree, 1.0, detail);
                let corners = f.corners();
                let top = corners.iter().map(|p| p.y).fold(0.0, f32::max);
                assert!((9.0..=10.0).contains(&top), "{form:?}, {detail:?}: {top:.1} m high");
                let wide = corners.iter().map(|p| p.xz().length()).fold(0.0, f32::max);
                assert!((2.0..=3.9).contains(&wide), "{form:?}, {detail:?}: {wide:.1} m from the middle");
                assert!(allowed.contains(&(corners.len() / 3)), "{form:?}, {detail:?}: {} triangles", corners.len() / 3);
                corners.len()
            });
            assert!(counts.is_sorted_by(|a, b| a >= b), "{form:?}: {counts:?}");
        }
    }

    #[test]
    fn distant_plants_are_few_and_cover_as_much_ground() {
        let stock = stock("test:grounds");
        let width = |t: &Tree| t.height * stock.terrain.layout().plants[t.plant].value.width;
        for (grove, crowded) in [(WOOD, false), (SCRUB, true)] {
            let all = stock.grove(grove, Square::FINEST, 1.0);
            let covered = |s: &Selection| s.iter().map(|(t, wide)| (width(t) * *wide as f64).powi(2)).sum::<f64>();
            for level in -1..=1 {
                let some = stock.grove(grove, level, 1.0);
                let most = CROWD[(level + 1) as usize];
                // Every kind keeps at least one plant, and none becomes narrower.
                assert!(some.len() as f64 <= most + stock.kinds.len() as f64, "{} plants at level {level}", some.len());
                assert!(some.iter().all(|(_, wide)| *wide >= 1.0 && (all.len() as f64 > most || *wide == 1.0)), "level {level}: {some:?}");
                if all.len() as f64 > most {
                    let share = covered(&some) / covered(&all);
                    assert!((0.5..1.7).contains(&share), "level {level} covers {share:.2} times as much");
                } else {
                    assert_eq!(some.len(), all.len());
                }
            }
            assert_eq!(all.len() > 30, crowded, "{} plants", all.len());
            assert!(stock.grove(grove, COARSEST, 1.0).is_empty());
        }
    }

    #[test]
    fn rows_stay_closed_at_a_distance() {
        let mut library = kazakiri_testing::library();
        library.plants.insert("test:vine".into(), kazakiri_testing::entry("name = 'Vine'\nform = 'trellis'\nheight = ['1.6m', '1.8m']\nwidth = 1.4\nleaves = ['#566b2c', '#86984a']"));
        library.surfaces.insert("test:vineyard".into(), kazakiri_testing::entry("name = 'Vineyard'\ncolors = ['#9a8a5c']\ngrowth.vines = { plant = 'test:vine', spacing = ['2.6m', '2.4m'] }"));
        let text = "name = 'Vineyard'\nsize = '8km'\ndepth = '40m'\n[layers.land]\ntype = 'plateau'\nat = [0, 0]\nradius = '2km'\nheight = '30m'\nblend = '500m'\n[areas.vines]\ncover = 'test:vineyard'\noutline = [[-400, -400], [400, -400], [400, 400], [-400, 400]]";
        let terrain = Terrain::new(&kazakiri_testing::entry(text), &library).unwrap();
        let stock = Stock::new(Arc::new(terrain), Arc::new(library));
        let length = |s: &Selection| s.iter().map(|(t, longer)| t.height * 1.4 * *longer as f64).sum::<f64>();
        let all = stock.grove([1, 1], Square::FINEST, 1.0);
        assert!(all.len() > 500, "{} vines", all.len());
        for level in -1..=1 {
            let some = stock.grove([1, 1], level, 1.0);
            assert!(some.len() < all.len() / 3 && (length(&some) / length(&all) - 1.0).abs() < 0.1, "level {level}: {} vines of {:.0} instead of {:.0} m", some.len(), length(&some), length(&all));
            assert!(some.iter().all(|(t, longer)| t.height * 1.4 * (*longer as f64) < 21.0), "level {level}");
        }
    }

    #[test]
    fn pieces_of_a_line_meet_on_a_slope() {
        let stock = stock("test:grounds");
        let layout = stock.terrain.layout();
        let end = |thing: &Thing, side: f64| {
            let prop = layout.prop(thing);
            let (matrix, foot) = stock.placed(thing, prop, &Shape::default(), None);
            let half = *prop.joint.unwrap() / 2.0 * side;
            [0.0, 2.0].map(|height| foot + (matrix * Vec3::new(0.0, height, half as f32)).as_dvec3())
        };
        let hedge: Vec<&Thing> = layout.things.iter().filter(|t| layout.props[t.prop].id.0 == "test:hedge").collect();
        let steepest = hedge.iter().map(|t| t.lean.x.abs()).fold(0.0, f64::max);
        assert!(hedge.len() > 50 && steepest > 0.05, "{} pieces, slope {steepest:.2}", hedge.len());
        let mut met = 0;
        for w in hedge.windows(2) {
            // The front of a piece touches the rear of the next one from the ground to the top.
            let gaps = [0, 1].map(|i| end(w[0], -1.0)[i].distance(end(w[1], 1.0)[i]));
            met += (gaps[0] < 0.01 && gaps[1] < 0.01) as usize;
        }
        assert!(met >= hedge.len() - 3, "{met} of {} joints are closed", hedge.len() - 1);
    }

    #[test]
    fn small_things_vanish_before_large_ones() {
        let farthest = |size: f32| (FINEST..=COARSEST).filter(|l| choose(size, *l, 3).is_some()).max().unwrap_or(-9);
        let (bench, house, church) = (farthest(0.9), farthest(7.0), farthest(14.0));
        assert!(bench < house && house < church, "levels {bench}, {house} and {church}");
        for size in [0.9, 7.0, 14.0] {
            let models: Vec<usize> = (FINEST..=COARSEST).filter_map(|l| choose(size, l, 3)).collect();
            assert!(models[0] == 0 && models.is_sorted(), "{models:?}");
        }
        assert_eq!((choose(7.0, 2, 1), choose(7.0, 0, 0)), (Some(0), None));
    }

    #[test]
    fn losses_change_what_stands_in_a_place() {
        let stock = stock("test:grounds");
        let layout = stock.terrain.layout();
        let highest = |thing: &Thing, losses: &[(Option<&str>, Option<f64>)]| -> Option<f32> {
            let mut lost = Lost::default();
            losses.iter().for_each(|(ruin, push)| lost.things.note(thing.id, ruin.map(Id::from), *push));
            let mut f = Facets::default();
            stock.thing(&mut f, thing, DVec2::ZERO, stock.stands(thing, &lost)?, 0, false, Vec3::ONE);
            Some(f.corners().iter().map(|p| p.y - thing.at.y as f32).fold(0.0, f32::max))
        };
        let of = |id: &str| layout.things.iter().find(|t| layout.props[t.prop].id.0 == id).unwrap();
        let (pole, wall) = (of("test:pole"), of("test:wall"));
        // A pole lies on the ground, and a wide thing is pressed flat.
        let whole = [pole, wall].map(|t| highest(t, &[]).unwrap());
        let fallen = [pole, wall].map(|t| highest(t, &[(None, Some(1.0))]).unwrap());
        assert!(fallen[0] < whole[0] * 0.3 && fallen[1] < whole[1] * 0.3 && whole[0] > 5.0, "{whole:?} became {fallen:?}");
        // A pole leaves nothing, and a wall a hedge, which can be run over in turn.
        assert_eq!(highest(pole, &[(None, None)]), None);
        let ruin = (Some("test:hedge"), None);
        let standing = highest(wall, &[ruin]).unwrap();
        assert!(highest(wall, &[ruin, (None, Some(1.0))]).unwrap() < standing * 0.3);
        assert_eq!(highest(wall, &[ruin, (None, None)]), None);
    }
}
