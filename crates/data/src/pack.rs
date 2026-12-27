//! Finding packs, combining definitions with their parents and patches, and reading them into types.

use crate::map::Layer;
use crate::problem::{Item, NAME_RULE, Problem, hint, similar, valid_name};
use crate::shape::{Finding, Merging, Shape};
use crate::tree::{Node, Origin, Source};
use crate::{Composition, Map, Mission, Model, Plant, Prop, Style, Surface, Text, Unit};
use anyhow::{Result, bail};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Name of a definition as `pack:name`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(transparent)]
pub struct Id(pub String);

impl Id {
    /// Name of the pack that defines it.
    pub fn pack(&self) -> &str {
        self.0.split_once(':').map_or("", |(pack, _)| pack)
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for Id {
    fn from(text: &str) -> Id {
        Id(text.to_string())
    }
}

impl JsonSchema for Id {
    fn schema_name() -> Cow<'static, str> {
        "Id".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "description": "Name of a definition as \"pack:name\"", "pattern": "^[a-z0-9_-]+:[a-z0-9_-]+$" })
    }
}

/// Content of `pack.toml`. The folder name is the name of the pack.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackInfo {
    pub name: Text,
    #[serde(default)]
    pub description: Text,
    pub version: String,
    #[serde(default)]
    pub author: String,
    /// Packs that must be loaded before this one. Only their definitions can be used, extended and patched.
    #[serde(default)]
    pub requires: Vec<String>,
}

/// A definition with the folder of its file, which contains the files it refers to.
#[derive(Clone, Debug)]
pub struct Entry<T> {
    pub value: Arc<T>,
    pub folder: PathBuf,
}

/// All definitions of all packs.
#[derive(Clone, Debug, Default)]
pub struct Library {
    pub packs: BTreeMap<String, PackInfo>,
    pub units: BTreeMap<Id, Entry<Unit>>,
    pub models: BTreeMap<Id, Entry<Model>>,
    pub props: BTreeMap<Id, Entry<Prop>>,
    pub plants: BTreeMap<Id, Entry<Plant>>,
    pub surfaces: BTreeMap<Id, Entry<Surface>>,
    pub styles: BTreeMap<Id, Entry<Style>>,
    pub compositions: BTreeMap<Id, Entry<Composition>>,
    pub maps: BTreeMap<Id, Entry<Map>>,
    pub missions: BTreeMap<Id, Entry<Mission>>,
    /// Where everything was written, for messages.
    pub sources: Sources,
}

/// Combined content of all definitions with the place of every entry.
#[derive(Clone, Debug, Default)]
pub struct Sources {
    definitions: BTreeMap<(&'static str, Id), Definitions>,
    /// Every pack with itself and all packs that it requires directly or indirectly.
    reach: BTreeMap<String, BTreeSet<String>>,
}

#[derive(Clone, Debug)]
enum Definitions {
    Usable { file: PathBuf, content: Node },
    /// Exists only to be extended.
    Abstract,
    /// Has mistakes that were reported while loading.
    Broken,
}

/// Whether other definitions can refer to a definition.
pub(crate) enum Usability {
    Usable,
    Abstract,
    Broken,
    Unknown,
}

impl Sources {
    pub(crate) fn usability(&self, kind: &'static str, id: &Id) -> Usability {
        match self.definitions.get(&(kind, id.clone())) {
            Some(Definitions::Usable { .. }) => Usability::Usable,
            Some(Definitions::Abstract) => Usability::Abstract,
            Some(Definitions::Broken) => Usability::Broken,
            None => Usability::Unknown,
        }
    }

    /// Definitions of a kind that exist but have mistakes.
    pub(crate) fn broken(&self, kind: &'static str) -> impl Iterator<Item = &str> {
        self.definitions.iter().filter(move |((k, _), d)| *k == kind && matches!(d, Definitions::Broken)).map(|((_, id), _)| id.0.as_str())
    }

    /// Pack whose file contains an entry of a definition.
    pub(crate) fn author(&self, kind: &'static str, id: &Id, item: &Item) -> Option<&str> {
        match self.definitions.get(&(kind, id.clone()))? {
            Definitions::Usable { content, .. } => Some(&content.find(item).origin.file.pack),
            _ => None,
        }
    }

