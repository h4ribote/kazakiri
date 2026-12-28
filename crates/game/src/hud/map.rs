//! Large map with north at the top: the land, contacts and own units, objectives, the reach of the chosen weapon, the place that it fires at and where its shells fall, and a cursor that chooses all of this.

use super::combat::{comrades, paint, state_lines, summary};
use super::shells::{self, next_impact, under_way};
use super::supply::hint;
use super::tactical::{Coast, Piece, bearings, diamond, listener, plot, symbol};
use super::vehicle::progress_line;
use super::{AMBER, BLUE, DIM, Frame, GRAY, GREEN, Goal, RED, WHITE, falling, mines, noise, scope, sonar, torpedo};
use crate::atlas::{area, pointed};
use crate::canvas::{Align, Canvas, LINE, area as room, turned, width};
use crate::chart::SEA;
use crate::combat::{known, target, warnings};
use crate::hands::Handling;
use crate::words::{bearing, degrees, distance};
use bevy::prelude::{Alpha, Color, Rect, Vec2};
use kazakiri_data::unit::Component;
use kazakiri_data::unit::component::{RadarRole, UNLIMITED};
use kazakiri_data::unit::{Class, Motion};
use kazakiri_sim::Unit;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_terrain::layout::NameKind;
use kazakiri_terrain::line::clip;

/// Distances from the middle to the edge of the map up to which roads are drawn as lines, and houses with their outline.
const ROADS: f64 = 9_000.0;
const HOUSES: f64 = 4_000.0;
/// Smallest side in metres of what counts as a house.
const HOUSE: f64 = 4.0;
/// Distance from the target within which own units are in danger.
const DANGER: f64 = 200.0;
/// Radius in units of the canvas from which a circle on the ground is drawn.
const NOTICED: f32 = 4.0;
/// The same for the name of such a circle.
const NAMED: f32 = 30.0;
/// Units of the canvas per metre from which every mine has its symbol instead of a point.
const SINGLE: f32 = 0.12;
/// Width of the map in units of the canvas from which its scale fits beside the keys.
const WIDE: f32 = 620.0;

const PAVED: Color = Color::srgb(0.62, 0.59, 0.50);
const WALLS: Color = Color::srgb(0.78, 0.62, 0.52);
const SHORE: Color = Color::srgba(0.62, 0.74, 0.58, 0.75);

/// The map as a surface for drawing, on which places in the world have their places.
struct Sheet<'a, 'f> {
    canvas: &'a mut Canvas,
    frame: &'a Frame<'f>,
    area: Rect,
    /// Names that are written already.
    names: Vec<Rect>,
}

fn flat(p: DVec3) -> DVec2 {
    DVec2::new(p.x, p.z)
}

/// Part of a line that lies within an area.
fn cut(area: Rect, a: Vec2, b: Vec2) -> Option<(Vec2, Vec2)> {
    let (start, end, low, high) = (a.as_dvec2(), b.as_dvec2(), area.min.as_dvec2(), area.max.as_dvec2());
    let across = |span, i: usize| clip(span, start[i], end[i], [low[i], high[i]]);
    across([0.0, 1.0], 0).and_then(|span| across(span, 1)).map(|span| span.map(|share| start.lerp(end, share).as_vec2()).into())
}

/// Round length for a scale: the largest of 1, 2 and 5 times a power of ten that is not longer than a limit.
fn rounded(longest: f64) -> f64 {
    let power = 10f64.powf(longest.log10().floor());
    [5.0, 2.0, 1.0].into_iter().map(|n| n * power).find(|l| *l <= longest).unwrap_or(power)
}

impl Sheet<'_, '_> {
    fn at(&self, place: DVec2) -> Vec2 {
        self.area.center() + self.frame.atlas.plot(place) * self.area.half_size()
    }

    /// Units of the canvas per metre.
    fn scale(&self) -> f32 {
        self.area.width() / 2.0 / self.frame.atlas.half as f32
    }

    /// Place on the canvas if it lies on the map.
    fn inside(&self, place: DVec2) -> Option<Vec2> {
        Some(self.at(place)).filter(|p| self.area.contains(*p))
    }

