//! Values written with their unit, such as "19.5t", "2.2mach" or "135kt". Everything is SI after loading.

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, de::Error};
use std::borrow::Cow;

type Units = &'static [(&'static str, f64)];

const DEGREE: f64 = std::f64::consts::PI / 180.0;
const G: f64 = 9.80665;

fn parse(text: &str, units: Units) -> Result<f64, String> {
    let text = text.trim();
    let split = text.char_indices().find(|(i, c)| !(c.is_ascii_digit() || *c == '.' || (*i == 0 && "+-".contains(*c)))).map_or(text.len(), |(i, _)| i);
    let (number, unit) = (&text[..split], text[split..].trim());
    let names = || units.iter().map(|u| u.0).collect::<Vec<_>>().join(", ");
    let factor = units.iter().find(|u| u.0 == unit).ok_or_else(|| format!("\"{text}\" needs one of the units {}", names()))?.1;
    number.parse::<f64>().map(|v| v * factor).map_err(|_| format!("\"{text}\" does not start with a number"))
}

/// Accepts exactly the texts that `parse` can read.
fn schema<'a>(units: impl IntoIterator<Item = &'a str>) -> Schema {
    let names: Vec<&str> = units.into_iter().collect();
    let pattern = format!("^\\s*[+-]?([0-9]+\\.?[0-9]*|\\.[0-9]+)\\s*({})\\s*$", names.join("|"));
    json_schema!({ "type": "string", "description": format!("A number with one of the units {}, in quotes", names.join(", ")), "pattern": pattern })
}

fn names(units: Units) -> impl Iterator<Item = &'static str> {
    units.iter().map(|u| u.0)
}

macro_rules! operators {
    ($name:ident: $($trait:ident $method:ident $sign:tt),*) => {
        $(impl std::ops::$trait<f64> for $name {
            type Output = f64;
            fn $method(self, other: f64) -> f64 {
                self.0 $sign other
            }
        }
        impl std::ops::$trait<$name> for f64 {
            type Output = f64;
            fn $method(self, other: $name) -> f64 {
                self $sign other.0
            }
        })*
    };
}

macro_rules! quantities {
    ($($(#[$doc:meta])* $name:ident: $units:expr;)*) => {
        $($(#[$doc])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
        pub struct $name(pub f64);

        impl $name {
            const UNITS: Units = $units;
        }

        // Calculations with quantities give plain numbers in SI units.
        operators!($name: Add add +, Sub sub -, Mul mul *, Div div /);

        impl std::ops::Deref for $name {
            type Target = f64;
            fn deref(&self) -> &f64 {
                &self.0
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                parse(&String::deserialize(d)?, Self::UNITS).map($name).map_err(D::Error::custom)
            }
        }

        impl JsonSchema for $name {
            fn schema_name() -> Cow<'static, str> {
                stringify!($name).into()
            }
            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                schema(names(Self::UNITS))
            }
        })*
    };
}

quantities! {
    Mass: &[("kg", 1.0), ("t", 1000.0), ("lb", 0.453_592_37)];
    Force: &[("N", 1.0), ("kN", 1000.0), ("lbf", 4.448_221_6)];
    Length: &[("m", 1.0), ("km", 1000.0), ("ft", 0.3048), ("nm", 1852.0)];
    Area: &[("m2", 1.0), ("ft2", 0.092_903_04)];
    /// In radians.
    Angle: &[("deg", DEGREE), ("rad", 1.0)];
    /// In radians per second.
    AngularRate: &[("deg/s", DEGREE), ("rad/s", 1.0)];
    MassFlow: &[("kg/s", 1.0)];
    Duration: &[("s", 1.0), ("min", 60.0)];
    Speed: &[("m/s", 1.0), ("km/h", 1.0 / 3.6), ("kt", 1852.0 / 3600.0)];
    Acceleration: &[("m/s2", 1.0), ("g", G)];
}

/// Speed that is either absolute or relative to the speed of sound where it is used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FlightSpeed {
    Absolute(f64),
    Mach(f64),
}

impl FlightSpeed {
    pub fn at(self, sound: f64) -> f64 {
        match self {
            FlightSpeed::Absolute(v) => v,
            FlightSpeed::Mach(m) => m * sound,
        }
    }
}

impl<'de> Deserialize<'de> for FlightSpeed {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        if text.trim().ends_with("mach") {
            return parse(&text, &[("mach", 1.0)]).map(FlightSpeed::Mach).map_err(D::Error::custom);
        }
        parse(&text, Speed::UNITS).map(FlightSpeed::Absolute).map_err(|e| D::Error::custom(format!("{e}, mach")))
    }
}

impl JsonSchema for FlightSpeed {
    fn schema_name() -> Cow<'static, str> {
        "FlightSpeed".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        schema(names(Speed::UNITS).chain(["mach"]))
    }
}

/// Plain number, or a quantity of any kind that is converted to SI. Weapon logic compares signals with it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Number(pub f64);