    /// Mistake in the use of a definition by a pack that does not require its owner.
    pub(crate) fn reach_mistake(&self, user: &str, id: &Id) -> Option<String> {
        let reach = self.reach.get(user)?;
        (!reach.contains(id.pack())).then(|| format!("\"{id}\" belongs to the pack \"{}\", which is not in \"requires\" of the pack \"{user}\"", id.pack()))
    }
}

/// A type that is defined in files of its own.
pub(crate) trait Definition: DeserializeOwned + JsonSchema {
    /// Name of the kind, from which the names of folders and files are derived.
    const KIND: &'static str;

    /// Whether content in which `resolve` finds mistakes is read nevertheless, so that the rest of it can be checked as well.
    const LENIENT: bool = false;

    /// Names of files that belong to the definition, relative to its folder.
    fn files(&mut self) -> Vec<(Item, &mut String)> {
        vec![]
    }

    /// Replaces what the content takes from definitions of the kinds that were loaded before. Returns the mistakes in it and in entries that only make sense together.
    fn resolve(_content: &mut Node, _library: &Library) -> Vec<Finding> {
        vec![]
    }
}

impl Definition for Unit {
    const KIND: &'static str = "unit";

    fn resolve(content: &mut Node, _library: &Library) -> Vec<Finding> {
        crate::compare::check(content)
    }
}

impl Definition for Model {
    const KIND: &'static str = "model";

    fn files(&mut self) -> Vec<(Item, &mut String)> {
        let levels = self.levels.iter_mut().enumerate().map(|(i, file)| (Item::default().key("levels").index(i), file));
        std::iter::once((Item::default().key("file"), &mut self.file)).chain(levels).collect()
    }
}

impl Definition for Prop {
    const KIND: &'static str = "prop";
}

impl Definition for Plant {
    const KIND: &'static str = "plant";
}

impl Definition for Surface {
    const KIND: &'static str = "surface";
}

impl Definition for Style {
    const KIND: &'static str = "style";
}

impl Definition for Composition {
    const KIND: &'static str = "composition";
}

impl Definition for Map {
    const KIND: &'static str = "map";

    fn resolve(content: &mut Node, _library: &Library) -> Vec<Finding> {
        crate::place::resolve_map(content)
    }

    fn files(&mut self) -> Vec<(Item, &mut String)> {
        let layers = Item::default().key("layers");
        let maps = self.layers.iter_mut().filter_map(|(name, layer)| match layer {
            Layer::Heightmap { file, .. } => Some((layers.key(name).key("file"), file)),
            _ => None,
        });
        maps.collect()
    }
}

impl Definition for Mission {
    const KIND: &'static str = "mission";
    const LENIENT: bool = true;

    fn resolve(content: &mut Node, library: &Library) -> Vec<Finding> {
        crate::place::resolve_mission(content, &library.maps)
    }
}

/// Names of the folders for definitions in a pack.
const FOLDERS: [&str; 9] = ["units", "models", "props", "plants", "surfaces", "styles", "compositions", "maps", "missions"];

/// Found mistakes in the order of their discovery.
#[derive(Default)]
struct Log(Vec<Problem>);

impl Log {
    fn add(&mut self, problem: Problem) {
        self.0.push(problem);
    }

    fn at(&mut self, origin: &Origin, item: Item, message: impl Into<String>) {
        self.add(Problem { line: Some(origin.line), item, ..Problem::file(&origin.file.path, message) });
    }
}

/// Attributes a mistake to the file that contains it.
fn place(kind: &'static str, id: &Id, file: &Path, finding: Finding) -> Problem {
    let source = &finding.origin.file.path;
    Problem {
        line: Some(finding.origin.line),
        item: finding.item,
        definition: Some((kind, id.clone())),
        inherited_by: (source != file).then(|| file.to_path_buf()),
        ..Problem::file(source, finding.message)
    }
}

impl Library {
    /// Loads every pack in a directory, or fails with all mistakes.
    pub fn load(packs: &Path) -> Result<Library> {
        let (library, problems) = Library::read(packs);
        match problems.as_slice() {
            [] => Ok(library),
            [one] => bail!("{one}"),
            many => bail!("{} mistakes in the packs\n{}", many.len(), many.iter().map(Problem::to_string).collect::<Vec<_>>().join("\n")),
        }
    }

