//! Motion of vehicles over land.

use crate::ship::heading;
use crate::world::World;
use glam::{DQuat, DVec3};
use kazakiri_data::unit::motion::Vehicle;
use kazakiri_terrain::Terrain;

#[derive(Clone, Debug, Default)]
pub struct VehicleState {
    pub heading: f64,
    /// Speed along the heading, negative backward.
    pub speed: f64,
    /// Position of the front wheels from -1 to 1, positive to the right.
    pub steer: f64,
    /// Way in metres that the left and the right side have rolled.
    pub travel: [f64; 2],
}

impl VehicleState {
    pub fn new(attitude: DQuat, speed: f64) -> VehicleState {
        VehicleState { heading: heading(attitude * DVec3::NEG_Z), speed, ..VehicleState::default() }
    }
}

/// Position of the center of a vehicle that stands at a place.
pub fn standing(terrain: &Terrain, spec: &Vehicle, x: f64, z: f64) -> DVec3 {
    DVec3::new(x, terrain.ground(x, z) + spec.center.y, z)
}

impl World {
    /// Moves vehicles by one step.
    pub(crate) fn move_vehicles(&mut self) {}
}
