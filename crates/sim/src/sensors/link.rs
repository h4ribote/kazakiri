//! Datalinks: reports about contacts and about the end of units, on their way to the members of a net.

use super::sonar::Bearing;
use super::{Airwaves, Antenna, Scene, above_horizon};
use crate::picture::{Contact, Times, find, flies, merge, merge_all};
use crate::statics::Statics;
use crate::unit::{SideId, UnitId};
use crate::world::{STEPS_PER_TICK, TICK, World};
use glam::DVec3;
use kazakiri_data::unit::Class;
use kazakiri_data::unit::component::{Component, Datalink};
use kazakiri_terrain::Terrain;
use std::collections::BTreeSet;

/// Distance in metres from which the crew of a unit sees by itself that another one burns, sinks or falls.
const SMOKE: f64 = 4000.0;
/// Ticks between two times at which a member of a net gets its reports.
const HEARING: u64 = 4;

/// Contacts and ends of units that a datalink sends.
pub(super) struct Report {
    pub due: f64,
    pub from: UnitId,
    pub component: usize,
    /// It passes on what the unit has heard on another net.
    pub relayed: bool,
    /// Sorted by id.
    pub contacts: Vec<Contact>,
    /// Directions in which something is heard in the water.
    pub bearings: Vec<Bearing>,
    pub lost: BTreeSet<UnitId>,
}

/// Reports put together: the best contacts, sorted by id, and units that have come to their end.
#[derive(Default)]
struct News {
    contacts: Vec<Contact>,
    bearings: Vec<Bearing>,
    lost: BTreeSet<UnitId>,
}

impl News {
    fn add(&mut self, contacts: &[Contact], bearings: &[Bearing], lost: &BTreeSet<UnitId>, now: f64) {
        merge_all(&mut self.contacts, contacts, now);
        self.bearings.extend_from_slice(bearings);
        self.lost.extend(lost);
    }
}

/// Origin of news: the unit and the component of the antenna, and whether it passes on what the unit has heard on another net.
type Origin = (UnitId, usize, bool);

/// Everything that arrives in one tick.
pub(super) struct Arrival {
    news: Vec<(Origin, News)>,
    /// The same put together for members of a net that hear the senders with the given indices.
    bundles: Vec<(Vec<usize>, News)>,
}

impl Arrival {
    fn new(reports: Vec<Report>, now: f64) -> Arrival {
        let mut news: Vec<(Origin, News)> = vec![];
        for report in reports {
            let from = (report.from, report.component, report.relayed);
            let i = news.iter().position(|(f, _)| *f == from).unwrap_or_else(|| {
                news.push((from, News::default()));
                news.len() - 1
            });
            news[i].1.add(&report.contacts, &report.bearings, &report.lost, now);
        }
        Arrival { news, bundles: vec![] }
    }

    /// Index of the bundle for a unit, or `None` if it hears nobody else. Its own reports may be among the others, because they tell it nothing new.
    fn heard_by(&mut self, unit: UnitId, mut hears: impl FnMut(Origin) -> bool, now: f64) -> Option<usize> {
        let heard: Vec<usize> = (0..self.news.len()).filter(|i| hears(self.news[*i].0)).collect();
        if heard.iter().all(|i| self.news[*i].0.0 == unit) {
            return None;
        }
        Some(self.bundles.iter().position(|(from, _)| *from == heard).unwrap_or_else(|| {
            let mut bundle = News::default();
            heard.iter().map(|i| &self.news[*i].1).for_each(|n| bundle.add(&n.contacts, &n.bearings, &n.lost, now));
            self.bundles.push((heard, bundle));
            self.bundles.len() - 1
        }))
    }
}