    fn line(&mut self, a: Vec2, b: Vec2, width: f32, color: Color) {
        if let Some((a, b)) = cut(self.area, a, b) {
            self.canvas.line(a, b, width, color);
        }
    }

    /// Circle around a place with a radius in metres.
    fn circle(&mut self, place: DVec2, radius: f64, width: f32, color: Color) {
        let (middle, radius) = (self.at(place), radius as f32 * self.scale());
        let steps = (radius.sqrt() * 6.0).clamp(16.0, 160.0) as usize;
        let corner = |i: usize| middle + turned(i as f32 / steps as f32 * std::f32::consts::TAU) * radius;
        (0..steps).for_each(|i| self.line(corner(i), corner(i + 1), width, color));
    }

    /// Writes beside a mark, at the side where there is room, unless another name is in the way. Tells whether it is written.
    fn name(&mut self, at: Vec2, gap: f32, size: f32, color: Color, text: &str) -> bool {
        let high = size * LINE * text.lines().count() as f32;
        for (place, align) in [(at + Vec2::new(gap, -high / 2.0), Align::Left), (at + Vec2::new(-gap, -high / 2.0), Align::Right), (at + Vec2::new(0.0, gap), Align::Center), (at + Vec2::new(0.0, -gap - high), Align::Center)] {
            let needed = room(place, align, size, text);
            if self.area.contains(needed.min) && self.area.contains(needed.max) && self.names.iter().all(|n| n.intersect(needed).is_empty()) {
                self.names.push(needed);
                self.canvas.text(place, align, size, color, text);
                return true;
            }
        }
        false
    }

    /// Lines of text on a dark ground at a corner of the map, given by the direction from its middle.
    fn note(&mut self, corner: Vec2, size: f32, lines: &[(Color, String)]) {
        let wide = lines.iter().map(|(_, t)| width(t, size)).fold(0.0, f32::max);
        let extent = Vec2::new(wide, lines.len() as f32 * size * LINE);
        let gap = Vec2::new(14.0, 11.0);
        let from = Vec2::new(if corner.x < 0.0 { self.area.min.x + gap.x } else { self.area.max.x - gap.x - extent.x }, if corner.y < 0.0 { self.area.min.y + gap.y } else { self.area.max.y - gap.y - extent.y });
        self.canvas.panel(from - Vec2::new(8.0, 5.0), from + extent + Vec2::new(8.0, 5.0), Color::srgba(0.0, 0.03, 0.05, 0.72));
        self.names.push(Rect::from_corners(from - Vec2::new(8.0, 5.0), from + extent + Vec2::new(8.0, 5.0)));
        for (i, (color, text)) in lines.iter().enumerate() {
            self.canvas.text(from + Vec2::Y * i as f32 * size * LINE, Align::Left, size, *color, text.clone());
        }
    }

    /// The picture of the land, and lines that stay sharp when it is magnified. They are drawn anew only when another piece of the land is shown.
    fn land(&mut self, coast: &mut Coast) {
        let bounds = self.frame.atlas.bounds();
        let edge = self.frame.session.world.terrain.half_size;
        let (from, to) = (bounds[0].max(DVec2::splat(-edge)), bounds[1].min(DVec2::splat(edge)));
        self.canvas.chart(self.area, Rect::from_corners(self.at(from), self.at(to)), self.frame.chart.part(edge, from, to), Color::srgb_from_array(SEA[1]));

        let (frame, area, piece) = (self.frame, self.area, Piece { area: self.area, bounds });
        let kept = coast.drawn.take().filter(|(shown, layer)| *shown == piece && layer.fits(self.canvas));
        let (_, layer) = kept.unwrap_or_else(|| (piece, self.canvas.keep(|canvas| Sheet { canvas, frame, area, names: vec![] }.outlines(coast))));
        self.canvas.lay(layer.clone());
        coast.drawn = Some((piece, layer));
    }

