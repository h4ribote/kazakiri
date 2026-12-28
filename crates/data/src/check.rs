//! Checks of names with which definitions refer to each other and to their own entries.

use crate::map::{Layer, Object};
use crate::mission::{Action, Condition, Mark, Mission, Orders, Placement, Start};
use crate::pack::{Definition, Entry, Usability};
use crate::panel::Cockpit;
use crate::plant::Growths;
use crate::problem::{Item, Problem, guarded, hint};
use crate::quantity::{Length, Point};
use crate::surface::Border;
use crate::unit::component::{Goods, Launcher, LinkMode, OpticRole, RadarRole, Sense, Supply};
use crate::unit::{Class, Component, Motion, Unit};
use crate::{Composition, Id, IndexMap, Library, Map, Model, Plant, Prop, Style, Surface, fit, glb, instrument, model, sense, tint};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

/// Mistakes with the entries that contain them.
type Found = Vec<(Item, String)>;

impl Library {
    /// Finds names that refer to nothing in all definitions, units whose entries contradict each other, and missions that cannot work. Mistakes that need the simulation, such as unknown signals, are not among them.
    ///
    /// Every definition with an inherited mistake reports it; `Problem::tidy` reduces them to one.
    pub fn check(&self) -> Vec<Problem> {
        let units = self.check_all(&self.units, |id, entry, uses| [self.unit(&entry.value, uses), fit::check(self, id, &entry.value)].concat());
        let models = self.check_all(&self.models, |id, entry, _| model(&entry.value, &entry.folder, &|items| self.cause(Model::KIND, id, items)));
        let props = self.check_all(&self.props, |id, entry, uses| [self.prop(id, &entry.value, uses), tint::check(self, &entry.value)].concat());
        let surfaces = self.check_all(&self.surfaces, |_, entry, uses| self.surface(&entry.value, uses));
        let styles = self.check_all(&self.styles, |id, entry, uses| self.style(id, &entry.value, uses));
        let compositions = self.check_all(&self.compositions, |_, entry, uses| self.composition(&entry.value, uses));
        let maps = self.check_all(&self.maps, |id, entry, uses| self.map(id, &entry.value, &entry.folder, uses));
        let missions = self.check_all(&self.missions, |_, entry, uses| [self.mission(&entry.value, uses), sense::check(self, &entry.value), self.unseen_targets(&entry.value)].concat());
        [units, models, props, surfaces, styles, compositions, maps, missions].concat()
    }

    /// Finds names in a mission that refer to nothing.
    pub fn check_mission(&self, mission: &Mission) -> Vec<String> {
        let mut uses = vec![];
        let mut found = self.mission(mission, &mut uses);
        found.extend(uses.into_iter().filter_map(|(item, kind, id)| Some((item, self.reference(id.pack(), kind, id)?))));
        found.into_iter().map(|(item, message)| format!("{item}: {message}")).collect()
    }

