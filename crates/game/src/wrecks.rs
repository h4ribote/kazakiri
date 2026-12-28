//! Ships that have gone down. The simulation forgets them below the surface, and in the picture they sink on until they lie on the ground.

use crate::place::{Origin, Viewpoint};
use crate::session::Session;
use bevy::prelude::*;
use kazakiri_data::unit::Motion;
use kazakiri_sim::Kind;
use kazakiri_sim::glam::{DQuat, DVec3};
use kazakiri_terrain::Terrain;
use kazakiri_terrain::noise::smooth;

/// Speed in m/s at which a wreck sinks, and share of its height that ends up in the ground.
const SINKS: f64 = 5.0;
const BURIED: f64 = 0.15;
/// Angle in radians by which a wreck on the ground leans to the side to which it has turned over.
const LEANS: f64 = 0.35;
/// Distance in metres from the viewer up to which a wreck is shown. Nothing is seen farther away under water.
const REACH: f64 = 450.0;

/// Model of a ship on its way down or on the ground.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Wreck {
    /// Center and attitude at the time at which the simulation forgot it.
    from: DVec3,
    turn: DQuat,
    since: f64,
    /// Height of the center and attitude on the ground.
    ground: f64,
    lies: DQuat,
}

impl Wreck {
    /// Wreck of a unit with a last center and attitude, if it is a ship.
    pub fn of(kind: &Kind, from: DVec3, turn: DQuat, terrain: &Terrain, now: f64) -> Option<Wreck> {
        let Motion::Ship(_) = &kind.def.motion else { return None };
        let (low, high) = (kind.hull.low.y, kind.hull.high.y);
        let ahead = turn * DVec3::NEG_Z;
        let side = (turn * DVec3::X).y.signum();
        let lies = DQuat::from_rotation_y((-ahead.x).atan2(-ahead.z)) * DQuat::from_rotation_z(side * LEANS);
        let ground = terrain.ground(from.x, from.z) - low - (high - low) * BURIED;
        Some(Wreck { from, turn, since: now, ground: ground.min(from.y), lies })
    }

    /// Center and attitude at a time.
    fn pose(&self, now: f64) -> (DVec3, DQuat) {
        let deep = (self.from.y - SINKS * (now - self.since)).clamp(self.ground, self.from.y);
        let way = self.from.y - self.ground;
        let share = if way > 0.0 { smooth((self.from.y - deep) / way) } else { 0.0 };
        (self.from.with_y(deep), self.turn.slerp(self.lies, share))
    }
}

/// Places the wrecks and shows those that a viewer under water can see.
pub fn sink(session: Res<Session>, origin: Res<Origin>, view: Res<Viewpoint>, mut wrecks: Query<(&Wreck, &mut Transform, &mut Visibility)>) {
    for (wreck, mut transform, mut visibility) in &mut wrecks {
        let (at, turn) = wreck.pose(session.time());
        let seen = view.0.y < 0.0 && at.distance(view.0) < REACH;
        visibility.set_if_neq(if seen { Visibility::Inherited } else { Visibility::Hidden });
        if seen {
            transform.set_if_neq(Transform { translation: origin.local(at), rotation: turn.as_quat(), scale: Vec3::ONE });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_sim::Kinds;

    #[test]
    fn a_wreck_sinks_to_the_ground_and_stays_there() {
        let library = kazakiri_data::Library::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        let kinds = Kinds::new(&library).unwrap();
        let terrain = crate::tests::ready::terrain(&library, "std:archipelago");
        let (ship, jet) = (kinds.get(&"std:freighter".into()).unwrap(), kinds.get(&"std:interceptor".into()).unwrap());
        // It goes down in the deep basin, heading east and leaning to the right.
        let (from, turn) = (DVec3::new(-12_000.0, -30.0, 1000.0), DQuat::from_rotation_y(-90f64.to_radians()) * DQuat::from_rotation_x(0.2) * DQuat::from_rotation_z(-0.5));
        assert_eq!(Wreck::of(jet, from, turn, &terrain, 100.0), None);
        let wreck = Wreck::of(ship, from, turn, &terrain, 100.0).unwrap();
        let (at, begins) = wreck.pose(100.0);
        assert!(at == from && begins.angle_between(turn) < 1e-6, "it goes on where the simulation left it");
        let depths: Vec<f64> = (0..60).map(|n| wreck.pose(100.0 + n as f64).0.y).collect();
        assert!(depths.windows(2).all(|d| d[1] <= d[0]) && depths[1] < from.y - 4.0);
        let (rests, lies) = wreck.pose(1e4);
        let keel = rests.y + ship.hull.low.y;
        let ground = terrain.ground(from.x, from.z);
        assert!(keel < ground && rests.y + ship.hull.high.y > ground, "the keel lies at {keel:.0} m on a ground at {ground:.0} m");
        let (ahead, side) = (lies * DVec3::NEG_Z, lies * DVec3::X);
        assert!(ahead.distance(DVec3::X) < 1e-6 && side.y < -0.2, "it lies level and leans to the same side");
    }

    #[test]
    fn a_wreck_in_shallow_water_does_not_rise() {
        let library = kazakiri_data::Library::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        let kinds = Kinds::new(&library).unwrap();
        let terrain = crate::tests::ready::terrain(&library, "std:archipelago");
        let from = DVec3::new(-12_000.0, -400.0, 1000.0);
        let wreck = Wreck::of(kinds.get(&"std:freighter".into()).unwrap(), from, DQuat::IDENTITY, &terrain, 0.0).unwrap();
        assert_eq!(wreck.pose(50.0), (from, DQuat::IDENTITY));
    }
}