    /// Coasts, roads, houses and runways.
    fn outlines(&mut self, coast: &mut Coast) {
        let terrain = &self.frame.session.world.terrain;
        let [low, high] = self.frame.atlas.bounds();
        let half = self.frame.atlas.half;
        for line in coast.within((low + high) / 2.0, half * std::f64::consts::SQRT_2).to_vec() {
            let [a, b] = line.map(|p| self.at(p));
            self.line(a, b, 1.0, SHORE);
        }
        let layout = terrain.layout();
        if half < ROADS {
            for (road, piece) in layout.pieces_in(low, high).collect::<Vec<_>>() {
                let road = &layout.roads[road];
                let [a, b] = [piece, piece + 1].map(|i| self.at(flat(road.points[i].at)));
                let wide = (2.0 * road.half) as f32 * self.scale();
                self.line(a, b, wide.max(1.0), PAVED.with_alpha(if wide < 1.0 { 0.5 } else { 0.8 }));
            }
        }
        if half < HOUSES {
            let houses = layout.things_near((low + high) / 2.0, half * std::f64::consts::SQRT_2).flat_map(|t| layout.solids(t)).filter(|s| s.half.min_element() * 2.0 >= HOUSE);
            for solid in houses.collect::<Vec<_>>() {
                let (ahead, side) = (solid.ahead * solid.half.y, solid.ahead.perp() * solid.half.x);
                let corners = [ahead + side, ahead - side, -ahead - side, side - ahead].map(|d| self.at(solid.center + d));
                if corners.iter().all(|c| self.area.contains(*c)) {
                    self.canvas.fill(&corners, WALLS);
                }
            }
        }
        for strip in &terrain.strips {
            let along = DVec2::new(strip.heading.sin(), -strip.heading.cos()) * strip.half_length;
            let (a, b) = (self.at(flat(strip.center) - along), self.at(flat(strip.center) + along));
            self.line(a, b, ((2.0 * strip.half_width) as f32 * self.scale()).max(3.0), Color::srgb(0.72, 0.74, 0.76));
        }
    }

    /// Names of towns, airfields and places.
    fn places(&mut self) {
        let frame = self.frame;
        for name in &frame.session.world.terrain.layout().names {
            let Some(at) = self.inside(name.at) else { continue };
            let (gap, size, color) = match name.kind {
                NameKind::Town(radius) => ((radius as f32 * self.scale()).clamp(6.0, 40.0), 14.0, WHITE.with_alpha(0.85)),
                NameKind::Airfield => (12.0, 14.0, WHITE.with_alpha(0.85)),
                NameKind::Place => (5.0, 13.0, WHITE.with_alpha(0.65)),
            };
            self.name(at, gap, size, color, name.text.get(frame.language));
        }
    }

    /// Places of the open objectives with their areas. Those beyond the map stay at its edge.
    fn objectives(&mut self) {
        let frame = self.frame;
        let main = frame.goal.iter().map(|g| (g, AMBER, 7.0));
        let all: Vec<(&Goal, Color, f32)> = frame.others.iter().map(|g| (g, AMBER.with_alpha(0.7), 5.0)).chain(main).collect();
        for (goal, color, r) in all {
            if let Some(radius) = goal.radius {
                self.circle(flat(goal.at), radius, 1.4, color);
            }
            let at = self.at(flat(goal.at)).clamp(self.area.min + 12.0, self.area.max - 12.0);
            if self.names.iter().any(|n| n.contains(at)) {
                continue;
            }
            diamond(self.canvas, at, r, color);
            self.name(at, r + 5.0, 13.0, color, &summary(&goal.text, 13.0));
        }
    }

    fn mark(&mut self, at: Vec2, course: DVec3, class: Class, color: Color) {
        symbol(self.canvas, at, plot(course.with_y(0.0), 0.0, 1.0), class, color);
    }

    fn contacts(&mut self) {
        let (frame, now) = (self.frame, self.frame.session.world.time());
        let chosen = target(frame.session, frame.unit).map(|c| c.id);
        let mut all: Vec<_> = known(frame.session, frame.unit).collect();
        all.sort_by_key(|c| (Some(c.id) == chosen, c.hostile));
        for c in all {
            let Some(at) = self.inside(flat(c.at(now))) else { continue };
            let color = paint(c, now);
            self.mark(at, c.velocity, c.class, color);
            // The unit is somewhere within the circle, or was when it fired.
            if c.is_traced() {
                self.circle(flat(c.at(now)), 2.0 * c.error, 1.2, color);
            }
            if Some(c.id) == chosen {
                self.canvas.circle(at, 10.0, 1.8, color);
            }
            if falling::is_ballistic(frame, c) {
                self.name(at, 11.0, 12.0, color, frame.words.ballistic);
            }
            // Whoever commands a radar plane reads the way of a minute and the height of every aircraft.
            if frame.handling == Handling::Crew && c.class == Class::Aircraft {
                self.line(at, self.at(flat(scope::ahead(c, now))), 1.2, color);
                self.name(at, 11.0, 12.0, color, &distance(c.at(now).y));
            }
        }
    }