    /// A mistake that was found later in a definition of this library, at one of its entries or, with an empty item, in the whole of it.
    pub fn problem(&self, kind: &'static str, id: &Id, item: Item, message: impl Into<String>) -> Problem {
        let message = message.into();
        let file = match self.sources.definitions.get(&(kind, id.clone())) {
            Some(Definitions::Usable { content, file }) if !item.0.is_empty() => {
                let node = content.find(&item);
                // Of an inherited table, the part that the definition itself writes is the likely cause.
                let own = node.within(&|origin| origin.file.path == *file).filter(|_| node.origin.file.path != *file);
                return place(kind, id, file, Finding { origin: own.unwrap_or(node).origin.clone(), item, message });
            }
            Some(Definitions::Usable { file, .. }) => file.clone(),
            // Definitions that were not read from files have no place.
            _ => format!("{kind} \"{id}\"").into(),
        };
        Problem { definition: Some((kind, id.clone())), item, ..Problem::file(file, message) }
    }

    /// Of several entries that contradict each other, the one to blame: what a patch or the definition itself writes rather than what it inherits, and otherwise the first.
    pub fn cause(&self, kind: &'static str, id: &Id, items: &[Item]) -> Item {
        let rank = |item: &Item| {
            let Some(Definitions::Usable { content, file }) = self.sources.definitions.get(&(kind, id.clone())) else { return 0 };
            let Some(node) = content.get(item) else { return 0 };
            let source = &node.origin.file;
            let patches = source.pack != id.pack() && self.sources.reach.get(&source.pack).is_some_and(|reach| reach.contains(id.pack()));
            if patches { 2 } else { (source.path == *file) as usize }
        };
        // Of equal ones, `max_by_key` takes the last.
        items.iter().rev().max_by_key(|item| rank(item)).cloned().unwrap_or_default()
    }

    /// Loads every pack in a directory. Definitions with mistakes are missing in the library, except for missions that only name unknown places.
    pub fn read(packs: &Path) -> (Library, Vec<Problem>) {
        let mut log = Log::default();
        let mut library = Library::default();
        let found = find_packs(packs, &mut log);
        let order = load_order(&found, &mut log);
        let mut loader = Loader { root: packs, packs: vec![], sources: Sources::default(), log };
        for name in order {
            let pack = &found[&name];
            let mut reach: BTreeSet<String> = pack.requires().iter().flat_map(|(r, _)| loader.sources.reach[r].clone()).collect();
            reach.insert(name.clone());
            loader.sources.reach.insert(name.clone(), reach);
            loader.check_folders(&pack.folder);
            loader.packs.push((name.clone(), pack.folder.clone()));
            library.packs.extend(pack.info.clone().map(|info| (name, info)));
        }
        library.units = loader.load(&library);
        library.models = loader.load(&library);
        library.props = loader.load(&library);
        library.plants = loader.load(&library);
        library.surfaces = loader.load(&library);
        library.styles = loader.load(&library);
        library.compositions = loader.load(&library);
        library.maps = loader.load(&library);
        library.missions = loader.load(&library);
        library.sources = loader.sources;
        let mut problems = loader.log.0;
        Problem::tidy(&mut problems);
        (library, problems)
    }
}

struct Pack {
    folder: PathBuf,
    /// Content of `pack.toml`, or nothing if its text cannot be parsed.
    content: Option<Node>,
    info: Option<PackInfo>,
}

impl Pack {
    /// Required packs with the place where each one is named.
    fn requires(&self) -> Vec<(String, Origin)> {
        let list = self.content.as_ref().and_then(|c| c.table()?.get("requires"));
        match list.map(|l| &l.data) {
            Some(crate::tree::Data::Array(names)) => names.iter().filter_map(|n| Some((n.text()?.to_string(), n.origin.clone()))).collect(),
            _ => vec![],
        }
    }
}

/// Entries of a directory in the order of their names, without hidden ones.
fn entries(folder: &Path) -> std::io::Result<Vec<(String, PathBuf)>> {
    let mut all = std::fs::read_dir(folder)?.map(|e| e.map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))).collect::<std::io::Result<Vec<_>>>()?;
    all.retain(|(name, _)| !name.starts_with('.'));
    all.sort();
    Ok(all)
}

