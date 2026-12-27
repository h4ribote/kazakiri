//! What the rounds of guns look like: the flash at the muzzle, the tracer in flight, and the place that they hit. Far away less is drawn.

use super::sprites::{Batch, Puff, Tint};
use super::{DUST, Effects, FIRE, FOAM, WIND, between, scatter};
use crate::session::Session;
use bevy::prelude::{Vec3, default};
use kazakiri_data::Color;
use kazakiri_data::unit::Component as Spec;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Struck, Unit};

/// Caliber in metres to which the sizes of the effects refer.
const ORDINARY: f64 = 0.02;
/// Smallest caliber in metres whose rounds burst visibly when they destroy themselves.
const BURSTING: f64 = 0.025;
/// Distances from the viewer in metres up to which every detail is drawn, up to which effects are only hinted at, and up to which tracers are seen.
const CLOSE: f64 = 600.0;
const VISIBLE: f64 = 2500.0;
const TRACED: f64 = 7000.0;
/// Distance up to which the rounds of the player raise dust and spray in detail, because the sight brings it near.
const OBSERVED: f64 = 3500.0;
/// Distance up to which empty cases are seen.
const CASES: f64 = 45.0;
/// Highest number of tracers in a picture. The nearest ones are drawn.
const MOST_TRACERS: usize = 300;
/// Puffs of smoke that a gun leaves per second, whatever its rate.
const SMOKE: f64 = 11.0;
/// Speed in metres per second up to which smoke stays with the gun. Faster units leave it behind before it has spread.
const CALM: f64 = 40.0;
/// Time in seconds after which a tracer begins to glow, so that it does not blind the gunner.
const KINDLED: f64 = 0.05;
/// Share of the damage from which a round has gone through armor instead of breaking on it.
const THROUGH: f64 = 0.4;

const HOT: Tint = Tint::glowing(1.0, 0.92, 0.72, 1.0);
const FLASH: Tint = Tint::glowing(1.0, 0.70, 0.32, 0.95);
const BRASS: Tint = Tint::new(0.62, 0.45, 0.16, 1.0);

/// Glow of a tracer and of its hot head, for the color of its gun.
///
/// It is between a color that covers and one that only adds light, so that it stands out from a bright sky as well as from a dark sea. It is brighter than white paper, so that its soft edge still shines, and the head is paler.
fn tracer(color: Color) -> [Tint; 2] {
    let light = Vec3::from(color.linear());
    let full = light / light.max_element().max(1e-3);
    [Tint { color: full * 2.4, alpha: 1.0, glow: 0.35 }, Tint { color: full.max(Vec3::splat(0.008)).powf(0.41) * 3.0, alpha: 1.0, glow: 0.4 }]
}