    /// Mines on the chart of the side, the edges of whole fields and the swept ways through them, with their names.
    fn mines(&mut self) {
        let chart = mines::chart(self.frame);
        for (middle, edge) in &chart.fields {
            let corners: Vec<Vec2> = edge.iter().map(|p| self.at(*p)).collect();
            mines::fence(&corners, self.at(*middle)).into_iter().for_each(|[a, b]| self.line(a, b, 1.6, mines::FIELD));
            let radius = edge.first().map_or(0.0, |p| p.distance(*middle)) as f32 * self.scale();
            // The name stands above the field.
            if let Some(at) = self.inside(*middle).map(|p| p - Vec2::Y * (radius + 10.0))
                && radius > NAMED
            {
                self.name(at, 6.0, 13.0, mines::FIELD, self.frame.words.minefield);
            }
        }
        for (sides, middle) in &chart.swept {
            sides.iter().flat_map(|side| side.windows(2)).for_each(|pair| self.line(self.at(pair[0]), self.at(pair[1]), 1.6, mines::SWEPT));
            let wide = sides[0][0].distance(sides[1][0]) as f32 * self.scale();
            if let Some(at) = self.inside(*middle).filter(|_| wide > 2.0 * NOTICED) {
                self.name(at, wide / 2.0 + 8.0, 12.0, mines::SWEPT, self.frame.words.swept);
            }
        }
        for (place, color) in chart.mines {
            let Some(at) = self.inside(flat(place)) else { continue };
            // From afar the symbols would cover each other.
            if self.scale() > SINGLE { self.mark(at, DVec3::ZERO, Class::Mine, color) } else { self.canvas.disc(at, 1.8, color) }
        }
    }

    /// Places at which ballistic missiles come down, with the seconds that are left.
    fn impacts(&mut self) {
        for impact in falling::impacts(self.frame) {
            self.circle(flat(impact.place), DANGER, 1.4, RED);
            let Some(at) = self.inside(flat(impact.place)) else { continue };
            for arm in [Vec2::new(7.0, 7.0), Vec2::new(7.0, -7.0)] {
                self.canvas.line(at - arm, at + arm, 2.2, RED);
            }
            self.name(at, 13.0, 14.0, RED, &format!("{:.0} s", impact.seconds.ceil()));
        }
    }

    /// How far the radars of a radar plane see, and the edges of the sectors in which they are blind.
    fn scope(&mut self, cover: &scope::Cover) {
        let own = flat(self.frame.position);
        cover.rings.iter().for_each(|ring| self.circle(own, ring.radius, 1.2, ring.color));
        cover.gaps.iter().flat_map(|(edges, _)| edges).for_each(|edge| self.line(self.at(own), self.at(own + *edge), 1.2, scope::BLIND));
    }

    /// The names of the circles and sectors.
    fn scope_names(&mut self, cover: &scope::Cover) {
        let (own, scale) = (flat(self.frame.position), self.scale());
        for ring in cover.rings.iter().filter(|r| r.radius as f32 * scale > NAMED) {
            // The name stands where the circle lies on the map and room is left, at best in the north.
            let on = |i: i32| own + DVec2::from_angle(f64::from(i) * 0.4 - std::f64::consts::FRAC_PI_2) * ring.radius;
            let _ = [0, 1, -1, 2, -2, 3, -3, 4, -4, 5, -5, 6, -6, 7, -7].into_iter().any(|i| self.inside(on(i)).is_some_and(|at| self.name(at, 5.0, 12.0, ring.color.with_alpha(0.8), ring.name)));
        }
        for (edges, middle) in &cover.gaps {
            // The name stands in the middle of the part of the sector that lies on the map.
            let from = self.at(own);
            if let Some((a, b)) = cut(self.area, from, from + (*middle * edges[0].length()).as_vec2() * self.scale()) {
                self.name(a.lerp(b, 0.6), 5.0, 12.0, scope::BLIND, self.frame.words.scope_blind);
            }
        }
    }