fn parse(pack: &str, path: &Path, log: &mut Log) -> Option<Node> {
    let bytes = std::fs::read(path).map_err(|e| log.add(Problem::file(path, e.to_string()))).ok()?;
    let text = String::from_utf8(bytes).map_err(|e| {
        let start = &e.as_bytes()[..e.utf8_error().valid_up_to()];
        let line = 1 + start.iter().filter(|b| **b == b'\n').count();
        log.add(Problem { line: Some(line), ..Problem::file(path, "the text has another encoding than UTF-8; save the file as UTF-8") });
    });
    let text = text.ok()?;
    let source = Arc::new(Source { path: path.to_path_buf(), pack: pack.to_string() });
    Node::parse(&source, &text).map_err(|problems| problems.into_iter().for_each(|p| log.add(p))).ok()
}

/// Reads checked content into its type.
fn deserialize<T: DeserializeOwned>(content: &Node) -> Result<T, Finding> {
    serde_path_to_error::deserialize(content.to_value()).map_err(|e| {
        let item = Item::from(e.path());
        Finding { origin: content.find(&item).origin.clone(), item, message: e.inner().message().to_string() }
    })
}

fn check_name(name: &str, path: &Path, log: &mut Log) {
    if !valid_name(name) {
        log.add(Problem::file(path, format!("\"{name}\" is not a valid name; expected {NAME_RULE}")));
    }
}

fn find_packs(packs: &Path, log: &mut Log) -> BTreeMap<String, Pack> {
    let shape = Shape::new::<PackInfo>();
    let mut found = BTreeMap::new();
    let all = entries(packs).unwrap_or_else(|e| {
        log.add(Problem::file(packs, e.to_string()));
        vec![]
    });
    if log.0.is_empty() && !all.iter().any(|(_, path)| path.is_dir()) {
        log.add(Problem::file(packs, "the directory contains no packs"));
    }
    for (name, folder) in all.into_iter().filter(|(_, path)| path.is_dir()) {
        let file = folder.join("pack.toml");
        if !file.is_file() {
            log.add(Problem::file(&folder, "the folder contains no \"pack.toml\""));
            continue;
        }
        check_name(&name, &folder, log);
        let content = parse(&name, &file, log);
        let info = content.as_ref().and_then(|content| {
            let findings = shape.check(content, false);
            let info = if findings.is_empty() { deserialize(content).map_err(|f| vec![f]) } else { Err(findings) };
            info.map_err(|findings| findings.into_iter().for_each(|f| log.at(&f.origin, f.item, f.message))).ok()
        });
        found.insert(name, Pack { folder, content, info });
    }
    found
}

/// Names of the packs with every pack after those it requires, otherwise by name. Packs whose requirements are not met are left out.
fn load_order(found: &BTreeMap<String, Pack>, log: &mut Log) -> Vec<String> {
    let mut order: Vec<String> = vec![];
    let ready = |name: &String, pack: &Pack, order: &[String]| !order.contains(name) && pack.content.is_some() && pack.requires().iter().all(|(r, _)| order.contains(r));
    while let Some((name, _)) = found.iter().find(|(name, pack)| ready(name, pack, &order)) {
        order.push(name.clone());
    }
    let mut in_cycle = BTreeSet::new();
    for (name, pack) in found.iter().filter(|(name, _)| !order.contains(name)) {
        for (i, (required, origin)) in pack.requires().iter().enumerate() {
            let item = Item::default().key("requires").index(i);
            if !found.contains_key(required) {
                log.at(origin, item, format!("there is no pack \"{required}\"; {}", hint(required, found.keys().filter(|k| *k != name).map(String::as_str))));
            } else if !in_cycle.contains(name) && let Some(cycle) = cycle(found, name, required) {
                let steps = cycle.iter().map(|p| format!("\"{p}\"")).collect::<Vec<_>>().join(", which requires ");
                log.at(origin, item, format!("\"{name}\" requires {steps}"));
                in_cycle.extend(cycle);
            }
        }
    }
    order
}

/// Requirements that lead from `next` back to `start`.
fn cycle(found: &BTreeMap<String, Pack>, start: &str, next: &str) -> Option<Vec<String>> {
    fn search(found: &BTreeMap<String, Pack>, start: &str, name: &str, path: &mut Vec<String>) -> bool {
        if path.iter().any(|p| p == name) {
            return false;
        }
        path.push(name.to_string());
        if name == start || found.get(name).is_some_and(|p| p.requires().iter().any(|(r, _)| search(found, start, r, path))) {
            return true;
        }
        path.pop();
        false
    }
    let mut path = vec![];
    search(found, start, next, &mut path).then_some(path)
}

/// Changes that a file applies to a definition.
struct Patch {
    target: Id,
    /// Where the target is named.
    origin: Origin,
    content: Node,
}

