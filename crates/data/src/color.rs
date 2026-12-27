//! Colors written as "#rrggbb".

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, de::Error};
use std::borrow::Cow;
use std::fmt;

/// Red, green and blue in sRGB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub [u8; 3]);

impl Color {
    /// Color from a number such as `0xc4b68c`.
    pub const fn hex(rgb: u32) -> Color {
        Color([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8])
    }

    /// Strength of the light from 0 to 1.
    pub fn linear(self) -> [f32; 3] {
        self.0.map(|v| {
            let v = v as f32 / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        })
    }

    pub fn from_linear(light: [f32; 3]) -> Color {
        Color(light.map(|v| {
            let v = v.clamp(0.0, 1.0);
            let v = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
            (v * 255.0).round() as u8
        }))
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let [r, g, b] = self.0;
        write!(f, "#{r:02x}{g:02x}{b:02x}")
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
    fn light_and_back_gives_the_same_color() {
        for color in [0x000000, 0xffffff, 0x0a0b0c, 0x803a2e, 0x0280fe].map(Color::hex) {
            assert_eq!(Color::from_linear(color.linear()), color);
        }
        assert_eq!(Color::hex(0x0a803e).to_string(), "#0a803e");
        assert!((Color::hex(0x808080).linear()[0] - 0.216).abs() < 1e-3);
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