impl Effects {
    /// Flash, smoke, dust and the empty case of one round. The flash stands at the muzzle as it is shown now, and the smoke stays where the round was fired.
    pub(super) fn fire(&mut self, shooter: &Unit, component: usize, [muzzle, shown]: [DVec3; 2], line: DVec3, ground: f64) {
        let Spec::Gun(gun) = &shooter.kind.equipment[component].spec else { return };
        let k = *gun.caliber / ORDINARY;
        let (s, far) = (k as f32, self.eye.distance(muzzle));
        let base = Puff { source: Some(shooter.id), at: muzzle, velocity: shooter.velocity, ..default() };
        // Every flash has another length and leans another way, which lets rapid fire flicker.
        let length = between(&mut self.random, 0.35, 1.25) * k;
        if far > CLOSE {
            if far < TRACED {
                self.gunfire.push(Puff { at: shown + line * length * 0.4, life: 0.03, radius: [0.32 * s, 0.4 * s], tint: [HOT, FLASH.faded(0.2)], ..base });
            }
        } else {
            let lean = scatter(&mut self.random) * 0.22;
            self.gunfire.push(Puff { at: shown + line * 0.15 * k, life: 0.024, radius: [0.17 * s, 0.24 * s], tint: [HOT, FLASH.faded(0.3)], ..base.clone() });
            // The flame grows thinner toward its tip.
            for i in 0..5 {
                let at = shown + (line + lean) * length * (i as f64 + 0.5) / 5.0;
                self.gunfire.push(Puff { at, velocity: shooter.velocity + line * 6.0, life: 0.027, radius: [(0.21 - 0.03 * i as f32) * s, 0.12 * s], tint: [FLASH, FIRE.faded(0.0)], ..base.clone() });
            }
        }
        let often = |rate: f64| rate / gun.rate;
        if far < VISIBLE && self.random.roll() < often(if far < CLOSE { SMOKE } else { SMOKE / 3.0 }) {
            let velocity = shooter.velocity * 0.8 + line * between(&mut self.random, 3.0, 9.0) + scatter(&mut self.random) * 0.8 + WIND;
            // Life, growth and density shrink with the speed.
            let calm = (CALM / shooter.velocity.length().max(CALM)) as f32;
            let life = between(&mut self.random, 0.7, 1.5) as f32 * calm;
            let tint = [Tint::new(0.62, 0.61, 0.60, 0.20 * calm.sqrt()), Tint::new(0.72, 0.72, 0.73, 0.0)];
            self.gunfire.push(Puff { at: muzzle + line * 0.5 * k, velocity, drag: 2.2, lift: 0.3, life, radius: [0.16 * s, (0.16 + 0.84 * calm) * s], tint, ..base.clone() });
        }
        if far < CLOSE && muzzle.y - ground.max(0.0) < 1.8 * k && self.random.roll() < often(SMOKE) {
            let at = (muzzle + line * between(&mut self.random, 1.0, 3.5)).with_y(ground.max(0.0) + 0.1);
            let velocity = scatter(&mut self.random).with_y(0.0) * 3.0 + line.with_y(0.0) * 3.0 + DVec3::Y * 0.5;
            let tint = if ground < 0.0 { [FOAM.faded(0.3), FOAM.faded(0.0)] } else { DUST.map(|t| t.faded(0.45)) };
            self.gunfire.push(Puff { at, velocity, drag: 2.0, life: 1.3, radius: [0.25 * s, 1.2 * s], tint, ..base.clone() });
        }
        // Aircraft keep their cases.
        if far < CASES && shooter.flight().is_none() {
            let right = line.cross(DVec3::Y).normalize_or(DVec3::X);
            let velocity = shooter.velocity + right * between(&mut self.random, 1.6, 3.0) + DVec3::Y * between(&mut self.random, 0.8, 2.0) + scatter(&mut self.random) * 0.4;
            self.gunfire.push(Puff { at: muzzle - line * 1.1 * k.sqrt(), velocity, lift: -9.8, life: 0.8, radius: [0.022 * s; 2], tint: [BRASS; 2], streak: 0.012, ..base });
        }
    }

    /// End of the flight of a round with a caliber and the color of its tracers.
    pub(super) fn strike(&mut self, session: &Session, at: DVec3, velocity: DVec3, (caliber, color): (f64, Color), what: Struck, own: bool) {
        let far = self.eye.distance(at);
        if far > if own { OBSERVED } else { VISIBLE } {
            return;
        }
        let detailed = own || far < CLOSE;
        let k = caliber / ORDINARY;
        let along = velocity.normalize_or(DVec3::NEG_Y);
        match what {
            Struck::Water => self.spray(at, k, detailed),
            Struck::Land => {
                self.dust(at, along, k, detailed);
                self.glance(at, along.with_y(along.y.abs()), DVec3::ZERO, (k, color), along.y.abs());
            }
            Struck::Thing { share, .. } => {
                self.dust(at, along, k, detailed);
                if share < THROUGH {
                    let onward = along + scatter(&mut self.random) * 0.8;
                    self.glance(at, onward, DVec3::ZERO, (k, color), 0.0);
                }
            }
            Struck::Air if caliber > BURSTING => {
                self.gunfire.push(Puff { at, life: 0.07, radius: [0.25 * k as f32, 0.55 * k as f32], tint: [HOT, FIRE.faded(0.0)], ..default() });
                self.gunfire.push(Puff { at, velocity: WIND, life: 1.6, radius: [0.25 * k as f32, 0.8 * k as f32], tint: [Tint::new(0.16, 0.16, 0.16, 0.5), Tint::new(0.4, 0.4, 0.4, 0.0)], ..default() });
            }
            Struck::Air => {}
            Struck::Unit { unit, share } => {
                let carried = session.world.get(unit).map_or(DVec3::ZERO, |u| u.velocity);
                self.sparks(at, along, carried, k, share, detailed);
                if share < THROUGH {
                    let onward = along + scatter(&mut self.random) * 0.8;
                    self.glance(at, onward, carried, (k, color), 0.0);
                }
            }
        }
    }

