//! State of a crew that stays where it is: the reticle, a figure that shows where the weapon and the view point, and the condition.

use super::{DENSE, Frame, condition, sight, status_corner, vehicle};
use crate::canvas::Canvas;
use bevy::prelude::Vec2;

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    if !frame.show.large_map {
        sight::draw(canvas, frame);
    }
    vehicle::figure(canvas, frame, 1.0);
    let corner = status_corner(canvas) + Vec2::Y * 79.0;
    canvas.plate(corner - Vec2::Y * 4.0, corner + Vec2::new(vehicle::SCALE, 19.0), DENSE);
    condition(canvas, frame, corner);
    vehicle::progress(canvas, frame);
}
