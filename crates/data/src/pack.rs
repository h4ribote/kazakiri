//! Finding packs, combining definitions with their parents, and reading them into types.

use crate::{Map, Mission, Model, Text, Unit};
use anyhow::{Context, Result, bail};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use toml::{Table, Value};

/// Name of a definition as `pack:name`.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(transparent)]
pub struct Id(pub String);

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
    /// Packs that must be loaded before this one.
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
    pub maps: BTreeMap<Id, Entry<Map>>,
    pub missions: BTreeMap<Id, Entry<Mission>>,
}

/// A definition before its parents are merged in.
struct Raw {
    table: Table,
    path: PathBuf,
}

type RawSet = BTreeMap<Id, Raw>;

impl Library {
    /// Loads every folder with a `pack.toml` in the given directory.
    pub fn load(packs: &Path) -> Result<Library> {
        let mut found = BTreeMap::new();
        for entry in std::fs::read_dir(packs).with_context(|| packs.display().to_string())? {
            let folder = entry?.path();
            let file = folder.join("pack.toml");
            if file.is_file() {
                let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let info: PackInfo = read(read_table(&file)?).with_context(|| file.display().to_string())?;
                found.insert(name, (folder, info));
            }
        }
        let mut library = Library::default();
        let [mut units, mut models, mut maps, mut missions] = [(); 4].map(|_| RawSet::new());
        for name in load_order(&found)? {
            let (folder, info) = found.remove(&name).unwrap();
            for (kind, set) in [("unit", &mut units), ("model", &mut models), ("map", &mut maps), ("mission", &mut missions)] {
                collect(&folder, &name, kind, set)?;
            }
            library.packs.insert(name, info);
        }
        library.units = finish(&units)?;
        library.models = finish(&models)?;
        library.maps = finish(&maps)?;
        library.missions = finish(&missions)?;
        Ok(library)
    }
}

/// Names of the packs with every pack after those it requires.
fn load_order(found: &BTreeMap<String, (PathBuf, PackInfo)>) -> Result<Vec<String>> {
    let mut order: Vec<String> = vec![];
    while order.len() < found.len() {
        let next = found.iter().find(|(name, (_, info))| !order.contains(name) && info.requires.iter().all(|r| order.contains(r)));
        let Some((name, _)) = next else {
            let (name, (_, info)) = found.iter().find(|(name, _)| !order.contains(name)).unwrap();
            let missing: Vec<&String> = info.requires.iter().filter(|r| !order.contains(r)).collect();
            bail!("pack \"{name}\" requires {missing:?}, which cannot be loaded before it");
        };
        order.push(name.clone());
    }
    Ok(order)
}

fn read_table(path: &Path) -> Result<Table> {
    let text = std::fs::read_to_string(path).with_context(|| path.display().to_string())?;
    text.parse::<Table>().with_context(|| path.display().to_string())
}

fn read<T: DeserializeOwned>(table: Table) -> Result<T> {
    serde_path_to_error::deserialize(Value::Table(table)).map_err(|e| anyhow::anyhow!("{}: {}", e.path(), e.inner()))
}

/// Reads `<kind>s/<name>.toml` and `<kind>s/<name>/<kind>.toml` of a pack.
fn collect(folder: &Path, pack: &str, kind: &str, set: &mut RawSet) -> Result<()> {
    let Ok(entries) = std::fs::read_dir(folder.join(format!("{kind}s"))) else { return Ok(()) };
    let mut paths: Vec<PathBuf> = entries.collect::<std::io::Result<Vec<_>>>()?.iter().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let path = if path.is_dir() { path.join(format!("{kind}.toml")) } else { path };
        if path.extension().is_none_or(|e| e != "toml") || !path.is_file() {
            continue;
        }
        let mut table = read_table(&path)?;
        match table.remove("patch") {
            Some(Value::String(target)) => {
                let base = set.get_mut(&Id(target.clone())).with_context(|| format!("{}: there is no {kind} \"{target}\" to patch", path.display()))?;
                merge(&mut base.table, table);
            }
            Some(_) => bail!("{}: \"patch\" is the name of another {kind}", path.display()),
            None => {
                set.insert(Id(format!("{pack}:{name}")), Raw { table, path });
            }
        }
    }
    Ok(())
}

/// Lays `over` on top of `base`. Tables are combined entry by entry, everything else is replaced, and `{ remove = true }` deletes an entry.
fn merge(base: &mut Table, over: Table) {
    for (key, value) in over {
        match (base.get_mut(&key), value) {
            (_, Value::Table(t)) if t.get("remove") == Some(&Value::Boolean(true)) => {
                base.remove(&key);
            }
            (Some(Value::Table(old)), Value::Table(new)) if ["type", "block"].iter().all(|tag| new.get(*tag).is_none_or(|t| old.get(*tag) == Some(t))) => merge(old, new),
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

fn resolve(set: &RawSet, id: &Id, seen: &mut BTreeSet<Id>) -> Result<Table> {
    let raw = set.get(id).with_context(|| format!("\"{id}\" does not exist"))?;
    if !seen.insert(id.clone()) {
        bail!("\"{id}\" extends itself");
    }
    let mut table = raw.table.clone();
    match table.remove("extends") {
        Some(Value::String(parent)) => {
            let mut base = resolve(set, &Id(parent), seen).with_context(|| format!("extended by \"{id}\""))?;
            base.remove("abstract");
            merge(&mut base, table);
            Ok(base)
        }
        Some(_) => bail!("\"extends\" of \"{id}\" is not a name"),
        None => Ok(table),
    }
}

fn finish<T: DeserializeOwned>(set: &RawSet) -> Result<BTreeMap<Id, Entry<T>>> {
    let mut all = BTreeMap::new();
    for (id, raw) in set {
        let place = || raw.path.display().to_string();
        let mut table = resolve(set, id, &mut BTreeSet::new()).with_context(place)?;
        // Abstract definitions exist only to be extended.
        if table.remove("abstract") == Some(Value::Boolean(true)) {
            continue;
        }
        let value = Arc::new(read(table).with_context(place)?);
        all.insert(id.clone(), Entry { value, folder: raw.path.parent().unwrap_or(Path::new("")).to_path_buf() });
    }
    Ok(all)
}
