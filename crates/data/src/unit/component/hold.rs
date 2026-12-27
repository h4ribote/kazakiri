use crate::quantity::*;
use schemars::JsonSchema;
use serde::Deserialize;

/// Space between two units that stand behind each other in a hold.
const GAP: f64 = 0.5;

/// Carries other units of the same side, which are not in the world meanwhile. Switch: `on` opens the doors.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Hold {
    /// Exits. The first one with a free place before it is used, and a unit leaves along the direction of the mount.
    pub mounts: Vec<String>,
    /// Length of the lowered ramp ahead of the mount.
    #[serde(default)]
    #[schemars(extend("least" = "0m", "most" = "50m"))]
    pub ramp: Length,
    /// Rows beside each other in which the units stand.
    #[serde(default = "one")]
    #[schemars(range(min = 1, max = 20))]
    pub lanes: u32,
    /// Length of each row. Every unit takes its own length and half a metre.
    #[schemars(extend("above" = "0m", "most" = "500m"))]
    pub length: Length,
    /// Width and height of the way in.
    #[schemars(extend("above" = "0m", "most" = "100m"))]
    pub opening: [Length; 2],
    /// Time to load or to unload one unit.
    #[serde(default = "moment")]
    #[schemars(extend("above" = "0s", "most" = "10min"))]
    pub interval: Duration,
    /// Distance from the end of the ramp to the farthest place at which a unit is set down.
    #[serde(default = "steps")]
    #[schemars(extend("above" = "0m", "most" = "200m"))]
    pub reach: Length,
    /// Time in which doors and ramps open after the hold has been switched on, and close after it has been switched off. Units pass only while they are all the way open.
    #[serde(default)]
    #[schemars(extend("above" = "0s", "most" = "60min"))]
    pub setup: Option<Duration>,
    /// Doors and ramps are open from the start.
    #[serde(default)]
    pub on: bool,
}

fn one() -> u32 {
    1
}

fn moment() -> Duration {
    Duration(8.0)
}

fn steps() -> Length {
    Length(12.0)
}

impl Hold {
    /// Whether units of the given widths, heights and lengths all find room, each in the first row that has enough of it.
    pub fn takes(&self, units: impl IntoIterator<Item = [f64; 3]>) -> bool {
        let mut rows = vec![*self.length; self.lanes as usize];
        units.into_iter().all(|[width, height, length]| {
            let room = rows.iter_mut().find(|left| length + GAP <= **left);
            width <= *self.opening[0] && height <= *self.opening[1] && room.map(|left| *left -= length + GAP).is_some()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_stand_in_the_first_row_with_room() {
        let hold: Hold = toml::from_str("mounts = ['ramp']\nlanes = 2\nlength = '10m'\nopening = ['3m', '2.5m']").unwrap();
        let car = [2.5, 2.0, 4.5];
        assert!(hold.takes([car; 4]) && !hold.takes([car; 5]));
        assert!(hold.takes([[3.0, 2.5, 9.5]]) && !hold.takes([[3.1, 2.0, 4.0]]) && !hold.takes([[2.0, 2.6, 4.0]]) && !hold.takes([[2.0, 2.0, 9.6]]));
        assert!(hold.takes([[2.0, 2.0, 7.0], car, car]) && !hold.takes([[2.0, 2.0, 7.0], [2.0, 2.0, 7.0], car]));
    }
}