    fn check_all<'a, T: Definition>(&'a self, all: &'a std::collections::BTreeMap<Id, Entry<T>>, check: impl Fn(&'a Id, &'a Entry<T>, &mut Uses<'a>) -> Found) -> Vec<Problem> {
        let mut problems = vec![];
        for (id, entry) in all {
            let mut uses = vec![];
            let mut found = guarded(|| check(id, entry, &mut uses)).unwrap_or_else(|message| vec![(Item::default(), message)]);
            for (item, kind, target) in uses {
                // Patches may use what their own pack requires, even if the pack of the definition does not.
                let user = self.sources.author(T::KIND, id, &item).unwrap_or(id.pack());
                let mistake = self.reference(user, kind, target).or_else(|| self.sources.reach_mistake(user, target));
                found.extend(mistake.map(|message| (item, message)));
            }
            problems.extend(found.into_iter().map(|(item, message)| self.problem(T::KIND, id, item, message)));
        }
        problems
    }

    /// Mistake in the name of another definition that a pack uses. Those that were reported while loading give none.
    fn reference(&self, user: &str, kind: &'static str, id: &Id) -> Option<String> {
        fn names<T>(all: &std::collections::BTreeMap<Id, Entry<T>>) -> Vec<&str> {
            all.keys().map(|id| id.0.as_str()).collect()
        }
        let known = |kind: &'static str| match kind {
            Unit::KIND => names(&self.units),
            Model::KIND => names(&self.models),
            Prop::KIND => names(&self.props),
            Plant::KIND => names(&self.plants),
            Surface::KIND => names(&self.surfaces),
            Style::KIND => names(&self.styles),
            Composition::KIND => names(&self.compositions),
            Map::KIND => names(&self.maps),
            _ => names(&self.missions),
        };
        let own = known(kind);
        if own.contains(&id.0.as_str()) {
            return None;
        }
        match self.sources.usability(kind, id) {
            Usability::Broken => None,
            Usability::Abstract => Some(format!("the {kind} \"{id}\" is abstract and can only be extended")),
            Usability::Usable | Usability::Unknown => {
                // Models often have the name of what they show, and say least about it.
                let others = [Unit::KIND, Prop::KIND, Plant::KIND, Surface::KIND, Style::KIND, Composition::KIND, Map::KIND, Mission::KIND, Model::KIND];
                if let Some(other) = others.into_iter().filter(|other| *other != kind).find(|other| known(other).contains(&id.0.as_str())) {
                    return Some(format!("there is no {kind} \"{id}\", only a {other} with this name"));
                }
                let usable = own.into_iter().chain(self.sources.broken(kind)).filter(|name| self.sources.reach_mistake(user, &Id::from(*name)).is_none());
                Some(format!("there is no {kind} \"{id}\"; {}", hint(&id.0, usable)))
            }
        }
    }

    fn unit<'a>(&'a self, unit: &'a Unit, uses: &mut Uses<'a>) -> Found {
        let mut found = vec![];
        let top = Item::default();
        uses.extend(unit.model.iter().map(|id| (top.key("model"), Model::KIND, id)));
        // The mounts of a missing model are unknown, which its own mistake covers.
        let model = unit.model.as_ref().map(|id| self.models.get(id).map(|e| &e.value));
        for (name, component) in &unit.components {
            let at = top.key("components").key(name);
            match component {
                Component::Launcher(c) => {
                    uses.push((at.key("unit"), Unit::KIND, &c.unit));
                    uses.extend(c.rack.iter().map(|id| (at.key("rack"), Model::KIND, id)));
                }
                Component::FireControl(c) => {
                    let mistakes = c.weapons.iter().enumerate().filter_map(|(i, w)| Some((at.key("weapons").index(i), weapon(unit, w)?)));
                    found.extend(mistakes);
                    found.extend(c.directors.iter().enumerate().filter_map(|(i, d)| Some((at.key("directors").index(i), radar(unit, d)?))));
                }
                Component::Radar(_) => {}
                Component::Sonar(_) => {}
                Component::Optic(c) => {
                    let warm = |class: &Class| self.units.values().any(|u| u.value.class == *class && u.value.heat.is_some());
                    if c.senses == Sense::Heat && !Class::ALL.iter().any(|class| class.sought(&c.detects) && warm(class)) {
                        found.push((at.key("detects"), "no unit of these classes has a \"heat\", so that the optic never finds anything".into()));
                    }
                }
                Component::Jammer(c) => found.extend(self.silence(&c.band).map(|message| (at.key("band"), message))),
                Component::Warning(c) => found.extend(c.bands.iter().enumerate().filter_map(|(i, band)| Some((at.key("bands").index(i), self.silence(band)?)))),
                Component::Datalink(_) => {}
                Component::Gun(_) => {}
                Component::Hold(c) => found.extend(c.mounts.is_empty().then(|| (at.key("mounts"), "at least one exit is needed, as in [\"ramp\"]".into()))),
                Component::Supply(c) => found.extend(supply(&at, c)),
                Component::Deck(c) => {
                    found.extend(c.mounts.is_empty().then(|| (at.key("mounts"), "at least one place for a helicopter is needed, as in [\"helipad\"]".into())));
                    found.extend((!matches!(unit.motion, Motion::Ship(_))).then(|| (at.key("type"), "only ships have a deck".into())));
                    let halves = c.starts.iter().filter(|(_, s)| s.to.is_some() != s.speed.is_some());
                    found.extend(halves.map(|(name, _)| (at.key("starts").key(name), "a catapult needs both \"to\" and \"speed\", and a free run has neither".into())));
                    if let Some(Some(model)) = &model {
                        let others = c.places().filter(|(entry, _)| *entry != "mounts");
                        found.extend(others.filter_map(|(entry, mount)| Some((at.key(entry), missing("the model has no mount", mount, &model.mounts)?))));
                    }
                }
                Component::Warhead(_) => {}
                Component::Wire(_) => {}
            }
            let entry = at.key(component.mounting());
            let mounts: Vec<(Item, &str)> = match component.mounting() {
                "mounts" => component.mounts().into_iter().enumerate().map(|(i, m)| (entry.index(i), m)).collect(),
                _ => component.mount().map(|m| (entry, m)).into_iter().collect(),
            };
            for (item, mount) in mounts {
                match &model {
                    None => found.push((item, format!("the unit has no model, and therefore no mount \"{mount}\""))),
                    Some(Some(model)) => found.extend(missing("the model has no mount", mount, &model.mounts).map(|message| (item, message))),
                    Some(None) => {}
                }
            }
        }
        found.extend(self::setup(unit, model.flatten()));
        found
    }

    /// Mistake in the name of a band in which no radar of any unit works.
    fn silence(&self, band: &str) -> Option<String> {
        let bands: BTreeSet<&str> = self.units.values().flat_map(|u| u.value.components.values()).filter_map(|c| if let Component::Radar(r) = c { Some(r.band.as_str()) } else { None }).collect();
        (!bands.contains(band)).then(|| format!("no radar has the band \"{band}\", so that this has no effect; {}", hint(band, bands)))
    }

    /// Finds orders to attack a class that neither the unit itself nor anybody on its nets can detect.
    fn unseen_targets(&self, mission: &Mission) -> Found {
        let kind = |name: &str| mission.units.get(name).and_then(|p| Some((&p.side, &self.units.get(&p.unit)?.value)));
        let nets = |unit: &Unit, suits: fn(LinkMode) -> bool| unit.components.values().filter_map(|c| if let Component::Datalink(l) = c { suits(l.mode).then(|| l.net.clone()) } else { None }).collect::<Vec<_>>();
        let detects = |unit: &Unit, class: Class, warm: bool| {
            unit.components.values().any(|c| match c {
                Component::Radar(r) => r.role != RadarRole::Seeker && class.sought(&r.detects),
                Component::Optic(o) => o.role != OpticRole::Seeker && class.sought(&o.detects) && (o.senses == Sense::Shape || warm),
                _ => false,
            })
        };
        // Some receivers find whatever transmits in their bands.
        let hears = |unit: &Unit, target: &Unit| {
            let bands: Vec<&String> = target.components.values().filter_map(|c| if let Component::Radar(r) = c { (r.role != RadarRole::Seeker).then_some(&r.band) } else { None }).collect();
            unit.components.values().any(|c| matches!(c, Component::Warning(w) if w.locates.is_some() && bands.iter().any(|b| w.bands.contains(b))))
        };
        let top = Item::default();
        let given = mission.units.iter().map(|(name, p)| (top.key("units").key(name).key("orders"), name, &p.orders));
        let later = mission.triggers.iter().flat_map(|(name, t)| {
            let at = top.key("triggers").key(name).key("do");
            t.actions.iter().enumerate().filter_map(move |(i, a)| if let Action::Order { unit, orders } = a { Some((at.index(i).key("order").key("orders"), unit, &**orders)) } else { None })
        });
        let mut found = vec![];
        for (item, name, orders) in given.chain(later) {
            let Some((side, unit)) = kind(name) else { continue };
            let own = nets(unit, LinkMode::hears);
            let linked = |n: &String| kind(n).is_some_and(|(s, u)| n == name || (s == side && nets(u, LinkMode::tells).iter().any(|net| own.contains(net))));
            let helpers: Vec<&Unit> = mission.units.keys().filter(|n| linked(n)).filter_map(|n| Some(&**kind(n)?.1)).collect();
            for (i, target) in orders.attack.iter().enumerate() {
                // Radars never show the own side, which is a mistake of another kind.
                let Some((_, target)) = kind(target).filter(|(s, _)| *s != side) else { continue };
                if !helpers.iter().any(|u| detects(u, target.class, target.heat.is_some()) || hears(u, target)) {
                    found.push((item.key("attack").index(i), format!("no radar or optic of \"{name}\", or of a unit of its side on the same net, detects the class \"{}\", so that the order has no effect", target.class)));
                }
            }
            // That others cannot hunt at all is a mistake of another kind.
            let sails = matches!(unit.motion, Motion::Ship(_));
            let hunt = orders.hunt.as_ref().filter(|_| sails || matches!(unit.motion, Motion::Aircraft(_)));
            for (i, class) in hunt.iter().flat_map(|h| h.classes.iter().enumerate()) {
                let at = item.key("hunt").key("classes").index(i);
                // Only ships roll charges into the water, and guns that are fixed to an aircraft serve only against other aircraft.
                let sinks = |id: &Id| self.units.get(id).is_some_and(|u| matches!(&u.value.motion, Motion::Missile(m) if m.sinks.is_some()));
                let serves = |c: &Component| match c {
                    Component::Launcher(l) => (l.needs_target || sails && sinks(&l.unit)) && class.attacked(&l.against),
                    Component::Gun(g) => *class == Class::Aircraft && g.turret.is_none(),
                    _ => false,
                };
                let hears = |u: &Unit| sails && u.components.values().any(|c| matches!(c, Component::Sonar(s) if s.seeks(*class)));
                if !helpers.iter().any(|u| detects(u, *class, true) || hears(u)) {
                    let sensors = if sails { "radar, optic or sonar" } else { "radar or optic" };
                    found.push((at, format!("no {sensors} of \"{name}\", or of a unit of its side on the same net, detects the class \"{class}\"")));
                } else if !unit.components.values().any(serves) {
                    found.push((at, format!("\"{name}\" has no weapon against the class \"{class}\"")));
                }
            }
        }
        found
    }

    fn prop<'a>(&'a self, id: &Id, prop: &'a Prop, uses: &mut Uses<'a>) -> Found {
        let top = Item::default();
        uses.push((top.key("model"), Model::KIND, &prop.model));
        uses.extend(prop.ruin.iter().map(|ruin| (top.key("ruin"), Prop::KIND, ruin)));
        // The ruin of a ruin may be the first prop again, which would never come to an end.
        let mut chain = vec![id];
        while let Some(next) = self.props.get(chain[chain.len() - 1]).and_then(|p| p.value.ruin.as_ref()) {
            if chain.contains(&next) {
                return if next == id { vec![(top.key("ruin"), format!("\"{id}\" would become itself again after its destruction"))] } else { vec![] };
            }
            chain.push(next);
        }
        vec![]
    }

    /// Mistakes in plants that grow together.
    fn growth<'a>(&'a self, item: &Item, growth: &'a Growths, uses: &mut Uses<'a>) -> Found {
        let mut found = vec![];
        for (name, g) in growth {
            let at = item.key(name);
            uses.push((at.key("plant"), Plant::KIND, &g.plant));
            if g.density.is_some() == g.spacing.is_some() {
                found.push((at, "either \"density\" for plants by chance or \"spacing\" for rows is needed, and not both".into()));
            }
        }
        found
    }

    /// Mistake in the use of a prop as a piece of a wall or a row of props.
    fn pieces(&self, prop: &Id, spacing: Option<Length>) -> Option<String> {
        let joint = self.props.get(prop)?.value.joint;
        match (joint, spacing) {
            (None, None) => Some(format!("\"{prop}\" has no \"joint\" with which it could be set end to end; add the distance between the props")),
            (Some(_), Some(_)) => Some(format!("the pieces of \"{prop}\" are set end to end by their \"joint\" and cannot have another distance")),
            _ => None,
        }
    }

    /// Mistakes in props or plants that stand in a row.
    fn row<'a>(&'a self, at: &Item, prop: Option<&'a Id>, plant: Option<&'a Id>, spacing: Option<Length>, uses: &mut Uses<'a>) -> Found {
        uses.extend(prop.map(|id| (at.key("prop"), Prop::KIND, id)));
        uses.extend(plant.map(|id| (at.key("plant"), Plant::KIND, id)));
        match (prop, plant) {
            (Some(prop), None) => self.pieces(prop, spacing).map(|message| (at.key("spacing"), message)).into_iter().collect(),
            (None, Some(_)) if spacing.is_some() => vec![],
            (None, Some(_)) => vec![(at.key("spacing"), "the distance between the plants is missing".into())],
            _ => vec![(at.clone(), "either a \"prop\" or a \"plant\" is needed".into())],
        }
    }

    fn borders<'a>(&'a self, item: &Item, borders: &'a IndexMap<String, Border>, uses: &mut Uses<'a>) -> Found {
        borders.iter().flat_map(|(name, b)| self.row(&item.key(name), b.prop.as_ref(), b.plant.as_ref(), b.spacing, uses)).collect()
    }

    /// Mistake in a prop whose pieces are set end to end.
    fn joined(&self, at: Item, prop: &Id) -> Found {
        let lacks = self.props.get(prop).is_some_and(|p| p.value.joint.is_none());
        lacks.then(|| (at, format!("\"{prop}\" has no \"joint\" with which it could be set end to end"))).into_iter().collect()
    }

    fn surface<'a>(&'a self, surface: &'a Surface, uses: &mut Uses<'a>) -> Found {
        let top = Item::default();
        let mut found = self.growth(&top.key("growth"), &surface.growth, uses);
        for (name, scatter) in &surface.scatter {
            let at = top.key("scatter").key(name);
            uses.push((at.key("prop"), Prop::KIND, &scatter.prop));
            found.extend((scatter.scale[0] > scatter.scale[1]).then(|| (at.key("scale"), "the second value must not be below the first".into())));
        }
        if let Some(profile) = &surface.road {
            let at = top.key("road");
            uses.extend(profile.sign.iter().map(|id| (at.key("sign"), Prop::KIND, id)));
            if let Some(rail) = &profile.rail {
                uses.push((at.key("rail"), Prop::KIND, rail));
                found.extend(self.joined(at.key("rail"), rail));
            }
        }
        if let Some(plots) = &surface.plots {
            let at = top.key("plots");
            found.extend(self.borders(&at.key("borders"), &plots.borders, uses));
            if let Some(terraces) = &plots.terraces {
                let item = at.key("terraces").key("prop");
                found.extend(self.joined(item.clone(), &terraces.prop));
                uses.push((item, Prop::KIND, &terraces.prop));
            }
            for (name, field) in &plots.fields {
                let item = at.key("fields").key(name);
                if self.surfaces.get(&field.surface).is_some_and(|s| s.value.plots.is_some()) {
                    found.push((item.key("surface"), format!("\"{}\" is divided into fields itself", field.surface)));
                }
                found.extend((field.slope[0] >= field.slope[1]).then(|| (item.key("slope"), "the second value must be above the first".into())));
                uses.push((item.key("surface"), Surface::KIND, &field.surface));
            }
            found.extend(plots.fields.is_empty().then(|| (at.key("fields"), "at least one field is needed".into())));
        }
        found
    }

    /// Mistake in the use of a surface for a road by a pack.
    fn paves(&self, user: &str, surface: &Id) -> Option<String> {
        let known = || self.surfaces.iter().filter(|(id, s)| s.value.road.is_some() && self.sources.reach_mistake(user, id).is_none()).map(|(id, _)| id.0.as_str());
        self.surfaces.get(surface).filter(|s| s.value.road.is_none()).map(|_| format!("the surface \"{surface}\" has no \"road\" entry; {}", hint(&surface.0, known())))
    }

    fn style<'a>(&'a self, id: &Id, style: &'a Style, uses: &mut Uses<'a>) -> Found {
        let top = Item::default();
        let surfaces = [("street", Some(&style.street)), ("lane", style.lane.as_ref()), ("ground", Some(&style.ground)), ("yard", style.yard.as_ref())];
        uses.extend(surfaces.into_iter().filter_map(|(key, id)| Some((top.key(key), Surface::KIND, id?))));
        uses.extend(style.center.iter().map(|center| (top.key("center"), Composition::KIND, center)));
        uses.extend(style.extras.iter().map(|(name, e)| (top.key("extras").key(name).key("prop"), Prop::KIND, &e.prop)));
        let mut found = [self.growth(&top.key("garden"), &style.garden, uses), self.borders(&top.key("fences"), &style.fences, uses)].concat();
        for (key, surface) in [("street", Some(&style.street)), ("lane", style.lane.as_ref())] {
            found.extend(surface.and_then(|s| self.paves(id.pack(), s)).map(|message| (top.key(key), message)));
        }
        let rows = style.garden.iter().filter(|(_, g)| g.spacing.is_some() && g.density.is_none());
        found.extend(rows.map(|(name, _)| (top.key("garden").key(name).key("spacing"), "plants grow by chance in gardens; use \"density\"".into())));
        for (name, f) in &style.furniture {
            let at = top.key("furniture").key(name);
            found.extend(self.row(&at, f.prop.as_ref(), f.plant.as_ref(), Some(f.spacing), uses));
            found.extend(rises(&at, f.within));
        }
        for (name, house) in &style.houses {
            let at = top.key("houses").key(name);
            uses.push((at.key("prop"), Prop::KIND, &house.prop));
            found.extend(rises(&at, house.within));
            if self.props.get(&house.prop).is_some_and(|p| p.value.solids.is_empty()) {
                found.push((at.key("prop"), format!("\"{}\" has no \"solids\", which tell the size of a house", house.prop)));
            }
        }
        if style.houses.values().all(|h| h.count.is_some()) {
            found.push((top.key("houses"), "at least one house without \"count\" is needed".into()));
        }
        found
    }

    fn composition<'a>(&'a self, composition: &'a Composition, uses: &mut Uses<'a>) -> Found {
        let top = Item::default();
        let mut found = vec![];
        for (name, floor) in &composition.floors {
            let at = top.key("floors").key(name);
            uses.push((at.key("surface"), Surface::KIND, &floor.surface));
            if !is_convex(&floor.outline) {
                found.push((at.key("outline"), "the corners must follow each other around a convex area; divide it into several floors".into()));
            }
        }
        uses.extend(composition.props.iter().map(|(name, p)| (top.key("props").key(name).key("prop"), Prop::KIND, &p.prop)));
        if let Some(pad) = &composition.pad {
            let reach = *pad.radius + *pad.blend;
            // A mast may stand a little outside, where a line leads on.
            let far = composition.props.iter().map(|(name, p)| (name, p.at.east.hypot(p.at.north))).filter(|(_, away)| *away > 1.5 * reach);
            found.extend(far.map(|(name, away)| (top.key("props").key(name).key("at"), format!("the prop stands {away:.0}m from the center, but the \"pad\" ends at {reach:.0}m with its \"blend\"; move the prop or enlarge the pad"))));
        }
        for (name, row) in &composition.lines {
            let at = top.key("lines").key(name);
            found.extend(self.row(&at, row.prop.as_ref(), row.plant.as_ref(), row.spacing, uses));
        }
        found
    }

    fn map<'a>(&'a self, id: &Id, map: &'a Map, folder: &Path, uses: &mut Uses<'a>) -> Found {
        let top = Item::default();
        let mut found = vec![];
        found.extend(map.environment.check().err().map(|e| (top.key("environment"), e.to_string())));
        for (name, layer) in &map.layers {
            if let Layer::Heightmap { file, .. } = layer {
                found.extend(missing_file(folder, file).map(|message| (top.key("layers").key(name).key("file"), message)));
            }
        }
        for (part, growth) in [("open", &map.wild.open), ("woods", &map.wild.woods)] {
            found.extend(self.growth(&top.key("wild").key(part), growth, uses));
        }
        let half = *map.size / 2.0;
        let outside = |what: &str, p: Point| (p.east.abs().max(p.north.abs()) > half).then(|| format!("{what} lies outside of the map at [{:.0}, {:.0}]; both values must be between -{half} and {half}", p.east, p.north));
        for (name, road) in &map.roads {
            let at = top.key("roads").key(name);
            uses.push((at.key("surface"), Surface::KIND, &road.surface));
            found.extend(self.paves(id.pack(), &road.surface).map(|message| (at.key("surface"), message)));
            found.extend(road.through.iter().enumerate().filter_map(|(i, p)| Some((at.key("through").index(i), outside("the point", *p)?))));
            for (name, b) in &road.beside {
                found.extend(self.row(&at.key("beside").key(name), b.prop.as_ref(), b.plant.as_ref(), b.spacing, uses));
            }
        }
        for (name, town) in &map.towns {
            let at = top.key("towns").key(name);
            uses.push((at.key("style"), Style::KIND, &town.style));
            found.extend(outside("the town", town.at).map(|message| (at.key("at"), message)));
        }
        for (name, area) in &map.areas {
            let at = top.key("areas").key(name);
            uses.push((at.key("cover"), Surface::KIND, &area.cover));
            let circle = area.at.is_some() && area.radius.is_some();
            if circle == area.outline.is_some() || area.at.is_some() != area.radius.is_some() {
                found.push((at.clone(), "an area needs either \"at\" and \"radius\" or an \"outline\"".into()));
            }
            found.extend(area.at.and_then(|p| outside("the area", p)).map(|message| (at.key("at"), message)));
            found.extend(area.radius.filter(|r| **r > *map.size).map(|r| (at.key("radius"), format!("the radius of {:.0}m is larger than the map, whose \"size\" is {:.0}m", *r, *map.size))));
            found.extend(area.outline.iter().flatten().enumerate().filter_map(|(i, p)| Some((at.key("outline").index(i), outside("the corner", *p)?))));
        }
        for (name, line) in &map.lines {
            let at = top.key("lines").key(name);
            found.extend(self.row(&at, line.prop.as_ref(), line.plant.as_ref(), line.spacing, uses));
            found.extend(line.points.iter().enumerate().filter_map(|(i, p)| Some((at.key("points").index(i), outside("the point", *p)?))));
        }
        let field = |airfield: &Option<String>| airfield.as_ref().and_then(|f| missing("the map has no airfield", f, &map.airfields));
        for (name, group) in &map.groups {
            let at = top.key("groups").key(name);
            uses.push((at.key("composition"), Composition::KIND, &group.composition));
            found.extend(field(&group.airfield).map(|message| (at.key("airfield"), message)));
            let (middle, heading) = map.placed(group.at, group.heading, group.airfield.as_ref());
            let parts = self.compositions.get(&group.composition).into_iter().flat_map(|c| c.value.points());
            let beyond = parts.filter_map(|(part, p)| outside(&format!("the {part} of the group"), p.from(middle, heading)));
            // A group beside the map is one mistake, however many parts it has.
            found.extend(outside("the group", middle).into_iter().chain(beyond).next().map(|message| (at.key("at"), message)));
        }
        for (name, object) in &map.objects {
            let at = top.key("objects").key(name);
            found.extend(self.object(object, &at, uses));
            found.extend(field(&object.airfield).map(|message| (at.key("airfield"), message)));
            found.extend(outside("the object", map.placed(object.at, object.heading, object.airfield.as_ref()).0).map(|message| (at.key("at"), message)));
        }
        found
    }

    /// Mistakes in what an object is.
    fn object<'a>(&'a self, object: &'a Object, at: &Item, uses: &mut Uses<'a>) -> Found {
        let mut found = vec![];
        uses.extend(object.prop.iter().map(|prop| (at.key("prop"), Prop::KIND, prop)));
        uses.extend(object.unit.iter().map(|unit| (at.key("unit"), Unit::KIND, unit)));
        if object.prop.is_some() == object.unit.is_some() {
            found.push((at.clone(), "an object needs either a \"prop\" or a \"unit\"".into()));
        }
        if let Some(unit) = &object.unit {
            if self.units.get(unit).is_some_and(|u| !matches!(u.value.motion, Motion::Fixed(_))) {
                found.push((at.key("unit"), format!("\"{unit}\" is not a building; objects of a map have the motion \"fixed\", and everything else belongs to the units of a mission")));
            }
            if object.scale != 1.0 {
                found.push((at.key("scale"), "only props can have another size than their model".into()));
            }
        }
        found
    }

    fn mission<'a>(&'a self, mission: &'a Mission, uses: &mut Uses<'a>) -> Found {
        let top = Item::default();
        uses.push((top.key("map"), Map::KIND, &mission.map));
        let mut names = Names { library: self, mission, map: self.maps.get(&mission.map).map(|e| &*e.value), found: vec![] };
        // Mistakes that the map has already are its own.
        let map = names.map.filter(|m| m.environment.check().is_ok());
        let environment = map.and_then(|m| m.environment.changed(&mission.environment).check().err());
        names.found.extend(environment.map(|e| (top.key("environment"), e.to_string())));
        names.unit(&top.key("player"), &mission.player);
        if mission.units.get(&mission.player).is_some_and(|p| p.waits) {
            names.found.push((top.key("player"), format!("the unit \"{}\" waits to be spawned, but the player needs it from the start", mission.player)));
        }
        for (name, side) in &mission.sides {
            for (i, enemy) in side.enemies.iter().enumerate() {
                names.side(&top.key("sides").key(name).key("enemies").index(i), enemy);
            }
            for (i, field) in side.airfields.iter().enumerate() {
                names.airfield(&top.key("sides").key(name).key("airfields").index(i), field);
            }
        }
        for (name, placement) in &mission.units {
            let at = top.key("units").key(name);
            uses.push((at.key("unit"), Unit::KIND, &placement.unit));
            names.side(&at.key("side"), &placement.side);
            match &placement.start {
                Start::Runway(field) => names.airfield(&at.key("start").key("runway"), field),
                Start::Aboard(carrier) => names.unit(&at.key("start").key("aboard"), carrier),
                Start::Deck(berth) => names.unit(&at.key("start").key("deck").key("ship"), &berth.ship),
                Start::Approach(a) if mission.units.contains_key(&a.to) => {}
                Start::Approach(a) => names.airfield(&at.key("start").key("approach").key("to"), &a.to),
                Start::At(_) => {}
            }
            names.orders(&at.key("orders"), name, &placement.orders);
            if let Some(unit) = self.units.get(&placement.unit) {
                if matches!(placement.start, Start::Runway(_)) && !matches!(unit.value.motion, Motion::Aircraft(_) | Motion::Helicopter(_)) {
                    names.found.push((at.key("start"), "only aircraft can start on a runway".into()));
                }
                for (name, count) in &placement.loads {
                    let mistake = match launcher(&unit.value, name) {
                        Ok(l) => (*count > l.count).then(|| format!("the launcher \"{name}\" holds only {}", l.count)),
                        Err(mistake) => Some(mistake),
                    };
                    names.add(&at.key("loads").key(name), mistake);
                }
            }
        }
        for (name, route) in &mission.routes {
            names.add(&top.key("routes").key(name).key("points"), route.points.is_empty().then(|| "a route needs at least one point".into()));
        }
        for (name, field) in &mission.fields {
            let at = top.key("fields").key(name);
            uses.push((at.key("unit"), Unit::KIND, &field.unit));
            names.side(&at.key("side"), &field.side);
            field.known.iter().enumerate().for_each(|(i, side)| names.side(&at.key("known").index(i), side));
            field.swept.keys().for_each(|route| names.add(&at.key("swept").key(route), missing("the mission has no route", route, &mission.routes)));
        }
        for (name, objective) in &mission.objectives {
            match &objective.mark {
                Some(Mark::Zone(zone)) => names.zone(&top.key("objectives").key(name).key("mark").key("zone"), zone),
                Some(Mark::At(_)) | None => {}
            }
        }
        for (name, trigger) in &mission.triggers {
            let at = top.key("triggers").key(name);
            names.condition(&at.key("when"), &trigger.when);
            trigger.actions.iter().enumerate().for_each(|(i, action)| names.action(&at.key("do").index(i), action));
        }
        names.found
    }
}

