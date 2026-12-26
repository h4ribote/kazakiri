//! Trees and things that no longer stand as the map placed them.

use kazakiri_data::Id;
use kazakiri_terrain::layout::ThingId;
use kazakiri_terrain::{Felled, Tree};
use std::collections::BTreeMap;

/// What is left in the place of a thing.
#[derive(Clone, Debug, PartialEq)]
pub enum Fate {
    /// Another prop, such as a ruin.
    Stands(Id),
    /// The thing, or the prop that stood in its place, lies on the ground with its top in this direction, clockwise from north. Broad things are pressed flat instead.
    Lies(Option<Id>, f64),
    Gone,
}

/// Changed things with every change in its order. The list only grows, so that a reader finds what is new behind the number of changes that it already knows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changes {
    log: Vec<ThingId>,
    fates: BTreeMap<ThingId, Fate>,
}

impl Changes {
    /// Notes the end of what stood in the place of a thing, with the prop that it leaves and the direction in which something has pushed it over.
    pub fn note(&mut self, thing: ThingId, ruin: Option<Id>, push: Option<f64>) {
        let before = self.fates.remove(&thing);
        let fate = match (ruin, push) {
            (Some(ruin), _) => Fate::Stands(ruin),
            (None, Some(heading)) => Fate::Lies(if let Some(Fate::Stands(id)) = before { Some(id) } else { None }, heading),
            (None, None) => Fate::Gone,
        };
        self.fates.insert(thing, fate);
        self.log.push(thing);
    }

    /// Takes over what is new in the list of the simulation, which only grows as well.
    pub fn follow(&mut self, losses: &[kazakiri_sim::Loss]) {
        for loss in &losses[self.log.len()..] {
            self.note(loss.thing, loss.ruin.clone(), loss.push);
        }
    }

    pub fn fate(&self, thing: ThingId) -> Option<&Fate> {
        self.fates.get(&thing)
    }

    /// Changed things in the order of the changes. A thing that has changed twice appears twice.
    pub fn log(&self) -> &[ThingId] {
        &self.log
    }

    /// Every changed thing once.
    pub fn things(&self) -> impl Iterator<Item = ThingId> {
        self.fates.keys().copied()
    }
}

/// Everything that squares have to show differently from the map.
#[derive(Clone, Debug, Default)]
pub struct Lost {
    pub trees: Felled,
    pub things: Changes,
}

/// Single new entry of `Lost`.
#[derive(Clone, Copy)]
pub enum Loss<'a> {
    Tree(&'a Tree),
    Thing(ThingId),
}

impl Lost {
    /// Entries of a later state that are not in this one.
    pub fn fresh<'a>(&self, trees: &'a Felled, things: &'a Changes) -> impl Iterator<Item = Loss<'a>> {
        let trees = trees.falls()[self.trees.falls().len()..].iter().map(|f| Loss::Tree(&f.tree));
        trees.chain(things.log()[self.things.log().len()..].iter().map(|id| Loss::Thing(*id)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_of_the_simulation_is_followed() {
        let loss = |thing: u32, ruin: Option<&str>, push: Option<f64>| kazakiri_sim::Loss { thing: ThingId(thing), ruin: ruin.map(Id::from), push };
        let mut losses = vec![loss(1, None, Some(0.5)), loss(2, Some("a:ruin"), None)];
        let mut changes = Changes::default();
        changes.follow(&losses);
        losses.extend([loss(3, None, None), loss(2, None, None)]);
        changes.follow(&losses);
        changes.follow(&losses);
        assert_eq!(changes.log(), [1, 2, 3, 2].map(ThingId));
        assert_eq!([1, 2, 3].map(|i| changes.fate(ThingId(i)).cloned().unwrap()), [Fate::Lies(None, 0.5), Fate::Gone, Fate::Gone]);
    }

    #[test]
    fn only_new_changes_are_reported() {
        let mut now = Changes::default();
        now.note(ThingId(4), Some("a:ruin".into()), None);
        let known = Lost { things: now.clone(), ..Lost::default() };
        let trees = Felled::default();
        assert_eq!(known.fresh(&trees, &now).count(), 0);
        now.note(ThingId(2), None, None);
        now.note(ThingId(4), None, Some(1.0));
        let fresh: Vec<ThingId> = known.fresh(&trees, &now).filter_map(|l| if let Loss::Thing(id) = l { Some(id) } else { None }).collect();
        assert_eq!(fresh, [ThingId(2), ThingId(4)]);
        // The ruin lies there, and not the thing that it was.
        assert_eq!(now.fate(ThingId(4)), Some(&Fate::Lies(Some("a:ruin".into()), 1.0)));
        assert_eq!((now.fate(ThingId(2)), now.fate(ThingId(1))), (Some(&Fate::Gone), None));
    }
}