    /// Narrow column of water with a spot of foam.
    fn spray(&mut self, at: DVec3, k: f64, detailed: bool) {
        let s = k as f32;
        let highest = between(&mut self.random, 5.0, 8.5) * k.sqrt();
        for i in 0..if detailed { 3 } else { 1 } {
            let up = highest * (1.0 - i as f64 * 0.25);
            let velocity = DVec3::Y * up + scatter(&mut self.random).with_y(0.0) * 0.8;
            self.gunfire.push(Puff { at: at.with_y(0.1), velocity, lift: -9.8, life: (2.0 * up / 9.8) as f32, radius: [0.10 * s, 0.34 * s], tint: [FOAM, FOAM.faded(0.0)], streak: 0.11, ..default() });
        }
        if detailed {
            self.gunfire.push(Puff { at: at.with_y(0.15), life: 2.0, radius: [0.25 * s, 0.9 * s], tint: [FOAM.faded(0.7), FOAM.faded(0.0)], flat: true, ..default() });
        }
    }

    /// Earth that a round throws up, mostly back along its way.
    fn dust(&mut self, at: DVec3, along: DVec3, k: f64, detailed: bool) {
        let s = k as f32;
        if k > BURSTING / ORDINARY {
            self.gunfire.push(Puff { at: at + DVec3::Y * 0.1, life: 0.05, radius: [0.2 * s, 0.35 * s], tint: [HOT, FIRE.faded(0.0)], ..default() });
        }
        for i in 0..if detailed { 3 } else { 1 } {
            let velocity = DVec3::Y * between(&mut self.random, 2.0, 5.5) * k.sqrt() + scatter(&mut self.random) * 0.9 - along.with_y(0.0) * 1.2;
            let life = between(&mut self.random, 0.8, 1.7) as f32;
            self.gunfire.push(Puff { at: at + DVec3::Y * 0.1, velocity, drag: 2.4, lift: -1.5, life, radius: [0.14 * s, (0.6 + 0.2 * i as f32) * s], tint: DUST.map(|t| t.faded(1.3)), ..default() });
        }
    }

    /// Flash and sparks on a hull. A round that breaks on armor throws more of them, and one that goes through leaves smoke.
    fn sparks(&mut self, at: DVec3, along: DVec3, carried: DVec3, k: f64, share: f64, detailed: bool) {
        let s = k as f32;
        self.gunfire.push(Puff { at, velocity: carried, life: 0.06, radius: [0.26 * s, 0.45 * s], tint: [HOT, FIRE.faded(0.0)], ..default() });
        if share >= THROUGH {
            self.gunfire.push(Puff { at, velocity: carried * 0.5 + WIND, drag: 1.5, life: 0.9, radius: [0.15 * s, 0.7 * s], tint: [Tint::new(0.2, 0.2, 0.2, 0.4), Tint::new(0.4, 0.4, 0.4, 0.0)], ..default() });
        }
        let count = match (detailed, share < THROUGH) {
            (true, true) => 5,
            (true, false) => 2,
            _ => 0,
        };
        for _ in 0..count {
            let velocity = carried + (scatter(&mut self.random) - along * 0.7) * between(&mut self.random, 8.0, 26.0);
            let life = between(&mut self.random, 0.12, 0.4) as f32;
            self.gunfire.push(Puff { at, velocity, drag: 1.5, lift: -9.8, life, radius: [0.022 * s; 2], tint: [Tint::glowing(1.0, 0.75, 0.35, 1.0), FIRE.faded(0.0)], streak: 0.035, ..default() });
        }
    }