/// Uses of other definitions: the entry, the kind and the name.
type Uses<'a> = Vec<(Item, &'static str, &'a Id)>;

/// Message about a name that a table does not contain.
fn missing<T>(what: &str, name: &str, known: &IndexMap<String, T>) -> Option<String> {
    (!known.contains_key(name)).then(|| format!("{what} \"{name}\"; {}", hint(name, known.keys().map(String::as_str))))
}

fn missing_file(folder: &Path, file: &str) -> Option<String> {
    (!folder.join(file).is_file()).then(|| format!("the file \"{file}\" does not exist in {}", folder.display()))
}

/// Mistake in the part of a town in which something stands.
fn rises(at: &Item, within: [f64; 2]) -> Option<(Item, String)> {
    (within[0] >= within[1]).then(|| (at.key("within"), "the second value must be above the first".into()))
}

/// Whether the corners of an outline turn to the same side all the way around it.
fn is_convex(outline: &[Point]) -> bool {
    let side = |i: usize| {
        let (a, b) = (outline[i % outline.len()], outline[(i + 1) % outline.len()]);
        (b.east - a.east, b.north - a.north)
    };
    let turn = |i: usize| {
        let (a, b) = (side(i), side(i + 1));
        (a.0 * b.1 - a.1 * b.0).atan2(a.0 * b.0 + a.1 * b.1)
    };
    let turns: Vec<f64> = (0..outline.len()).map(turn).collect();
    // An outline that goes around more than once turns by more than a full circle.
    (turns.iter().all(|t| *t > 0.0) || turns.iter().all(|t| *t < 0.0)) && turns.iter().sum::<f64>().abs() < 1.5 * std::f64::consts::TAU
}

