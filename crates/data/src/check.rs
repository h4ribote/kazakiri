//! Checks of names with which definitions refer to each other and to their own entries.

use crate::map::Layer;
use crate::mission::{Action, Condition, Mark, Mission, Orders, Start};
use crate::pack::{Definition, Entry, Usability};
use crate::problem::{Item, Problem, hint};
use crate::unit::component::{Launcher, RadarRole};
use crate::unit::{Class, Component, Motion, Unit};
use crate::{Id, IndexMap, Library, Map, Model, fit, glb, model, sense};
use std::path::Path;

/// Mistakes with the entries that contain them.
type Found = Vec<(Item, String)>;

impl Library {
    /// Finds names that refer to nothing in all definitions, units whose entries contradict each other, and missions that cannot work. Mistakes that need the simulation, such as unknown signals, are not among them.
    ///
    /// Every definition with an inherited mistake reports it; `Problem::tidy` reduces them to one.
    pub fn check(&self) -> Vec<Problem> {
        let units = self.check_all(&self.units, |id, entry, uses| [self.unit(&entry.value, uses), fit::check(self, id, &entry.value)].concat());
        let models = self.check_all(&self.models, |_, entry, _| model(&entry.value, &entry.folder));
        let maps = self.check_all(&self.maps, |_, entry, uses| self.map(&entry.value, &entry.folder, uses));
        let missions = self.check_all(&self.missions, |_, entry, uses| [self.mission(&entry.value, uses), sense::check(self, &entry.value), self.unseen_targets(&entry.value)].concat());
        [units, models, maps, missions].concat()
    }

    /// Finds names in a mission that refer to nothing.
    pub fn check_mission(&self, mission: &Mission) -> Vec<String> {
        let mut uses = vec![];
        let mut found = self.mission(mission, &mut uses);
        found.extend(uses.into_iter().filter_map(|(item, kind, id)| Some((item, self.reference(kind, id)?))));
        found.into_iter().map(|(item, message)| format!("{item}: {message}")).collect()
    }