    /// Square around a place at which others are supplied.
    fn frame_around(&mut self, at: Vec2, color: Color) {
        let r = 9.0;
        self.canvas.path(&[at - r, at + Vec2::new(r, -r), at + r, at + Vec2::new(-r, r), at - r], 1.4, color);
    }

    /// Own units, with frames around those that supply others and around airfields that serve the side, torpedoes, and missiles without those in high arcs, which have lines of their own. The names of units that the player may take over or on which the mission depends are written.
    fn own(&mut self) {
        let frame = self.frame;
        let world = &frame.session.world;
        let flies = |u: &&Unit| u.alive() && u.side == frame.unit.side && u.launch.is_none_or(|l| l.lobbed.is_none()) && matches!(&u.kind.def.motion, Motion::Missile(m) if !m.stages.is_empty());
        for m in world.units().iter().filter(flies) {
            if let Some(at) = self.inside(flat(m.position)) {
                self.mark(at, m.velocity, Class::Missile, BLUE);
            }
        }
        for buoy in sonar::buoys(frame) {
            if let Some(at) = self.inside(flat(buoy.at)) {
                listener(self.canvas, at, &buoy);
            }
        }
        for t in torpedo::running(frame) {
            if let Some(at) = self.inside(flat(t.position)) {
                self.mark(at, t.velocity, Class::Torpedo, BLUE);
            }
        }
        for base in world.bases(frame.unit) {
            if let Some(at) = self.inside(flat(base)) {
                self.frame_around(at, BLUE);
            }
        }
        let next = frame.session.seat(1);
        for (unit, matters) in comrades(frame).into_iter().rev() {
            let Some(at) = self.inside(flat(unit.position)) else { continue };
            let color = if matters { BLUE } else { BLUE.with_alpha(0.65) };
            self.mark(at, unit.forward() * unit.velocity.length().max(0.01), unit.class(), color);
            if unit.is_supplier() {
                self.frame_around(at, color);
            }
            if next == Some(unit.id) {
                self.canvas.circle(at, 10.0, 1.4, color);
            }
            if matters {
                self.name(at, 13.0, 13.0, color, unit.label.get(frame.language));
            }
        }
        if let Some(at) = self.inside(flat(frame.position)) {
            if frame.handling != Handling::Aircraft {
                let view = frame.forward();
                let (angle, half) = (view.x.atan2(-view.z) as f32, frame.lens.half_width());
                for side in [-half, half] {
                    self.line(at + turned(angle + side) * 9.0, at + turned(angle + side) * 46.0, 1.0, WHITE.with_alpha(0.4));
                }
            }
            self.mark(at, frame.unit.forward() * frame.unit.velocity.length().max(2.0), frame.unit.class(), GREEN);
        }
    }

    /// Lines toward the radars that the unit hears.
    fn threats(&mut self) {
        let frame = self.frame;
        let from = self.at(flat(frame.position));
        for (role, degrees) in bearings(&warnings(frame.session, frame.unit), 0.0, 7.0) {
            let color = match role {
                RadarRole::Search => GREEN.with_alpha(0.5),
                RadarRole::Fire => AMBER,
                RadarRole::Seeker => frame.beat(RED),
            };
            let out = turned(degrees.to_radians() as f32);
            if let Some((a, b)) = cut(self.area, from + out * 16.0, from + out * self.area.width() * 2.0) {
                self.canvas.line(a, b, if role == RadarRole::Search { 1.0 } else { 2.0 }, color);
                self.name(b - out * 26.0, 4.0, 12.0, color, frame.words.radar(role));
            }
        }
    }

