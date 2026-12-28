//! Short marks at the reticle that tell what the own shots have done.

use super::{AMBER, Frame, GRAY, RED};
use crate::canvas::{Align, Canvas};
use crate::session::Session;
use bevy::prelude::{Alpha, Resource, Vec2};
use kazakiri_data::unit::Component;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Event, Struck, Unit, UnitId};
use std::collections::BTreeSet;

/// Effect of a shot, the weakest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Hit {
    /// Armor or distance has taken most of the damage.
    Little,
    Full,
    Kill,
}

/// Share of the damage of a weapon that has to arrive for the full effect.
const ENOUGH: f64 = 0.4;
/// Time in seconds for which a mark is shown, the last part of which it fades.
const SHOWN: f64 = 1.6;
const FADING: f64 = 0.4;

#[derive(Resource, Default)]
pub struct Hits {
    /// Last time of every effect, in the order of `Hit`.
    last: [Option<f64>; 3],
    /// Missiles, shells and decoys, whose loss is no hit that a gunner looks for.
    launched: BTreeSet<UnitId>,
}

/// Damage of the own warhead that has caused an explosion of a radius.
fn expected(own: &Unit, session: &Session, burst: f64) -> Option<f64> {
    let warhead = |c: &Component| {
        let Component::Launcher(l) = c else { return None };
        let kind = session.world.kinds.get(&l.unit).ok()?;
        kind.equipment.iter().find_map(|e| if let Component::Warhead(w) = &e.spec { (*w.radius == burst).then_some(w.damage) } else { None })
    };
    own.kind.equipment.iter().filter_map(|e| warhead(&e.spec)).reduce(f64::min)
}

/// Whether the crew of the player gets to know what a shot does at a place: somebody watches it for them, or their sonar hears an explosion in the water.
fn is_noticed(session: &Session, place: DVec3) -> bool {
    session.player().is_some_and(|own| session.world.observes(own, place) || (place.y < 0.0 && own.sonars().any(|(i, _)| own.listens(i))))
}

impl Hits {
    /// Looks for effects of the own shots in the last advance. The simulation always tells a crew what it has destroyed, and everything else has to be noticed.
    pub fn watch(&mut self, session: &Session) {
        let (now, player) = (session.time(), session.world.player());
        // Place and radius of the last explosion.
        let mut burst = None;
        let strength = |share: f64| if share < ENOUGH { Hit::Little } else { Hit::Full };
        for event in &session.events {
            let hit = match event {
                Event::Launched { unit, .. } => {
                    self.launched.insert(*unit);
                    None
                }
                // The damage of an explosion follows at once.
                Event::Exploded { at, radius, .. } => {
                    burst = Some((*at, *radius));
                    continue;
                }
                Event::ComponentLost { .. } => continue,
                // Rounds of guns tell by themselves what they have done.
                Event::Struck { by, at, what: Struck::Unit { unit, share }, .. } => (*by == player && *unit != player && !self.launched.contains(unit) && is_noticed(session, *at)).then(|| strength(*share)),
                Event::Damaged { unit, by, damage, .. } if burst.is_some_and(|(at, _)| *by == Some(player) && *unit != player && !self.launched.contains(unit) && is_noticed(session, at)) => {
                    let whole = session.player().zip(burst).and_then(|(own, (_, radius))| expected(own, session, radius));
                    Some(whole.map_or(Hit::Full, |w| strength(*damage / w)))
                }
                Event::Destroyed { unit, by } if *by == Some(player) && *unit != player && !self.launched.contains(unit) => Some(Hit::Kill),
                Event::Damaged { .. } | Event::Destroyed { .. } => continue,
                _ => None,
            };
            if !matches!(event, Event::Damaged { .. } | Event::Destroyed { .. }) {
                burst = None;
            }
            if let Some(hit) = hit {
                self.last[hit as usize] = Some(now);
            }
        }
    }

    /// Effect that is shown at a time, with its opacity: the strongest one until it fades, and then the latest one, so that rapid fire neither flickers nor keeps an old effect alive.
    pub fn shown(&self, now: f64) -> Option<(Hit, f32)> {
        let recent = || [Hit::Kill, Hit::Full, Hit::Little].into_iter().filter_map(|h| Some((h, now - self.last[h as usize]?))).filter(|(_, age)| *age < SHOWN);
        let steady = recent().find(|(_, age)| *age < SHOWN - FADING);
        steady.or_else(|| recent().min_by(|a, b| a.1.total_cmp(&b.1))).map(|(hit, age)| (hit, ((SHOWN - age) / FADING).min(1.0) as f32))
    }
}