impl World {
    /// Tells the units that notice it that a unit has come to its end, which ends its contact. They report it over their datalinks.
    ///
    /// The one whose hit has ended it notices it, an optic that watches it, and a crew that is near and has a free view. A radar only sees that flying targets fall or break up. The echo of others is lost to it, and it learns no more. Whoever has tracked a ship or a submarine by its sound hears from far away how its hull breaks.
    pub(crate) fn witness(&mut self, gone: UnitId, by: Option<UnitId>) {
        let now = self.time();
        let World { units, airwaves, terrain, statics, pictures, layer, .. } = self;
        let body = &units[units.binary_search_by_key(&gone, |u| u.id).expect("the unit still exists")];
        let class = body.class();
        // Place of a hull that breaks in the water.
        let hull = matches!(class, Class::Ship | Class::Submarine).then(|| body.keel());
        // The end of a mine throws up a column of water.
        let top = if class == Class::Mine { body.position.with_y(1.0) } else { body.position + DVec3::Y * body.kind.hull.high.y };
        let far = SMOKE.min(self.visibility);
        for unit in units.iter_mut().filter(|u| u.alive() && u.id != gone) {
            let contact = unit.senses.known.iter().find(|c| c.unit == gone);
            let (times, under) = (contact.map(|c| c.times), contact.is_some_and(|c| c.under));
            let tracks = hull.is_some() && (under || unit.senses.sounds.iter().any(|s| s.unit == gone));
            if times.is_none() && !tracks {
                continue;
            }
            let eye = unit.position + DVec3::Y * unit.kind.hull.high.y;
            let hears = tracks && hull.is_some_and(|at| unit.hears_break(terrain, *layer, at) && airwaves.is_open(terrain, (unit.id, unit.keel()), (gone, at), now));
            let watches = hears || times.is_some_and(|t| now <= t.viewed || (flies(class) && now <= t.watched));
            let mut sees = || times.is_some() && class != Class::Decoy && unit.kind.def.fights() && eye.distance(top) < far && airwaves.line(terrain, statics, (unit.id, eye), (gone, top), now).1;
            if by != Some(unit.id) && !watches && !sees() {
                continue;
            }
            unit.senses.lost.insert(gone);
            unit.senses.forget_lost();
            if let Some(side) = unit.side {
                pictures[side.0].strike_out(gone);
            }
            for (component, e) in unit.kind.equipment.iter().enumerate() {
                if let Component::Datalink(link) = &e.spec
                    && link.mode.tells()
                {
                    airwaves.reports.push(Report { due: now + *link.delay, from: unit.id, component, relayed: false, contacts: vec![], bearings: vec![], lost: BTreeSet::from([gone]) });
                }
            }
        }
    }

    /// Hands the reports that have arrived to the members of the net that hear the sender. Every member listens in some ticks only, and then gets everything since the last time at once.
    pub(super) fn deliver(&mut self, scene: &Scene, now: f64) {
        let tick = self.steps / STEPS_PER_TICK;
        let (due, waiting): (Vec<Report>, Vec<Report>) = std::mem::take(&mut self.airwaves.reports).into_iter().partition(|r| r.due <= now + TICK / 2.0);
        self.airwaves.reports = waiting;
        let mut arrivals = std::mem::take(&mut self.airwaves.arrivals);
        arrivals.push_back(Arrival::new(due, now));
        if arrivals.len() > HEARING as usize {
            arrivals.pop_front();
        }
        // Most members of a net hear the same senders, so that what these have sent is put together only once.
        let mut bundles: Vec<(Vec<Option<usize>>, News)> = vec![];
        // Number of the net of every antenna, because names take longer to compare.
        let mut names: Vec<(Option<SideId>, &str)> = vec![];
        let nets: Vec<usize> = scene
            .links
            .iter()
            .map(|l| (scene.bodies[l.body].side, l.spec.net.as_str()))
            .map(|name| {
                names.iter().position(|n| *n == name).unwrap_or_else(|| {
                    names.push(name);
                    names.len() - 1
                })
            })
            .collect();
        let World { airwaves, terrain, statics, units, .. } = &mut *self;
        let mut hears = |receiver: usize, (from, component, _): Origin| {
            // The antennas are in the order of the units and their components.
            let Ok(i) = scene.links.binary_search_by_key(&(from, component), |l| (scene.bodies[l.body].id, l.component)) else { return false };
            nets[i] == nets[receiver] && airwaves.joins(terrain, statics, scene, [&scene.links[i], &scene.links[receiver]], now)
        };
        let relayed = arrivals.back().map_or(vec![], |newest| relay(scene, newest, &mut hears, now));
        for (l, link) in scene.links.iter().enumerate() {
            let to = &scene.bodies[link.body];
            if !(tick + to.id.0 as u64).is_multiple_of(HEARING) {
                continue;
            }
            let mut hears = |from: Origin| hears(l, from);
            let receiver = units.binary_search_by_key(&to.id, |u| u.id).unwrap();
            if let Some(target) = units[receiver].quarry() {
                // A missile in flight listens for news about its target only, and what comes over a relay is too old to steer by.
                let news = arrivals.iter().flat_map(|a| &a.news).filter(|((.., relayed), _)| !relayed).filter_map(|(from, n)| Some((*from, find(&n.contacts, target)?)));
                let heard: Vec<&Contact> = news.filter(|(from, _)| hears(*from)).map(|(_, c)| c).collect();
                heard.into_iter().for_each(|c| merge(&mut units[receiver].senses.known, c, now));
                continue;
            }
            let heard: Vec<Option<usize>> = arrivals.iter_mut().map(|a| a.heard_by(to.id, &mut hears, now)).collect();
            if heard.iter().all(|h| h.is_none()) {
                continue;
            }
            let i = bundles.iter().position(|(from, _)| *from == heard).unwrap_or_else(|| {
                let mut bundle = News::default();
                arrivals.iter().zip(&heard).filter_map(|(a, h)| Some(&a.bundles[(*h)?].1)).for_each(|n| bundle.add(&n.contacts, &n.bearings, &n.lost, now));
                bundles.push((heard, bundle));
                bundles.len() - 1
            });
            let unit = &mut units[receiver];
            unit.join(&bundles[i].1.bearings);
            merge_all(&mut unit.senses.known, &bundles[i].1.contacts, now);
            unit.senses.lost.extend(&bundles[i].1.lost);
            // Some reports about them may still have been on their way.
            unit.senses.forget_lost();
        }
        self.airwaves.arrivals = arrivals;
        self.airwaves.reports.extend(relayed);
    }
}