/// Units that a `Number` may have.
const NUMBER_UNITS: [Units; 8] = [Length::UNITS, Duration::UNITS, Speed::UNITS, Angle::UNITS, AngularRate::UNITS, Acceleration::UNITS, Area::UNITS, Mass::UNITS];

impl<'de> Deserialize<'de> for Number {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Plain(f64),
            Written(String),
        }
        match Raw::deserialize(d)? {
            Raw::Plain(v) => Ok(Number(v)),
            Raw::Written(text) => {
                let value = NUMBER_UNITS.iter().find_map(|units| parse(&text, units).ok());
                value.map(Number).ok_or_else(|| D::Error::custom(format!("\"{text}\" is neither a number nor a quantity with a known unit")))
            }
        }
    }
}

impl JsonSchema for Number {
    fn schema_name() -> Cow<'static, str> {
        "Number".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "description": "Number, or a quantity with its unit", "anyOf": [{ "type": "number" }, schema(NUMBER_UNITS.into_iter().flat_map(names))] })
    }
}

/// Position on a map, written as `[east, north]` in metres or as lengths with units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub east: f64,
    pub north: f64,
}

impl Point {
    /// World coordinates of the simulation, in which +X is east and +Z is south.
    pub fn xz(self) -> (f64, f64) {
        (self.east, -self.north)
    }
}

impl<'de> Deserialize<'de> for Point {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Side {
            Metres(f64),
            Written(String),
        }
        let value = |s: Side| match s {
            Side::Metres(v) => Ok(v),
            Side::Written(text) => parse(&text, Length::UNITS).map_err(D::Error::custom),
        };
        let [east, north] = <[Side; 2]>::deserialize(d).map_err(|_| D::Error::custom("a position is written as [east, north] in metres or as lengths with units"))?;
        Ok(Point { east: value(east)?, north: value(north)? })
    }
}

impl JsonSchema for Point {
    fn schema_name() -> Cow<'static, str> {
        "Point".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "array", "description": "[east, north] in metres or as lengths with units", "items": { "anyOf": [{ "type": "number" }, generator.subschema_for::<Length>()] }, "minItems": 2, "maxItems": 2 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct One<T> {
        v: T,
    }

    fn read<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, String> {
        toml::from_str::<One<T>>(&format!("v = {text}")).map(|o| o.v).map_err(|e| e.to_string())
    }

    #[test]
    fn units_convert_to_si() {
        assert_eq!(read::<Mass>("\"19.5t\""), Ok(Mass(19500.0)));
        assert_eq!(read::<Length>("\" 11 km \""), Ok(Length(11000.0)));
        assert!((read::<Angle>("\"-15deg\"").unwrap().0 + 0.261_799).abs() < 1e-5);
        assert!((read::<Speed>("\"135kt\"").unwrap().0 - 69.45).abs() < 1e-9);
    }

    #[test]
    fn mistakes_name_the_known_units() {
        assert!(read::<Mass>("\"12\"").unwrap_err().contains("kg, t, lb"));
        assert!(read::<Mass>("\"12kt\"").is_err());
        assert!(read::<Mass>("\"t\"").is_err());
    }

    #[test]
    fn speeds_may_be_relative_to_sound() {
        assert_eq!(read::<FlightSpeed>("\"2.2mach\""), Ok(FlightSpeed::Mach(2.2)));
        assert_eq!(read::<FlightSpeed>("\"90m/s\""), Ok(FlightSpeed::Absolute(90.0)));
        assert!(read::<FlightSpeed>("\"90\"").is_err());
    }

    #[test]
    fn schemas_accept_the_texts_that_can_be_read() {
        fn agree<T: serde::de::DeserializeOwned + JsonSchema>() {
            let root = crate::schema::complete::<T>();
            let schema = root["anyOf"].get(1).unwrap_or(&root);
            let pattern = regex_lite::Regex::new(schema["pattern"].as_str().unwrap()).unwrap();
            for number in ["1", "-1", "+1.5", "1.", ".5", "", ".", "1.2.3", "--1", "1-2", "1e3", "x"] {
                for unit in ["m", "km", " kt", "kt ", "mach", "deg/s", "g", "", "mm", "M"] {
                    let text = format!("{number}{unit}");
                    assert_eq!(pattern.is_match(&text), read::<T>(&format!("\"{text}\"")).is_ok(), "{text:?}");
                }
            }
        }
        agree::<Length>();
        agree::<Speed>();
        agree::<AngularRate>();
        agree::<FlightSpeed>();
        agree::<Number>();
    }

    #[test]
    fn points_count_north_as_positive() {
        assert_eq!(read::<Point>("[1200, \"3km\"]").unwrap().xz(), (1200.0, -3000.0));
        assert!(read::<Point>("[1200]").is_err());
        assert_eq!(read::<Number>("\"9km\""), Ok(Number(9000.0)));
        assert_eq!(read::<Number>("0.5"), Ok(Number(0.5)));
    }
}
