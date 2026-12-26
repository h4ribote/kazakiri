//! Short names on the instruments, whose font has only capitals.

use kazakiri_data::instrument::LETTERS;
use kazakiri_data::unit::Component;
use kazakiri_sim::{Kind, Kinds};

/// Most characters of a name.
const LONGEST: usize = 10;

/// Capitals of an English name, whose words lose their ends until all fit.
fn shorten(name: &str) -> String {
    let clean: String = name.to_uppercase().chars().filter(|c| *c == ' ' || LETTERS.contains(*c)).collect();
    let words: Vec<&str> = clean.split_whitespace().collect();
    let cut = |length: usize| words.iter().map(|w| w.chars().take(length).collect::<String>()).collect::<Vec<_>>().join(" ");
    let fitting = (1..=LONGEST).rev().map(cut).find(|n| n.chars().count() <= LONGEST);
    fitting.unwrap_or_else(|| clean.chars().filter(|c| *c != ' ').take(LONGEST).collect())
}

/// Names that differ from each other: equal ones get the number of their place at the end.
fn distinct(names: Vec<String>) -> Vec<String> {
    let twice = |name: &String| names.iter().filter(|n| *n == name).count() > 1;
    let number = |(i, name): (usize, &String)| {
        let end = format!(" {}", i + 1);
        if twice(name) { name.chars().take(LONGEST - end.len()).collect::<String>() + &end } else { name.clone() }
    };
    names.iter().enumerate().map(number).collect()
}

/// Name of a unit on the instruments.
fn unit(kind: &Kind) -> String {
    kind.def.short.clone().unwrap_or_else(|| shorten(kind.def.name.get("en")))
}

/// Name of what a component releases or fires.
pub fn load(kind: &Kind, component: usize, kinds: &Kinds) -> String {
    match &kind.equipment[component].spec {
        Component::Launcher(l) => kinds.get(&l.unit).map(|k| unit(k)).unwrap_or_default(),
        _ => "GUN".into(),
    }
}

/// Names of weapons in the order of their keys, no two of which are alike.
pub fn weapons(kind: &Kind, components: &[usize], kinds: &Kinds) -> Vec<String> {
    distinct(components.iter().map(|i| load(kind, *i, kinds)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_names_lose_the_ends_of_their_words() {
        let names = ["Chaff", "Anti-ship missile", "Long range anti-ship missile", "Supercalifragilistic", "Mk. 82", "A b c d e f g h i j", "爆弾 500 kg"];
        assert_eq!(names.map(shorten), ["CHAFF", "ANTI MISS", "L R A M", "SUPERCALIF", "MK. 82", "ABCDEFGHIJ", "500 KG"]);
    }

    #[test]
    fn no_two_weapons_look_alike() {
        let given = |names: &[&str]| distinct(names.iter().map(|n| shorten(n)).collect());
        assert_eq!(given(&["Anti-ship missile", "Anti-ship missive", "Chaff"]), ["ANTI MIS 1", "ANTI MIS 2", "CHAFF"]);
        let many: Vec<String> = distinct(vec!["ABCDEFGHIJ".into(); 12]);
        let mut sorted = many.clone();
        sorted.sort();
        sorted.dedup();
        assert!(sorted.len() == 12 && many.iter().all(|n| n.chars().count() <= LONGEST), "{many:?}");
    }
}