/// A definition before its parent and its patches are combined with it.
struct Raw {
    path: PathBuf,
    content: Node,
    parent: Option<(Id, Origin)>,
    is_abstract: bool,
    patches: Vec<Node>,
}

/// Name of another definition at the top of a file.
fn take_id(content: &mut Node, key: &str, log: &mut Log) -> Result<Option<(Id, Origin)>, ()> {
    let Some(node) = content.table_mut().and_then(|t| t.shift_remove(key)) else { return Ok(None) };
    match node.text() {
        Some(text) if text.split_once(':').is_some_and(|(pack, name)| valid_name(pack) && valid_name(name)) => Ok(Some((text.into(), node.origin))),
        _ => {
            log.at(&node.origin, Item::default().key(key), format!("expected the name of a definition as \"pack:name\", found {}", node.describe()));
            Err(())
        }
    }
}

/// Whether a file name looks like a misspelled ending of a definition.
fn almost_toml(name: &str) -> bool {
    let name = name.to_lowercase();
    name.contains(".toml") || name.rsplit_once('.').is_some_and(|(_, end)| strsim::damerau_levenshtein(end, "toml") <= 1)
}

/// Content of a file that is not known to be a definition.
fn try_parse(path: &Path) -> Option<Node> {
    parse("", path, &mut Log::default())
}

/// Whether a text file contains a definition, which only lacks the right ending.
fn is_definition(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "txt") && try_parse(path).is_some_and(|n| n.table().is_some_and(|t| !t.is_empty()))
}

/// Folder for the kind of definition that knows the most entries of a file, if there is only one such kind.
fn likely_folder(path: &Path) -> Option<&'static str> {
    let content = try_parse(path)?;
    let shapes = [
        Shape::new::<Unit>(),
        Shape::new::<Model>(),
        Shape::new::<Prop>(),
        Shape::new::<Plant>(),
        Shape::new::<Surface>(),
        Shape::new::<Style>(),
        Shape::new::<Composition>(),
        Shape::new::<Map>(),
        Shape::new::<Mission>(),
    ];
    let known = shapes.map(|s| s.familiar(&content));
    let most = known.into_iter().max().filter(|m| *m > 0)?;
    let mut best = FOLDERS.into_iter().zip(known).filter(|(_, n)| *n == most);
    best.next().filter(|_| best.next().is_none()).map(|(folder, _)| folder)
}

struct Loader<'a> {
    root: &'a Path,
    /// Names and folders in the order of loading.
    packs: Vec<(String, PathBuf)>,
    sources: Sources,
    log: Log,
}

