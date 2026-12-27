//! Aircraft that start in the air without the speed that carries them, or on a runway without wheels, and helicopters that start where they cannot stand.

use super::{Places, STANDING};
use crate::kind::Kind;
use crate::rotor::{SLOPE, State};
use glam::{DQuat, DVec3};
use kazakiri_data::mission::{Start, StartPoint};
use kazakiri_data::problem::Item;
use kazakiri_terrain::Terrain;
use std::sync::Arc;

/// What keeps a helicopter from starting on the ground at a place.
pub(super) fn helicopter(terrain: &Terrain, kind: Option<&Arc<Kind>>, start: &StartPoint) -> Option<String> {
    let craft = kind?.helicopter.as_ref()?;
    let (x, z) = start.at.xz();
    if *start.altitude > terrain.surface(x, z) + craft.spec.center.y + STANDING {
        return None;
    }
    if terrain.ground(x, z) < 0.0 {
        return Some("the helicopter starts on water; give it an \"altitude\" above it".into());
    }
    let stands = State::landed(craft, terrain, x, z, DQuat::from_rotation_y(-*start.heading));
    let slope = (stands.attitude * DVec3::Y).angle_between(DVec3::Y);
    (slope > SLOPE).then(|| format!("the helicopter starts on a slope of {:.0}deg; it can only stand on {:.0}deg", slope.to_degrees().ceil(), SLOPE.to_degrees()))
}

impl Places<'_> {
    pub(super) fn air_starts(&mut self) {
        for (name, placement) in &self.mission.units {
            let Some(craft) = self.kinds.get(&placement.unit).ok().and_then(|k| k.aircraft.as_ref()) else { continue };
            let at = Item::default().key("units").key(name).key("start");
            let (item, mistake) = match &placement.start {
                Start::Aboard(_) => continue,
                Start::Runway(_) => (at.key("runway"), (!craft.has_gear()).then(|| "the aircraft has no \"legs\" on which it could stand; start it in the air".to_string())),
                Start::At(start) => {
                    let needed = craft.flying_speed(*start.altitude).ceil();
                    (at.key("speed"), (*start.speed < needed).then(|| format!("the aircraft starts in the air and needs a speed of at least {needed:.0}m/s at this altitude; on the ground it starts with {{ runway = \"...\" }}")))
                }
            };
            if let Some(message) = mistake.filter(|_| !(self.known)(&item)) {
                self.found.push((item, message));
            }
        }
    }
}
