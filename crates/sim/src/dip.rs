//! Sonars that hang from helicopters into the water, and the limits within which aircraft release what goes there.

use crate::event::Refusal;
use crate::unit::{Unit, UnitId};
use crate::world::World;
use glam::DVec3;
use kazakiri_data::unit::component::{Dipped, Launcher};
use kazakiri_data::unit::Motion;
use std::collections::BTreeSet;

/// Least depth in metres of water into which a sonar goes down.
const SHALLOW: f64 = 5.0;

impl Unit {
    /// Sonar on the cable of a helicopter, by its place among the components.
    pub fn dipped(&self) -> Option<(usize, &Dipped)> {
        self.sonars().find_map(|(i, s)| Some((i, s.dipped.as_ref()?)))
    }

    /// Height of the wheels of a helicopter above the water, or of the middle of any other unit.
    pub fn height_over_water(&self) -> f64 {
        self.position.y - self.hover().zip(self.kind.helicopter.as_ref()).map_or(0.0, |(state, craft)| craft.stature(state.gear))
    }
}

impl World {
    /// Whether the sonar of a helicopter can hang in the water now, or the reason why it cannot.
    pub fn can_dip(&self, unit: &Unit) -> Result<(), Refusal> {
        let (_, dipped) = unit.dipped().ok_or(Refusal::Unknown)?;
        let height = unit.height_over_water();
        let below = self.floor(unit.position.with_y(height));
        if unit.grounded() || below.ground(unit.position.x, unit.position.z) > -SHALLOW {
            Err(Refusal::NoWater)
        } else if height > *dipped.below {
            Err(Refusal::High)
        } else if unit.velocity.with_y(0.0).length() > *dipped.slower {
            Err(Refusal::Fast)
        } else {
            Ok(())
        }
    }

    /// Depth at which the sonar of a helicopter hangs here once its cable has run out.
    pub fn dips_to(&self, unit: &Unit) -> Option<f64> {
        let (i, sonar) = unit.sonars().find(|(_, s)| s.dipped.is_some())?;
        Some(-unit.ear(i, sonar, &self.terrain).y)
    }

    /// Helicopters whose sonar goes down or stays in the water now.
    pub(crate) fn dipping(&self) -> BTreeSet<UnitId> {
        self.units.iter().filter(|u| u.alive() && u.dipped().is_some() && self.can_dip(u).is_ok()).map(|u| u.id).collect()
    }

    /// Whether a flying unit is low and slow enough to release from a launcher, and over water if what it releases belongs there.
    pub(crate) fn may_drop(&self, unit: &Unit, launcher: &Launcher) -> Result<(), Refusal> {
        if !unit.flies() {
            return Ok(());
        }
        let DVec3 { x, z, .. } = unit.position;
        let wet = self.kinds.get(&launcher.unit).is_ok_and(|k| matches!(k.def.motion, Motion::Torpedo(_) | Motion::Buoy(_)));
        if wet && self.terrain.ground(x, z) >= 0.0 {
            Err(Refusal::NoWater)
        } else if launcher.below.is_some_and(|h| unit.position.y - self.terrain.surface(x, z) > *h) {
            Err(Refusal::High)
        } else if launcher.slower.is_some_and(|s| unit.velocity.length() > *s) {
            Err(Refusal::Fast)
        } else {
            Ok(())
        }
    }

    /// Buoys of the side of a unit that float and listen.
    pub fn listeners(&self, unit: &Unit) -> impl Iterator<Item = &Unit> {
        let side = unit.side;
        self.units.iter().filter(move |u| u.alive() && u.side == side && u.kind.def.is_listener() && u.position.y <= 0.0)
    }
}