    /// Lines toward the jammers that disturb the radars of the unit, and the edges of the sector that its own jammer covers.
    fn noise(&mut self) {
        let frame = self.frame;
        let from = self.at(flat(frame.position));
        let toward = |degrees: f64| turned(degrees.to_radians() as f32);
        for direction in frame.session.world.jammed(frame.unit.id) {
            let out = toward(degrees(direction));
            if let Some((a, b)) = cut(self.area, from + out * 16.0, from + out * self.area.width() * 2.0) {
                // Dashes tell it from the line of a radar.
                let count = ((b - a).length() / 14.0) as i32;
                (0..count).for_each(|i| self.canvas.line(a + out * (i as f32 * 14.0), a + out * (i as f32 * 14.0 + 8.0), 2.0, WHITE));
                self.name(b - out * 26.0, 5.0, 12.0, WHITE, frame.words.noise);
            }
        }
        if let Some(edges) = noise::sector(frame) {
            edges.iter().for_each(|edge| self.line(from, from + toward(*edge) * self.area.width() * 2.0, 1.2, BLUE.with_alpha(0.6)));
            let middle = toward((edges[0] + edges[1]) / 2.0);
            if let Some((a, b)) = cut(self.area, from, from + middle * self.area.width() * 2.0) {
                self.name(a.lerp(b, 0.7), 5.0, 12.0, BLUE.with_alpha(0.8), frame.words.covered);
            }
        }
    }

    /// What the unit hears in the water: lines to the edge, which are thick where the source probably is, and ellipses around known places.
    fn sounds(&mut self) {
        for mark in sonar::marks(self.frame, self.frame.atlas.half * 8.0) {
            for ([a, b], wide) in mark.line.into_iter().map(|l| (l, 1.4)).chain(mark.likely.map(|l| (l, 3.4))) {
                self.line(self.at(a), self.at(b), wide, mark.color);
            }
            mark.ellipse.windows(2).for_each(|pair| self.line(self.at(pair[0]), self.at(pair[1]), 1.4, mark.color));
            if let Some(at) = mark.target.and_then(|p| self.inside(p)) {
                self.canvas.circle(at, 10.0, 1.8, mark.color.with_alpha(1.0));
            }
            if let Some((a, b)) = mark.line.and_then(|[a, b]| cut(self.area, self.at(a), self.at(b))) {
                self.name(b - (b - a).normalize_or_zero() * 26.0, 5.0, 12.0, mark.color.with_alpha(1.0), mark.name);
            }
        }
    }

