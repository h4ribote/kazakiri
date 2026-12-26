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
}