/// Component of a unit by its name, seen as a certain type by `view`, or the mistake in the name.
fn component<'a, T>(unit: &'a Unit, what: &str, name: &str, view: impl Fn(&'a Component) -> Option<T>) -> Result<T, String> {
    let found = unit.components.get(name);
    found.and_then(&view).ok_or_else(|| {
        let known = unit.components.iter().filter(|(_, c)| view(c).is_some()).map(|(n, _)| n.as_str());
        let other = if found.is_some() { ", only another component with this name" } else { "" };
        format!("the unit has no {what} \"{name}\"{other}; {}", hint(name, known))
    })
}

/// Mistakes in the names with which the setup of a unit refers to its components and to the mounts of its model.
fn setup(unit: &Unit, model: Option<&Arc<Model>>) -> Found {
    let top = Item::default();
    let mut found = vec![];
    if unit.components.contains_key("setup") {
        found.push((top.key("components").key("setup"), "the name \"setup\" belongs to the setup of the whole vehicle, whose stages are inputs of the model; name the component otherwise".into()));
    }
    let Some(setup) = &unit.setup else { return found };
    let at = top.key("setup");
    if setup.stages.is_empty() {
        found.push((at.key("stages"), "at least one stage with its time is needed, as in { legs = \"20s\" }".into()));
    }
    if setup.needs.is_empty() {
        found.push((at.key("needs"), "at least one component is needed that works only while the vehicle is set up; without one, setting up has no use".into()));
    }
    found.extend(setup.needs.iter().enumerate().filter_map(|(i, name)| Some((at.key("needs").index(i), missing("the unit has no component", name, &unit.components)?))));
    for (low, raised) in &setup.mounts {
        let item = at.key("mounts").key(low);
        match model {
            None if unit.model.is_none() => found.push((item, "the unit has no model, and therefore no mounts".into())),
            None => {}
            Some(model) => found.extend([low, raised].into_iter().filter_map(|name| missing("the model has no mount", name, &model.mounts)).map(|message| (item.clone(), message))),
        }
    }
    found
}

