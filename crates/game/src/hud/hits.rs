//! Short marks at the reticle that tell what the own shots have done.

use super::{AMBER, Frame, GRAY, RED};
use crate::canvas::{Align, Canvas};
use crate::session::Session;
use bevy::prelude::{Alpha, Resource, Vec2};
use kazakiri_data::unit::Component;
use kazakiri_sim::{Event, Unit, UnitId};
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
    last: Option<(Hit, f64)>,
    /// Missiles, shells and decoys, whose loss is no hit that a gunner looks for.
    launched: BTreeSet<UnitId>,
}

/// Damage of one hit of the own weapon that has caused an event: that whose warhead has the radius of the explosion before it, or else the weakest gun.
fn expected(own: &Unit, session: &Session, burst: Option<f64>) -> Option<f64> {
    let warhead = |c: &Component| {
        let Component::Launcher(l) = c else { return None };
        let kind = session.world.kinds.get(&l.unit).ok()?;
        kind.equipment.iter().find_map(|e| if let Component::Warhead(w) = &e.spec { (Some(*w.radius) == burst).then_some(w.damage) } else { None })
    };
    let gun = |c: &Component| if let Component::Gun(g) = c { Some(g.damage) } else { None };
    own.kind.equipment.iter().filter_map(|e| if burst.is_some() { warhead(&e.spec) } else { gun(&e.spec) }).reduce(f64::min)
}

impl Hits {
    /// Looks for effects of the own shots in the last advance. The strongest one counts.
    pub fn watch(&mut self, session: &Session) {
        let (now, player) = (session.time(), session.world.player());
        let mut burst = None;
        let mut best: Option<Hit> = None;
        for event in &session.events {
            let hit = match event {
                Event::Launched { unit, .. } => {
                    self.launched.insert(*unit);
                    None
                }
                // The damage of an explosion follows at once.
                Event::Exploded { radius, .. } => {
                    burst = Some(*radius);
                    continue;
                }
                Event::ComponentLost { .. } => continue,
                Event::Damaged { unit, by, damage } if *by == Some(player) && *unit != player && !self.launched.contains(unit) => {
                    let whole = session.player().and_then(|own| expected(own, session, burst));
                    Some(if whole.is_some_and(|w| *damage < w * ENOUGH) { Hit::Little } else { Hit::Full })
                }
                Event::Destroyed { unit, by } if *by == Some(player) && *unit != player && !self.launched.contains(unit) => Some(Hit::Kill),
                Event::Damaged { .. } | Event::Destroyed { .. } => continue,
                _ => None,
            };
            if !matches!(event, Event::Damaged { .. } | Event::Destroyed { .. }) {
                burst = None;
            }
            best = best.max(hit);
        }
        if let Some(hit) = best {
            // A weaker hit does not cover a kill that is still shown.
            let hit = self.last.filter(|(_, at)| now - at < SHOWN / 2.0).map_or(hit, |(last, _)| last.max(hit));
            self.last = Some((hit, now));
        }
    }

    /// Effect that is shown at a time, with its opacity.
    pub fn shown(&self, now: f64) -> Option<(Hit, f32)> {
        self.last.filter(|(_, at)| now - at < SHOWN).map(|(hit, at)| (hit, ((SHOWN - (now - at)) / FADING).min(1.0) as f32))
    }
}

/// Strokes toward the middle of the reticle, which grow with the effect, and its name above them.
pub(super) fn draw(canvas: &mut Canvas, frame: &Frame) {
    let Some((hit, opacity)) = frame.hits.shown(frame.session.time()) else { return };
    let (color, length, width) = match hit {
        Hit::Little => (GRAY, 6.0, 1.8),
        Hit::Full => (AMBER, 13.0, 3.0),
        Hit::Kill => (RED, 20.0, 4.0),
    };
    let (middle, color) = (canvas.size / 2.0, color.with_alpha(opacity));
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
        let burst = || Event::Exploded { at: Default::default(), radius: 5.0, on_water: false };
        let damaged = |unit, by, damage| Event::Damaged { unit, by, damage };
        let mut seen = |events: Vec<Event>| {
            session.events = events;
            let mut hits = Hits::default();
            hits.watch(&session);
            hits.shown(session.time()).map(|h| h.0)
        };
        // The shell of the trial tank does 120 of damage, and its roof gun 1 with every round.
        assert_eq!(seen(vec![burst(), damaged(other, Some(own), 120.0)]), Some(Hit::Full));
        assert_eq!(seen(vec![burst(), damaged(other, Some(own), 6.0)]), Some(Hit::Little));
        assert_eq!(seen(vec![damaged(other, Some(own), 1.0)]), Some(Hit::Full), "one round of the gun");
        assert_eq!(seen(vec![damaged(other, Some(own), 0.1)]), Some(Hit::Little));
        assert_eq!(seen(vec![burst(), damaged(other, Some(own), 6.0), Event::Destroyed { unit: other, by: Some(own) }]), Some(Hit::Kill));
        for by in [None, Some(other)] {
            assert_eq!(seen(vec![burst(), damaged(other, by, 120.0), Event::Destroyed { unit: other, by }]), None, "shots of others");
        }
        assert_eq!(seen(vec![burst(), damaged(own, Some(own), 120.0)]), None);
        assert_eq!(seen(vec![Event::Launched { by: other, component: 0, unit: shell }, damaged(shell, Some(own), 1.0), Event::Destroyed { unit: shell, by: Some(own) }]), None, "missiles that are shot down");
    }

    #[test]
    fn marks_end_soon() {
        let mut hits = Hits { last: Some((Hit::Full, 10.0)), ..Default::default() };
        assert_eq!(hits.shown(10.5), Some((Hit::Full, 1.0)));
        assert!(hits.shown(10.0 + SHOWN - FADING / 2.0).is_some_and(|(_, opacity)| (opacity - 0.5).abs() < 1e-3));
        assert_eq!(hits.shown(10.01 + SHOWN), None);
        hits.last = None;
        assert_eq!(hits.shown(0.0), None);
    }
}
