//! Checks of names with which definitions refer to each other and to their own entries.

use crate::map::Layer;
use crate::mission::{Action, Condition, Mark, Mission, Orders, Start};
use crate::pack::{Definition, Entry, Usability};
use crate::problem::{Item, Problem, hint};
use crate::unit::component::Launcher;
use crate::unit::{Component, Motion, Unit};
use crate::{Id, IndexMap, Library, Map, Model, glb};
use std::path::Path;

/// Mistakes with the entries that contain them.
type Found = Vec<(Item, String)>;

impl Library {
    /// Finds names that refer to nothing in all definitions. Mistakes that need the simulation, such as unknown signals, are not among them.
    ///
    /// Every definition with an inherited mistake reports it; `Problem::tidy` reduces them to one.
    pub fn check(&self) -> Vec<Problem> {
        let units = self.check_all(&self.units, |entry, uses| self.unit(&entry.value, uses));
        let models = self.check_all(&self.models, |entry, _| model(&entry.value, &entry.folder));
        let maps = self.check_all(&self.maps, |entry, uses| self.map(&entry.value, &entry.folder, uses));
        let missions = self.check_all(&self.missions, |entry, uses| self.mission(&entry.value, uses));
        [units, models, maps, missions].concat()
    }

    /// Finds names in a mission that refer to nothing.
    pub fn check_mission(&self, mission: &Mission) -> Vec<String> {
        let mut uses = vec![];
        let mut found = self.mission(mission, &mut uses);
        found.extend(uses.into_iter().filter_map(|(item, kind, id)| Some((item, self.reference(kind, id)?))));
        found.into_iter().map(|(item, message)| format!("{item}: {message}")).collect()
    }

    fn check_all<'a, T: Definition>(&'a self, all: &'a std::collections::BTreeMap<Id, Entry<T>>, check: impl Fn(&'a Entry<T>, &mut Uses<'a>) -> Found) -> Vec<Problem> {
        let mut problems = vec![];
        for (id, entry) in all {
            let mut uses = vec![];
            let mut found = check(entry, &mut uses);
            for (item, kind, target) in uses {
                // Patches may use what their own pack requires, even if the pack of the definition does not.
                let user = self.sources.author(T::KIND, id, &item).unwrap_or(id.pack());
                let mistake = self.reference(kind, target).or_else(|| self.sources.reach_mistake(user, target));
                found.extend(mistake.map(|message| (item, message)));
            }
            for (item, message) in found {
                // Definitions that were not read from files have no place.
                let place = self.sources.locate(T::KIND, id, item.clone(), message.clone());
                problems.push(place.unwrap_or_else(|| Problem { item, ..self.problem(T::KIND, id, message) }));
            }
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
                Component::Radar(_) | Component::Jammer(_) | Component::Warning(_) | Component::Datalink(_) | Component::Gun(_) | Component::Warhead(_) => {}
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
        }
        found
    }

    fn mission<'a>(&'a self, mission: &'a Mission, uses: &mut Uses<'a>) -> Found {
        let top = Item::default();
        uses.push((top.key("map"), Map::KIND, &mission.map));
        let mut names = Names { library: self, mission, map: self.maps.get(&mission.map).map(|e| &*e.value), found: vec![] };
        let environment = self.maps.get(&mission.map).and_then(|m| m.value.environment.changed(&mission.environment).check().err());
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

/// Mistake in the name of a launcher or gun.
fn weapon(unit: &Unit, name: &str) -> Option<String> {
    let is_weapon = |c: &Component| matches!(c, Component::Launcher(_) | Component::Gun(_));
    match unit.components.get(name) {
        Some(component) if is_weapon(component) => None,
        Some(_) => Some(format!("the component \"{name}\" is neither a launcher nor a gun")),
        None => Some(format!("the unit has no launcher or gun \"{name}\"; {}", hint(name, unit.components.iter().filter(|(_, c)| is_weapon(c)).map(|(n, _)| n.as_str())))),
    }
}

/// Launcher of a unit by its name, or the mistake in the name.
fn launcher<'a>(unit: &'a Unit, name: &str) -> Result<&'a Launcher, String> {
    match unit.components.get(name) {
        Some(Component::Launcher(l)) => Ok(l),
        Some(_) => Err(format!("the component \"{name}\" is not a launcher")),
        None => Err(format!("the unit has no launcher \"{name}\"; {}", hint(name, unit.components.iter().filter(|(_, c)| matches!(c, Component::Launcher(_))).map(|(n, _)| n.as_str())))),
    }
}

/// Mistake in the name of a radar.
fn radar(unit: &Unit, name: &str) -> Option<String> {
    match unit.components.get(name) {
        Some(Component::Radar(_)) => None,
        Some(_) => Some(format!("the component \"{name}\" is not a radar")),
        None => Some(format!("the unit has no radar \"{name}\"; {}", hint(name, unit.components.iter().filter(|(_, c)| matches!(c, Component::Radar(_))).map(|(n, _)| n.as_str())))),
    }
}

fn model(model: &Model, folder: &Path) -> Found {
    let mut found = vec![];
    let top = Item::default();
    for (name, flame) in &model.flames {
        let mount = missing("the model has no mount", &flame.mount, &model.mounts);
        found.extend(mount.map(|message| (top.key("flames").key(name).key("mount"), message)));
    }
    if let Some(message) = missing_file(folder, &model.file) {
        found.push((top.key("file"), message));
        return found;
    }
    let parts = match glb::node_names(&folder.join(&model.file)) {
        Ok(parts) => parts,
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
