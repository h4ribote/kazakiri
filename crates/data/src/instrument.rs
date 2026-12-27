//! Working instruments on surfaces of the cockpit. A model says where each one lies and what it shows, and the display draws it there.

use crate::check::input_mistake;
use crate::model::Model;
use crate::problem::{Item, hint, list, similar};
use crate::quantity::Length;
use crate::{IndexMap, Vec3};
use schemars::JsonSchema;
use serde::Deserialize;

/// Time since the start of the mission in seconds, which `digits` show as minutes and seconds.
pub const CLOCK: &str = "clock";
/// Inputs that only instruments know, because they depend on more than the aircraft: the height above ground or water in metres, the direction to the nearest objective, and the clock.
pub const INSTRUMENT_INPUTS: [&str; 3] = ["height", "course", CLOCK];

/// States of an aircraft that light lamps.
pub const CONDITIONS: [&str; 17] = ["missile", "lock", "searched", "pull_up", "stall", "engine_out", "no_fuel", "low_fuel", "gear_up", "gear", "gear_moving", "flaps", "airbrake", "reheat", "damaged", "autopilot", "ready"];
/// States that every component provides, written behind its name and a dot.
pub const COMPONENT_CONDITIONS: [&str; 3] = ["on", "broken", "empty"];

/// Characters of the font of the instruments beside the space.
pub const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.,:+-/%()<>*#=";

/// Longest text of an instrument, and most marks on the scale of a gauge.
const LONGEST: usize = 12;
const MOST_MARKS: f64 = 40.0;
/// Depth in metres within which two faces count as one plane, and overlap that is not a mistake yet.
const PLANE: f64 = 0.004;
const TOLERANCE: f64 = 0.0005;

/// An instrument that is always lit and never covered by shadows.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Instrument {
    HeadUp(HeadUp),
    Attitude(Attitude),
    Situation(Situation),
    Threats(Threats),
    Gauge(Gauge),
    Digits(Digits),
    Lamps(Lamps),
    Screen(Screen),
}

/// Flat face of an instrument in the coordinates of the model at rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    pub at: Vec3,
    /// Unit vectors to the right and up, as the pilot sees them, and out of the face.
    pub right: Vec3,
    pub up: Vec3,
    pub normal: Vec3,
    /// Half of the width and height. Both are the radius of a round face.
    pub half: [f64; 2],
    pub round: bool,
}

impl Face {
    fn new(at: Vec3, facing: Vec3, size: [f64; 2], round: bool) -> Face {
        let normal = facing.normalize_or(Vec3::Z);
        // The upper edge of a face that lies flat points forward.
        let up = if normal.y.abs() < 0.99 { Vec3::Y } else { Vec3::NEG_Z };
        let right = up.cross(normal).normalize();
        Face { at, right, up: normal.cross(right), normal, half: size.map(|s| s / 2.0), round }
    }

    /// Whether another face lies in the same plane and covers a part of this one.
    fn overlaps(&self, other: &Face) -> bool {
        let way = other.at - self.at;
        if self.normal.dot(other.normal) < 0.95 || way.dot(self.normal).abs() > PLANE {
            return false;
        }
        let place = |v: Vec3| [v.dot(self.right), v.dot(self.up)];
        let ([x, y], [a, b]) = (place(way).map(f64::abs), [self.half, other.half]);
        // The gap between a circle and a rectangle is measured from the nearest point of the rectangle.
        let gap = match (self.round, other.round) {
            (true, true) => x.hypot(y) - a[0] - b[0],
            (true, false) => (x - b[0]).max(0.0).hypot((y - b[1]).max(0.0)) - a[0],
            (false, true) => (x - a[0]).max(0.0).hypot((y - a[1]).max(0.0)) - b[0],
            (false, false) => (x - a[0] - b[0]).max(y - a[1] - b[1]),
        };
        gap < -TOLERANCE
    }
}