impl Airwaves {
    /// Whether the first of two antennas on the same net tells the second one what it knows: both are near enough, and nothing lies between them.
    pub(super) fn joins(&mut self, terrain: &Terrain, statics: &Statics, scene: &Scene, [a, b]: [&Antenna<Datalink>; 2], now: f64) -> bool {
        let range = a.spec.range.min(*b.spec.range);
        let id = |l: &Antenna<Datalink>| scene.bodies[l.body].id;
        a.spec.mode.tells() && b.spec.mode.hears() && a.place.distance_squared(b.place) <= range * range && above_horizon(a.place, b.place) && self.line(terrain, statics, (id(a), a.place), (id(b), b.place), now).0
    }
}

/// What the units with a relay pass on of the news of a tick. Nobody may fire by it, because a relay does not tell what a fire radar measures at the moment.
fn relay(scene: &Scene, arrival: &Arrival, mut hears: impl FnMut(usize, Origin) -> bool, now: f64) -> Vec<Report> {
    let mut reports = vec![];
    for (i, over) in scene.links.iter().enumerate() {
        let others = scene.links.iter().enumerate().filter(|(k, l)| l.body == over.body && *k != i);
        let from: Vec<usize> = others.filter(|(_, l)| l.spec.relays || over.spec.relays).map(|(k, _)| k).collect();
        if from.is_empty() || !over.spec.mode.tells() {
            continue;
        }
        let me = scene.bodies[over.body].id;
        let mut heard = News::default();
        for (origin, news) in arrival.news.iter().filter(|((sender, _, relayed), _)| !relayed && *sender != me) {
            if from.iter().any(|k| hears(*k, *origin)) {
                heard.add(&news.contacts, &news.bearings, &news.lost, now);
            }
        }
        if heard.contacts.is_empty() && heard.bearings.is_empty() && heard.lost.is_empty() {
            continue;
        }
        let delay = *over.spec.delay;
        heard.contacts.iter_mut().for_each(|c| c.times = Times { lit: f64::NEG_INFINITY, ..c.times.reported(delay) });
        reports.push(Report { due: now + delay, from: me, component: over.component, relayed: true, contacts: heard.contacts, bearings: heard.bearings, lost: heard.lost });
    }
    reports
}