/// Mistakes in what a supplier gives.
fn supply(at: &Item, supply: &Supply) -> Found {
    let gives = at.key("gives");
    if supply.gives.is_empty() {
        return vec![(gives, "a supplier has to give something, as in [\"ammunition\", \"repair\"]".into())];
    }
    let twice = supply.gives.iter().enumerate().filter(|(i, goods)| supply.gives[..*i].contains(goods));
    let mut found: Found = twice.map(|(i, _)| (gives.index(i), "this stands in the list already".into())).collect();
    if supply.stock.is_some() && supply.gives.iter().all(|g| *g == Goods::Repair) {
        found.push((at.key("stock"), "repair takes nothing from the stock, so that this has no effect; remove it".into()));
    }
    found
}

/// Mistake in the name of a launcher or gun.
fn weapon(unit: &Unit, name: &str) -> Option<String> {
    component(unit, "launcher or gun", name, |c| matches!(c, Component::Launcher(_) | Component::Gun(_)).then_some(())).err()
}

/// Launcher of a unit by its name, or the mistake in the name.
fn launcher<'a>(unit: &'a Unit, name: &str) -> Result<&'a Launcher, String> {
    component(unit, "launcher", name, |c| if let Component::Launcher(l) = c { Some(l) } else { None })
}

/// Mistake in the name of a radar.
fn radar(unit: &Unit, name: &str) -> Option<String> {
    component(unit, "radar", name, |c| matches!(c, Component::Radar(_)).then_some(())).err()
}

