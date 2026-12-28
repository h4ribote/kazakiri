//! Places that somebody watches for a unit, so that it hears where its shots fall.

use super::{above_horizon, facing, turn, within};
use crate::unit::Unit;
use crate::world::World;
use glam::DVec3;
use kazakiri_data::unit::component::{Component, Datalink};

/// Age in seconds of a measurement, and distance of its contact from a place, up to which the contact shows that the place is watched.
const FRESH: f64 = 4.0;
const NEAR: f64 = 300.0;
/// Height in metres above the ground at which an impact is seen.
const PLUME: f64 = 5.0;
/// Height in metres above the ground down to which a radar has to follow a falling shell to know where it lands, and share of its range within which it sees something so small.
const FOLLOWED: f64 = 300.0;
const SMALL: f64 = 0.3;

impl World {
    /// Whether an impact at a place becomes known to a unit: it has a fresh contact nearby, or it sees the place itself, or a unit of the side does that it hears over a net.
    pub(crate) fn observes(&self, unit: &Unit, place: DVec3) -> bool {
        let now = self.time();
        let fresh = self.known(unit.id).iter().any(|c| c.is_fresh(now, FRESH) && c.at(now).distance(place) < NEAR);
        fresh || self.units.iter().any(|o| o.alive() && o.side == unit.side && o.side.is_some() && self.overlooks(o, place) && (o.id == unit.id || self.hears(unit, o)))
    }

    /// Whether an optic of a unit looks at a place without anything in between, or one of its radars traces the shells that fall there.
    fn overlooks(&self, unit: &Unit, place: DVec3) -> bool {
        let top = place + DVec3::Y * PLUME;
        (0..unit.equipment.len()).filter(|i| unit.works(*i)).any(|i| {
            let (eye, state) = (unit.muzzle(i).0, &unit.equipment[i]);
            let optic = match &unit.kind.equipment[i].spec {
                Component::Optic(optic) => optic,
                Component::Radar(radar) if radar.traces => {
                    let falling = place + DVec3::Y * FOLLOWED;
                    return eye.distance(falling) < SMALL * *radar.range && above_horizon(eye, falling) && !self.terrain.blocks(eye, falling);
                }
                _ => return false,
            };
            if eye.distance(top) > optic.range.min(self.visibility) {
                return false;
            }
            let axes = unit.attitude * facing(unit.mount(i, 0).direction) * turn(state.azimuth, state.elevation);
            within(optic.azimuth, optic.elevation, axes.inverse() * (top - eye).normalize_or(DVec3::NEG_Y)) && !self.terrain.blocks(eye, top) && self.statics.hides(eye, top).is_none()
        })
    }

    /// Whether a unit hears another one directly over a datalink.
    fn hears(&self, unit: &Unit, sender: &Unit) -> bool {
        let links = |u: &Unit| -> Vec<(Datalink, DVec3)> {
            let working = (0..u.equipment.len()).filter(|i| u.works(*i));
            working.filter_map(|i| if let Component::Datalink(l) = &u.kind.equipment[i].spec { Some((l.clone(), u.muzzle(i).0)) } else { None }).collect()
        };
        let own = links(unit);
        links(sender).iter().any(|(theirs, from)| own.iter().any(|(ours, to)| theirs.net == ours.net && theirs.mode.tells() && ours.mode.hears() && from.distance(*to) <= theirs.range.min(*ours.range) && above_horizon(*from, *to) && !self.terrain.blocks(*from, *to)))
    }
}