impl Loader<'_> {
    /// Finds misspelled folders for definitions, and definitions outside of these folders. Other folders and files are left to the author.
    fn check_folders(&mut self, folder: &Path) {
        for (name, path) in entries(folder).unwrap_or_default() {
            if path.is_dir() {
                if !FOLDERS.contains(&name.as_str()) && !similar(&name, FOLDERS).is_empty() {
                    self.log.add(Problem::file(path, format!("unknown folder; {}", hint(&name, FOLDERS))));
                }
            } else if name != "pack.toml" && (almost_toml(&name) || is_definition(&path)) {
                let advice = match likely_folder(&path) {
                    Some(folder) => format!("move it to the folder \"{folder}\""),
                    None => format!("definitions belong into one of the folders {}", FOLDERS.join(", ")),
                };
                self.log.add(Problem::file(path, format!("a definition directly in the folder of the pack is not loaded; {advice}")));
            }
        }
    }

    /// Finds the files with definitions of a kind in a pack.
    fn files(&mut self, kind: &str, folder: &Path) -> Vec<(String, PathBuf)> {
        let folder = folder.join(format!("{kind}s"));
        if !folder.exists() {
            return vec![];
        }
        let own = format!("{kind}.toml");
        let mut files: Vec<(String, PathBuf)> = vec![];
        let all = entries(&folder).unwrap_or_else(|e| {
            self.log.add(Problem::file(&folder, e.to_string()));
            vec![]
        });
        for (name, path) in all {
            let (name, path) = if path.is_dir() {
                let inner: Vec<_> = entries(&path).unwrap_or_default().into_iter().filter(|(n, p)| !p.is_dir() && *n != own && almost_toml(n)).collect();
                for (wrong, path) in &inner {
                    let hint = if similar(wrong, [own.as_str()]).is_empty() { format!("the definition of this folder is called \"{own}\"") } else { format!("did you mean \"{own}\"?") };
                    self.log.add(Problem::file(path, format!("unknown file; {hint}")));
                }
                let file = path.join(&own);
                if !file.is_file() {
                    if inner.is_empty() {
                        self.log.add(Problem::file(&path, format!("the folder contains no \"{own}\"")));
                    }
                    continue;
                }
                (name, file)
            } else if let Some(name) = name.strip_suffix(".toml") {
                (name.to_string(), path)
            } else {
                if almost_toml(&name) || is_definition(&path) {
                    self.log.add(Problem::file(path, "unknown file; the names of definitions end in \".toml\""));
                }
                continue;
            };
            match files.iter().find(|(n, _)| *n == name) {
                Some((_, first)) => self.log.add(Problem::file(path, format!("\"{name}\" is already defined in {}", first.display()))),
                None => {
                    check_name(&name, &path, &mut self.log);
                    files.push((name, path));
                }
            }
        }
        files
    }

    /// Loads all definitions of a kind from all packs. The library contains the kinds that were loaded before.
    fn load<T: Definition>(&mut self, library: &Library) -> BTreeMap<Id, Entry<T>> {
        let mut raw: BTreeMap<Id, Option<Raw>> = BTreeMap::new();
        let mut patches = vec![];
        for (pack, folder) in self.packs.clone() {
            for (name, path) in self.files(T::KIND, &folder) {
                let id = Id(format!("{pack}:{name}"));
                match self.open(&pack, &path) {
                    Some(Opened::Definition(definition)) => _ = raw.insert(id, Some(definition)),
                    Some(Opened::Patch(patch)) => patches.push(patch),
                    None => _ = raw.insert(id, None),
                }
            }
        }
        for patch in patches {
            let user = patch.origin.file.pack.clone();
            let item = Item::default().key("patch");
            if self.usable(T::KIND, &patch.target, &raw, &user, &patch.origin, item) && let Some(Some(target)) = raw.get_mut(&patch.target) {
                target.patches.push(patch.content);
            }
        }
        let mut combiner = Combiner { kind: T::KIND, shape: Shape::new::<T>(), raw, done: BTreeMap::new(), sound: BTreeSet::new() };
        for id in combiner.raw.keys().cloned().collect::<Vec<_>>() {
            combiner.combine(&id, &mut vec![], self);
        }
        let Combiner { raw, mut done, sound, .. } = combiner;
        let mut all = BTreeMap::new();
        for (id, raw) in raw {
            let state = match raw {
                Some(raw) if sound.contains(&id) && raw.is_abstract => Definitions::Abstract,
                Some(raw) if sound.contains(&id) => {
                    let (mut content, _) = done.remove(&id).flatten().expect("sound definitions have content");
                    let mut findings = T::resolve(&mut content, library);
                    let entry = if findings.is_empty() || T::LENIENT { self.finish::<T>(&raw.path, &content).map_err(|f| findings.push(f)).ok() } else { None };
                    findings.into_iter().for_each(|f| self.log.add(place(T::KIND, &id, &raw.path, f)));
                    match entry {
                        Some(entry) => {
                            all.insert(id.clone(), entry);
                            Definitions::Usable { file: raw.path, content }
                        }
                        None => Definitions::Broken,
                    }
                }
                _ => Definitions::Broken,
            };
            self.sources.definitions.insert((T::KIND, id), state);
        }
        all
    }

    fn open(&mut self, pack: &str, path: &Path) -> Option<Opened> {
        let mut content = parse(pack, path, &mut self.log)?;
        let log = &mut self.log;
        let target = take_id(&mut content, "patch", log);
        let parent = take_id(&mut content, "extends", log);
        let mark = content.table_mut().and_then(|t| t.shift_remove("abstract"));
        if let Some(node) = mark.as_ref().filter(|n| n.flag().is_none()) {
            log.at(&node.origin, Item::default().key("abstract"), format!("expected true or false, found {}", node.describe()));
        }
        let (target, parent) = (target.ok()?, parent.ok()?);
        if let Some((target, origin)) = target {
            for (key, place) in [("extends", parent.map(|(_, o)| o)), ("abstract", mark.map(|n| n.origin))] {
                if let Some(origin) = place {
                    log.at(&origin, Item::default().key(key), format!("a patch cannot contain \"{key}\""));
                }
            }
            return Some(Opened::Patch(Patch { target, origin, content }));
        }
        let is_abstract = mark.and_then(|n| n.flag()).unwrap_or(false);
        Some(Opened::Definition(Raw { path: path.to_path_buf(), content, parent, is_abstract, patches: vec![] }))
    }

    /// Whether a pack can build on a definition; reports the reason if not.
    fn usable(&mut self, kind: &str, id: &Id, known: &BTreeMap<Id, Option<Raw>>, user: &str, origin: &Origin, item: Item) -> bool {
        let mistake = match known.contains_key(id) {
            false => Some(format!("there is no {kind} \"{id}\"; {}", hint(&id.0, known.keys().filter(|k| self.sources.reach_mistake(user, k).is_none()).map(|k| k.0.as_str())))),
            true => self.sources.reach_mistake(user, id),
        };
        if let Some(message) = &mistake {
            self.log.at(origin, item, message);
        }
        mistake.is_none()
    }

    fn finish<T: Definition>(&self, path: &Path, content: &Node) -> Result<Entry<T>, Finding> {
        let mut value: T = deserialize(content)?;
        let folder = path.parent().unwrap_or(Path::new(""));
        for (item, file) in value.files() {
            // An inherited file lies next to the definition that names it.
            let source = content.find(&item).origin.file.path.parent().unwrap_or(Path::new(""));
            if source != folder {
                let steps = |p: &Path| p.strip_prefix(self.root).unwrap_or(p).components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>();
                *file = steps(folder).iter().map(|_| "..".to_string()).chain(steps(source)).chain([file.clone()]).collect::<Vec<_>>().join("/");
            }
        }
        Ok(Entry { value: Arc::new(value), folder: folder.to_path_buf() })
    }
}