/// Strokes toward the middle of the reticle, which grow with the effect, and its name above them.
pub(super) fn draw(canvas: &mut Canvas, frame: &Frame, middle: Vec2) {
    let Some((hit, opacity)) = frame.hits.shown(frame.session.time()) else { return };
    let (color, length, width) = match hit {
        Hit::Little => (GRAY, 6.0, 1.8),
        Hit::Full => (AMBER, 13.0, 3.0),
        Hit::Kill => (RED, 20.0, 4.0),
    };
    let color = color.with_alpha(opacity);
    for d in [Vec2::ONE, Vec2::NEG_ONE, Vec2::new(1.0, -1.0), Vec2::new(-1.0, 1.0)].map(|d| d.normalize()) {
        canvas.line(middle + d * 20.0, middle + d * (20.0 + length), width, color);
    }
    canvas.notice(middle - Vec2::Y * 66.0, Align::Center, 18.0, color, frame.words.hit(hit));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::ashore;

    #[test]
    fn marks_tell_the_effect_of_the_own_shots() {
        let mut session = ashore();
        let own = session.world.player();
        let other = session.world.find("ship").unwrap().id;
        let shell = UnitId(4000);
        // A place before the eyes of the crew, and one beyond every horizon.
        let near = session.player().unwrap().position + session.player().unwrap().forward() * 30.0 + DVec3::Y * 2.0;
        let far = near + DVec3::X * 90_000.0;
        let at = std::cell::Cell::new(near);
        let burst = || Event::Exploded { at: at.get(), radius: 5.0, on_water: false };
        let damaged = |unit, by, damage| Event::Damaged { unit, by, damage, from: None };
        let mut seen = |events: Vec<Event>| {
            session.events = events;
            let mut hits = Hits::default();
            hits.watch(&session);
            hits.shown(session.time()).map(|h| h.0)
        };
        let struck = |unit, by, share| Event::Struck { by, at: at.get(), velocity: Default::default(), caliber: 0.02, color: kazakiri_data::Color::hex(0xff832c), what: Struck::Unit { unit, share } };
        // The shell of the trial tank does 120 of damage.
        assert_eq!(seen(vec![burst(), damaged(other, Some(own), 120.0)]), Some(Hit::Full));
        assert_eq!(seen(vec![burst(), damaged(other, Some(own), 6.0)]), Some(Hit::Little));
        assert_eq!(seen(vec![damaged(other, Some(own), 1.0), struck(other, own, 1.0)]), Some(Hit::Full), "one round of the gun");
        assert_eq!(seen(vec![damaged(other, Some(own), 0.1), struck(other, own, 0.1)]), Some(Hit::Little));
        assert_eq!(seen(vec![struck(other, other, 1.0), struck(own, own, 1.0)]), None, "rounds of others");
        assert_eq!(seen(vec![burst(), damaged(other, Some(own), 6.0), Event::Destroyed { unit: other, by: Some(own) }]), Some(Hit::Kill));
        for by in [None, Some(other)] {
            assert_eq!(seen(vec![burst(), damaged(other, by, 120.0), Event::Destroyed { unit: other, by }]), None, "shots of others");
        }
        assert_eq!(seen(vec![burst(), damaged(own, Some(own), 120.0)]), None);
        assert_eq!(seen(vec![Event::Launched { by: other, component: 0, unit: shell }, damaged(shell, Some(own), 1.0), Event::Destroyed { unit: shell, by: Some(own) }]), None, "missiles that are shot down");
        at.set(far);
        assert_eq!([seen(vec![burst(), damaged(other, Some(own), 120.0)]), seen(vec![damaged(other, Some(own), 1.0), struck(other, own, 1.0)])], [None; 2], "nobody has seen it");
        assert_eq!(seen(vec![burst(), damaged(other, Some(own), 120.0), Event::Destroyed { unit: other, by: Some(own) }]), Some(Hit::Kill));
    }

    #[test]
    fn marks_end_soon() {
        let hits = Hits { last: [None, Some(10.0), None], ..Default::default() };
        assert_eq!(hits.shown(10.5), Some((Hit::Full, 1.0)));
        assert!(hits.shown(10.0 + SHOWN - FADING / 2.0).is_some_and(|(_, opacity)| (opacity - 0.5).abs() < 1e-3));
        assert_eq!(hits.shown(10.01 + SHOWN), None);
        assert_eq!(Hits::default().shown(0.0), None);
    }

    #[test]
    fn rapid_fire_keeps_one_steady_mark() {
        // Fifty rounds per second glance off after one has gone through.
        let mut hits = Hits { last: [None, Some(10.0), None], ..Default::default() };
        let shown: Vec<_> = (0..150)
            .map(|i| {
                let now = 10.0 + i as f64 * 0.02;
                hits.last[Hit::Little as usize] = Some(now);
                hits.shown(now).unwrap()
            })
            .collect();
        assert!(shown.iter().all(|(_, opacity)| *opacity == 1.0));
        assert_eq!(shown.windows(2).filter(|w| w[0].0 != w[1].0).count(), 1, "the stronger mark gives way once");
        assert_eq!(shown.last().unwrap().0, Hit::Little);
    }
}