/// Defines instruments with the entries that all of them have.
macro_rules! instruments {
    ($($(#[$doc:meta])* $name:ident $size:ident { $($(#[$about:meta])* $entry:ident: $kind:ty,)* })*) => {
        $($(#[$doc])*
        #[derive(Clone, Debug, Deserialize, JsonSchema)]
        #[serde(deny_unknown_fields)]
        pub struct $name {
            /// Middle of the face.
            #[schemars(with = "crate::quantity::ModelPoint")]
            pub at: Vec3,
            /// Direction in which the face looks; backward, toward the pilot, by default.
            #[serde(default = "backward")]
            #[schemars(with = "[f64; 3]")]
            pub facing: Vec3,
            /// Width and height, or the diameter of a round instrument.
            #[schemars(extend("above" = "0m", "most" = "3m"))]
            pub size: $size,
            /// Moving part that carries the instrument.
            #[serde(default)]
            pub part: Option<String>,
            $($(#[$about])* pub $entry: $kind,)*
        }

        impl $name {
            pub fn face(&self) -> Face {
                let (size, round) = self.size.sides();
                Face::new(self.at, self.facing, size, round)
            }
        })*

        impl Instrument {
            pub fn face(&self) -> Face {
                match self {
                    $(Instrument::$name(i) => i.face(),)*
                }
            }

            /// Moving part that carries the instrument.
            pub fn part(&self) -> Option<&String> {
                match self {
                    $(Instrument::$name(i) => i.part.as_ref(),)*
                }
            }
        }
    };
}

type Diameter = Length;
type Sides = [Length; 2];

trait Size {
    /// Width and height, and whether the face is round.
    fn sides(&self) -> ([f64; 2], bool);
}

impl Size for Diameter {
    fn sides(&self) -> ([f64; 2], bool) {
        ([**self; 2], true)
    }
}

impl Size for Sides {
    fn sides(&self) -> ([f64; 2], bool) {
        (self.map(|s| *s), false)
    }
}

instruments! {
    /// Symbols on the glass in front of the pilot, which lie over what they stand for. A model has at most one.
    HeadUp Sides {}

    /// Artificial horizon.
    Attitude Diameter {}

    /// Compass with the heading at the top, and needles toward the objective and the target.
    Situation Diameter {}

    /// Directions of the radars that shine on the aircraft, with the nose at the top.
    Threats Diameter {}

    /// Scale with a needle.
    Gauge Diameter {
        /// Value that moves the needle, by the names that animations use, or `height`, `course` and `clock`.
        input: String,
        /// Unit of the scale. Without one the value is shown as it is, which is a share from 0 to 1 for levers and a number in SI units for everything else.
        #[serde(default)]
        unit: Option<DisplayUnit>,
        #[serde(default)]
        label: String,
        /// Values at both ends of the scale.
        range: [f64; 2],
        /// Distance between two numbers of the scale.
        #[schemars(extend("exclusiveMinimum" = 0))]
        step: f64,
        /// Values between which the scale is marked in red.
        #[serde(default)]
        red: Option<[f64; 2]>,
    }

    /// Number with a label.
    Digits Sides {
        /// Value that is shown, by the names that animations use, or `height`, `course` and `clock`.
        input: String,
        /// Unit of the number, as in a gauge.
        #[serde(default)]
        unit: Option<DisplayUnit>,
        #[serde(default)]
        label: String,
        /// Digits behind the point.
        #[serde(default)]
        #[schemars(range(max = 3))]
        decimals: u32,
        #[serde(default = "green")]
        color: Paint,
    }

    /// Block of lamps, which are filled row by row.
    Lamps Sides {
        #[schemars(range(min = 1, max = 12))]
        columns: u32,
        lamps: IndexMap<String, Lamp>,
    }

    /// Screen that shows one of its pages. The first one is shown at the start.
    Screen Sides {
        #[schemars(length(min = 1))]
        pages: Vec<Page>,
    }
}

/// Field that lights up while a condition holds.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Lamp {
    /// State of the aircraft, or `<component>.on`, `<component>.broken` and `<component>.empty`.
    pub when: String,
    pub text: String,
    #[serde(default = "amber")]
    pub color: Paint,
}

fn backward() -> Vec3 {
    Vec3::Z
}

fn green() -> Paint {
    Paint::Green
}

fn amber() -> Paint {
    Paint::Amber
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Paint {
    Green,
    Amber,
    Red,
    Blue,
    White,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Page {
    Radar,
    Stores,
    Engine,
    Map,
    Threats,
}

/// Unit of the numbers of an instrument.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, JsonSchema)]
pub enum DisplayUnit {
    #[serde(rename = "kt")]
    Knots,
    #[serde(rename = "km/h")]
    KilometresPerHour,
    #[serde(rename = "m/s")]
    MetresPerSecond,
    #[serde(rename = "m")]
    Metres,
    #[serde(rename = "km")]
    Kilometres,
    #[serde(rename = "ft")]
    Feet,
    #[serde(rename = "kg")]
    Kilograms,
    #[serde(rename = "t")]
    Tonnes,
    #[serde(rename = "lb")]
    Pounds,
    #[serde(rename = "deg")]
    Degrees,
    #[serde(rename = "%")]
    Percent,
}

/// What an input measures.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Measure {
    Speed,
    Length,
    Mass,
    Angle,
    Share,
    Number,
}

impl DisplayUnit {
    const ALL: [DisplayUnit; 11] = [DisplayUnit::Knots, DisplayUnit::KilometresPerHour, DisplayUnit::MetresPerSecond, DisplayUnit::Metres, DisplayUnit::Kilometres, DisplayUnit::Feet, DisplayUnit::Kilograms, DisplayUnit::Tonnes, DisplayUnit::Pounds, DisplayUnit::Degrees, DisplayUnit::Percent];

    /// What it measures, its size in SI units, and its name.
    fn meaning(self) -> (Measure, f64, &'static str) {
        match self {
            DisplayUnit::Knots => (Measure::Speed, 1852.0 / 3600.0, "kt"),
            DisplayUnit::KilometresPerHour => (Measure::Speed, 1.0 / 3.6, "km/h"),
            DisplayUnit::MetresPerSecond => (Measure::Speed, 1.0, "m/s"),
            DisplayUnit::Metres => (Measure::Length, 1.0, "m"),
            DisplayUnit::Kilometres => (Measure::Length, 1000.0, "km"),
            DisplayUnit::Feet => (Measure::Length, 0.3048, "ft"),
            DisplayUnit::Kilograms => (Measure::Mass, 1.0, "kg"),
            DisplayUnit::Tonnes => (Measure::Mass, 1000.0, "t"),
            DisplayUnit::Pounds => (Measure::Mass, 0.453_592_37, "lb"),
            DisplayUnit::Degrees => (Measure::Angle, std::f64::consts::PI / 180.0, "deg"),
            DisplayUnit::Percent => (Measure::Share, 0.01, "%"),
        }
    }

    /// Names of all units as they are written in definitions.
    pub fn names() -> impl Iterator<Item = &'static str> {
        Self::ALL.iter().map(|u| u.meaning().2)
    }

    /// Number of these units in a value in SI units.
    pub fn of(self, value: f64) -> f64 {
        value / self.meaning().1
    }
}

fn measure(input: &str) -> Measure {
    match input.split_once('.').map_or(input, |(_, part)| part) {
        "airspeed" | "climb" => Measure::Speed,
        "altitude" | "travel_l" | "travel_r" | "height" => Measure::Length,
        "fuel" => Measure::Mass,
        "heading" | "course" | "pitch" | "bank" | "alpha" | "azimuth" | "elevation" => Measure::Angle,
        "mach" | "load" | "scan" | "count" | CLOCK => Measure::Number,
        _ => Measure::Share,
    }
}

/// Characters of a text that the font of the instruments does not have.
fn strange(text: &str) -> String {
    text.chars().filter(|c| *c != ' ' && !LETTERS.contains(*c)).collect()
}

/// Mistake in a text of an instrument.
fn text_mistake(text: &str) -> Option<String> {
    let wrong = strange(text);
    if !wrong.is_empty() {
        let advice = if wrong.chars().all(|c| c.is_ascii_lowercase()) { "write it in capitals".to_string() } else { format!("it has capitals, digits, spaces and {}", LETTERS.trim_start_matches(|c: char| c.is_ascii_alphanumeric())) };
        return Some(format!("the instruments have no letters for \"{wrong}\"; {advice}"));
    }
    (text.chars().count() > LONGEST).then(|| format!("the text is longer than {LONGEST} characters"))
}

/// Mistake in the name of an input, or else in the unit in which it is shown, with the entry that contains it.
fn value_mistake(input: &str, unit: Option<DisplayUnit>) -> Option<(&'static str, String)> {
    let unknown = if INSTRUMENT_INPUTS.contains(&input) {
        None
    } else if !similar(input, INSTRUMENT_INPUTS).is_empty() {
        Some(format!("there is no input \"{input}\"; {}", hint(input, INSTRUMENT_INPUTS)))
    } else {
        input_mistake(input)
    };
    unknown.map(|m| ("input", m)).or_else(|| Some(("unit", unit_mistake(input, unit)?)))
}

fn condition_mistake(when: &str) -> Option<String> {
    match when.split_once('.') {
        Some((_, part)) => (!COMPONENT_CONDITIONS.contains(&part)).then(|| format!("components have no condition \"{part}\"; {}", hint(part, COMPONENT_CONDITIONS))),
        None => {
            let parts: Vec<String> = COMPONENT_CONDITIONS.iter().map(|part| format!("<component>.{part}")).collect();
            (!CONDITIONS.contains(&when)).then(|| format!("there is no condition \"{when}\"; {}", hint(when, CONDITIONS.into_iter().chain(parts.iter().map(String::as_str)))))
        }
    }
}

fn unit_mistake(input: &str, unit: Option<DisplayUnit>) -> Option<String> {
    let (measures, _, name) = unit?.meaning();
    let wanted = measure(input);
    if measures == wanted {
        return None;
    }
    let fitting: Vec<&str> = DisplayUnit::ALL.iter().map(|u| u.meaning()).filter(|m| m.0 == wanted).map(|m| m.2).collect();
    let advice = if fitting.is_empty() { "it is a plain number, so leave the unit out".to_string() } else { list(&fitting) };
    Some(format!("\"{input}\" is not measured in \"{name}\"; {advice}"))
}

/// Mistakes in the instruments of a model that need no file, with the entries that contain them. Of several entries that contradict each other, `cause` chooses the one to blame.
pub(crate) fn mistakes(model: &Model, cause: &dyn Fn(&[Item]) -> Item) -> Vec<(Item, String)> {
    let mut found: Vec<(Item, String)> = vec![];
    let top = Item::default().key("instruments");
    if model.instruments.is_empty() {
        return found;
    }
    let eye = model.mounts.get("eye").map(|m| m.at);
    if eye.is_none() {
        found.push((top.clone(), "instruments are seen from the mount \"eye\", which the model does not have".into()));
    }
    let mut glass: Option<&str> = None;
    let mut faces: Vec<(&str, Face, Option<&String>)> = vec![];
    for (name, instrument) in &model.instruments {
        let at = top.key(name);
        let mut add = |entry: &str, mistake: Option<String>| found.extend(mistake.map(|m| (at.key(entry), m)));
        match instrument {
            Instrument::HeadUp(_) => {
                add("type", glass.map(|first| format!("a model has only one head-up display, and \"{first}\" is one already")));
                glass.get_or_insert(name);
            }
            Instrument::Attitude(_) | Instrument::Situation(_) | Instrument::Threats(_) => {}
            Instrument::Gauge(g) => {
                value_mistake(&g.input, g.unit).into_iter().for_each(|(entry, m)| add(entry, Some(m)));
                add("label", text_mistake(&g.label));
                let [low, high] = g.range;
                let rising = |[a, b]: [f64; 2]| (b <= a).then(|| format!("the second value must be above the first, found {a} and {b}"));
                add("range", rising(g.range));
                if let Some(red) = g.red {
                    add("red", rising(red).or_else(|| (red[0] < low || red[1] > high).then(|| format!("the red part must lie within the scale from {low} to {high}"))));
                }
                add("step", ((high - low) / g.step > MOST_MARKS).then(|| format!("the scale would get more than {MOST_MARKS} numbers")));
            }
            Instrument::Digits(d) => {
                value_mistake(&d.input, d.unit).into_iter().for_each(|(entry, m)| add(entry, Some(m)));
                add("label", text_mistake(&d.label));
                add("decimals", (d.input == CLOCK && d.decimals > 0).then(|| "the clock shows minutes and seconds, so leave the decimals out".into()));
            }
            Instrument::Lamps(l) => {
                for (lamp, entry) in &l.lamps {
                    let at = at.key("lamps").key(lamp);
                    found.extend(condition_mistake(&entry.when).map(|m| (at.key("when"), m)));
                    found.extend(text_mistake(&entry.text).map(|m| (at.key("text"), m)));
                }
            }
            Instrument::Screen(s) => {
                let twice = s.pages.iter().enumerate().find(|(i, page)| s.pages[..*i].contains(page));
                found.extend(twice.map(|(i, _)| (at.key("pages").index(i), "the screen has this page already".to_string())));
            }
        }

        let face = instrument.face();
        let facing = match instrument {
            Instrument::HeadUp(HeadUp { facing, .. }) | Instrument::Attitude(Attitude { facing, .. }) | Instrument::Situation(Situation { facing, .. }) | Instrument::Threats(Threats { facing, .. }) => facing,
            Instrument::Gauge(Gauge { facing, .. }) | Instrument::Digits(Digits { facing, .. }) | Instrument::Lamps(Lamps { facing, .. }) | Instrument::Screen(Screen { facing, .. }) => facing,
        };
        if facing.length() < 1e-6 {
            found.push((at.key("facing"), "a direction needs a length above 0".into()));
            continue;
        }
        if let Some(eye) = eye
            && (eye - face.at).dot(face.normal) <= 0.0
        {
            let behind = face.at.z - eye.z;
            found.push(if behind >= 0.0 {
                (at.key("at"), format!("the instrument lies {behind:.2}m behind the mount \"eye\", so that the pilot would not see it; its third value must be below {:.2}", eye.z))
            } else {
                // The default is no entry that could be changed, so that the whole instrument is wrong.
                let item = if *facing == backward() { at.clone() } else { at.key("facing") };
                (item, "the face looks away from the mount \"eye\", so that the pilot would not see it".into())
            });
            continue;
        }
        // Faces on different moving parts may pass each other.
        for (other, ..) in faces.iter().filter(|(_, other, part)| *part == instrument.part() && face.overlaps(other)) {
            let entries = |name: &str| ["at", "size", "type"].map(|entry| top.key(name).key(entry));
            let item = cause(&[entries(name), entries(other)].concat());
            // The other one of both is named.
            let other: &str = if item.0.starts_with(&top.key(other).0) { name } else { other };
            found.push((item, format!("the instrument overlaps with \"{other}\"; move one of them or make it smaller")));
        }
        faces.push((name, face, instrument.part()));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(items: &[Item]) -> Item {
        items[0].clone()
    }

    /// Mistakes of a model with a seat and the given instruments, as lines of text.
    fn check(instruments: &str) -> Vec<String> {
        let text = format!("file = 'a.glb'\nmounts.eye = {{ at = [0, 3, 5] }}\n[instruments]\n{instruments}");
        let model: Model = toml::from_str(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
        mistakes(&model, &first).into_iter().map(|(item, message)| format!("{item}: {message}")).collect()
    }

    fn only(instruments: &str) -> String {
        let all = check(instruments);
        assert_eq!(all.len(), 1, "{all:?}");
        all[0].clone()
    }

    const GAUGE: &str = "a = { type = 'gauge', at = [0, 2.7, 4.4], size = '0.08m', input = 'fuel', unit = 't', label = 'FUEL', range = [0, 8], step = 2 }";

    #[test]
    fn right_instruments_have_no_mistakes() {
        assert!(check(GAUGE).is_empty());
        let all = "glass = { type = 'head_up', at = [0, 3, 4.4], size = ['0.3m', '0.3m'] }
            horizon = { type = 'attitude', at = [0.2, 2.7, 4.4], size = '0.1m' }
            compass = { type = 'situation', at = [0.31, 2.7, 4.4], size = '0.1m' }
            radars = { type = 'threats', at = [0, 2.4, 4.6], facing = [0, 1, 0], size = '0.1m' }
            height = { type = 'digits', at = [-0.2, 2.7, 4.4], size = ['0.1m', '0.04m'], input = 'height', unit = 'ft' }
            rounds = { type = 'digits', at = [-0.2, 2.6, 4.4], size = ['0.1m', '0.04m'], input = 'gun.count' }
            lamps = { type = 'lamps', at = [-0.2, 2.5, 4.4], size = ['0.1m', '0.04m'], columns = 2, lamps = { a = { when = 'stall', text = 'STALL' }, b = { when = 'radar.on', text = 'RADAR 1', color = 'green' } } }
            screen = { type = 'screen', at = [0, 2.5, 4.4], size = ['0.16m', '0.16m'], pages = ['radar', 'stores', 'engine', 'map', 'threats'] }";
        assert_eq!(check(all), Vec::<String>::new());
    }

    #[test]
    fn unknown_names_are_reported_with_advice() {
        assert_eq!(only(&GAUGE.replace("'fuel'", "'feul'")), "instruments.a.input: there is no input \"feul\"; did you mean \"fuel\"?");
        assert_eq!(only(&GAUGE.replace("'fuel'", "'heigth'")), "instruments.a.input: there is no input \"heigth\"; did you mean \"height\"?");
        assert!(only(&GAUGE.replace("'fuel', unit = 't'", "'gun.rounds'")).contains("components have no input \"rounds\"; known: azimuth"));
        let lamps = |when: &str| only(&format!("l = {{ type = 'lamps', at = [0, 2.7, 4.4], size = ['0.1m', '0.1m'], columns = 1, lamps.x = {{ when = '{when}', text = 'X' }} }}"));
        assert_eq!(lamps("stal"), "instruments.l.lamps.x.when: there is no condition \"stal\"; did you mean \"stall\"?");
        assert_eq!(lamps("radar.onn"), "instruments.l.lamps.x.when: components have no condition \"onn\"; did you mean \"on\"?");
    }

    #[test]
    fn units_have_to_fit_the_input() {
        assert_eq!(only(&GAUGE.replace("'t'", "'kt'")), "instruments.a.unit: \"fuel\" is not measured in \"kt\"; known: kg, t, lb");
        assert!(only(&GAUGE.replace("'fuel', unit = 't'", "'mach', unit = 'kt'")).ends_with("it is a plain number, so leave the unit out"));
        assert!((DisplayUnit::Knots.of(100.0) - 194.384).abs() < 1e-3 && DisplayUnit::Percent.of(0.5) == 50.0 && (DisplayUnit::Degrees.of(std::f64::consts::PI) - 180.0).abs() < 1e-9);
        let clock = "c = { type = 'digits', at = [0, 2.7, 4.4], size = ['0.1m', '0.02m'], input = 'clock' }";
        assert!(check(clock).is_empty());
        assert!(only(&clock.replace("'clock'", "'clock', decimals = 1")).starts_with("instruments.c.decimals: the clock shows minutes"));
        // Every input can be shown in at least one unit, or is a plain number.
        for input in crate::model::INPUTS.into_iter().chain(INSTRUMENT_INPUTS) {
            assert!(measure(input) == Measure::Number || DisplayUnit::ALL.iter().any(|u| u.meaning().0 == measure(input)), "{input}");
        }
    }

    #[test]
    fn letters_without_a_glyph_are_reported() {
        assert_eq!(only(&GAUGE.replace("'FUEL'", "'fuel'")), "instruments.a.label: the instruments have no letters for \"fuel\"; write it in capitals");
        assert!(only(&GAUGE.replace("'FUEL'", "'燃料 1'")).contains("no letters for \"燃料\"; it has capitals"));
        assert!(only(&GAUGE.replace("'FUEL'", "'FUEL THAT IS LEFT'")).contains("longer than 12"));
    }

    #[test]
    fn scales_have_to_rise() {
        assert!(only(&GAUGE.replace("[0, 8]", "[8, 0]")).starts_with("instruments.a.range: the second value must be above the first, found 8 and 0"));
        assert!(only(&GAUGE.replace("step = 2", "step = 2, red = [2, 0]")).contains("red: the second value"));
        assert!(only(&GAUGE.replace("step = 2", "step = 2, red = [7, 9]")).contains("must lie within the scale from 0 to 8"));
        assert!(only(&GAUGE.replace("step = 2", "step = 0.001")).contains("step: the scale would get more than 40 numbers"));
    }

    #[test]
    fn faces_have_to_be_seen() {
        assert!(only(&GAUGE.replace("size =", "facing = [0, 0, -1], size =")).starts_with("instruments.a.facing: the face looks away from the mount \"eye\""));
        assert_eq!(only(&GAUGE.replace("4.4]", "5.4]")), "instruments.a.at: the instrument lies 0.40m behind the mount \"eye\", so that the pilot would not see it; its third value must be below 5.00");
        assert!(check(&GAUGE.replace("4.4]", "5.4], facing = [0, 0, -1]")).is_empty(), "the pilot sees it over the shoulder");
        assert!(only(&GAUGE.replace("size =", "facing = [0, 0, 0], size =")).contains("needs a length above 0"));
        let model: Model = toml::from_str(&format!("file = 'a.glb'\n[instruments]\n{GAUGE}")).unwrap();
        assert!(mistakes(&model, &first)[0].1.contains("which the model does not have"));
    }

    #[test]
    fn faces_must_not_cover_each_other() {
        let second = |x: f64, z: f64, kind: &str| check(&format!("{GAUGE}\nb = {{ type = {kind}, at = [{x}, 2.7, {z}] }}"));
        let (round, square) = ("'attitude', size = '0.08m'", "'screen', size = ['0.08m', '0.08m'], pages = ['map']");
        assert_eq!(second(0.079, 4.4, round), ["instruments.b.at: the instrument overlaps with \"a\"; move one of them or make it smaller"]);
        assert!(second(0.081, 4.4, round).is_empty() && second(0.02, 4.41, round).is_empty(), "a face may lie before another one");
        assert!(!second(0.079, 4.4, square).is_empty() && second(0.081, 4.4, square).is_empty());
        // The corner of a square passes beside a circle where two squares would meet.
        let corner = |kind: &str, first: &str| check(&format!("{first}\nb = {{ type = {kind}, at = [0.075, 2.775, 4.4] }}")).len();
        assert_eq!((corner(square, GAUGE), corner(square, &format!("a = {{ type = {square}, at = [0, 2.7, 4.4] }}"))), (0, 1));
        // A face on a moving part is not compared with those that stay.
        assert!(second(0.0, 4.4, "'attitude', size = '0.08m', part = 'flap'").is_empty());
    }

    #[test]
    fn a_model_has_one_glass() {
        let glass = "g = { type = 'head_up', at = [0, 3, 4.4], size = ['0.3m', '0.3m'] }";
        assert!(check(glass).is_empty());
        assert_eq!(only(&format!("{glass}\nh = {{ type = 'head_up', at = [0, 3, 4.0], size = ['0.3m', '0.3m'] }}")), "instruments.h.type: a model has only one head-up display, and \"g\" is one already");
    }

    #[test]
    fn faces_stand_upright_for_the_pilot() {
        let face = Face::new(Vec3::ZERO, Vec3::Z, [1.0; 2], false);
        assert_eq!((face.right, face.up), (Vec3::X, Vec3::Y));
        let tilted = Face::new(Vec3::ZERO, Vec3::new(0.0, -0.3, 0.95), [1.0; 2], false);
        assert!(tilted.right.distance(Vec3::X) < 1e-9 && tilted.up.z > 0.2 && tilted.up.y > 0.9);
        let flat = Face::new(Vec3::ZERO, Vec3::Y, [1.0; 2], false);
        assert!(flat.right.distance(Vec3::X) < 1e-9 && flat.up.distance(Vec3::NEG_Z) < 1e-9);
    }
}
