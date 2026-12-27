//! Datalinks: reports about contacts and about the end of units, on their way to the members of a net.

use super::{Scene, above_horizon};
use crate::mission::fights;
use crate::picture::{Contact, find, flies, merge, merge_all};
use crate::unit::{SideId, UnitId};
use crate::world::{STEPS_PER_TICK, TICK, World};
use glam::DVec3;
use kazakiri_data::unit::Class;
use kazakiri_data::unit::component::Component;
use std::collections::BTreeSet;

/// Distance in metres from which the crew of a unit sees by itself that another one burns, sinks or falls.
const SMOKE: f64 = 4000.0;
/// Ticks between two times at which a member of a net gets its reports.
const HEARING: u64 = 4;

/// Contacts of one look, or the end of a unit, that a datalink sends.
pub(super) struct Report {
    pub due: f64,
    pub from: UnitId,
    pub component: usize,
    /// Sorted by id.
    pub contacts: Vec<Contact>,
    pub lost: Option<UnitId>,
}

/// Reports put together: the best contacts, sorted by id, and units that have come to their end.
#[derive(Default)]
struct News {
    contacts: Vec<Contact>,
    lost: BTreeSet<UnitId>,
}

impl News {
    fn add(&mut self, contacts: &[Contact], lost: impl IntoIterator<Item = UnitId>, now: f64) {
        merge_all(&mut self.contacts, contacts, now);
        self.lost.extend(lost);
    }
}

/// Everything that arrives in one tick.
pub(super) struct Arrival {
    /// What each antenna has sent, given by its unit and component.
    news: Vec<((UnitId, usize), News)>,
    /// The same put together for members of a net that hear the senders with the given indices.
    bundles: Vec<(Vec<usize>, News)>,
}

impl Arrival {
    fn new(reports: Vec<Report>, now: f64) -> Arrival {
        let mut news: Vec<((UnitId, usize), News)> = vec![];
        for report in reports {
            let from = (report.from, report.component);
            let i = news.iter().position(|(f, _)| *f == from).unwrap_or_else(|| {
                news.push((from, News::default()));
                news.len() - 1
            });
            news[i].1.add(&report.contacts, report.lost, now);
        }
        Arrival { news, bundles: vec![] }
    }

    /// Index of the bundle for a unit, or `None` if it hears nobody else. Its own reports may be among the others, because they tell it nothing new.
    fn heard_by(&mut self, unit: UnitId, mut hears: impl FnMut((UnitId, usize)) -> bool, now: f64) -> Option<usize> {
        let heard: Vec<usize> = (0..self.news.len()).filter(|i| hears(self.news[*i].0)).collect();
        if heard.iter().all(|i| self.news[*i].0.0 == unit) {
            return None;
        }
        Some(self.bundles.iter().position(|(from, _)| *from == heard).unwrap_or_else(|| {
            let mut bundle = News::default();
            heard.iter().map(|i| &self.news[*i].1).for_each(|n| bundle.add(&n.contacts, n.lost.iter().copied(), now));
            self.bundles.push((heard, bundle));
            self.bundles.len() - 1
        }))
    }
}

impl World {
    /// Tells the units that notice it that a unit has come to its end, which ends its contact. They report it over their datalinks.
    ///
    /// The one whose hit has ended it notices it, an optic that watches it, and a crew that is near and has a free view. A radar only sees that flying targets fall or break up. The echo of others is lost to it, and it learns no more.
    pub(crate) fn witness(&mut self, gone: UnitId, by: Option<UnitId>) {
        let now = self.time();
        let World { units, airwaves, terrain, statics, pictures, .. } = self;
        let body = &units[units.binary_search_by_key(&gone, |u| u.id).expect("the unit still exists")];
        let (class, top) = (body.class(), body.position + DVec3::Y * body.kind.hull.high.y);
        let far = SMOKE.min(self.visibility);
        for unit in units.iter_mut().filter(|u| u.alive() && u.id != gone) {
            let Some(times) = unit.senses.known.iter().find(|c| c.unit == gone).map(|c| c.times) else { continue };
            let eye = unit.position + DVec3::Y * unit.kind.hull.high.y;
            let watches = now <= times.viewed || (flies(class) && now <= times.watched);
            let mut sees = || class != Class::Decoy && fights(unit.class()) && eye.distance(top) < far && airwaves.line(terrain, statics, (unit.id, eye), (gone, top), now).1;
            if by != Some(unit.id) && !watches && !sees() {
                continue;
            }
            unit.senses.lost.insert(gone);
            unit.senses.forget_lost();
            if let Some(side) = unit.side {
                pictures[side.0].strike_out(gone);
            }
            for (component, e) in unit.kind.equipment.iter().enumerate() {
                if let Component::Datalink(link) = &e.spec {
                    airwaves.reports.push(Report { due: now + *link.delay, from: unit.id, component, contacts: vec![], lost: Some(gone) });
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
        for (link, net) in scene.links.iter().zip(&nets) {
            let to = &scene.bodies[link.body];
            if !(tick + to.id.0 as u64).is_multiple_of(HEARING) {
                continue;
            }
            let mut hears = |(from, component): (UnitId, usize)| {
                // The antennas are in the order of the units and their components.
                let Ok(i) = scene.links.binary_search_by_key(&(from, component), |l| (scene.bodies[l.body].id, l.component)) else { return false };
                let sender = &scene.links[i];
                let range = link.spec.range.min(*sender.spec.range);
                let connected = nets[i] == *net && sender.place.distance_squared(link.place) <= range * range;
                connected && above_horizon(sender.place, link.place) && self.airwaves.line(&self.terrain, &self.statics, (from, sender.place), (to.id, link.place), now).0
            };
            let receiver = self.units.binary_search_by_key(&to.id, |u| u.id).unwrap();
            if let Some(target) = self.units[receiver].quarry() {
                // A missile in flight listens for news about its target only.
                let news = arrivals.iter().flat_map(|a| &a.news).filter_map(|(from, n)| Some((*from, find(&n.contacts, target)?)));
                let heard: Vec<&Contact> = news.filter(|(from, _)| hears(*from)).map(|(_, c)| c).collect();
                heard.into_iter().for_each(|c| merge(&mut self.units[receiver].senses.known, c, now));
                continue;
            }
            let heard: Vec<Option<usize>> = arrivals.iter_mut().map(|a| a.heard_by(to.id, &mut hears, now)).collect();
            if heard.iter().all(|h| h.is_none()) {
                continue;
            }
            let i = bundles.iter().position(|(from, _)| *from == heard).unwrap_or_else(|| {
                let mut bundle = News::default();
                arrivals.iter().zip(&heard).filter_map(|(a, h)| Some(&a.bundles[(*h)?].1)).for_each(|n| bundle.add(&n.contacts, n.lost.iter().copied(), now));
                bundles.push((heard, bundle));
                bundles.len() - 1
            });
            let senses = &mut self.units[receiver].senses;
            merge_all(&mut senses.known, &bundles[i].1.contacts, now);
            senses.lost.extend(&bundles[i].1.lost);
            // Some reports about them may still have been on their way.
            senses.forget_lost();
        }
        self.airwaves.arrivals = arrivals;
    }
}
