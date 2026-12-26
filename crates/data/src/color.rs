//! Colors written as "#rrggbb".

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, de::Error};
use std::borrow::Cow;

/// Red, green and blue in sRGB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub [u8; 3]);

impl Color {
    /// Color from a number such as `0xc4b68c`.
    pub const fn hex(rgb: u32) -> Color {
        Color([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8])
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        text.strip_prefix('#')
            .filter(|digits| digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|digits| u32::from_str_radix(digits, 16).ok())
            .map(Color::hex)
            .ok_or_else(|| D::Error::custom(format!("\"{text}\" is not a color; colors are written as \"#rrggbb\" with hexadecimal digits")))
    }
}

impl JsonSchema for Color {
    fn schema_name() -> Cow<'static, str> {
        "Color".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "description": "Color as \"#rrggbb\"", "format": "color", "pattern": "^#[0-9a-fA-F]{6}$" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct One {
        v: Color,
    }

    #[test]
    fn colors_are_read_and_mistakes_are_named() {
        let read = |text: &str| toml::from_str::<One>(&format!("v = \"{text}\"")).map(|o| o.v).map_err(|e| e.to_string());
        assert_eq!(read("#c4b68C"), Ok(Color([196, 182, 140])));
        for wrong in ["c4b68c", "#c4b68", "#c4b68cff", "#c4b68g", "#+4b68c", "red", ""] {
            assert!(read(wrong).unwrap_err().contains(&format!("\"{wrong}\" is not a color")), "{wrong}");
        }
    }
}