    /// Reach of the chosen weapon, the place that it is laid on with the spread that is expected there, and own units that are too near to it.
    fn aim(&mut self) {
        let frame = self.frame;
        let Some(weapon) = frame.selection.component(&frame.roles) else { return };
        let (shortest, longest) = match &frame.unit.kind.equipment[weapon].spec {
            Component::Launcher(l) => (*l.range[0], *l.range[1]),
            Component::Gun(g) => (0.0, *g.range),
            _ => return,
        };
        let own = flat(frame.position);
        if longest < UNLIMITED {
            self.circle(own, longest, 1.4, GREEN.with_alpha(0.55));
        }
        if shortest as f32 * self.scale() > NOTICED {
            self.circle(own, shortest, 1.2, GREEN.with_alpha(0.4));
        }
        if let Some(at) = frame.unit.spot.and_then(|spot| self.inside(flat(spot))) {
            for d in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
                self.canvas.line(at + d * 4.0, at + d * 13.0, 2.2, AMBER);
            }
            self.canvas.circle(at, 8.0, 1.8, AMBER);
        }
        let Some((goal, arc)) = goal(frame).zip(frame.lay.and_then(|l| l.arc)) else { return };
        let (from, to) = (self.at(own), self.at(flat(goal)));
        self.line(from, to, 1.0, AMBER.with_alpha(0.45));
        if arc.radius as f32 * self.scale() > NOTICED {
            self.circle(flat(goal), arc.radius, 1.4, AMBER);
        }
        for unit in endangered(frame) {
            if let Some(at) = self.inside(flat(unit.position)) {
                self.canvas.circle(at, 12.0, 2.4, frame.beat(AMBER));
            }
        }
    }

    /// Own shells on their way and the places where the last ones have come down.
    fn shells(&mut self) {
        let (frame, now) = (self.frame, self.frame.session.world.time());
        for (place, time) in &frame.shells.fallen {
            let Some(at) = self.inside(flat(*place)) else { continue };
            let color = WHITE.with_alpha((1.0 - (now - time) / shells::SHOWN).max(0.25) as f32);
            for arm in [Vec2::new(4.0, 4.0), Vec2::new(4.0, -4.0)] {
                self.canvas.line(at - arm, at + arm, 1.8, color);
            }
        }
        for shell in under_way(frame.session) {
            let (at, back) = (self.at(flat(shell.position)), plot(shell.velocity.with_y(0.0), 0.0, 1.0).normalize_or_zero() * 11.0);
            self.line(at - back, at, 2.0, BLUE);
        }
    }

    fn cursor(&mut self) {
        let at = self.at(self.frame.atlas.point());
        for d in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
            self.line(at + d * 5.0, at + d * 17.0, 1.8, WHITE);
        }
    }

    /// Distance, bearing and height of the place under the cursor, and the kind of a contact there.
    fn readout(&mut self) {
        let frame = self.frame;
        let (place, terrain) = (frame.atlas.point(), &frame.session.world.terrain);
        let at = self.at(place);
        let height = terrain.ground(place.x, place.y);
        let way = DVec3::new(place.x, 0.0, place.y) - frame.position.with_y(0.0);
        let mut text = format!("{}  {}\n{height:.0} m", distance(way.length()), bearing(way));
        if let Some(contact) = pointed(frame.session, frame.unit, frame.atlas, self.area.width()) {
            self.canvas.circle(at, 17.0, 1.4, WHITE);
            text = format!("{}\n{text}", sonar::contact(frame, contact));
            if contact.class == Class::Aircraft {
                text = format!("{text}\n{}", scope::flight(contact, frame.session.world.time()));
            }
        }
        let size = 13.0;
        let extent = room(Vec2::ZERO, Align::Left, size, &text).size();
        // It changes the side before it leaves the map.
        let side = |place: f32, extent: f32, end: f32| if place + 20.0 + extent > end { place - 20.0 - extent } else { place + 20.0 };
        let corner = Vec2::new(side(at.x, extent.x, self.area.max.x - 10.0), side(at.y, extent.y, self.area.max.y - 10.0));
        self.canvas.panel(corner - 5.0, corner + extent + 5.0, Color::srgba(0.0, 0.03, 0.05, 0.78));
        self.names.push(Rect::from_corners(corner - 5.0, corner + extent + 5.0));
        self.canvas.text(corner, Align::Left, size, WHITE, text);
    }

    fn scale_bar(&mut self) {
        let length = rounded(self.frame.atlas.half * 0.5);
        let wide = length as f32 * self.scale();
        let right = self.area.max - Vec2::new(16.0, if self.area.width() > WIDE { 16.0 } else { 60.0 });
        let left = right - Vec2::X * wide;
        self.canvas.path(&[left - Vec2::Y * 6.0, left, right, right - Vec2::Y * 6.0], 1.8, WHITE);
        let text = if length < 1000.0 { format!("{length:.0} m") } else { format!("{:.0} km", length / 1000.0) };
        let at = Vec2::new((left.x + right.x) / 2.0, right.y - 20.0);
        self.names.push(room(at, Align::Center, 13.0, &text).union(Rect::from_corners(left - 6.0, right + 6.0)));
        self.canvas.text(at, Align::Center, 13.0, WHITE, text);
        let north = Vec2::new(self.area.max.x - 18.0, self.area.min.y + 14.0);
        self.canvas.text(north, Align::Center, 15.0, GREEN, self.frame.words.north);
        self.canvas.fill(&[north + Vec2::new(-5.0, 28.0), north + Vec2::new(0.0, 18.0), north + Vec2::new(5.0, 28.0)], GREEN);
    }
}

/// Place that the chosen weapon is laid on. The line of sight of the player does not count while the map is open.
fn goal(frame: &Frame) -> Option<DVec3> {
    let lay = frame.lay?;
    (!frame.show.large_map || lay.target.is_some() || frame.unit.spot.is_some()).then_some(lay.at?)
}