/// Mistake in the name of an input that no unit provides. Components and stages are not known to the model, because many units may use it.
pub(crate) fn input_mistake(input: &str) -> Option<String> {
    if input.strip_prefix(model::SETUP_INPUT).is_some_and(|stage| !stage.is_empty()) {
        return None;
    }
    let known = || model::COMPONENT_INPUTS.into_iter().chain(model::NUMBERED_INPUTS);
    match input.split_once('.') {
        Some((_, part)) => (!model::COMPONENT_INPUTS.contains(&part) && model::numbered(part).is_none()).then(|| format!("components have no input \"{part}\"; {}", hint(part, known()))),
        None => (!model::INPUTS.contains(&input)).then(|| {
            let parts: Vec<String> = known().map(|part| format!("<component>.{part}")).collect();
            format!("there is no input \"{input}\"; {}", hint(input, model::INPUTS.into_iter().chain(parts.iter().map(String::as_str))))
        }),
    }
}

fn model(model: &Model, folder: &Path, cause: &dyn Fn(&[Item]) -> Item) -> Found {
    let mut found = instrument::mistakes(model, cause);
    let top = Item::default();
    for (name, flame) in &model.flames {
        let mount = missing("the model has no mount", &flame.mount, &model.mounts);
        found.extend(mount.map(|message| (top.key("flames").key(name).key("mount"), message)));
    }
    let animations = model.animations.iter().map(|(name, a)| ("animations", name, &a.input));
    let slides = model.slides.iter().map(|(name, s)| ("slides", name, &s.input));
    let cycles = model.cycles.iter().map(|(name, c)| ("cycles", name, &c.input));
    let shows = model.shows.iter().map(|(name, s)| ("shows", name, &s.input));
    let flames = model.flames.iter().map(|(name, f)| ("flames", name, &f.input));
    for (table, name, input) in animations.chain(slides).chain(cycles).chain(shows).chain(flames) {
        found.extend(input_mistake(input).map(|message| (top.key(table).key(name).key("input"), message)));
    }
    let reversed = model.shows.iter().filter(|(_, s)| s.from[0] > s.from[1]);
    found.extend(reversed.map(|(name, s)| (top.key("shows").key(name).key("from"), format!("no value lies from {} to {}, so that the parts would never be shown; write the lower one first", s.from[0], s.from[1]))));
    let mounts = model.mounts.iter().map(|(name, m)| ("mounts", name, m.direction));
    let slides = model.slides.iter().map(|(name, s)| ("slides", name, s.direction));
    for (table, name, _) in mounts.chain(slides).filter(|(.., direction)| direction.length() < 1e-6) {
        found.push((top.key(table).key(name).key("direction"), "a direction needs a length above 0".into()));
    }
    for (i, file) in model.levels.iter().enumerate() {
        let mistake = missing_file(folder, file).or_else(|| glb::outline(&folder.join(file)).err().map(|e| format!("the file \"{file}\" cannot be used: {e}")));
        found.extend(mistake.map(|message| (top.key("levels").index(i), message)));
    }
    if let Some(message) = missing_file(folder, &model.file) {
        found.push((top.key("file"), message));
        return found;
    }
    let outline = match glb::outline(&folder.join(&model.file)) {
        Ok(outline) => {
            let lost = outline.files.iter().filter(|file| !folder.join(file).is_file());
            found.extend(lost.map(|file| (top.key("file"), format!("\"{}\" needs the file \"{file}\", which does not exist in {}", model.file, folder.display()))));
            outline
        }
        Err(e) => {
            found.push((top.key("file"), format!("the file \"{}\" has no usable parts: {e}", model.file)));
            return found;
        }
    };
    let list = |item: Item, names: &[String]| names.iter().enumerate().map(|(i, name)| (item.index(i), name.clone())).collect::<Vec<_>>();
    let mut used = [list(top.key("hidden"), &model.hidden), list(top.key("hidden_from_cockpit"), &model.hidden_from_cockpit)].concat();
    for (name, animation) in &model.animations {
        used.extend(list(top.key("animations").key(name).key("parts"), &animation.parts));
    }
    for (name, slide) in &model.slides {
        used.extend(list(top.key("slides").key(name).key("parts"), &slide.parts));
    }
    for (name, cycle) in &model.cycles {
        used.extend(list(top.key("cycles").key(name).key("parts"), &cycle.parts));
    }
    for (name, show) in &model.shows {
        used.extend(list(top.key("shows").key(name).key("parts"), &show.parts));
    }
    for (name, mount) in &model.mounts {
        used.extend(mount.part.iter().map(|part| (top.key("mounts").key(name).key("part"), part.clone())));
    }
    for (name, instrument) in &model.instruments {
        used.extend(instrument.part().map(|part| (top.key("instruments").key(name).key("part"), part.clone())));
    }
    let parts = outline.names();
    let unknown = used.into_iter().filter(|(_, part)| !parts.contains(part.as_str()));
    found.extend(unknown.map(|(item, part)| (item, format!("\"{}\" has no part \"{part}\"; {}", model.file, hint(&part, parts.iter().copied())))));
    if !model.instruments.is_empty() {
        match glb::faces(&folder.join(&model.file), &outline) {
            Ok(faces) => found.extend(Cockpit::new(model, &outline, &faces).iter().flat_map(|c| c.check(cause))),
            Err(e) => found.push((top.key("file"), format!("the surface of the file \"{}\" cannot be read: {e}", model.file))),
        }
    }
    found
}

