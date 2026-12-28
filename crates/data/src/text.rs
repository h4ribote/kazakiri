//! Text for the player in one or several languages.

use schemars::JsonSchema;
use serde::Deserialize;
use std::collections::BTreeMap;

/// Either plain text or one text per language code, such as `{ ja = "...", en = "..." }`.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(untagged)]
pub enum Text {
    Plain(String),
    #[schemars(extend("propertyNames" = { "pattern": "^[a-z]{2,3}(-[A-Za-z0-9]+)*$", "description": "a language code such as \"ja\" or \"en\"" }))]
    Languages(BTreeMap<String, String>),
}

impl Default for Text {
    fn default() -> Self {
        Text::Plain(String::new())
    }
}

impl Text {
    /// The text in a language, else in English, else in any.
    pub fn get(&self, language: &str) -> &str {
        match self {
            Text::Plain(text) => text,
            Text::Languages(all) => all.get(language).or_else(|| all.get("en")).or_else(|| all.values().next()).map_or("", |t| t),
        }
    }

    /// Whether the text names what another one names, which may go on with a number or an explanation, such as "Argus" and "Argus (radar plane)".
    pub fn names(&self, other: &Text) -> bool {
        let same = |short: &str, long: &str| !short.is_empty() && long.strip_prefix(short).is_some_and(|rest| rest.is_empty() || rest.starts_with(' '));
        match self {
            Text::Plain(text) => same(text, other.get("en")),
            Text::Languages(all) => all.iter().any(|(language, text)| same(text, other.get(language))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_languages_fall_back_to_english() {
        let text = Text::Languages([("en".into(), "sea".into()), ("fr".into(), "mer".into())].into());
        assert_eq!((text.get("fr"), text.get("ja")), ("mer", "sea"));
        assert_eq!(Text::Plain("x".into()).get("ja"), "x");
    }

    #[test]
    fn a_short_name_stands_for_a_longer_one() {
        let argus = Text::Languages([("en".into(), "Argus (radar plane)".into()), ("ja".into(), "Arugasu (ki)".into())].into());
        let plain = |text: &str| Text::Plain(text.into());
        assert!(plain("Argus").names(&argus) && plain("Mule 2").names(&plain("Mule 2")) && plain("Mule").names(&plain("Mule 2")));
        assert!(!plain("Arg").names(&argus) && !plain("Argus 1").names(&argus) && !plain("").names(&argus) && !plain("Control").names(&argus));
        assert!(Text::Languages([("ja".into(), "Arugasu".into()), ("en".into(), "Eye".into())].into()).names(&argus));
    }
}
