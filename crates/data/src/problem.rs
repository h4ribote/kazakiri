//! Mistakes in packs, described for the people who write them.

use crate::Id;
use std::collections::BTreeSet;
use std::fmt;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;

/// Rule for names of packs, definitions and their entries, as a pattern and in words.
pub const NAME_PATTERN: &str = "^[a-z0-9_-]+$";
pub const NAME_RULE: &str = "lowercase letters, digits, \"_\" and \"-\"";

/// Known names are listed up to this number.
const LISTED: usize = 40;

/// A mistake in a pack with the place where it is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub file: PathBuf,
    /// Counted from 1.
    pub line: Option<usize>,
    /// Entry inside of the definition; empty for the whole file.
    pub item: Item,
    pub message: String,
    /// Kind and name of the definition that is wrong, if its content can be read at all.
    pub definition: Option<(&'static str, Id)>,
    /// File of that definition, when `file` contributes to it only as a parent or a patch.
    pub inherited_by: Option<PathBuf>,
}

impl Problem {
    /// A mistake that concerns a file as a whole.
    pub fn file(file: impl Into<PathBuf>, message: impl Into<String>) -> Problem {
        Problem { file: file.into(), line: None, item: Item::default(), message: message.into(), definition: None, inherited_by: None }
    }

    /// Puts mistakes into the order of the files and keeps those that several definitions inherit only once.
    pub fn tidy(problems: &mut Vec<Problem>) {
        problems.sort_by(|a, b| (&a.file, a.line, a.inherited_by.is_some()).cmp(&(&b.file, b.line, b.inherited_by.is_some())));
        let mut seen = BTreeSet::new();
        problems.retain(|p| seen.insert((p.file.clone(), p.line, p.item.to_string(), p.message.clone())));
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", self.file.display())?;
        if let Some(line) = self.line {
            write!(f, ":{line}")?;
        }
        if !self.item.0.is_empty() {
            write!(f, ": {}", self.item)?;
        }
        write!(f, ": {}", self.message)?;
        match (&self.definition, &self.inherited_by) {
            (Some((kind, id)), Some(file)) => write!(f, " (in {kind} \"{id}\" of {})", file.display()),
            _ => Ok(()),
        }
    }
}

/// Runs a check of a definition. If the program itself fails at the definition, the answer is a message about this.
pub fn guarded<T>(check: impl FnOnce() -> T) -> Result<T, String> {
    std::panic::catch_unwind(AssertUnwindSafe(check)).map_err(|panic| {
        let reason = panic.downcast_ref::<String>().map(String::as_str).or_else(|| panic.downcast_ref::<&str>().copied()).unwrap_or("unknown reason");
        format!("the program fails at this definition, which it should not whatever is written there; please report it with the file ({reason})")
    })
}

/// Path of an entry inside of a definition, shown like `triggers.start.do[0].message`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item(pub Vec<Step>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Key(String),
    Index(usize),
}

impl Item {
    pub fn key(&self, key: &str) -> Item {
        self.with(Step::Key(key.to_string()))
    }

    pub fn index(&self, index: usize) -> Item {
        self.with(Step::Index(index))
    }

    fn with(&self, step: Step) -> Item {
        Item(self.0.iter().cloned().chain([step]).collect())
    }
}

impl From<&serde_path_to_error::Path> for Item {
    fn from(path: &serde_path_to_error::Path) -> Item {
        use serde_path_to_error::Segment;
        let step = |s: &Segment| match s {
            Segment::Seq { index } => Some(Step::Index(*index)),
            Segment::Map { key } => Some(Step::Key(key.clone())),
            Segment::Enum { variant } => Some(Step::Key(variant.clone())),
            Segment::Unknown => None,
        };
        Item(path.iter().map_while(step).collect())
    }
}

impl fmt::Display for Item {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (i, step) in self.0.iter().enumerate() {
            match step {
                Step::Index(index) => write!(f, "[{index}]")?,
                Step::Key(key) => {
                    let dot = if i > 0 { "." } else { "" };
                    let bare = !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || "_-".contains(c));
                    if bare { write!(f, "{dot}{key}")? } else { write!(f, "{dot}{key:?}")? }
                }
            }
        }
        Ok(())
    }
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_-".contains(c))
}

/// Known names that are close to a wrong one, closest first.
pub fn similar<'a>(wrong: &str, known: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    let wrong = wrong.to_lowercase();
    let limit = (wrong.chars().count() / 3).max(1);
    let name = |id: &str| id.split_once(':').map(|(_, name)| name.to_string());
    let mut close: Vec<(usize, &str)> = known
        .into_iter()
        .map(|k| {
            // The right name in the wrong pack is a likely mistake.
            let same_name = name(&wrong).is_some() && name(&wrong) == name(k);
            (if same_name { 1 } else { strsim::damerau_levenshtein(&wrong, k) }, k)
        })
        .filter(|(distance, _)| *distance <= limit)
        .collect();
    close.sort();
    close.into_iter().map(|(_, k)| k).take(3).collect()
}

/// End of a message about an unknown name: close matches, or else all known names.
pub fn hint<'a>(wrong: &str, known: impl IntoIterator<Item = &'a str>) -> String {
    let known: Vec<&str> = known.into_iter().collect();
    let close = similar(wrong, known.iter().copied());
    if !close.is_empty() {
        return format!("did you mean {}?", close.iter().map(|k| format!("\"{k}\"")).collect::<Vec<_>>().join(" or "));
    }
    list(&known)
}

/// "known: a, b, c", shortened when there are many.
pub fn list(known: &[&str]) -> String {
    if known.is_empty() {
        return "there are none".into();
    }
    let more = if known.len() > LISTED { format!(" and {} more", known.len() - LISTED) } else { String::new() };
    format!("known: {}{more}", known.iter().take(LISTED).copied().collect::<Vec<_>>().join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_prefer_close_names() {
        let known = ["max_load", "min_load", "lifetime"];
        assert_eq!(hint("max_lod", known), "did you mean \"max_load\"?");
        assert_eq!(hint("Lifetime", known), "did you mean \"lifetime\"?");
        assert_eq!(hint("color", known), "known: max_load, min_load, lifetime");
        assert_eq!(hint("example:gannet", ["std:gannet", "std:shrike"]), "did you mean \"std:gannet\"?");
        assert_eq!(hint("x", []), "there are none");
    }

    #[test]
    fn failures_of_the_program_become_messages() {
        assert_eq!(guarded(|| 3), Ok(3));
        let (low, high) = (28.0f64, 20.0);
        assert!(guarded(|| 1.0f64.clamp(low, high)).unwrap_err().contains("min > max"));
        assert!(guarded(|| -> i32 { panic!("odd") }).unwrap_err().ends_with("(odd)"));
    }

    #[test]
    fn items_are_written_like_toml_keys() {
        let item = Item::default().key("logic").key("seeker.on").key("inputs").index(2);
        assert_eq!(item.to_string(), "logic.\"seeker.on\".inputs[2]");
    }
}