    fn check_all<'a, T: Definition>(&'a self, all: &'a std::collections::BTreeMap<Id, Entry<T>>, check: impl Fn(&'a Id, &'a Entry<T>, &mut Uses<'a>) -> Found) -> Vec<Problem> {
        let mut problems = vec![];
        for (id, entry) in all {
            let mut uses = vec![];
            let mut found = check(id, entry, &mut uses);
            for (item, kind, target) in uses {
                // Patches may use what their own pack requires, even if the pack of the definition does not.
                let user = self.sources.author(T::KIND, id, &item).unwrap_or(id.pack());
                let mistake = self.reference(kind, target).or_else(|| self.sources.reach_mistake(user, target));
                found.extend(mistake.map(|message| (item, message)));
            }
            problems.extend(found.into_iter().map(|(item, message)| self.problem(T::KIND, id, item, message)));
        }
        problems
    }

    /// Mistake in the name of another definition. Those that were reported while loading give none.
    fn reference(&self, kind: &'static str, id: &Id) -> Option<String> {
        fn names<T>(all: &std::collections::BTreeMap<Id, Entry<T>>) -> Vec<&str> {
            all.keys().map(|id| id.0.as_str()).collect()
        }
        let known = match kind {
            Unit::KIND => names(&self.units),
            Model::KIND => names(&self.models),
            Map::KIND => names(&self.maps),
            _ => names(&self.missions),
        };
        if known.contains(&id.0.as_str()) {
            return None;
        }
        match self.sources.usability(kind, id) {
            Usability::Broken => None,
            Usability::Abstract => Some(format!("the {kind} \"{id}\" is abstract and can only be extended")),
            Usability::Usable | Usability::Unknown => Some(format!("there is no {kind} \"{id}\"; {}", hint(&id.0, known.into_iter().chain(self.sources.broken(kind))))),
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
                Component::Launcher(c) => uses.push((at.key("unit"), Unit::KIND, &c.unit)),
                Component::FireControl(c) => {
                    let mistakes = c.weapons.iter().enumerate().filter_map(|(i, w)| Some((at.key("weapons").index(i), weapon(unit, w)?)));
                    found.extend(mistakes);
                    found.extend(c.directors.iter().enumerate().filter_map(|(i, d)| Some((at.key("directors").index(i), radar(unit, d)?))));
                }
                Component::Radar(_) | Component::Optic(_) | Component::Jammer(_) | Component::Warning(_) | Component::Datalink(_) | Component::Gun(_) | Component::Warhead(_) => {}
            }
            let mounts: Vec<(Item, &str)> = match component {
                Component::Launcher(c) => c.mounts.iter().enumerate().map(|(i, m)| (at.key("mounts").index(i), m.as_str())).collect(),
                other => other.mount().map(|m| (at.key("mount"), m)).into_iter().collect(),
            };
            for (item, mount) in mounts {
                match &model {
                    None => found.push((item, format!("the unit has no model, and therefore no mount \"{mount}\""))),
                    Some(Some(model)) => found.extend(missing("the model has no mount", mount, &model.mounts).map(|message| (item, message))),
                    Some(None) => {}
                }
            }
        }
        found
    }

    /// Finds orders to attack a class that neither the unit itself nor anybody on its nets can detect.
    fn unseen_targets(&self, mission: &Mission) -> Found {
        let kind = |name: &str| mission.units.get(name).and_then(|p| Some((&p.side, &self.units.get(&p.unit)?.value)));
        let nets = |unit: &Unit| unit.components.values().filter_map(|c| if let Component::Datalink(l) = c { Some(l.net.clone()) } else { None }).collect::<Vec<_>>();
        let covers = |classes: &[Class], class: Class| classes.is_empty() || classes.contains(&class);
        let detects = |unit: &Unit, class: Class| {
            unit.components.values().any(|c| match c {
                Component::Radar(r) => r.role != RadarRole::Seeker && covers(&r.detects, class),
                Component::Optic(o) => covers(&o.detects, class),
                _ => false,
            })
        };
        let top = Item::default();
        let given = mission.units.iter().map(|(name, p)| (top.key("units").key(name).key("orders"), name, &p.orders));
        let later = mission.triggers.iter().flat_map(|(name, t)| {
            let at = top.key("triggers").key(name).key("do");
            t.actions.iter().enumerate().filter_map(move |(i, a)| if let Action::Order { unit, orders } = a { Some((at.index(i).key("order").key("orders"), unit, orders)) } else { None })
        });
        let mut found = vec![];
        for (item, name, orders) in given.chain(later) {
            let Some((side, unit)) = kind(name) else { continue };
            let own = nets(unit);
            let linked = |n: &String| kind(n).is_some_and(|(s, u)| n == name || (s == side && nets(u).iter().any(|net| own.contains(net))));
            let helpers: Vec<&Unit> = mission.units.keys().filter(|n| linked(n)).filter_map(|n| Some(&**kind(n)?.1)).collect();
            for (i, target) in orders.attack.iter().enumerate() {
                // Radars never show the own side, which is a mistake of another kind.
                let Some((_, target)) = kind(target).filter(|(s, _)| *s != side) else { continue };
                if !helpers.iter().any(|u| detects(u, target.class)) {
                    found.push((item.key("attack").index(i), format!("no radar or optic of \"{name}\", or of a unit of its side on the same net, detects the class \"{}\", so that the order has no effect", target.class)));
                }
            }
        }
        found
    }

    fn map<'a>(&'a self, map: &'a Map, folder: &Path, uses: &mut Uses<'a>) -> Found {
        let mut found = vec![];
        found.extend(map.environment.check().err().map(|e| (Item::default().key("environment"), e.to_string())));
        for (name, layer) in &map.layers {
            if let Layer::Heightmap { file, .. } = layer {
                found.extend(missing_file(folder, file).map(|message| (Item::default().key("layers").key(name).key("file"), message)));
            }
        }
        for (name, object) in &map.objects {
            let at = Item::default().key("objects").key(name);
            uses.push((at.key("unit"), Unit::KIND, &object.unit));
            let field = object.airfield.as_ref().and_then(|f| missing("the map has no airfield", f, &map.airfields));
            found.extend(field.map(|message| (at.key("airfield"), message)));
            if self.units.get(&object.unit).is_some_and(|u| !matches!(u.value.motion, Motion::Fixed(_))) {
                found.push((at.key("unit"), format!("\"{}\" is not a building; objects of a map have the motion \"fixed\", and everything else belongs to the units of a mission", object.unit)));
            }
            let (place, half) = (map.place(object), *map.size / 2.0);
            if place.east.abs().max(place.north.abs()) > half {
                found.push((at.key("at"), format!("the object lies outside of the map at [{:.0}, {:.0}]; both values must be between -{half} and {half}", place.east, place.north)));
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
        }
        for (name, placement) in &mission.units {
            let at = top.key("units").key(name);
            uses.push((at.key("unit"), Unit::KIND, &placement.unit));
            names.side(&at.key("side"), &placement.side);
            match &placement.start {
                Start::Runway(field) => names.airfield(&at.key("start").key("runway"), field),
                Start::At(_) => {}
            }
            names.orders(&at.key("orders"), name, &placement.orders);
            if let Some(unit) = self.units.get(&placement.unit) {
                if matches!(placement.start, Start::Runway(_)) && !matches!(unit.value.motion, Motion::Aircraft(_)) {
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

/// Component of a unit by its name, seen as a certain type by `view`, or the mistake in the name.
fn component<'a, T>(unit: &'a Unit, what: &str, name: &str, view: impl Fn(&'a Component) -> Option<T>) -> Result<T, String> {
    let found = unit.components.get(name);
    found.and_then(&view).ok_or_else(|| {
        let known = unit.components.iter().filter(|(_, c)| view(c).is_some()).map(|(n, _)| n.as_str());
        let other = if found.is_some() { ", only another component with this name" } else { "" };
        format!("the unit has no {what} \"{name}\"{other}; {}", hint(name, known))
    })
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

/// Mistake in the name of an input that no unit provides. Components are not known to the model, because many units may use it.
fn input_mistake(input: &str) -> Option<String> {
    match input.split_once('.') {
        Some((_, part)) => (!model::COMPONENT_INPUTS.contains(&part)).then(|| format!("components have no input \"{part}\"; {}", hint(part, model::COMPONENT_INPUTS))),
        None => (!model::INPUTS.contains(&input)).then(|| format!("there is no input \"{input}\"; {}", hint(input, model::INPUTS.into_iter().chain(["<component>.azimuth", "<component>.elevation", "<component>.scan"])))),
    }
}

fn model(model: &Model, folder: &Path) -> Found {
    let mut found = vec![];
    let top = Item::default();
    for (name, flame) in &model.flames {
        let mount = missing("the model has no mount", &flame.mount, &model.mounts);
        found.extend(mount.map(|message| (top.key("flames").key(name).key("mount"), message)));
    }
    let animations = model.animations.iter().map(|(name, a)| ("animations", name, &a.input));
    let cycles = model.cycles.iter().map(|(name, c)| ("cycles", name, &c.input));
    let flames = model.flames.iter().map(|(name, f)| ("flames", name, &f.input));
    for (table, name, input) in animations.chain(cycles).chain(flames) {
        found.extend(input_mistake(input).map(|message| (top.key(table).key(name).key("input"), message)));
    }
    for (name, _) in model.mounts.iter().filter(|(_, m)| m.direction.length() < 1e-6) {
        found.push((top.key("mounts").key(name).key("direction"), "a direction needs a length above 0".into()));
    }
    if let Some(message) = missing_file(folder, &model.file) {
        found.push((top.key("file"), message));
        return found;
    }
    let parts = match glb::outline(&folder.join(&model.file)) {
        Ok(outline) => {
            let lost = outline.files.iter().filter(|file| !folder.join(file).is_file());
            found.extend(lost.map(|file| (top.key("file"), format!("\"{}\" needs the file \"{file}\", which does not exist in {}", model.file, folder.display()))));
            outline.parts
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
    for (name, cycle) in &model.cycles {
        used.extend(list(top.key("cycles").key(name).key("parts"), &cycle.parts));
    }
    for (name, mount) in &model.mounts {
        used.extend(mount.part.iter().map(|part| (top.key("mounts").key(name).key("part"), part.clone())));
    }
    let unknown = used.into_iter().filter(|(_, part)| !parts.contains(part));
    found.extend(unknown.map(|(item, part)| (item, format!("\"{}\" has no part \"{part}\"; {}", model.file, hint(&part, parts.iter().map(String::as_str))))));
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
            Condition::SideDestroyed(side) => self.side(&item.key("side_destroyed"), side),
            Condition::Inside { unit, zone } => {
                self.unit(&item.key("inside").key("unit"), unit);
                self.zone(&item.key("inside").key("zone"), zone);
            }
            Condition::Detected { unit, by } => {
                self.unit(&item.key("detected").key("unit"), unit);
                self.side(&item.key("detected").key("by"), by);
            }
            Condition::Launched { by, class: _ } => self.unit(&item.key("launched").key("by"), by),
            Condition::Airborne(unit) => self.unit(&item.key("airborne"), unit),
            Condition::Landed { unit, airfield } => {
                self.unit(&item.key("landed").key("unit"), unit);
                self.airfield(&item.key("landed").key("airfield"), airfield);
            }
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
            Action::Message { .. } | Action::End { .. } => {}
            Action::Spawn(units) => {
                for (i, name) in units.iter().enumerate() {
                    let at = item.key("spawn").index(i);
                    self.unit(&at, name);
                    if self.mission.units.get(name).is_some_and(|p| !p.waits) {
                        self.add(&at, Some(format!("the unit \"{name}\" is there from the start; only units with \"waits = true\" can be spawned")));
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