/// Own units near the place that a shell in a high arc goes to.
fn endangered<'a>(frame: &'a Frame) -> Vec<&'a Unit> {
    let Some(goal) = goal(frame).filter(|_| frame.lay.is_some_and(|l| l.arc.is_some())) else { return vec![] };
    let own = (frame.position.distance(goal) < DANGER).then_some(frame.unit);
    comrades(frame).into_iter().map(|(u, _)| u).filter(|u| u.position.distance(goal) < DANGER).chain(own).collect()
}

/// What the player has to know of fire in high arcs: the time of flight and the spread of the next shot, the shells under way, and own units that are in danger.
pub fn report(frame: &Frame) -> Vec<(Color, String)> {
    let mut lines = vec![];
    if let Some(arc) = goal(frame).and(frame.lay).and_then(|l| l.arc) {
        lines.push((DIM, frame.words.flight(arc.time, arc.radius)));
    }
    if let Some((count, seconds)) = next_impact(frame.session) {
        lines.push((WHITE, frame.words.volley(seconds, count)));
    }
    if !endangered(frame).is_empty() {
        lines.push((frame.beat(AMBER), frame.words.friends_near.to_string()));
    }
    lines
}

pub fn draw(canvas: &mut Canvas, frame: &Frame, coast: &mut Coast) {
    let area = area(canvas.size, frame.handling);
    let mut sheet = Sheet { canvas, frame, area, names: vec![] };
    sheet.land(coast);
    let cover = scope::cover(frame);
    sheet.scope(&cover);

    // What the corners hold keeps its room free of names.
    let mut lines: Vec<(Color, String)> = falling::warning(frame).into_iter().chain(noise::warning(frame)).map(|w| (w.color, w.text)).collect();
    let weapon: Vec<(Color, String)> = frame.selection.component(&frame.roles).map(|w| state_lines(frame, w)).into_iter().flatten().collect();
    lines.extend(weapon);
    lines.extend(progress_line(frame).map(|text| (AMBER, text)));
    lines.extend(report(frame));
    lines.extend(torpedo::lines(frame));
    lines.extend(scope::report(frame));
    lines.extend(frame.selection.component(&frame.roles).and_then(|w| hint(frame, w)));
    if !lines.is_empty() {
        sheet.note(Vec2::new(-1.0, -1.0), 16.0, &lines);
    }
    sheet.scale_bar();
    sheet.note(Vec2::new(-1.0, 1.0), 12.0, &frame.words.map_keys(frame.handling, frame.piloting).lines().map(|l| (GRAY, l.to_string())).collect::<Vec<_>>());

    sheet.readout();

    sheet.mines();
    sheet.impacts();
    sheet.aim();
    sheet.scope_names(&cover);
    sheet.objectives();
    sheet.threats();
    sheet.noise();
    sheet.sounds();
    sheet.contacts();
    sheet.own();
    sheet.places();
    sheet.shells();
    sheet.cursor();
    let corners = [area.min, Vec2::new(area.max.x, area.min.y), area.max, Vec2::new(area.min.x, area.max.y), area.min];
    canvas.path(&corners, 1.6, DIM);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_end_at_the_edge() {
        let area = Rect::new(10.0, 20.0, 110.0, 120.0);
        assert_eq!(cut(area, Vec2::new(-50.0, 50.0), Vec2::new(60.0, 50.0)), Some((Vec2::new(10.0, 50.0), Vec2::new(60.0, 50.0))));
        assert_eq!(cut(area, Vec2::new(30.0, 30.0), Vec2::new(60.0, 50.0)), Some((Vec2::new(30.0, 30.0), Vec2::new(60.0, 50.0))));
        assert_eq!(cut(area, Vec2::new(0.0, 0.0), Vec2::new(0.0, 200.0)), None);
        assert_eq!(cut(area, Vec2::new(-90.0, 60.0), Vec2::new(60.0, -90.0)), None, "it passes the corner");
    }

    #[test]
    fn scales_have_round_lengths() {
        assert_eq!([150.0, 700.0, 1000.0, 4999.0, 23_000.0].map(rounded), [100.0, 500.0, 1000.0, 2000.0, 20_000.0]);
    }
}