    /// Lets some rounds that hit at a flat angle fly on in another direction, still glowing.
    fn glance(&mut self, at: DVec3, onward: DVec3, carried: DVec3, (k, color): (f64, Color), steepness: f64) {
        if steepness > 0.25 || self.random.roll() > 0.12 {
            return;
        }
        let direction = (onward + DVec3::Y * between(&mut self.random, 0.1, 0.6) + scatter(&mut self.random) * 0.25).normalize_or(DVec3::Y);
        let velocity = carried + direction * between(&mut self.random, 120.0, 320.0);
        let life = between(&mut self.random, 0.5, 1.3) as f32;
        self.gunfire.push(Puff { at, velocity, drag: 0.7, lift: -9.8, life, radius: [0.05 * k as f32; 2], tint: [1.0, 0.0].map(|k| tracer(color)[0].faded(k)), streak: 0.016, ..default() });
    }

    /// Adds the nearest tracers in flight to a picture.
    pub(super) fn draw_tracers(&self, batch: &mut Batch, session: &Session) {
        let now = session.time();
        let mut seen: Vec<(f64, DVec3, &kazakiri_sim::Round)> = vec![];
        for round in session.world.rounds().iter().filter(|r| r.tracer && now - r.born > KINDLED) {
            let at = session.shown_round(round);
            let far = batch.eye.distance_squared(at);
            if far < TRACED * TRACED {
                seen.push((far, at, round));
            }
        }
        if seen.len() > MOST_TRACERS {
            seen.select_nth_unstable_by(MOST_TRACERS, |a, b| a.0.total_cmp(&b.0));
            seen.truncate(MOST_TRACERS);
        }
        for (_, at, round) in seen {
            batch.tracer(at, round.velocity, now - round.born - KINDLED, (*round.gun().caliber / ORDINARY) as f32, tracer(round.gun().tracer_color));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::MOST_GUNFIRE;
    use crate::session::tests::ashore;
    use crate::view::View;
    use kazakiri_sim::Order;

    /// Fires the roof gun of the trial tank by hand over the horizon, and watches from a distance to its side.
    fn fired(seconds: f64, frame: f64, distance: f64) -> (Session, Effects, Vec<usize>) {
        let mut session = ashore();
        let tank = session.world.player();
        let mut effects = Effects::default();
        let mut counts = vec![];
        for i in 0..(seconds / frame).round() as usize {
            session.order(tank, Order::Aim(Some(DVec3::new(0.0, 0.1, -1.0))));
            session.order(tank, Order::Fire("roof_gun".into(), i as f64 * frame > 1.0));
            session.advance(frame);
            let eye = session.player().unwrap().position + DVec3::X * distance;
            effects.step(&session, eye);
            counts.push(effects.gunfire.len());
        }
        (session, effects, counts)
    }

    #[test]
    fn tracers_follow_each_other_at_even_distances_at_any_frame_rate() {
        for frame in [1.0 / 20.0, 1.0 / 60.0, 1.0 / 144.0] {
            let (session, ..) = fired(3.0, frame, 5.0);
            let mut born: Vec<f64> = session.world.rounds().iter().map(|r| r.born).collect();
            born.sort_by(f64::total_cmp);
            // Ten rounds per second.
            assert!(born.len() > 3 && born.windows(2).all(|w| (w[1] - w[0] - 0.1).abs() < 1e-9), "{born:?} at {frame}");
        }
    }

    #[test]
    fn tracers_glow_in_the_color_of_their_gun() {
        for color in [0xff832c, 0x40ff40, 0x000080, 0xffffff].map(Color::hex) {
            let [glow, head] = tracer(color).map(|t| t.color);
            assert_eq!((glow.max_element(), head.max_element()), (2.4, 3.0), "{color} shines as bright as every other");
            let light = Vec3::from(color.linear());
            assert!((0..3).all(|i| (glow[i] / 2.4 - light[i] / light.max_element()).abs() < 1e-6 && head[i] / 3.0 >= glow[i] / 2.4), "{color}: {glow} and {head}");
        }
    }

    #[test]
    fn flashes_stay_at_the_muzzle_of_a_fast_aircraft() {
        for frame in [1.0 / 20.0, 1.0 / 60.0] {
            let mut session = crate::session::tests::flight();
            let own = session.world.player();
            assert!(session.player().unwrap().velocity.length() > 180.0);
            let gun = session.player().unwrap().kind.component("cannon").unwrap();
            let mut effects = Effects::default();
            let mut flashes = 0;
            for i in 0..(2.0 / frame) as usize {
                session.order(own, Order::Fire("cannon".into(), true));
                session.advance(frame);
                effects.step(&session, session.player().unwrap().position + DVec3::Y * 20.0);
                let unit = session.player().unwrap();
                let muzzle = session.shown(unit).0 + unit.muzzle(gun).0 - unit.position;
                for p in effects.gunfire.iter().filter(|p| p.tint[0].glow > 0.0) {
                    flashes += 1;
                    let behind = (p.at - muzzle).dot(-unit.forward());
                    assert!(p.at.distance(muzzle) < 3.5 && behind < 1.0, "a flash {behind:.1} m behind the muzzle in picture {i}");
                }
            }
            assert!(flashes > 20, "{flashes}");
        }
    }

    #[test]
    fn far_guns_need_few_sprites() {
        let most = |distance: f64| fired(4.0, 1.0 / 60.0, distance).2.into_iter().max().unwrap();
        let (near, far) = (most(5.0), most(1200.0));
        assert!(near > 15 && far < near / 2, "{near} near and {far} far away");
        assert_eq!(most(9000.0), 0);
    }

    #[test]
    fn fast_guns_leave_little_smoke() {
        // Lives, final radii and densities of the smoke at a speed, and how far the farthest puff falls behind the gun.
        let smoke = |speed: f64| {
            let mut session = ashore();
            let own = session.world.player();
            session.world.get_mut(own).unwrap().velocity = DVec3::NEG_Z * speed;
            let shooter = session.player().unwrap();
            let gun = shooter.kind.component("roof_gun").unwrap();
            let mut effects = Effects::default();
            (0..200).for_each(|_| effects.fire(shooter, gun, [DVec3::Y * 50.0; 2], DVec3::NEG_Z, 0.0));
            let mut puffs: Vec<Puff> = effects.gunfire.into_iter().filter(|p| p.tint[0].glow == 0.0).collect();
            assert!(puffs.len() > 20);
            let most = |value: fn(&Puff) -> f32| puffs.iter().map(value).fold(0.0, f32::max);
            let look = [most(|p| p.life), most(|p| p.radius[1]), most(|p| p.tint[0].alpha)];
            let (mut time, mut behind) = (0.0, 0.0f64);
            while !puffs.is_empty() {
                time += 1.0 / 60.0;
                puffs.retain_mut(|p| p.step(1.0 / 60.0));
                behind = puffs.iter().map(|p| p.at.z + speed * time).fold(behind, f64::max);
            }
            (look, behind)
        };
        let (rest, tank, jet) = (smoke(0.0), smoke(20.0), smoke(220.0));
        assert_eq!(rest.0, tank.0, "vehicles and ships keep their smoke");
        assert!((0..3).all(|i| jet.0[i] < rest.0[i] * 0.5) && jet.0[0] < 0.3, "{:?} and {:?}", jet.0, rest.0);
        // The gun lies even before the middle of the aircraft, from which the distance of the camera counts.
        let camera = View::default().distance as f64;
        assert!(jet.1 < camera && rest.1 < camera, "the smoke of an aircraft ends {:.0} m behind the gun, and the camera is {camera} m behind", jet.1);
    }

    #[test]
    fn gunfire_never_pushes_other_smoke_out() {
        let (session, mut effects, _) = fired(2.0, 1.0 / 60.0, 5.0);
        let smoke = effects.puffs.len();
        for _ in 0..5000 {
            effects.spray(DVec3::ZERO, 1.0, true);
        }
        effects.step(&session, DVec3::ZERO);
        assert!(effects.gunfire.len() <= MOST_GUNFIRE && effects.puffs.len() + 1 >= smoke);
    }

    #[test]
    fn hits_on_armor_spark_more_than_those_that_go_through() {
        let session = ashore();
        let unit = session.world.player();
        let sparks = |share: f64| {
            let mut effects = Effects::default();
            (0..50).for_each(|_| effects.strike(&session, DVec3::ZERO, DVec3::X * 900.0, (0.02, Color::hex(0x40ff40)), Struck::Unit { unit, share }, true));
            effects.gunfire.iter().filter(|p| p.streak > 0.0).count()
        };
        assert!(sparks(0.03) > 2 * sparks(1.0));
    }
}
