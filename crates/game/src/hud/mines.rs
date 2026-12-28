//! What the chart of the own side tells of mines: every single one, the edges of whole fields, and the swept ways through them.

use super::{BLUE, Frame, RED};
use bevy::prelude::{Color, Vec2};
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::mines::way;
use kazakiri_terrain::line::nearest;

/// Distance in metres between the corners of the edge of a field.
const CORNER: f64 = 120.0;

/// Mines and fields of the chart, for the round display as well as for the large map.
#[derive(Default)]
pub struct Chart {
    /// Places of the mines with the color of their side.
    pub mines: Vec<(DVec3, Color)>,
    /// Edges of the fields, as closed lines around their middle.
    pub fields: Vec<(DVec2, Vec<DVec2>)>,
    /// Both sides of every swept way, with a point in the middle of it that lies in its field.
    pub swept: Vec<([Vec<DVec2>; 2], DVec2)>,
}

/// Color of the edges of fields, which no objective and no unit has, and of swept ways.
pub const FIELD: Color = Color::srgb(1.0, 0.56, 0.44);
pub const SWEPT: Color = BLUE;

/// Length of a dash of the edge of a field, of the gap behind it and of its tooth, in units of the canvas.
const DASH: f32 = 9.0;
const BREAK: f32 = 5.0;
const TOOTH: f32 = 5.0;

/// Edge of a field as both displays draw it, from its corners on the canvas: dashes with a tooth each that points inward, which tells it from the plain circle of an objective.
pub fn fence(corners: &[Vec2], middle: Vec2) -> Vec<[Vec2; 2]> {
    let mut all = vec![];
    // Way along the edge at which the next dash begins, counted from the present corner.
    let mut next = 0.0;
    for pair in corners.windows(2) {
        let (way, along) = (pair[1] - pair[0], (pair[1] - pair[0]).normalize_or_zero());
        while next < way.length() {
            let from = pair[0] + along * next;
            let half = from + along * DASH / 2.0;
            all.extend([[from, from + along * DASH], [half, half + (middle - half).normalize_or_zero() * TOOTH]]);
            next += DASH + BREAK;
        }
        next -= way.length();
    }
    all
}

/// Line beside another one at a distance, to the right if it is positive. Its corners lie where the sides of both pieces meet.
fn beside(line: &[DVec2], distance: f64) -> Vec<DVec2> {
    let ways: Vec<DVec2> = line.windows(2).map(|w| (w[1] - w[0]).normalize_or(DVec2::X)).collect();
    let corner = |i: usize| {
        let (before, after) = (ways[i.saturating_sub(1).min(ways.len() - 1)], ways[i.min(ways.len() - 1)]);
        let out = (before.perp() + after.perp()).normalize_or(after.perp());
        // The longer way out at a sharp bend has an end.
        line[i] + out * distance / out.dot(after.perp()).max(0.5)
    };
    if ways.is_empty() { vec![] } else { (0..line.len()).map(corner).collect() }
}

/// Everything that the side of the player's unit knows without having found it.
pub fn chart(frame: &Frame) -> Chart {
    let world = &frame.session.world;
    let mission = &world.mission().mission;
    let mut chart = Chart { mines: world.charted(frame.unit.id).map(|m| (m.at, if m.own { BLUE } else { RED })).collect(), ..Chart::default() };
    for field in world.known_fields(frame.unit.id) {
        let middle = DVec2::from(field.at.xz());
        let corners = (std::f64::consts::TAU * *field.radius / CORNER).clamp(24.0, 160.0) as usize;
        let edge = (0..=corners).map(|i| middle + DVec2::from_angle(i as f64 / corners as f64 * std::f64::consts::TAU) * *field.radius);
        chart.fields.push((middle, edge.collect()));
        for (route, width) in &field.swept {
            let line = way(mission, route);
            let near = line.windows(2).map(|w| w[0] + (w[1] - w[0]) * nearest(w[1] - w[0], middle - w[0]));
            if let Some(near) = near.min_by(|a, b| a.distance(middle).total_cmp(&b.distance(middle))) {
                chart.swept.push(([-0.5, 0.5].map(|side| beside(&line, side * **width)), near));
            }
        }
    }
    chart
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_edge_of_a_field_has_gaps_and_teeth() {
        // On a small display the corners lie closer together than the dashes.
        for (radius, corners) in [(30.0, 60), (300.0, 40)] {
            let middle = Vec2::new(200.0, 100.0);
            let edge: Vec<Vec2> = (0..=corners).map(|i| middle + Vec2::from_angle(i as f32 / corners as f32 * std::f32::consts::TAU) * radius).collect();
            let all = fence(&edge, middle);
            let (dashes, teeth): (Vec<_>, Vec<_>) = all.chunks(2).map(|p| (p[0], p[1])).unzip();
            let drawn = dashes.len() as f32 * DASH / (std::f32::consts::TAU * radius);
            assert!((0.55..0.75).contains(&drawn), "{drawn} of the edge at a radius of {radius}");
            assert!(teeth.iter().all(|[a, b]| b.distance(middle) < a.distance(middle) - TOOTH + 0.5), "the teeth point inward");
            assert!(dashes.iter().all(|[a, b]| (a.distance(middle) - radius).abs() < 2.0 && (b.distance(middle) - radius).abs() < 2.0));
        }
    }

    #[test]
    fn both_sides_of_a_way_keep_their_distance() {
        let line = [DVec2::ZERO, DVec2::new(0.0, -1000.0), DVec2::new(1000.0, -1000.0)];
        let right = beside(&line, 100.0);
        assert!(right.iter().zip([DVec2::new(100.0, 0.0), DVec2::new(100.0, -900.0), DVec2::new(1000.0, -900.0)]).all(|(a, b)| a.distance(b) < 1e-9), "{right:?}");
        assert!(beside(&line[..1], 100.0).is_empty());
    }
}