enum Opened {
    Definition(Raw),
    Patch(Patch),
}

/// Combines the definitions of a kind, each one after its parent.
struct Combiner {
    kind: &'static str,
    shape: Shape,
    /// Definitions by name; those that cannot be parsed have no content.
    raw: BTreeMap<Id, Option<Raw>>,
    /// Finished definitions, without content if a parent is missing.
    done: BTreeMap<Id, Option<(Node, Merging)>>,
    /// Definitions without any mistake.
    sound: BTreeSet<Id>,
}

impl Combiner {
    fn combine(&mut self, id: &Id, heirs: &mut Vec<Id>, loader: &mut Loader) {
        if self.done.contains_key(id) {
            return;
        }
        let Some(Some(raw)) = self.raw.get(id) else {
            self.done.insert(id.clone(), None);
            return;
        };
        let base = match raw.parent.clone() {
            None => Some((raw.content.clone(), Merging::default())),
            Some((parent, origin)) => {
                let item = Item::default().key("extends");
                heirs.push(id.clone());
                if let Some(start) = heirs.iter().position(|h| *h == parent) {
                    let steps = heirs[start..].iter().chain([&parent]).map(|h| format!("\"{h}\"")).collect::<Vec<_>>().join(" extends ");
                    loader.log.at(&origin, item, format!("a definition cannot extend itself: {steps}"));
                } else if loader.usable(self.kind, &parent, &self.raw, &origin.file.pack.clone(), &origin, item) {
                    self.combine(&parent, heirs, loader);
                }
                heirs.pop();
                self.done.get(&parent).and_then(|p| p.as_ref()).map(|(content, merging)| {
                    let mut content = content.clone();
                    let mut merging = merging.inherited();
                    let own = self.raw[id].as_ref().unwrap().content.clone();
                    let place = own.origin.clone();
                    self.shape.merge(&mut content, own, &mut merging);
                    // Whatever is missing as a whole is missing in the file of the definition.
                    content.origin = place;
                    (content, merging)
                })
            }
        };
        let raw = self.raw[id].as_ref().unwrap();
        let done = base.map(|(mut content, mut merging)| {
            for patch in &raw.patches {
                self.shape.merge(&mut content, patch.clone(), &mut merging);
            }
            let mut findings = std::mem::take(&mut merging.findings);
            findings.extend(self.shape.check(&content, raw.is_abstract));
            if findings.is_empty() {
                self.sound.insert(id.clone());
            }
            findings.into_iter().for_each(|f| loader.log.add(place(self.kind, id, &raw.path, f)));
            (content, merging)
        });
        self.done.insert(id.clone(), done);
    }
}