/// Checks names inside of a mission.
struct Names<'a> {
    library: &'a Library,
    mission: &'a Mission,
    /// Nothing if the map has mistakes itself.
    map: Option<&'a Map>,
    found: Found,
}

impl Names<'_> {
    fn add(&mut self, item: &Item, mistake: Option<String>) {
        self.found.extend(mistake.map(|message| (item.clone(), message)));
    }

    fn unit(&mut self, item: &Item, name: &str) {
        self.add(item, missing("the mission has no unit", name, &self.mission.units));
    }

    fn side(&mut self, item: &Item, name: &str) {
        self.add(item, missing("the mission has no side", name, &self.mission.sides));
    }

    fn zone(&mut self, item: &Item, name: &str) {
        self.add(item, missing("the mission has no zone", name, &self.mission.zones));
    }

    fn objective(&mut self, item: &Item, name: &str) {
        self.add(item, missing("the mission has no objective", name, &self.mission.objectives));
    }

    fn airfield(&mut self, item: &Item, name: &str) {
        self.add(item, self.map.and_then(|map| missing("the map has no airfield", name, &map.airfields)));
    }

    fn orders(&mut self, item: &Item, unit: &str, orders: &Orders) {
        if let Some(route) = &orders.route {
            self.add(&item.key("route"), missing("the mission has no route", route, &self.mission.routes));
        }
        for (i, target) in orders.attack.iter().enumerate() {
            self.unit(&item.key("attack").index(i), target);
        }
        if let Some(zone) = &orders.bombard {
            self.zone(&item.key("bombard"), zone);
        }
        if let Some(zone) = &orders.lay {
            self.zone(&item.key("lay"), zone);
        }
        if let Some(carrier) = &orders.board {
            self.unit(&item.key("board"), carrier);
        }
        if let Some(zone) = &orders.orbit {
            self.zone(&item.key("orbit"), zone);
        }
        if let Some(goal) = orders.land.as_ref().filter(|goal| !self.mission.units.contains_key(*goal)) {
            self.airfield(&item.key("land"), goal);
        }
        for (i, zone) in orders.positions.iter().enumerate() {
            self.zone(&item.key("positions").index(i), zone);
        }
        if let Some(hunt) = &orders.hunt {
            self.zone(&item.key("hunt").key("zone"), &hunt.zone);
        }
        if let Some(ward) = &orders.escort {
            self.unit(&item.key("escort"), ward);
        }
        let library = self.library;
        if let Some(unit) = self.mission.units.get(unit).and_then(|p| library.units.get(&p.unit)) {
            for name in orders.switches.keys() {
                self.add(&item.key("switches").key(name), missing("the unit has no component", name, &unit.value.components));
            }
        }
    }

    fn condition(&mut self, item: &Item, condition: &Condition) {
        match condition {
            Condition::Start | Condition::Time(_) => {}
            Condition::All(all) => all.iter().enumerate().for_each(|(i, c)| self.condition(&item.key("all").index(i), c)),
            Condition::Any(any) => any.iter().enumerate().for_each(|(i, c)| self.condition(&item.key("any").index(i), c)),
            Condition::Not(not) => self.condition(&item.key("not"), not),
            Condition::Destroyed(units) => units.iter().enumerate().for_each(|(i, u)| self.unit(&item.key("destroyed").index(i), u)),
            Condition::Damaged(unit) => self.unit(&item.key("damaged"), unit),
            Condition::SideDestroyed(side) => self.side(&item.key("side_destroyed"), side),
            Condition::Inside { unit, zone } => {
                self.unit(&item.key("inside").key("unit"), unit);
                self.zone(&item.key("inside").key("zone"), zone);
            }
            Condition::Held { zone, side } => {
                self.zone(&item.key("held").key("zone"), zone);
                self.side(&item.key("held").key("side"), side);
            }
            Condition::Cleared { field, left: _ } => self.add(&item.key("cleared").key("field"), missing("the mission has no field", field, &self.mission.fields)),
            Condition::Detected { unit, by } => {
                self.unit(&item.key("detected").key("unit"), unit);
                self.side(&item.key("detected").key("by"), by);
            }
            Condition::Heard { unit, by } => {
                self.unit(&item.key("heard").key("unit"), unit);
                self.unit(&item.key("heard").key("by"), by);
            }
            Condition::Launched { by, class: _ } => self.unit(&item.key("launched").key("by"), by),
            Condition::Airborne(unit) => self.unit(&item.key("airborne"), unit),
            Condition::Landed { unit, airfield } => {
                self.unit(&item.key("landed").key("unit"), unit);
                if let Some(airfield) = airfield {
                    self.airfield(&item.key("landed").key("airfield"), airfield);
                }
            }
            Condition::OnDeck { unit, ship } => {
                self.unit(&item.key("on_deck").key("unit"), unit);
                self.unit(&item.key("on_deck").key("ship"), ship);
            }
            Condition::SetUp(unit) => self.unit(&item.key("set_up"), unit),
            Condition::Manned(unit) => self.unit(&item.key("manned"), unit),
            Condition::Carried(unit) => self.unit(&item.key("carried"), unit),
            Condition::Done(trigger) => self.add(&item.key("done"), missing("the mission has no trigger", trigger, &self.mission.triggers)),
            Condition::Complete(objective) => self.objective(&item.key("complete"), objective),
            Condition::Spent { unit, launcher: name } => {
                self.unit(&item.key("spent").key("unit"), unit);
                let library = self.library;
                if let Some(unit) = self.mission.units.get(unit).and_then(|p| library.units.get(&p.unit)) {
                    self.add(&item.key("spent").key("launcher"), launcher(&unit.value, name).err());
                }
            }
        }
    }

    fn action(&mut self, item: &Item, action: &Action) {
        match action {
            Action::Message { speaker, .. } => speaker.iter().enumerate().for_each(|(i, name)| self.unit(&item.key("message").key("speaker").index(i), name)),
            Action::End { .. } => {}
            Action::Spawn(units) => {
                for (i, name) in units.iter().enumerate() {
                    let at = item.key("spawn").index(i);
                    self.unit(&at, name);
                    if self.mission.units.get(name).is_some_and(|p| !p.waits) {
                        self.add(&at, Some(format!("the unit \"{name}\" is there from the start; only units with \"waits = true\" can be spawned")));
                    }
                }
            }
            Action::Restart(units) => {
                for (i, name) in units.iter().enumerate() {
                    let at = item.key("restart").index(i);
                    self.unit(&at, name);
                    let holds = |(other, p): &(&String, &Placement)| p.start.carrier() == Some(name) && !units.contains(other);
                    if let Some((other, _)) = self.mission.units.iter().find(holds) {
                        self.add(&at, Some(format!("\"{other}\" starts in or on the unit \"{name}\", which therefore cannot go back to its start alone")));
                    }
                }
            }
            Action::Reveal(objective) => self.objective(&item.key("reveal"), objective),
            Action::Complete(objective) => self.objective(&item.key("complete"), objective),
            Action::Fail(objective) => self.objective(&item.key("fail"), objective),
            Action::Order { unit, orders } => {
                self.unit(&item.key("order").key("unit"), unit);
                self.orders(&item.key("order").key("orders"), unit, orders);
            }
        }
    }
}
